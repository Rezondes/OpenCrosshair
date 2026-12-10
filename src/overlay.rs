//! The overlay thread: the click-through crosshair window, the lens window (GPU,
//! with a layered CPU window as fallback and for the size preview), hotkey polling,
//! screen capture for the lenses, and config autosave.
//!
//! The lens windows are excluded from screen capture, otherwise the lens would
//! capture itself. The crosshair window stays capturable (OBS sees it) unless
//! the user turns on `hide_from_capture`.

mod gpu;
mod win;

use crate::config::{self, Config, Hotkey, KeyMode, Lens, ZoomFactor};
use crate::input::{self, Keys};
use crate::state::{Shared, State, Status};
use crate::render::{self, Pipeline};
use crate::sonar::{self, Arcs, Listener};
use crate::{system, tray};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use gpu::GpuLens;
use win::{Capture, LayeredWindow, TextPainter, pump_messages};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsIconic, IsWindowVisible};

/// Moves the lens opacity toward 1 (`on`) or 0, the whole way taking `ms` milliseconds.
fn fade_toward(now: f32, on: bool, dt: f32, ms: u32) -> f32 {
    let step = if ms == 0 { 1.0 } else { dt * 1000.0 / ms as f32 };
    if on { (now + step).min(1.0) } else { (now - step).max(0.0) }
}

/// How long a new zoom factor takes to glide in, about.
const ZOOM_GLIDE_MS: u32 = 120;

/// How long the movement spread takes to open and to close, about.
const SPREAD_EASE_MS: u32 = 100;

/// Moves a shown value (zoom factor, spread) toward `to` with an ease-out over about
/// `ms` milliseconds. Lands exactly on `to`, so an unchanged value stops redrawing.
fn glide_toward(now: f32, to: f32, dt: f32, ms: u32) -> f32 {
    let next = if ms == 0 { to } else { now + (to - now) * (1.0 - (-dt * 5000.0 / ms as f32).exp()) };
    if (to - next).abs() < 0.005 { to } else { next }
}

/// Opacity of the profile toast at `age` when it shows `total_ms` in all: full, then
/// fading out over the last 0.3 s; `None` once gone.
fn toast_opacity(age: Duration, total_ms: u32) -> Option<f32> {
    let total = total_ms as f32 / 1000.0;
    let fade = total.min(0.3);
    let s = age.as_secs_f32();
    (s < total).then(|| ((total - s) / fade).min(1.0))
}

/// Whether to tell about `trouble` over `exe` now: once per program, and for a program
/// run as administrator only if it is a game from a profile (other admin tools need no keys)
/// or one Windows would not even name (`!named`, likely a game guarded by anti-cheat).
fn hint_due(cfg: &Config, exe: &str, trouble: system::Trouble, named: bool) -> bool {
    let told = cfg.hinted_exes.iter().any(|e| e == exe) || cfg.hinted_exes.len() >= config::MAX_HINTED;
    !told && (trouble == system::Trouble::Fullscreen || !named || cfg.profiles.iter().any(|p| p.has_game(exe)))
}

/// Whether a lens shows. `latched`: switched on by a press in toggle mode or by the settings
/// window's button (`State::flip_lens`), until switched again. A hold key shows the lens while
/// `held`, on top; its press ends a latch, so the key always takes over.
fn lens_shows(latched: &mut bool, mode: KeyMode, held: bool, pressed: bool) -> bool {
    match mode {
        KeyMode::Hold if pressed => *latched = false,
        KeyMode::Toggle if pressed => *latched = !*latched,
        _ => {}
    }
    *latched || (mode == KeyMode::Hold && held)
}

fn lens_key(keys: &Keys, lens: &Lens, all: &[Hotkey], m: input::Mods, latched: &mut bool, act: bool) -> bool {
    let meant = act && input::matches(&lens.key, all, m);
    lens_shows(latched, lens.mode, meant && keys.is_down(lens.key.key), meant && keys.went_down(lens.key.key))
}

/// Whether the player aims now, for `Crosshair::hide_while_aiming`. Hold: while the aim key
/// is `held`. Toggle: each press flips it, and `reset` ends it first (profile changed,
/// crosshair hidden by its hotkey, another program in front), so it never sticks.
fn aim_toward(aiming: bool, mode: KeyMode, held: bool, pressed: bool, reset: bool) -> bool {
    match mode {
        KeyMode::Hold => held,
        KeyMode::Toggle => (aiming && !reset) != pressed,
    }
}

/// Applies hotkeys to the state. Returns true if the settings window should open.
fn hotkeys(st: &mut State, keys: &mut Keys, settings_focused: bool) -> bool {
    let h = st.cfg.hotkeys;
    let (zoom, invert, filter, motion) = (st.cfg.zoom, st.cfg.invert, st.cfg.filter, st.cfg.motion);
    let all = st.cfg.all_keys();
    // Sample even while suppressed so edges stay correct afterwards.
    keys.sample(&all);
    // Hotkeys also work in the settings window, except while typing there.
    let act = !st.binding && !(settings_focused && st.typing);
    let m = input::Mods::now();
    let fired = |k: &Hotkey| act && keys.went_down(k.key) && input::matches(k, &all, m);
    if fired(&h.toggle_crosshair) {
        st.visible = !st.visible;
    }
    if fired(&h.toggle_sonar) {
        st.flip_sonar();
    }
    if fired(&h.toggle_hide_from_capture) {
        st.flip_hide_from_capture();
    }
    if fired(&h.next_profile) {
        st.switch_profile(st.cfg.cycled_profile(true));
    }
    if fired(&h.prev_profile) {
        st.switch_profile(st.cfg.cycled_profile(false));
    }
    // A profile's own key, after the global ones; with several on one key the first wins.
    if let Some(i) = st.cfg.profiles.iter().position(|p| fired(&p.hotkey)) {
        st.switch_profile(i);
    }
    for (i, lens) in [zoom, invert, filter, motion].iter().enumerate() {
        st.lens_on[i] = lens_key(keys, lens, &all, m, &mut st.lens_latched[i], act);
    }
    if fired(&h.zoom_step) {
        let mut look = st.cfg.lenses();
        look.zoom.factor = ZoomFactor::new(config::next_zoom_step(look.zoom.factor.get(), &look.zoom.steps));
        st.cfg.set_lenses(look);
        st.mark_changed();
    }
    let notches = input::mouse::take_notches();
    if notches != 0 {
        let mut look = st.cfg.lenses();
        let z = &mut look.zoom;
        z.factor = ZoomFactor::new(z.factor.get() + 0.25 * notches as f32);
        st.cfg.set_lenses(look);
        st.mark_changed();
    }
    fired(&h.open_settings)
}

/// Game profiles and the way back (`Config::after_game`). A game coming to the front
/// switches to its profile and remembers the one before. Once no bound game is in front,
/// it switches back to that one, or to the chosen profile. A switch by hand while the
/// game's profile is on (hotkey, tray, settings window) cancels the way back: that choice
/// stays. While a window of this program is in front (settings, its file dialogs, the tray
/// menu) or the program in front is unknown, the way back waits, so editing the game's
/// profile keeps it.
#[derive(Default)]
struct GameReturn {
    /// The profile the game switched to, and the one active before the game.
    pending: Option<(usize, usize)>,
}

impl GameReturn {
    /// The profile to switch to now, if any. `hit`: the profile bound to the program in
    /// front, `None` for any other; `changed`: another program came to the front; `wait`:
    /// a window of this program or an unknown one is in front.
    fn step(&mut self, active: usize, hit: Option<usize>, changed: bool, wait: bool, after: Option<usize>) -> Option<usize> {
        if self.pending.is_some_and(|(game, _)| game != active) {
            self.pending = None;
        }
        match hit {
            // Only on a focus change, so a manual profile switch in-game sticks.
            Some(i) if changed => {
                // From one game straight to another, the way back stays the first.
                let back = self.pending.map_or(active, |(_, b)| b);
                self.pending = Some((i, back));
                (i != active).then_some(i)
            }
            Some(_) => None,
            None if wait => None,
            None => {
                let (_, back) = self.pending.take()?;
                Some(after.unwrap_or(back)).filter(|&to| to != active)
            }
        }
    }
}

/// Follows the program in front (see [`GameReturn`]). Returns whether it is a bound game.
fn follow_game(st: &mut State, back: &mut GameReturn, exe: Option<&str>, changed: bool, ours: bool) -> bool {
    let hit = exe.and_then(|exe| st.cfg.profiles.iter().position(|p| p.has_game(exe)));
    let to = back.step(st.cfg.active, hit, changed, ours || exe.is_none(), st.cfg.after_game);
    // A profile deleted meanwhile is skipped.
    if let Some(i) = to.filter(|&i| i < st.cfg.profiles.len()) {
        st.switch_profile(i);
    }
    hit.is_some()
}

pub fn run(shared: Arc<Shared>) {
    let mut cross_win = LayeredWindow::new("OpenCrosshair crosshair");
    let mut lens_win = LayeredWindow::new("OpenCrosshair lens");
    lens_win.exclude_from_capture(true);
    // The profile name after a switch. Never captured, so the lenses never magnify it.
    let mut toast_win = LayeredWindow::new("OpenCrosshair toast");
    toast_win.exclude_from_capture(true);
    let mut text = TextPainter::new();
    let mut toast: Option<(Pixmap, Instant)> = None;
    // A switch whose name is to show, painted once the monitor it goes on is known.
    let mut toast_due = false;
    let mut toast_drawn: Option<f32> = None;
    // A big monitor number while the settings window points at that monitor, and what it shows.
    let mut identify_win = LayeredWindow::new("OpenCrosshair identify");
    identify_win.exclude_from_capture(true);
    let mut identify_drawn: Option<(String, usize)> = None;
    // Sonar arcs in their own window, so the zoom lens never magnifies them; hidden from
    // capture whenever the crosshair is. The system audio is read only while it is on.
    let mut sonar_win = LayeredWindow::new("OpenCrosshair sonar");
    let mut listener: Option<Listener> = None;
    let mut arcs = Arcs::default();
    let mut arcs_drawn = None;
    // A direction test asked for in the settings window, and when it started.
    let mut sonar_test: Option<(Instant, sonar::Test)> = None;
    // What the settings window last got for its sonar preview, and when.
    let mut sonar_fed: Option<(([f32; 8], f32), Instant)> = None;
    tray::create(shared.clone());
    let mut capture = Capture::new();
    let mut keys = Keys::new();

    let mut seen_rev = u64::MAX;
    let mut cross = Pixmap::new(1, 1).unwrap();
    // Adaptive colors: the tone they show, measured about ten times a second.
    let mut tone: Option<render::Tone> = None;
    let mut last_adapt: Option<Instant> = None;
    let mut adapt_capture = Capture::new();
    // Movement spread: the extra gap shown, and the whole pixels last drawn. Display only.
    let mut spread = 0.0;
    let mut spread_drawn = 0;
    // Layer animations play from here; when the next frame is due, and the pose last drawn. Display only.
    let anim_start = Instant::now();
    let anim_ms = || anim_start.elapsed().as_millis() as u64;
    let mut anim_drawn: Option<(Instant, config::Drawn)> = None;
    let render_cross = |cfg: &Config, tone: Option<render::Tone>, spread: u32, t_ms: u64| {
        // Scaled first, so the spread stays in screen pixels.
        let c = cfg.crosshair();
        let mut d = match tone {
            Some(t) => c.with_adaptive(t.fill(), t.outline()).scaled(),
            None => c.scaled(),
        };
        d.lines.gap += spread;
        // One too big to play holds its first pose, also when the spread redraws it.
        render::drawn_at(&d, if c.animated() { t_ms } else { 0 })
    };
    let mut cfg = Config::default();
    // A crosshair too big to redraw quickly does not spread or follow the background either (see MAX_FRAME_PIXELS).
    let mut quick_to_redraw = true;
    let mut drawn: Option<(u64, (i32, i32))> = None;
    let mut center = (0, 0);
    let mut max_half = (0, 0);
    // The GPU lens, set up on first use and again after a failure, at most every few seconds.
    let mut gpu: Option<GpuLens> = None;
    let mut gpu_tried: Option<Instant> = None;
    let mut gpu_cross: Option<u64> = None;
    // What the settings window was last told (see state::Status), and the GPU part of it.
    let mut status = Status::default();
    let mut lens_gpu: Option<bool> = None;
    // Auto-levels black and white point, smoothed over frames so muzzle flashes do not flicker.
    let mut levels = (0.0, 1.0);
    let mut cross_excluded = None;
    // None = never ran, so both fire on the first tick. (Subtracting from
    // Instant::now() would panic right after boot.)
    let mut last_housekeeping: Option<Instant> = None;
    let mut last_game_check: Option<Instant> = None;
    let mut fg_exe: Option<String> = None;
    let mut fg_ours = false;
    let mut game_return = GameReturn::default();
    let mut in_game = false;
    // The monitor of the bound game in front, kept while a window of ours is in front.
    let mut game_monitor: Option<String> = None;
    // The monitor the overlay is on (`Config::monitor_for`).
    let mut monitor = String::new();
    let mut preview_drawn: Option<(u64, (i32, i32))> = None;
    // Lens opacity, and the lenses last on, which keep showing while they fade out.
    let mut fade = 0.0;
    let mut held: [Option<Lens>; 4] = [None; 4];
    // When a motion pause trigger was last on (see config::MotionPause::hides).
    let mut motion_paused: Option<Instant> = None;
    // The magnification shown, gliding toward the configured one; None while no zoom lens shows.
    let mut zoom_shown: Option<f32> = None;
    // Aiming, toggled by the aim key in toggle mode (see aim_toward). Display only.
    let mut aiming = false;
    let mut lens_on_shown = [false; 4];
    // What the tray tooltip was composed from (revision, visible, waiting), and a new one to set.
    let mut tip_shown: Option<(u64, bool, bool)> = None;
    let mut tip: Option<String> = None;
    let mut last_tick = Instant::now();

    loop {
        pump_messages();

        let fg = unsafe { GetForegroundWindow() } as isize;
        let settings_hwnd = shared.settings_hwnd.load(Ordering::Relaxed);
        let settings_focused = fg != 0 && fg == settings_hwnd;
        // The settings window stops updating its state while hidden or minimized, so check here.
        let settings_shown = settings_hwnd != 0 && unsafe { IsWindowVisible(settings_hwnd as HWND) != 0 && IsIconic(settings_hwnd as HWND) == 0 };
        let game_check = last_game_check.is_none_or(|t| t.elapsed() > Duration::from_millis(250));
        let mut exe_changed = false;
        if game_check {
            last_game_check = Some(Instant::now());
            let exe = system::foreground_exe();
            fg_ours = system::foreground_is_ours();
            exe_changed = exe != fg_exe;
            fg_exe = exe;
        }
        // Only copies happen under the lock; rendering, disk and shell calls come after,
        // so a slow disk or a busy Explorer never stalls the settings window.
        let mut changed = None;
        let (visible, lens_on, lens_preview, sonar_watch, open_settings, switched, keys_act, identify) = {
            let mut st = shared.lock();
            let open = hotkeys(&mut st, &mut keys, settings_focused);
            if game_check {
                in_game = follow_game(&mut st, &mut game_return, fg_exe.as_deref(), exe_changed, fg_ours);
            }
            st.waiting = st.cfg.only_in_games && !in_game;
            // Recomposed only when the name, the hotkey or why it is hidden may have changed.
            let tip_now = (st.revision, st.visible, st.waiting);
            if tip_shown != Some(tip_now) {
                tip_shown = Some(tip_now);
                tip = Some(st.tooltip());
            }
            if st.revision != seen_rev {
                seen_rev = st.revision;
                changed = Some(st.cfg.clone());
            }
            let switched = std::mem::take(&mut st.profile_switched);
            if std::mem::take(&mut st.sonar_test) {
                sonar_test = Some((Instant::now(), sonar::Test::default()));
            }
            // As in hotkeys(): no key acts while one is bound or typed in the settings window.
            let keys_act = !st.binding && !(settings_focused && st.typing);
            let identify = st.identify_monitor.clone().filter(|_| settings_shown);
            (st.visible, st.lens_on, st.lens_preview && settings_shown, st.sonar_preview && settings_shown, open, switched, keys_act, identify)
        };
        if let Some(text) = tip.take() {
            tray::set_tooltip(&text);
            // The title bar chip says the same.
            if let Some(ctx) = shared.egui.get() {
                ctx.request_repaint();
            }
        }
        let [zoom_on, invert_on, filter_on, motion_on] = lens_on;
        // The lens buttons in the settings window follow a key at once.
        if lens_on != lens_on_shown {
            lens_on_shown = lens_on;
            if settings_shown && let Some(ctx) = shared.egui.get() {
                ctx.request_repaint();
            }
        }
        let mut profile_changed = false;
        if let Some(new) = changed {
            profile_changed = new.active != cfg.active;
            cfg = new;
            quick_to_redraw = cfg.crosshair().frame_pixels() <= crate::config::MAX_FRAME_PIXELS;
            if !cfg.crosshair().adaptive() || !quick_to_redraw {
                tone = None;
            }
            cross = render_cross(&cfg, tone, spread_drawn, anim_ms());
            // Dropping the listener ends the capture.
            if cfg.sonar.enabled != listener.is_some() || listener.as_ref().is_some_and(|l| l.device != cfg.sonar.device) {
                drop(listener.take()); // the old capture stops before the new one starts
                listener = cfg.sonar.enabled.then(|| Listener::start(cfg.sonar.sensitivity, cfg.sonar.device.clone()));
            }
            if let Some(l) = &listener {
                l.set_sensitivity(cfg.sonar.sensitivity);
            }
            // A switch made in the settings window shows there already.
            toast_due |= switched && cfg.profile_toast && !cfg.crosshair().name.is_empty();
        }
        if game_check {
            if in_game {
                game_monitor = cfg.follow_game_monitor.then(system::foreground_monitor).flatten();
            } else if !fg_ours {
                game_monitor = None;
            }
        }
        let want = cfg.monitor_for(game_monitor.as_deref());
        let monitor_moved = want != monitor;
        if monitor_moved {
            monitor = want.to_string();
        }
        // Debounced: a slider drag saves once it settles, not on every frame.
        shared.save_pending(Duration::from_millis(500));
        if open_settings {
            shared.show_settings();
        }

        if monitor_moved || last_housekeeping.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
            last_housekeeping = Some(Instant::now());
            let (c, size) = system::monitor_bounds(&monitor);
            if c != center {
                gpu = None; // another monitor may hang on another GPU
            }
            // The odd-sided lens window must not spill onto the next monitor.
            (center, max_half) = (c, ((size.0 - 1) / 2, (size.1 - 1) / 2));
            // Games and other overlays fight for the top; the crosshair must win over our lens too.
            lens_win.raise();
            if let Some(g) = &gpu {
                g.raise();
            }
            toast_win.raise();
            identify_win.raise();
            sonar_win.raise();
            cross_win.raise();
            if !fg_ours
                && let Some((exe, trouble, named)) = system::foreground_trouble()
                && hint_due(&cfg, &exe, trouble, named)
            {
                let advice = trouble.advice(&exe);
                let mut st = shared.lock();
                st.cfg.hinted_exes.push(exe.clone());
                st.mark_changed();
                st.hint = Some((exe, trouble));
                drop(st);
                // Windows may hold a notification back during fullscreen; the settings window keeps it.
                tray::balloon("OpenCrosshair", &advice);
                if let Some(ctx) = shared.egui.get() {
                    ctx.request_repaint();
                }
            }
            let now = Status { lens_gpu, mouse_hook_refused: input::mouse::refused(), sonar: listener.as_ref().and_then(Listener::problem) };
            if now != status {
                status = now;
                shared.lock().status = status.clone();
                if let Some(ctx) = shared.egui.get() {
                    ctx.request_repaint();
                }
            }
        }

        // The crosshair hotkey hides the sonar too, aiming does not.
        let sonar_shown = visible && listener.is_some();
        // Aiming hides the crosshair, also the one inside the zoom lens; the lenses stay.
        let (aim, hides) = (cfg.hotkeys.aim, cfg.crosshair().hide_while_aiming);
        let meant = keys_act && input::matches(&aim, &cfg.all_keys(), input::Mods::now());
        let reset = profile_changed || exe_changed || !visible || !hides || aim.key == 0;
        aiming = aim_toward(aiming, cfg.hotkeys.aim_mode, meant && keys.is_down(aim.key), meant && keys.went_down(aim.key), reset);
        let visible = visible && !(hides && aiming);
        // "Only in games" still shows the crosshair while it is being edited.
        let allowed = !cfg.only_in_games || in_game || settings_focused;
        let lenses_allowed = !cfg.only_in_games || in_game;
        let look = cfg.lenses();
        let zoom = (zoom_on && lenses_allowed).then_some(&look.zoom);
        let invert = (invert_on && lenses_allowed).then_some(&look.invert);
        let filter = (filter_on && lenses_allowed).then_some(&look.filter);
        let motion = (motion_on && lenses_allowed).then_some(&look.motion);
        // Not in the settings window: its sliders need the wheel.
        input::mouse::set_wheel_zoom(zoom.is_some() && cfg.zoom_wheel && !settings_focused);
        input::mouse::set_wheel_hold(cfg.hotkeys.zoom_wheel_hold);
        let pause = cfg.motion_pause;
        input::mouse::watch_moves(motion.is_some() && pause.mouse);
        let pause_key = pause.keys.iter().any(|k| keys.is_down(k.key));
        let auto_moving = gpu.as_ref().is_some_and(GpuLens::moving);
        let h = &cfg.hotkeys;
        let moving = h.movement.iter().any(|k| keys.is_down(k.key));
        let firing = keys.is_down(h.fire.key);
        let paused = pause.hides(moving, pause_key, input::mouse::moved(), auto_moving, &mut motion_paused, Instant::now());
        let on = Pipeline { zoom, invert, filter, motion, grade: look.grade, levels, opacity: 1.0 };
        let dt = last_tick.elapsed().as_secs_f32();
        last_tick = Instant::now();
        // The lines spread while moving or firing; redrawn only when a whole pixel changes,
        // the zoom lens texture with it.
        let target = if quick_to_redraw { cfg.crosshair().spread.target(moving, firing) } else { 0.0 };
        spread = glide_toward(spread, target, dt, SPREAD_EASE_MS);
        if spread.round() as u32 != spread_drawn {
            spread_drawn = spread.round() as u32;
            cross = render_cross(&cfg, tone, spread_drawn, anim_ms());
            drawn = None;
            gpu_cross = None;
        }
        // Animated layers: while one shows, redrawn at the pace of `animation_gap` and only
        // when a pose changed, the zoom lens texture with it. Otherwise the loop stays idle.
        if visible && allowed && anim_drawn.as_ref().is_none_or(|(due, _)| Instant::now() >= *due) && cfg.crosshair().animated() {
            let t = anim_ms();
            let shown = cfg.crosshair().at(t);
            let started = Instant::now();
            if anim_drawn.as_ref().is_none_or(|(_, last)| *last != shown) {
                cross = render_cross(&cfg, tone, spread_drawn, t);
                drawn = None;
                gpu_cross = None;
            }
            anim_drawn = Some((Instant::now() + render::animation_gap(started.elapsed()), shown));
        }
        fade = fade_toward(fade, !on.is_empty(), dt, cfg.lens_fade_ms);
        if !on.is_empty() {
            held = [zoom.copied(), invert.copied(), filter.copied(), motion.copied()];
        } else if fade == 0.0 {
            held = [None; 4];
        }
        // Display only, like the zoom factor below: no marks while the view moves.
        if paused && let Some(m) = &mut held[3] {
            m.tint[3] = 0;
        }
        // Display only: the copy in `held` changes, the config keeps the target.
        // Sizes and the shader both read this factor, so the capture always covers it.
        let glide_ms = if cfg.smooth_zoom { ZOOM_GLIDE_MS } else { 0 };
        zoom_shown = held[0].map(|z| zoom_shown.map_or(z.factor.get(), |now| glide_toward(now, z.factor.get(), dt, glide_ms)));
        if let (Some(z), Some(f)) = (&mut held[0], zoom_shown) {
            z.factor = ZoomFactor::new(f);
        }
        let pipeline = Pipeline { zoom: held[0].as_ref(), invert: held[1].as_ref(), filter: held[2].as_ref(), motion: held[3].as_ref(), opacity: fade, ..on };
        // While zooming, the lens draws the crosshair magnified. Over the screen center it
        // stands in for this window; a zoom shown in a corner leaves the aim area in view.
        let cross_in_lens = visible && allowed && zoom.is_some();
        if !visible || !allowed || zoom.is_some_and(|z| render::zoom_covers_center(z, max_half)) {
            cross_win.hide();
            drawn = None;
        } else if drawn != Some((seen_rev, center)) {
            cross_win.present(&cross, center);
            drawn = Some((seen_rev, center));
        }

        if identify != identify_drawn {
            match &identify {
                Some((name, n)) => {
                    let at = system::monitor_bounds(name).0;
                    if let Some(pm) = text.paint(&format!(" {n} "), (160 * system::dpi_at(at) / 96) as i32) {
                        identify_win.present(&pm, at);
                        identify_win.raise();
                    }
                }
                None => identify_win.hide(),
            }
            identify_drawn = identify;
        }
        // Sized for the monitor the overlay is on, now that a move has happened.
        if std::mem::take(&mut toast_due) {
            let height = (22 * system::dpi_at(center) / 96) as i32;
            toast = text.paint(&cfg.crosshair().name, height).map(|pm| (pm, Instant::now()));
            toast_drawn = None;
        }
        // Redrawn only while it fades, hidden once gone.
        match toast.as_ref().and_then(|(pm, at)| Some((pm, toast_opacity(at.elapsed(), cfg.profile_toast_ms)?))) {
            Some((pm, a)) if toast_drawn != Some(a) => {
                let mut faded = pm.clone();
                faded.data_mut().iter_mut().for_each(|b| *b = (*b as f32 * a) as u8);
                // Below the crosshair, clear of its widest part, but on the monitor.
                let half = pm.height() as i32 / 2;
                let below = (cfg.crosshair().extent() + 16 + half).min(max_half.1 - half);
                toast_win.present(&faded, (center.0, center.1 + below));
                // Over a lens that came on meanwhile.
                toast_win.raise();
                toast_drawn = Some(a);
            }
            Some(_) => {}
            None => {
                toast_win.hide();
                toast = None;
            }
        }

        // Redrawn only when an arc's opacity changes a step, hidden once all have faded.
        if let Some(l) = &listener {
            l.events.try_iter().for_each(|e| arcs.hit(e));
        }
        arcs.tick(dt);
        let testing = sonar_test.as_mut().is_some_and(|(at, test)| test.run(at.elapsed().as_secs_f32(), &mut arcs));
        if !testing {
            sonar_test = None;
        }
        let alphas = arcs.alphas();
        // The settings window's preview: at most about 30 times a second, only on a change.
        let fed = (alphas, listener.as_ref().map_or(0.0, |l| (l.level() * 20.0).round() / 20.0));
        if !sonar_watch {
            sonar_fed = None;
        } else if sonar_fed.is_none_or(|(last, at)| last != fed && at.elapsed() >= Duration::from_millis(33)) {
            sonar_fed = Some((fed, Instant::now()));
            let mut st = shared.lock();
            (st.sonar_arcs, st.sonar_level) = fed;
            drop(st);
            if let Some(ctx) = shared.egui.get() {
                ctx.request_repaint();
            }
        }
        let c = cfg.crosshair();
        let around = (center.0 + c.offset_x, center.1 + c.offset_y);
        // A test shows even while the crosshair is hidden.
        if ((sonar_shown && allowed) || testing) && alphas.iter().any(|&a| a > 0.0) {
            if arcs_drawn != Some((alphas, seen_rev, around)) {
                sonar_win.present(&render::sonar(&alphas, &cfg.sonar), around);
                // Over a lens that came on meanwhile.
                sonar_win.raise();
                arcs_drawn = Some((alphas, seen_rev, around));
            }
        } else {
            sonar_win.hide();
            arcs_drawn = None;
        }

        // Screen capture sees layered windows, so the lens would magnify our own crosshair.
        // Adaptive color measures the background, so the crosshair must not see itself either.
        let c = cfg.crosshair();
        let exclude = cfg.hide_from_capture || !pipeline.is_empty() || c.adaptive();
        if cross_excluded != Some(exclude) {
            cross_win.exclude_from_capture(exclude);
            sonar_win.exclude_from_capture(exclude);
            cross_excluded = Some(exclude);
        } else if c.adaptive() && quick_to_redraw && visible && allowed && last_adapt.is_none_or(|t| t.elapsed() > Duration::from_millis(100)) {
            last_adapt = Some(Instant::now());
            let side = (2 * c.extent() + 1).clamp(9, 201);
            if let Some(px) = adapt_capture.grab((center.0 + c.offset_x, center.1 + c.offset_y), (side, side)) {
                let bg = render::mean_rgb(px);
                // An inversion lens shows the background inverted; the crosshair sits on top of that.
                let bg = if pipeline.invert.is_some() { bg.map(|v| 1.0 - v) } else { bg };
                // One measure for every adaptive part; redrawn only when the tone changes.
                let want = Some(render::adaptive_tone(tone, bg));
                if want != tone {
                    tone = want;
                    cross = render_cross(&cfg, tone, spread_drawn, anim_ms());
                    drawn = None;
                    gpu_cross = None;
                }
            }
        }
        // Set up ahead of the first key press: it takes a few hundred milliseconds.
        // A lens switched on by its button needs no key.
        let lens_bound = [&cfg.zoom, &cfg.invert, &cfg.filter, &cfg.motion].iter().any(|l| l.key.key != 0) || lens_on.contains(&true);
        if gpu.is_none() && lens_bound && gpu_tried.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
            gpu_tried = Some(Instant::now());
            gpu = GpuLens::new(center).inspect_err(|e| eprintln!("GPU lens unavailable, using the CPU: {e}")).ok();
            // After a failed frame only a working one says GPU again.
            lens_gpu = if gpu.is_none() { Some(false) } else { lens_gpu.or(Some(true)) };
            gpu_cross = None;
        }
        if pipeline.is_empty() {
            if let Some(g) = &mut gpu {
                g.hide();
            }
            if lens_preview {
                if preview_drawn != Some((seen_rev, center)) {
                    let zoom_at = render::zoom_at(&look.zoom, max_half);
                    let outlines = [
                        (&look.zoom, zoom_at, render::ZOOM_PREVIEW),
                        (&look.invert, (0, 0), render::INVERT_PREVIEW),
                        (&look.filter, (0, 0), render::FILTER_PREVIEW),
                        (&look.motion, (0, 0), render::MOTION_PREVIEW),
                    ];
                    let (pm, middle) = render::lens_outlines(&outlines, max_half);
                    lens_win.present(&pm, (center.0 + middle.0, center.1 + middle.1));
                    cross_win.raise();
                    preview_drawn = Some((seen_rev, center));
                }
            } else {
                lens_win.hide();
                preview_drawn = None;
            }
            std::thread::sleep(Duration::from_millis(4));
            continue;
        }
        preview_drawn = None;
        let sizes = pipeline.sizes(max_half);
        let smooth = |levels: &mut (f32, f32), mut samples: Vec<u8>| {
            let (lo, hi) = render::levels(&mut samples);
            // Settles once within half an 8-bit step, so a still screen stops redrawing.
            let ease = |now: f32, to: f32| if (to - now).abs() < 0.002 { now } else { now + (to - now) * 0.15 };
            *levels = (ease(levels.0, lo), ease(levels.1, hi));
        };

        if let Some(g) = &mut gpu {
            let started = Instant::now();
            let drawn = (|| {
                if gpu_cross != Some(seen_rev) {
                    g.set_crosshair(&cross)?;
                    gpu_cross = Some(seen_rev);
                }
                g.frame(center, &pipeline, sizes, cross_in_lens, pause.auto.then_some(pause.share as f32 / 100.0))
            })();
            match drawn {
                Ok(samples) => {
                    lens_gpu = Some(true);
                    if let Some(s) = samples {
                        smooth(&mut levels, s);
                    }
                    lens_win.hide();
                    if g.show() {
                        cross_win.raise();
                    }
                    // Present waits for the refresh; a hidden or occluded window returns at once.
                    if started.elapsed() < Duration::from_millis(2) {
                        std::thread::sleep(Duration::from_millis(4));
                    }
                    continue;
                }
                Err(e) => {
                    eprintln!("GPU lens failed, using the CPU: {e}");
                    gpu = None;
                    lens_gpu = Some(false);
                }
            }
        }

        let Some(grab) = capture.grab(center, sizes.cap) else {
            std::thread::sleep(Duration::from_millis(4));
            continue;
        };
        if let Some(f) = filter.filter(|_| look.grade.auto_levels) {
            let (w, h) = f.half();
            smooth(&mut levels, render::luma_samples(grab, sizes.cap, (w as i32, h as i32), 8));
        }
        let mut out = Pixmap::new(sizes.out.0 as u32, sizes.out.1 as u32).expect("lens size is clamped to the monitor");
        render::lenses(&mut out, grab, &sizes, &pipeline, cross_in_lens.then_some(&cross));
        let was_shown = lens_win.shown();
        lens_win.present(&out, sizes.middle(center));
        if !was_shown {
            cross_win.raise();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Crosshair;

    #[test]
    fn lenses_fade_over_the_set_time() {
        let mut o = 0.0;
        for _ in 0..4 {
            o = fade_toward(o, true, 0.010, 80);
        }
        assert!((o - 0.5).abs() < 1e-5, "half way after 40 of 80 ms: {o}");
        assert_eq!(fade_toward(o, true, 1.0, 80), 1.0, "never past full");
        assert_eq!(fade_toward(0.3, false, 1.0, 80), 0.0, "never below zero");
        assert_eq!(fade_toward(0.0, true, 0.001, 0), 1.0, "0 ms switches at once");
    }

    #[test]
    fn zoom_glides_with_ease_out_and_lands_exactly() {
        let mut f = 2.0;
        let mut steps = vec![];
        for _ in 0..30 {
            let next = glide_toward(f, 4.0, 0.010, 120);
            assert!(next >= f && next <= 4.0, "moves toward the target, never past it");
            steps.push(next - f);
            f = next;
        }
        assert_eq!(f, 4.0, "exactly on the target after 300 ms");
        assert!(steps[1] < steps[0], "ease-out: fast first, slower after");
        assert_eq!(glide_toward(4.0, 1.0, 0.001, 0), 1.0, "0 ms jumps");
        let mid = glide_toward(2.0, 8.0, 0.030, 120);
        assert!(glide_toward(mid, 1.0, 0.010, 120) < mid, "turns around on a new target");
    }

    #[test]
    fn spread_opens_and_closes_in_about_a_tenth_of_a_second() {
        let mut s = 0.0;
        for _ in 0..40 {
            s = glide_toward(s, 6.0, 0.004, SPREAD_EASE_MS);
        }
        assert_eq!(s, 6.0, "fully open after 160 ms");
        for _ in 0..40 {
            s = glide_toward(s, 0.0, 0.004, SPREAD_EASE_MS);
        }
        assert_eq!(s, 0.0, "fully closed again, so the overlay stops redrawing");
    }

    #[test]
    fn a_lens_button_latches_and_its_key_takes_over() {
        use KeyMode::{Hold, Toggle};
        let mut latched = false;
        assert!(lens_shows(&mut latched, Hold, true, true), "hold key held: shows");
        assert!(!lens_shows(&mut latched, Hold, false, false), "released: gone");
        latched = true; // the button
        assert!(lens_shows(&mut latched, Hold, false, false), "button on: stays without a key");
        assert!(lens_shows(&mut latched, Hold, true, true) && !latched, "a hold press ends the latch ...");
        assert!(!lens_shows(&mut latched, Hold, false, false), "... so the release switches it off");
        latched = true; // the button again
        assert!(lens_shows(&mut latched, Toggle, true, false), "toggle: a held key changes nothing");
        assert!(!lens_shows(&mut latched, Toggle, true, true), "toggle: a press switches it off");
        assert!(lens_shows(&mut latched, Toggle, true, true), "and on again");
    }

    #[test]
    fn aim_holds_or_toggles_and_a_reset_ends_a_toggle() {
        use KeyMode::{Hold, Toggle};
        assert!(aim_toward(false, Hold, true, true, false), "hold: aiming while held");
        assert!(!aim_toward(true, Hold, false, false, false), "hold: not once released");
        let mut a = aim_toward(false, Toggle, true, true, false);
        assert!(a, "toggle: a press starts aiming");
        a = aim_toward(a, Toggle, false, false, false);
        assert!(a, "toggle: stays after the release");
        assert!(!aim_toward(a, Toggle, true, true, false), "toggle: the next press ends it");
        assert!(!aim_toward(a, Toggle, false, false, true), "a reset ends it");
        assert!(aim_toward(a, Toggle, true, true, true), "a press in the reset tick starts afresh");
    }

    #[test]
    fn a_hint_comes_once_and_for_admin_programs_only_for_games() {
        use system::Trouble::{Elevated, Fullscreen};
        let mut cfg = Config::default();
        cfg.profiles[0].games = vec!["game.exe".into()];
        assert!(hint_due(&cfg, "other.exe", Fullscreen, true));
        assert!(!hint_due(&cfg, "taskmgr.exe", Elevated, true), "not a game");
        assert!(hint_due(&cfg, "game.exe", Elevated, true));
        assert!(hint_due(&cfg, "some title", Elevated, false), "Windows would not name it");
        cfg.hinted_exes.push("game.exe".into());
        assert!(!hint_due(&cfg, "game.exe", Fullscreen, true), "told once");
    }

    #[test]
    fn toast_holds_then_fades_then_goes() {
        let at = |ms, total| toast_opacity(Duration::from_millis(ms), total);
        assert_eq!(at(0, 1000), Some(1.0));
        assert_eq!(at(600, 1000), Some(1.0));
        assert!(at(850, 1000).is_some_and(|a| (a - 0.5).abs() < 1e-3), "half way through the fade");
        assert_eq!(at(1000, 1000), None);
        assert_eq!(at(4000, 5000), Some(1.0), "longer: holds longer");
        assert!(at(4850, 5000).is_some_and(|a| (a - 0.5).abs() < 1e-3), "the fade stays 0.3 s");
        assert_eq!(at(0, 200), Some(1.0));
        assert!(at(100, 200).is_some_and(|a| (a - 0.5).abs() < 1e-3), "shorter than the fade: fades all along");
    }

    #[test]
    fn game_profile_follows_focus_but_manual_switch_sticks() {
        let mut cfg = Config::default();
        cfg.profiles.push(Crosshair { name: "CS".into(), games: vec!["cs2.exe".into()], ..Crosshair::default() });
        let shared = Shared::new(cfg);
        let mut st = shared.lock();
        let mut back = GameReturn::default();
        assert!(follow_game(&mut st, &mut back, Some("CS2.EXE"), true, false), "case-insensitive match");
        assert_eq!(st.cfg.active, 1);
        assert!(st.profile_switched, "the overlay shows the name");
        st.cfg.active = 0; // manual switch while the game stays in front
        assert!(follow_game(&mut st, &mut back, Some("cs2.exe"), false, false));
        assert_eq!(st.cfg.active, 0, "no focus change, no override");
        assert!(!follow_game(&mut st, &mut back, Some("explorer.exe"), true, false));
        assert_eq!(st.cfg.active, 0, "the manual switch cancelled the way back");
        assert!(!follow_game(&mut st, &mut back, None, true, false));
    }

    #[test]
    fn leaving_a_game_goes_back_unless_switched_by_hand() {
        let mut r = GameReturn::default();
        // Profile 2 on, game of profile 0 comes to the front.
        assert_eq!(r.step(2, Some(0), true, false, None), Some(0));
        assert_eq!(r.step(0, Some(0), false, false, None), None, "stays while in front");
        assert_eq!(r.step(0, None, true, true, None), None, "settings window in front: waits");
        assert_eq!(r.step(0, Some(0), true, false, None), None, "back in the game");
        assert_eq!(r.step(0, Some(1), true, false, None), Some(1), "straight to another game");
        assert_eq!(r.step(1, None, true, false, None), Some(2), "back to the profile before the first game");
        assert_eq!(r.step(2, None, false, false, None), None, "only once");
        // A chosen profile instead of the previous one.
        r.step(2, Some(0), true, false, Some(3));
        assert_eq!(r.step(0, None, true, false, Some(3)), Some(3));
        // A switch by hand (here in the settings window) while the game is on cancels it.
        r.step(2, Some(0), true, false, None);
        assert_eq!(r.step(1, None, true, true, None), None);
        assert_eq!(r.step(1, None, true, false, None), None, "the hand-picked profile stays");
        // The game's profile already on: nothing to switch either way.
        assert_eq!(r.step(0, Some(0), true, false, None), None);
        assert_eq!(r.step(0, None, true, false, None), None);
    }
}
