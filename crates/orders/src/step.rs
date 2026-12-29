//! What a test run does with the controls: buttons (A, B, 1, 2, +, -, and u, d, l, r for the pad), a place of the picture
//! to point at (`0.5/0.7`, 0 to 1 across and down), `shake`, `lean1/0` (all the way to the right; `lean0/-1`, back towards
//! the player; `lean0/0`, level), or something typed into the game's keyboard: the text after `=`, `erase`, `return` or
//! `escape`. The orders of lib.rs play them; the real controls are ignored meanwhile.

use wii_input::{button, typing};
use wii_settings::Key;
use std::sync::atomic::{AtomicU32, Ordering};

/// From now on the game is played by steps alone, with the remote at the middle of the picture to begin with.
pub fn take_over() {
    wii_input::scripted_only();
    wii_input::point(Some([0.0, 0.0]));
}

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Press(u32),
    Point([f32; 2]),
    Lean([f32; 2]),
    Text(String),
    Key(Key),
    Shake,
}

/// The buttons each player holds all along (`hold`), whatever else is pressed.
static HELD: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

/// From now on the player, the first or the `second`, holds `buttons` all along.
pub fn hold_on(second: bool, buttons: u32) {
    HELD[usize::from(second)].store(buttons, Ordering::Relaxed);
    press(second, 0);
}

/// The player holds `buttons`, and what they hold all along.
pub fn press(second: bool, buttons: u32) {
    let buttons = buttons | HELD[usize::from(second)].load(Ordering::Relaxed);
    if second { wii_input::hold_second(buttons) } else { wii_input::hold(buttons) }
}

impl Step {
    /// Does it, or goes on doing it, with the first player's remote or the `second`'s: called at each field it lasts.
    pub fn play(&self, second: bool) {
        match (self, second) {
            (Step::Press(buttons), _) => press(second, *buttons),
            (Step::Point(place), false) => wii_input::point(Some(*place)),
            (Step::Point(place), true) => wii_input::point_second(Some(*place)),
            (Step::Lean(stick), false) => wii_input::stick(*stick),
            (Step::Lean(stick), true) => wii_input::stick_second(*stick),
            (Step::Shake, false) => wii_input::tap_shake(),
            (Step::Shake, true) => wii_input::tap_shake_second(),
            (Step::Text(text), _) => typing::text(text),
            (Step::Key(key), _) => _ = typing::key(*key, true, false),
        }
    }

    /// Whether it is done with a remote, and not typed.
    pub fn has_player(&self) -> bool {
        !matches!(self, Step::Text(_) | Step::Key(_))
    }

    /// Lets go of what is held.
    pub fn end(&self, second: bool) {
        if let Step::Press(_) = self {
            press(second, 0);
        }
    }

    /// Whether it lasts, and is not done in a moment.
    pub fn lasts(&self) -> bool {
        matches!(self, Step::Press(_) | Step::Shake)
    }

    pub fn parse(what: &str) -> Option<Step> {
        Some(match what {
            "erase" => Step::Key(Key::Backspace),
            "return" => Step::Key(Key::Enter),
            "escape" => Step::Key(Key::Escape),
            "shake" => Step::Shake,
            _ if what.starts_with("lean") => {
                let (right, forwards) = what[4..].split_once('/')?;
                Step::Lean([right.parse().ok()?, forwards.parse().ok()?])
            }
            _ => match (what.strip_prefix('='), what.split_once('/')) {
                (Some(text), _) => Step::Text(text.into()),
                // (The input's places go from -1 to 1.)
                (None, Some((x, y))) => Step::Point([x.parse::<f32>().ok()? * 2.0 - 1.0, y.parse::<f32>().ok()? * 2.0 - 1.0]),
                (None, None) => Step::Press(all_named(what)?),
            },
        })
    }
}

const NAMES: [(char, u32); 12] = [
    ('u', button::UP),
    ('d', button::DOWN),
    ('l', button::LEFT),
    ('r', button::RIGHT),
    ('A', button::A),
    ('B', button::B),
    ('1', button::ONE),
    ('2', button::TWO),
    ('+', button::PLUS),
    ('-', button::MINUS),
    ('Z', button::Z),
    ('C', button::C),
];

fn named(name: char) -> Option<u32> {
    NAMES.iter().find(|(one, _)| *one == name).map(|(_, button)| *button)
}

pub fn all_named(names: &str) -> Option<u32> {
    names.chars().map(named).try_fold(0, |all, one| Some(all | one?))
}

/// What `buttons` are called in an order, in the order of `NAMES`; `none` if there is none.
pub fn names(buttons: u32) -> String {
    let names: String = NAMES.iter().filter(|(_, button)| buttons & button != 0).map(|(name, _)| name).collect();
    if names.is_empty() { "none".into() } else { names }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_are_told_as_they_are_ordered() {
        assert_eq!((names(button::A | button::UP), names(0)), ("uA".into(), "none".into()));
        assert_eq!(Step::parse(&names(button::A | button::UP)), Some(Step::Press(button::A | button::UP)));
    }

    #[test]
    fn steps_are_read_as_written() {
        assert_eq!((Step::parse("AB"), Step::parse("Z")), (Some(Step::Press(button::A | button::B)), Some(Step::Press(button::Z))));
        assert_eq!((Step::parse("0.5/1"), Step::parse("=Ann")), (Some(Step::Point([0.0, 1.0])), Some(Step::Text("Ann".into()))));
        assert_eq!((Step::parse("lean1/-0.5"), Step::parse("lean"), Step::parse("Q")), (Some(Step::Lean([1.0, -0.5])), None, None));
    }
}
