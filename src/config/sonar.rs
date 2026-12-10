//! Settings of the sonar arcs; the sound capture and the arcs live in `crate::sonar`.

use super::Rgba;
use serde::{Deserialize, Serialize};

/// Arcs around the crosshair that light up toward loud sounds (see `sonar.rs`).
/// Global: it is about the audio, not the crosshair look.
#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Sonar {
    pub enabled: bool,
    /// Name of the output device to listen to; empty follows the Windows default.
    pub device: String,
    /// Higher lights up on sounds closer to the background level.
    pub sensitivity: u32,
    /// From the crosshair center to the middle of the arcs.
    pub radius: u32,
    /// Arc thickness.
    pub size: u32,
    pub color: Rgba,
}

impl Default for Sonar {
    fn default() -> Self {
        Self { enabled: false, device: String::new(), sensitivity: 50, radius: 60, size: 6, color: [255, 170, 0, 255] }
    }
}
