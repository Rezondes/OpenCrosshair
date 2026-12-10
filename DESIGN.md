# Design System: OpenCrosshair (assumed, confirm before shipping)

World: scope glass, illuminated reticles, rangefinder readouts. A precise tool a player tunes between rounds, in a dark room, next to a running game.

Character: a dark instrument panel with one phosphor-green light; calm, exact, nothing decorative.

The tokens live in `src/theme.rs` under the same names; the four lens colours live in `src/render/lens.rs`, which draws them onto the overlay. Take every colour, size, gap, radius, shadow and duration from there.

## Color

Cool gunmetal neutrals: they sit next to a game without glare, and the cool cast keeps the green reading as "lit".

| Token | Hex | Why |
|---|---|---|
| `BG` | `#0E1113` | Window background and title bar; darkest plane |
| `SURFACE` | `#161A1E` | Side panel and cards; one step up |
| `RAISED` | `#1E2328` | Inputs, buttons, hovered rows; the step you can touch |
| `LINE` | `#2A3037` | Hairline for dividers inside a card only |
| `CONTROL` | `#5E6876` | Empty checkbox and radio boxes, slider rails: 3.10:1 on `SURFACE` so they read as controls; the check mark on it (`TEXT`) is 4.67:1 |
| `TEXT` | `#E6EAEE` | Body text, 14.47:1 on `SURFACE` |
| `TEXT_MUTED` | `#8B95A1` | Hints and secondary labels, 6.24:1 on `BG`, 5.21:1 on `RAISED` |
| `ACCENT` | `#4BE38A` | Phosphor green, the reticle's light. Only for "on" and "this one": the active tab indicator, the selected profile, checked and filled controls. 11.42:1 on `BG` |
| `ACCENT_FG` | `#06140C` | Label on an `ACCENT` fill, 11.37:1 |
| `DANGER` | `#FF7A82` | Danger text and icons, 7.54:1 on `BG`; hue 356 deg, 151 deg from the accent (145 deg) |
| `WARNING` | `#F2B84B` | Amber, for a key that several actions share (allowed, only pointed out), 9.77:1 on `SURFACE`, 8.85:1 on `RAISED` |
| `DANGER_FILL` | `#C4313B` | Fill of the one destructive button, white label 5.46:1 |
| `ZOOM_PREVIEW` (render/lens.rs) | `#00C8FF` | On-screen outline of the zoom lens (functional, drawn over games) |
| `INVERT_PREVIEW` (render/lens.rs) | `#FF50C8` | On-screen outline of the inversion lens (functional) |
| `FILTER_PREVIEW` (render/lens.rs) | `#FFC400` | On-screen outline of the filter lens (functional) |
| `MOTION_PREVIEW` (render/lens.rs) | `#8CFF3C` | On-screen outline of the motion lens (functional) |
| `BACKDROP` | black at 59 % | Dims the window behind a modal |
| `PREVIEW_DARK` / `PREVIEW_GRAY` / `PREVIEW_LIGHT` | `#1E2024` / `#808080` / `#E1E1DC` | Preview backdrops that stand in for game scenes, not UI colours |

## Typography

- **Bahnschrift** (`C:\Windows\Fonts\bahnschrift.ttf`): display face for the app name, the tab labels and the sidebar heading. Its DIN shapes are the lettering on optics and rangefinders.
- **Segoe UI** (`segoeui.ttf`) for body, **Segoe UI Semibold** (`seguisb.ttf`) for section titles and buttons. The native Windows text face, so the tool reads as part of the system it sits on.
- **Segoe Fluent Icons** (`SegoeIcons.ttf`, Windows 11) or **Segoe MDL2 Assets** (`segmdl2.ttf`, Windows 10) for icons.
- Bahnschrift's glyphs are shifted down by 16 % of the font size (`BAHNSCHRIFT_Y_OFFSET`): egui centres the line box, and Bahnschrift's box has extra room below the baseline, so its capitals sat about 3 px above icons and the logo on the same row. Measured, not guessed; re-measure if the font changes.
- Loaded from `C:\Windows\Fonts` at startup by `theme::install_fonts`; a missing file falls back to egui's built-in fonts (Ubuntu-Light, Hack), so the app never fails to start over a font.
- Scale (px): 11.5 small / 13.5 body and buttons / 15 card title (Segoe UI Semibold) and sidebar heading (Bahnschrift) / 16 tab labels (Bahnschrift) / 17 app name (Bahnschrift). Contrast lives in the second family and the weight jump, not in size; a settings tool has no hero text.

## Spacing

- Base unit 4 px. Scale: 4 / 8 / 12 / 20 (`SP_1` .. `SP_4`).
- Dense inside a card (8 between rows, 12 between label and control), generous between cards (20) and around the page (20). A settings tool is scanned, so groups must separate at a glance.
- Gaps are effective: egui's 8 px item spacing comes on top of any added space, so 12 is `SP_1` added and 20 between columns is `SP_4` minus the item spacing.
- A card's title row is one control high (28 px) whether or not it holds buttons, then 12 to the body, so every card's first row starts at the same depth.
- Rows of one list (profiles, layers) sit `SP_1` apart, tighter than the rows of a form, so the list reads as one block.
- Form widths: every control in a form grid is `FIELD_W` (210 = `SLIDER_W` 150 + `SP_2` + `VALUE_W` 52) wide, sliders with their value box, text fields and drop-downs alike, so right edges line up down a card. On the Crosshair page the label column is at least `FORM_LABEL_W` (79, the longest English label), so the controls of stacked cards start at one x. Text in those grids wraps at `FIELD_W`, so a long checkbox label stays inside its card.
- A switch with settings of its own (an outline, the spread) stands alone in its row ("Outline | Show"); while it is on, its settings follow in the rows below, their labels indented by 12 and in `TEXT_MUTED`.

## Shape & elevation

- Radii: 6 controls (`R_CONTROL`), 10 cards (`R_CARD`), 8 window and popups (`R_WINDOW`), 99 pills (`R_PILL`, larger than any pill's half height) for the tab indicator and chips.
- Separation language: **shadows**. Cards are `SURFACE` planes lifted by `SHADOW_CARD` (0, 4, blur 16, black 45 %), popups by `SHADOW_POPUP` (0, 8, blur 24, black 55 %). No borders around groups; `LINE` only divides rows inside one card.

## States

- Hover: fill 10 % toward white (`hover_fill`); list rows, tabs and title bar buttons fade it in over `ANIM_FAST`. Filled buttons (`ACCENT`, `DANGER_FILL`) step 14 %, since small steps vanish on a light fill.
- Pressed: fill 10 % toward black (`press_fill`); filled buttons 16 %.
- Pointer: the hand cursor on every clickable element.
- Focus: egui's focus outline in the selection stroke, 1.5 px `ACCENT`.
- Disabled: whole widget at 40 % opacity (egui `disabled_alpha`), except filled buttons: they turn into a `RAISED` plate with a `TEXT_MUTED` label (5.2:1), so a faded fill never carries an unreadable label.
- Selected: `ACCENT` at 16 % over the surface, text stays `TEXT`, plus a 3 px `ACCENT` bar on the leading edge for list rows.

## Status and badges

- Success: `ACCENT` text on `ACCENT` 12 % over `SURFACE` (`#1C322B`), 8.21:1, with a check icon.
- Error: `DANGER` text on `DANGER` 12 % over `SURFACE` (`#302125`), 6.10:1, with an error icon.
- Messages appear as a toast at the bottom right and leave after 4 s.
- Clash notice: right after binding a key another action already uses, a `RAISED` note with `SHADOW_POPUP` takes the toast's place: a `WARNING` keyboard icon, "F8 also does: Zoom.", then "Keep both" (primary, the default), "Swap" (the others get the previous key) and "Clear other". "Swap" is disabled when the action had no key before. It does not block the window and goes once answered, once the key is no longer shared, after 12 s unanswered (keeping both), or once profiles are added, removed or moved.
- Reset to default: a card whose settings have defaults ends its title row with an icon-only reset button (`RESET` icon, tooltip "Reset to default"), disabled while the card already shows them; on a lens card it sits left of the On / Off button. One helper (`reset_button`) draws it everywhere. A reset is a normal edit, so Ctrl+Z undoes it.
- Banners: a `RAISED` notice above the tabs with a `WARNING` icon, a section title and a close button, staying until closed. After a start on the defaults because the config could not be read: the name of the copy kept, then "Restore" (primary) and "Open folder"; a restore that fails again says why in `DANGER` inside it. Once per program the overlay may fail over (exclusive fullscreen, run as administrator): the advice for that program.

## Motion

- `ANIM_FAST` 120 ms for hover fades; `ANIM_MED` 220 ms for the tab indicator slide and the toast.
- Easing: cubic-out for the toast (fade plus a 12 px rise); egui's default for hover fades and the indicator slide; nothing bounces.
- Motion explains a change of place or state; no ambient animation. The exceptions are the user's own content, animated layers playing in the preview (at most 30 frames a second) until paused, and live readouts: the sonar preview and level meter follow real sounds (at most about 30 updates a second, none while nothing changes).

## Layout

- Sidebar 230 px, fixed: heading, the New / Duplicate / Template row, with more than 10 profiles a full-width "Filter by name" field (case-insensitive; cleared once 10 or fewer are left), the profile rows, then one row at the bottom: move up and move down (icon only, for the active profile) at the left, the quiet `DANGER` "Delete..." (tooltip "Delete profile. Asks before deleting.") at the right. Window 1200 x 760 at first, at least 860 x 560.
- Crosshair page: the parts panel, the stage and the setup cards. Below 1080 px of content width (a window under about 1340 px), two columns: the parts panel (340 px) with "Profile" and "Size and position" on top of it as folding cards (the profile first and folded, its title row then summing it up in `TEXT_MUTED`: name, first game "+n", key; size and position open), and the stage with the rest. From 1080 px, and only while the preview box keeps its size (a tall page binds the box by the stage width, so the setup column waits for a wider window), three: parts panel, stage, and a setup column with "Size and position" then "Profile" as plain cards; the side columns stay 340 px until the stage holds the largest box, then grow up to 400 px. The parts panel and the setup column scroll on their own; the stage never scrolls and sits in the middle of the height while the width bounds its box. Tab order: parts panel, stage toolbar, setup column.
- Parts panel: one card with the segmented control (Lines, Dot, Circle, Image, Layers n) and below it the selected part's settings, whose title row holds its on/off checkbox and reset; while the part is off, one `TEXT_MUTED` line "Off. Turn on to edit." stands for them. The selected segment stays while the window is open, for every profile. For Layers the card holds the layer list; the selected layer's card, for pixel art the pixel art card, and the animation card follow below it.
- Stage: one card, the preview box (square, as large as the column allows: 200 to 720 px, 12 px above the window's bottom edge; hand cursor, tooltip "Preview. Click a part to edit it.") and under it the backdrop chips and "Centre lines" at the left, and at the right play / pause (icon only, while a layer animates) and the magnification readout in small `TEXT_MUTED`; in a narrow stage the left part wraps. The magnification is the largest whole step up to 8x at which the whole crosshair fits ("8x · auto"); the mouse wheel over the box sets it by hand, 1x to 8x, until the window closes ("3x"), and a double-click on the box or a click on the readout goes back to auto. Past what fits the readout adds "cropped". A click on the box selects the topmost part under the pointer in the parts panel (layers from the top one, dot, lines, circle, image; a pixel off still counts), and for a layer that layer. Above 1x a `RAISED` plate at the bottom left of the box shows "1:1" and the crosshair at its true size, one pixel on one screen pixel (a big one only its middle, at most a quarter of the box; tooltip "True size").
- Lens page: the per-profile switch, the fade slider and the smooth zoom switch on top, then the status lines (GPU in `TEXT_MUTED`; the CPU fallback and a refused mouse hook in `DANGER`, nothing before the lenses were first set up), then two rows of two cards (zoom and inversion; filter lens and filter look) side by side from 860 px of content width, stacked below that; each at most 520 px wide, then the motion lens card below them. Each lens card's title row ends with an On / Off button (power icon, at least 64 px, selected while the lens is on) at the right; it follows keys live. The filter look card shows presets, color vision aid and hue highlight; the sliders sit in a collapsed "Fine tuning" section. The zoom card ends with the wheel switch, the key rows (the wheel's hold key while the wheel zooms, the lens key, the step key named by its steps) and a collapsed "Customize steps" section with one slider and remove button per step and an "Add step" button. The motion card has a hint and a `DANGER` warning under its title, then shape, size, tint, strength, sensitivity, border and key like the other lenses, then "Hide the marks while the view moves" with its options.
- Hotkeys, Share, General: content at most 760 px wide; longer lines are harder to scan.
- Hotkeys page: every global binding once, in cards: "Overlay" (crosshair, profiles, this window, sonar and hiding from recordings, then a hint that each profile's own key sits on its card on the Crosshair tab, as a "Key" row among the profile fields), "Lenses" (the lens keys, zoom steps and the wheel's hold key; the lens cards keep their key rows too), "Aim" (the aim key and its mode, then a hint), the "Movement keys" card with a hint, and rows for forward, left, back, right and fire, then "Motion lens pause" with its three keys. A key that another action also acts on shows its name in `WARNING`, the tooltip names the others ("Also: Zoom, Filter").
- General page: the settings card (the monitor list with a hint and the follow-the-game switch; the profile name switch with its duration slider indented below while on; "Show hints again"), then the sonar card with its switch in the title row; while it is on, a `DANGER` warning, the sound source drop-down and the sliders show below, a `DANGER` line when there is no device or capture failed, then a 160 px preview box (`PREVIEW_DARK`, the arcs as drawn on the screen, scaled down only, unlit ones faint, a small `TEXT` cross in the middle) with the level meter, its hint and the "Test" button to its right. Below the cards: the version, "Open config folder", "Export all settings..." and "Import all settings..."; an import asks in a modal like the delete confirmation whether to replace everything or add its profiles (primary).
- Scroll areas leave a 12 px lane for the scroll bar, so it never sits on a card edge.

## Components

- **Logo**: the reticle (ring, four ticks across it, centre dot) in `ACCENT`. App, exe and tray icon put it on a `SURFACE` tile; the title bar shows it without the tile at 20 px, rendered at the exact pixel size. A bare "+" would read as "add".
- **Title bar**: own, 40 px, `BG`; logo, app name in Bahnschrift, active profile chip (`ACCENT` dot; `TEXT_MUTED` dot and text with the reason appended, "Default, hidden (F8)" or "Default, waiting for a game", while the crosshair is hidden by its key or waits for a game), then undo and redo as icon-only buttons (disabled while there is nothing to undo or redo, the tooltip names the shortcut); minimize, maximize/restore, close (hides to tray) at the right; close hovers to `DANGER_FILL`. Drag to move, double-click to maximize, 5 px edges resize.
- **Icon button**: icon + label, `RAISED` fill, `R_CONTROL`; icon-only in the title bar.
- **Primary button**: `ACCENT` fill, `ACCENT_FG` label. Used for the one main action of a page (copy share code, import).
- **Destructive button**: `DANGER_FILL` with white label, only in the delete confirmation.
- **Modal**: for destructive confirmations only. Centred over `BACKDROP`, `SURFACE`, `R_CARD`, `SHADOW_POPUP`, 20 px padding, 380 px wide; icon and question as title, one sentence naming what is lost, then Cancel and the destructive button at the right. Escape or a click on the backdrop cancels.
- **Tab bar**: icon + label per page in Bahnschrift 16, `TEXT` when active and `TEXT_MUTED` otherwise, a 3 px `ACCENT` pill under the active tab that slides between tabs.
- **Profile row**: 30 px (42 px with a bound game, shown below the name with a game icon, the first one plus "+2" for two more); active row `ACCENT` 16 % over `BG` with a 3 px `ACCENT` bar at the left.
- **Card**: `SURFACE`, `R_CARD`, `SHADOW_CARD`, 12 px inner margin, a semibold title row with an optional switch.
- **Profile card**: one form: Name; Games, one row per game (its field and remove button together `FIELD_W` wide), then "Add game" as wide, a menu with "Type a name", "From file..." and "Running program" (a submenu of the programs with a window), disabled at 16 games; Monitor; Key (key button and clear together `FIELD_W`, a long key name cut to fit); Cycling; Opacity; While aiming.
- **Segmented control**: 28 px segments 4 px apart, wrapping, `R_CONTROL`: `RAISED` at rest, hover 10 % toward white, the selected one `ACCENT` 16 % over `SURFACE`. Before the name a 6 px dot: filled `ACCENT` while the part is drawn, a `CONTROL` ring while it is off (the name then `TEXT_MUTED` unless selected); Layers shows its count instead. Focusable, Space and Enter select, focus ring 1.5 px `ACCENT`; the tooltip says on or off.
- **Folding card**: a card whose title row starts with egui's triangle; the triangle and the title fold the body away and back.
- **Layer list**: in the parts card, titled "Layers" with "Add layer" (menu of kinds) at the right of the title. Rows of 30 px, topmost layer first, like a stack: a checkbox (shown), the name (`TEXT_MUTED` while hidden) and the kind in small `TEXT_MUTED` at the right. Rows rest on `SURFACE`, hover to `RAISED`; the selected row is `ACCENT` 16 % over `SURFACE` with the 3 px bar. Below: move up, move down and duplicate as icon buttons; "Delete layer" as a quiet `DANGER` button at the far right, apart from the rest.
- **Pixel art card**: title row with the paint color and a quiet `DANGER` "Clear" at the right; a hint line; then the grid, cells as wide as the card allows (4 to 20 px), clear cells as a `RAISED` / `LINE` checkerboard, the crosshair cursor over it. Left button paints, right button erases, both by dragging.
- **Animation card**: a folding card, open at first when the layer has an animation. Without an animation, a hint and "Animate" (starts a gentle pulse, so it visibly plays). With one: "Remove" as a quiet `DANGER` button in the title row; play / pause (icon only) left of the keyframe strip and the time at its right in `TEXT_MUTED`; loop length and ease; "Add keyframe" (at the time shown); then the selected keyframe's values with "Delete keyframe" (quiet `DANGER`) at the right of its heading.
- **Keyframe strip**: 28 px high, a 4 px `CONTROL` rail, a 12 px diamond per keyframe (`TEXT_MUTED`, the selected one `ACCENT`) and a 2 px `TEXT` line at the current time. Pressing or dragging scrubs and pauses; pressing within 7 px of a diamond picks that keyframe and jumps to its time.
- **Preview**: the signature element. The stage card with the crosshair magnified as far as it fits (up to 8x) on a chosen backdrop, with faint centre guides (on by default) through the true centre, so centring is visible at a glance.

## Voice

- Plain, short, in the user's language (German or English). Buttons are verbs ("Kopieren", "Importieren"). No exclamation marks.
