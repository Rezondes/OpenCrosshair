//! Counter-Strike crosshair share codes: the legacy `CSGO-xxxxx-...` codes (versions
//! 1, 3 and 4) and the newer 44 character `CS...` code. Format as in akiver/csgo-sharecode.
//!
//! The result only approximates the CS crosshair: CS draws dynamic styles, split
//! lines and scales with the game resolution, this app draws a static crosshair in
//! screen pixels. Sizes are converted for a 1080p screen. The code is untrusted
//! input; the caller clamps the result with `Crosshair::sanitize`.

use crate::config::{Crosshair, Dot, Lines, Outline, Rgba, Ring};
use crate::i18n::t;

const DICT: &str = "ABCDEFGHJKLMNOPQRSTUVWXYZabcdefhijkmnopqrstuvwxyz23456789";
/// Every size is converted to pixels on a screen this tall.
const REF_HEIGHT: f32 = 1080.0;
const BLACK: Rgba = [0, 0, 0, 255];

fn invalid() -> String {
    t(
        "Invalid Counter-Strike crosshair code (wrong length, character or checksum).",
        "Ungültiger Counter-Strike-Crosshair-Code (falsche Länge, falsches Zeichen oder Prüfsumme).",
    )
    .into()
}

/// The bytes of a legacy (18) or new (32) code, checksum checked. The code is a
/// number in base 57, least significant character first; it does not fit a u128,
/// so it is multiplied into the byte array directly.
fn code_bytes(code: &str) -> Result<Vec<u8>, String> {
    let s: String = code.chars().filter(|&c| c != '-').collect();
    // The length decides, not the prefix: a new code may start with "CSGO" too.
    let (digits, len) = match s.chars().count() {
        46 => (s.strip_prefix("CS"), 32),
        29 => (s.strip_prefix("CSGO"), 18),
        _ => (None, 0),
    };
    let mut out = vec![0u8; len];
    for c in digits.ok_or_else(invalid)?.chars().rev() {
        let mut carry = DICT.find(c).ok_or_else(invalid)? as u32;
        for b in out.iter_mut().rev() {
            let v = *b as u32 * 57 + carry;
            *b = v as u8;
            carry = v >> 8;
        }
        if carry != 0 {
            return Err(invalid());
        }
    }
    if out[0] != out[1..].iter().fold(0u8, |s, &b| s.wrapping_add(b)) {
        return Err(invalid());
    }
    Ok(out)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Shape {
    Cross,
    Circle,
    DotOnly,
}

/// What this app can use of a CS crosshair, sizes in pixels at `REF_HEIGHT`.
struct Cs {
    shape: Shape,
    length: f32,
    thickness: f32,
    gap: f32,
    /// Outline width, `None` when off.
    outline: Option<f32>,
    outline_color: Rgba,
    color: Rgba,
    dot: bool,
    t_style: bool,
}

/// Styles of the pixel codes: 1 and 3 are circles, 6 is dot only. The quad and
/// square styles (7 to 9) and every dynamic style become a static cross.
fn shape(style: u8) -> Shape {
    match style {
        1 | 3 => Shape::Circle,
        6 => Shape::DotOnly,
        _ => Shape::Cross,
    }
}

/// Pixel codes are made for a screen height; CS raises it to at least 240.
fn scale(screen_height: u16) -> f32 {
    if screen_height == 0 { 1.0 } else { REF_HEIGHT / screen_height.max(240) as f32 }
}

/// Version 1: CS:GO units, not pixels. From memory of the Source crosshair code
/// (unverified): sizes scale with screen height / 480, the gap is about 4 px plus
/// its value. All CS:GO styles become a static cross.
fn legacy_v1(b: &[u8]) -> Cs {
    let unit = REF_HEIGHT / 480.0;
    // UNVERIFIED, from memory: the preset colors behind cl_crosshaircolor 0 to 4; 5 is custom RGB.
    const PRESETS: [Rgba; 5] = [[250, 50, 50, 255], [50, 250, 50, 255], [250, 250, 50, 255], [50, 50, 250, 255], [50, 250, 250, 255]];
    let mut color = PRESETS.get((b[10] & 7) as usize).copied().unwrap_or([b[4], b[5], b[6], 255]);
    color[3] = if b[13] & 0x40 != 0 { b[7] } else { 255 };
    Cs {
        shape: Shape::Cross,
        length: b[14] as f32 / 10.0 * unit,
        thickness: b[12] as f32 / 10.0 * unit,
        gap: b[2] as i8 as f32 / 10.0 + 4.0,
        outline: (b[10] & 8 != 0).then_some(b[3] as f32 / 2.0),
        outline_color: BLACK,
        color,
        dot: b[13] & 0x10 != 0,
        t_style: b[13] & 0x80 != 0,
    }
}

/// Versions 3 and 4: pixels at the stored screen height. Half outline counts as full.
fn legacy_pixels(b: &[u8]) -> Cs {
    let s = scale(u16::from_le_bytes([b[14], b[15]]));
    let bits = u32::from_le_bytes([b[10], b[11], b[12], b[13]]);
    let outline = if b[1] == 3 { b[2] & 0x20 != 0 } else { (b[13] >> 4) & 3 != 0 };
    Cs {
        shape: shape(b[2] & 0xF),
        length: b[8] as f32 * s,
        thickness: ((bits >> 23) & 0x1F) as f32 * s,
        gap: b[7] as f32 * s,
        outline: outline.then_some(1.0),
        outline_color: BLACK,
        color: [b[3], b[4], b[5], b[6]],
        dot: b[2] & 0x40 != 0,
        t_style: b[2] & 0x80 != 0,
    }
}

/// The new `CS...` code, version 1: pixels at the stored screen height, own outline color.
fn cs2(b: &[u8]) -> Result<Cs, String> {
    let height = u16::from_le_bytes([b[2], b[3]]);
    if height == 0 {
        return Err(invalid());
    }
    let s = scale(height);
    Ok(Cs {
        shape: shape((b[4] & 0x1F).min(9)),
        length: b[16] as f32 * s,
        thickness: (b[13] & 0x3F).min(32) as f32 * s,
        gap: i16::from_le_bytes([b[14], b[15]]).clamp(-3840, 3840) as f32 * s,
        outline: (b[13] >> 6 != 0).then_some(1.0),
        outline_color: [b[9], b[10], b[11], b[12]],
        color: [b[5], b[6], b[7], b[8]],
        dot: b[4] & 0x40 != 0,
        t_style: b[4] & 0x80 != 0,
    })
}

impl Cs {
    /// Lines for a cross, a ring through the middle of the arms for a circle; the dot
    /// is as large as the lines are thick.
    fn crosshair(&self) -> Crosshair {
        let px = |v: f32| v.round().max(0.0) as u32;
        let outline = Outline { enabled: self.outline.is_some(), thickness: px(self.outline.unwrap_or(1.0)).max(1).into(), color: self.outline_color, adaptive: false };
        let (length, thickness, gap, color) = (px(self.length), px(self.thickness).max(1), px(self.gap), self.color);
        Crosshair {
            name: t("CS crosshair", "CS-Crosshair").into(),
            lines: Lines { enabled: self.shape == Shape::Cross, length: length.into(), thickness: thickness.into(), gap: gap.into(), t_style: self.t_style, color, adaptive: false, outline },
            dot: Dot { enabled: self.dot || self.shape == Shape::DotOnly, size: thickness.into(), color, outline, ..Dot::default() },
            ring: Ring { enabled: self.shape == Shape::Circle, radius: (gap + length / 2).max(1).into(), thickness: thickness.into(), color, adaptive: false, outline },
            ..Crosshair::default()
        }
    }
}

/// The crosshair of a Counter-Strike code, not yet sanitized.
pub fn decode(code: &str) -> Result<Crosshair, String> {
    let b = code_bytes(code.trim())?;
    let cs = match (b.len(), b[1]) {
        (18, 1) => legacy_v1(&b),
        (18, 3 | 4) => legacy_pixels(&b),
        (32, 1) => cs2(&b)?,
        (_, v) => return Err(format!("{} {v}", t("Unsupported Counter-Strike code version:", "Nicht unterstützte Counter-Strike-Code-Version:"))),
    };
    Ok(cs.crosshair())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_the_reference_codes_exactly() {
        let cases: [(&str, [u8; 18]); 4] = [
            ("CSGO-Cn37R-YE7vo-pLCAL-aURmZ-z6zkG", [105, 1, 243, 4, 175, 81, 213, 137, 6, 30, 109, 84, 12, 244, 46, 0, 0, 0]),
            ("CSGO-LibdP-VCVEd-ESayK-rSivi-2UBtG", [107, 1, 10, 2, 50, 250, 50, 200, 7, 30, 161, 53, 5, 6, 50, 0, 0, 0]),
            ("CSGO-WsnnD-eHaMw-QNDf9-oxuDh-ydOUD", [53, 1, 234, 2, 50, 250, 50, 200, 131, 30, 9, 170, 6, 100, 100, 0, 0, 0]),
            ("CSGO-MnUCC-89iG7-2cVar-wy7Yn-amCpF", [90, 3, 102, 252, 15, 192, 255, 4, 8, 255, 7, 58, 158, 1, 56, 4, 0, 0]),
        ];
        for (code, bytes) in cases {
            assert_eq!(code_bytes(code).unwrap(), bytes, "{code}");
        }
        let new = code_bytes("CSvbPubOq37zTGqtsPTP5QTrp5CB4xFXiKRLfzJsm49ZRe").unwrap();
        assert_eq!((new.len(), new[1]), (32, 1), "the new code passes the checksum");
        assert!(decode("CSvbPubOq37zTGqtsPTP5QTrp5CB4xFXiKRLfzJsm49ZRe").is_ok());
    }

    #[test]
    fn rejects_bad_codes() {
        assert!(decode("CSGO-L9spZ-ihuov-cyhtE-kxbqa-FkBAA").is_err(), "checksum");
        assert!(decode("CSGO-eRqP8-AkrwM-3Wsqh-pKDTh-eAPtQ").is_err(), "version 2");
        assert!(decode(&format!("CS{}", "9".repeat(44))).is_err(), "too large for 32 bytes");
        assert!(decode("CSGO-Cn37R-YE7vo-pLCAL-aURmZ-z6zk").is_err(), "too short");
        assert!(decode("CSGO-Cn37R-YE7vo-pLCAL-aURmZ-z6zkÄ").is_err(), "not in the alphabet");
    }

    #[test]
    fn maps_onto_the_crosshair_model() {
        // A: custom color with alpha, outline 2, dot, T-style, gap -1.3, thickness 1.2, length 4.6.
        let a = Crosshair::from_share_code("CSGO-Cn37R-YE7vo-pLCAL-aURmZ-z6zkG").unwrap();
        assert!(a.lines.enabled && a.lines.t_style && a.dot.enabled);
        assert_eq!(a.lines.color, [175, 81, 213, 137]);
        assert_eq!((a.lines.outline.enabled, a.lines.outline.thickness.get()), (true, 2));
        assert_eq!((a.lines.gap.get(), a.lines.thickness.get(), a.lines.length.get()), (3, 3, 10));
        // B: preset color 1 without alpha, outline off.
        let b = Crosshair::from_share_code("CSGO-LibdP-VCVEd-ESayK-rSivi-2UBtG").unwrap();
        assert_eq!(b.lines.color, [50, 250, 50, 255]);
        assert!(!b.lines.outline.enabled && !b.dot.enabled);
        // v3: dot only style at 1080p, pixel sizes kept.
        let v3 = Crosshair::from_share_code("CSGO-MnUCC-89iG7-2cVar-wy7Yn-amCpF").unwrap();
        assert!(!v3.lines.enabled && v3.dot.enabled && v3.dot.outline.enabled);
        assert_eq!((v3.dot.size.get(), v3.dot.color), (3, [252, 15, 192, 255]));
    }
}
