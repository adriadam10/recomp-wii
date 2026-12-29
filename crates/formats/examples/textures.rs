//! Finds the pictures in a game's files, for a port to see which of them show the Wii's buttons (`wii_render::buttons`).
//!
//! `cargo run --release -p wii-formats --example textures -- OUT FILE_OR_FOLDER...`
//!
//! It looks for TPL pictures and BRFNT fonts wherever they start inside a file, so archives need not be opened, but for the
//! compressed ones. Each picture is written once to OUT as a PNG with the name Dolphin gives it, and `list.tsv` says where each was
//! found. For a game that keeps its pictures some other way, `WII_DUMP_TEXTURES=OUT` writes the same as it is played.
//! OUT is game data: it never goes to a repository.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use wii_formats::{Image, brfnt, gxtex, tpl};

/// Sides past which something is no picture, but bytes that look like the start of one.
const SIDES: std::ops::RangeInclusive<u32> = 4..=1024;

fn files(path: &Path, into: &mut Vec<PathBuf>) -> std::io::Result<()> {
    if path.is_dir() {
        for entry in std::fs::read_dir(path)? {
            files(&entry?.path(), into)?;
        }
    } else {
        into.push(path.to_path_buf());
    }
    Ok(())
}

/// The pictures that start anywhere in `data`, each with its name and where it is.
fn pictures(data: &[u8]) -> Vec<(String, Image, String)> {
    let mut found = Vec::new();
    for at in (0..data.len().saturating_sub(16)).step_by(4) {
        let rest = &data[at..];
        if tpl::is_tpl(rest) {
            found.extend(tpl::named(rest).into_iter().enumerate().map(|(i, (name, image))| (name.full(), image, format!("{at:#x} picture {i}"))));
        } else if rest.starts_with(b"RFNT") {
            let (Some(font), Some(names)) = (brfnt::decode(rest, ""), brfnt::sheet_names(rest)) else { continue };
            for (i, (sheet, name)) in font.sheets.into_iter().zip(names).enumerate() {
                let image = Image { name: String::new(), width: sheet.width, height: sheet.height, rgba: sheet.rgba, format: gxtex::I4, hd: None };
                found.push((name.full(), image, format!("{at:#x} font sheet {i}")));
            }
        }
    }
    found.retain(|(_, image, _)| SIDES.contains(&image.width) && SIDES.contains(&image.height));
    found
}

fn main() -> std::io::Result<()> {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let out = args.next().ok_or_else(|| std::io::Error::other("usage: textures OUT FILE_OR_FOLDER..."))?;
    let mut list = Vec::new();
    for path in args {
        files(&path, &mut list)?;
    }
    std::fs::create_dir_all(&out)?;
    let (next, places) = (AtomicUsize::new(0), Mutex::new(BTreeMap::<String, Vec<String>>::new()));
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(1, usize::from) {
            scope.spawn(|| {
                while let Some(path) = list.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let data = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                    for (name, image, place) in pictures(&data) {
                        let new = {
                            let mut places = places.lock().unwrap();
                            let at = places.entry(name.clone()).or_default();
                            at.push(format!("{} {place}", path.display()));
                            at.len() == 1
                        };
                        if new {
                            wii_hd::community::write_png(&out.join(name + ".png"), image.width, image.height, &image.rgba).expect("the picture is written");
                        }
                    }
                }
            });
        }
    });
    let places = places.into_inner().unwrap();
    let lines: String = places.iter().map(|(name, at)| format!("{name}\t{}\t{}\n", at.len(), at.join("; "))).collect();
    std::fs::write(out.join("list.tsv"), lines)?;
    println!("{} pictures in {} files", places.len(), list.len());
    Ok(())
}
