# Soviet Strike for PC

A native PC version of the PlayStation game Soviet Strike (1996), rewritten in Rust. It is not an emulator: the game's own code has been
written anew, and compared with the original call by call.

**No part of the game's data is included.** You need your own disc of the American release (SLUS-00061).

## Play
1. Install [Rust](https://rustup.rs).
2. Copy your disc as separate track files into a folder named `rom` here:
   - `rom/Soviet Strike (Track 1).bin`
   - `rom/Soviet Strike (Track 2).bin`
3. Build and start it:

       cargo build --release -p pc
       target/release/soviet-strike.exe

Made and tested on Windows 11. Other systems have not been tried.

## Controls
The mouse turns, W A S D fly and slide, the left button fires the active weapon and the right one the chaingun. The wheel or 1 to 4 choose the
weapon, Q the last one, E drops cargo, Tab opens the map and Escape the options. F11 switches full screen.
`F10 > Controls` changes keys and mouse speed, and has a Classic scheme like the console's.

## Inside
- `crates/strike`: the game
- `crates/pc`: window, graphics card, sound, controls and settings
- `crates/chips`: the console's graphics, sound and geometry chips in software
- `crates/psx`, `crates/verify`, `crates/play`: a small reference machine that runs the original from your disc, to compare with
- `docs/PROGRESS.md`: how it was made and tested, `docs/FORMATS.md`: file formats, `docs/TODO.md`: what is next

The scripts in `tools` are for development; `tools/env.sh` and a few others expect the author's folders.

Not connected with or approved by Electronic Arts. Soviet Strike belongs to its owners.
