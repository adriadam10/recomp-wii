//! Where the game is, by the names it gives its own parts: its screens are C++ objects, and an object starts with the
//! address of its class's table, which leads to the class's name (CodeWarrior's run-time type information). So a run
//! is steered by what is there (`Bb::CBBmainTask`), and not by looking at pictures or counting seconds.
//!
//! Nothing here belongs to one game: it serves any whose executable keeps those names.

use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use wii_runtime::Mem;

/// Where a game's executable starts.
const PROGRAM: u32 = 0x8000_4000;
/// Where this one ends, its variables included: from there on, what it makes as it runs.
static END: AtomicU32 = AtomicU32::new(PROGRAM);
const BANKS: [(u32, u32); 2] = [(0x8000_0000, 24 << 20), (0x9000_0000, 64 << 20)];
const LONGEST_NAME: usize = 200;

/// Tells where the executable ends, once it is read.
pub fn program_ends_at(address: u32) {
    END.store(address, Ordering::Relaxed);
}

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().unwrap()))
}

/// The classes of the executable in `program`, which is loaded at [`PROGRAM`]: the address of each one's table, and its name.
/// A table starts with the address of the class's description, and that one with the address of its name.
fn classes(program: &[u8]) -> HashMap<u32, String> {
    let inside = |address: u32| (address.is_multiple_of(4) && address >= PROGRAM).then(|| (address - PROGRAM) as usize);
    let name = |address: u32| {
        let text = program.get(address.checked_sub(PROGRAM)? as usize..)?;
        let text = &text[..text.iter().take(LONGEST_NAME).position(|&byte| byte == 0)?];
        let named = text.windows(2).any(|pair| pair == b"::") && text.iter().all(|byte| (b' '..=b'~').contains(byte));
        named.then(|| String::from_utf8_lossy(text).into_owned())
    };
    (0..program.len() / 4)
        .filter_map(|i| {
            let description = inside(word(program, i * 4)?)?;
            Some((PROGRAM + i as u32 * 4, name(word(program, description)?)?))
        })
        .collect()
}

/// The classes with `part` in their name. (Read once: the executable's tables do not change.)
fn named(mem: Mem, part: &str) -> impl Iterator<Item = (u32, &'static String)> {
    static CLASSES: OnceLock<HashMap<u32, String>> = OnceLock::new();
    let all = CLASSES.get_or_init(|| classes(&mem.read_bytes(PROGRAM, END.load(Ordering::Relaxed) - PROGRAM)));
    all.iter().filter(move |(_, name)| name.contains(part)).map(|(&table, name)| (table, name))
}

/// The memory the game makes its objects in, and the address of each piece.
fn free(mem: Mem) -> impl Iterator<Item = (u32, &'static [u8])> {
    let end = END.load(Ordering::Relaxed);
    BANKS.into_iter().filter_map(move |(start, size)| {
        let from = if (start..start + size).contains(&end) { end } else { start };
        Some((from, mem.bytes(from, start + size - from)?))
    })
}

/// The classes with `part` in their name that have an object now, and where each of them keeps the address of the class's table:
/// at its start, unless it comes from several classes.
pub fn alive(mem: Mem, part: &str) -> BTreeMap<String, Vec<u32>> {
    let tables: HashMap<u32, &String> = named(mem, part).collect();
    let end = END.load(Ordering::Relaxed);
    let mut found = BTreeMap::<String, Vec<u32>>::new();
    for (from, bank) in free(mem) {
        for (i, word) in bank.as_chunks().0.iter().map(|&bytes| u32::from_be_bytes(bytes)).enumerate() {
            if (PROGRAM..end).contains(&word)
                && let Some(name) = tables.get(&word)
            {
                found.entry((*name).clone()).or_default().push(from + i as u32 * 4);
            }
        }
    }
    found
}

/// Whether there is an object of a class with `part` in its name: [`alive`], for looking often.
pub fn is_alive(mem: Mem, part: &str) -> bool {
    let tables: Vec<u32> = named(mem, part).map(|(table, _)| table.to_be()).collect();
    // (In blocks with no way out of one half way, for the compiler to compare many words at once.)
    free(mem).flat_map(|(_, bank)| bank.chunks(1 << 14)).any(|block| {
        let words = block.as_chunks().0;
        tables.iter().any(|&table| words.iter().fold(false, |found, &bytes| found | (u32::from_ne_bytes(bytes) == table)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_class_is_found_by_its_table() {
        // The name at 0x10, its description at 0x20, its table at 0x28; and a table that leads to no name.
        let mut program = vec![0; 0x40];
        program[0x10..0x1C].copy_from_slice(b"Bb::CMain\0\0\0");
        for (at, address) in [(0x20, 0x10), (0x28, 0x20), (0x30, 0x2C)] {
            program[at..at + 4].copy_from_slice(&(PROGRAM + address).to_be_bytes());
        }
        assert_eq!(classes(&program), HashMap::from([(PROGRAM + 0x28, "Bb::CMain".to_string())]));
    }
}
