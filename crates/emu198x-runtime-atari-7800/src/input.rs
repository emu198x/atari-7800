//! Atari 7800 controller and console-switch input mapping.
//!
//! The machine takes everything held on a controller at once, so the host
//! cache mirrors what is held and re-applies the whole of whichever part an
//! event changed.
//!
//! [`InputEvent::Button`] names a port: 1 is player 1 and 2 is player 2. Port
//! 0 is the primary controller on every Emu198x machine, here player 1. The
//! 7800 has no others, so any other port is ignored. [`InputEvent::Key`]
//! (keyboard-as-pad convenience) has no port and is player 1. The console
//! switches are on neither controller and answer to either port. The two
//! buttons are `fire`/`fire1` and `fire2`.
//!
//! A host puts other devices in the ports with
//! `Atari7800Runtime::set_port_device`:
//!
//! - **A light gun** follows [`InputEvent::Aim`] across the picture, and its
//!   trigger is `fire`.
//! - **Paddles** arrive as [`InputEvent::Axis`], `x` for the first of the pair
//!   and `y` for the second. Full positive is the clockwise end, which moves a
//!   paddle right. An [`InputEvent::Aim`] turns the port's first paddle from
//!   left to right across the picture, so that a mouse can stand in for one,
//!   and aiming off the picture leaves it where it was.
//!   `Atari7800Runtime::set_aim_paddle` gives the mouse the second paddle
//!   instead. The first paddle's button is `right` and the second's `left`,
//!   the joystick lines they share.

use crate::machine::Atari7800Machine as Atari7800;
use emu198x_common_atari_7800::{Controller, PortDevice};
use emu198x_shell::{InputEvent, aim_to_pixels};

/// The pot position at the anticlockwise end of a host axis, where 255 is the
/// end of the knob's own travel. The clockwise end is 0.
///
/// This is what the 2600 runtime uses. A pot takes far longer than a frame to
/// charge at its anticlockwise end, and games stop looking after about one
/// picture, so the rest of the travel would do nothing. `set_paddle` on the
/// machine still turns the whole knob.
const PADDLE_TRAVEL: i32 = 92;

/// Host-side mirror of both controllers and the console switches.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ControllerCache {
    /// Players 1 and 2.
    controllers: [Controller; 2],
    reset: bool,
    select: bool,
    pause: bool,
    /// Whether aiming turns each port's second paddle instead of its first.
    pub(crate) aim_second: [bool; 2],
}

/// The part of the machine an event changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Changed {
    /// The controller in this port, 1 or 2.
    Controller(u8),
    Console,
}

impl ControllerCache {
    fn apply(self, changed: Changed, machine: &mut Atari7800) {
        match changed {
            Changed::Controller(port) => {
                machine.set_controller(port, self.controllers[usize::from(port - 1)]);
            }
            Changed::Console => machine.set_console(self.reset, self.select, self.pause),
        }
    }

    /// Records `name`'s new state. Returns what it changed, or `None` when the
    /// 7800 has no such port or control.
    fn set_control(&mut self, port: u8, name: &str, pressed: bool) -> Option<Changed> {
        let port = socket(port)?;
        let held = &mut self.controllers[usize::from(port - 1)];
        let (control, changed) = match name {
            "up" | "arrowup" => (&mut held.up, Changed::Controller(port)),
            "down" | "arrowdown" => (&mut held.down, Changed::Controller(port)),
            "left" | "arrowleft" => (&mut held.left, Changed::Controller(port)),
            "right" | "arrowright" => (&mut held.right, Changed::Controller(port)),
            "fire" | "fire1" | "button" | "trigger" => {
                (&mut held.button_1, Changed::Controller(port))
            }
            "fire2" | "button2" => (&mut held.button_2, Changed::Controller(port)),
            "reset" => (&mut self.reset, Changed::Console),
            "select" => (&mut self.select, Changed::Console),
            "pause" => (&mut self.pause, Changed::Console),
            _ => return None,
        };
        *control = pressed;
        Some(changed)
    }
}

/// The controller port a host port names, if the 7800 has it.
const fn socket(port: u8) -> Option<u8> {
    match port {
        0 | 1 => Some(1),
        2 => Some(2),
        _ => None,
    }
}

/// Which paddle of a pair an axis turns: whether it is the second.
fn is_second_paddle(name: &str) -> Option<bool> {
    match name.to_ascii_lowercase().as_str() {
        "x" | "horizontal" | "pot0" | "paddle0" => Some(false),
        "y" | "vertical" | "pot1" | "paddle1" => Some(true),
        _ => None,
    }
}

/// Scale a whole host axis onto the pot positions games read.
fn pot_position(value: i16) -> u8 {
    let anticlockwise = i32::from(i16::MAX) - i32::from(value); // 0..=65535
    u8::try_from((anticlockwise * PADDLE_TRAVEL + 32767) / 65535).unwrap_or(u8::MAX)
}

fn apply_aim(machine: &mut Atari7800, second: bool, port: u8, at: Option<(i16, i16)>) {
    match (machine.port_device(port), at) {
        (Some(PortDevice::LightGun), _) => {
            let (width, height) = (machine.framebuffer_width(), machine.framebuffer_height());
            machine.set_light_gun_aim(port, at.map(|at| aim_to_pixels(at, width, height)));
        }
        (Some(PortDevice::Paddles), Some((x, _))) => {
            machine.set_paddle(port, second, pot_position(x));
        }
        _ => {}
    }
}

pub(crate) fn apply_input_event(
    machine: &mut Atari7800,
    cache: &mut ControllerCache,
    event: &InputEvent,
) {
    let (port, name, pressed) = match event {
        InputEvent::Button {
            port,
            name,
            pressed,
        } => (*port, name.to_ascii_lowercase(), *pressed),
        InputEvent::Key { name, pressed } => (1, name.to_ascii_lowercase(), *pressed),
        InputEvent::Axis { port, name, value } => {
            if let (Some(port), Some(second)) = (socket(*port), is_second_paddle(name)) {
                machine.set_paddle(port, second, pot_position(*value));
            }
            return;
        }
        InputEvent::Aim { port, at } => {
            if let Some(port) = socket(*port) {
                let second = cache.aim_second[usize::from(port - 1)];
                apply_aim(machine, second, port, *at);
            }
            return;
        }
        _ => return,
    };
    if let Some(changed) = cache.set_control(port, &name, pressed) {
        cache.apply(changed, machine);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_directions_buttons_and_switches() {
        let mut cache = ControllerCache::default();
        let player_1 = Some(Changed::Controller(1));
        assert_eq!(cache.set_control(1, "up", true), player_1);
        assert_eq!(cache.set_control(1, "arrowleft", true), player_1);
        assert_eq!(cache.set_control(1, "fire", true), player_1);
        assert_eq!(cache.set_control(1, "fire2", true), player_1);
        assert_eq!(
            cache.controllers[0],
            Controller {
                up: true,
                left: true,
                button_1: true,
                button_2: true,
                ..Controller::default()
            }
        );
        assert_eq!(cache.set_control(1, "up", false), player_1);
        assert!(!cache.controllers[0].up);
        assert_eq!(cache.set_control(1, "select", true), Some(Changed::Console));
        assert!(cache.select);
        assert_eq!(cache.set_control(1, "hyperspace", true), None);
        assert_eq!(cache.set_control(3, "fire", true), None);
    }
}
