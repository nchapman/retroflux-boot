use retroflux_ui::Navigation;
use sdl2::{
    event::{Event, WindowEvent},
    joystick::HatState,
    keyboard::Keycode,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Confirm,
    Cancel,
    Menu,
    Move(Navigation),
    Redraw,
}

pub fn input(event: Event, joystick: Option<u32>) -> Option<Input> {
    use Input::*;
    use Navigation::{Down, Up};
    Some(match event {
        Event::Quit { .. } => Menu,
        Event::Window {
            win_event: WindowEvent::Exposed,
            ..
        } => Redraw,
        Event::KeyDown {
            keycode: Some(key),
            repeat: false,
            ..
        } => match key {
            Keycode::Z => Confirm,
            Keycode::X => Cancel,
            Keycode::Escape => Menu,
            Keycode::Up => Move(Up),
            Keycode::Down => Move(Down),
            _ => return None,
        },
        // TrimUI Brick, matching retroflux-handheld's raw SDL joystick map.
        Event::JoyButtonDown {
            which, button_idx, ..
        } if Some(which) == joystick => match button_idx {
            1 => Confirm,
            0 => Cancel,
            8 => Menu,
            _ => return None,
        },
        Event::JoyHatMotion {
            which,
            hat_idx: 0,
            state,
            ..
        } if Some(which) == joystick => match state {
            HatState::Up | HatState::LeftUp | HatState::RightUp => Move(Up),
            HatState::Down | HatState::LeftDown | HatState::RightDown => Move(Down),
            _ => return None,
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn brick_buttons_only_from_open_controller() {
        let press = |button_idx| Event::JoyButtonDown {
            timestamp: 0,
            which: 4,
            button_idx,
        };
        assert_eq!(input(press(1), Some(4)), Some(Input::Confirm));
        assert_eq!(input(press(0), Some(4)), Some(Input::Cancel));
        assert_eq!(input(press(8), Some(4)), Some(Input::Menu));
        assert_eq!(input(press(1), Some(5)), None);
    }
}
