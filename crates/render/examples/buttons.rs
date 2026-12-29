//! What a port's list of buttons makes of its game's textures: `cargo run --example buttons -- LIST FOLDER OUT`.
//!
//! FOLDER has them as PNGs, each with the name it has in LIST: what `tools/buttons.py named` leaves, from those of wii-formats' example
//! `textures` or of `WII_DUMP_TEXTURES`, which have no `$` for a palette. OUT gets one picture for
//! each texture of the list: the game's, with the boxes of the list, and then with the buttons of an Xbox pad, a PlayStation one,
//! a Switch one and the keyboard. It is game data: it never goes to a repository.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<std::path::PathBuf> = std::env::args_os().skip(1).map(Into::into).collect();
    let [list, folder, out] = args.as_slice() else { return Err("usage: buttons LIST FOLDER OUT".into()) };
    std::fs::create_dir_all(out)?;
    let missing = wii_render::buttons::preview(&std::fs::read_to_string(list)?, folder, out)?;
    println!("{} not in {}", missing.len(), folder.display());
    missing.iter().for_each(|name| println!("  {name}"));
    Ok(())
}
