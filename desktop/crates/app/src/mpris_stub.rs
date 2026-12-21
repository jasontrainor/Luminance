//! Android has no MPRIS: the same update type, and no service. (Android's media session, for
//! Google Assistant and the remote's media keys, would go here.)

use tokio::sync::mpsc::UnboundedSender;

#[derive(Debug, Clone, PartialEq)]
#[allow(dead_code)]
pub enum MprisUpdate {
    Track { id: String, title: String, subtitle: String, duration: f64, art: Option<String> },
    Status { playing: bool, position: f64 },
    Seeked(f64),
    Stopped,
}

pub fn start() -> Option<UnboundedSender<MprisUpdate>> {
    None
}
