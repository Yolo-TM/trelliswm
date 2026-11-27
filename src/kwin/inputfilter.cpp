#include "inputfilter.h"
#include "fractaleffect.h"

#include <effect/effecthandler.h>
#include <effect/effectwindow.h>
#include <input_event.h>
#include <touch_input.h>
#include <window.h>

#include <QGuiApplication>
#include <QLineF>
#include <QLoggingCategory>
#include <QStyleHints>

Q_DECLARE_LOGGING_CATEGORY(FRACTAL)

namespace KWin
{

namespace
{
fractal::Point pt(const QPointF &p)
{
    return fractal::Point{p.x(), p.y()};
}

constexpr quint8 HitSeam = 1;
constexpr quint8 HitInert = 2;
constexpr quint8 HitTab = 3;
constexpr quint8 HitGroup = 4;
constexpr quint8 TapDouble = 2;
} // namespace

FractalInputFilter::FractalInputFilter(FractalEffect *effect)
    // Before KWin's global shortcuts: they take every touchscreen touch from the third finger on
    // for KWin's own gestures. After the lock screen and the window switcher.
    : InputEventFilter(InputFilterOrder::TabBox)
    , m_effect(effect)
{
}

bool FractalInputFilter::gestureModifierHeld(Qt::KeyboardModifiers modifiers) const
{
    return (modifiers & ~Qt::KeypadModifier) == m_effect->gestureModifier();
}

EffectWindow *FractalInputFilter::titleBarAt(const QPointF &pos) const
{
    const QList<EffectWindow *> stack = effects->stackingOrder();
    for (auto it = stack.crbegin(); it != stack.crend(); ++it) {
        EffectWindow *w = *it;
        if (!w->isOnCurrentDesktop() || w->isMinimized() || !w->isVisible()) {
            continue;
        }
        if (!w->frameGeometry().contains(pos)) {
            continue;
        }
        if (!m_effect->idFor(w) || !w->window() || w->window()->clientGeometry().contains(pos)) {
            return nullptr;
        }
        return w;
    }
    return nullptr;
}

bool FractalInputFilter::desktopAt(const QPointF &pos) const
{
    const QList<EffectWindow *> stack = effects->stackingOrder();
    for (auto it = stack.crbegin(); it != stack.crend(); ++it) {
        EffectWindow *w = *it;
        if (w->isOnCurrentDesktop() && !w->isMinimized() && w->isVisible() && w->frameGeometry().contains(pos)) {
            return w->isDesktop();
        }
    }
    return true;
}

bool FractalInputFilter::doubleOnTitleBar(const QPointF &pos, double intervalMs)
{
    EffectWindow *w = titleBarAt(pos);
    const double now = m_effect->nowMs();
    if (w && w == m_lastTitleBar && now - m_lastTitleBarAt <= intervalMs) {
        m_lastTitleBar = nullptr;
        m_effect->frameWindow(w);
        return true;
    }
    m_lastTitleBar = w;
    m_lastTitleBarAt = now;
    return false;
}

// ------------------------------------------------------------------ pointer

bool FractalInputFilter::pointerMotion(PointerMotionEvent *event)
{
    m_pointer = event->position;
    fractal::Engine &engine = m_effect->engine();
    if (m_tabPress && QLineF(m_tabPressAt, event->position).length() > 8) {
        // KWin takes over from here with an ordinary window move (and the release with it).
        m_effect->tearOff(std::exchange(m_tabPress, 0), event->position);
        return true;
    }
    if (m_tabPress) {
        return true;
    }
    if (m_marquee) {
        engine.marquee_move(pt(event->position));
        m_effect->schedule();
        return true;
    }
    if (m_seam) {
        engine.seam_move(pt(event->position));
        m_effect->schedule();
        return true;
    }
    return false;
}

bool FractalInputFilter::pointerButton(PointerButtonEvent *event)
{
    fractal::Engine &engine = m_effect->engine();
    const QPointF pos = event->position;
    if (event->button != Qt::LeftButton) {
        return m_marquee || m_seam;
    }
    if (event->state == PointerButtonState::Released) {
        if (m_tabPress) {
            engine.select_tab(std::exchange(m_tabPress, 0));
            m_effect->schedule();
            return true;
        }
        if (m_marquee) {
            m_marquee = false;
            engine.marquee_end(true);
        } else if (m_seam) {
            m_seam = false;
            engine.seam_end();
        } else if (!m_swallowRelease) {
            return false;
        }
        m_swallowRelease = false;
        m_effect->schedule();
        return true;
    }

    // Gesture modifier + Shift: draw a rectangle to zoom to.
    if (gestureModifierHeld(event->modifiersRelevantForShortcuts & ~Qt::ShiftModifier)
        && (event->modifiersRelevantForShortcuts & Qt::ShiftModifier)) {
        m_marquee = engine.marquee_begin(pt(pos));
        m_effect->schedule();
        return m_marquee;
    }
    const fractal::HitResult hit = engine.hit_test(pt(pos), false);
    if (hit.kind == HitSeam && engine.seam_begin(pt(pos), false)) {
        m_seam = true;
        return true;
    }
    if (hit.kind == HitGroup) {
        engine.frame_group(hit.node);
        m_swallowRelease = true;
        m_effect->schedule();
        return true;
    }
    if (hit.kind == HitInert) {
        engine.frame_inert(hit.window);
        m_swallowRelease = true;
        m_effect->schedule();
        return true;
    }
    if (hit.kind == HitTab) {
        // A click switches tabs; dragging tears the tab off (decided on motion / release).
        m_tabPress = hit.window;
        m_tabPressAt = pos;
        return true;
    }
    if (doubleOnTitleBar(pos, QGuiApplication::styleHints()->mouseDoubleClickInterval())) {
        m_swallowRelease = true;
        return true;
    }
    return false;
}

bool FractalInputFilter::pointerAxis(PointerAxisEvent *event)
{
    const bool held = gestureModifierHeld(event->modifiersRelevantForGlobalShortcuts);
    if (!held && !(m_effect->gesturesWithoutModifier() && desktopAt(event->position))) {
        return false;
    }
    const bool discrete = event->source == PointerAxisSource::Wheel;
    const fractal::Point delta = event->orientation == Qt::Vertical ? fractal::Point{0, event->delta} : fractal::Point{event->delta, 0};
    fractal::Engine &engine = m_effect->engine();
    if (!discrete && event->delta == 0) {
        engine.scroll_end(); // fingers lifted
    } else {
        engine.scroll(delta, discrete, pt(event->position), m_effect->nowMs());
    }
    m_effect->schedule();
    return true;
}

bool FractalInputFilter::keyboardKey(KeyboardKeyEvent *event)
{
    if (m_marquee && event->key == Qt::Key_Escape && event->state == KeyboardKeyState::Pressed) {
        m_marquee = false;
        m_effect->engine().marquee_end(false);
        m_effect->schedule();
        return true;
    }
    return false;
}

// ------------------------------------------------------------------ touchpad

bool FractalInputFilter::pinchGestureBegin(PointerPinchGestureBeginEvent *event)
{
    if (event->fingerCount != 2) {
        return false;
    }
    const QPointF pos = effects->cursorPos();
    const bool held = gestureModifierHeld(input()->modifiersRelevantForGlobalShortcuts());
    if (!held && !(m_effect->gesturesWithoutModifier() && desktopAt(pos))) {
        return false;
    }
    m_pinch = m_effect->engine().pinch_begin(pt(pos));
    return m_pinch;
}

bool FractalInputFilter::pinchGestureUpdate(PointerPinchGestureUpdateEvent *event)
{
    if (!m_pinch) {
        return false;
    }
    m_effect->engine().pinch_update(event->scale, pt(event->delta), pt(effects->cursorPos()));
    m_effect->schedule();
    return true;
}

bool FractalInputFilter::pinchGestureEnd(PointerPinchGestureEndEvent *)
{
    if (!std::exchange(m_pinch, false)) {
        return false;
    }
    m_effect->engine().pinch_end();
    m_effect->schedule();
    return true;
}

bool FractalInputFilter::pinchGestureCancelled(PointerPinchGestureCancelEvent *)
{
    if (!std::exchange(m_pinch, false)) {
        return false;
    }
    m_effect->engine().pinch_end();
    m_effect->schedule();
    return true;
}

// ------------------------------------------------------------------ touchscreen

bool FractalInputFilter::touchDown(TouchDownEvent *event)
{
    return touchDownAt(event->id, event->pos);
}

bool FractalInputFilter::touchMotion(TouchMotionEvent *event)
{
    return touchMotionAt(event->id, event->pos);
}

bool FractalInputFilter::touchUp(TouchUpEvent *event)
{
    return touchUpAt(event->id);
}

bool FractalInputFilter::touchDownAt(qint32 id, const QPointF &pos)
{
    qCDebug(FRACTAL) << "touch down" << id << pos << "claimed" << m_effect->engine().touch_claimed();
    m_effect->setLastTouch(pos);
    fractal::Engine &engine = m_effect->engine();
    const bool wasClaimed = engine.touch_claimed();
    if (engine.touch_down(id, pt(pos), m_effect->nowMs())) {
        if (!wasClaimed) {
            // A camera gesture takes over: from here every event of this touch sequence is ours.
            // (The app is told to cancel once the gesture ends: cancelling now would make KWin
            // drop the rest of the sequence before we see it.)
            m_tapTargets.clear();
            m_tapGroups.clear();
            m_touchSeam = -1;
        }
        m_effect->schedule();
        return true;
    }
    if (m_touchSeam >= 0 || m_tapTargets.contains(id) || m_tapGroups.contains(id)) {
        return true;
    }
    const fractal::HitResult hit = engine.hit_test(pt(pos), true);
    if (hit.kind == HitSeam && engine.seam_begin(pt(pos), true)) {
        m_touchSeam = id;
        return true;
    }
    if (hit.kind == HitGroup) {
        m_tapGroups.insert(id, QString::fromUtf8(hit.node.data(), int(hit.node.size())));
        return true;
    }
    if (hit.kind == HitInert || hit.kind == HitTab) {
        if (hit.kind == HitTab) {
            m_tabTouchStart.insert(id, pos);
        }
        m_tapTargets.insert(id, hit.window);
        return true;
    }
    if (doubleOnTitleBar(pos, 400)) {
        m_tapTargets.insert(id, 0);
        return true;
    }
    return false;
}

bool FractalInputFilter::touchMotionAt(qint32 id, const QPointF &pos)
{
    qCDebug(FRACTAL) << "touch motion" << id << pos;
    m_effect->setLastTouch(pos);
    fractal::Engine &engine = m_effect->engine();
    if (engine.touch_motion(id, pt(pos))) {
        m_effect->schedule();
        return true;
    }
    if (id == m_touchSeam) {
        engine.seam_move(pt(pos));
        m_effect->schedule();
        return true;
    }
    if (id == m_touchDragId) {
        m_touchDragPos = pos;
        m_effect->touchDragMove(pos);
        return true;
    }
    // A finger on a tab that moves tears the tab off and drags it.
    if (m_tabTouchStart.contains(id) && QLineF(m_tabTouchStart.value(id), pos).length() > 12) {
        m_tabTouchStart.remove(id);
        const quint64 window = m_tapTargets.take(id);
        if (m_effect->touchTearOff(window, pos)) {
            m_touchDragId = id;
            m_touchDragPos = pos;
        }
        return true;
    }
    return m_tapTargets.contains(id) || m_tapGroups.contains(id);
}

bool FractalInputFilter::touchUpAt(qint32 id)
{
    qCDebug(FRACTAL) << "touch up" << id;
    fractal::Engine &engine = m_effect->engine();
    m_tabTouchStart.remove(id);
    if (id == m_touchDragId) {
        m_touchDragId = -1;
        engine.touch_up(id, m_effect->nowMs()); // the gesture tracker still needs to see the lift
        m_effect->touchDragEnd(m_touchDragPos);
        return true;
    }
    const fractal::TouchUp up = engine.touch_up(id, m_effect->nowMs());
    if (up.swallow) {
        // The camera gesture ends with the first lift: now the app forgets the fingers it saw go
        // down (no motion reached it, so nothing happens there), and KWin drops the remaining
        // lifts, so the gesture tracker is reset here too.
        engine.touch_cancel();
        if (TouchInputRedirection *touch = input()->touch()) {
            touch->cancel();
        }
        m_effect->schedule();
        return true;
    }
    if (id == m_touchSeam) {
        m_touchSeam = -1;
        engine.seam_end();
        m_effect->schedule();
        return true;
    }
    if (m_tapGroups.contains(id)) {
        const QString group = m_tapGroups.take(id);
        if (up.tap) {
            const QByteArray utf8 = group.toUtf8();
            engine.frame_group(rust::Str(utf8.constData(), size_t(utf8.size())));
        }
        m_effect->schedule();
        return true;
    }
    if (m_tapTargets.contains(id)) {
        const quint64 window = m_tapTargets.take(id);
        if (window && up.tap) {
            const fractal::HitResult hit = engine.hit_test(up.at, true);
            if (hit.kind == HitTab) {
                engine.select_tab(window);
            } else {
                engine.frame_inert(window);
            }
        }
        m_effect->schedule();
        return true;
    }
    Q_UNUSED(TapDouble);
    return false;
}

bool FractalInputFilter::touchCancel()
{
    m_effect->engine().touch_cancel();
    if (m_touchSeam >= 0) {
        m_touchSeam = -1;
        m_effect->engine().seam_end();
    }
    m_tapTargets.clear();
    m_tapGroups.clear();
    m_effect->schedule();
    return false;
}

} // namespace KWin
