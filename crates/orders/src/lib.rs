//! Development aid: orders to the game, one a line, done one after another. From a named pipe while it runs, or from a file,
//! after which it ends ([`start`]).
//!
//! The game then goes by steps (`wii_hw::steps`): time is counted in fields, 60 a second, whatever the host takes over
//! them, and **between two orders the game stands still**. So an order never comes early or late, and the same orders are
//! the same run, to the last byte of memory.
//!
//! - What step.rs reads: `AB` (`A 60`: held for so many fields), `0.5/0.7`, `=Ann`, `shake`...
//! - `run FIELDS`: the game goes on alone. `until CLASS`: until there is an object of a class with that in its name
//!   (scene.rs), two minutes at most; `while CLASS`, until there is none. Here and below, a class is also whatever the game's
//!   port knows by a name ([`Game::there`]): a module of its code, a keyboard on the screen. If it does not come, the orders
//!   written after it are skipped, but for a `shot`, which shows where the game is, and `exit`.
//! - `when 8100442C 172 < 5 240`: until the number (a float) 172 bytes into what the pointer at 8100442C points to is under
//!   5, or over it with `>`, but 240 fields at most.
//! - The game's own ones ([`Own`]): what is pressed is worked out from the game's memory, as long as there is something to
//!   press. `needs NAME`: what that one would press now, and for how many fields, for somebody else to do it.
//! - `loop CLASS: ORDER, ORDER...`: those, over and over while there is an object of the class; `loop !CLASS: ...`, until there
//!   is one. Half an hour of the game at most, and then as `until`.
//! - `where`, `where PART`: the classes that have an object now, those with `Task` in their name or `PART`, how many each has,
//!   and where the first ones are.
//! - `hold B`: that is held from then on, whatever is done meanwhile (`shake`, a `shot`...), until another `hold`, or `hold off`.
//! - `second` and any of those but typing (`second A 60`, `second 0.5/0.7`, `second hold B`): the same with a second player's
//!   remote, connected from the first of them until `second gone`. `shaking on`, `shaking off`: the remote is shaken all along.
//! - `shot PATH`: a picture of the game, as a PNG. `draws FOLDER`: what it is drawn with (draws.rs). `frame PATH`: the graphics
//!   commands of a picture and the memory they read, as a FIFO log (.dff) that Dolphin plays, to see how it draws the same;
//!   `play FILE PATH.png`: such a frame drawn by the renderer, in a second, with its `draws` in PATH.draws. What it reads is written
//!   over the game's memory.
//! - `peek 806A27D8 16`: so many bytes of the console's memory, in hexadecimal; `poke 806A27D8 00FF`: writes those. An
//!   address may be `*810056C0+24`: 24 bytes into what the pointer at 810056C0 points to.
//! - `keep 806A27D8 00FF`: writes those at each field from then on, for what the game sets and reads within a few of them;
//!   `keep off`: no more.
//! - `memory PATH`: the whole of it, 24 MiB from 0x80000000 and then 64 MiB from 0x90000000; `sum`: a number for it.
//! - `real`: the real keyboard, mouse and gamepads play from then on, but still by steps: the game goes on only while an order
//!   takes fields (`run`, `until`...), until one presses or points by itself. `controls`: what they hold now, as the game will
//!   read it, and where they point. With both, a program outside can play a file of orders with real keys or a real gamepad.
//! - `drawing on`, `drawing off`: every picture is drawn from then on, as fast as they go, to measure what drawing takes, or for a
//!   game that draws something once and keeps it as a texture (a text), which a `shot` would show empty; or only those that are
//!   looked at, as at first.
//! - `free`: they play at the console's speed, and pictures are drawn. `exit`: the game ends.
//! - `record PATH`: what the players do from then on is kept there (recording.rs), until `record off`; `replay PATH`: it is done
//!   again, from the same place of the game, to its end. `free` and `record`, and a person's match can be tried as often as one likes.
//!
//! Only the pictures that are looked at are drawn, but for `free`. Each order is answered in the log by `ctl: done ORDER` or what is wrong with it. The idea of the pipe is FaceShip's
//! `game/app/src/ctl.rs` (GPL-3.0), which has it from mkw-recomp (MIT).

#![deny(unsafe_op_in_unsafe_fn)]

mod draws;
mod order;
mod recording;
mod scene;
mod step;

use order::{Number, Order, Place, parse};
pub use recording::through;
pub use scene::program_ends_at;
use step::Step;
use std::hash::Hasher;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError, sync_channel};
use std::time::{Duration, Instant};
use wii_hw::gx::frame::{Command, Frame};
use wii_runtime::{Mem, clock};

/// Fields that buttons are held for, if the order does not say, and that pass before the next order.
pub const MOMENT: u32 = 9;
/// `until` and `while` give up after so many, and look every so many.
const MOST_WAIT: u32 = 120 * 60;
const LOOK_EVERY: u32 = 6;
/// `loop` gives up after so many: half an hour, as one goes round for a whole match.
const MOST_LOOP: u64 = 30 * 60 * 60;
/// Orders written together come one right after another: with nothing for so long, what follows a failed wait is over.
const TOGETHER: Duration = Duration::from_millis(100);
/// A picture is given up after so many fields without one.
const MOST_SHOT: u32 = 600;
/// One of the game's own orders lasts no longer than this.
const MOST_OWN: u32 = 60 * 60;
/// `where` tells no more objects of a class than these.
const MOST_PLACES: usize = 16;
const FIELD: Duration = Duration::from_nanos(16_683_350);
/// How often it is looked at whether the game is held still.
const LOOK_HELD: Duration = Duration::from_millis(5);
/// The console's date in these runs, in seconds since 2000: 1 January 2009.
pub const DATE: u32 = 284_083_200;

/// Buttons to press now (`wii_input::button`), the fields they are held for, and those that then go by without them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Press {
    pub buttons: u32,
    pub held: u32,
    pub after: u32,
}

/// An order only this game has, that plays a part of it which depends on what goes on there (to catch a ball): what to press now,
/// from the console's memory, or none when it is over. It is asked again after each press.
pub type Own = fn(Mem) -> Option<Press>;

/// What the orders have to be told of the game.
#[derive(Clone, Copy)]
pub struct Game {
    /// The number of the last picture the game finished.
    pub picture: fn() -> u64,
    /// The buttons it takes a remote's stick for, if it does.
    pub stick: fn([f32; 2]) -> u32,
    pub own: &'static [(&'static str, Own)],
    /// Whether something the port knows by this name is there now, for what the executable has no class of (the modules of its
    /// code that are loaded). `|_| false`, if there is nothing to tell.
    pub there: fn(&str) -> bool,
}

impl Game {
    /// Whether `name` is there: for the port, or as part of the name of a class that has an object.
    fn has(&self, mem: Mem, name: &str) -> bool {
        (self.there)(name) || scene::is_alive(mem, name)
    }
}

/// An order that takes some fields.
enum Doing {
    /// Whether the second player does it, the fields it goes on for, and those after it.
    Play(Step, bool, u32, u32),
    Run(u32),
    Until(String, bool, u32),
    When(Number, u32),
    Replay,
    /// The fields the buttons are held for, those after them, and those that are left for the whole of it.
    Own(Own, u32, u32, u32),
    /// The pictures drawn before what is asked of the next ones (what they are made with may be of the ones before), if it
    /// is not asked yet, and since which.
    Look(Option<Ask>, u64, u32),
    /// The same, for the file a picture's commands are written to, and whether it is asked for already: it is over once the file is whole.
    Frame(PathBuf, bool, u64, u32),
}

/// What is asked of a picture.
enum Ask {
    Shot(PathBuf),
    Draws(PathBuf),
}

/// Pictures drawn before the one that is looked at.
const BEFORE_LOOK: u64 = 4;

/// Whether pictures are drawn: only those somebody looks at, as the rest would make the run wait for the graphics card.
static DRAWN: AtomicBool = AtomicBool::new(true);

/// Whether all are, somebody looking or not (`drawing on`).
static ALL_DRAWN: AtomicBool = AtomicBool::new(false);

/// Whether the game goes at the console's speed for somebody who looks at it (`free`), and so all of them are too.
static FREE: AtomicBool = AtomicBool::new(false);

/// Draws the pictures from now on, or not, unless all are.
fn draw(drawn: bool) {
    let drawn = drawn || ALL_DRAWN.load(Ordering::Relaxed) || FREE.load(Ordering::Relaxed);
    DRAWN.store(drawn, Ordering::Relaxed);
    wii_hw::set_unseen(!drawn);
}

/// The pictures of a test run, on their way to the window.
#[derive(Default)]
pub struct Pictures(draws::Watch);

impl Pictures {
    /// What is drawn of `frame`: nothing, if nobody looks at it.
    pub fn through(&mut self, frame: &mut Frame) {
        self.0.frame(frame);
        leave_out(frame);
        if !DRAWN.load(Ordering::Relaxed) && !frame.commands.iter().any(|c| matches!(c, Command::ReadCopy(_))) {
            // (Its textures are kept: a later picture has them for made. And what the game reads back is drawn for it.)
            frame.commands.clear();
        }
    }
}

/// `WII_LEAVE_OUT=264,270-300`: those draws of each picture are not made, by the numbers `draws` gives them, to find the one that
/// draws what is wrong.
fn leave_out(frame: &mut Frame) {
    static OUT: OnceLock<Vec<(usize, usize)>> = OnceLock::new();
    let out = OUT.get_or_init(|| {
        let text = std::env::var("WII_LEAVE_OUT").unwrap_or_default();
        let range = |part: &str| {
            let (from, to) = part.split_once('-').unwrap_or((part, part));
            Some((from.trim().parse().ok()?, to.trim().parse().ok()?))
        };
        text.split(',').filter_map(range).collect()
    });
    let mut number = 0;
    if !out.is_empty() {
        frame.commands.retain(|command| {
            let Command::Draw(_) = command else { return true };
            number += 1;
            !out.iter().any(|&(from, to)| (from..=to).contains(&(number - 1)))
        });
    }
}

impl Doing {
    /// One field of it: whether it is done.
    fn field(&mut self, mem: Mem, game: &Game) -> Result<bool, String> {
        /// Counts one, and whether there was none left.
        fn over(left: &mut u32) -> bool {
            *left = left.wrapping_sub(1);
            *left == u32::MAX
        }
        Ok(match self {
            Doing::Play(step, second, held, after) => {
                if *held > 0 {
                    *held -= 1;
                    step.play(*second);
                    return Ok(false);
                }
                step.end(*second);
                over(after)
            }
            Doing::Run(left) => over(left),
            Doing::When(number, left) => number.is_so(mem) || over(left),
            Doing::Replay => {
                let over = recording::is_over();
                if over {
                    recording::stop().map_err(|e| e.to_string())?;
                }
                over
            }
            Doing::Own(own, held, after, left) => {
                if over(left) {
                    step::press(false, 0);
                    return Err(format!("there is still something to press after {MOST_OWN} fields"));
                }
                if *held > 0 {
                    *held -= 1;
                } else if *after > 0 {
                    *after -= 1;
                    step::press(false, 0);
                } else {
                    let press = own(mem);
                    step::press(false, press.map_or(0, |press| press.buttons));
                    let Some(press) = press else { return Ok(true) };
                    // (This field is one of them.)
                    (*held, *after) = (press.held.saturating_sub(1), press.after);
                }
                false
            }
            Doing::Until(class, there, left) => {
                if left.is_multiple_of(LOOK_EVERY) && game.has(mem, class) == *there {
                    return Ok(true);
                }
                if over(left) {
                    return Err(format!("{} {class} in {MOST_WAIT} fields", if *there { "no" } else { "still a" }));
                }
                false
            }
            Doing::Look(ask, since, left) => {
                let picture = (game.picture)();
                if over(left) {
                    draw(false);
                    return Err("the game shows no picture".into());
                }
                if ask.is_some() && picture > *since + BEFORE_LOOK {
                    *since = picture;
                    match ask.take() {
                        Some(Ask::Shot(path)) => wii_render::shoot_picture(path, picture + 1),
                        Some(Ask::Draws(folder)) => draws::ask(folder),
                        None => {}
                    }
                }
                let looked = ask.is_none() && picture > *since + 1;
                draw(!looked);
                looked
            }
            Doing::Frame(path, asked, since, left) => {
                use wii_hw::gx::record;
                let end = if over(left) {
                    record::withdraw();
                    Some(Err("the game shows no picture".into()))
                } else {
                    record::written(path).filter(|_| *asked)
                };
                // (Drawn meanwhile: what a picture nobody sees reads is not gone through, and the file would lack it.)
                draw(end.is_none());
                if let Some(end) = end {
                    return end.map(|()| true);
                }
                if !*asked && (game.picture)() > *since + BEFORE_LOOK {
                    record::ask(path.clone());
                    *asked = true;
                }
                false
            }
        })
    }
}

struct Orders {
    lines: Receiver<String>,
    doing: Option<(String, Doing)>,
    shaking: bool,
    /// What is written at each field, and where.
    kept: Vec<(Place, Vec<u8>)>,
    /// What is done over and over: the class, whether it is while there is an object of it (or while there is none), the
    /// orders, and how many of them are done; and the field it began at.
    looped: Option<(String, bool, Vec<String>, usize, Option<u64>)>,
    /// What was waited for did not come: the orders written after it were for a place the game is not in.
    lost: bool,
    /// The real controls play.
    real: bool,
    /// The game goes at the console's speed, and when the next field is due, by the host's clock.
    free: Option<Instant>,
    mem: Mem,
    game: Game,
}

impl Orders {
    /// Starts `order`: what it does for some fields, if it is not done at once.
    fn start(&mut self, order: Order) -> Result<Option<Doing>, String> {
        let mem = self.mem;
        match order {
            Order::Play(step, held) => {
                if std::mem::take(&mut self.real) {
                    step::take_over();
                }
                if self.free.take().is_some() {
                    FREE.store(false, Ordering::Relaxed);
                    draw(false);
                }
                step.play(false);
                let held = if step.lasts() { held } else { 0 };
                return Ok(Some(Doing::Play(step, false, held, MOMENT)));
            }
            Order::Second(step, held) => {
                step.play(true);
                let held = if step.lasts() { held } else { 0 };
                return Ok(Some(Doing::Play(step, true, held, MOMENT)));
            }
            Order::Hold(second, buttons) => step::hold_on(second, buttons),
            Order::SecondGone => {
                step::hold_on(true, 0);
                wii_input::leave_second();
            }
            Order::Shaking(on) => self.shaking = on,
            Order::Drawing(on) => {
                ALL_DRAWN.store(on, Ordering::Relaxed);
                draw(on);
            }
            Order::Run(fields) => return Ok(Some(Doing::Run(fields))),
            Order::Loop(class, there, orders) => self.looped = Some((class, there, orders, 0, None)),
            Order::When(number, fields) => return Ok(Some(Doing::When(number, fields))),
            Order::Own(which) => return Ok(Some(Doing::Own(self.game.own[which].1, 0, 0, MOST_OWN))),
            Order::Needs(which) => match self.game.own[which].1(mem) {
                Some(press) => eprintln!("ctl: read needs {} {} {}", step::names(press.buttons), press.held, press.after),
                None => eprintln!("ctl: read needs over"),
            },
            Order::Until(class, there) => return Ok(Some(Doing::Until(class, there, MOST_WAIT))),
            Order::Where(part) => {
                if (self.game.there)(&part) {
                    eprintln!("ctl: alive {part}, by the port");
                }
                for (class, objects) in scene::alive(mem, &part) {
                    let places: Vec<_> = objects.iter().take(MOST_PLACES).map(|address| format!("{address:08X}")).collect();
                    eprintln!("ctl: alive {class} {} at {}", objects.len(), places.join(" "));
                }
            }
            Order::Peek(place, length) => {
                let address = place.address(mem).ok_or(NOWHERE)?;
                let bytes: Vec<_> = mem.read_bytes(address, length).iter().map(|byte| format!("{byte:02X}")).collect();
                eprintln!("ctl: read {address:08X} {}", bytes.join(" "));
            }
            Order::Poke(place, bytes) => mem.write_bytes(place.address(mem).ok_or(NOWHERE)?, &bytes),
            Order::Keep(Some(what)) => self.kept.push(what),
            Order::Keep(None) => self.kept.clear(),
            Order::Shot(path) => return Ok(Some(Doing::Look(Some(Ask::Shot(path)), (self.game.picture)(), MOST_SHOT))),
            Order::Frame(path) => return Ok(Some(Doing::Frame(path, false, (self.game.picture)(), MOST_SHOT))),
            Order::PlayFrame(file, picture) => {
                let bytes = std::fs::read(&file).map_err(|e| e.to_string())?;
                let recording = wii_hw::gx::record::Recording::load(&bytes).ok_or("not a recorded frame")?;
                draw(true);
                // (Three times: what the frame reads of the one before, a copy it makes later, is there from the second on.)
                for n in 0..3 {
                    if n == 2 {
                        wii_render::shoot_picture(picture.clone(), (self.game.picture)() + 1);
                        draws::ask(picture.with_extension("draws"));
                    }
                    wii_hw::play_recording(&recording);
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
                draw(false);
            }
            Order::Draws(folder) => return Ok(Some(Doing::Look(Some(Ask::Draws(folder)), (self.game.picture)(), MOST_SHOT))),
            Order::Memory(path) => std::fs::write(path, memory(mem).concat()).map_err(|e| e.to_string())?,
            Order::Sum => {
                let mut sum = std::hash::DefaultHasher::new();
                memory(mem).iter().for_each(|bank| sum.write(bank));
                eprintln!("ctl: read sum {:016x}", sum.finish());
            }
            Order::Real => self.let_play(),
            Order::Record(Some(path)) => recording::record(&path).map_err(|e| e.to_string())?,
            Order::Record(None) => recording::stop().map_err(|e| e.to_string())?,
            Order::Replay(path) => {
                recording::replay(&path)?;
                return Ok(Some(Doing::Replay));
            }
            Order::Controls => {
                let remote = wii_input::sample();
                let place = remote.pointer.map_or("away".into(), |[x, y]| format!("{:.3}/{:.3}", (x + 1.0) / 2.0, (y + 1.0) / 2.0));
                eprintln!("ctl: read controls {} {place}", step::names(remote.buttons | (self.game.stick)(remote.stick)));
            }
            Order::Free => {
                self.let_play();
                FREE.store(true, Ordering::Relaxed);
                draw(true);
                self.free = Some(Instant::now());
            }
            // (The game goes on meanwhile: it may be in the middle of a save.)
            Order::Exit => {
                std::thread::spawn(|| {
                    wii_hw::finish_saving();
                    wii_render::exit(0);
                });
                return Ok(Some(Doing::Run(u32::MAX - 1)));
            }
        }
        Ok(None)
    }

    /// The player's own controls play from now on.
    fn let_play(&mut self) {
        step::hold_on(false, 0);
        wii_input::free();
        self.real = true;
    }

    /// The next order: waits for it here, and the game with it, unless the game goes at the console's speed.
    fn next(&mut self, number: u64) -> Option<String> {
        if let Some((class, there, orders, done, since)) = &mut self.looped {
            let at = *done % orders.len();
            let goes_on = at != 0 || self.game.has(self.mem, class) == *there;
            let over = number.saturating_sub(*since.get_or_insert(number)) > MOST_LOOP;
            if goes_on && !over {
                *done += 1;
                return Some(orders[at].clone());
            }
            let (times, end) = (*done / orders.len(), if *there { "no" } else { "a" });
            if goes_on {
                eprintln!("ctl: failed loop (field {number}): {times} times in {MOST_LOOP} fields, and there is never {end} {class}");
                self.lost = true;
            } else {
                eprintln!("ctl: looped {times} times, until there was {end} {class}");
                // (Something waited for in one of its rounds may not have come: the game is where the orders after it want it.)
                self.lost = false;
            }
            self.looped = None;
        }
        if std::mem::take(&mut self.lost) {
            // (The pictures are still taken: they show where the game is.)
            loop {
                match self.lines.recv_timeout(TOGETHER) {
                    Ok(line) if line.trim() == "exit" || line.trim_start().starts_with("shot ") => {
                        self.lost = true;
                        return Some(line);
                    }
                    Ok(line) if line.trim().is_empty() || line.starts_with('#') => {}
                    Ok(line) => eprintln!("ctl: skipped {}", line.trim()),
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => return Some("exit".into()),
                }
            }
        }
        if self.free.is_none() {
            // (No more of them: the file is over.)
            return Some(self.lines.recv().unwrap_or_else(|_| "exit".into()));
        }
        match self.lines.try_recv() {
            Ok(line) => Some(line),
            Err(TryRecvError::Disconnected) => Some("exit".into()),
            Err(TryRecvError::Empty) => None,
        }
    }

    /// Before each field of the game, on its thread.
    fn field(&mut self, number: u64) {
        if number == 0 {
            step::take_over();
            draw(false);
        }
        if let Some(due) = &mut self.free {
            // (The pause menu holds the clock. Not so by orders: a hidden run has no focus, and is not to stop for it.)
            while clock::is_held() {
                std::thread::sleep(LOOK_HELD);
                *due = Instant::now();
            }
            let now = Instant::now();
            std::thread::sleep(due.saturating_duration_since(now));
            *due = now.max(*due + FIELD);
        }
        if self.shaking {
            wii_input::tap_shake();
        }
        for (place, bytes) in &self.kept {
            if let Some(address) = place.address(self.mem) {
                self.mem.write_bytes(address, bytes);
            }
        }
        loop {
            if let Some((line, doing)) = &mut self.doing {
                match doing.field(self.mem, &self.game) {
                    Ok(false) => return,
                    Ok(true) => eprintln!("ctl: done {line} (field {number})"),
                    Err(e) => {
                        eprintln!("ctl: failed {line} (field {number}): {e}");
                        self.lost |= matches!(doing, Doing::Until(..));
                    }
                }
                self.doing = None;
            }
            let Some(line) = self.next(number) else { return };
            let line = line.trim().to_string();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let own: Vec<&str> = self.game.own.iter().map(|(name, _)| *name).collect();
            let started = parse(&line, &own).ok_or_else(|| "not an order (see recomp-wii's crates/orders)".to_string()).and_then(|order| self.start(order));
            match started {
                Ok(Some(doing)) => self.doing = Some((line, doing)),
                Ok(None) => eprintln!("ctl: done {line} (field {number})"),
                Err(e) => eprintln!("ctl: failed {line} (field {number}): {e}"),
            }
        }
    }
}

/// Why a place cannot be read or written.
const NOWHERE: &str = "the pointer points nowhere now";

fn memory(mem: Mem) -> [Vec<u8>; 2] {
    [mem.read_bytes(0x8000_0000, 24 << 20), mem.read_bytes(0x9000_0000, 64 << 20)]
}

/// The orders of the pipe or file at `path`, for the game to go by: to be called before the console is set up, and after
/// [`program_ends_at`]. The game's pictures are to go through [`Pictures::through`], and its controllers through [`through`].
pub fn start(path: &Path, mem: Mem, game: Game) -> std::io::Result<()> {
    // (Open for writing too, a pipe does not end when whoever wrote to it leaves.)
    let pipe = !std::fs::metadata(path)?.is_file();
    let source: Box<dyn Read + Send> = Box::new(std::fs::OpenOptions::new().read(true).write(pipe).open(path)?);
    eprintln!("ctl: reading orders from {}", path.display());
    let (sender, lines) = sync_channel(1024);
    std::thread::Builder::new().name("ctl".into()).spawn(move || {
        for line in BufReader::new(source).lines().map_while(Result::ok) {
            if sender.send(line).is_err() {
                return;
            }
        }
    })?;
    DRAWN.store(false, Ordering::Relaxed);
    let mut orders = Orders { lines, doing: None, shaking: false, kept: Vec::new(), looped: None, lost: false, real: false, free: None, mem, game };
    wii_hw::steps::by_field(DATE, Box::new(move |number| orders.field(number)));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use wii_input::button;

    const GAME: Game = Game { picture: || 0, stick: |_| 0, own: &[], there: |name| name == "TITLE" };

    #[test]
    fn what_the_port_knows_is_waited_for_as_a_class_is() {
        let mem = Mem::new();
        let waits = |name: &str, there| Doing::Until(name.into(), there, LOOK_EVERY).field(mem, &GAME);
        assert_eq!((waits("TITLE", true), waits("TITLE", false), waits("MENU", true), waits("MENU", false)), (Ok(true), Ok(false), Ok(false), Ok(true)));
    }

    fn told(lines: &[&str]) -> Orders {
        let (sender, receiver) = sync_channel(16);
        lines.iter().for_each(|line| sender.send((*line).to_string()).unwrap());
        Orders { lines: receiver, doing: None, shaking: false, kept: Vec::new(), looped: None, lost: false, real: false, free: None, mem: Mem::new(), game: GAME }
    }

    #[test]
    fn a_loop_that_ends_well_is_gone_on_from_whatever_a_round_of_it_lacked() {
        let mut orders = told(&["A 3"]);
        // (There is no MENU, which is what it goes round until.)
        orders.looped = Some(("MENU".into(), true, vec!["until POPUP".into()], 1, None));
        orders.lost = true;
        assert_eq!((orders.next(10), orders.lost), (Some("A 3".into()), false));
    }

    #[test]
    fn a_loop_whose_end_never_comes_is_given_up() {
        let mut orders = told(&["A 3", "shot x.png", "run 5"]);
        orders.looped = Some(("MENU".into(), false, vec!["A".into()], 0, None));
        assert_eq!((orders.next(10), orders.next(10 + MOST_LOOP)), (Some("A".into()), Some("A".into())));
        // What came after it was for the menu; the picture shows where the game is.
        assert_eq!((orders.next(11 + MOST_LOOP), orders.next(11 + MOST_LOOP)), (Some("shot x.png".into()), Some("exit".into())));
    }

    #[test]
    fn a_loop_ends_when_what_it_waits_for_is_there() {
        let mut orders = told(&["A 3"]);
        orders.looped = Some(("TITLE".into(), false, vec!["B".into()], 0, None));
        assert_eq!(orders.next(1), Some("A 3".into()));
    }

    #[test]
    fn a_number_is_waited_for_but_not_for_ever() {
        let mem = Mem::new();
        mem.w32(0x8100_0000, 0x8100_0100);
        mem.w32(0x8100_0104, 18.6f32.to_bits());
        let waits = |limit| {
            let mut doing = Doing::When(Number { pointer: 0x8100_0000, offset: 4, under: true, limit }, 3);
            std::iter::from_fn(|| (!doing.field(mem, &GAME).unwrap()).then_some(())).count()
        };
        assert_eq!((waits(20.0), waits(5.0)), (0, 3));
    }

    #[test]
    fn a_button_is_held_for_its_fields_and_let_go_before_the_next_order() {
        let mem = Mem::new();
        let mut doing = Doing::Play(Step::Press(button::A), false, 3, 2);
        let fields = std::iter::from_fn(|| (!doing.field(mem, &GAME).unwrap()).then_some(())).count();
        assert_eq!(fields, 5);
    }
}