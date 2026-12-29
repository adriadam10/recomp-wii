//! Button art of its own, for a game whose buttons are not known: pale buttons with a dark edge and Nunito's letters
//! (SIL Open Font License, in recomp-menu). And what is done to a game's texture to put them on it.

use super::{Art, Bitmap, Blank, Bounds, Cell, LIT, Letters, Wii, luma, rounded_box, segment};
use ab_glyph::{Font, FontRef, ScaleFont};
use std::collections::HashMap;
use std::sync::Mutex;
use wii_formats::brfnt::{BitmapFont, Glyph, Sheet};

/// How many times the size of a picture font's they are drawn.
const SCALE: u32 = 4;
/// Their edge and their letters.
const EDGE: [u8; 3] = [46, 50, 60];
const FACE: [f32; 3] = [244.0, 246.0, 250.0];

type Point = (f32, f32);

fn px(at_scale_one: f32) -> f32 {
    at_scale_one * SCALE as f32
}

fn disc(center: Point, radius: f32) -> impl Fn(Point) -> f32 {
    move |p| (p.0 - px(center.0)).hypot(p.1 - px(center.1)) - px(radius)
}

fn slab(center: Point, half: Point, radius: f32) -> impl Fn(Point) -> f32 {
    move |p| rounded_box(p, (px(center.0), px(center.1)), (px(half.0), px(half.1)), px(radius))
}

/// A shape's picture, lit from above.
fn lit(size: Point, shape: impl Fn(Point) -> f32) -> Bitmap {
    let mut out = Bitmap::new(px(size.0) as u32, px(size.1) as u32);
    out.fill([255; 3], &shape);
    let (row, height) = ((out.width * 4) as usize, out.height as f32);
    for (y, texels) in out.rgba.chunks_exact_mut(row).enumerate() {
        let light = 1.0 - 0.2 * (y as f32 / height).powi(2);
        for texel in texels.chunks_exact_mut(4) {
            (0..3).for_each(|c| texel[c] = (FACE[c] * light) as u8);
        }
    }
    out.stroke(EDGE, px(2.0), &shape);
    out
}

/// A button with no letter: where its middle is, and how tall a capital on it.
fn blank(art: Bitmap, middle: f32, cap: f32) -> Blank {
    Blank { center: (art.width as f32 * 0.5, px(middle)), cap: px(cap), art }
}

impl Art {
    /// Art of its own, four times the size of a picture font's. It has no picture of the Wii's buttons themselves.
    pub fn drawn() -> Art {
        let round = blank(lit((30.0, 30.0), disc((15.0, 15.0), 13.5)), 15.0, 15.0);
        let key = blank(lit((30.0, 28.0), slab((15.0, 14.0), (13.5, 12.5), 5.0)), 14.0, 14.0);
        // Rounder above, as a trigger is seen from the front.
        let (above, below) = (slab((15.0, 14.0), (12.5, 12.5), 11.0), slab((15.0, 19.0), (12.5, 7.5), 3.5));
        let trigger = blank(lit((30.0, 28.0), |p| above(p).min(below(p))), 15.0, 14.0);
        let (across, down) = (slab((15.0, 15.0), (13.0, 4.8), 2.0), slab((15.0, 15.0), (4.8, 13.0), 2.0));
        let dpad = lit((30.0, 30.0), |p| across(p).min(down(p)));
        let arm = |y: f32| {
            let mut out = dpad.clone();
            out.fill(LIT, slab((15.0, y), (3.4, 4.0), 1.4));
            out
        };
        // The cap over the stem and the base it comes out of.
        let (stem, base) = (slab((15.0, 21.0), (3.6, 6.0), 1.0), slab((15.0, 26.5), (9.0, 2.8), 2.6));
        let mut stick = lit((30.0, 30.5), |p| stem(p).min(base(p)));
        stick.lay(&lit((30.0, 30.5), disc((15.0, 11.0), 9.5)), 0, 0);
        let cells = [(Wii::DpadUp, arm(7.0)), (Wii::DpadDown, arm(23.0)), (Wii::Dpad, dpad), (Wii::Stick, stick)];
        Art {
            scale: SCALE,
            cell: (36 * SCALE, 35 * SCALE),
            cells: cells.into_iter().map(|(wii, picture)| (wii, Cell { glyph_width: picture.width, picture })).collect(),
            round,
            key,
            trigger,
            letters: Letters::new(&nunito(), false),
            ink: EDGE,
            made: Mutex::new(HashMap::new()),
        }
    }
}

/// The arrows of the keys, which Nunito does not have: each a quarter turn from the one before.
const ARROWS: [char; 4] = ['\u{2191}', '\u{2192}', '\u{2193}', '\u{2190}'];

fn arrow(side: u32) -> Bitmap {
    let mut out = Bitmap::new(side, side);
    let (s, thick) = (side as f32, side as f32 * 0.2);
    let (top, foot) = ((s * 0.5, s * 0.14), (s * 0.5, s * 0.86));
    out.stroke([255; 3], thick, |p| segment(p, top, foot).min(segment(p, top, (s * 0.2, s * 0.44))).min(segment(p, top, (s * 0.8, s * 0.44))));
    out
}

/// What is printed on the keys with a long name, for where it cannot be read: nor has Nunito these.
const MARKS: [(char, fn(f32, Point) -> f32); 3] = [(super::SPACE, space), (super::SHIFT, shift), (super::TAB, tab)];

/// How far `p` is from lines through all of `points`, which are of 1 a side.
fn along(side: f32, p: Point, points: &[Point]) -> f32 {
    let at = |(x, y): Point| (x * side, y * side);
    points.windows(2).map(|ends| segment(p, at(ends[0]), at(ends[1]))).fold(f32::MAX, f32::min)
}

fn space(side: f32, p: Point) -> f32 {
    along(side, p, &[(0.08, 0.45), (0.08, 0.78), (0.92, 0.78), (0.92, 0.45)])
}

fn shift(side: f32, p: Point) -> f32 {
    along(side, p, &[(0.5, 0.08), (0.1, 0.5), (0.31, 0.5), (0.31, 0.92), (0.69, 0.92), (0.69, 0.5), (0.9, 0.5), (0.5, 0.08)])
}

fn tab(side: f32, p: Point) -> f32 {
    let arrow = along(side, p, &[(0.08, 0.5), (0.74, 0.5)]).min(along(side, p, &[(0.48, 0.24), (0.74, 0.5), (0.48, 0.76)]));
    arrow.min(along(side, p, &[(0.92, 0.2), (0.92, 0.8)]))
}

fn mark(side: u32, shape: fn(f32, Point) -> f32) -> Bitmap {
    let mut out = Bitmap::new(side, side);
    out.stroke([255; 3], side as f32 * 0.15, |p| shape(side as f32, p));
    out
}

/// The letters, as a font of the game's would be: every character a key or a button is named with.
fn nunito() -> BitmapFont {
    const FONT: &[u8] = include_bytes!("../../../../third_party/recomp-menu/fonts/Nunito-ExtraBold.ttf");
    const SIZE: f32 = 88.0;
    const CELL: u32 = 104;
    const COLUMNS: u32 = 16;
    let font = FontRef::try_from_slice(FONT).expect("the font is one");
    let font = font.as_scaled(SIZE);
    let chars: Vec<char> = (' '..='~').filter(|&c| font.glyph_id(c).0 != 0).chain(ARROWS).chain(MARKS.map(|(c, _)| c)).collect();
    let mut sheet = Bitmap::new(COLUMNS * CELL, (chars.len() as u32).div_ceil(COLUMNS) * CELL);
    let mut glyphs = HashMap::new();
    for (c, i) in chars.into_iter().zip(0..) {
        let (x, y) = (i % COLUMNS * CELL, i / COLUMNS * CELL);
        let turned = ARROWS.iter().position(|arrow| *arrow == c);
        let marked = MARKS.iter().find(|(mark, _)| *mark == c);
        if turned.is_some() || marked.is_some() {
            // As tall as a capital, and where one stands.
            let bounds = font.outline_glyph(font.glyph_id('H').with_scale_and_position(SIZE, ab_glyph::point(2.0, font.ascent()))).expect("an H").px_bounds();
            let side = bounds.height() as u32;
            let picture = marked.map_or_else(|| arrow(side).turned(turned.unwrap_or(0) as u32), |(_, shape)| mark(side, *shape));
            sheet.lay(&picture, x as i32 + 2, (y as f32 + bounds.min.y) as i32);
            glyphs.insert(c, Glyph { sheet: 0, x, y, left: 0, width: CELL, advance: bounds.height() as i32 + 4 });
            continue;
        }
        let id = font.glyph_id(c);
        glyphs.insert(c, Glyph { sheet: 0, x, y, left: 0, width: CELL, advance: font.h_advance(id).round() as i32 });
        let Some(outline) = font.outline_glyph(id.with_scale_and_position(SIZE, ab_glyph::point(2.0, font.ascent()))) else { continue };
        let from = outline.px_bounds().min;
        outline.draw(|dx, dy, coverage| {
            let (to_x, to_y) = (from.x + dx as f32, from.y + dy as f32);
            let inside = 0.0..CELL as f32;
            if inside.contains(&to_x) && inside.contains(&to_y) {
                sheet.set(x + to_x as u32, y + to_y as u32, [255, 255, 255, (coverage.min(1.0) * 255.0) as u8]);
            }
        });
    }
    BitmapFont {
        name: "Nunito".into(),
        cell_height: CELL,
        cell_width: CELL,
        baseline: font.ascent() as i32,
        line_feed: CELL as i32,
        height: CELL,
        sheets: vec![Sheet { width: sheet.width, height: sheet.height, rgba: sheet.rgba, hd: None }],
        glyphs,
        fallback: None,
    }
}

impl Bitmap {
    /// What shows of it: a band along its edge in one colour, and the rest in another.
    pub fn silhouette(&self, edge: [u8; 4], inside: [u8; 4]) -> Bitmap {
        let mut out = self.clone();
        let band = (self.width.min(self.height) as i32 / 10).max(1);
        let slant = (band * 7 / 10).max(1);
        let ways = [(band, 0), (-band, 0), (0, band), (0, -band), (slant, slant), (slant, -slant), (-slant, slant), (-slant, -slant)];
        let solid = |x: i32, y: i32| (0..self.width as i32).contains(&x) && (0..self.height as i32).contains(&y) && self.at(x as u32, y as u32)[3] > 127;
        for y in 0..self.height {
            for x in 0..self.width {
                let within = ways.iter().all(|(dx, dy)| solid(x as i32 + dx, y as i32 + dy));
                let [r, g, b, a] = if within { inside } else { edge };
                out.set(x, y, [r, g, b, (u32::from(self.at(x, y)[3]) * u32::from(a) / 255) as u8]);
            }
        }
        out
    }

    /// Only its brightness is left of it.
    pub fn without_colours(&mut self) {
        for texel in self.rgba.chunks_exact_mut(4) {
            let brightness = luma([texel[0], texel[1], texel[2], texel[3]]).round() as u8;
            texel[..3].fill(brightness);
        }
    }

    /// What can be seen in `place`.
    fn shown(&self, place: Bounds) -> impl Iterator<Item = [u8; 4]> {
        let all = (place.y0..place.y1).flat_map(move |y| (place.x0..place.x1).map(move |x| (x, y)));
        all.map(|(x, y)| self.at(x, y)).filter(|p| p[3] > 32)
    }

    /// Whether nothing can be seen in `place`.
    pub fn is_clear(&self, place: Bounds) -> bool {
        self.shown(place).next().is_none()
    }

    /// The colour of all that shows in `place`, if it is of one.
    pub fn only_colour(&self, place: Bounds) -> Option<[u8; 4]> {
        let mut shown = self.shown(place);
        let first = shown.next()?;
        shown.try_fold(first, |solid, p| (0..3).all(|c| p[c].abs_diff(first[c]) < 24).then_some(if p[3] > solid[3] { p } else { solid }))
    }

    /// The most solid texel in `place`, of those the brightest, and the one in the middle of it.
    pub fn solid_and_middle(&self, place: Bounds) -> [[u8; 4]; 2] {
        let all = (place.y0..place.y1).flat_map(|y| (place.x0..place.x1).map(move |x| (x, y)));
        let solid = all.map(|(x, y)| self.at(x, y)).max_by_key(|p| (p[3], luma(*p) as u8)).unwrap_or_default();
        [solid, self.at((place.x0 + place.x1) / 2, (place.y0 + place.y1) / 2)]
    }

    /// Takes away what is in `place`. If most of its border is see-through, so is all of it then; if not, each row goes from the
    /// texel at its left end to the one at its right.
    pub fn clear(&mut self, place: Bounds) {
        let border: Vec<u8> = (place.x0..place.x1)
            .flat_map(|x| [(x, place.y0), (x, place.y1 - 1)])
            .chain((place.y0..place.y1).flat_map(|y| [(place.x0, y), (place.x1 - 1, y)]))
            .map(|(x, y)| self.at(x, y)[3])
            .collect();
        let open = border.iter().filter(|alpha| **alpha < 32).count() * 2 > border.len();
        for y in place.y0..place.y1 {
            if open {
                (place.x0..place.x1).for_each(|x| self.set(x, y, [0; 4]));
                continue;
            }
            let (mut a, mut b) = (self.at(place.x0, y), self.at(place.x1 - 1, y));
            // (What cannot be seen has no colour to give.)
            match (a[3], b[3]) {
                (0, _) => a = [b[0], b[1], b[2], 0],
                (_, 0) => b = [a[0], a[1], a[2], 0],
                _ => {}
            }
            for x in place.x0..place.x1 {
                let t = (x - place.x0) as f32 / (place.width() - 1).max(1) as f32;
                self.set(x, y, std::array::from_fn(|c| (f32::from(a[c]) + (f32::from(b[c]) - f32::from(a[c])) * t).round() as u8));
            }
        }
    }
}

impl Bitmap {
    /// As [`Bitmap::clear`], only in the ellipse that fits in `place`, for what is on a disc: each row is then all of the colour it has
    /// at one end, the more usual of the two, as something of the picture's may reach over the other.
    pub fn clear_round(&mut self, place: Bounds) {
        let (rx, ry) = (place.width() as f32 / 2.0, place.height() as f32 / 2.0);
        let rows: Vec<(u32, u32, u32)> = (place.y0..place.y1)
            .map(|y| {
                let half = rx * (1.0 - (((y - place.y0) as f32 + 0.5 - ry) / ry).powi(2)).max(0.0).sqrt();
                (y, place.x0 + (rx - half) as u32, (place.x0 + (rx + half) as u32).clamp(place.x0 + 1, place.x1) - 1)
            })
            .filter(|(_, left, right)| left <= right)
            .collect();
        let ends: Vec<[u8; 4]> = rows.iter().flat_map(|&(y, left, right)| [self.at(left, y), self.at(right, y)]).collect();
        let usual: [u8; 4] = std::array::from_fn(|c| {
            let mut all: Vec<u8> = ends.iter().map(|p| p[c]).collect();
            all.sort_unstable();
            all.get(all.len() / 2).copied().unwrap_or_default()
        });
        let off = |p: &[u8; 4]| (0..4).map(|c| u32::from(p[c].abs_diff(usual[c]))).sum::<u32>();
        for (&(y, left, right), ends) in rows.iter().zip(ends.chunks_exact(2)) {
            let colour = if off(&ends[0]) <= off(&ends[1]) { ends[0] } else { ends[1] };
            (left..=right).for_each(|x| self.set(x, y, colour));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Symbol, key_label};
    use super::*;
    use wii_settings::{Action, GamepadBind, InputBind, InputSettings, Key, PadButton, PadKind};

    #[test]
    fn every_button_and_key_has_a_picture_with_its_name_on_it() {
        let art = Art::drawn();
        let bare = |blank: &Blank| blank.art.clone();
        for kind in [PadKind::Xbox, PadKind::PlayStation, PadKind::Switch, PadKind::Steam] {
            for &button in PadButton::ALL.iter() {
                let picture = art.symbol(Symbol::Pad(kind, GamepadBind::Button(button)));
                assert!(picture.bounds().is_some_and(|b| b.width() > 40 && b.height() > 40), "{kind:?} {button:?}");
                assert!(![bare(&art.round), bare(&art.key), bare(&art.trigger)].contains(&picture), "nothing on {kind:?}'s {button:?}");
            }
        }
        for key in [Key::KeyA, Key::Space, Key::ShiftLeft, Key::Enter, Key::ArrowUp, Key::Digit1] {
            let picture = art.symbol(Symbol::Input(InputBind::Key(key)));
            assert!(picture.width <= art.cell().0 && picture != art.key.art, "{:?}", key_label(key));
        }
        for key in [Key::Space, Key::ShiftLeft, Key::Tab] {
            let whole = Bounds { x0: 0, y0: 0, x1: 80, y1: 80 };
            let [named, marked] = [false, true].map(|little| art.picture_sized(Symbol::Input(InputBind::Key(key)), 80, 80, whole, little));
            assert_ne!(named, marked, "{key:?}");
            assert_ne!(marked, art.picture_sized(Symbol::Input(InputBind::Key(Key::ArrowUp)), 80, 80, whole, true), "{key:?}");
        }
        let input = InputSettings::default();
        for wii in Wii::ALL {
            for prompts in [wii_settings::Prompts::KeyboardMouse, wii_settings::Prompts::Gamepad(PadKind::Xbox)] {
                assert!(super::super::symbol(wii, prompts, &input).is_some_and(|symbol| art.symbol(symbol).bounds().is_some()), "{wii:?}");
            }
        }
        assert!(input.gamepad.shown(Action::A).is_some());
    }

    #[test]
    fn a_cleared_place_goes_from_one_side_to_the_other() {
        let mut row = Bitmap { width: 5, height: 1, rgba: [[0, 0, 0, 255], [9, 9, 9, 255], [9, 9, 9, 9], [9, 9, 9, 255], [100, 200, 40, 255]].concat() };
        row.clear(Bounds { x0: 0, y0: 0, x1: 5, y1: 1 });
        assert_eq!(row.rgba[8..12], [50, 100, 20, 255]);
        let mut row = Bitmap { width: 3, height: 1, rgba: [[0; 4], [9, 9, 9, 255], [100, 200, 40, 200]].concat() };
        row.clear(Bounds { x0: 0, y0: 0, x1: 3, y1: 1 });
        assert_eq!(row.rgba[..8], [100, 200, 40, 0, 100, 200, 40, 100]);
        // A button that touches one side of its box leaves nothing there.
        let mut alone = Bitmap::new(5, 5);
        (0..5).for_each(|x| alone.set(x, 2, [50, 50, 50, 255]));
        alone.clear(Bounds { x0: 0, y0: 0, x1: 5, y1: 5 });
        assert_eq!(alone, Bitmap::new(5, 5));
    }

    #[test]
    fn what_reaches_over_a_disc_is_not_spread_on_it() {
        let (disc, corner, over) = ([250, 160, 0, 255], [0, 0, 90, 255], [20, 60, 250, 255]);
        let mut picture = Bitmap { width: 16, height: 16, rgba: disc.repeat(16 * 16) };
        picture.set(0, 0, corner);
        (0..4).for_each(|x| picture.set(x, 8, over));
        (6..10).for_each(|x| picture.set(x, 8, [255; 4]));
        picture.clear_round(Bounds { x0: 0, y0: 0, x1: 16, y1: 16 });
        assert_eq!((picture.at(0, 0), picture.at(8, 8), picture.at(2, 8)), (corner, disc, disc));
    }
}
