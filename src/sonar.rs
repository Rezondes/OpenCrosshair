//! Sonar: which way loud sounds come from, guessed from the channel levels of what
//! the PC plays. `Detector`, `Arcs` and `Test` are pure; `Listener` feeds the detector from a
//! WASAPI capture of the chosen device (loopback for an output) on its own thread, and only
//! while it lives. Nothing is stored or sent anywhere.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

/// A loud sound from one direction.
#[derive(Clone, Copy, Debug)]
pub struct Event {
    /// Degrees clockwise from straight ahead, -180..=180.
    pub angle: f32,
    /// 0.25..=1, by loudness.
    pub strength: f32,
}

/// The speakers of `WAVEFORMATEXTENSIBLE::dwChannelMask`, bit by bit, as degrees
/// clockwise from ahead. LFE and top center tell no direction.
const SPEAKERS: [Option<f32>; 18] = [
    Some(-30.0),  // front left
    Some(30.0),   // front right
    Some(0.0),    // front center
    None,         // LFE
    Some(-150.0), // back left
    Some(150.0),  // back right
    Some(-15.0),  // front left of center
    Some(15.0),   // front right of center
    Some(180.0),  // back center
    Some(-90.0),  // side left
    Some(90.0),   // side right
    None,         // top center
    Some(-30.0),  // top front left
    Some(0.0),    // top front center
    Some(30.0),   // top front right
    Some(-150.0), // top back left
    Some(180.0),  // top back center
    Some(150.0),  // top back right
];
/// Back, side and top back speakers: only with one of these can front be told from back.
const REAR: u32 = 0x10 | 0x20 | 0x100 | 0x200 | 0x400 | 0x8000 | 0x10000 | 0x20000;

/// Direction of each channel as (right, ahead), `None` where a channel has none.
/// Without rear speakers (stereo) a channel is only left or right.
fn channel_dirs(channels: usize, mask: u32) -> Vec<Option<(f32, f32)>> {
    // Some drivers leave the mask empty; then the usual layout for the channel count.
    let mask = match (mask, channels) {
        (0, 2) => 0x3,
        (0, 4) => 0x33,
        (0, 6) => 0x3F,
        (0, 8) => 0x63F,
        _ => mask,
    };
    let rear = mask & REAR != 0;
    let mut dirs: Vec<_> = (0..SPEAKERS.len())
        .filter(|b| mask & (1 << b) != 0)
        .map(|b| {
            let a = SPEAKERS[b]?.to_radians();
            let (x, y) = (a.sin(), a.cos());
            if rear { Some((x, y)) } else { (x.abs() > 0.1).then(|| (x.signum(), 0.0)) }
        })
        .collect();
    dirs.resize(channels, None);
    dirs
}

/// Energy is measured over blocks this long, in seconds.
const BLOCK: f32 = 0.02;
/// Below this mean square (-60 dBFS) a channel counts as silent.
const FLOOR: f32 = 1e-6;
/// The background level follows a louder sound this slowly, in seconds, so steady music
/// or ambience stops counting within about a second; and a quieter one this fast, so
/// soft sounds count again soon after a loud one.
const RISE: f32 = 1.5;
const FALL: f32 = 0.3;
/// How lopsided a sound must be: a sound spread evenly over all speakers shows nothing,
/// and so does a centered one on stereo (your own steps and shots, most music).
// ponytail: on 5.1 and 7.1 a sound on the front pair alone points ahead, your own shots
// included; skip the arc ahead there if that turns out to be noise.
const MIN_SPREAD: f32 = 0.3;

/// Finds sudden loud sounds that come from one side.
pub struct Detector {
    dirs: Vec<Option<(f32, f32)>>,
    block: usize,
    sums: Vec<f32>,
    frames: usize,
    /// Slowly adapting mean square per channel; `None` until the first block.
    background: Option<Vec<f32>>,
}

impl Detector {
    pub fn new(channels: usize, mask: u32, rate: u32) -> Self {
        let block = ((rate as f32 * BLOCK) as usize).max(1);
        Self { dirs: channel_dirs(channels, mask), block, sums: vec![0.0; channels], frames: 0, background: None }
    }

    /// Takes interleaved samples and calls `hit` for every block that brings a sound
    /// clearly above the background from one direction. `sensitivity` is 0..=1.
    pub fn feed(&mut self, samples: &[f32], sensitivity: f32, mut hit: impl FnMut(Event)) {
        for frame in samples.chunks_exact(self.sums.len().max(1)) {
            self.sums.iter_mut().zip(frame).for_each(|(s, v)| *s += v * v);
            self.frames += 1;
            if self.frames == self.block
                && let Some(e) = self.end_block(sensitivity)
            {
                hit(e);
            }
        }
    }

    fn end_block(&mut self, sensitivity: f32) -> Option<Event> {
        let n = self.frames as f32;
        let energy: Vec<f32> = self.sums.iter().map(|s| s / n).collect();
        self.sums.fill(0.0);
        self.frames = 0;
        let Some(background) = &mut self.background else {
            self.background = Some(energy);
            return None;
        };
        // Clearly louder: 12 dB above the background at the lowest sensitivity, 3 dB at the highest.
        let ratio = 10f32.powf((12.0 - 9.0 * sensitivity) / 10.0);
        let (mut x, mut y, mut total) = (0.0, 0.0, 0.0);
        for ((&e, b), dir) in energy.iter().zip(background.iter_mut()).zip(&self.dirs) {
            let excess = if e > FLOOR { (e - ratio * *b).max(0.0) } else { 0.0 };
            *b += (e - *b) * (BLOCK / if e > *b { RISE } else { FALL });
            if let Some((dx, dy)) = dir {
                (x, y, total) = (x + excess * dx, y + excess * dy, total + excess);
            }
        }
        if total <= 0.0 || f32::hypot(x, y) < MIN_SPREAD * total {
            return None;
        }
        // -50 dBFS or quieter shows faintly, -10 dBFS (a close shot) at full strength.
        let db = 10.0 * total.log10();
        Some(Event { angle: x.atan2(y).to_degrees(), strength: ((db + 50.0) / 40.0).clamp(0.25, 1.0) })
    }
}

/// How long a lit arc takes to fade out, in seconds.
const FADE: f32 = 0.8;
/// Opacity steps; the overlay redraws only when an arc changes by one.
const STEPS: f32 = 20.0;

/// Eight arcs around the crosshair, the first straight ahead (up), then clockwise:
/// strength and seconds since lit.
#[derive(Default)]
pub struct Arcs([(f32, f32); 8]);

impl Arcs {
    pub fn hit(&mut self, e: Event) {
        let arc = &mut self.0[((e.angle / 45.0).round() as i32).rem_euclid(8) as usize];
        if e.strength >= arc.0 * (1.0 - arc.1 / FADE) {
            *arc = (e.strength, 0.0);
        }
    }

    pub fn tick(&mut self, dt: f32) {
        self.0.iter_mut().for_each(|a| a.1 = (a.1 + dt).min(FADE));
    }

    /// Opacity of each arc in steps of 1/20, 0 once faded.
    pub fn alphas(&self) -> [f32; 8] {
        self.0.map(|(s, age)| (s * (1.0 - age / FADE) * STEPS).ceil() / STEPS)
    }
}

/// A direction test lights one arc after the other this far apart, in seconds.
const TEST_STEP: f32 = 0.3;

/// Lights each arc once in turn, clockwise from ahead, so the user sees where and how
/// the arcs show. Holds how many are lit.
#[derive(Default)]
pub struct Test(usize);

impl Test {
    /// Lights the arcs due `t` seconds after the test started; false once the last has faded.
    pub fn run(&mut self, t: f32, arcs: &mut Arcs) -> bool {
        while self.0 < 8 && self.0 as f32 * TEST_STEP <= t {
            arcs.hit(Event { angle: self.0 as f32 * 45.0, strength: 1.0 });
            self.0 += 1;
        }
        t < 7.0 * TEST_STEP + FADE
    }
}

/// Level meter reading of a sample peak: -60 dBFS or quieter is empty, 0 dBFS full.
fn meter(peak: f32) -> f32 {
    if peak <= 0.0 { 0.0 } else { (1.0 + 20.0 * peak.log10() / 60.0).clamp(0.0, 1.0) }
}

/// Why the sonar hears nothing, for the settings window.
#[derive(Clone, PartialEq, Debug)]
pub enum Problem {
    /// No output device, or the chosen one is not there.
    NoDevice,
    /// The capture failed, with Windows' message.
    Failed(String),
}

/// HRESULT_FROM_WIN32(ERROR_NOT_FOUND): what Windows answers without a default output.
const NOT_FOUND: windows::core::HRESULT = windows::core::HRESULT(0x8007_0490_u32 as i32);

fn problem_of(e: &windows::core::Error) -> Problem {
    if e.code() == NOT_FOUND { Problem::NoDevice } else { Problem::Failed(e.message()) }
}

/// Listens to an output device on its own thread while this lives.
pub struct Listener {
    /// As in `config::Sonar::device`; empty follows the Windows default.
    pub device: String,
    /// Percent. The thread holds only a weak reference: dropping this stops it.
    sensitivity: Arc<AtomicU32>,
    /// What arrives from the device, as `meter` reads it, in f32 bits; it falls from full
    /// to empty within a second, so a short sound stays readable.
    level: Arc<AtomicU32>,
    pub events: Receiver<Event>,
    /// The last failure, until a capture runs again.
    problem: Arc<Mutex<Option<Problem>>>,
}

impl Listener {
    pub fn start(sensitivity: u32, device: String) -> Self {
        let sensitivity = Arc::new(AtomicU32::new(sensitivity));
        let level = Arc::new(AtomicU32::new(0));
        let (tx, events) = channel();
        let alive = Arc::downgrade(&sensitivity);
        let problem = Arc::new(Mutex::new(None));
        let (want, meter, failed) = (device.clone(), level.clone(), problem.clone());
        std::thread::spawn(move || listen(alive, tx, &want, &meter, &failed));
        Self { device, sensitivity, level, events, problem }
    }

    /// Why nothing is heard now, if a capture failed and none runs since.
    pub fn problem(&self) -> Option<Problem> {
        self.problem.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_sensitivity(&self, percent: u32) {
        self.sensitivity.store(percent, Ordering::Relaxed);
    }

    /// Loudness of what arrives from the device now, 0..=1; 0 also without a device.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }
}

/// Runs until the `Listener` is dropped. No device, a failed capture or a lost device
/// is logged, noted in `problem` and tried again a little later.
fn listen(alive: Weak<AtomicU32>, tx: Sender<Event>, want: &str, level: &AtomicU32, problem: &Mutex<Option<Problem>>) {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    while alive.strong_count() > 0 {
        if let Err(e) = capture(&alive, &tx, want, level, problem) {
            level.store(0, Ordering::Relaxed); // nothing arrives meanwhile
            eprintln!("sonar: {e}");
            *problem.lock().unwrap_or_else(|e| e.into_inner()) = Some(problem_of(&e));
            std::thread::sleep(Duration::from_secs(2));
        }
    }
    // Every COM object lived inside `capture`, so all are released by now.
    if com.is_ok() {
        unsafe { CoUninitialize() };
    }
}

/// Friendly name of an output device, such as "Speakers (Realtek(R) Audio)".
unsafe fn device_name(d: &windows::Win32::Media::Audio::IMMDevice) -> windows::core::Result<String> {
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::System::Com::STGM_READ;
    // PKEY_Device_FriendlyName, local so the feature list stays short.
    const FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
    unsafe { Ok(d.OpenPropertyStore(STGM_READ)?.GetValue(&FRIENDLY_NAME)?.to_string()) }
}

/// Names of the active audio devices, outputs first, then inputs (such as a mixer's
/// game mix), for choosing one to listen to.
pub fn audio_devices() -> Vec<String> {
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let names = (|| -> windows::core::Result<Vec<String>> {
        unsafe {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let mut names = Vec::new();
            for flow in [eRender, eCapture] {
                let list = devices.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
                for i in 0..list.GetCount()? {
                    names.push(device_name(&list.Item(i)?)?);
                }
            }
            Ok(names)
        }
    })()
    .unwrap_or_default();
    if com.is_ok() {
        unsafe { CoUninitialize() };
    }
    names
}

/// The active output or input device whose name contains `want` (case ignored), or
/// the default output when `want` is empty. Outputs are searched first.
// ponytail: matched by name, enough while names differ; key by GetId if two devices share one.
unsafe fn open_device(devices: &windows::Win32::Media::Audio::IMMDeviceEnumerator, want: &str) -> windows::core::Result<windows::Win32::Media::Audio::IMMDevice> {
    use windows::Win32::Media::Audio::*;
    unsafe {
        if want.is_empty() {
            return devices.GetDefaultAudioEndpoint(eRender, eConsole);
        }
        let want = want.to_lowercase();
        for flow in [eRender, eCapture] {
            let list = devices.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
            for i in 0..list.GetCount()? {
                let d = list.Item(i)?;
                if device_name(&d)?.to_lowercase().contains(&want) {
                    return Ok(d);
                }
            }
        }
        Err(windows::core::Error::new(NOT_FOUND, format!("no audio device named {want:?}")))
    }
}

/// Capture of the device `want` (see [`open_device`]; loopback for an output) into a detector,
/// until the `Listener` is gone or, when following the default, another device becomes
/// the default (then Ok, to reopen on that one). Keeps `level` up to date (see `Listener::level`).
fn capture(alive: &Weak<AtomicU32>, tx: &Sender<Event>, want: &str, level: &AtomicU32, problem: &Mutex<Option<Problem>>) -> windows::core::Result<()> {
    use windows::Win32::Foundation::E_FAIL;
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
    use windows::core::{Error, GUID, Interface};
    // Local, so the feature lists stay short: WAVE_FORMAT_IEEE_FLOAT, WAVE_FORMAT_EXTENSIBLE
    // and KSDATAFORMAT_SUBTYPE_IEEE_FLOAT.
    const FLOAT: u16 = 3;
    const EXTENSIBLE: u16 = 0xFFFE;
    const FLOAT_SUBTYPE: GUID = GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);
    let id = |d: &IMMDevice| -> windows::core::Result<String> {
        unsafe {
            let p = d.GetId()?;
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const _));
            Ok(s)
        }
    };
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = open_device(&devices, want)?;
        let device_id = id(&device)?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let format = client.GetMixFormat()?;
        // The format structs are packed: copy fields out, never borrow them.
        let f = *format;
        let (tag, channels, rate, bits) = (f.wFormatTag, f.nChannels as usize, f.nSamplesPerSec, f.wBitsPerSample);
        let (sub, mask) = if tag == EXTENSIBLE && f.cbSize >= 22 {
            let x = *(format as *const WAVEFORMATEXTENSIBLE);
            ({ x.SubFormat }, x.dwChannelMask)
        } else {
            (GUID::zeroed(), 0)
        };
        // The shared mix format is 32-bit float on every current Windows.
        let float = bits == 32 && (tag == FLOAT || sub == FLOAT_SUBTYPE);
        let init = if float && channels > 0 {
            // An output is heard through loopback, an input is recorded as it is.
            let output = device.cast::<IMMEndpoint>()?.GetDataFlow()? == eRender;
            let flags = if output { AUDCLNT_STREAMFLAGS_LOOPBACK } else { 0 };
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, format, None)
        } else {
            Err(Error::new(E_FAIL, format!("unsupported mix format {tag:#x} with {bits} bits")))
        };
        CoTaskMemFree(Some(format as *const _));
        init?;
        let packets: IAudioCaptureClient = client.GetService()?;
        let mut detector = Detector::new(channels, mask, rate);
        let mut zeros = Vec::new();
        let mut checked = Instant::now();
        let (mut shown, mut metered) = (0.0f32, Instant::now());
        client.Start()?;
        *problem.lock().unwrap_or_else(|e| e.into_inner()) = None; // runs again
        let result = (|| -> windows::core::Result<()> {
            loop {
                let Some(sensitivity) = alive.upgrade() else { return Ok(()) };
                let sensitivity = sensitivity.load(Ordering::Relaxed) as f32 / 100.0;
                let mut peak = 0.0f32;
                // Nothing arrives while nothing plays.
                while packets.GetNextPacketSize()? > 0 {
                    let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                    packets.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                    let n = frames as usize * channels;
                    let samples = if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                        zeros.resize(n, 0.0);
                        &zeros[..n]
                    } else {
                        std::slice::from_raw_parts(data as *const f32, n)
                    };
                    peak = samples.iter().fold(peak, |m, v| m.max(v.abs()));
                    detector.feed(samples, sensitivity, |e| {
                        let _ = tx.send(e);
                    });
                    packets.ReleaseBuffer(frames)?;
                }
                shown = meter(peak).max(shown - metered.elapsed().as_secs_f32());
                metered = Instant::now();
                level.store(shown.to_bits(), Ordering::Relaxed);
                if want.is_empty() && checked.elapsed() > Duration::from_secs(2) {
                    checked = Instant::now();
                    if id(&devices.GetDefaultAudioEndpoint(eRender, eConsole)?)? != device_id {
                        return Ok(());
                    }
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        })();
        let _ = client.Stop();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48000;

    /// `secs` of interleaved samples, channel `c` a sine of amplitude `amp[c]`.
    fn tone(amp: &[f32], secs: f32) -> Vec<f32> {
        let frames = (RATE as f32 * secs) as usize;
        (0..frames).flat_map(|i| amp.iter().map(move |a| a * (i as f32 * 440.0 * std::f32::consts::TAU / RATE as f32).sin())).collect()
    }

    #[test]
    fn a_missing_device_reads_as_no_device_and_other_failures_keep_their_message() {
        assert_eq!(problem_of(&windows::core::Error::new(NOT_FOUND, "gone")), Problem::NoDevice);
        let failed = problem_of(&windows::core::Error::new(windows::Win32::Foundation::E_FAIL, "unsupported mix format"));
        assert!(matches!(failed, Problem::Failed(m) if !m.is_empty()));
    }

    /// Events from `parts` fed in order, each tagged with the part it came in.
    fn events(channels: usize, mask: u32, parts: &[Vec<f32>]) -> Vec<(usize, Event)> {
        let mut d = Detector::new(channels, mask, RATE);
        let mut out = vec![];
        for (i, p) in parts.iter().enumerate() {
            d.feed(p, 0.5, |e| out.push((i, e)));
        }
        out
    }

    fn quiet(channels: usize) -> Vec<f32> {
        tone(&vec![0.002; channels], 1.0)
    }

    #[test]
    fn a_burst_on_one_side_of_stereo_points_there() {
        for (amp, want) in [([0.5, 0.0], -90.0), ([0.0, 0.5], 90.0), ([0.5, 0.1], -90.0)] {
            let hits = events(2, 0x3, &[quiet(2), tone(&amp, 0.05)]);
            assert!(!hits.is_empty(), "{amp:?} is heard");
            for (part, e) in hits {
                assert_eq!(part, 1, "nothing during the quiet part");
                assert!((e.angle - want).abs() < 1.0, "{amp:?} comes from {} degrees", e.angle);
                assert!(e.strength > 0.5, "a loud burst is strong: {}", e.strength);
            }
        }
    }

    #[test]
    fn a_centered_stereo_burst_shows_nothing() {
        // Your own shots and steps: stereo cannot say whether they are ahead or behind.
        assert!(events(2, 0x3, &[quiet(2), tone(&[0.5, 0.5], 0.05)]).is_empty());
    }

    #[test]
    fn rear_channels_of_7_1_point_behind() {
        // FL FR FC LFE BL BR SL SR
        let rear = [0.0, 0.0, 0.0, 0.0, 0.5, 0.5, 0.0, 0.0];
        let hits = events(8, 0x63F, &[quiet(8), tone(&rear, 0.05)]);
        assert!(!hits.is_empty());
        assert!(hits.iter().all(|(_, e)| e.angle.abs() > 179.0), "{hits:?}");
        let mut arcs = Arcs::default();
        hits.iter().for_each(|(_, e)| arcs.hit(*e));
        assert!(arcs.alphas()[4] > 0.5 && arcs.alphas().iter().filter(|&&a| a > 0.0).count() == 1, "only the arc below lights");
        // The same layout without a mask, and the side pair of 5.1.
        let hits = events(8, 0, &[quiet(8), tone(&rear, 0.05)]);
        assert!(!hits.is_empty() && hits.iter().all(|(_, e)| e.angle.abs() > 179.0), "{hits:?}");
        let side = [0.0, 0.0, 0.0, 0.0, 0.0, 0.5];
        let hits = events(6, 0x60F, &[quiet(6), tone(&side, 0.05)]);
        assert!(!hits.is_empty() && hits.iter().all(|(_, e)| (e.angle - 90.0).abs() < 1.0), "{hits:?}");
    }

    #[test]
    fn surround_tells_ahead_but_not_an_even_sound() {
        let front = [0.5, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let hits = events(8, 0x63F, &[quiet(8), tone(&front, 0.05)]);
        assert!(!hits.is_empty() && hits.iter().all(|(_, e)| e.angle.abs() < 1.0), "the front pair points ahead: {hits:?}");
        let even = [0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5];
        assert!(events(8, 0x63F, &[quiet(8), tone(&even, 0.05)]).is_empty(), "all speakers alike: no direction");
    }

    #[test]
    fn a_steady_tone_stops_counting_once_adapted() {
        let hits = events(2, 0x3, &[vec![0.0; 2 * RATE as usize], tone(&[0.3, 0.0], 1.0), tone(&[0.3, 0.0], 3.0)]);
        assert!(hits.iter().any(|(p, _)| *p == 1), "the tone starting is a sound");
        assert!(hits.iter().all(|(p, _)| *p == 1), "a tone going on is not: {} events later", hits.iter().filter(|(p, _)| *p == 2).count());
    }

    #[test]
    fn arcs_fade_out_and_a_weaker_sound_does_not_dim_them() {
        let mut arcs = Arcs::default();
        assert_eq!(arcs.alphas(), [0.0; 8]);
        arcs.hit(Event { angle: -90.0, strength: 1.0 });
        arcs.tick(0.4);
        arcs.hit(Event { angle: -95.0, strength: 0.3 });
        assert_eq!(arcs.alphas()[6], 0.5, "left, half faded, not reset to the weak one");
        arcs.tick(0.39);
        assert!(arcs.alphas()[6] > 0.0);
        arcs.tick(0.02);
        assert_eq!(arcs.alphas(), [0.0; 8], "gone after 0.8 s");
    }

    #[test]
    fn a_test_lights_each_arc_in_turn_then_ends() {
        let (mut test, mut arcs) = (Test::default(), Arcs::default());
        assert!(test.run(0.0, &mut arcs));
        assert_eq!(arcs.alphas(), [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], "ahead first, at full strength");
        arcs.tick(0.65);
        assert!(test.run(0.65, &mut arcs));
        let a = arcs.alphas();
        assert!(a[0] > 0.0 && a[0] < 0.5 && a[1] == 1.0 && a[2] == 1.0 && a[3] == 0.0, "then clockwise, 0.3 s apart: {a:?}");
        assert!(test.run(2.2, &mut arcs));
        assert_eq!(arcs.alphas()[7], 1.0, "the last one, ahead left");
        assert!(!test.run(2.95, &mut arcs), "over once it has faded");
    }

    #[test]
    fn the_meter_reads_60_db() {
        assert_eq!((meter(0.0), meter(0.0005), meter(1.0), meter(2.0)), (0.0, 0.0, 1.0, 1.0), "-66 dBFS is empty, clipping full");
        assert!((meter(0.0316) - 0.5).abs() < 0.01, "-30 dBFS is half");
    }

    /// Opens loopback on this machine's default output for about a second. Nothing may
    /// play meanwhile, so it checks only that capture opens, runs and stops cleanly.
    #[test]
    #[ignore = "needs an audio output device"]
    fn loopback_opens_runs_and_stops() {
        let alive = Arc::new(AtomicU32::new(50));
        let weak = Arc::downgrade(&alive);
        let (tx, rx) = channel();
        let t = std::thread::spawn(move || {
            use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
            unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).unwrap() };
            let r = capture(&weak, &tx, "", &AtomicU32::new(0), &Mutex::new(None));
            unsafe { CoUninitialize() };
            r
        });
        std::thread::sleep(Duration::from_secs(1));
        let stopped = Instant::now();
        drop(alive);
        t.join().unwrap().expect("loopback capture");
        println!("stopped after {:?}, {} events", stopped.elapsed(), rx.try_iter().count());
        assert!(stopped.elapsed() < Duration::from_millis(500));
    }

    /// `SONAR_DEVICE="Ingame Mic" cargo test hears_a_named_device -- --ignored --nocapture`
    /// while a game plays on that output or input: prints every event for 20 seconds.
    #[test]
    #[ignore = "needs a playing output device named in SONAR_DEVICE"]
    fn hears_a_named_device() {
        println!("audio devices: {:?}", audio_devices());
        let want = std::env::var("SONAR_DEVICE").unwrap_or_default();
        let alive = Arc::new(AtomicU32::new(50));
        let weak = Arc::downgrade(&alive);
        let (tx, rx) = channel();
        let t = std::thread::spawn(move || {
            use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
            unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).unwrap() };
            let r = capture(&weak, &tx, &want, &AtomicU32::new(0), &Mutex::new(None));
            unsafe { CoUninitialize() };
            r
        });
        let start = Instant::now();
        let mut n = 0;
        while start.elapsed() < Duration::from_secs(20) {
            while let Ok(e) = rx.try_recv() {
                n += 1;
                println!("{:6.2}s  angle {:7.1}  strength {:.2}", start.elapsed().as_secs_f32(), e.angle, e.strength);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(alive);
        t.join().unwrap().expect("loopback capture");
        println!("{n} events in 20 s");
    }
}
