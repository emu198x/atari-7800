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

use crate::machine::Atari7800Machine as Atari7800;
use emu198x_common_atari_7800::Controller;
use emu198x_shell::InputEvent;

/// Host-side mirror of both controllers and the console switches.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ControllerCache {
    /// Players 1 and 2.
    controllers: [Controller; 2],
    reset: bool,
    select: bool,
    pause: bool,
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
        let port = match port {
            0 | 1 => 1,
            2 => 2,
            _ => return None,
        };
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
