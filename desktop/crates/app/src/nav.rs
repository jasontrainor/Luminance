//! Navigation actions: the one vocabulary every input (keyboard, mouse, gamepad, phone remote)
//! is translated into.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nav {
    Up,
    Down,
    Left,
    Right,
    Select,
    Back,
    Home,
    Menu,
    PlayPause,
    SeekBack,
    SeekForward,
    Fullscreen,
    Search,
    Settings,
    PrevTab,
    NextTab,
    /// Playback info over the video.
    Info,
}

impl Nav {
    pub fn parse(s: &str) -> Option<Nav> {
        Some(match s {
            "up" => Nav::Up,
            "down" => Nav::Down,
            "left" => Nav::Left,
            "right" => Nav::Right,
            "select" => Nav::Select,
            "back" => Nav::Back,
            "home" => Nav::Home,
            "menu" => Nav::Menu,
            "play_pause" => Nav::PlayPause,
            "seek_back" => Nav::SeekBack,
            "seek_forward" => Nav::SeekForward,
            "fullscreen" => Nav::Fullscreen,
            "search" => Nav::Search,
            "settings" => Nav::Settings,
            "prev_tab" => Nav::PrevTab,
            "next_tab" => Nav::NextTab,
            "info" => Nav::Info,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ui_strings() {
        assert_eq!(Nav::parse("select"), Some(Nav::Select));
        assert_eq!(Nav::parse("play_pause"), Some(Nav::PlayPause));
        assert_eq!(Nav::parse("bogus"), None);
    }
}
