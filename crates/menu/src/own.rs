//! What of the menu is the port's own, given once with [`set`] and used by all of the crate, the C++ part too (`cpp/own.h`).
//! The game's title and the program's name are those of `wii_game`.

use std::ffi::{CString, c_char, c_int};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug)]
pub struct Menu {
    /// The port's repository on GitHub, `owner/name`: its releases are there.
    pub repo: &'static str,
    /// The release it is; a developer's build is none.
    pub version: Option<&'static str>,
    /// The app's icon, the one file its package has too: a square PNG, of 256 pixels or more.
    pub icon: &'static [u8],
    pub colours: Colours,
    /// The drawing behind the launcher: discs round its lower right corner, radius and colour, the first at the back.
    pub backdrop: &'static [(f32, u32)],
    /// Those the game has, the first for a system in any other.
    pub languages: &'static [Language],
    /// The settings that only this port has, all of them on or off, with what they are until the player chooses.
    pub switches: &'static [(&'static str, bool)],
    /// The words beside those every port has (`cpp/words.cpp`): the labels in `recomplauncher.json`, in English, Spanish,
    /// French, German and Italian.
    pub words: &'static [[&'static str; 5]],
}

/// `0xAARRGGBB`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Colours {
    /// The background, from the top left to the bottom right.
    pub ground: [u32; 2],
    /// Cards, and what has the focus.
    pub surface: u32,
    /// The tracks of sliders and switches.
    pub raised: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    pub on_accent: u32,
}

/// A language of the game.
#[derive(Clone, Copy, Debug)]
pub struct Language {
    /// Its value in the settings file, which is never 0: that is the system's.
    pub setting: u8,
    /// The console's number for it.
    pub console: u8,
    /// Its two letters first, and then those of the systems that also get it.
    pub systems: &'static [&'static str],
}

/// Those the menu has words in, in its order (`rmenu::Lang`).
const WORDS_IN: [&str; 5] = ["en", "es", "fr", "de", "it"];

#[repr(C)]
struct RawLanguage {
    setting: *const c_char,
    words: c_int,
}

#[repr(C)]
struct RawMenu {
    id: *const c_char,
    title: *const c_char,
    version: *const c_char,
    releases: *const c_char,
    icon: *const u8,
    icon_size: usize,
    colours: Colours,
    backdrop: *const [u32; 2],
    discs: usize,
    languages: *const RawLanguage,
    language_count: usize,
    words: *const [*const c_char; 5],
    word_count: usize,
}

unsafe extern "C" {
    fn wii_menu_set(own: *const RawMenu);
}

static MENU: OnceLock<Menu> = OnceLock::new();

/// A string that stays for as long as the program runs.
fn kept(text: &str) -> *const c_char {
    CString::new(text).expect("the menu's own words have no zero byte").into_raw()
}

/// Says what is the port's own, after `wii_game::set` and before anything else of this crate. The first one said stays.
pub fn set(menu: Menu) {
    MENU.get_or_init(|| {
        let game = wii_game::get();
        let backdrop: Vec<[u32; 2]> = menu.backdrop.iter().map(|(radius, colour)| [radius.to_bits(), *colour]).collect();
        let words_of = |language: &Language| WORDS_IN.iter().position(|one| language.systems.first() == Some(one)).map_or(-1, |at| at as c_int);
        let languages: Vec<RawLanguage> =
            menu.languages.iter().map(|one| RawLanguage { setting: kept(&one.setting.to_string()), words: words_of(one) }).collect();
        let words: Vec<[*const c_char; 5]> = menu.words.iter().map(|phrase| phrase.map(kept)).collect();
        let (backdrop, languages, words) = (backdrop.leak(), languages.leak(), words.leak());
        let own = RawMenu {
            id: kept(game.program),
            title: kept(game.title),
            version: kept(menu.version.unwrap_or("(dev)")),
            releases: kept(&format!("https://github.com/{}/releases/latest", menu.repo)),
            icon: menu.icon.as_ptr(),
            icon_size: menu.icon.len(),
            colours: menu.colours,
            backdrop: backdrop.as_ptr(),
            discs: backdrop.len(),
            languages: languages.as_ptr(),
            language_count: languages.len(),
            words: words.as_ptr(),
            word_count: words.len(),
        };
        // SAFETY: it copies `own`, as `cpp/own.h` declares it, and what that points at stays.
        unsafe { wii_menu_set(&own) };
        menu
    });
}

pub(crate) fn get() -> &'static Menu {
    MENU.get().expect("wii_menu::set comes before the rest of the menu")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A port's, for the tests of the crate.
    pub fn sample() {
        set(Menu {
            repo: "somebody/a-port",
            version: None,
            icon: &[],
            colours: Colours { ground: [0xFF101216, 0xFF1C2028], surface: 0xFF252A34, raised: 0xFF3A4150, text: 0xFFF2F4F8, muted: 0xFFA9B0BD, accent: 0xFF5CB8FF, on_accent: 0xFF10151C },
            backdrop: &[(620.0, 0xFF1C5A38)],
            languages: &[
                Language { setting: 1, console: 1, systems: &["en"] },
                Language { setting: 3, console: 3, systems: &["fr"] },
                Language { setting: 4, console: 4, systems: &["es", "ca", "gl", "eu"] },
                Language { setting: 7, console: 0, systems: &["ja"] },
            ],
            switches: &[("faster", true)],
            words: &[["Faster", "Más rápido", "Plus vite", "Schneller", "Più veloce"]],
        });
    }
}
