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

## Crates
- `strike`: the game, plain Rust, reached through the `Host` trait. tables.rs lists which function stands for which original address.
- `pc`: the PC game (`soviet-strike.exe`) and `pcrun.exe`, the same without a window. Its `Host` has memory, a clock, controls and files,
  and no console processor or BIOS.
- `chips`: graphics chip, sound chip, transform unit and disc images in software. Used by `pc` and by the reference machine.
- `psx`, `verify`, `play`: the reference machine, the comparison with the original, and a window for it. Only for checking.

## How to work
- Build: `. tools/env.sh; cargo build --release` (bash)
- Play the PC game: `target/release/soviet-strike.exe .` (needs only `rom/`; saves go to `saves/`)
- The same without a window, scripted: `target/release/pcrun.exe . <last frame> <screenshot every> <out dir> "<frame>:<hex buttons>,..."`,
  env `SAVES=`, `POKE=`. It always starts cold. `bash tools/play_all.sh` plays 41 stretches in about two minutes; look at its pictures too.
- `python -I tools/gaps.py`: functions that the original's data points to and the PC game lacks (should print nothing)
- Play on the reference machine: `target/release/play.exe .` (`--state states/m1_fly.st` starts in mission 1, `--native` uses native code)
- Headless: `target/release/run.exe . <last frame> <screenshot every> <out dir> "<frame>:<hex buttons>,..."`
  with env `LOAD=`, `SAVE=`, `TRACE=1`, `CDLOG=1`, `NATIVE=check|use` (check = compare every call with the original)
- Button bits: 0 select, 3 start, 4 up, 5 right, 6 down, 7 left, 8 L2, 9 R2, 10 L1, 11 R1, 12 triangle, 13 circle, 14 cross, 15 square
- States in `states/`: title.st (frame 2850), m1_start.st (4250, on the pad), m1_fly.st (6000, flying),
  m2_fly.st to m5_fly.st (5600, taking off in missions 2 to 5; `bash tools/make_states.sh` makes them by changing the mission number
  at 80074e61 while the briefing plays). Remake them if a machine struct changes.
- Read original code: `python -I tools/fn.py game|fend <address>...` (names from docs/symbols.tsv and decomp/symbols_psyq.tsv)
- Pick what to port next: `python -I tools/coverage.py game shots/tg/trace.tsv`. Count what is done: `python -I tools/progress.py`
- Format tests: `cargo test --release -p strike -- --include-ignored`

## The PC game's picture, window and settings
- The software chip still draws the original 320 x 240 picture (picture setting "Original"; also what tests compare). For the sharp picture
  `chips::gpu::Record` notes every shape, copy and texture change in order, and `pc/src/render.rs` draws them again with the graphics card (wgpu)
  at the window's resolution. Each of the game's two pictures in video memory, at (0,0) and (0,240), has a fine twin.
- The original rounds corners to whole pixels. `Host::exact`, `note` and `noted` carry the unrounded place and the depth of a corner from the transform
  unit to the drawing command, by its address in memory. Only shapes in the world have a depth, so it also tells them from the flat ones (HUD, menus).
- Wide picture: `Host::margin` is the extra picture on each side in original pixels, 0 on the reference machine. `ground::find_view`, `list_patches` and
  `matrix::project_all` use it, so more ground and objects are drawn. Flat things stay in the middle 4:3 part; plain rectangles over the whole width are widened.
- `FINE=1920x1080e pcrun.exe ...` draws with the graphics card without a window and saves gNNNNNN.png beside the original fNNNNNN.png.
  `FINE=960x720 bash tools/play_all.sh shots/allfine; python tools/fine_check.py shots/allfine` compares both over all stretches.
  Result: 1736 pictures, average difference 5.96 of 255 (texture detail that the original skips), worst 16 x 16 block 20; the worst ones were looked at and are right.
- `soviet-strike.exe`: the game runs on its own thread at 59.8 frames a second, the window's thread draws. `--window` starts in a window, `--frames n` measures.
  F10 or Escape: options (options.rs, drawn with the game's fonts). F11 or Alt+Enter: full screen. `settings.txt` beside `rom/` (settings.rs) holds everything.
- `tools/window.ps1` starts the real window, sends it keys and photographs what the screen really shows there. `GAME_ARGS="--window --frames 2100"`
  adds arguments. Judge a change of the window by the photograph AND shots/window.txt (frames played and shown): one alone misled here.
- Lessons about showing the picture, on a laptop with an Intel UHD (the screen is connected to it) and a GTX 1650:
  - Drawn on the NVIDIA card, a window stood still for half a second about once a second (about half of the frames shown), with DirectX and
    Vulkan and in every present mode; full screen was fine. So `find_card` takes the card that the window's screen is connected to (`card_of_screen`).
    In flight at 1920x1080 (300 frames, measured while both cards were busy) the Intel one needs 5 ms a frame with smooth edges and 14 with smooth
    textures too, at worst 36; the NVIDIA one 3 to 4. An earlier 5.3 here was an average over mostly menus.
  - The Intel card's Vulkan reports success and shows a white window. So DirectX 12 comes first.
  - The library makes a new swap chain for every size, and Windows refused it on F11, often for seconds. So DirectX goes through the composition
    (`Dx12SwapchainKind::DxgiFromVisual`); `View::ready` still asks again if a set-up is refused.
  - Now, in a window and in full screen, with flight, pause screen and repeated F11: 2067 to 2097 of 2101 frames shown, 1199 of 1201 undisturbed.
- Opaque flat pictures that reach the edge (pause map, menu background) blacken a wide picture beside them (`Renderer::beside`).
- PC wording (`strike/src/wording.rs`): numbered texts that name console buttons or the memory card are shown in other words, with the player's own
  key or, after a pad was used, its button. `Host::key_name` gives the names; without them (reference machine, pcrun) the original's texts and pictures
  stay. The pause screen has keys in boxes and the controls page a list instead of the console's controller. A text changed by a mod is left alone.
  `WORDS=keys` or `WORDS=pad` switches it on in pcrun.
- `Host::side` marks flat shapes that belong to an edge of a wide picture: weapons left; fuel, armour, load and attempts right; messages on their own side.
  On the pause screen the readouts stay in the middle, over the map.
- The first play by a person (2026-12-27, smooth textures on) crashed in a mission 1 fight: when the graphics card was slower than the game, work for it
  piled up without end (170 MB a second, 7 GB in a minute). Now `Renderer::catch_up` allows two pictures of work, and `Pending` leaves out
  flight frames that a newer one replaces. Same fight: 540 MB and steady; three games at once: at most 700 MB, no crash.
- Sound keeps a store of 2600 samples and plays up to 0.5 % faster or slower to hold it; before, any late frame was heard. shots/window.txt counts silences.
- Warnings and crashes go to `soviet-strike.log` beside `rom/`, and a crash shows a box. Before, the window's thread died without a word.
- Controls (2026-12-27): `controls = modern` (the default) or `classic` in settings.txt, F10 > Controls. Classic is the console's scheme by keys and has
  none of what follows. Modern: `crates/pc/src/controls.rs` turns keys, mouse and pad into `Hands` (held) and `Once` (done once) for each `Place`;
  `strike/src/pilot.rs` flies and shoots with them, `strike/src/mouse.rs` works the menus. The game asks through `Host::pilot`, `modern`, `pointer`,
  `typed`; their defaults leave the original as it was, so comparisons stay valid.
  - One active weapon: wheel, 1-4 or Q choose it, the left button fires it, the right one always fires the chaingun. A green frame marks it, its name shows
    for a moment. Mounts that carry the same weapon (All Hydras, All Hellfires) count as one. An empty weapon passes to the next one.
  - The mouse turns the helicopter. Near a landing pad it does so only while a flying key is held, so a nudge does not spoil a landing.
  - Menus, map, saves and password take the mouse; names and passwords can be typed.
  - Test without a window: env `HANDS` of pcrun (see its top). With one: `click=`, `rclick=`, `wheel=`, `turn=` in tools/window.ps1, and
    `HOLD_MOUSE=1` to catch the mouse in a `--frames` run. `tools/photos.py` puts photographs on one sheet.
  - Seen working: all of the above, landing with a trembling mouse, saving and loading by mouse. Not tried by hand: how it feels, and a gamepad.
- Not tried: a gamepad, a second screen (moving the window to a screen of another card keeps the first card), computers with other graphics
  cards, sound by ear. The texts about creating a save file were not seen on screen, only tested as words.

## Porting a function
1. Write it in `crates/strike` as plain Rust, with the original address in its doc comment.
2. Run `python -I tools/register.py <module>...`. It adds the lines to the tables in `crates/strike/src/tables.rs` (address, module::function(argument numbers),
   is the result checked) and the names to docs/symbols.tsv. Both overlays share their addresses, so the front end's functions are listed
   without the top bit (0009xxxx); its modules are named in `FEND` in that script.
3. Run `bash tools/check.sh` (ten to twenty minutes). It plays 57 stretches (fourteen tours of the front end, with four kinds of memory card; the pause screen, a briefing film and crew calls; mission 1: start, flying, fighting, crash, last life, crate pickup,
   people pickup and landing, two raids; title; missions 2 to 5: a raid and a pickup each) and compares every call. Done means compared and never different; it writes docs/checked.txt.
4. A match only covers paths that ran. For rare events add a stretch with `POKE=` (see the top of crates/verify/src/bin/run.rs):
   it can change memory or move the helicopter to an object. `WHERE=1` lists objects; only ones with flag 0x1000000 at +0x14 are active.
5. Also play it with `NATIVE=use` and compare pictures.
6. `python tools/explore.py <seed> <runs> [frames]` plays at random in all campaigns and compares every call. Rare paths hide faults: the test
   whether a target is off screen (80049c04) read the camera's place 4 bytes too early and still matched some 137,000 calls before one differed.
   Seeds 1 to 40 with 1500 frames (25 minutes): 184.6 million calls, no difference. Seed 31 stops because the original crashes by itself after a jump.

Functions that reach the graphics library are compared with the library replaced by a recorder (`LIBRARY` and `imitate` in
crates/verify/src/lib.rs): the order of calls, their arguments, and the full contents of every drawing list and uploaded
picture must match. Add functions there when something is still "skipped" or never compared.

What the comparison ignores: dead stack, bytes the original leaves unset (found by rerunning it with junk in new stack frames),
the harness's return address, and the unused word after a message table's end mark.

## Status
- [x] Disc extraction, overlay addresses, full decompile, SDK function names
- [x] Reference machine: intro, menus and mission 1 run and are playable. Missions 2 to 5 start and can be flown. Saving and loading work. Every campaign can be finished (missions marked as done by the test), up to the ending.
- [x] Save states (exact replay), comparison harness, playable window
- [~] File formats: containers read for all 88 tagged and .RES files (crates/strike/src/data.rs, docs/FORMATS.md). Contents mostly not decoded.
- [~] Native rewrite: run tools/progress.py
- [x] Films, speech clips, credits music and saved games work without the disc and memory card hardware
- [x] Drawing library and picture decoder native, equal in every pixel of every call compared
- [x] Sound library native, chip equal after every call compared; `main` native (checked by a cold start)
- [ ] Verification over all missions
- [x] Game runs without the reference machine (`pc` crate)
- [ ] PC features: resolutions, widescreen, settings, key binding
- [ ] Next: menus, mod system and first mods (list in docs/TODO.md); later the editor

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
- Next: win campaigns by really doing their missions (so far they are marked as done); more PC features (see the list above).
- Ends of a campaign, played in both versions with the same result: won (landing at home, news film, next campaign and its password), the
  ending film after the fifth and back to the first, lost by a failed objective (a spoken message or a news film, then the same campaign
  again). Passengers get off at a zone of their kind. For tests `POKE=` knows `win` (all counters 0), `lose=k` and `home`.
  `python tools/play_chain.py` plays all five campaigns in one sitting with the PC game, to the ending.
- How a campaign is won: every counter at 80088850 is 0 (`level::all_done`), then land on the home zone (flag 0x800000).
- The PC game (crates/pc) runs with no original code: menus, films, saves, pause screen, all five campaigns flying and fighting.
  From a cold start its intro and menu pictures equal native play on the reference machine (0.0 to 0.7 of 255 mean difference); in flight
  both drift apart slowly because frames end at slightly other moments. Loudness per 5 seconds follows it too.
- Time in the PC game: the game's own work takes none. Waiting for the vertical blank moves the clock to the next one (59.8 a second);
  reading the frame counter moves it by 32 samples, so loops that poll it get on. Sound is made sample by sample as the clock moves.
- The PC game still keeps the original's memory layout: 2 MB of bytes with the original's addresses, filled from the program file on the
  user's disc, and calls through addresses. That keeps it comparable. Real Rust data and file formats replace it step by step later.
- The bright green ground in campaign 4 is the game's own artwork, not a fault: the packed pictures of those tiles hold an even, strong
  green (colour averages about -240 and -200) under varying brightness. An earlier note here blamed the test's jumps; that was wrong.
  A few single tiles of coloured noise after a `goto` jump were seen in the original too and were not looked into.
- With an open call from Nick, the pause screen waits on its bare map until a button is pressed; so does the original.
- Sound library (soundchip.rs: chip, sound memory; voices.rs: banks, voices, tick) is native. It reaches the chip through
  `Host::sound_read`, `sound_write`, `sound_send` and `sound_take`; the chip itself is chips/spu.rs, which the PC game keeps as
  its mixer. `NATIVE=draw` compares it too: chip registers, all sound memory, every voice, written memory and result, with the chip
  held still meanwhile. `OLDSOUND=1` brings the original back in native play. In native play sending takes no time and what is
  called when it is done is called from inside `send`, so state must be set before sending (movie.rs `sent`, driver.rs `load_speech`).
- Three small ones for recordings (silence, hear, set_disc_loudness) were never reached by a comparison; they are only read against the original.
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
- Count on 2026-12-27: run tools/progress.py; what it lists as "still original" is translated but not reached by any test.
- While a long function runs again with interrupts, what interrupts call is now compared too; before, it was silently left out.
- Functions in docs/replaced.txt have no counterpart: native code does their work in another way (disc access, film streaming, speech
  clips, credits music, memory card). The ones that act on the machine directly are listed as `DIRECT` in crates/strike/src/tables.rs and run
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
  values are compared for every function that has one; keep it that way (`true` in crates/strike/src/tables.rs).
- Calls to the sound library, video decoder, disc and random numbers are recorded, not run, during a comparison. What they
  would answer is made up (`imitate`), so branches that depend on the answer are only checked one way.
- Unset value in the original: a vehicle that moves but has nothing to turn to (jets in mission 4) steers by a heading it never
  set (8004a044). It was 0 the four times this was seen, so the port uses 0, and the machine puts 0 there while comparing.
- Timing: the outcome of a fight depends on the exact frame rate. In the same raid the original alone ends with 525 to 810
  armour when the machine runs at 30 to 100 percent of the normal time per instruction (`PACE`), and native play with 466 to 736.
- Played natively from a cold start: intro films, menus, saving, loading, formatting a card, credits, idle film, into mission 1, and
  losing the last life with its message and the way back to the menus. Pictures match the original except for timing and random clips.
- Not tested: winning by really doing the missions, the hidden films of
  the save page, sound by ear, the window and a gamepad by hand.
