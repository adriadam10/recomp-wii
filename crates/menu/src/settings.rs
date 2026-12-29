//! The settings file: `key=value` lines, written by the launcher and read when the game starts.

use crate::own;
use std::path::Path;
use wii_settings::PromptStyle;

/// What the setting `buttons` can be, by its number: whose buttons the game shows.
const BUTTONS: [PromptStyle; 7] = [
    PromptStyle::Auto,
    PromptStyle::Xbox,
    PromptStyle::PlayStation,
    PromptStyle::Switch,
    PromptStyle::Keyboard,
    PromptStyle::Wii,
    PromptStyle::Steam,
];

/// The player's settings. A key that is missing or has another value than those of
/// `recomplauncher.json` takes its default: the picture as the console gives it.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// The game's language, by its [`crate::Language::setting`]; 0: the system's.
    pub language: u8,
    pub fullscreen: bool,
    /// The height the game is drawn at (480: the console's).
    pub lines: u32,
    /// Samples a pixel, 1 to 8.
    pub msaa: u32,
    /// Anisotropic filtering, 1 to 16.
    pub anisotropy: u32,
    pub vsync: bool,
    /// Draw pictures between the game's own.
    pub smooth: bool,
    /// The sound's, 0 to 100.
    pub volume: u32,
    /// Whose buttons the game shows, for a port that has them painted (`wii_render::buttons`).
    pub buttons: PromptStyle,
    /// Look for a newer version of the program at each start.
    pub check_updates: bool,
    /// The port's own ([`crate::Menu::switches`]).
    pub switches: Vec<(&'static str, bool)>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: 0,
            fullscreen: false,
            lines: 480,
            msaa: 1,
            anisotropy: 1,
            vsync: true,
            smooth: false,
            volume: 100,
            buttons: PromptStyle::Auto,
            check_updates: true,
            switches: own::get().switches.to_vec(),
        }
    }
}

impl Settings {
    /// Reads the file; one that is not there gives the defaults.
    pub fn read(path: &Path) -> std::io::Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => Ok(Self::parse(&text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    /// Writes one key in the file and leaves its other lines as they are: whole beside it, then in its place.
    pub fn write(path: &Path, key: &str, value: u32) -> std::io::Result<()> {
        let text = match std::fs::read_to_string(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            read => read?,
        };
        let is_key = |line: &str| line.split_once('=').is_some_and(|(k, _)| k.trim() == key);
        let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
        let line = format!("{key}={value}");
        match text.lines().position(is_key) {
            Some(at) => lines[at] = line,
            None => lines.push(line),
        }
        let beside = path.with_extension("new");
        std::fs::write(&beside, lines.join("\n") + "\n")?;
        std::fs::rename(&beside, path)
    }

    /// The console's number for the language the game is to be in; `system` is the system's, as `LANG` gives it.
    pub fn console_language(&self, system: &str) -> u8 {
        let languages = own::get().languages;
        let found = match (self.language, system.get(..2)) {
            (0, system) => languages.iter().find(|one| system.is_some_and(|system| one.systems.contains(&system))),
            (chosen, _) => languages.iter().find(|one| one.setting == chosen),
        };
        found.or(languages.first()).map_or(1, |one| one.console)
    }

    /// What `language` is for the console's number `console`; 0 if the game does not have it.
    pub fn language_of(console: u8) -> u8 {
        own::get().languages.iter().find(|one| one.console == console).map_or(0, |one| one.setting)
    }

    /// Whether the port's own setting `key` is on.
    pub fn is_on(&self, key: &str) -> bool {
        self.switches.iter().any(|&(one, on)| one == key && on)
    }

    pub fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            settings.take(key.trim(), value.trim());
        }
        settings
    }

    /// Whether `value` is one that `key` can have, which it then has.
    fn take(&mut self, key: &str, value: &str) -> bool {
        let Ok(number) = value.parse::<u32>() else { return false };
        match (key, number) {
            ("language", _) if number == 0 || own::get().languages.iter().any(|one| u32::from(one.setting) == number) => self.language = number as u8,
            ("fullscreen", 0 | 1) => self.fullscreen = number == 1,
            ("lines", 480 | 720 | 1080 | 1440 | 2160) => self.lines = number,
            ("msaa", 1 | 2 | 4 | 8) => self.msaa = number,
            ("anisotropy", 1 | 2 | 4 | 8 | 16) => self.anisotropy = number,
            ("vsync", 0 | 1) => self.vsync = number == 1,
            ("smooth", 0 | 1) => self.smooth = number == 1,
            ("check_updates", 0 | 1) => self.check_updates = number == 1,
            ("volume", 0..=100) => self.volume = number,
            ("buttons", _) if (number as usize) < BUTTONS.len() => self.buttons = BUTTONS[number as usize],
            (_, 0 | 1) => match self.switches.iter_mut().find(|one| one.0 == key) {
                Some(switch) => switch.1 = number == 1,
                None => return false,
            },
            _ => return false,
        }
        true
    }
}

/// The options of the text of a `recomplauncher.json`, one a line as `"set": { "key": "value" }`, that [`Settings`] would not take:
/// for a port's test, as the player who chooses one would see nothing change. An error if there are none at all.
pub fn unread_options(manifest: &str) -> Result<Vec<String>, String> {
    let options: Vec<(&str, &str)> = manifest
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_once("\"set\": { \"")?.1.split('"');
            Some((parts.next()?, parts.nth(1)?))
        })
        .collect();
    if options.is_empty() {
        return Err("no option in it".into());
    }
    let mut settings = Settings::default();
    Ok(options.into_iter().filter(|(key, value)| !settings.take(key, value)).map(|(key, value)| format!("{key}={value}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::own::tests::sample;

    #[test]
    fn what_the_file_does_not_say_is_as_on_the_console() {
        sample();
        assert_eq!(Settings::parse(""), Settings::default());
        assert_eq!(Settings::parse("lines=481\nmsaa=x\nother=1\nlanguage=2\nfaster=2\nbuttons=7\n# a note"), Settings::default());
    }

    #[test]
    fn the_players_choices_are_read() {
        sample();
        let read = Settings::parse("language=3\nfullscreen=1\nlines = 1080\nmsaa=4\nanisotropy=16\nvsync=0\nsmooth=1\nvolume=70\nbuttons=2\ncheck_updates=0\nfaster=0\n");
        let chosen = Settings {
            language: 3,
            fullscreen: true,
            lines: 1080,
            msaa: 4,
            anisotropy: 16,
            vsync: false,
            smooth: true,
            volume: 70,
            buttons: PromptStyle::PlayStation,
            check_updates: false,
            switches: vec![("faster", false)],
        };
        assert_eq!(read, chosen);
        assert_eq!((read.is_on("faster"), Settings::default().is_on("faster"), read.is_on("other")), (false, true, false));
    }

    #[test]
    fn one_key_is_written_and_the_rest_stays() {
        let file = std::env::temp_dir().join(format!("wii-menu-settings-{}.ini", std::process::id()));
        std::fs::write(&file, "# a note\r\nlanguage = 4\nlines=1080\n").unwrap();
        Settings::write(&file, "language", 1).unwrap();
        Settings::write(&file, "volume", 70).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(text, "# a note\nlanguage=1\nlines=1080\nvolume=70\n");
    }

    #[test]
    fn the_language_is_the_systems_until_one_is_chosen() {
        sample();
        let system = Settings::default();
        assert_eq!(["es_ES.UTF-8", "ca_ES.UTF-8", "fr_CA", "ja_JP", "de_DE", "C", ""].map(|lang| system.console_language(lang)), [4, 4, 3, 0, 1, 1, 1]);
        for console in [0, 1, 3, 4] {
            assert_eq!(Settings { language: Settings::language_of(console), ..Settings::default() }.console_language("es_ES.UTF-8"), console);
        }
        assert_eq!(Settings::language_of(2), 0);
    }

    #[test]
    fn an_option_no_setting_takes_is_told() {
        sample();
        assert_eq!(unread_options(include_str!("../tests/recomplauncher.json")), Ok(vec![]));
        assert_eq!(unread_options("{ \"set\": { \"lines\": \"481\" } },\n{ \"set\": { \"faster\": \"1\" } }"), Ok(vec!["lines=481".to_string()]));
        assert!(unread_options("{}").is_err());
    }
}
