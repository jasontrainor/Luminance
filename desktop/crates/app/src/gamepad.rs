//! Gamepad input on its own thread (gilrs), turned into [`Nav`] actions with key-repeat for
//! held directions, and delivered to the UI thread.

use crate::nav::Nav;
use gilrs::{Axis, Button, EventType, Gilrs};
use std::time::{Duration, Instant};

const REPEAT_DELAY: Duration = Duration::from_millis(380);
const REPEAT_EVERY: Duration = Duration::from_millis(110);
const STICK_ON: f32 = 0.6;
const STICK_OFF: f32 = 0.35;

fn button_nav(b: Button) -> Option<Nav> {
    Some(match b {
        Button::DPadUp => Nav::Up,
        Button::DPadDown => Nav::Down,
        Button::DPadLeft => Nav::Left,
        Button::DPadRight => Nav::Right,
        Button::South => Nav::Select,
        Button::East => Nav::Back,
        Button::West => Nav::PlayPause,
        Button::North => Nav::Menu,
        Button::Start => Nav::Menu,
        Button::Select => Nav::Back,
        Button::Mode => Nav::Home,
        Button::LeftTrigger => Nav::PrevTab,
        Button::RightTrigger => Nav::NextTab,
        Button::LeftTrigger2 => Nav::SeekBack,
        Button::RightTrigger2 => Nav::SeekForward,
        _ => return None,
    })
}

fn is_direction(n: Nav) -> bool {
    matches!(n, Nav::Up | Nav::Down | Nav::Left | Nav::Right | Nav::SeekBack | Nav::SeekForward)
}

/// Starts the gamepad thread. `deliver` runs on that thread and must hand the action to the UI
/// thread (e.g. via `slint::invoke_from_event_loop`). `connected` reports the pad's name or None.
pub fn start(deliver: impl Fn(Nav) + Send + 'static, connected: impl Fn(Option<String>) + Send + 'static) {
    std::thread::Builder::new()
        .name("gamepad".into())
        .spawn(move || {
            let mut gilrs = match Gilrs::new() {
                Ok(g) => g,
                Err(e) => {
                    eprintln!("gamepad: unavailable: {e}");
                    return;
                }
            };
            let report = |g: &Gilrs| connected(g.gamepads().next().map(|(_, pad)| pad.name().to_string()));
            report(&gilrs);

            // Held direction: (action, next repeat time).
            let mut held: Option<(Nav, Instant)> = None;
            // Stick direction currently engaged.
            let mut stick: Option<Nav> = None;

            loop {
                while let Some(ev) = gilrs.next_event_blocking(Some(Duration::from_millis(30))) {
                    match ev.event {
                        EventType::ButtonPressed(b, _) => {
                            if let Some(n) = button_nav(b) {
                                deliver(n);
                                if is_direction(n) {
                                    held = Some((n, Instant::now() + REPEAT_DELAY));
                                }
                            }
                        }
                        EventType::ButtonReleased(b, _) => {
                            if let (Some(n), Some((h, _))) = (button_nav(b), held)
                                && n == h
                            {
                                held = None;
                            }
                        }
                        EventType::AxisChanged(axis, value, _) => {
                            let dir = match axis {
                                Axis::LeftStickX if value > STICK_ON => Some(Nav::Right),
                                Axis::LeftStickX if value < -STICK_ON => Some(Nav::Left),
                                Axis::LeftStickY if value > STICK_ON => Some(Nav::Up),
                                Axis::LeftStickY if value < -STICK_ON => Some(Nav::Down),
                                Axis::LeftStickX | Axis::LeftStickY if value.abs() < STICK_OFF => None,
                                _ => continue,
                            };
                            if dir != stick {
                                // Releasing one axis must not cancel a direction on the other.
                                let releasing_other_axis = dir.is_none()
                                    && matches!(
                                        (axis, stick),
                                        (Axis::LeftStickX, Some(Nav::Up | Nav::Down)) | (Axis::LeftStickY, Some(Nav::Left | Nav::Right))
                                    );
                                if releasing_other_axis {
                                    continue;
                                }
                                stick = dir;
                                match dir {
                                    Some(n) => {
                                        deliver(n);
                                        held = Some((n, Instant::now() + REPEAT_DELAY));
                                    }
                                    None => held = None,
                                }
                            }
                        }
                        EventType::Connected | EventType::Disconnected => report(&gilrs),
                        _ => {}
                    }
                }
                if let Some((n, at)) = held
                    && Instant::now() >= at
                {
                    deliver(n);
                    held = Some((n, Instant::now() + REPEAT_EVERY));
                }
            }
        })
        .expect("spawn gamepad thread");
}
