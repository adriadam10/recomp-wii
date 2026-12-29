//! Development aid: what one picture of the game is drawn with, for the order `draws FOLDER`.
//!
//! `draws.txt` has each draw: where it is, its textures, and the registers that say how they are combined (the TEV's:
//! the general mode 0x00, the texture order 0x28, the operations 0xC0-0xDF, the constants' choice 0xF6-0xFD, and its
//! colours). Each texture is `ID.pam`, which ImageMagick reads; one that ends in `copy` was made by the game from its
//! own picture, and is not written. Only a test run keeps the textures.

use wii_hw::gx::vertex::VERTEX_SIZE;
use wii_hw::gx::frame::{Command, Draw, Frame, extra};
use std::collections::HashMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

struct Texture {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

#[derive(Default)]
pub(crate) struct Watch(HashMap<u64, Texture>);

static WANTED: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Of the next picture, into `folder`.
pub fn ask(folder: PathBuf) {
    *WANTED.lock().unwrap_or_else(|e| e.into_inner()) = Some(folder);
}

impl Watch {
    pub fn frame(&mut self, frame: &Frame) {
        for id in &frame.evictions {
            self.0.remove(id);
        }
        for t in &frame.uploads {
            let first = t.rgba[..(t.width * t.height * 4) as usize].to_vec();
            self.0.insert(t.id, Texture { width: t.width, height: t.height, rgba: first });
        }
        if frame.commands.iter().any(|c| matches!(c, Command::Draw(_)))
            && let Some(folder) = WANTED.lock().unwrap_or_else(|e| e.into_inner()).take()
        {
            match self.write(frame, &folder) {
                Ok(draws) => eprintln!("ctl: {draws} draws written to {}", folder.display()),
                Err(e) => eprintln!("ctl: failed draws {}: {e}", folder.display()),
            }
        }
    }

    fn write(&self, frame: &Frame, folder: &Path) -> std::io::Result<usize> {
        std::fs::create_dir_all(folder)?;
        let (mut text, mut draws) = (String::new(), 0);
        for command in &frame.commands {
            let Command::Draw(draw) = command else {
                let _ = writeln!(text, "-- {command:?}");
                continue;
            };
            let _ = writeln!(text, "{draws}: {}", describe(frame, draw));
            draws += 1;
            for bound in draw.textures.iter().filter(|t| t.id != 0) {
                let Some(t) = self.0.get(&bound.id) else { continue };
                let file = folder.join(format!("{:x}.pam", bound.id));
                if !file.exists() {
                    let mut pam = format!("P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n", t.width, t.height).into_bytes();
                    pam.extend_from_slice(&t.rgba);
                    std::fs::write(file, pam)?;
                }
            }
        }
        std::fs::write(folder.join("draws.txt"), text)?;
        Ok(draws)
    }
}

/// Where each texture coordinate comes from: how it is made (XF 0x1040), the matrix it goes through, the one after it (0x1050,
/// where they are on: 0x1012), and the size it is measured in (BP 0x30); and how the indirect textures move them (0x06-0x0E, 0x25-0x27).
fn describe_coordinates(out: &mut String, frame: &Frame, draw: &Draw, bp: &[u32]) {
    let xf = &frame.consts[draw.blocks.xf_regs as usize..][..0x58];
    let rows = |at: u32| frame.consts[at as usize..][..12].iter().map(|&w| f32::from_bits(w)).collect::<Vec<_>>();
    let _ = write!(out, "\n   projection {:?} kind {}", xf[0x20..0x26].iter().map(|&w| f32::from_bits(w)).collect::<Vec<_>>(), xf[0x26]);
    for i in 0..(xf[0x3F] & 15) as usize {
        let info = xf[0x40 + i];
        let which = if i < 4 { xf[0x18] >> (6 + 6 * i) } else { xf[0x19] >> (6 * (i - 4)) } & 63;
        let _ = write!(
            out, "\n   coordinate {i}: made {info:05x} (three {}, in {}, kind {}, from {}) matrix {which}", info >> 1 & 1, info >> 2 & 1, info >> 4 & 7, info >> 7 & 31
        );
        if which < 0x3D {
            let _ = write!(out, " {:?}", rows(draw.blocks.matrices + 4 * which));
        }
        if xf[0x12] & 1 != 0 {
            let post = xf[0x50 + i];
            let _ = write!(out, "\n      then {post:03x}");
            if post & 63 < 0x3E {
                let _ = write!(out, " {:?}", rows(draw.blocks.post + 4 * (post & 63)));
            }
        }
        let _ = write!(out, " size {:06x} {:06x}", bp[0x30 + 2 * i], bp[0x31 + 2 * i]);
    }
    if bp[0] >> 16 & 7 != 0 {
        let _ = write!(out, "\n   indirect: textures {:06x} scales {:06x} {:06x} matrices {:06x?}", bp[0x27], bp[0x25], bp[0x26], &bp[0x06..0x0F]);
    }
    let _ = write!(out, "\n   texture modes {:06x?}", (0..4).map(|i| bp[0x80 + i]).collect::<Vec<_>>());
}

/// The two channels' colours (XF 0x0A-0x0D: the light all round, then the surface's own) and how each is lit (0x0E-0x11), the lights
/// they take, and which ways the corners face, as the game gives them.
fn describe_light(out: &mut String, frame: &Frame, draw: &Draw) {
    let xf = &frame.consts[draw.blocks.xf_regs as usize..][..0x58];
    let _ = write!(out, "\n   channels {} colours {:08x?} lit {:04x?}", xf[0x09], &xf[0x0A..0x0E], &xf[0x0E..0x12]);
    let lit = xf[0x0E..0x12].iter().filter(|&c| c & 2 != 0).fold(0, |all, c| all | (c >> 2 & 15) | (c >> 11 & 15) << 4);
    for light in (0..8).filter(|n| lit >> n & 1 != 0) {
        let words = &frame.consts[draw.blocks.lights as usize + 16 * light..][..16];
        let _ = write!(out, "\n   light {light}: {:08x} fades {:?} at {:?} towards {:?}", words[3], floats(&words[4..10]), floats(&words[10..13]), floats(&words[13..16]));
    }
    if draw.geometry == 0 {
        let mut ways: Vec<[f32; 3]> = Vec::new();
        for &vertex in &frame.indices[draw.first_index as usize..(draw.first_index + draw.index_count) as usize] {
            let start = vertex as usize * VERTEX_SIZE + 12;
            let way: [f32; 3] = std::array::from_fn(|n| f32::from_ne_bytes(frame.vertices[start + 4 * n..start + 4 * n + 4].try_into().unwrap()));
            if ways.len() < 12 && !ways.contains(&way) {
                ways.push(way);
            }
        }
        let _ = write!(out, "\n   first normal matrix {:?} facing {ways:?}", floats(&frame.consts[draw.blocks.normals as usize..][..9]));
    }
}

fn floats(words: &[u32]) -> Vec<f32> {
    words.iter().map(|&w| f32::from_bits(w)).collect()
}

fn describe(frame: &Frame, draw: &Draw) -> String {
    let mut out = format!("{:?} {} indices, state {:?}", draw.topology, draw.index_count, draw.state);
    if draw.geometry == 0 {
        // The box around its corners as the game gives them, before its matrices, and the first one's colours.
        let indices = &frame.indices[draw.first_index as usize..(draw.first_index + draw.index_count) as usize];
        let float = |vertex: u32, at: usize| {
            let start = vertex as usize * VERTEX_SIZE + at;
            f32::from_ne_bytes(frame.vertices[start..start + 4].try_into().unwrap())
        };
        let around = |axis: usize| indices.iter().fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(float(v, 4 * axis)), b.max(float(v, 4 * axis))));
        if let Some(&first) = indices.first() {
            let colours = &frame.vertices[first as usize * VERTEX_SIZE + 48..][..8];
            let _ = write!(out, "\n   x {:?} y {:?} colours {colours:?}", around(0), around(1));
        }
    }
    let ids: Vec<_> = draw.textures.iter().map(|t| if t.id >> 63 != 0 { format!("{:x}copy", t.id << 1 >> 1) } else { format!("{:x}", t.id) }).collect();
    let matrix = &frame.consts[draw.blocks.matrices as usize..][..12];
    let _ = write!(out, "\n   textures {ids:?}\n   first matrix {:?}", matrix.iter().map(|&w| f32::from_bits(w)).collect::<Vec<_>>());
    let bp = &frame.consts[draw.blocks.bp as usize..][..256];
    let _ = write!(out, "\n   general {:06x} order {:06x?} alpha test {:06x}", bp[0], &bp[0x28..0x30], bp[0xF3]);
    let stages = ((bp[0] >> 10) & 15) as usize + 1;
    for stage in 0..stages {
        let _ = write!(out, "\n   stage {stage}: colour {:06x} alpha {:06x} indirect {:06x}", bp[0xC0 + 2 * stage], bp[0xC1 + 2 * stage], bp[0x10 + stage]);
    }
    describe_light(&mut out, frame, draw);
    describe_coordinates(&mut out, frame, draw, bp);
    let more = &frame.consts[draw.blocks.extra as usize..][..extra::SIZE];
    let _ = write!(out, "\n   constants' choice {:06x?}\n   colours {:?} constants {:?}", &bp[0xF6..0xFE], more[extra::COLORS..extra::KONST].iter().map(|&w| w as i32).collect::<Vec<_>>(), more[extra::KONST..extra::SIZE].iter().map(|&w| w as i32).collect::<Vec<_>>());
    out
}
