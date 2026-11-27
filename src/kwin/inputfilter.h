#pragma once

#include <input.h>

#include <QHash>
#include <QPointF>
#include <QPointer>

namespace KWin
{

class EffectWindow;
class FractalEffect;

/// Routes input to the engine before windows see it: touchpad pinch and scroll with the gesture
/// modifier, touchscreen gestures, seam drags, clicks and taps on scaled windows and tabs, the
/// zoom rectangle, and title bar double-click / double-tap. Everything else passes through.
class FractalInputFilter : public InputEventFilter
{
public:
    explicit FractalInputFilter(FractalEffect *effect);

    bool pointerMotion(PointerMotionEvent *event) override;
    bool pointerButton(PointerButtonEvent *event) override;
    bool pointerAxis(PointerAxisEvent *event) override;
    bool keyboardKey(KeyboardKeyEvent *event) override;
    bool pinchGestureBegin(PointerPinchGestureBeginEvent *event) override;
    bool pinchGestureUpdate(PointerPinchGestureUpdateEvent *event) override;
    bool pinchGestureEnd(PointerPinchGestureEndEvent *event) override;
    bool pinchGestureCancelled(PointerPinchGestureCancelEvent *event) override;
    bool touchDown(TouchDownEvent *event) override;
    bool touchMotion(TouchMotionEvent *event) override;
    bool touchUp(TouchUpEvent *event) override;
    bool touchCancel() override;

    // Shared by real events and the D-Bus test hooks.
    bool touchDownAt(qint32 id, const QPointF &pos);
    bool touchMotionAt(qint32 id, const QPointF &pos);
    bool touchUpAt(qint32 id);

private:
    /// The topmost window at `pos` if `pos` is on its title bar (or frame) and it's arranged.
    EffectWindow *titleBarAt(const QPointF &pos) const;
    /// Whether nothing but the desktop is under `pos`.
    bool desktopAt(const QPointF &pos) const;
    bool gestureModifierHeld(Qt::KeyboardModifiers modifiers) const;
    bool doubleOnTitleBar(const QPointF &pos, double intervalMs);

    FractalEffect *m_effect;
    bool m_marquee = false;
    bool m_seam = false;
    bool m_swallowRelease = false;
    bool m_pinch = false;
    QPointF m_pointer;
    /// A press on a tab: a click switches to it, a drag tears it off.
    quint64 m_tabPress = 0;
    QPointF m_tabPressAt;
    qint32 m_touchSeam = -1;
    /// Touches we took (tap targets, double taps): id → window to act on at release (0: none).
    QHash<qint32, quint64> m_tapTargets;
    /// Touches on group tiles: id → group to frame on a tap.
    QHash<qint32, QString> m_tapGroups;
    /// Touches that started on a tab (they tear it off when they move), and the one dragging it.
    QHash<qint32, QPointF> m_tabTouchStart;
    qint32 m_touchDragId = -1;
    QPointF m_touchDragPos;
    QPointer<EffectWindow> m_lastTitleBar;
    double m_lastTitleBarAt = -1e9;
};

} // namespace KWin
