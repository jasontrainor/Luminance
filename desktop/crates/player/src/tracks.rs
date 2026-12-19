//! Languages, and which subtitle track to show given the user's preferences.

use crate::player::{Track, TrackKind};

/// Languages offered in settings: (ISO 639-2, ISO 639-1, English name).
pub const LANGUAGES: &[(&str, &str, &str)] = &[
    ("eng", "en", "English"),
    ("mao", "mi", "Māori"),
    ("spa", "es", "Spanish"),
    ("fre", "fr", "French"),
    ("ger", "de", "German"),
    ("ita", "it", "Italian"),
    ("por", "pt", "Portuguese"),
    ("dut", "nl", "Dutch"),
    ("swe", "sv", "Swedish"),
    ("nor", "no", "Norwegian"),
    ("dan", "da", "Danish"),
    ("fin", "fi", "Finnish"),
    ("pol", "pl", "Polish"),
    ("rus", "ru", "Russian"),
    ("ukr", "uk", "Ukrainian"),
    ("gre", "el", "Greek"),
    ("tur", "tr", "Turkish"),
    ("ara", "ar", "Arabic"),
    ("heb", "he", "Hebrew"),
    ("hin", "hi", "Hindi"),
    ("jpn", "ja", "Japanese"),
    ("kor", "ko", "Korean"),
    ("chi", "zh", "Chinese"),
    ("tha", "th", "Thai"),
    ("vie", "vi", "Vietnamese"),
    ("ind", "id", "Indonesian"),
];

/// Every code that means the same language as `code` (3-letter, bibliographic/terminology
/// 3-letter variants, 2-letter), for mpv's alang/slang lists.
pub fn language_codes(code: &str) -> Vec<String> {
    let code = code.to_lowercase();
    let alt = match code.as_str() {
        "fre" | "fra" => &["fre", "fra"][..],
        "ger" | "deu" => &["ger", "deu"],
        "dut" | "nld" => &["dut", "nld"],
        "chi" | "zho" => &["chi", "zho"],
        "gre" | "ell" => &["gre", "ell"],
        "mao" | "mri" => &["mao", "mri"],
        _ => &[][..],
    };
    let mut out: Vec<String> = if alt.is_empty() { vec![code.clone()] } else { alt.iter().map(|s| s.to_string()).collect() };
    if let Some((_, two, _)) = LANGUAGES.iter().find(|(three, two, _)| *three == code || *two == code || alt.contains(three)) {
        out.push(two.to_string());
    }
    out.dedup();
    out
}

/// Whether two language codes name the same language ("eng" and "en").
pub fn same_language(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let a = language_codes(a);
    language_codes(b).iter().any(|c| a.contains(c))
}

/// When subtitles show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubtitleMode {
    Off,
    /// Always, in the preferred language.
    On,
    /// Only tracks for foreign-language parts.
    ForcedOnly,
    /// Full subtitles when the audio isn't in the subtitle language; otherwise forced only.
    Smart,
}

impl SubtitleMode {
    pub fn from_key(k: &str) -> Self {
        match k {
            "off" => Self::Off,
            "on" => Self::On,
            "forced" => Self::ForcedOnly,
            _ => Self::Smart,
        }
    }
}

/// The subtitle track to select (None: subtitles off).
pub fn pick_subtitle(tracks: &[Track], mode: SubtitleMode, preferred: &str) -> Option<i64> {
    let subs: Vec<&Track> = tracks.iter().filter(|t| t.kind == TrackKind::Subtitle).collect();
    let audio_lang = tracks.iter().find(|t| t.kind == TrackKind::Audio && t.selected).map(|t| t.lang.as_str()).unwrap_or("");
    let in_pref = |t: &&&Track| preferred.is_empty() || same_language(&t.lang, preferred);
    let forced = || {
        subs.iter()
            .filter(|t| t.forced)
            .find(|t| in_pref(t) || same_language(&t.lang, audio_lang))
            .or_else(|| subs.iter().find(|t| t.forced))
            .map(|t| t.id)
    };
    let full = || {
        subs.iter()
            .filter(|t| !t.forced)
            .find(in_pref)
            .or_else(|| if preferred.is_empty() { subs.iter().find(|t| t.default) } else { None })
            .map(|t| t.id)
    };
    match mode {
        SubtitleMode::Off => None,
        SubtitleMode::On => full().or_else(|| if preferred.is_empty() { subs.first().map(|t| t.id) } else { None }),
        SubtitleMode::ForcedOnly => forced(),
        SubtitleMode::Smart => {
            let understood = preferred.is_empty() || audio_lang.is_empty() || same_language(audio_lang, preferred);
            if understood { forced() } else { full().or_else(forced) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(id: i64, kind: TrackKind, lang: &str, forced: bool, selected: bool) -> Track {
        Track {
            id,
            kind,
            title: String::new(),
            lang: lang.into(),
            codec: String::new(),
            channels: 0,
            external: false,
            selected,
            default: false,
            forced,
        }
    }

    fn film(audio: &str) -> Vec<Track> {
        vec![
            t(1, TrackKind::Audio, audio, false, true),
            t(1, TrackKind::Subtitle, "eng", true, false),
            t(2, TrackKind::Subtitle, "eng", false, false),
            t(3, TrackKind::Subtitle, "spa", false, false),
        ]
    }

    #[test]
    fn codes_match_across_forms() {
        assert!(same_language("eng", "en"));
        assert!(same_language("fra", "fre"));
        assert!(same_language("ger", "de"));
        assert!(!same_language("eng", "spa"));
        assert!(!same_language("", "eng"));
    }

    #[test]
    fn smart_mode() {
        // English audio, English subtitles preferred: only the forced track.
        assert_eq!(pick_subtitle(&film("eng"), SubtitleMode::Smart, "eng"), Some(1));
        // Japanese audio: full English subtitles.
        assert_eq!(pick_subtitle(&film("jpn"), SubtitleMode::Smart, "eng"), Some(2));
    }

    #[test]
    fn other_modes() {
        assert_eq!(pick_subtitle(&film("eng"), SubtitleMode::Off, "eng"), None);
        assert_eq!(pick_subtitle(&film("eng"), SubtitleMode::On, "spa"), Some(3));
        assert_eq!(pick_subtitle(&film("eng"), SubtitleMode::ForcedOnly, "eng"), Some(1));
        // No track in the preferred language: nothing rather than the wrong language.
        assert_eq!(pick_subtitle(&film("eng"), SubtitleMode::On, "ger"), None);
    }
}
