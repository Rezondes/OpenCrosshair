# OpenCrosshair

Crosshair overlay for Windows 10 (2004+) and 11, written in Rust. One portable exe, no installer, no runtime.

## Features

- Crosshair editor with live preview: lines (length, thickness, gap, T-style), center dot (square or circle), circle, outlines, colors, opacity, rotation, offset, and a scale (0.5x to 3x) that sizes the whole crosshair at once (lines, dot, circle, outlines, image); scale, rotation and offset sit together under "Size and position". One part is edited at a time, picked from a row of segments (Lines, Dot, Circle, Image, Layers; a lit dot marks the parts that are drawn), next to a preview that never scrolls away, magnified as far as the crosshair fits (up to 8x; the mouse wheel over it zooms by hand, a double-click goes back), with a 1:1 inset that shows the crosshair at its true size; a click on a part in the preview opens its settings; in windows under about 1340 px the profile and "Size and position" cards sit folded above the parts
- Adaptive colors: each color of the lines, dot, circle, layers and their outlines can follow the background behind the crosshair ("Adaptive" next to its color picker): the background's opposite hue, dark over a bright background and light over a dark one (lightness 0.2 or 0.8, full saturation, gray over a gray or nearly black or white one), keeping the picked color's transparency; an adaptive outline takes the opposite lightness, so it still frames its part. Margins keep it from flickering, e.g. a blue sky gives dark orange
- Hide while aiming (per profile): the crosshair disappears while aiming; the lenses stay on. The aim key (right mouse button by default, any key or combo) and its mode are global, on the Hotkeys tab: hold (aiming while held) or toggle (each press starts or ends aiming; switching profiles, hiding the crosshair by its hotkey or another program coming to the front ends it, so it never sticks)
- Movement feedback (per profile, off by default): the lines spread apart by a set number of pixels while a movement key or the fire key is held and ease back within about 100 ms when released; either trigger can be turned off. The movement keys (W, A, S, D by default) and the fire key (left mouse button by default) are global, under "Movement keys" on the Hotkeys tab, so AZERTY or arrow key players can set theirs; held modifiers do not matter, and the card's reset button goes back to the defaults. The zoom lens shows the spread too; the editor preview does not. A crosshair too big to redraw quickly (the same limit as for animations) does not spread
- Custom image crosshairs: load a PNG (up to 256x256 px), scale it, combine it with the shapes
- Layers (up to 16 per profile): extra crosses, dots, circles, rectangles and pixel art drawn over the lines, dot, circle and image, each with its own name, color, outline, offset (up to 150 px), rotation and opacity. They scale and turn with the whole crosshair, can be hidden, reordered, duplicated and deleted, and are part of share codes (older codes load without layers)
- Pixel art layers: paint a grid of up to 32x32 cells (left mouse button paints in the chosen color, right button erases, "Clear" empties it); each cell is drawn as a sharp square of 1 to 8 px. A full 32x32 picture adds about 7 KB to a share code
- Layer animation: up to 16 keyframes per layer, each a time plus an offset, rotation, scale and opacity on top of the layer's own; the layer moves between them linearly or eased, and loops (100 ms to 10 s) without a jump from the last keyframe back to the first. Animations always play, on the overlay and inside the zoom lens; the editor preview plays them too; play / pause sits under the preview and on the animation card, next to a time strip to scrub through the loop and pick keyframes. Only what is shown moves; the saved layer keeps its values
- Undo and redo for edits in the settings window (Ctrl+Z, Ctrl+Y or Ctrl+Shift+Z, or the arrows in the title bar), up to 100 steps; a slider drag, a paint stroke or a typed name is one step. The history lives until the program ends and is not saved. Profile switches by hotkey, tray or game are not undone; a zoom change by mouse wheel or zoom step key, or switching the sonar or hiding from recordings by hotkey or tray, clears the history
- Templates: Classic, Small precise, Red dot, Cross + dot, T-shape, X, Circle dot, Sniper, Shotgun
- Profiles: create, duplicate, delete, reorder (up and down buttons under the list, undoable), switch by hotkey or tray menu; with more than 10 profiles a field above the list filters them by name. "Cycling: skip" on a profile's card (not shared) makes the next / previous profile keys pass it by; a game, the tray and the settings window still switch to it. The tray menu lists the first 40 profiles, then "More..." opens the settings window; a switch by hotkey, tray or game shows the profile name below the crosshair, sized for that monitor, for 1 s by default (0.5 to 5 s, or off, on the General tab)
- Game profiles: bind a profile to up to 16 game exes ("Add game" under "Games" on the profile card: type a name, pick an exe file, or pick one of the programs with a window open now), it activates when one of them comes to the front; game bindings are not part of share codes, and older configs with one game load it as a one-game list; optionally show the overlay only while such a game is in front. Once no game from a profile is in front any more, the crosshair goes back to the profile from before the game, or to a chosen one ("After a game" on the General page). It waits while a window of OpenCrosshair is in front (settings, its file dialogs, the tray menu), so the game's profile can be edited; going from one game straight to another keeps the profile from before the first. Switching profiles by hand (hotkey, tray, settings window) while the game's profile is on keeps that choice: nothing switches back
- While the crosshair is hidden by its hotkey or the tray, or "only in games" waits for a game, the profile chip in the settings title bar turns gray and says why ("hidden (F8)", "waiting for a game"), and the tray tooltip adds the same. The crosshair still shows while the settings window has focus, so the chip can say "waiting" while you edit it
- Share codes (`OCH1:...`) to copy and paste crosshairs, plus JSON file import and export
- A reset button in the title of most settings cards (size and position, lines with spread, dot, circle, each lens, filter look, sonar, each hotkey card) puts that card back to its defaults, undoable with Ctrl+Z. A lens card keeps its key (keys belong to the Hotkeys tab), the sonar card keeps on/off and the sound source; the profile, image and layer cards and the top General card have none
- Whole settings backup: "Export all settings..." on the General tab writes every profile (games, own lenses and keys included) and every global setting to one JSON file; "Import all settings..." reads one back (checked like any import) and either replaces everything or only adds its profiles. Both can be undone with Ctrl+Z
- Counter-Strike crosshair codes (`CSGO-xxxxx-...` and the newer `CS...`) import as a new profile. The result is an approximation: CS styles become a static cross, circle or dot, split and dynamic settings are dropped, and sizes are converted for a 1080p screen (old CS:GO units at 2.25 px per unit, from memory of the game's formula, not measured)
- Four lenses around the screen center, each a circle (radius up to 2000 px) or a rectangle with its own width and height, each on its own key (hold or toggle) and on an on/off button in the title row of its card on the Lenses tab. The button switches the lens like its key in toggle mode and shows live whether the lens is on, also when a key switched it; a lens switched on there stays on until switched off (by the button, by its toggle key, or by a press of its hold key, which then takes over). The on state lasts until the program ends and is not saved:
  - Zoom (1x to 10x); the crosshair is magnified with it, like a scope; while it is on, the mouse wheel changes the magnification, optionally only while a chosen key is held; a key of its own steps it through 2x, 4x and 8x, or 1 to 6 steps of your own (1x to 10x, in quarters; "Customize steps" on the zoom card, kept per profile with the magnification); smoothing: off (sharp pixels), sharp bilinear, bilinear, bicubic or FXAA (GPU only, the CPU fallback stays sharp); picture in picture: the magnified center can show in a corner of the monitor instead (with a set distance to the edges), so the aim area and the crosshair stay in view; the other lenses then stay on the center and show inside the zoom as well
  - Color inversion
  - Visibility filter: presets (Contrast, Fog, Clarity, Dehaze, Dehaze + sharpen, Brighten, color vision aids, Highlight red, Outlines) plus auto contrast, contrast, brightness, mid tones, saturation, sharpness, edge outlines that trace shapes in white so they stand out in fog and dark (GPU only), a color vision aid (protan, deutan, tritan), and a hue highlight that keeps one hue vivid and grays out the rest
  - Motion: marks what changed since the previous frame in a tint (color, strength and sensitivity settable), over the live screen, so outside the other lenses only the marks show (GPU only; it keeps a copy of the last captured frame on the GPU while on). It only helps while the view stands still, since any camera movement changes the whole screen, so the marks hide while the view moves: automatically when more than a set share of the lens (30 % by default) changes at once, and, each when chosen, while a movement key (the same as for the spread) or one of up to three chosen keys is held or while the mouse moves; they stay hidden for a set time after that (0 to 1000 ms, 250 ms by default) while the previous frame catches up. A config from before this lens that had the filter's motion highlight on gets the motion lens on the filter's key, shape and size; a profile's own look drops it
- Lenses fade in and out (0 to 300 ms, 80 ms by default); a new magnification glides in over about 120 ms instead of jumping (can be turned off)
- A profile can keep its own lens look (shapes, sizes, magnification, smoothing, zoom position, filter, motion tint and sensitivity); the lens keys and when the motion marks hide stay the same for all profiles
- HDR desktops work too: the lenses show them as on an SDR screen
- The screen is filtered first, then inverted, then marked where it moved, then zoomed, so the zoom magnifies the other three
- The lenses run on the GPU (Desktop Duplication, a Direct3D 11 shader, DirectComposition); where that is unavailable they fall back to the CPU
- While the "Lenses" tab is open, every lens shape is outlined on the screen
- Status lines for what would otherwise fail silently (release builds have no console): the Lenses tab says whether the lenses run on the GPU or on the CPU fallback (sharpness, outlines, motion marks and smoothing off there), and whether Windows refused the mouse hook; the sonar card says when there is no device to listen to or shows the last capture error, until a capture runs again
- Sonar (off by default, General page; also switched by hotkey and in the tray menu): arcs around the crosshair light up toward sudden loud sounds such as steps and shots and fade out within about a second, brighter for louder sounds; the sound source to listen to (the Windows default output unless set; any output, or an input such as the game mix of a mixer like Wave Link), sensitivity, distance from the center, thickness and color are settable. With a 5.1 or 7.1 output it tells front from back, with stereo only left from right. On stereo, sounds from the middle (your own steps and shots, most music) show nothing; on 5.1 or 7.1 they light the arc ahead. While it is on, its card shows a live preview of the arcs as they light up (scaled down to fit, the unlit ones faint), a level meter of what arrives from the sound source, so silence and sounds that light no arc can be told apart, and a "Test" button that lights each direction once on the screen, clockwise from ahead, 0.3 s apart (also while the crosshair is hidden). The preview and the meter update only while the settings window shows the General page
- Global hotkeys with Ctrl / Shift / Alt combos, mouse buttons (Mouse 4 / Mouse 5) and lone modifiers (e.g. Left Shift). The Hotkeys tab lists every global binding, grouped; each profile can also have a key of its own that switches straight to it ("Key" on its card on the Crosshair tab, not shared, checked after the global keys; with two profiles on one key the first in the list wins). One key may do several things at once, profile keys included, and such keys show in amber with a tooltip naming the other actions. Binding a key that is already used shows a note with "Keep both", "Swap" (the other action gets the previous key) and "Clear other"
- Tray icon: left click opens the settings, right click shows a menu (show crosshair, sonar, hide from recordings, switch profile among the first 40 with "More..." after them, quit); the checks show the current state
- Start with Windows (starts hidden in the tray)
- Monitor choice for multi-monitor setups: the General page lists each monitor with its size, position and the primary one; pointing at an entry shows its number big on that monitor. A profile can pick its own monitor on its card (not shared), and "Follow the game's monitor" moves the overlay to the monitor of a game from a profile while that game is in front (it stays there while a window of OpenCrosshair is in front)
- German and English interface, follows the Windows language by default
- Option to hide the crosshair from recordings and screenshots (General page, also by hotkey and in the tray menu)
- A one-time hint per program (tray notification and a note above the tabs of the settings window) when the program in front runs in exclusive fullscreen, which draws over any overlay (use borderless instead), or when a game from a profile runs as administrator while OpenCrosshair does not, so the hotkeys do not reach it (start OpenCrosshair as administrator too). The programs told are remembered in the config, not shared; "Show hints again" on the General page forgets them. A program Windows will not name (one guarded by anti-cheat) is remembered by its window title; other programs run as administrator that are no game from a profile get no hint
- Optional update check: asks GitHub for a newer release at startup (off by default) and links the download page

## Build and run

```powershell
cargo build --release
.\target\release\opencrosshair.exe
```

Tests: `cargo test`. `cargo test -- --ignored` also runs a test that briefly writes and removes the real autostart registry entry, and one that captures the default audio output for about a second.

The build draws the app icon (`src/icon.rs`) and embeds it with version info into the exe. This needs `rc.exe` from the Windows SDK, which comes with the Visual Studio C++ build tools.

## Usage

- Closing the settings window only hides it. The overlay and the tray icon keep running.
- Bring the settings window back with a click on the tray icon, the hotkey (default F9) or by starting `opencrosshair.exe` again.
- "Quit" in the settings window or the tray menu ends the program.
- Ctrl+Z undoes the last edit in the settings window, Ctrl+Y or Ctrl+Shift+Z redoes it. While a text field has focus, these keys undo and redo the typing in that field instead.
- `opencrosshair.exe --minimized` starts without showing the settings window (used by autostart). The first start ever always shows it.

Default hotkeys:

| Action | Key |
|---|---|
| Show / hide crosshair | F8 |
| Next / previous profile | F7 / F6 |
| Open settings | F9 |
| Zoom (hold) | Mouse 5 |
| Zoom steps (2x / 4x / 8x unless customized) | unbound |
| Mouse wheel zooms only while held | unbound (the wheel always zooms) |
| Color inversion (toggle) | unbound |
| Visibility filter (toggle) | unbound |
| Motion (toggle) | unbound |
| Aim, for "Hide while aiming" (hold) | Mouse Right |
| Movement keys (spread, motion pause) | W, A, S, D |
| Fire (spread) | Mouse Left |
| Sonar on / off | unbound |
| Hide from recordings on / off | unbound |
| Switch to a profile (one per profile) | unbound |

Hotkeys are read by polling, so the program in front still receives the key. They also work in the settings window, except while typing in one of its text fields. A key without modifiers fires regardless of held modifiers, so a plain zoom key works while sprinting with Shift.

Config: `%APPDATA%\OpenCrosshair\config.json`. A config that cannot be parsed, or stays locked by another program for more than about a second, is kept beside it as `config.broken-YYYYMMDD-HHMMSS.json` (the newest 5 copies stay) and the app starts with the defaults; the settings window then names the copy above its tabs, with "Open folder" and "Restore" (started in the tray, a tray notification says so first). Autostart is the registry value `OpenCrosshair` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`; every start rewrites its path, so moving the exe does not break it.

Share codes contain the crosshair including its image and scale (older codes without a scale load at 1x), but never the game binding or the profile's own lens look.

Releases: pushing a tag like `v0.2.0` (matching the version in `Cargo.toml`) makes the GitHub workflow test, build and publish the exe as a release. Every push and pull request is built and tested.

## Limits

- Works in windowed and borderless fullscreen. Exclusive fullscreen draws over every other window, the overlay included.
- Hotkeys may not be seen while a program running as administrator has focus. Run OpenCrosshair as administrator too if that happens.
- A game whose anti-cheat protects its process may not be recognized for game profiles.
- The lenses are excluded from screen capture (they would otherwise capture themselves). They never show up in OBS or screenshots. While a lens is on, or while any color is adaptive, the crosshair is hidden from capture as well.
- Adaptive colors read the screen behind the crosshair about ten times a second (a small GDI capture), once for all adaptive parts; the crosshair redraws only when their color changes. A crosshair too big to redraw quickly (the same limit as for animations) keeps its picked colors.
- Wheel zooming uses a low-level mouse hook, installed the first time the zoom lens comes on; while the lens is on, the program in front does not see the wheel. With a key set under "Wheel only while held" on the zoom card (any key, combo or mouse button, e.g. Left Ctrl), the wheel zooms only while that key is held; otherwise it goes to the program in front as usual. Hiding the motion marks while the mouse moves uses the same hook (installed the first time the motion lens comes on with that option on; it only notes that the mouse moved, and the program in front still sees every move). Once in, the hook stays until the program ends. Some anti-cheat systems dislike such hooks; turn "Mouse wheel zooms" and the motion lens's mouse option off if in doubt.
- The update check, when on, sends a plain request to `api.github.com` at startup and nothing else.
- The lenses normally run on the GPU at up to the monitor refresh rate, at any size. They redraw only when the screen under a lens changes (with the motion lens on, when anything on the monitor changes); during a game that is every frame, which costs roughly 10 to 20 % of one CPU core (mostly the graphics driver), whatever the lens size. Without Desktop Duplication (Remote Desktop, a rotated monitor, some laptops with two GPUs) they fall back to GDI capture and CPU rendering: about 15 % of one CPU core for a mid-sized lens, while a lens filling a 1440p monitor takes about 50 ms per frame (20 fps). The filter's sharpness and outlines have no effect there, and the motion lens shows only its border. A zoom in a corner together with the inversion or filter makes one lens window reaching from the center to that corner, which costs the CPU fallback more.
- Started with `--minimized`, the settings window shows for a single frame before it hides.
- While an animated layer shows, the overlay redraws the crosshair (and the zoom lens texture) up to 30 times a second, and only when a pose changed; without one it stays idle as before. A typical animated crosshair takes well under a millisecond per frame. Only a crosshair that draws at most 1 million pixels per frame (its texture plus each layer in its largest pose; a few milliseconds) plays; a bigger one, such as large layers moving far at 2x, holds its first pose and keeps its values, so a share code cannot stall the hotkeys. A frame that is slow anyway waits four times as long as it took to draw, so animation never takes more than about a fifth of a CPU core; the editor preview paces itself the same way. A PNG image is decoded again for every frame.
- Sonar reads the system audio output (loopback capture of the chosen playback device, the Windows default unless set, or the chosen input device) on this PC only, and only while it is on; nothing is stored or sent. It only estimates the direction from the channel levels: stereo gives left or right only, front and back need the output set to 5.1 or 7.1 in Windows (headphones and spatial sound usually deliver stereo). It cannot tell footsteps from other sounds: any sudden loud sound off to one side lights up, while a steady sound fades into the background within about a second. The arcs are hidden from capture whenever the crosshair is. Without an output device, or when capture fails, it shows nothing and tries again every few seconds; when following the default, a new default output device is picked up within about two seconds. A chosen device that is not there is tried again the same way. Some games and anti-cheat systems may consider such an aid unfair.
- Some games and anti-cheat systems forbid overlays, zoom tools or visibility filters (like ReShade filters), and may treat motion marks as unfair. Check the rules of the game and league before using them.

## Layout

| File | Content |
|---|---|
| `src/main.rs` | Startup, single instance, settings window launch |
| `src/config.rs` | Settings as a whole, load/save, the ranges every value is clamped to (`sanitize` guards imports and config files) |
| `src/config/crosshair.rs` | One crosshair: lines, dot, ring, image, spread, scale and drawn size, adaptive colors, templates; `Drawn`, the scaled copy the renderer draws, in plain pixels and never stored |
| `src/config/layer.rs` | Layers, pixel art and keyframe animation; `DrawnLayer`, a layer as drawn |
| `src/config/lens.rs` | Lens shapes and sizes, zoom steps, filter color grade, motion pause |
| `src/config/hotkey.rs` | Keys, every binding and where it is stored |
| `src/config/sonar.rs` | Sonar settings |
| `src/config/share.rs` | Share codes |
| `src/config/limits.rs` | Types that clamp the crosshair scale, the sizes of the lines, dot, ring, outlines, image and layer shapes, zoom, lens sizes, pixel grid and layer and keyframe counts while a share code or config file is read |
| `src/cs_code.rs` | Counter-Strike crosshair code decoder and its mapping onto a crosshair |
| `src/render.rs` | CPU rendering (tiny-skia) |
| `src/render/crosshair.rs` | Crosshair, image and layer drawing, adaptive colors, animation pace |
| `src/render/lens.rs` | CPU lenses (twin of the GPU shader), lens sizes and placement, lens outlines and their colours |
| `src/render/sonar.rs` | Sonar arcs |
| `src/sonar.rs` | Sonar: loud sound direction from the channel levels, arc fading, direction test, level meter, WASAPI loopback capture thread |
| `src/state.rs` | State shared by overlay, settings window and tray (config, runtime flags) |
| `src/overlay.rs` | Overlay thread: hotkeys, game detection, lens loop, sonar arcs, autosave |
| `src/overlay/win.rs` | Win32 and GDI plumbing: layered windows, bitmaps, CPU-path screen capture |
| `src/overlay/gpu.rs` | GPU lens path: Desktop Duplication, DirectComposition window |
| `src/overlay/gpu/renderer.rs` | Direct3D 11 device, shader constants, read-backs of the auto-levels samples and motion share |
| `src/overlay/gpu/lens.hlsl` | The lens shader |
| `src/tray.rs` | Tray icon, its menu and notifications |
| `src/update.rs` | Optional update check against GitHub releases (WinHTTP) |
| `.github/workflows/build.yml` | Build and test on push; release on a version tag |
| `src/system.rs` | Monitors and their DPI, foreground program (and whether it runs fullscreen or as administrator), autostart, window focus, UTF-16 strings |
| `src/input.rs` | Key polling, combo capture, key names, mouse hook for wheel zooming and the motion lens |
| `src/i18n.rs` | English / German switch |
| `src/icon.rs` | App icon, drawn in code (also used by `build.rs`) |
| `src/gui.rs` | Settings window (egui): app state, frame loop, shared widgets |
| `src/gui/chrome.rs` | Own title bar, resize edges, tab bar, banners, toast, key clash note |
| `src/gui/history.rs` | Undo and redo history of the settings window |
| `src/gui/profiles.rs` | Profile sidebar, templates, delete confirmation |
| `src/gui/crosshair.rs` | Crosshair page: parts panel, preview stage, profile and size cards |
| `src/gui/layers.rs` | Layer list, layer settings and pixel art editor on the crosshair page |
| `src/gui/lenses.rs` | Lens page (zoom, invert, filter, motion) |
| `src/gui/pages.rs` | Hotkeys, share and general pages |
| `src/theme.rs` | Design tokens, fonts, egui style, icon buttons and cards |
| `DESIGN.md` | Design system: colours, type, spacing, shape, states, motion |
| `build.rs` | Embeds icon and version info into the exe |
