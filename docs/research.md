# Sources

| Project | Licence | Commit | What is taken |
|---|---|---|---|
| [FaceShip](https://github.com/tangerineturtle1/Faceship) | GPL-3.0 | `3aef365` (21/12/2026) | The base of everything here: every crate but `game` and `library`, `tools/shaders`, and the cargo configuration |
| [lo12-recomp](https://github.com/adriadam10/lo12-recomp) | GPL-3.0-or-later | `9c677af` (27/12/2026) | What it added to that base: RSO modules, AX sound, the locked cache, KPAD, the code as a library made on the player's machine (`crates/library`), and, from `c9028bd` (29/12/2026), its menu and first set-up (`crates/menu`, `crates/library/src/prepare.rs`) |
| [wiikit](https://github.com/vs-sr-dev/wiikit) | MIT ([notice](licences/wiikit.txt)) | `a60fb59` (12/11/2026) | Ported to Rust: RSO modules (`crates/recomp/src/module.rs`, `crates/runtime/src/module.rs`) and the AX sound program (`crates/audio/src/ax.rs`) |
| [Dolphin](https://github.com/dolphin-emu/dolphin) | GPL-2.0-or-later | free DSP ROM v0.4 | `crates/audio/src/ax_coefficients.bin`, the resampler's filter table |
| [recomp-update](https://github.com/adriadam10/recomp-update) | MIT | `v0.1.0` | A dependency: the download of the Rust compiler, and the update of the port's own program |
| [recomp-menu](https://github.com/adriadam10/recomp-menu) | MIT | submodule | The screens of `crates/menu` (`third_party/recomp-menu`), with Dear ImGui (MIT) and Nunito (OFL-1.1), whose letters the buttons of `crates/look/src/prompts/drawn.rs` have too: their notices go in a port's package |
