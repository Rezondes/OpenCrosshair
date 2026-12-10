//! Share codes: `OCH1:` and the crosshair as base64 JSON, without the personal parts.
//! Counter-Strike codes come in through `crate::cs_code`.

use super::*;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use crate::i18n::t;

pub const SHARE_PREFIX: &str = "OCH1:";

/// Largest share code or crosshair file accepted; an embedded image is the bulk of it.
pub const MAX_IMPORT_BYTES: usize = 1024 * 1024;

impl Crosshair {
    /// The crosshair as it leaves this machine: the game binding and the lens look are personal.
    /// Also applied to whatever comes in.
    pub fn shareable(&self) -> Crosshair {
        Crosshair { games: Vec::new(), skip_cycle: false, hotkey: Hotkey::default(), lenses: None, monitor: String::new(), ..self.clone() }
    }

    pub fn to_share_code(&self) -> String {
        let json = serde_json::to_vec(&self.shareable()).expect("crosshair serializes");
        format!("{SHARE_PREFIX}{}", URL_SAFE_NO_PAD.encode(json))
    }

    /// Accepts a share code, a Counter-Strike crosshair code or plain JSON.
    pub fn from_share_code(code: &str) -> Result<Self, String> {
        let code = code.trim();
        if code.len() > MAX_IMPORT_BYTES {
            return Err(t("Code is too long.", "Code ist zu lang.").into());
        }
        if code.starts_with("CS") {
            let mut c = crate::cs_code::decode(code)?;
            c.sanitize();
            return Ok(c);
        }
        let json = match code.strip_prefix(SHARE_PREFIX) {
            Some(b64) => URL_SAFE_NO_PAD.decode(b64.trim()).map_err(|e| format!("{} {e}", t("Invalid code:", "Ungültiger Code:")))?,
            None if code.starts_with('{') => code.as_bytes().to_vec(),
            None => return Err(format!("{} {SHARE_PREFIX}, CSGO- {} CS", t("The code must start with", "Der Code muss beginnen mit"), t("or", "oder"))),
        };
        let c: Crosshair = serde_json::from_slice(&json).map_err(|e| format!("{} {e}", t("Invalid crosshair:", "Ungültiges Crosshair:")))?;
        let mut c = c.shareable();
        c.sanitize();
        Ok(c)
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn share_code_roundtrip_and_clamp() {
        let mut c = Crosshair::default();
        c.name = "Test".into();
        c.lines.length = 42.into();
        c.ring.enabled = true;
        c.games = vec!["secret.exe".into()];
        let back = Crosshair::from_share_code(&c.to_share_code()).unwrap();
        assert_eq!(back, Crosshair { games: Vec::new(), ..c }, "game binding is not shared");

        // Hostile values get clamped, garbage is rejected.
        let evil = r#"{"lines":{"length":4000000000,"thickness":0},"opacity":7.0,"image":{"png":"bm90IGEgcG5n"}}"#;
        let e = Crosshair::from_share_code(evil).unwrap();
        assert_eq!((e.lines.length.get(), e.lines.thickness.get(), e.opacity), (MAX_LEN, 1, 1.0));
        assert!(e.image.png.is_empty(), "non-PNG image is dropped");
        assert!(Crosshair::from_share_code("OCH1:!!!").is_err());
        assert!(Crosshair::from_share_code("hello").is_err());
    }

    #[test]
    fn an_old_share_code_without_scale_loads_at_full_size() {
        // Written before `scale` existed.
        let old = format!("{SHARE_PREFIX}{}", URL_SAFE_NO_PAD.encode(r#"{"name":"Old","rotation":0.0,"offset_x":3,"lines":{"gap":2}}"#));
        let c = Crosshair::from_share_code(&old).unwrap();
        assert_eq!((c.name.as_str(), c.scale.get(), c.offset_x, c.lines.gap), ("Old", 1.0, 3, 2.into()));
        let c = Crosshair { scale: Scale::new(2.5), ..c };
        assert_eq!(Crosshair::from_share_code(&c.to_share_code()).unwrap().scale.get(), 2.5, "scale is shared");
    }

    #[test]
    fn shareable_drops_only_the_personal_parts() {
        let c = Crosshair { name: "Mine".into(), games: vec!["cs2.exe".into()], skip_cycle: true, hotkey: Hotkey::new(0x70), lenses: Some(LensLook::default()), monitor: "\\\\.\\DISPLAY2".into(), ..Crosshair::default() };
        assert_eq!(c.shareable(), Crosshair { games: Vec::new(), skip_cycle: false, hotkey: Hotkey::default(), lenses: None, monitor: String::new(), ..c.clone() });
        let code = Crosshair::from_share_code(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(code, c.shareable(), "nothing personal comes in either");
    }
}
