# kwin-fractal: how to use it

Everything you can do, by input. "Docked" windows sit side by side in the layout; "floating"
windows sit on the **Desktop** (the part of the layout where windows float freely). The
**camera** decides which part of the layout fills the screen: everything, a group, or one window.

Keyboard shortcuts are all rebindable in **System Settings ▸ Keyboard ▸ Shortcuts ▸ KWin**
(they're named "Fractal: …"). The gesture modifier (Meta by default) is set in the effect's
settings.

## Keyboard

| Keys | What it does |
|---|---|
| **Ctrl+Alt+Space** | Show everything; press again to go back to where you were |
| **Ctrl+Alt+↑** | Step out one level (to the group around what you're looking at) |
| **Ctrl+Alt+↓** | Step in one level, toward the mouse pointer |
| **Ctrl+Alt+←** / **→** | Move to the neighbouring space on the left / right |
| **Ctrl+Alt+Shift+↑** / **↓** | Move to the neighbouring space above / below |
| **Ctrl+Alt+[** / **]** | Back / forward through where you've been (like a browser) |
| **Ctrl+Alt+Return** | The focused window on its own; press again to return to exactly where you were |
| **Ctrl+Alt+D** | Hide or show the Desktop (docked windows take its space while it's hidden) |
| **Ctrl+Alt+N** | Split with a new Dolphin window, docked beside the focused one |
| **Ctrl+Alt+F** | Dock the focused window if it floats, float it if it's docked |
| **Ctrl+Alt+A** | Arrange: dock every floating window |
| **Ctrl+Alt+Shift+F** | Float all windows on the Desktop (back to a normal desktop) |
| **Ctrl+Alt+1** … **9** | Go to saved view 1–9 |
| **Ctrl+Alt+Shift+1** … **9** | Save the current view as 1–9 |
| *(unbound)* "Fractal: Don't Arrange the Active App" | Stop (or resume) arranging the focused app's windows; they float |
| **Esc** | Cancel a zoom rectangle being drawn |

Saved views remember windows, not positions: going to a view frames wherever those windows are
now (and does nothing if none of them are left).

## Mouse

### Moving windows (drag by the title bar)

Picking a window up closes the gap it leaves; while you drag, the other windows make room for a
slot showing where it will land.

| Drop it… | Result |
|---|---|
| On the **edge** of a docked window (the outer 28% of that side) | Docks beside it, on that side. Next to a row or column of windows, it joins that row or column |
| On the **gap** between two windows | Docks between them |
| Within **24 px of the screen edge** | Docks beside everything in view, along that whole edge |
| On the **middle** of a window and **pause** (~0.45 s; the slot shows a tab icon) | Joins it as a tab (works across apps) |
| On the **Desktop** | Floats there |
| On the middle of a window without pausing | Goes back where it was |
| On another screen | Joins that screen's layout the same way |

Dragging a window that's in a tab group by its own title bar takes it out of the group.

### Resizing

| Do | Result |
|---|---|
| Drag the **gap** between two docked windows | Resizes both; further windows are pushed along only once their neighbours are at their minimum |
| Drag a docked window's **border** | The same, for the boundary on that side |

Dragging back undoes the pushes.

### Clicks

| Click | Result |
|---|---|
| **Double-click a title bar** (docked window) | That window on its own; again to go back |
| **Maximize button** (docked window) | The same: on its own, instead of a normal maximize |
| A window drawn **scaled down** (too small for the app) | Zooms in until it's usable |
| An **icon card** (a window shown as its app's icon and colour) | Zooms in on it |
| A **group tile** (a group too small to see, drawn as one tile lined with its parts) | Zooms into that group (deeper groups may tile again: click again) |
| A **tab** in a tab strip | Switches to that tab |
| **Drag a tab** out of its strip | Tears it off; it moves with the pointer and drops like any window |

### With the gesture modifier (Meta)

| Do | Result |
|---|---|
| **Meta+Shift + drag** anywhere | Draw a rectangle; on release the camera frames what fits it best. Esc cancels |
| **Meta + mouse wheel** | Step a level: wheel up steps in (toward the pointer), wheel down steps out |

## Touchpad

| Gesture | Result |
|---|---|
| **Meta + two-finger pinch** | Zoom the camera around the pointer (spread = in, pinch = out). On release it settles on the window or group that fits best, which is outlined while you pinch |
| **Meta + two-finger scroll** | Pan the camera; lifting the fingers settles it |

With **"Pinch and scroll over the bare desktop without the modifier"** enabled in the settings,
both work without Meta whenever the pointer is over the wallpaper. Over windows, plain pinch and
scroll always go to the app.

## Touchscreen

| Gesture | Result |
|---|---|
| **Three-finger pinch** | Zoom the camera around the fingers; lifting settles on the best fit |
| **Three-finger drag** | Pan the camera |
| One or two fingers | Go to the apps as usual |
| **Drag a title bar** with a finger | Moves the window; drops dock, tab and float exactly like with the mouse |
| **Drag the gap** between windows | Resizes both, pushing neighbours |
| **Double-tap a title bar** | That window on its own; again to go back |
| **Tap** a scaled-down window, icon card or group tile | Zooms in on it |
| **Tap a tab** | Switches to it |
| **Drag a tab** out of its strip | Tears it off and moves it with your finger |

The number of fingers for camera gestures (3 by default) is in the settings. In tablet mode the
touch targets (gaps, edges, screen border) get larger.

## Tray icon

**Left-click**: show everything (again to go back). **Right-click** menu:

- Show Everything · Back · Forward · Focused Window on Its Own · Hide or Show the Desktop
- Arrange All Windows · Float All Windows on the Desktop · Dock or Float the Active Window
- Don't Arrange *‹app›* (ticked when that app is excluded)
- Go to View ▸ 1–9 (saved ones are enabled) · Save Current View As ▸ 1–9
- Settings…

The icon can be turned off in the settings.

## What happens on its own

| When | What happens |
|---|---|
| A window opens | It docks beside the focused window, splitting along its longer side (or floats, if "Dock new windows" is off or its app is excluded) |
| A window closes | Its space goes to its neighbour |
| A window is minimized / restored | Its neighbours take its space; restoring puts it back in the same place |
| You activate a window that's out of view (task bar, Alt+Tab) | The camera widens to bring it into view |
| A window goes fullscreen | It's left alone, and gets its slot back afterwards |
| KWin snaps a docked window (dragged to the top edge, Meta+arrows, or the maximize button) | Top edge / maximize: that window on its own. Edge tiling and Meta+arrows: undone, the layout keeps it (floating windows may use KWin's tiling freely) |
| A window is sent to another screen or virtual desktop | It joins that screen's or desktop's layout (docked if it was docked) |
| A panel appears, moves or resizes | The layout follows the free screen area |
| KWin restarts / you log in again | Layouts and cameras come back; windows reclaim their places by app (and title). Places of windows that don't come back within 30 s go to their neighbours |
| The effect is turned off | Every window is floated back on screen |

Each screen and each virtual desktop has its own layout and camera.

## Settings

**System Settings ▸ Window Management ▸ Desktop Effects ▸ Fractal ▸ Configure**, or **Settings…** in
the tray menu:

- Dock new windows beside the active one (on) · Gap between windows (8 px)
- Layout animation (460 ms; 0 = none) · Pause to make a tab group (450 ms)
- Gesture modifier (Meta / Alt / Ctrl) · Pinch and scroll over the bare desktop without it (off)
- Touchscreen camera gestures (3 fingers) · Show tray icon (on)
- Don't arrange these apps (one app id per line; the settings dialog itself is in by default)
- Forget saved layouts

## Scripting (D-Bus)

Service `org.kde.KWin`, path `/Fractal`, interface `org.kde.fractal`:

```sh
busctl --user call org.kde.KWin /Fractal org.kde.fractal command ss everything ""
busctl --user call org.kde.KWin /Fractal org.kde.fractal command ss neighbour left
busctl --user call org.kde.KWin /Fractal org.kde.fractal command ss view 3
```

`command(verb, arg)` verbs: `everything`, `zoom-in`, `zoom-out`, `back`, `forward`,
`neighbour` + `left|right|up|down`, `frame-window`, `frame-desktop` (frame the Desktop),
`toggle-desktop`, `view` / `save-view` + `1`–`9`, `arrange`, `float-all`, `split-new`.
Also `toggleFloat()`, `dontArrange()` and `dumpState()` (JSON).
