#pragma once

#include <effect/offscreeneffect.h>
#include <effect/offscreenquickview.h>

#include <QElapsedTimer>
#include <QHash>
#include <QSet>
#include <QPointer>
#include <QPointF>
#include <QVariantList>

#include <chrono>
#include <memory>

#include "fractal-core/src/ffi.rs.h"

class QAction;
class QTimer;
class KStatusNotifierItem;

namespace KWin
{

class EffectWindow;
class FractalInputFilter;
class LogicalOutput;

/// Thin shim between KWin and the Rust core (fractal::Engine): it forwards window, input and
/// shortcut events, applies the real geometry the engine computes, draws each window at its
/// visual rect, and renders the overlays (drop previews, tab strips, icon cards) with QML.
class FractalEffect : public OffscreenEffect
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.kde.fractal")

public:
    FractalEffect();
    ~FractalEffect() override;

    void reconfigure(ReconfigureFlags flags) override;
    bool isActive() const override;
    int requestedEffectChainPosition() const override
    {
        return 50;
    }

    void prePaintScreen(ScreenPrePaintData &data, std::chrono::milliseconds presentTime) override;
    void paintScreen(const RenderTarget &renderTarget, const RenderViewport &viewport, int mask, const Region &deviceRegion, LogicalOutput *screen) override;
    void postPaintScreen() override;
    void prePaintWindow(RenderView *view, EffectWindow *w, WindowPrePaintData &data, std::chrono::milliseconds presentTime) override;
    void paintWindow(const RenderTarget &renderTarget, const RenderViewport &viewport, EffectWindow *w, int mask, const Region &deviceRegion, WindowPaintData &data) override;

    fractal::Engine &engine()
    {
        return *m_engine;
    }
    double nowMs() const;
    /// Window under the engine's id, or null.
    EffectWindow *windowFor(quint64 id) const;
    quint64 idFor(EffectWindow *w) const;
    /// The last touch point, for drags started by touch.
    void setLastTouch(const QPointF &p)
    {
        m_lastTouch = p;
        m_lastTouchAt = nowMs();
    }
    bool gesturesWithoutModifier() const
    {
        return m_gesturesWithoutModifier;
    }
    Qt::KeyboardModifiers gestureModifier() const
    {
        return m_gestureModifier;
    }
    /// Apply engine output soon (coalesced to once per event loop turn).
    void schedule();
    /// Frame a docked window alone, from a title bar double-click or double-tap.
    void frameWindow(EffectWindow *w);
    /// Take a window out of its tab group and start moving it with the pointer.
    void tearOff(quint64 id, const QPointF &pos);
    /// The same by touch: tear the tab off and move it with the finger (docking as with a drag).
    bool touchTearOff(quint64 id, const QPointF &pos);
    void touchDragMove(const QPointF &pos);
    void touchDragEnd(const QPointF &pos);

public Q_SLOTS:
    /// A TrellisWM command by name, e.g. "everything", "neighbour" + "left", "view" + "3".
    Q_SCRIPTABLE bool command(const QString &verb, const QString &arg = QString());
    Q_SCRIPTABLE void toggleFloat();
    /// Stop (or resume) arranging the active window's app. Returns whether it's now excluded.
    Q_SCRIPTABLE bool dontArrange();
    /// JSON: the engine's state plus each tracked window's real geometry.
    Q_SCRIPTABLE QString dumpState() const;
    /// Test hooks: synthetic touchpad pinch (phase 0 begin, 1 update, 2 end) and touchscreen
    /// touches (phase 0 down, 1 motion, 2 up), routed through the same paths as real input.
    Q_SCRIPTABLE void testPinch(int phase, double scale, double x, double y);
    Q_SCRIPTABLE void testTouch(int phase, int id, double x, double y);
    Q_SCRIPTABLE void testScroll(double dx, double dy, bool discrete, double x, double y);

private:
    void track(EffectWindow *w);
    void untrack(EffectWindow *w);
    bool isArrangeable(const EffectWindow *w) const;
    fractal::WindowInfo infoFor(EffectWindow *w) const;
    void syncOutputs();
    void apply();
    void updateOverlays();
    void setupShortcuts();
    void loadConfig();
    void setupTray(bool show);
    QPointF dragPoint() const;
    /// Windows the user is moving, or that are fullscreen or maximized: not placed or transformed.
    bool leaveAlone(EffectWindow *w) const;
    /// Undo KWin's quick tiling on a window the layout places.
    void untile(EffectWindow *w);
    /// Arrangements are saved to ~/.local/share/kwin-fractal/state.json and restored at start.
    QString statePath() const;
    void loadState();
    void saveState();
    fractal::Point pointer() const;

    rust::Box<fractal::Engine> m_engine;
    std::unique_ptr<FractalInputFilter> m_filter;
    QHash<EffectWindow *, quint64> m_ids;
    QHash<quint64, EffectWindow *> m_windows;
    quint64 m_nextId = 1;

    struct Drawn {
        QRectF visual;
        /// The frame the window was asked to take (what the layout configured).
        QRectF real;
        quint8 mode = 0;
    };
    QHash<EffectWindow *, Drawn> m_drawn;
    QHash<EffectWindow *, bool> m_userMove;
    /// Where each window being moved was grabbed, relative to its top-left.
    QHash<EffectWindow *, QPointF> m_grabOffset;
    QHash<EffectWindow *, QPointF> m_lastDragPoint;
    /// Windows drawn transformed render through an offscreen texture (no clipping to where they
    /// really are); 1:1 windows paint directly.
    QSet<EffectWindow *> m_redirected;
    bool m_scheduled = false;
    bool m_animating = false;
    std::chrono::milliseconds m_lastPresent{0};
    QElapsedTimer m_clock;
    QPointF m_lastTouch;
    double m_lastTouchAt = -1e9;

    QHash<QString, std::shared_ptr<OffscreenQuickScene>> m_overlayScenes;
    QHash<QString, QVariantList> m_overlayModels;
    /// Overlays (tab strips, icon cards) are drawn right after the topmost tiled window of their
    /// output, so windows stacked above the layout (launcher, popups, floating windows) cover them.
    QHash<QString, EffectWindow *> m_overlayAnchor;
    QSet<QString> m_overlayDrawn;
    void paintWindowContent(const RenderTarget &renderTarget, const RenderViewport &viewport, EffectWindow *w, int mask, const Region &deviceRegion, WindowPaintData &data);
    void paintOverlay(const RenderTarget &renderTarget, const RenderViewport &viewport, const QString &output);

    bool m_gesturesWithoutModifier = false;
    Qt::KeyboardModifiers m_gestureModifier = Qt::MetaModifier;
    QList<QAction *> m_actions;
    quint64 m_savedRevision = 0;
    QPointer<EffectWindow> m_touchDrag;
    QPointF m_touchDragOffset;
    QTimer *m_saveTimer = nullptr;
    KStatusNotifierItem *m_tray = nullptr;
};

} // namespace KWin
