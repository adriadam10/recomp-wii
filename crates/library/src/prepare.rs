//! The first set-up, a port's `--prepare COPY`: takes the game's files out of the player's own disc image and makes the library
//! with its code. With an empty COPY, only the library, from the files already there: after an update, or, with `--again`,
//! even if it is there.
//!
//! It prints what recomp-menu's launcher and RecompLauncher read: `progress <0-1> <text>` and
//! `wrong-input <id> <why>`. An image whose data is encrypted (WBFS, ISO, CISO) needs the Wii's common key, which this
//! program does not carry: the player puts it in `common-key.bin`, in the data folder.

use crate::compile::{Profile, Toolchain};
use crate::{Result, Stamp, compile, toolchain};
use std::ops::Range;
use std::path::Path;
use std::sync::Mutex;
pub use wii_disc::DiscHeader;
use wii_disc::{Error, extract_opened, load_key_file, open_image};

/// What of the set-up is the port's.
pub struct Port<'a> {
    /// Whether the disc with that header is one the port plays, or why not. Asked before any file is taken out of it.
    pub accepts: &'a dyn Fn(&DiscHeader) -> std::result::Result<(), String>,
    /// Writes in the second folder the source of the game whose files are in the first (`wii_recomp::generate`).
    pub translate: &'a dyn Fn(&Path, &Path) -> Result<()>,
    /// What [`compile::compile`] is given to order the code by, left in a folder ([`Profile::unpack`]); `None`, nothing.
    pub profile: Option<&'a dyn Fn(&Path) -> Result<Profile>>,
    pub stamp: Stamp,
}

/// How much of the bar each step takes, about what it takes in time.
const COPYING: Range<f32> = 0.0..0.08;
const TRANSLATING: Range<f32> = 0.08..0.12;
const FETCHING: Range<f32> = 0.12..0.2;
const COMPILING: Range<f32> = 0.2..1.0;

/// Takes the files of `copy` out to the folder `game`, and makes the library in `code`, in the folder `data`.
pub fn run(port: &Port, copy: &Path, game: &Path, data: &Path, again: bool) -> Result<()> {
    let folder = data.join("code");
    if !copy.as_os_str().is_empty() {
        extract(port, copy, game, &data.join("common-key.bin"))?;
    }
    let library = port.stamp.library(&folder);
    if again && library.exists() {
        std::fs::remove_file(library)?;
    }
    make_code(port, game, &folder)
}

/// Prints how far a step is, once for each hundredth of the whole.
struct Progress {
    step: Range<f32>,
    text: &'static str,
    said: Mutex<Option<u32>>,
}

impl Progress {
    fn new(step: Range<f32>, text: &'static str) -> Progress {
        let progress = Progress { step, text, said: Mutex::new(None) };
        progress.at(0.0);
        progress
    }

    fn at(&self, done: f32) {
        let whole = self.step.start + (self.step.end - self.step.start) * done.clamp(0.0, 1.0);
        let hundredth = (whole * 100.0).round() as u32;
        let mut said = self.said.lock().unwrap();
        if said.is_none_or(|before| hundredth > before) {
            *said = Some(hundredth);
            println!("progress {:.2} {}", hundredth as f32 / 100.0, self.text);
        }
    }
}

fn extract(port: &Port, copy: &Path, game: &Path, key: &Path) -> std::result::Result<(), String> {
    println!("progress 0 Reading your copy");
    let mut image = open_image(copy).map_err(|e| wrong(&e.to_string()))?;
    let header = DiscHeader::read(image.as_mut()).map_err(|e| wrong(&e.to_string()))?;
    (port.accepts)(&header).map_err(|e| wrong(&format!("{}: {e}", header.title)))?;
    let key = key.exists().then(|| load_key_file(key)).transpose().map_err(|e| e.to_string())?;
    let progress = Progress::new(COPYING, "Copying the game's files");
    let done = extract_opened(image.as_mut(), key.as_ref(), game, |done, total, _| {
        progress.at(done as f32 / total.max(1) as f32);
        Ok(())
    });
    match done {
        Ok(_) => Ok(()),
        Err(Error::Key(why)) => Err(wrong(&format!("{why}: put it in common-key.bin, in the data folder, or use an .rvz, which needs none"))),
        Err(e) => Err(e.to_string()),
    }
}

/// Makes the library with the game's code, if this version of the program has not made it yet.
fn make_code(port: &Port, game: &Path, folder: &Path) -> Result<()> {
    let library = port.stamp.library(folder);
    if !library.exists() {
        let source = folder.join("source");
        let translating = Progress::new(TRANSLATING, "Translating the game's code");
        (port.translate)(game, &source)?;
        translating.at(1.0);
        // The player's own compiler, if there is one; if there is not, or it cannot, one just for this.
        let own = Toolchain::installed().is_some_and(|own| {
            eprintln!("[prepare] {}, in {}", own.version, own.sysroot.display());
            compile_with(port, &own, &source, folder).inspect_err(|e| eprintln!("[prepare] it could not: {e}")).is_ok()
        });
        if !own {
            let fetching = Progress::new(FETCHING, "Downloading the Rust compiler");
            let fetched = toolchain::get(folder, &|done| fetching.at(done))?;
            compile_with(port, &fetched, &source, folder)?;
            toolchain::remove(folder)?;
        }
        std::fs::remove_dir_all(&source)?;
    }
    // What other versions of the program left.
    for entry in std::fs::read_dir(folder)?.flatten() {
        if entry.path() != library {
            let removed = if entry.path().is_dir() { std::fs::remove_dir_all(entry.path()) } else { std::fs::remove_file(entry.path()) };
            removed?;
        }
    }
    println!("progress 1 Ready");
    Ok(())
}

fn compile_with(port: &Port, toolchain: &Toolchain, source: &Path, folder: &Path) -> Result<()> {
    let compiling = Progress::new(COMPILING, "Compiling the game's code");
    let toolchain = Toolchain { profile: port.profile.map(|unpack| unpack(folder)).transpose()?, ..toolchain.clone() };
    compile::compile(&toolchain, port.stamp, source, folder, compile::jobs(), &|done| compiling.at(done)).map(drop)
}

/// Tells the launcher that the copy is not the one it needs.
fn wrong(why: &str) -> String {
    println!("wrong-input game {why}");
    why.to_string()
}
