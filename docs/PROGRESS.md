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
- States in `states/`: title.st (frame 2850), m1_start.st (4250, on the pad), m1_fly.st (6000, flying),
  m2_fly.st to m5_fly.st (5600, taking off in missions 2 to 5; `bash tools/make_states.sh` makes them by changing the mission number
  at 80074e61 while the briefing plays). Remake them if a machine struct changes.
- Read original code: `python -I tools/fn.py game|fend <address>...` (names from docs/symbols.tsv and decomp/symbols_psyq.tsv)
- Pick what to port next: `python -I tools/coverage.py game shots/tg/trace.tsv`. Count what is done: `python -I tools/progress.py`
- Format tests: `cargo test --release -p strike -- --include-ignored`

## Porting a function
1. Write it in `crates/strike` as plain Rust, with the original address in its doc comment.
2. Run `python -I tools/register.py <module>...`. It adds the lines to the tables in `crates/verify/src/lib.rs` (address, module::function(argument numbers),
   is the result checked) and the names to docs/symbols.tsv. Both overlays share their addresses, so the front end's functions are listed
   without the top bit (0009xxxx); its modules are named in `FEND` in that script.
3. Run `bash tools/check.sh` (ten to twenty minutes). It plays 49 stretches (fourteen tours of the front end, with four kinds of memory card; the pause screen, a briefing film and crew calls; mission 1: start, flying, fighting, crash, last life, crate pickup,
   people pickup and landing, two raids; title; missions 2 to 5: a raid and a pickup each) and compares every call. Done means compared and never different; it writes docs/checked.txt.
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
- [x] Reference machine: intro, menus and mission 1 run and are playable. Missions 2 to 5 start and can be flown. Saving and loading work. Finishing a mission and the ending are not tested.
- [x] Save states (exact replay), comparison harness, playable window
- [~] File formats: containers read for all 88 tagged and .RES files (crates/strike/src/data.rs, docs/FORMATS.md). Contents mostly not decoded.
- [~] Native rewrite: run tools/progress.py
- [x] Films, speech clips, credits music and saved games work without the disc and memory card hardware
- [x] Drawing library and picture decoder native, equal in every pixel of every call compared
- [x] Sound library native, chip equal after every call compared; `main` native (checked by a cold start)
- [ ] Verification over all missions
- [ ] Game runs without the reference machine
- [ ] PC features: resolutions, widescreen, settings, key binding
- [ ] Later: mods, editor

## Notes on the harness
- Native code may call original code that waits for a button over many frames. `Machine::between` therefore runs between frames even
  inside such calls (input, picture, sound); `Machine::nested` tells how deep. A state can only be saved at depth 0.
- decomp/fend was made again with only the front end's own function starts; before, mission addresses cut its functions apart.

- A long function used to run with interrupts held back while it was compared, which lost disc sectors and froze every film after it.
  Functions longer than two picture lines now run once more, with interrupts, after their comparison.
- When the machine stops (fault, last frame, window closed), native code is left by unwinding; `run_frame` catches it.
- Memory card: `CARD=none|blank|new|<file>` for run.exe. The BIOS reports a good check with two events; the second is inferred from
  the game's handler, which skips exactly one.

## Known gaps in the reference machine
- Sound interpolation table is computed, not the hardware's exact one. Timing is approximate, not cycle exact.
- BIOS StopPAD/StopCARD re-enabling interrupts is inferred from the game needing it.

## Next
- Still original: only the console's library for interrupts, the wait for the vertical blank (8005c430), its callbacks, timers and
  pads, and the disc start and stop inside files.rs. Every function of the game itself has a native version, `main` included
  (program.rs). Next: let native play run its own frame loop (vertical blank, timer and pads from the PC) instead of the machine's
  interrupts; then the machine can go.
- Sound library (soundchip.rs: chip, sound memory; voices.rs: banks, voices, tick) is native. It reaches the chip through
  `Host::sound_read`, `sound_write`, `sound_send` and `sound_take`; the chip itself is still psx/spu.rs, which a PC version keeps as
  its mixer. `NATIVE=draw` compares it too: chip registers, all sound memory, every voice, written memory and result, with the chip
  held still meanwhile. `OLDSOUND=1` brings the original back in native play. In native play sending takes no time and what is
  called when it is done is called from inside `send`, so state must be set before sending (movie.rs `sent`, driver.rs `load_speech`).
- Left out of the sound library because the game cannot reach it: the player of note sequences, its own clock, echo set-up, sliding
  volumes and pans.
- Drawing library (screen.rs) and picture decoder (pictures.rs) are native. They reach the graphics chip through `Host::screen_send`,
  `screen_control` and `screen_take`, so a modern renderer goes there. They are compared with `NATIVE=draw` (run.exe): the native function
  runs, all is put back, the original runs, and video memory, chip state, written memory and result must be equal. check.sh does this in
  nine stretches. In native play drawing takes no time; `OLDDRAW=1` brings the original library back.
- Saved states made by the original keep functions registered with its library (the table at 8007c480, for example). Native replacements
  must use the library's own places for such things, or native play from a saved state waits for calls that never come.
- console.rs has the library functions that only compute (angles, texture page numbers, usual drawing settings). GsGetTimInfo (8006078c) is
  translated but no compared stretch reached it.
- Count on 2026-12-27: 1102 of 1324 game functions compared and equal (83.9 % of the bytes), 47 only checked by playing, 102 replaced,
  73 small ones not reached by any test (all translated; progress.py lists all as "still original").
- While a long function runs again with interrupts, what interrupts call is now compared too; before, it was silently left out.
- Functions in docs/replaced.txt have no counterpart: native code does their work in another way (disc access, film streaming, speech
  clips, credits music, memory card). The ones that act on the machine directly are listed as `DIRECT` in crates/verify/src/lib.rs and run
  only in native play, not while comparing.
- Films (movie.rs, decoder.rs), story films in missions 1 and 4, and the intro play natively and look the same as the original's.
- Speech clips and credits music (recording.rs) are decoded to samples at once. Loudness over 2-second stretches follows the original's.
- Saved games (card.rs) are one file, `games.sav`, with the content the memory card's file had: `python -I tools/card.py card.mcd games.sav`
  takes it out of a card image. play.exe keeps it in `saves/`, run.exe in `SAVES=` or `<out dir>/saves`. Loading, replacing, creating the file and
  saving two games were played in both versions with the same buttons, and look the same. The texts still say "Memory Card".
- Files are read by crates/strike/src/files.rs straight from the disc image, at once, through `Host::find_file` and `read_file`.
  A mod folder can be laid over the disc there. These functions work in another way than the original's, so `check_replaced`
  (crates/psx/src/compare.rs) asks only that everything they write, and their result, is also there after the original has run.
  Background reads of map blocks are not compared, as the original only starts them; they share the code of the compared reads.
- Loading is instant when played natively, so scripted key presses for the original's loading times land elsewhere.
- Sound driver native, compared from power-on. Loudness over 5-second stretches from a cold start is within about 4 % of the original until
  the first flight, then differs with the course of play. Nobody has listened to it yet.
- `python -I tools/unused.py` lists functions that nothing refers to (a profiler for the developers' PC and leftovers). They are
  left out of the count.
- The pause screen is native. Real crew calls were not met in play; they were forced by setting the caller (8007e0c4).
- Front end: all native. `run`, `start`, `stop`, the load and save pages and others in docs/played.txt wait for buttons
  or read files, so they cannot be compared call by call; they were checked by playing both versions and comparing pictures.
- Then mission code that no stretch reaches yet (finishing a mission, events that change routes and weapons).
- Native functions that never ran in the tests are listed first by check.sh. They are not counted as done.
- A result dropped by native code does not show in the comparison, because during a trial calls go to the original. Return
  values are compared for every function that has one; keep it that way (`true` in the tables of crates/verify/src/lib.rs).
- Calls to the sound library, video decoder, disc and random numbers are recorded, not run, during a comparison. What they
  would answer is made up (`imitate`), so branches that depend on the answer are only checked one way.
- Unset value in the original: a vehicle that moves but has nothing to turn to (jets in mission 4) steers by a heading it never
  set (8004a044). It was 0 the four times this was seen, so the port uses 0, and the machine puts 0 there while comparing.
- Timing: the outcome of a fight depends on the exact frame rate. In the same raid the original alone ends with 525 to 810
  armour when the machine runs at 30 to 100 percent of the normal time per instruction (`PACE`), and native play with 466 to 736.
- Played natively from a cold start: intro films, menus, saving, loading, formatting a card, credits, idle film, into mission 1, and
  losing the last life with its message and the way back to the menus. Pictures match the original except for timing and random clips.
- Not tested: finishing any mission, letting passengers off, endings, the hidden films of
  the save page, sound by ear, the window and a gamepad by hand.
