//! Gives `COMMON` a value that changes with whatever every game's code is made from: the translator, the runtime's half
//! of it and how it is compiled.

use std::path::{Path, PathBuf};

const SOURCES: [&str; 5] = ["src/compile.rs", "../dol/src", "../ppc/src", "../recomp/src", "../runtime/src"];

/// What of them is only the program's, and not in the library (`RUNTIME` in src/compile.rs): a change there is no reason to
/// compile the game again.
const PROGRAMS_OWN: [&str; 1] = ["../runtime/src/clock.rs"];

fn files(path: &Path, list: &mut Vec<PathBuf>) {
    if path.is_dir() {
        for entry in std::fs::read_dir(path).unwrap() {
            files(&entry.unwrap().path(), list);
        }
    } else {
        list.push(path.to_path_buf());
    }
}

fn main() {
    let mut list = Vec::new();
    for source in SOURCES {
        println!("cargo:rerun-if-changed={source}");
        files(Path::new(source), &mut list);
    }
    list.retain(|file| !PROGRAMS_OWN.iter().any(|own| file == Path::new(own)));
    list.sort();
    // FNV-1a, blind to how git writes the ends of lines.
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for file in list {
        for byte in std::fs::read(&file).unwrap().into_iter().filter(|&b| b != b'\r') {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    println!("cargo:rustc-env=COMMON={hash:#x}");
    println!("cargo:rerun-if-changed=build.rs");
}
