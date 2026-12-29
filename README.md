# recomp-wii

What the native ports of Wii games (static recompilations) have in common, in Rust: the recompiler, which translates a game's PowerPC
code to Rust ahead of time, and what replaces the console around it. A port adds what belongs to its game: the addresses of its
functions, what it does in place of some of them, and the looks and words of its menu.

It comes from [FaceShip](https://github.com/tangerineturtle1/Faceship), tangerineturtle1's recompilation of *Super Mario Galaxy 2*, with
what [lo12-recomp](https://github.com/adriadam10/lo12-recomp) added to play a game built on other libraries. What is taken from where:
[docs/research.md](docs/research.md).

There is no processor emulation, neither an interpreter nor a JIT, and nothing of any game is here.

## What there is

| Crate | What it does |
|---|---|
| `disc`, `dol` | Reads a disc image (ISO, WBFS, CISO, WIA, RVZ) and the executable in it |
| `ppc`, `recomp` | Decodes and analyses the code, RSO modules too, and writes it as Rust |
| `library` | Compiles that on the player's machine into a library, with a Rust compiler it downloads if there is none, and opens it |
| `runtime` | The processor's registers and the memory, for the translated code |
| `hw` | The system: IOS, files, saves, interrupts, threads, Riivolution mods, crash reports |
| `gx`, `render`, `hd` | Reads the graphics commands and draws them with Vulkan; texture packs; the player's buttons in the game's pictures |
| `audio` | The AX and JAudio sound programs, and the output |
| `input`, `settings`, `xr`, `sdl` | Keyboard, mouse, gamepads and real Wii Remotes; the player's settings; VR; SDL 3 |
| `look`, `formats`, `assets`, `j3d` | FaceShip's menu, and readers for the files it is drawn with |
| `game` | What the port says of its game: title, versions, window class |
| `menu` | The launcher and the menu while playing, with [recomp-menu](https://github.com/adriadam10/recomp-menu)'s screens; the settings file, the list of mods and the program's own update |
| `orders` | Test runs: the game goes by its own fields and takes orders from a file or a pipe, with the same result each time. `tools/real.py` plays the same files with a real keyboard or gamepad |
| `perf`, `presence` | Measurements for the overlay; Discord |

Linux and Windows are what is tested. FaceShip's code for macOS and Android is kept, and not compiled here.

## Using it

Take the crates by tag, all with the same one:

```toml
wii-hw = { git = "https://github.com/adriadam10/recomp-wii", tag = "v0.5.0" }
```

1. First thing in `main`, say what the game is: `wii_game::set(Game { … })`.
2. Write the recompiler's configuration (the directives are in `crates/recomp/src/config.rs`), and translate with
   `wii_recomp::generate`.
3. Compile the result with `wii_library::compile::compile`, under a `Stamp` of the configuration and of the source that decides what is
   translated. At each start, `wii_library::open`.
4. Copy [.cargo/config.toml](.cargo/config.toml): the program and the library are compiled for the same processor.
5. If the port wants its game faster, a profile: which functions run, from a few games played with a library made with `Profile::Count`
   and put together by `llvm-profdata merge --sparse`. In the program as an `.xz`, given to the compiler by `Profile::unpack` and to the
   stamp by `Stamp::with`. In lo12-recomp the game's code takes from 4 to 18 % fewer cycles with it, by event; its `tools/train.sh` is the example.
6. The player's first set-up is `wii_library::prepare::run`: the files out of their disc image, and steps 2 and 3, with its progress as
   [RecompLauncher](https://recomplauncher.com) and recomp-menu read it.
7. The launcher and the menu while playing: after `wii_game::set`, `wii_menu::set(Menu { … })` with the port's icon, colours, languages,
   settings of its own and words; then `wii_menu::Launcher` and `wii_menu::pause::install`. Their settings are those of the port's
   `recomplauncher.json`: a test with `wii_menu::unread_options` says whether one is not read. A package of the port carries the notices of
   recomp-menu, Dear ImGui and Nunito, all in `third_party/recomp-menu`. Another menu is given by `wii_render::pause::set_pause_menu`;
   without either, it is FaceShip's.
8. The buttons in the game's pictures, as those of what the player uses (Xbox, PlayStation, Switch or Steam pad, or the keyboard, under
   their bindings): `wii_hw::set_texture_replacements(Some(wii_render::buttons::install(Buttons { … })?))`, with a list of which textures
   show them and where, in the format that `crates/render/src/buttons.rs` explains. The textures come out of the game's files with
   wii-formats' example `textures`, or of the game as it is played with `WII_DUMP_TEXTURES=FOLDER`, only while it draws (`drawing on`
   in a file of orders); [tools/buttons.py](tools/buttons.py) makes the list from them, and wii-render's example `buttons` shows what becomes of each. The setting is `buttons` in `recomplauncher.json`,
   and goes to `InputSettings::prompts` and, as it changes, to `wii_input::show_buttons`.

lo12-recomp is a whole example. What only *Super Mario Galaxy 2* has is behind the feature `galaxy2` of `input`, `look`, `presence` and
`render`, which is off.

**A version that changes `dol`, `ppc`, `recomp`, `runtime` (but for its `clock.rs`) or `library/src/compile.rs` makes every player compile their game again**, some
ten minutes: the port's changelog should say so.

## Building

`git submodule update --init` after cloning, and `cargo test --workspace`, with SDL 3, CMake and a C++20 compiler installed. (Cargo brings the
submodule by itself to a port that takes the crates by tag.)

## Licence

[GPL-3.0-or-later](LICENSE), and so is any port made with it.
