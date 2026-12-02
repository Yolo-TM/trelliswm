#include "fractaleffect.h"
#include "inputfilter.h"

#include <core/output.h>
#include <core/region.h>
#include <effect/effecthandler.h>
#include <effect/effectwindow.h>
#include <input.h>
#include <main.h>
#include <options.h>
#include <tabletmodemanager.h>
#include <virtualdesktops.h>
#include <window.h>
#include <workspace.h>

#include <KConfigGroup>
#include <KGlobalAccel>
#include <KSharedConfig>
#include <KStatusNotifierItem>

#include <QAction>
#include <QDBusConnection>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QSaveFile>
#include <QStandardPaths>
#include <QJsonArray>
#include <QMenu>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLoggingCategory>
#include <QPointer>
#include <QProcess>
#include <QQuickItem>
#include <QTimer>

#include <algorithm>
#include <ranges>

Q_LOGGING_CATEGORY(FRACTAL, "kwin_effect_fractal", QtInfoMsg)

namespace KWin
{

namespace
{
constexpr auto ConfigGroup = "Effect-kwin_effect_fractal";

fractal::Rect toRust(const QRectF &r)
{
    return fractal::Rect{r.x(), r.y(), r.width(), r.height()};
}

QRectF toQt(const fractal::Rect &r)
{
    return QRectF(r.x, r.y, r.w, r.h);
}

QString str(const rust::String &s)
{
    return QString::fromUtf8(s.data(), int(s.size()));
}

rust::String rs(const QString &s)
{
    const QByteArray utf8 = s.toUtf8();
    return rust::String(utf8.constData(), size_t(utf8.size()));
}

enum Mode : quint8 {
    Live = 0,
    Scaled = 1,
    Icon = 2,
    Hidden = 3,
    Floating = 4,
};
} // namespace

FractalEffect::FractalEffect()
    : m_engine(fractal::new_engine())
{
    m_clock.start();
    qCInfo(FRACTAL) << "loaded, core" << str(fractal::core_version());

    loadConfig();
    syncOutputs();
    if (VirtualDesktop *desktop = effects->currentDesktop()) {
        m_engine->set_desktop(rs(desktop->id()));
    }

    connect(effects, &EffectsHandler::windowAdded, this, &FractalEffect::track);
    connect(effects, &EffectsHandler::windowClosed, this, &FractalEffect::untrack);
    connect(effects, &EffectsHandler::windowActivated, this, [this](EffectWindow *w) {
        m_engine->window_activated(idFor(w));
        schedule();
    });
    connect(effects, &EffectsHandler::desktopChanged, this, [this](VirtualDesktop *, VirtualDesktop *desktop) {
        if (desktop) {
            m_engine->set_desktop(rs(desktop->id()));
        }
        syncOutputs();
        schedule();
    });
    connect(effects, &EffectsHandler::screenAdded, this, &FractalEffect::syncOutputs);
    connect(effects, &EffectsHandler::screenRemoved, this, &FractalEffect::syncOutputs);
    connect(effects, &EffectsHandler::virtualScreenGeometryChanged, this, &FractalEffect::syncOutputs);
    // Panels appearing or changing size change the work area.
    connect(workspace(), &Workspace::aboutToRearrange, this, [this] {
        qCDebug(FRACTAL) << "rearrange";
        QTimer::singleShot(0, this, &FractalEffect::syncOutputs);
    });
    if (TabletModeManager *tablet = kwinApp()->tabletModeManager()) {
        connect(tablet, &TabletModeManager::tabletModeChanged, this, [this] {
            reconfigure(ReconfigureAll);
        });
    }

    // Restore saved arrangements before existing windows are tracked, so they reclaim their places.
    // Windows that haven't come back after a while (session restore is slow) are given up on.
    loadState();
    QTimer::singleShot(std::chrono::seconds(30), this, [this] {
        m_engine->forget_pending();
        schedule();
    });
    m_saveTimer = new QTimer(this);
    m_saveTimer->setSingleShot(true);
    m_saveTimer->setInterval(1000);
    connect(m_saveTimer, &QTimer::timeout, this, &FractalEffect::saveState);

    for (EffectWindow *w : effects->stackingOrder()) {
        track(w);
    }

    m_filter = std::make_unique<FractalInputFilter>(this);
    input()->installInputEventFilter(m_filter.get());
    setupShortcuts();
    QDBusConnection::sessionBus().registerObject(QStringLiteral("/Fractal"), this, QDBusConnection::ExportScriptableSlots);
    schedule();
}

FractalEffect::~FractalEffect()
{
    QDBusConnection::sessionBus().unregisterObject(QStringLiteral("/Fractal"));
    if (m_filter) {
        input()->uninstallInputEventFilter(m_filter.get());
    }
    saveState();
    // On the way out, every window goes back on screen (after saving where they were).
    m_engine->command("float-all", "", pointer());
    for (const fractal::WindowOut &out : m_engine->windows_out()) {
        if (EffectWindow *w = windowFor(out.id); w && w->window() && out.moved) {
            w->window()->moveResize(RectF(toQt(out.real)));
        }
    }
}

double FractalEffect::nowMs() const
{
    return double(m_clock.nsecsElapsed()) / 1e6;
}

EffectWindow *FractalEffect::windowFor(quint64 id) const
{
    return m_windows.value(id);
}

quint64 FractalEffect::idFor(EffectWindow *w) const
{
    return w ? m_ids.value(w) : 0;
}

fractal::Point FractalEffect::pointer() const
{
    const QPointF p = effects->cursorPos();
    return fractal::Point{p.x(), p.y()};
}

QPointF FractalEffect::dragPoint() const
{
    // A drag started by touch moves the window, not the cursor.
    return nowMs() - m_lastTouchAt < 250 ? m_lastTouch : effects->cursorPos();
}

// ------------------------------------------------------------------ persistence

QString FractalEffect::statePath() const
{
    return QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation) + QStringLiteral("/kwin-fractal/state.json");
}

void FractalEffect::loadState()
{
    QFile file(statePath());
    if (!file.open(QIODevice::ReadOnly)) {
        return;
    }
    const QByteArray json = file.readAll();
    if (!m_engine->load_state(rust::Str(json.constData(), size_t(json.size())))) {
        qCWarning(FRACTAL) << "ignoring unreadable" << statePath();
    }
    m_savedRevision = m_engine->revision();
}

void FractalEffect::saveState()
{
    const quint64 revision = m_engine->revision();
    QDir().mkpath(QFileInfo(statePath()).absolutePath());
    QSaveFile file(statePath());
    if (!file.open(QIODevice::WriteOnly)) {
        return;
    }
    const rust::String json = m_engine->save_state();
    file.write(json.data(), qint64(json.size()));
    if (file.commit()) {
        m_savedRevision = revision;
    }
}

// ------------------------------------------------------------------ config and shortcuts

void FractalEffect::loadConfig()
{
    const KConfigGroup group = KSharedConfig::openConfig(QStringLiteral("kwinrc"))->group(QLatin1String(ConfigGroup));
    TabletModeManager *tablet = kwinApp()->tabletModeManager();
    const fractal::Settings settings{
        .gap = group.readEntry("Gap", 8.0),
        .dock_new_windows = group.readEntry("DockNewWindows", true),
        .touch_fingers = uint32_t(group.readEntry("TouchFingers", 3)),
        .tablet_mode = tablet && tablet->effectiveTabletMode(),
        .tab_hold_ms = group.readEntry("TabHoldMs", 450.0),
        .layout_ms = group.readEntry("LayoutMs", 460.0),
    };
    m_engine->configure(settings);
    m_gesturesWithoutModifier = group.readEntry("GesturesWithoutModifier", false);
    setupTray(group.readEntry("ShowTrayIcon", true));
    const QString modifier = group.readEntry("GestureModifier", QStringLiteral("Meta"));
    m_gestureModifier = modifier == QLatin1String("Alt") ? Qt::AltModifier
        : modifier == QLatin1String("Ctrl")              ? Qt::ControlModifier
                                                         : Qt::MetaModifier;
    rust::Vec<rust::String> excluded;
    // Our own settings dialog is bigger than most slots: it floats unless told otherwise.
    for (const QString &app : group.readEntry("ExcludedApps", QStringList{QStringLiteral("kwin_fractal_config")})) {
        excluded.push_back(rs(app));
    }
    m_engine->set_excluded_apps(std::move(excluded));
}

void FractalEffect::reconfigure(ReconfigureFlags)
{
    loadConfig();
    syncOutputs();
    schedule();
}

void FractalEffect::setupShortcuts()
{
    struct Binding {
        const char *name;
        const char *text;
        QList<QKeySequence> keys;
        std::function<void()> run;
    };
    const auto cmd = [this](const char *verb, const char *arg = "") {
        return [this, verb, arg] {
            command(QString::fromLatin1(verb), QString::fromLatin1(arg));
        };
    };
    const int base = Qt::CTRL | Qt::ALT;
    QList<Binding> bindings{
        {"Fractal Everything", "Fractal: Show Everything", {QKeySequence(base | Qt::Key_Space)}, cmd("everything")},
        {"Fractal Zoom Out", "Fractal: Step Out a Level", {QKeySequence(base | Qt::Key_Up)}, cmd("zoom-out")},
        {"Fractal Zoom In", "Fractal: Step In a Level", {QKeySequence(base | Qt::Key_Down)}, cmd("zoom-in")},
        {"Fractal Left", "Fractal: Neighbouring Space Left", {QKeySequence(base | Qt::Key_Left)}, cmd("neighbour", "left")},
        {"Fractal Right", "Fractal: Neighbouring Space Right", {QKeySequence(base | Qt::Key_Right)}, cmd("neighbour", "right")},
        {"Fractal Up", "Fractal: Neighbouring Space Above", {QKeySequence(base | Qt::SHIFT | Qt::Key_Up)}, cmd("neighbour", "up")},
        {"Fractal Down", "Fractal: Neighbouring Space Below", {QKeySequence(base | Qt::SHIFT | Qt::Key_Down)}, cmd("neighbour", "down")},
        {"Fractal Back", "Fractal: Back", {QKeySequence(base | Qt::Key_BracketLeft)}, cmd("back")},
        {"Fractal Forward", "Fractal: Forward", {QKeySequence(base | Qt::Key_BracketRight)}, cmd("forward")},
        {"Fractal Frame Window", "Fractal: Focused Window on Its Own", {QKeySequence(base | Qt::Key_Return)}, cmd("frame-window")},
        {"Fractal Toggle Desktop", "Fractal: Hide or Show the Desktop", {QKeySequence(base | Qt::Key_D)}, cmd("toggle-desktop")},
        {"Fractal Split New", "Fractal: Split with a New File Manager", {QKeySequence(base | Qt::Key_N)}, cmd("split-new")},
        {"Fractal Toggle Float", "Fractal: Dock or Float the Active Window", {QKeySequence(base | Qt::Key_F)}, [this] {
             toggleFloat();
         }},
        {"Fractal Arrange", "Fractal: Arrange All Windows", {QKeySequence(base | Qt::Key_A)}, cmd("arrange")},
        {"Fractal Float All", "Fractal: Float All Windows on the Desktop", {QKeySequence(base | Qt::SHIFT | Qt::Key_F)}, cmd("float-all")},
        {"Fractal Dont Arrange", "Fractal: Don't Arrange the Active App", {}, [this] {
             dontArrange();
         }},
    };
    static const char *const digits[] = {"1", "2", "3", "4", "5", "6", "7", "8", "9"};
    for (int n = 1; n <= 9; ++n) {
        const Qt::Key key = Qt::Key(Qt::Key_0 + n);
        bindings.append({nullptr, nullptr, {QKeySequence(base | key)}, cmd("view", digits[n - 1])});
        bindings.append({nullptr, nullptr, {QKeySequence(base | Qt::SHIFT | key)}, cmd("save-view", digits[n - 1])});
    }

    int n = 0;
    for (const Binding &b : bindings) {
        auto *action = new QAction(this);
        QString name = b.name ? QString::fromLatin1(b.name) : QString();
        QString text = b.text ? QString::fromLatin1(b.text) : QString();
        if (name.isEmpty()) {
            // The numbered views, in pairs: go to view N, save view N.
            const int slot = n / 2 + 1;
            const bool save = n % 2;
            name = save ? QStringLiteral("Fractal Save View %1").arg(slot) : QStringLiteral("Fractal View %1").arg(slot);
            text = save ? QStringLiteral("Fractal: Save View %1").arg(slot) : QStringLiteral("Fractal: Go to View %1").arg(slot);
            ++n;
        }
        action->setObjectName(name);
        action->setText(text);
        KGlobalAccel::self()->setDefaultShortcut(action, b.keys);
        KGlobalAccel::self()->setShortcut(action, b.keys);
        connect(action, &QAction::triggered, this, b.run);
        m_actions.append(action);
    }
}

// ------------------------------------------------------------------ tray icon

void FractalEffect::setupTray(bool show)
{
    if (!show) {
        delete m_tray;
        m_tray = nullptr;
        return;
    }
    if (m_tray) {
        return;
    }
    m_tray = new KStatusNotifierItem(QStringLiteral("kwin-fractal"), this);
    m_tray->setTitle(QStringLiteral("Fractal"));
    m_tray->setIconByName(QStringLiteral("view-split-left-right"));
    m_tray->setToolTip(QStringLiteral("view-split-left-right"), QStringLiteral("Fractal"), QStringLiteral("Click to show everything"));
    m_tray->setCategory(KStatusNotifierItem::SystemServices);
    m_tray->setStatus(KStatusNotifierItem::Active);
    m_tray->setStandardActionsEnabled(false);
    connect(m_tray, &KStatusNotifierItem::activateRequested, this, [this] {
        command(QStringLiteral("everything"));
    });

    auto *menu = new QMenu;
    const auto add = [this, menu](QMenu *into, const QString &icon, const QString &text, const QString &verb, const QString &arg = QString()) {
        QAction *a = into->addAction(QIcon::fromTheme(icon), text);
        connect(a, &QAction::triggered, this, [this, verb, arg] {
            command(verb, arg);
        });
        return a;
    };
    add(menu, QStringLiteral("zoom-fit-best"), QStringLiteral("Show Everything"), QStringLiteral("everything"));
    add(menu, QStringLiteral("go-previous"), QStringLiteral("Back"), QStringLiteral("back"));
    add(menu, QStringLiteral("go-next"), QStringLiteral("Forward"), QStringLiteral("forward"));
    add(menu, QStringLiteral("zoom-in"), QStringLiteral("Focused Window on Its Own"), QStringLiteral("frame-window"));
    add(menu, QStringLiteral("user-desktop"), QStringLiteral("Hide or Show the Desktop"), QStringLiteral("toggle-desktop"));
    menu->addSeparator();
    add(menu, QStringLiteral("view-grid"), QStringLiteral("Arrange All Windows"), QStringLiteral("arrange"));
    add(menu, QStringLiteral("window-restore"), QStringLiteral("Float All Windows on the Desktop"), QStringLiteral("float-all"));
    QAction *toggle = menu->addAction(QIcon::fromTheme(QStringLiteral("window-pin")), QStringLiteral("Dock or Float the Active Window"));
    connect(toggle, &QAction::triggered, this, &FractalEffect::toggleFloat);
    QAction *exclude = menu->addAction(QStringLiteral("Don't Arrange"));
    exclude->setCheckable(true);
    connect(exclude, &QAction::triggered, this, [this] {
        dontArrange();
    });
    menu->addSeparator();
    QMenu *views = menu->addMenu(QIcon::fromTheme(QStringLiteral("bookmarks")), QStringLiteral("Go to View"));
    QMenu *saves = menu->addMenu(QIcon::fromTheme(QStringLiteral("bookmark-new")), QStringLiteral("Save Current View As"));
    for (int n = 1; n <= 9; ++n) {
        add(views, QString(), QStringLiteral("View %1").arg(n), QStringLiteral("view"), QString::number(n));
        add(saves, QString(), QStringLiteral("View %1").arg(n), QStringLiteral("save-view"), QString::number(n));
    }
    menu->addSeparator();
    QAction *settings = menu->addAction(QIcon::fromTheme(QStringLiteral("configure")), QStringLiteral("Settings…"));
    connect(settings, &QAction::triggered, this, [] {
        QProcess::startDetached(QStringLiteral("kcmshell6"), {QStringLiteral("kwin/effects/configs/kwin_fractal_config")});
    });

    // Reflect the active app and the saved views each time the menu opens.
    connect(menu, &QMenu::aboutToShow, this, [this, exclude, views] {
        EffectWindow *w = effects->activeWindow();
        const QString app = w && w->window() ? w->window()->resourceClass() : QString();
        exclude->setEnabled(!app.isEmpty());
        exclude->setText(app.isEmpty() ? QStringLiteral("Don't Arrange") : QStringLiteral("Don't Arrange %1").arg(w->caption().section(QStringLiteral(" — "), -1)));
        exclude->setChecked(!app.isEmpty() && m_engine->is_excluded(rs(app)));
        const rust::Vec<uint8_t> saved = m_engine->saved_views();
        const QList<QAction *> slots = views->actions();
        for (int n = 1; n <= slots.size(); ++n) {
            slots[n - 1]->setEnabled(std::find(saved.begin(), saved.end(), uint8_t(n)) != saved.end());
        }
    });
    m_tray->setContextMenu(menu);
}

// ------------------------------------------------------------------ windows

bool FractalEffect::isArrangeable(const EffectWindow *w) const
{
    Window *window = w->window();
    return window && w->isManaged() && w->isNormalWindow() && !w->isSpecialWindow() && !w->isFullScreen()
        && !w->isModal() && !const_cast<EffectWindow *>(w)->transientFor() && !w->isSkipSwitcher()
        && !w->isOnAllDesktops() && window->isResizable() && window->isMovable();
}

fractal::WindowInfo FractalEffect::infoFor(EffectWindow *w) const
{
    const QSizeF min = w->window()->minSize();
    const QList<VirtualDesktop *> desktops = w->desktops();
    VirtualDesktop *desktop = desktops.isEmpty() ? effects->currentDesktop() : desktops.first();
    LogicalOutput *output = w->screen();
    return fractal::WindowInfo{
        .app = rs(w->window()->resourceClass()),
        .title = rs(w->caption()),
        .min_w = min.width(),
        .min_h = min.height(),
        .output = rs(output ? output->name() : QString()),
        .desktop = rs(desktop ? desktop->id() : QString()),
        .frame = toRust(w->frameGeometry()),
    };
}

void FractalEffect::track(EffectWindow *w)
{
    if (w->isDock()) {
        // Panels decide the work area: follow them as they appear, move and resize.
        connect(w, &EffectWindow::windowFrameGeometryChanged, this, [this] {
            QTimer::singleShot(0, this, &FractalEffect::syncOutputs);
        });
        QTimer::singleShot(0, this, &FractalEffect::syncOutputs);
        return;
    }
    if (m_ids.contains(w) || !isArrangeable(w)) {
        return;
    }
    const quint64 id = m_nextId++;
    m_ids.insert(w, id);
    m_windows.insert(id, w);
    m_engine->window_added(id, infoFor(w));
    if (w == effects->activeWindow()) {
        // KWin activates new windows before effects hear about them.
        m_engine->window_activated(id);
    }
    qCDebug(FRACTAL) << "track" << id << w->windowClass();

    connect(w, &EffectWindow::windowStartUserMovedResized, this, [this](EffectWindow *w) {
        const bool move = w->window() && w->window()->isInteractiveMove();
        m_userMove.insert(w, move);
        if (move) {
            // Where the window was grabbed: the drop point then follows the window itself, which
            // works the same whether a mouse or a finger moves it (touch doesn't move the cursor).
            // KWin's anchor is where the press happened (the move only starts after a threshold).
            m_grabOffset.insert(w, w->window()->interactiveMoveResizeAnchor() - w->frameGeometry().topLeft());
            m_engine->drag_start(idFor(w));
            schedule(); // picking it up closes its gap
        }
    });
    connect(w, &EffectWindow::windowStepUserMovedResized, this, [this](EffectWindow *w, const QRectF &geometry) {
        if (m_userMove.value(w)) {
            const QPointF p = geometry.topLeft() + m_grabOffset.value(w);
            m_lastDragPoint.insert(w, p);
            m_engine->drag_move(idFor(w), fractal::Point{p.x(), p.y()}, nowMs());
            schedule(); // the other windows make room on screen
        }
    });
    connect(w, &EffectWindow::windowFinishUserMovedResized, this, [this](EffectWindow *w) {
        const quint64 id = idFor(w);
        if (m_userMove.take(w)) {
            // Where the drag was, not where the window is now: KWin's edge tiling and edge
            // maximize may already have snapped it somewhere else on release.
            const QPointF offset = m_grabOffset.take(w);
            const QPointF p = m_lastDragPoint.contains(w) ? m_lastDragPoint.take(w) : w->frameGeometry().topLeft() + offset;
            fractal::WindowInfo info = infoFor(w);
            m_engine->window_changed(id, info);
            qCDebug(FRACTAL) << "drop" << w->windowClass() << "at" << p << "frame" << w->frameGeometry() << "tile" << int(w->window()->quickTileMode());
            m_engine->drag_end(id, fractal::Point{p.x(), p.y()}, nowMs());
            untile(w);
        } else {
            m_engine->window_resized(id, toRust(w->frameGeometry()));
        }
        schedule();
    });
    connect(w, &EffectWindow::minimizedChanged, this, [this](EffectWindow *w) {
        m_engine->window_minimized(idFor(w), w->isMinimized());
        schedule();
    });
    connect(w->window(), &Window::outputChanged, this, [this, w] {
        // Sent to another screen (shortcut, window menu). Our own parking moves windows off every
        // screen; those changes don't count.
        const QRectF frame = w->frameGeometry();
        const bool onScreen = std::ranges::any_of(effects->screens(), [&](LogicalOutput *o) {
            return o->geometryF().intersects(frame);
        });
        if (onScreen && !m_userMove.contains(w)) {
            m_engine->window_changed(idFor(w), infoFor(w));
            schedule();
        }
    });
    connect(w->window(), &Window::quickTileModeChanged, this, [this, w] {
        // KWin tiled a docked window (Meta+arrows, or edge snapping): the layout places it instead.
        if (!m_userMove.contains(w) && m_drawn.value(w).mode != Floating) {
            QTimer::singleShot(0, this, [this, w = QPointer<EffectWindow>(w)] {
                if (w && idFor(w)) {
                    untile(w);
                    schedule();
                }
            });
        } else if (!m_userMove.contains(w)) {
            // A floating window may use KWin's tiling: keep it where KWin put it.
            QTimer::singleShot(250, this, [this, w = QPointer<EffectWindow>(w)] {
                if (w && idFor(w)) {
                    m_engine->window_resized(idFor(w), toRust(w->frameGeometry()));
                    schedule();
                }
            });
        }
    });
    connect(w, &EffectWindow::windowFullScreenChanged, this, [this] {
        schedule(); // fullscreen windows are left alone and get their slot back afterwards
    });
    connect(w, &EffectWindow::windowMaximizedStateChanged, this, [this](EffectWindow *w, bool horizontal, bool vertical) {
        if ((horizontal || vertical) && m_drawn.value(w).mode != Floating) {
            // Maximizing a docked window means "this window on its own".
            QTimer::singleShot(0, this, [this, w = QPointer<EffectWindow>(w)] {
                if (w && w->window() && idFor(w)) {
                    w->window()->maximize(MaximizeRestore);
                    frameWindow(w);
                }
            });
        }
        schedule();
    });
    connect(w, &EffectWindow::windowDesktopsChanged, this, [this](EffectWindow *w) {
        if (!isArrangeable(w)) {
            untrack(w);
            return;
        }
        m_engine->window_changed(idFor(w), infoFor(w));
        schedule();
    });
    schedule();
}

void FractalEffect::untile(EffectWindow *w)
{
    // KWin's own tiling (edge snapping, Meta+arrows) would keep re-applying its tile geometry:
    // for windows the layout places, the layout wins.
    if (w->window() && w->window()->quickTileMode() != QuickTileMode()) {
        w->window()->setQuickTileModeAtCurrentPosition(QuickTileMode());
    }
}

bool FractalEffect::leaveAlone(EffectWindow *w) const
{
    return m_userMove.contains(w) || w->isFullScreen() || (w->window() && w->window()->maximizeMode() != MaximizeRestore);
}

void FractalEffect::untrack(EffectWindow *w)
{
    if (w->isDock()) {
        QTimer::singleShot(0, this, &FractalEffect::syncOutputs);
    }
    const auto it = m_ids.find(w);
    if (it == m_ids.end()) {
        return;
    }
    m_engine->window_removed(*it);
    m_windows.remove(*it);
    m_ids.erase(it);
    m_drawn.remove(w);
    m_userMove.remove(w);
    m_grabOffset.remove(w);
    m_lastDragPoint.remove(w);
    if (m_redirected.remove(w)) {
        unredirect(w);
    }
    disconnect(w, nullptr, this, nullptr);
    schedule();
}

void FractalEffect::syncOutputs()
{
    static QStringList known;
    QStringList now;
    for (LogicalOutput *output : effects->screens()) {
        const QRectF area = effects->clientArea(MaximizeArea, output, effects->currentDesktop());
        m_engine->set_output(rs(output->name()), toRust(area));
        qCDebug(FRACTAL) << "output" << output->name() << "area" << area;
        now.append(output->name());
    }
    for (const QString &gone : std::as_const(known)) {
        if (!now.contains(gone)) {
            m_engine->remove_output(rs(gone));
            m_overlayScenes.remove(gone);
            m_overlayModels.remove(gone);
        }
    }
    known = now;
    schedule();
}

void FractalEffect::frameWindow(EffectWindow *w)
{
    if (!w || !idFor(w)) {
        return;
    }
    effects->activateWindow(w);
    m_engine->window_activated(idFor(w));
    command(QStringLiteral("frame-window"));
}

void FractalEffect::tearOff(quint64 id, const QPointF &pos)
{
    EffectWindow *w = windowFor(id);
    if (!w || !w->window()) {
        return;
    }
    const fractal::Rect frame = m_engine->tear_off(id, fractal::Point{pos.x(), pos.y()});
    if (frame.w <= 0) {
        return;
    }
    apply(); // puts it under the pointer
    effects->activateWindow(w);
    w->window()->performMousePressCommand(Options::MouseMove, pos);
}

bool FractalEffect::touchTearOff(quint64 id, const QPointF &pos)
{
    EffectWindow *w = windowFor(id);
    if (!w || !w->window()) {
        return false;
    }
    const fractal::Rect frame = m_engine->tear_off(id, fractal::Point{pos.x(), pos.y()});
    if (frame.w <= 0) {
        return false;
    }
    apply();
    effects->activateWindow(w);
    // KWin moves windows by touch only from their title bar, so this drag is ours to drive.
    m_touchDrag = w;
    m_touchDragOffset = pos - QPointF(frame.x, frame.y);
    m_userMove.insert(w, true);
    m_engine->drag_start(id);
    touchDragMove(pos);
    return true;
}

void FractalEffect::touchDragMove(const QPointF &pos)
{
    if (!m_touchDrag || !m_touchDrag->window()) {
        return;
    }
    setLastTouch(pos);
    const QRectF frame = m_touchDrag->frameGeometry();
    m_touchDrag->window()->moveResize(RectF(QRectF(pos - m_touchDragOffset, frame.size())));
    m_engine->drag_move(idFor(m_touchDrag), fractal::Point{pos.x(), pos.y()}, nowMs());
    schedule();
}

void FractalEffect::touchDragEnd(const QPointF &pos)
{
    EffectWindow *w = m_touchDrag;
    m_touchDrag = nullptr;
    if (!w || !w->window()) {
        return;
    }
    const quint64 id = idFor(w);
    m_engine->window_changed(id, infoFor(w));
    m_engine->drag_end(id, fractal::Point{pos.x(), pos.y()}, nowMs());
    m_userMove.remove(w);
    schedule();
}

// ------------------------------------------------------------------ applying engine output

void FractalEffect::schedule()
{
    if (m_scheduled) {
        return;
    }
    m_scheduled = true;
    QTimer::singleShot(0, this, [this] {
        m_scheduled = false;
        apply();
    });
}

void FractalEffect::apply()
{
    for (const fractal::WindowOut &out : m_engine->windows_out()) {
        EffectWindow *w = windowFor(out.id);
        if (!w || !w->window()) {
            continue;
        }
        m_drawn.insert(w, Drawn{toQt(out.visual), toQt(out.real), out.mode});
        const QRectF frame = w->frameGeometry();
        const QRectF visual = toQt(out.visual);
        const bool transformed = !leaveAlone(w) && (out.mode == Scaled || out.mode == Live || out.mode == Floating)
            && (std::abs(visual.x() - frame.x()) > 0.5 || std::abs(visual.y() - frame.y()) > 0.5
                || std::abs(visual.width() - frame.width()) > 0.5 || std::abs(visual.height() - frame.height()) > 0.5);
        // Offscreen textures need OpenGL compositing (software compositing has no GL context).
        const bool canRedirect = effects->isOpenGLCompositing();
        if (transformed && canRedirect && !m_redirected.contains(w)) {
            redirect(w);
            m_redirected.insert(w);
        } else if (!transformed && m_redirected.remove(w)) {
            unredirect(w);
        }
        if (leaveAlone(w)) {
            continue;
        }
        // Re-place windows KWin moved behind our back (e.g. when panels change). Only the position
        // counts: clients may round their size (terminals snap to character cells).
        const bool displaced = std::abs(frame.x() - out.real.x) > 1 || std::abs(frame.y() - out.real.y) > 1;
        if (out.moved || displaced) {
            w->window()->moveResize(RectF(toQt(out.real)));
        }
    }
    if (const quint64 id = m_engine->take_activation()) {
        if (EffectWindow *w = windowFor(id); w && w != effects->activeWindow()) {
            effects->activateWindow(w);
        }
    }
    m_animating = m_engine->animating();
    if (m_saveTimer && m_engine->revision() != m_savedRevision && !m_saveTimer->isActive()) {
        m_saveTimer->start();
    }
    updateOverlays();
    effects->addRepaintFull();
}

void FractalEffect::updateOverlays()
{
    QHash<QString, QVariantList> models;
    for (const fractal::Overlay &o : m_engine->overlays()) {
        QVariantMap item{
            {QStringLiteral("kind"), int(o.kind)},
            {QStringLiteral("x"), o.rect.x},
            {QStringLiteral("y"), o.rect.y},
            {QStringLiteral("w"), o.rect.w},
            {QStringLiteral("h"), o.rect.h},
        };
        if (EffectWindow *w = windowFor(o.window)) {
            item[QStringLiteral("title")] = w->caption();
            item[QStringLiteral("icon")] = w->icon().name();
        }
        QVariantList tabs;
        for (quint64 id : o.windows) {
            if (EffectWindow *w = windowFor(id)) {
                tabs.append(QVariantMap{
                    {QStringLiteral("title"), w->caption()},
                    {QStringLiteral("icon"), w->icon().name()},
                    {QStringLiteral("selected"), id == o.window},
                });
            }
        }
        item[QStringLiteral("tabs")] = tabs;
        QVariantList parts;
        for (const fractal::Rect &r : o.rects) {
            parts.append(QVariantMap{{QStringLiteral("x"), r.x}, {QStringLiteral("y"), r.y}, {QStringLiteral("w"), r.w}, {QStringLiteral("h"), r.h}});
        }
        item[QStringLiteral("parts")] = parts;
        models[str(o.output)].append(item);
    }

    for (LogicalOutput *output : effects->screens()) {
        const QString name = output->name();
        const QVariantList model = models.value(name);
        if (model == m_overlayModels.value(name)) {
            continue;
        }
        m_overlayModels.insert(name, model);
        std::shared_ptr<OffscreenQuickScene> &scene = m_overlayScenes[name];
        if (!scene) {
            scene = std::make_shared<OffscreenQuickScene>();
            scene->setSource(QUrl(QStringLiteral("qrc:/fractal/Overlays.qml")));
            connect(scene.get(), &OffscreenQuickView::repaintNeeded, this, [scene = scene.get()] {
                effects->addRepaint(scene->geometry());
            });
            scene->show();
        }
        const QRect geometry = output->geometry();
        scene->setGeometry(geometry);
        if (QQuickItem *root = scene->rootItem()) {
            // The engine works in global coordinates; the scene in its output's.
            QVariantList local;
            for (QVariant v : model) {
                QVariantMap m = v.toMap();
                m[QStringLiteral("x")] = m.value(QStringLiteral("x")).toDouble() - geometry.x();
                m[QStringLiteral("y")] = m.value(QStringLiteral("y")).toDouble() - geometry.y();
                // Group tiles: their parts relative to the tile.
                QVariantList parts;
                for (const QVariant &p : m.value(QStringLiteral("parts")).toList()) {
                    QVariantMap part = p.toMap();
                    part[QStringLiteral("x")] = part.value(QStringLiteral("x")).toDouble() - v.toMap().value(QStringLiteral("x")).toDouble();
                    part[QStringLiteral("y")] = part.value(QStringLiteral("y")).toDouble() - v.toMap().value(QStringLiteral("y")).toDouble();
                    parts.append(part);
                }
                m[QStringLiteral("parts")] = parts;
                local.append(m);
            }
            root->setProperty("overlays", local);
        }
        effects->addRepaint(geometry);
    }
}

// ------------------------------------------------------------------ painting

bool FractalEffect::isActive() const
{
    return !m_ids.isEmpty();
}

void FractalEffect::prePaintScreen(ScreenPrePaintData &data, std::chrono::milliseconds presentTime)
{
    if (m_animating) {
        const auto dt = m_lastPresent.count() ? std::clamp<qint64>((presentTime - m_lastPresent).count(), 0, 100) : 16;
        m_engine->tick(double(dt));
        apply();
    }
    m_lastPresent = presentTime;
    m_overlayDrawn.clear();
    m_overlayAnchor.clear();
    for (EffectWindow *w : effects->stackingOrder()) {
        const auto it = m_drawn.constFind(w);
        if (it != m_drawn.constEnd() && !leaveAlone(w) && (it->mode == Live || it->mode == Scaled) && w->screen()) {
            m_overlayAnchor.insert(w->screen()->name(), w); // higher windows overwrite lower ones
        }
    }
    data.mask |= PAINT_SCREEN_WITH_TRANSFORMED_WINDOWS;
    data.paint = Region::infinite();
    effects->prePaintScreen(data, presentTime);
}

void FractalEffect::paintScreen(const RenderTarget &renderTarget, const RenderViewport &viewport, int mask, const Region &deviceRegion, LogicalOutput *screen)
{
    effects->paintScreen(renderTarget, viewport, mask, deviceRegion, screen);
    if (!screen) {
        return;
    }
    // Normally drawn inside paintWindow; this covers outputs with no tiled window to anchor to.
    paintOverlay(renderTarget, viewport, screen->name());
}

void FractalEffect::paintOverlay(const RenderTarget &renderTarget, const RenderViewport &viewport, const QString &output)
{
    if (m_overlayDrawn.contains(output)) {
        return;
    }
    m_overlayDrawn.insert(output);
    const auto scene = m_overlayScenes.value(output);
    if (scene && !m_overlayModels.value(output).isEmpty()) {
        effects->renderOffscreenQuickView(renderTarget, viewport, scene.get());
    }
}

void FractalEffect::postPaintScreen()
{
    if (m_animating) {
        effects->addRepaintFull();
    } else {
        m_lastPresent = std::chrono::milliseconds(0);
    }
    effects->postPaintScreen();
}

void FractalEffect::prePaintWindow(RenderView *view, EffectWindow *w, WindowPrePaintData &data, std::chrono::milliseconds presentTime)
{
    const auto it = m_drawn.constFind(w);
    if (it != m_drawn.constEnd() && !leaveAlone(w)) {
        // Transformed windows paint wherever their visual rect is, not where they really are.
        data.setTransformed();
        data.devicePaint = Region::infinite();
    }
    effects->prePaintWindow(view, w, data, presentTime);
}

void FractalEffect::paintWindow(const RenderTarget &renderTarget, const RenderViewport &viewport, EffectWindow *w, int mask, const Region &deviceRegion, WindowPaintData &data)
{
    paintWindowContent(renderTarget, viewport, w, mask, deviceRegion, data);
    if (w->screen() && m_overlayAnchor.value(w->screen()->name()) == w) {
        paintOverlay(renderTarget, viewport, w->screen()->name());
    }
}

void FractalEffect::paintWindowContent(const RenderTarget &renderTarget, const RenderViewport &viewport, EffectWindow *w, int mask, const Region &deviceRegion, WindowPaintData &data)
{
    const auto it = m_drawn.constFind(w);
    if (it == m_drawn.constEnd() || leaveAlone(w)) {
        effects->paintWindow(renderTarget, viewport, w, mask, deviceRegion, data);
        return;
    }
    if (it->mode == Hidden || it->mode == Icon) {
        return; // Icon cards are drawn by the overlay.
    }
    const QRectF frame = w->frameGeometry();
    const QRectF visual = it->visual;
    if (frame.width() > 0 && frame.height() > 0
        && (std::abs(visual.x() - frame.x()) > 0.5 || std::abs(visual.y() - frame.y()) > 0.5
            || std::abs(visual.width() - frame.width()) > 0.5 || std::abs(visual.height() - frame.height()) > 0.5)) {
        qreal sx = visual.width() / frame.width();
        qreal sy = visual.height() / frame.height();
        QPointF at = visual.topLeft();
        // A live window whose app refused the size it was given (fixed-size popups, dialogs) is
        // treated the same way. Small differences are normal: terminals snap to character cells.
        const bool refused = it->mode == Live
            && (std::abs(frame.width() - it->real.width()) > 1.5 || std::abs(frame.height() - it->real.height()) > 1.5);
        if (it->mode == Scaled || refused) {
            // A window too small for its slot keeps its own shape: fitted and centred, not stretched
            // (the app may not take the slot's shape, e.g. fixed-width calculators).
            sx = sy = std::min(sx, sy);
            at += QPointF(visual.width() - frame.width() * sx, visual.height() - frame.height() * sy) / 2;
        }
        data.setXScale(data.xScale() * sx);
        data.setYScale(data.yScale() * sy);
        data.setXTranslation(data.xTranslation() + at.x() - frame.x());
        data.setYTranslation(data.yTranslation() + at.y() - frame.y());
        // The region we're handed is where the window is, untransformed: don't clip to it.
        effects->paintWindow(renderTarget, viewport, w, mask | PAINT_WINDOW_TRANSFORMED, Region::infinite(), data);
        return;
    }
    effects->paintWindow(renderTarget, viewport, w, mask, deviceRegion, data);
}

// ------------------------------------------------------------------ D-Bus

bool FractalEffect::command(const QString &verb, const QString &arg)
{
    const bool ok = m_engine->command(rs(verb), rs(arg), pointer());
    if (ok && verb == QLatin1String("split-new")) {
        QProcess::startDetached(QStringLiteral("dolphin"), {QStringLiteral("--new-window")});
    }
    schedule();
    return ok;
}

void FractalEffect::toggleFloat()
{
    if (const quint64 id = idFor(effects->activeWindow())) {
        m_engine->toggle_float(id);
        schedule();
    }
}

bool FractalEffect::dontArrange()
{
    EffectWindow *w = effects->activeWindow();
    if (!w || !w->window()) {
        return false;
    }
    const bool excluded = m_engine->toggle_excluded(rs(w->window()->resourceClass()));
    QStringList apps;
    for (const rust::String &app : m_engine->excluded_apps()) {
        apps.append(str(app));
    }
    KConfigGroup group = KSharedConfig::openConfig(QStringLiteral("kwinrc"))->group(QLatin1String(ConfigGroup));
    group.writeEntry("ExcludedApps", apps);
    group.sync();
    schedule();
    return excluded;
}

QString FractalEffect::dumpState() const
{
    QJsonDocument engine = QJsonDocument::fromJson(QByteArray::fromStdString(std::string(m_engine->debug_state())));
    QJsonObject state = engine.object();
    QJsonArray windows;
    for (auto it = m_windows.cbegin(); it != m_windows.cend(); ++it) {
        const QRectF g = it.value()->frameGeometry();
        const Drawn drawn = m_drawn.value(it.value());
        windows.append(QJsonObject{
            {QStringLiteral("id"), qint64(it.key())},
            {QStringLiteral("class"), it.value()->windowClass()},
            {QStringLiteral("frame"), QJsonArray{g.x(), g.y(), g.width(), g.height()}},
            {QStringLiteral("visual"), QJsonArray{drawn.visual.x(), drawn.visual.y(), drawn.visual.width(), drawn.visual.height()}},
            {QStringLiteral("mode"), int(drawn.mode)},
        });
    }
    state[QStringLiteral("kwin")] = windows;
    const QPointF cursor = effects->cursorPos();
    state[QStringLiteral("cursor")] = QJsonArray{cursor.x(), cursor.y()};
    QJsonArray overlays;
    for (const fractal::Overlay &o : m_engine->overlays()) {
        overlays.append(QJsonObject{{QStringLiteral("kind"), int(o.kind)}, {QStringLiteral("rect"), QJsonArray{o.rect.x, o.rect.y, o.rect.w, o.rect.h}}});
    }
    state[QStringLiteral("overlays")] = overlays;
    return QString::fromUtf8(QJsonDocument(state).toJson(QJsonDocument::Compact));
}

void FractalEffect::testPinch(int phase, double scale, double x, double y)
{
    const fractal::Point at{x, y};
    if (phase == 0) {
        m_engine->pinch_begin(at);
    } else if (phase == 1) {
        m_engine->pinch_update(scale, fractal::Point{0, 0}, at);
    } else {
        m_engine->pinch_end();
    }
    apply();
}

void FractalEffect::testTouch(int phase, int id, double x, double y)
{
    if (phase == 0) {
        m_filter->touchDownAt(id, QPointF(x, y));
    } else if (phase == 1) {
        m_filter->touchMotionAt(id, QPointF(x, y));
    } else {
        m_filter->touchUpAt(id);
    }
    apply();
}

void FractalEffect::testScroll(double dx, double dy, bool discrete, double x, double y)
{
    m_engine->scroll(fractal::Point{dx, dy}, discrete, fractal::Point{x, y}, nowMs());
    if (!discrete && dx == 0 && dy == 0) {
        m_engine->scroll_end();
    }
    apply();
}

} // namespace KWin
