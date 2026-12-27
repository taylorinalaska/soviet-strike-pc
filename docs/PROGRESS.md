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
1. Write it in `crates/strike` as plain Rust, with the original address in its doc comment.
2. Add a table line in `crates/verify/src/lib.rs` (address, module::function(argument numbers), is the result checked) and a name in docs/symbols.tsv.
3. Run `bash tools/check.sh` (about a minute and a half). It plays ten stretches (start, flying, fighting, crash, last life, crate pickup,
   people pickup and landing, two raids, title) and compares every call. Done means compared and never different; it writes docs/checked.txt.
4. A match only covers paths that ran. For rare events add a stretch with `POKE=` (see the top of crates/verify/src/bin/run.rs):
   it can change memory or move the helicopter to an object. `WHERE=1` lists objects; only ones with flag 0x1000000 at +0x14 are active.
5. Also play it with `NATIVE=use` and compare pictures.

Functions that reach the graphics library are compared with the library replaced by a recorder (`LIBRARY` and `imitate` in
crates/verify/src/lib.rs): the order of calls, their arguments, and the full contents of every drawing list and uploaded
picture must match. Add functions there when something is still "skipped" or never compared.

What the comparison ignores: dead stack, bytes the original leaves unset (found by rerunning it with junk in new stack frames),
the harness's return address, and the unused word after a message table's end mark.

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
- `python -I tools/coverage.py game shots/tg/trace.tsv` lists what ran and is not ported. Native in the mission game: ground,
  visible objects, object updates, camera, map streaming decisions, displays, effect sequences, timers and areas, tension
  level, and the entry point of sound commands. Biggest parts left: mission actions (8002af3c and what it calls), weapons
  (8004c154, 8004a930, 80024348), people and vehicle logic, the sound update (80024bf4, 8002534c, 80026b5c, 8002703c, 800576e8),
  ground texture decoding (80039988, 80039d04, 8004b290), alert zones (8004d520), map block loading (800433a8), frame flip
  (80011a40), then the front end.
- Not compared yet: calm_music, blocked, detach (never called in the tests); letting passengers off; missions 2 to 5.
- Compared only a handful of times: sequences placed by length and angles, next_caller, take_last_part, queue.
