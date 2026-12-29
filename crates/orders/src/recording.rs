//! What a person does with the controls, kept in a file and played again: the orders `record PATH` and `replay PATH`.
//! The game goes by its own fields and reads its controllers a fixed number of times in each, so what it was given at each read
//! is the whole match, to the last byte: one a person played can be tried again after a change, or as many times as one likes.
//!
//! A line for each change: the number of the read since the order, the channel, and the remote (buttons, stick, where it points,
//! shake, thrust and lean, and what it feels if that is known; numbers as their bits, for them to be the same ones). `gone` when there is none on the channel, and
//! `end` where the recording was stopped (nothing, if the game was closed first: it then ends at its last change).
//! A real Wii Remote's own movement is not kept, only its buttons and where it points.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufWriter, Write as _};
use std::path::Path;
use std::sync::Mutex;
use wii_input::Remote;

type Held = Option<Remote>;
/// The players: channels 0 and 1.
const PLAYERS: usize = 2;

enum Tape {
    Record { file: BufWriter<File>, reads: u64, last: [Option<Held>; PLAYERS] },
    Replay { played: Played, reads: u64, now: [Held; PLAYERS] },
}

/// The changes of a recording, and the reads it lasts.
struct Played {
    changes: VecDeque<(u64, usize, Held)>,
    end: u64,
}

static TAPE: Mutex<Option<Tape>> = Mutex::new(None);

fn tape() -> std::sync::MutexGuard<'static, Option<Tape>> {
    TAPE.lock().unwrap_or_else(|e| e.into_inner())
}

fn write(held: &Held) -> String {
    let Some(remote) = held else { return "gone".into() };
    let bits = |numbers: &[f32]| numbers.iter().map(|number| format!("{:08x}", number.to_bits())).collect::<Vec<_>>().join("/");
    let pair = |two: [f32; 2]| bits(&two);
    let maybe = |two: Option<[f32; 2]>| two.map_or("-".into(), pair);
    let mut line = String::new();
    _ = write!(line, "{:x} {} {} {} {} {}", remote.buttons, pair(remote.stick), maybe(remote.pointer), remote.shake, remote.thrust, maybe(remote.lean));
    if let Some(pull) = remote.pull {
        _ = write!(line, " {}", bits(&pull));
    }
    line
}

fn read(what: &str) -> Option<Held> {
    if what == "gone" {
        return Some(None);
    }
    fn numbers<const N: usize>(text: &str) -> Option<[f32; N]> {
        let read = text.split('/').map(|bits| u32::from_str_radix(bits, 16).ok().map(f32::from_bits)).collect::<Option<Vec<_>>>()?;
        read.try_into().ok()
    }
    let pair = numbers::<2>;
    let maybe = |two: &str| if two == "-" { Some(None) } else { pair(two).map(Some) };
    let mut words: Vec<_> = what.split(' ').collect();
    let pull = if words.len() == 7 { Some(numbers(words.pop()?)?) } else { None };
    let [buttons, stick, pointer, shake, thrust, lean] = words.try_into().ok()?;
    Some(Some(Remote {
        buttons: u32::from_str_radix(buttons, 16).ok()?,
        stick: pair(stick)?,
        pointer: maybe(pointer)?,
        shake: shake.parse().ok()?,
        thrust: thrust.parse().ok()?,
        lean: maybe(lean)?,
        pull,
        real: None,
    }))
}

impl Tape {
    /// The game reads the controller of the player on `chan`, who holds what `real` says: what it is given.
    fn through(&mut self, chan: usize, real: impl FnOnce() -> Held) -> Held {
        match self {
            Tape::Record { file, reads, last } => {
                let held = real();
                if last[chan] != Some(held) {
                    last[chan] = Some(held);
                    // (A match that cannot be kept is still played.)
                    if let Err(e) = writeln!(file, "{reads} {chan} {}", write(&held)).and_then(|()| file.flush()) {
                        eprintln!("ctl: failed record: {e}");
                    }
                }
                *reads += 1;
                held
            }
            Tape::Replay { played, reads, now } => {
                while let Some((_, chan, held)) = played.changes.pop_front_if(|change| change.0 <= *reads) {
                    now[chan] = held;
                }
                *reads += 1;
                now[chan]
            }
        }
    }

    fn over(&self) -> bool {
        matches!(self, Tape::Replay { played, reads, .. } if *reads >= played.end)
    }
}

/// What the game is given of the player on `chan`: what `real` says, unless a file is played.
pub fn through(chan: usize, real: impl FnOnce() -> Held) -> Held {
    let mut tape = tape();
    match &mut *tape {
        Some(tape) if chan < PLAYERS => tape.through(chan, real),
        _ => {
            drop(tape);
            real()
        }
    }
}

/// Keeps what the players do from now on.
pub fn record(path: &Path) -> std::io::Result<()> {
    *tape() = Some(Tape::Record { file: BufWriter::new(File::create(path)?), reads: 0, last: [None; PLAYERS] });
    Ok(())
}

/// Does what a file says from now on.
pub fn replay(path: &Path) -> Result<(), String> {
    let played = parse(&std::fs::read_to_string(path).map_err(|e| e.to_string())?)?;
    *tape() = Some(Tape::Replay { played, reads: 0, now: [None; PLAYERS] });
    Ok(())
}

fn parse(lines: &str) -> Result<Played, String> {
    let (lines, end) = match lines.trim_end().rsplit_once('\n') {
        Some((before, last)) if last.ends_with(" end") => (before, last.strip_suffix(" end").and_then(|at| at.parse().ok())),
        _ => (lines, None),
    };
    let change = |line: &str| {
        let (at, rest) = line.split_once(' ')?;
        let (chan, held) = rest.split_once(' ')?;
        Some((at.parse().ok()?, chan.parse().ok().filter(|&chan| chan < PLAYERS)?, read(held)?))
    };
    let changes: VecDeque<_> = lines.lines().map(|line| change(line).ok_or_else(|| format!("not of a recording: {line}"))).collect::<Result<_, _>>()?;
    let end = end.or(changes.back().map(|last| last.0 + 1)).unwrap_or(0);
    Ok(Played { changes, end })
}

/// The controls are the players' again.
pub fn stop() -> std::io::Result<()> {
    if let Some(Tape::Record { mut file, reads, .. }) = tape().take() {
        writeln!(file, "{reads} end")?;
        file.flush()?;
    }
    Ok(())
}

/// Whether there is no more to do of what is played.
pub fn is_over() -> bool {
    tape().as_ref().is_none_or(Tape::over)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wii_input::button;

    #[test]
    fn what_was_done_is_done_again_at_the_same_reads() {
        let path = std::env::temp_dir().join(format!("wii-recording-{}", std::process::id()));
        let held = |buttons, x| Some(Remote { buttons, pointer: Some([x, -0.3]), lean: Some([0.1, 0.2]), shake: true, ..Remote::default() });
        let felt = held(0, 1.0 / 3.0).map(|remote| Remote { pull: Some([0.1, -1.0, 2.7]), ..remote });
        let played = [(0, held(0, 0.1)), (1, None), (0, held(button::A, 0.1)), (1, None), (0, held(button::A, 0.1)), (1, held(0, 0.7)), (0, felt), (1, None)];
        let mut tape = Tape::Record { file: BufWriter::new(File::create(&path).unwrap()), reads: 0, last: [None; PLAYERS] };
        for (chan, held) in played {
            assert_eq!(tape.through(chan, || held), held);
        }
        drop(tape);
        let played_again = parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!((played_again.changes.len(), played_again.end), (6, 8));
        let mut tape = Tape::Replay { played: played_again, reads: 0, now: [None; PLAYERS] };
        for (chan, held) in played {
            assert!(!tape.over());
            assert_eq!(tape.through(chan, || panic!("the players' controls are not read")), held);
        }
        assert!(tape.over());
    }

    #[test]
    fn what_is_not_a_recording_is_told() {
        assert_eq!(parse("0 0 gone\n9 end\n").map(|played| (played.changes.len(), played.end)), Ok((1, 9)));
        assert!(parse("0 0 gone\n4 0 A").is_err());
        assert!(parse("0 5 gone").is_err());
    }
}
