// The "Fractal" settings page (System Settings ▸ Window Management ▸ Desktop Effects ▸ Fractal ▸
// Configure). Writes kwinrc [Effect-kwin_effect_fractal] and asks KWin to reload the effect.

#include <KCModule>
#include <KConfigGroup>
#include <KPluginFactory>
#include <KSharedConfig>

#include <QCheckBox>
#include <QComboBox>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDir>
#include <QFile>
#include <QFormLayout>
#include <QLabel>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QSpinBox>
#include <QStandardPaths>

namespace
{
constexpr auto Group = "Effect-kwin_effect_fractal";

struct Defaults {
    static constexpr int gap = 8;
    static constexpr bool dockNewWindows = true;
    static constexpr int touchFingers = 3;
    static constexpr int tabHoldMs = 450;
    static constexpr int layoutMs = 460;
    static constexpr bool gesturesWithoutModifier = false;
    static constexpr bool showTrayIcon = true;
};
} // namespace

class FractalConfig : public KCModule
{
    Q_OBJECT

public:
    FractalConfig(QObject *parent, const KPluginMetaData &data)
        : KCModule(parent, data)
    {
        auto *form = new QFormLayout(widget());

        m_dock = new QCheckBox(QStringLiteral("Dock new windows beside the active one"));
        form->addRow(QStringLiteral("New windows:"), m_dock);

        m_gap = new QSpinBox;
        m_gap->setRange(0, 64);
        m_gap->setSuffix(QStringLiteral(" px"));
        form->addRow(QStringLiteral("Gap between windows:"), m_gap);

        m_layoutMs = new QSpinBox;
        m_layoutMs->setRange(0, 2000);
        m_layoutMs->setSingleStep(20);
        m_layoutMs->setSuffix(QStringLiteral(" ms"));
        m_layoutMs->setSpecialValueText(QStringLiteral("No animation"));
        form->addRow(QStringLiteral("Layout animation:"), m_layoutMs);

        m_tabHold = new QSpinBox;
        m_tabHold->setRange(100, 3000);
        m_tabHold->setSingleStep(50);
        m_tabHold->setSuffix(QStringLiteral(" ms"));
        form->addRow(QStringLiteral("Pause to make a tab group:"), m_tabHold);

        m_modifier = new QComboBox;
        m_modifier->addItem(QStringLiteral("Meta"), QStringLiteral("Meta"));
        m_modifier->addItem(QStringLiteral("Alt"), QStringLiteral("Alt"));
        m_modifier->addItem(QStringLiteral("Ctrl"), QStringLiteral("Ctrl"));
        form->addRow(QStringLiteral("Gesture modifier (pinch, scroll, rectangle):"), m_modifier);

        m_bare = new QCheckBox(QStringLiteral("Pinch and scroll over the bare desktop without the modifier"));
        form->addRow(QString(), m_bare);

        m_fingers = new QSpinBox;
        m_fingers->setRange(2, 5);
        m_fingers->setSuffix(QStringLiteral(" fingers"));
        form->addRow(QStringLiteral("Touchscreen camera gestures:"), m_fingers);

        m_tray = new QCheckBox(QStringLiteral("Show an icon in the system tray"));
        form->addRow(QStringLiteral("Tray:"), m_tray);

        m_excluded = new QPlainTextEdit;
        m_excluded->setPlaceholderText(QStringLiteral("One app id per line, as shown by \"Don't Arrange\" (e.g. org.kde.kcalc)"));
        m_excluded->setMaximumHeight(110);
        form->addRow(QStringLiteral("Don't arrange these apps:"), m_excluded);

        auto *forget = new QPushButton(QIcon::fromTheme(QStringLiteral("edit-clear-history")), QStringLiteral("Forget Saved Layouts"));
        forget->setToolTip(QStringLiteral("Layouts restored at login are forgotten; the current one is saved again as you change it."));
        connect(forget, &QPushButton::clicked, this, [] {
            QFile::remove(QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation) + QStringLiteral("/kwin-fractal/state.json"));
        });
        form->addRow(QStringLiteral("Saved layouts:"), forget);

        auto *hint = new QLabel(QStringLiteral("Keyboard shortcuts are under System Settings ▸ Keyboard ▸ Shortcuts ▸ KWin (\"Fractal: …\")."));
        hint->setWordWrap(true);
        form->addRow(hint);

        const auto changed = [this] {
            setNeedsSave(true);
        };
        for (QCheckBox *b : {m_dock, m_bare, m_tray}) {
            connect(b, &QCheckBox::toggled, this, changed);
        }
        for (QSpinBox *s : {m_gap, m_layoutMs, m_tabHold, m_fingers}) {
            connect(s, &QSpinBox::valueChanged, this, changed);
        }
        connect(m_modifier, &QComboBox::currentIndexChanged, this, changed);
        connect(m_excluded, &QPlainTextEdit::textChanged, this, changed);
    }

    void load() override
    {
        const KConfigGroup g = group();
        m_dock->setChecked(g.readEntry("DockNewWindows", Defaults::dockNewWindows));
        m_gap->setValue(g.readEntry("Gap", Defaults::gap));
        m_layoutMs->setValue(g.readEntry("LayoutMs", Defaults::layoutMs));
        m_tabHold->setValue(g.readEntry("TabHoldMs", Defaults::tabHoldMs));
        m_modifier->setCurrentIndex(std::max(0, m_modifier->findData(g.readEntry("GestureModifier", QStringLiteral("Meta")))));
        m_bare->setChecked(g.readEntry("GesturesWithoutModifier", Defaults::gesturesWithoutModifier));
        m_fingers->setValue(g.readEntry("TouchFingers", Defaults::touchFingers));
        m_tray->setChecked(g.readEntry("ShowTrayIcon", Defaults::showTrayIcon));
        m_excluded->setPlainText(g.readEntry("ExcludedApps", QStringList{QStringLiteral("kwin_fractal_config")}).join(QLatin1Char('\n')));
        setNeedsSave(false);
    }

    void save() override
    {
        KConfigGroup g = group();
        g.writeEntry("DockNewWindows", m_dock->isChecked());
        g.writeEntry("Gap", m_gap->value());
        g.writeEntry("LayoutMs", m_layoutMs->value());
        g.writeEntry("TabHoldMs", m_tabHold->value());
        g.writeEntry("GestureModifier", m_modifier->currentData().toString());
        g.writeEntry("GesturesWithoutModifier", m_bare->isChecked());
        g.writeEntry("TouchFingers", m_fingers->value());
        g.writeEntry("ShowTrayIcon", m_tray->isChecked());
        QStringList apps;
        for (const QString &line : m_excluded->toPlainText().split(QLatin1Char('\n'))) {
            if (!line.trimmed().isEmpty()) {
                apps.append(line.trimmed());
            }
        }
        g.writeEntry("ExcludedApps", apps);
        g.sync();

        QDBusMessage reconfigure = QDBusMessage::createMethodCall(QStringLiteral("org.kde.KWin"), QStringLiteral("/Effects"),
                                                                  QStringLiteral("org.kde.kwin.Effects"), QStringLiteral("reconfigureEffect"));
        reconfigure << QStringLiteral("kwin_effect_fractal");
        QDBusConnection::sessionBus().send(reconfigure);
        setNeedsSave(false);
    }

    void defaults() override
    {
        m_dock->setChecked(Defaults::dockNewWindows);
        m_gap->setValue(Defaults::gap);
        m_layoutMs->setValue(Defaults::layoutMs);
        m_tabHold->setValue(Defaults::tabHoldMs);
        m_modifier->setCurrentIndex(0);
        m_bare->setChecked(Defaults::gesturesWithoutModifier);
        m_fingers->setValue(Defaults::touchFingers);
        m_tray->setChecked(Defaults::showTrayIcon);
        m_excluded->setPlainText(QStringLiteral("kwin_fractal_config"));
        setNeedsSave(true);
    }

private:
    static KConfigGroup group()
    {
        return KSharedConfig::openConfig(QStringLiteral("kwinrc"))->group(QLatin1String(Group));
    }

    QCheckBox *m_dock;
    QSpinBox *m_gap;
    QSpinBox *m_layoutMs;
    QSpinBox *m_tabHold;
    QComboBox *m_modifier;
    QCheckBox *m_bare;
    QSpinBox *m_fingers;
    QCheckBox *m_tray;
    QPlainTextEdit *m_excluded;
};

K_PLUGIN_CLASS(FractalConfig)

#include "fractalconfig.moc"
