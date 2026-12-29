//! A run that is the same every time: the guest's clock goes from one event of the hardware to the next, as soon as the
//! game has nothing left to do before it, and not with the host's.
//!
//! The rest of the machine already answers on the thread that asks (disc, storage, sound program), one guest thread runs at
//! a time, and interrupts come in at fixed points of its code. So the clock, the date and the input are all that could
//! differ between two runs. The input is the caller's, who is told of each field before the game is, and may keep the
//! game there for as long as it likes.
//!
//! It goes as fast as the host can: nothing waits for a real 60th of a second.

use crate::Machine;
use crate::irq::Irq;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use wii_runtime::clock;

/// Called before each field with its number, from 0.
pub type OnField = Box<dyn FnMut(u64) + Send>;

struct Steps {
    date: u32,
    on_field: Mutex<(u64, OnField)>,
}

static STEPS: OnceLock<Steps> = OnceLock::new();

/// How long the game may go on without waiting for anything before the log says so.
const LONG: Duration = Duration::from_secs(5);

/// The machine is to go by steps, from the console's date `date` (seconds since 2000-01-01). To be called before
/// [`crate::install`].
pub fn by_field(date: u32, on_field: OnField) {
    if STEPS.set(Steps { date, on_field: Mutex::new((0, on_field)) }).is_err() {
        panic!("the machine goes by steps already");
    }
    clock::step(|| {
        if let Some(machine) = crate::MACHINE.get() {
            due(machine);
        }
    });
}

pub(crate) fn date() -> Option<u32> {
    STEPS.get().map(|steps| steps.date)
}

/// What has come due: the game has read the clock for so long that it got there.
fn due(machine: &Machine) {
    while let Some((at, event)) = machine.timers.take(clock::now()) {
        machine.fire(event, at);
    }
}

/// Poll points one after another with the clock still, after which the game is waiting in a loop for what an interrupt will
/// change (the Bluetooth stack does, with a delay that is an empty function): about 2 ms of the console's work.
const MOST_POLLS: u32 = 1 << 18;
static POLLS: AtomicU32 = AtomicU32::new(0);
static POLLED_AT: AtomicU64 = AtomicU64::new(0);

/// The game is at a poll point: whether it has an interrupt to take. After many of them the next event comes. (They are the
/// game's own, so it comes at the same place in every run; and one guest thread runs at a time, so they are counted plainly.)
pub(crate) fn polled(machine: &Machine) -> bool {
    let now = clock::now();
    let mut polls = POLLS.load(Ordering::Relaxed) + 1;
    if POLLED_AT.load(Ordering::Relaxed) != now {
        POLLED_AT.store(now, Ordering::Relaxed);
        polls = 0;
    } else if polls >= MOST_POLLS {
        polls = 0;
        until_interrupted(machine);
    }
    POLLS.store(polls, Ordering::Relaxed);
    Irq::requested()
}

/// The game has nothing to do: goes on to the next event, and the next, until one interrupts it.
pub(crate) fn until_interrupted(machine: &Machine) {
    while !machine.irq.pending() {
        let Some((at, event)) = machine.timers.take(u64::MAX) else { return };
        clock::step_to(at);
        machine.fire(event, at);
    }
}

/// A field is about to start.
pub(crate) fn field() {
    let Some(steps) = STEPS.get() else { return };
    let mut on_field = steps.on_field.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let number = on_field.0;
    on_field.0 += 1;
    (on_field.1)(number);
}

/// Tells the log when the game neither waits nor reads the clock: the time it waits for would never come.
pub(crate) fn watch() {
    let _ = std::thread::Builder::new().name("steps".into()).spawn(|| {
        let mut before = clock::now();
        loop {
            std::thread::sleep(LONG);
            // (Kept at a field by the caller, the lock is taken.)
            let kept = STEPS.get().is_none_or(|steps| steps.on_field.try_lock().is_err());
            let now = clock::now();
            if now == before && !kept {
                eprintln!("[steps] the game has not waited for anything in {LONG:?}: it may be waiting for time that does not pass");
            }
            before = now;
        }
    });
}
