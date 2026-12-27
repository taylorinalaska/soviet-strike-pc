# Soviet Strike PC port: progress

## Goal
Complete Rust rewrite of the PS1 game (SLUS-00061). Original behaviour and resolution first. After that:
modern resolutions, settings, PC features. Later: mods and a GECK-like editor, so keep formats clean and documented.

## Method
1. `crates/psx`: small PS1 machine with a high-level BIOS (no BIOS file needed). It runs the original code and is the reference.
2. Replace original functions with native Rust one by one. Compare each against the original from the same state.
3. When no original code runs any more, drop the machine from the shipped game.

## Facts
- Disc: `rom/`. Extract: `python -I tools/extract_disc.py "rom/Soviet Strike (Track 1).bin" extracted`
- EXE: base 0x80010000, entry 0x8005b62c, main 0x800201b8, gp 0x8007dee0, BSS 0x8007e1f0..0x80097f44
- Overlays GAMECD.OVL (gameplay) and FENDCD.OVL (front end) both load at 0x80097f44. Heap starts after them (0x800a65f0).
- main: loop { load fend, FUN_800a18d8; load game, FUN_80013520 }
- Game code: 0x80010000..0x8005b5fc plus overlays. PsyQ SDK library code: 0x8005b5fc and up (names in decomp/symbols_psyq.tsv).
- Decompiler output: `decomp/{game,fend}/all.c`, `all.s`, `functions.tsv` (tools/ghidra/DumpAll.java)
- Rust: D:/AgentTools/rust (set RUSTUP_HOME=.../rustup and CARGO_HOME=.../cargo)

- PSX video timing used by the reference machine: 59.8 frames per second. The game's own frame rate varies with load.

## How to work
- Build: `. tools/env.sh; cargo build --release` (bash)
- Play the current state: `target/release/play.exe .` (`--state states/m1_fly.st` starts in mission 1, `--native` uses native code)
- Headless: `target/release/run.exe . <last frame> <screenshot every> <out dir> "<frame>:<hex buttons>,..."`
  with env `LOAD=`, `SAVE=`, `TRACE=1`, `CDLOG=1`, `NATIVE=check|use` (check = compare every call with the original)
- Button bits: 0 select, 3 start, 4 up, 5 right, 6 down, 7 left, 8 L2, 9 R2, 10 L1, 11 R1, 12 triangle, 13 circle, 14 cross, 15 square
- States in `states/`: title.st (frame 2850), m1_start.st (4250, on the pad), m1_fly.st (6000, flying). Remake them if a machine struct changes.
- Read original code: `python -I tools/fn.py game|fend <address>...` (names from docs/symbols.tsv and decomp/symbols_psyq.tsv)
- Pick what to port next: `python -I tools/coverage.py game shots/tg/trace.tsv`. Count what is done: `python -I tools/progress.py`
- Format tests: `cargo test --release -p strike -- --include-ignored`

## Porting a function
1. Write it in `crates/strike` as plain Rust on real types, with the original address in its doc comment.
2. Add an adapter and table line in `crates/verify/src/lib.rs`, and a name in docs/symbols.tsv.
3. Run with `NATIVE=check`. It counts as done only with calls > 0 and bad = 0. "skipped" means it touched hardware and was not compared.

## Status
- [x] Disc extraction, overlay addresses, full decompile, SDK function names
- [x] Reference machine: intro, menus and mission 1 run and are playable. Missions 2 to 5, saving, and the ending are not tested.
- [x] Save states (exact replay), comparison harness, playable window
- [~] File formats: containers read for all 88 tagged and .RES files (crates/strike/src/data.rs, docs/FORMATS.md). Contents mostly not decoded.
- [~] Native rewrite: run tools/progress.py
- [ ] Verification over all missions
- [ ] Game runs without the reference machine
- [ ] PC features: resolutions, widescreen, settings, key binding
- [ ] Later: mods, editor

## Known gaps in the reference machine
- Sound interpolation table is computed, not the hardware's exact one. Timing is approximate, not cycle exact.
- BIOS StopPAD/StopCARD re-enabling interrupts is inferred from the game needing it.

## Next
Port by module, most-called first: text drawing (800515e4, 80050c38), polygon setup (800155c8, 80015d6c, 80016198),
terrain drawing (8009b7b0, 8003239c), object lists and method tables (800466a4, 80033620, 8003b88c).
