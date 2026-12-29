//! The orders of lib.rs as they are written, a line each: what they are is told there.

use crate::MOMENT;
use crate::step::{self, Step};
use std::path::PathBuf;
use wii_runtime::Mem;

#[derive(Debug, PartialEq)]
pub enum Order {
    Play(Step, u32),
    Second(Step, u32),
    /// Whether the second player, and the buttons held all along.
    Hold(bool, u32),
    SecondGone,
    Shaking(bool),
    Drawing(bool),
    Run(u32),
    Until(String, bool),
    When(Number, u32),
    /// One of the game's own ([`crate::Own`]), by its number: done, or only told.
    Own(usize),
    Needs(usize),
    Loop(String, bool, Vec<String>),
    Where(String),
    Peek(Place, u32),
    Poke(Place, Vec<u8>),
    Keep(Option<(Place, Vec<u8>)>),
    Shot(PathBuf),
    Draws(PathBuf),
    Frame(PathBuf),
    PlayFrame(PathBuf, PathBuf),
    Memory(PathBuf),
    Sum,
    Real,
    Record(Option<PathBuf>),
    Replay(PathBuf),
    Controls,
    Free,
    Exit,
}

/// Where in memory: an address, or so many bytes into what the pointer at one points to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    Address(u32),
    Through(u32, u32),
}

impl Place {
    /// Its address now: none while the pointer points nowhere.
    pub fn address(self, mem: Mem) -> Option<u32> {
        match self {
            Place::Address(address) => Some(address),
            Place::Through(pointer, offset) => Some(mem.r32(pointer)).filter(|&object| object != 0).map(|object| object + offset),
        }
    }

    /// `806A27D8`, `*810056C0+24`, or `*810056C0` for its first byte.
    fn parse(word: &str) -> Option<Place> {
        let address = |digits| u32::from_str_radix(digits, 16).ok();
        Some(match word.strip_prefix('*') {
            Some(through) => {
                let (pointer, offset) = through.split_once('+').unwrap_or((through, "0"));
                Place::Through(address(pointer)?, offset.parse().ok()?)
            }
            None => Place::Address(address(word)?),
        })
    }
}

/// A number in memory, and what is waited for of it.
#[derive(Debug, PartialEq)]
pub struct Number {
    pub pointer: u32,
    pub offset: u32,
    pub under: bool,
    pub limit: f32,
}

impl Number {
    pub fn is_so(&self, mem: Mem) -> bool {
        let object = mem.r32(self.pointer);
        let number = f32::from_bits(if object == 0 { return false } else { mem.r32(object + self.offset) });
        if self.under { number < self.limit } else { number > self.limit }
    }

    /// And the fields at most.
    fn parse(words: &str) -> Option<(Number, u32)> {
        let [pointer, offset, sign, limit, fields] = words.split_whitespace().collect::<Vec<_>>().try_into().ok()?;
        let under = match sign {
            "<" => true,
            ">" => false,
            _ => return None,
        };
        Some((Number { pointer: u32::from_str_radix(pointer, 16).ok()?, offset: offset.parse().ok()?, under, limit: limit.parse().ok()? }, fields.parse().ok()?))
    }
}

/// `own`: the names of the game's own orders.
pub fn parse(line: &str, own: &[&str]) -> Option<Order> {
    let of_the_game = |name: &str| own.iter().position(|&one| one == name);
    // (A name may have spaces, and so may a path.)
    if line.starts_with('=') {
        return Some(Order::Play(Step::parse(line)?, MOMENT));
    }
    let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
    let rest = rest.trim();
    let place = || {
        let (place, what) = rest.split_once(' ')?;
        Some((Place::parse(place)?, what))
    };
    let written = || {
        let (place, digits) = place()?;
        let byte = |i: usize| u8::from_str_radix(digits.get(i..i + 2)?, 16).ok();
        Some((place, (0..digits.len()).step_by(2).map(byte).collect::<Option<Vec<u8>>>()?))
    };
    Some(match (word, rest) {
        ("", _) => return None,
        ("second", "gone") => Order::SecondGone,
        ("second", what) => match parse(what, own)? {
            Order::Play(step, held) if step.has_player() => Order::Second(step, held),
            Order::Hold(false, buttons) => Order::Hold(true, buttons),
            _ => return None,
        },
        ("hold", "off") => Order::Hold(false, 0),
        ("hold", names) if !names.is_empty() => Order::Hold(false, step::all_named(names)?),
        ("shaking", "on") => Order::Shaking(true),
        ("shaking", "off") => Order::Shaking(false),
        ("drawing", "on") => Order::Drawing(true),
        ("drawing", "off") => Order::Drawing(false),
        ("run", fields) => Order::Run(fields.parse().ok()?),
        ("until", class) if !class.is_empty() => Order::Until(class.into(), true),
        ("while", class) if !class.is_empty() => Order::Until(class.into(), false),
        ("when", _) => {
            let (number, fields) = Number::parse(rest)?;
            Order::When(number, fields)
        }
        ("needs", name) => Order::Needs(of_the_game(name)?),
        (name, "") if let Some(which) = of_the_game(name) => Order::Own(which),
        ("loop", _) => {
            // (A class's name has `::`.)
            let (class, orders) = rest.split_once(": ")?;
            let (class, there) = class.strip_prefix('!').map_or((class, true), |class| (class, false));
            let orders: Vec<String> = orders.split(',').map(|order| order.trim().to_string()).collect();
            // (Orders that take no time would keep the game still for ever.)
            let lasts = |order: &String| matches!(parse(order, own), Some(Order::Play(..) | Order::Run(1..)));
            (orders.iter().all(|order| parse(order, own).is_some()) && orders.iter().any(lasts)).then_some(Order::Loop(class.into(), there, orders))?
        }
        ("where", "") => Order::Where("Task".into()),
        ("where", part) => Order::Where(part.into()),
        ("peek", _) => {
            let (place, length) = place()?;
            Order::Peek(place, length.parse().ok()?)
        }
        ("poke", _) => {
            let (place, bytes) = written()?;
            Order::Poke(place, bytes)
        }
        ("keep", "off") => Order::Keep(None),
        ("keep", _) => Order::Keep(Some(written()?)),
        ("shot", path) if !path.is_empty() => Order::Shot(path.into()),
        ("draws", folder) if !folder.is_empty() => Order::Draws(folder.into()),
        ("frame", path) if !path.is_empty() => Order::Frame(path.into()),
        ("play", _) => {
            let (file, picture) = rest.split_once(' ')?;
            Order::PlayFrame(file.into(), picture.into())
        }
        ("memory", path) if !path.is_empty() => Order::Memory(path.into()),
        ("sum", "") => Order::Sum,
        ("real", "") => Order::Real,
        ("record", "off") => Order::Record(None),
        ("record", path) if !path.is_empty() => Order::Record(Some(path.into())),
        ("replay", path) if !path.is_empty() => Order::Replay(path.into()),
        ("controls", "") => Order::Controls,
        ("free", "") => Order::Free,
        ("exit", "") => Order::Exit,
        (step, "") => Order::Play(Step::parse(step)?, MOMENT),
        (step, held) => Order::Play(Step::parse(step)?, held.parse().ok()?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use wii_input::button;

    fn parse(line: &str) -> Option<Order> {
        super::parse(line, &["defend"])
    }

    #[test]
    fn orders_are_read_as_written() {
        assert_eq!(parse("A"), Some(Order::Play(Step::Press(button::A), MOMENT)));
        assert_eq!(parse("AB 60"), Some(Order::Play(Step::Press(button::A | button::B), 60)));
        assert_eq!(parse("=Ann Lee"), Some(Order::Play(Step::Text("Ann Lee".into()), MOMENT)));
        assert_eq!(parse("second A 60"), Some(Order::Second(Step::Press(button::A), 60)));
        assert_eq!((parse("second shake 30"), parse("second lean1/0")), (Some(Order::Second(Step::Shake, 30)), Some(Order::Second(Step::Lean([1.0, 0.0]), MOMENT))));
        assert_eq!((parse("hold AB"), parse("hold off"), parse("hold")), (Some(Order::Hold(false, button::A | button::B)), Some(Order::Hold(false, 0)), None));
        assert_eq!((parse("second hold B"), parse("second second hold B")), (Some(Order::Hold(true, button::B)), None));
        assert_eq!((parse("second gone"), parse("second =Ann"), parse("second")), (Some(Order::SecondGone), None, None));
        assert_eq!((parse("until Title"), parse("while Title")), (Some(Order::Until("Title".into(), true)), Some(Order::Until("Title".into(), false))));
        let ball = Number { pointer: 0x8100_442C, offset: 172, under: true, limit: 4.5 };
        assert_eq!((parse("when 8100442C 172 < 4.5 240"), parse("when 8100442C 172 4.5 240")), (Some(Order::When(ball, 240)), None));
        assert_eq!((parse("drawing on"), parse("drawing")), (Some(Order::Drawing(true)), None));
        assert_eq!((parse("defend"), parse("needs defend"), parse("defend 3"), parse("needs A")), (Some(Order::Own(0)), Some(Order::Needs(0)), None, None));
        let orders = vec!["A 3".into(), "run 40".into()];
        assert_eq!(parse("loop !Bb::CMain: A 3, run 40"), Some(Order::Loop("Bb::CMain".into(), false, orders.clone())));
        assert_eq!(parse("loop Bb::CMain: A 3, run 40"), Some(Order::Loop("Bb::CMain".into(), true, orders)));
        assert_eq!((parse("loop CMain: sum"), parse("loop CMain: A, jump"), parse("loop CMain")), (None, None, None));
        assert_eq!((parse("where"), parse("where Bb::")), (Some(Order::Where("Task".into())), Some(Order::Where("Bb::".into()))));
        let place = Place::Address(0x8000_1000);
        assert_eq!((parse("peek 80001000 4"), parse("poke 80001000 00fF")), (Some(Order::Peek(place, 4)), Some(Order::Poke(place, vec![0, 0xFF]))));
        assert_eq!(parse("peek *80001000 4"), Some(Order::Peek(Place::Through(0x8000_1000, 0), 4)));
        assert_eq!((parse("keep *80001000+24 01"), parse("keep off")), (Some(Order::Keep(Some((Place::Through(0x8000_1000, 24), vec![1])))), Some(Order::Keep(None))));
        assert_eq!((parse("peek 80001000"), parse("poke 80001000 0"), parse("poke x 00")), (None, None, None));
        assert_eq!((parse("real"), parse("controls"), parse("real 3")), (Some(Order::Real), Some(Order::Controls), None));
        assert_eq!((parse("record /tmp/a"), parse("record off"), parse("replay")), (Some(Order::Record(Some("/tmp/a".into()))), Some(Order::Record(None)), None));
        assert_eq!(parse("shot /tmp/a b.png"), Some(Order::Shot("/tmp/a b.png".into())));
        assert_eq!((parse("run"), parse("run -1"), parse("Q"), parse("")), (None, None, None, None));
    }
    #[test]
    fn what_a_pointer_points_to_is_nowhere_while_it_points_nowhere() {
        let mem = Mem::new();
        let place = Place::Through(0x8100_0000, 24);
        assert_eq!(place.address(mem), None);
        mem.w32(0x8100_0000, 0x8100_0100);
        assert_eq!(place.address(mem), Some(0x8100_0118));
    }
}
