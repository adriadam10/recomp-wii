//! The buttons of what the player uses, painted over those of the Wii Remote in a port's game.
//!
//! The port says which of its game's textures show buttons, and where on each ([`Buttons`]); the pictures are drawn here
//! (`wii_look::prompts`), under the player's bindings, and change as another keyboard or gamepad is picked up. A texture is known
//! by the name Dolphin gives it, which is also the one it is dumped with (`WII_DUMP_TEXTURES`, or wii-formats' example `textures`).
//!
//! The list is a text, a texture and then what is on it, each with its left, top, width and height in texels:
//!
//! ```text
//! # the menus' buttons
//! tex1_104x200_0123456789abcdef_0123456789abcdef_9
//! A 2 2 40 36
//! A 60 2 36 36 shape
//! ```
//!
//! A game that draws one texture in many palettes has a `$` for the palette's hash, as Dolphin's packs do, and the list stands for all.
//! Where one of them leaves a button all of one colour, it is the shadow the game puts under it, and so is the player's.
//!
//! What is behind a button is made up from the texels on the edges of its box, which is to be a texel or two larger than it. A `shape`
//! is only the button's outline, with an edge and an inside of one colour each, as a game lays over it to light it. After a button on a
//! disc comes `round`: only the circle in its box is made up. A last word, `itself`, is for one that is not to be taken for another even
//! while the port has them change places ([`Buttons::stands_for`]). A button that nothing does for the player stays as the game has it.
//!
//! A picture of a player's texture pack is left as its maker painted it, and so are those of a port's own (`wii_hw::set_hd_pack`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use wii_gx::texture::Replacements;
use wii_hd::dolphin::TextureName;
pub use wii_look::prompts::Wii;
use wii_look::prompts::{self, Art, Bitmap, Bounds, Symbol};
pub use wii_settings::Prompts;
use wii_settings::{Action, InputSettings};

/// What a port says of the buttons its game shows.
#[derive(Clone, Copy)]
pub struct Buttons {
    /// The textures that show them (see the module).
    pub pictures: &'static str,
    /// The one of the player's buttons that does now what the game shows a button for: another than the same only while the port
    /// has them change places, as with a remote held sideways, or for one kind of controller, as with a pad that the keyboard's
    /// stick does too.
    pub stands_for: fn(Wii, Prompts) -> Wii,
}

/// The words of the list.
const NAMES: [(&str, Wii); 14] = [
    ("A", Wii::A),
    ("B", Wii::B),
    ("C", Wii::C),
    ("Z", Wii::Z),
    ("1", Wii::One),
    ("2", Wii::Two),
    ("+", Wii::Plus),
    ("-", Wii::Minus),
    ("stick", Wii::Stick),
    ("dpad", Wii::Dpad),
    ("up", Wii::DpadUp),
    ("down", Wii::DpadDown),
    ("shake", Wii::Remote),
    ("nunchuk", Wii::Nunchuk),
];

/// The most texels a texture is made larger to.
const LARGEST: u32 = 512 << 10;
/// The most times larger it is made, a side: as large as the pictures are drawn.
const MOST_TIMES: u32 = 4;
/// Texels, on its shorter side, under which the name of a key is not read on a button: a texel is about one of the console's 480 lines.
const LITTLE: u32 = 32;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    wii: Wii,
    place: Bounds,
    kind: Kind,
    /// Whatever stands for it.
    itself: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Plain,
    /// Only its outline, filled.
    Shape,
    /// On a disc: what is behind it is made up in a circle.
    Round,
}

#[derive(Debug, PartialEq)]
struct Texture {
    name: String,
    width: u32,
    height: u32,
    /// It is there for every palette it is drawn in.
    any_palette: bool,
    /// Its format has no colours, or no transparency of its own.
    gray: bool,
    bare: bool,
    spots: Vec<Spot>,
}

/// Reads the list. An error says which line is wrong.
fn read(list: &str) -> Result<Vec<Texture>, String> {
    let mut textures: Vec<Texture> = Vec::new();
    for (number, line) in list.lines().enumerate() {
        let line = line.split_once("# ").map_or(line, |(before, _)| before).trim();
        if line.is_empty() || line == "#" {
            continue;
        }
        let wrong = |why: &str| format!("line {}: {why}: {line}", number + 1);
        if let Some(rest) = line.strip_prefix(wii_hd::dolphin::PREFIX) {
            let size = rest.split('_').next().and_then(|size| size.split_once('x'));
            let (width, height) = size.and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).ok_or_else(|| wrong("no size in the name"))?;
            let format: u32 = rest.rsplit('_').next().and_then(|format| format.parse().ok()).ok_or_else(|| wrong("no format in the name"))?;
            // (Whether it is sampled with a mipmap filter is the same picture.)
            let name = line.replacen("_m_", "_", 1);
            if textures.iter().any(|one| one.name == name) {
                return Err(wrong("the texture is there twice"));
            }
            let any_palette = name.contains("_$_");
            textures.push(Texture { name, width, height, any_palette, gray: format <= 3, bare: format <= 1, spots: Vec::new() });
            continue;
        }
        let texture = textures.last_mut().ok_or_else(|| wrong("a button before any texture"))?;
        let words: Vec<&str> = line.split_whitespace().collect();
        let wii = NAMES.iter().find(|(name, _)| words.first() == Some(name)).ok_or_else(|| wrong("no such button"))?.1;
        let numbers: Option<Vec<u32>> = words.get(1..5).and_then(|numbers| numbers.iter().map(|n| n.parse().ok()).collect());
        let Some(&[x0, y0, width, height]) = numbers.as_deref() else { return Err(wrong("a button has a left, a top, a width and a height")) };
        let place = Bounds { x0, y0, x1: x0 + width, y1: y0 + height };
        if width < 3 || height < 3 || place.x1 > texture.width || place.y1 > texture.height {
            return Err(wrong("the button is not on the texture"));
        }
        let (itself, more) = match &words[5..] {
            [more @ .., "itself"] => (true, more),
            more => (false, more),
        };
        let kind = match more {
            [] => Kind::Plain,
            ["shape"] => Kind::Shape,
            ["round"] => Kind::Round,
            _ => return Err(wrong("what follows the numbers can only be `shape` or `round`, and `itself`")),
        };
        texture.spots.push(Spot { wii, place, kind, itself });
    }
    match textures.iter().find(|one| one.spots.is_empty()) {
        Some(empty) => Err(format!("{} has no buttons", empty.name)),
        None => Ok(textures),
    }
}

/// What the list gets wrong, for a port's test.
pub fn check(list: &str) -> Result<(), String> {
    read(list).map(drop)
}

/// What is shown: the kind of buttons, the bindings, and what stands for each of [`Wii::ALL`].
#[derive(Clone, PartialEq)]
struct Shown {
    prompts: Prompts,
    input: InputSettings,
    stands: [Wii; Wii::ALL.len()],
}

struct Painter {
    textures: Vec<Texture>,
    keys: HashMap<String, u64>,
    art: Art,
    stands_for: fn(Wii, Prompts) -> Wii,
    shown: RwLock<Shown>,
    generation: AtomicU64,
}

static CURRENT: OnceLock<Arc<Painter>> = OnceLock::new();

/// Shows the player's buttons from now on. What it returns goes to `wii_hw::set_texture_replacements`.
pub fn install(buttons: Buttons) -> Result<Arc<dyn Replacements>, String> {
    let painter = Arc::new(Painter::new(buttons)?);
    eprintln!("[buttons] {} of the game's textures show buttons", painter.textures.len());
    Ok(CURRENT.get_or_init(|| painter).clone())
}

/// Shows those of what the player uses now. Called by the window as it runs.
pub(crate) fn follow_input() {
    if let Some(painter) = CURRENT.get() {
        painter.show(wii_input::prompts(), wii_input::prompt_settings());
    }
}

impl Painter {
    fn new(buttons: Buttons) -> Result<Painter, String> {
        let textures = read(buttons.pictures)?;
        let keys = textures.iter().zip(0..).map(|(one, key)| (one.name.clone(), key)).collect();
        let shown = Shown { prompts: Prompts::Wii, input: InputSettings::default(), stands: Wii::ALL };
        Ok(Painter { textures, keys, art: Art::drawn(), stands_for: buttons.stands_for, shown: RwLock::new(shown), generation: AtomicU64::new(1) })
    }

    fn show(&self, prompts: Prompts, input: InputSettings) {
        let shown = Shown { prompts, input, stands: Wii::ALL.map(|wii| (self.stands_for)(wii, prompts)) };
        if *self.shown.read().unwrap_or_else(|e| e.into_inner()) != shown {
            *self.shown.write().unwrap_or_else(|e| e.into_inner()) = shown;
            self.generation.fetch_add(1, Ordering::Release);
        }
    }

    fn paint(&self, texture: &Texture, shown: &Shown, picture: &mut Bitmap) {
        for spot in &texture.spots {
            let stands = Wii::ALL.iter().position(|one| *one == spot.wii && !spot.itself).map_or(spot.wii, |at| shown.stands[at]);
            // (For a gamepad without a −, `symbol` gives what does +, which is the same only in Galaxy 2.)
            if stands == Wii::Minus && matches!(shown.prompts, Prompts::Gamepad(_)) && shown.input.gamepad.shown(Action::Minus).is_none() {
                continue;
            }
            let Some(symbol) = prompts::symbol(stands, shown.prompts, &shown.input).filter(|symbol| *symbol != Symbol::Unbound) else { continue };
            let across = |x: u32| x * picture.width / texture.width;
            let down = |y: u32| y * picture.height / texture.height;
            let place = Bounds { x0: across(spot.place.x0), y0: down(spot.place.y0), x1: across(spot.place.x1), y1: down(spot.place.y1) };
            // In the smallest levels nothing is left of a button, and one palette of many may be there to hide it.
            if place.x0 >= place.x1 || place.y0 >= place.y1 || texture.any_palette && picture.is_clear(place) {
                continue;
            }
            let (w, h) = (place.width(), place.height());
            // (A texel is left free around it: the next picture of the texture may start there.)
            let edge = (w / spot.place.width()).min(w / 4);
            let room = Bounds { x0: edge, y0: edge.min(h / 4), x1: w - edge, y1: h - edge.min(h / 4) };
            let mut button = self.art.picture_sized(symbol, w, h, room, spot.place.width().min(spot.place.height()) < LITTLE);
            if spot.kind == Kind::Shape {
                let [edge, inside] = picture.solid_and_middle(place);
                button = button.silhouette(edge, inside);
            } else if let Some(shadow) = picture.only_colour(place).filter(|_| texture.any_palette) {
                button = button.silhouette(shadow, shadow);
            }
            if texture.gray {
                button.without_colours();
            }
            if spot.kind == Kind::Round { picture.clear_round(place) } else { picture.clear(place) }
            picture.lay(&button, place.x0 as i32, place.y0 as i32);
        }
        if texture.bare {
            // Of these the console takes the brightness as how solid it is.
            for texel in picture.rgba.chunks_exact_mut(4) {
                texel[3] = texel[0];
            }
        }
    }
}

impl Replacements for Painter {
    fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    fn replaces(&self, _key: u64) -> bool {
        false
    }

    fn by_name(&self) -> bool {
        true
    }

    fn named(&self, name: &TextureName) -> Option<u64> {
        let plain = TextureName { mipmapped: false, ..name.clone() };
        self.keys.get(&plain.full()).or_else(|| self.keys.get(&plain.any_tlut())).copied()
    }

    fn scale(&self, key: u64) -> u32 {
        if self.shown.read().unwrap_or_else(|e| e.into_inner()).prompts == Prompts::Wii {
            return 1;
        }
        let Some(texture) = self.textures.get(key as usize) else { return 1 };
        (1..=MOST_TIMES).rev().find(|times| texture.width * texture.height * times * times <= LARGEST).unwrap_or(1)
    }

    fn repaint(&self, key: u64, width: u32, height: u32, levels: u32, rgba: &mut [u8]) {
        let Some(texture) = self.textures.get(key as usize) else { return };
        let shown = self.shown.read().unwrap_or_else(|e| e.into_inner()).clone();
        if shown.prompts == Prompts::Wii {
            return;
        }
        let mut offset = 0;
        for level in 0..levels.max(1) {
            let (w, h) = ((width >> level).max(1), (height >> level).max(1));
            let size = (w * h * 4) as usize;
            let Some(pixels) = rgba.get_mut(offset..offset + size) else { return };
            let mut picture = Bitmap { width: w, height: h, rgba: pixels.to_vec() };
            self.paint(texture, &shown, &mut picture);
            pixels.copy_from_slice(&picture.rgba);
            offset += size;
        }
    }
}

/// For development: writes in `out`, for each texture of `list` whose PNG is in `folder`, the game's with the boxes of its buttons and
/// what each kind of controller makes of it. The names of the textures that are not there are returned.
pub fn preview(list: &str, folder: &std::path::Path, out: &std::path::Path) -> Result<Vec<String>, String> {
    use wii_settings::PadKind::{PlayStation, Switch, Xbox};
    let painter = Painter::new(Buttons { pictures: Box::leak(list.into()), stands_for: |wii, _| wii })?;
    let mut missing = Vec::new();
    for (key, texture) in painter.textures.iter().enumerate() {
        let sampled = texture.name.replacen('_', "\0", 1).replacen('_', "_m_", 1).replace('\0', "_");
        let Some(bytes) = [&texture.name, &sampled].iter().find_map(|name| std::fs::read(folder.join(format!("{name}.png"))).ok()) else {
            missing.push(texture.name.clone());
            continue;
        };
        let game = wii_hd::community::read_png(&bytes)?;
        let game = Bitmap { width: game.width, height: game.height, rgba: game.levels.into_iter().next().unwrap_or_default() };
        let (w, h) = (texture.width * MOST_TIMES, texture.height * MOST_TIMES);
        let large = game.resized(w, h);
        let ground = |width: u32, height: u32| Bitmap { width, height, rgba: [70, 110, 90, 255].repeat((width * height) as usize) };
        let mut sheet = ground((w + 8) * 5, h);
        let mut boxed = large.clone();
        for Bounds { x0, y0, x1, y1 } in texture.spots.iter().map(|spot| spot.place) {
            let red = |w: u32, h: u32| Bitmap { width: w, height: h, rgba: [255, 0, 0, 255].repeat((w * h) as usize) };
            let [x0, y0, x1, y1] = [x0, y0, x1, y1].map(|at| at * MOST_TIMES);
            for (x, y, w, h) in [(x0, y0, x1 - x0, 1), (x0, y1 - 1, x1 - x0, 1), (x0, y0, 1, y1 - y0), (x1 - 1, y0, 1, y1 - y0)] {
                boxed.lay(&red(w, h), x as i32, y as i32);
            }
        }
        sheet.lay(&boxed, 0, 0);
        for (prompts, at) in [Prompts::Gamepad(Xbox), Prompts::Gamepad(PlayStation), Prompts::Gamepad(Switch), Prompts::KeyboardMouse].into_iter().zip(1..) {
            painter.show(prompts, InputSettings::default());
            let mut picture = large.clone();
            painter.repaint(key as u64, w, h, 1, &mut picture.rgba);
            sheet.lay(&picture, at * (w as i32 + 8), 0);
        }
        wii_hd::community::write_png(&out.join(format!("{}.png", texture.name)), sheet.width, sheet.height, &sheet.rgba).map_err(|e| e.to_string())?;
    }
    Ok(missing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wii_settings::PadKind;

    const LIST: &str = "# two buttons, and the light over one\ntex1_64x32_00000000000000ab_00000000000000cd_9\nA 2 2 24 24\n2 34 2 24 24 # the other\ntex1_32x32_m_00000000000000ef_3\nA 4 4 24 24 shape\n";

    fn swapped(wii: Wii, _: Prompts) -> Wii {
        if wii == Wii::Two { Wii::A } else { wii }
    }

    fn name(texture: u64, tlut: Option<u64>, (width, height): (u32, u32), format: u32) -> TextureName {
        TextureName { width, height, mipmapped: false, texture, tlut, format }
    }

    /// The first texture of the list as it is painted, on a blue ground.
    fn painted(painter: &Painter) -> Bitmap {
        let mut picture = Bitmap { width: 256, height: 128, rgba: [20, 40, 160, 255].repeat(256 * 128) };
        painter.repaint(0, 256, 128, 1, &mut picture.rgba);
        picture
    }

    fn cut(picture: &Bitmap, x: u32) -> Bitmap {
        Bitmap::cut(&picture.rgba, picture.width, x * 4, 8, 96, 96).unwrap()
    }

    #[test]
    fn a_texture_is_known_by_its_name_however_it_is_sampled() {
        let painter = Painter::new(Buttons { pictures: LIST, stands_for: |wii, _| wii }).unwrap();
        let first = name(0xab, Some(0xcd), (64, 32), 9);
        assert_eq!(painter.named(&first), Some(0));
        assert_eq!(painter.named(&first.other_filtering()), Some(0));
        assert_eq!(painter.named(&name(0xef, None, (32, 32), 3)), Some(1));
        assert_eq!(painter.named(&name(0xab, Some(0xce), (64, 32), 9)), None, "in other colours it is another");
    }

    #[test]
    fn a_texture_of_many_palettes_is_there_once_and_its_shadow_stays_one() {
        let painter = Painter::new(Buttons { pictures: "tex1_32x32_00000000000000ab_$_8\nA 4 4 24 24\n", stands_for: |wii, _| wii }).unwrap();
        for tlut in [1, 2] {
            assert_eq!(painter.named(&name(0xab, Some(tlut), (32, 32), 8)), Some(0));
        }
        assert_eq!(painter.named(&name(0xac, Some(1), (32, 32), 8)), None);
        painter.show(Prompts::Gamepad(PadKind::Xbox), InputSettings::default());
        let colours = |letter: [u8; 4]| {
            let mut rgba = [0u8; 4].repeat(32 * 32);
            (8..24).for_each(|y| (8..24).for_each(|x| rgba[(y * 32 + x) * 4..][..4].copy_from_slice(&[0, 0, 0, 200])));
            rgba[(16 * 32 + 16) * 4..][..4].copy_from_slice(&letter);
            painter.repaint(0, 32, 32, 1, &mut rgba);
            rgba.chunks_exact(4).filter(|p| p[3] > 0).map(|p| [p[0], p[1], p[2]]).collect::<std::collections::HashSet<_>>().len()
        };
        assert_eq!(colours([0, 0, 0, 200]), 1);
        assert!(colours([255; 4]) > 1);
        let mut hidden = [90, 90, 90, 0].repeat(32 * 32);
        painter.repaint(0, 32, 32, 1, &mut hidden);
        assert_eq!(hidden, [90, 90, 90, 0].repeat(32 * 32), "a palette that hides it");
    }

    #[test]
    fn every_level_of_a_texture_is_painted_down_to_the_last() {
        let painter = Painter::new(Buttons { pictures: "tex1_128x128_00000000000000ab_3\nA 64 40 24 40 round\nB 0 0 9 9\n", stands_for: |wii, _| wii }).unwrap();
        painter.show(Prompts::Gamepad(PadKind::Xbox), InputSettings::default());
        let texels: u32 = (0..8).map(|level| (128u32 >> level).pow(2)).sum();
        let game = [20, 40, 160, 255].repeat(texels as usize);
        let mut rgba = game.clone();
        painter.repaint(0, 128, 128, 8, &mut rgba);
        assert_ne!(rgba[128 * 128 * 4..][..64 * 64 * 4], game[128 * 128 * 4..][..64 * 64 * 4], "the second level too");
        assert_eq!(rgba[rgba.len() - 4..], game[..4], "the last, of one texel, has no room for them");
    }

    #[test]
    fn each_kind_of_controller_has_its_own_buttons_and_the_wii_the_games() {
        let painter = Painter::new(Buttons { pictures: LIST, stands_for: |wii, _| wii }).unwrap();
        let plain = painted(&painter);
        assert!(plain.rgba.chunks_exact(4).all(|p| p == [20, 40, 160, 255]));
        assert_eq!(painter.scale(0), 1);
        let kinds = [Prompts::Gamepad(PadKind::Xbox), Prompts::Gamepad(PadKind::PlayStation), Prompts::Gamepad(PadKind::Switch), Prompts::KeyboardMouse];
        let mut seen = vec![cut(&plain, 2)];
        for kind in kinds {
            let before = painter.generation();
            painter.show(kind, InputSettings::default());
            assert!(painter.generation() > before);
            let picture = painted(&painter);
            assert_eq!(painter.scale(0), 4);
            assert!(!seen.contains(&cut(&picture, 2)), "{kind:?}");
            seen.push(cut(&picture, 2));
            // What is between the two is as it was, and the ground shows round them.
            assert!((0..128).all(|y| picture.rgba[(y * 256 + 30 * 4) * 4..][..4] == [20, 40, 160, 255]));
            assert_eq!(cut(&picture, 2).rgba[..4], [20, 40, 160, 255]);
        }
    }

    #[test]
    fn a_button_that_nothing_does_stays_as_it_is() {
        let painter = Painter::new(Buttons { pictures: LIST, stands_for: |wii, _| wii }).unwrap();
        let plain = painted(&painter);
        // (A gamepad has no 2.)
        painter.show(Prompts::Gamepad(PadKind::Xbox), InputSettings::default());
        let picture = painted(&painter);
        assert_eq!(cut(&picture, 34), cut(&plain, 34));
        assert_ne!(cut(&picture, 2), cut(&plain, 2));
        // Nor a −, and what does + is not it.
        let minus = Painter::new(Buttons { pictures: "tex1_64x32_00000000000000ab_9\n- 2 2 24 24\n", stands_for: |wii, _| wii }).unwrap();
        minus.show(Prompts::Gamepad(PadKind::Xbox), InputSettings::default());
        assert_eq!(painted(&minus), plain);
        minus.show(Prompts::KeyboardMouse, InputSettings::default());
        assert_ne!(painted(&minus), plain);
    }

    #[test]
    fn a_button_that_changed_places_shows_the_one_that_does_it() {
        let painter = Painter::new(Buttons { pictures: LIST, stands_for: swapped }).unwrap();
        painter.show(Prompts::Gamepad(PadKind::Xbox), InputSettings::default());
        let picture = painted(&painter);
        assert_eq!(cut(&picture, 2), cut(&picture, 34));
        let before = painter.generation();
        painter.show(Prompts::Gamepad(PadKind::Xbox), InputSettings::default());
        assert_eq!(painter.generation(), before, "shown again, nothing is made again");
        // But for one that is always itself: a gamepad has no 2, and the game's stays.
        let list = "tex1_64x32_00000000000000ab_9\nA 2 2 24 24\n2 34 2 24 24 itself\n";
        let itself = Painter::new(Buttons { pictures: list, stands_for: swapped }).unwrap();
        let plain = painted(&itself);
        itself.show(Prompts::Gamepad(PadKind::Xbox), InputSettings::default());
        assert_eq!(cut(&painted(&itself), 34), cut(&plain, 34));
    }

    #[test]
    fn a_shape_is_of_the_colour_it_had() {
        let painter = Painter::new(Buttons { pictures: LIST, stands_for: |wii, _| wii }).unwrap();
        painter.show(Prompts::Gamepad(PadKind::Xbox), InputSettings::default());
        let mut rgba = [0u8; 4].repeat(32 * 32);
        for y in 8..24 {
            for x in 8..24 {
                rgba[(y * 32 + x) * 4..][..4].copy_from_slice(&[200, 200, 200, 128]);
            }
        }
        painter.repaint(1, 32, 32, 1, &mut rgba);
        assert_eq!(rgba[(16 * 32 + 16) * 4..][..4], [200, 200, 200, 128]);
        assert!(rgba.chunks_exact(4).all(|p| p[3] == 0 || p[..3] == [200; 3]), "nothing is written on it");
    }

    #[test]
    fn a_wrong_list_says_where() {
        for (list, why) in [
            ("A 1 1 8 8", "before any texture"),
            ("tex1_64_ab_9", "no size"),
            ("tex1_8x8_ab_9\nX 0 0 4 4", "line 2: no such button"),
            ("tex1_8x8_ab_9\nA 0 0 4", "a left, a top"),
            ("tex1_8x8_ab_9\nA 5 5 4 4", "not on the texture"),
            ("tex1_8x8_ab_9\nA 0 0 4 4 square", "`shape` or `round`"),
            ("tex1_8x8_ab_9\nA 0 0 4 4 itself round", "`shape` or `round`"),
            ("tex1_8x8_ab_9\nA 0 0 4 4\ntex1_8x8_ab_9", "twice"),
            ("tex1_8x8_ab_9", "has no buttons"),
        ] {
            let error = check(list).unwrap_err();
            assert!(error.contains(why), "{error}");
        }
        assert_eq!(check(LIST), Ok(()));
    }
}
