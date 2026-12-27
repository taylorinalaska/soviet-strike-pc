# File formats

Integers are little-endian. Tags are stored backwards on disc ("SREV" = VERS).

## Tagged files (.BIN .MFD .IDF .TEX .MGP .TGP .PFN .AF1-9)
Chunks back to back: tag[4], u32 size including this 8-byte header, body.

| File | Chunks | Content (guesses marked ?) |
|---|---|---|
| level .BIN | VERS, WRLD | mission objects and scripts ? |
| .MFD | VERS, Item... | cockpit map/menu entries |
| .IDF | IDLT or IDat | text (zero-terminated strings) or images ? |
| .TEX | PXTB | textures and palettes ? |
| .MGP | GP3D, GPST | 3D models ? |
| .TGP | GPST | model group table ? |
| .PFN | PTNF | font |
| .AFn | GPAF | terrain or animation pieces ? |

## .PFN font (offsets from file start)
0x0a u16 glyph count, 0x10-0x13 i8 x offset, y offset, ascent, descent, 0x14 u32 glyph table, 0x1c u32 image.
Glyph, 11 bytes: u16 code, u8 w, u8 h, u16 u, u16 v, i8 advance, i8 dx, i8 dy. Sorted by code.

## .RES archive
RSRC header: 0x10 u32 table offset. Table: tag NTBL (named) or RTBL (unnamed), u32 size, u32 count, u32 0, then 32-byte entries:
kind[4], u32 id, u32 offset, u32 size, u16 flags, name[14].
Kinds: SCR (music script), VH/VB (Sony sound bank header/body), B2DA, seq, txi.

## Films (.FSV 320 x 224, .WVE 224 x 160)
crates/strike/src/movie.rs; `python -I tools/films.py` lists a film's chunks. 2048-byte sectors: aa bb cc dd, big-endian sector number,
then 0x7f8 bytes of data. The data of all sectors together is a row of chunks: type (4 letters), big-endian size with this header.
- `MDEC`: a picture, 15 a second: big-endian width and height at +8, packed codes for the console's picture decoder from +16.
- `ad20`, `ad21`: sound: from +16 the left side's half of the bytes, then the right side's, as the console's packed samples.

## Speech clips (AXA_00.XA to AXA_11.XA)
crates/strike/src/recording.rs. 32 clips side by side, one sector each in turn; a sector's own header names its clip (channel 1 to 32).
Standard CD-XA packed sound at 37800 a second. The table at 8007b1a0 has a pointer per file to its name and, from +0x1a, 32 entries of 0x1c
bytes: clip name (0x1a bytes) and u16 length in rows of 32 sectors.

## Credits music
Track 2 of the disc (CREDITS.FOO in the disc's directory): plain 44100 Hz stereo, played at almost twice its level.

## World data (.WLD)
Streamed world data, not described yet.

## World
512 x 512 height cells, 32 x 32 per map block. A missing block has height 13. Positions are 16.16 fixed point; angles have 4096 steps per turn.

## Music (SCR)
Big-endian chunks: four-letter tag, 32-bit size, content, padded to even. A song has sections; a section has a length, exit
points (count at +0x1c, times from +0x1e) and parts. A part holds `CCom` (kind of player, flags: 1 one note at a time,
2 repeat; a curve from pan to volume at +8; transposition at +12) and one of
- `GPCD`: chance-driven steps. Channel, program (+2), key range (+3, +4), place of the steps (+5), volume curve (+9).
  A step: delay (16 bits), chance, flags, number of choices, then the choices: weight, volume range, length range (16 bits
  each), and a key with the top bit set or a 32-bit place of a table of weighted keys.
- `MPCD`: note tracks. Place of a `FORM` whose `EAMT` forms hold `TDat`: MIDI-like events with running status, where a
  note-on is followed by its length; numbers are in 7-bit pieces. `GInf` holds the length in ticks.
A curve is a count, then pieces of (input limit, value, 16-bit slope). The player is `crates/strike/src/music.rs`.

## Compressed ground pictures
Six halfwords of header (the third is the scale), then bits, highest first: codes for the console's DCT decoder, packed with
a prefix code. See `unpack` in `crates/strike/src/texture.rs`.

## Map blocks and models
A block starts with flag bits (2 models, 4 textures, 8 sound bank) and the places of those parts in words. Model files are
chunks of tag, size, number and content; see `crates/strike/src/blocks.rs`.

## Tables in the front end program
Addresses are for the front end's overlay (FENDCD.OVL at 80097f44).
- Passwords, 800a44b0: 52 bytes each until one starts with 0. Ten hidden letters (`letter = (byte ^ 0x0c) - 0x3c`), two unused bytes, then
  pairs of 32-bit (kind, value) ended by kind 3. Kind 0 sets the attempts, 1 sets flags, 2 sets the mission. The first five belong to the missions.
- Menus, 800a3e84: 28 bytes each: number of choices, current choice, then the page number of each choice.
- Pages, 800a3ed8: 24 bytes each: page number, functions to draw, handle a button, open and close, and 1 while something is being changed.
- Story files, 800a4c04: 148 bytes each: number of items, current item, then 28 bytes per item: three text numbers and a file name.
- Control layouts, 800a4200: 88 bytes each: eleven pairs of 32-bit (rule in the top 4 bits and event in the low 8, buttons).

## Button bindings
24 bytes each, table ended by a zero word: buttons, two rule words, state at the start (+12), three flag bytes, event number (+16), address of the state or 0 (+20).

## Saved games
`games.sav` on the PC, the file BASLUS-00061SVTSTRKE on a memory card: 0x700 bytes, read and written whole (crates/strike/src/saves.rs, card.rs):
- 0x000: 0x200 bytes of card header (title and icon), copied from 800a4f40 of the front end program.
- 0x200: eight slots of 0x90 bytes:
  - +00 unused by these pages, +04 name: up to 17 letters and a zero (empty: free slot)
  - +18 the game settings block, 0x18 bytes: +1 mission, +2 weapon load, +3 control layout, +4 sound volume, +5 music volume,
    +8 what happens next (0 first start, 1 mission done, 2 mission lost with a recording, 3 other message), +c flags,
    +10 and +12 the recording and its text, +14 message number
  - +30 the player's own control layout, 0x58 bytes
  - +88 sum of (byte + place + slot), +8c mix: for each byte `mix = ((byte ^ mix) << 1) + slot`. A slot whose sums are wrong is emptied.

## Credits (Credits.idf)
A text file with numbered lines. An empty line or a name is a line of its group; a line ending in `:` is a group's title; a line in
capitals only (spaces allowed) starts a new screen. The last screen is centred.

## Archives (.IDF) and the pause screen's files
A tagged file with two chunks: `IDLT` (+8 count, +12 place and size of each entry, 8 bytes each) and `IDat` (the data; places count
from +8). Read by crates/strike/src/archive.rs. A level named XXXX has:
- `XXXXMENU.MFD`: chunks `Item`, each one entry of the pause screen: +8 tab (0 missions, 1 enemies, 2 assets, 3 intel, 4 crew calls),
  which is also the shape of its mark. The entry starts at that same byte and is 0x60 bytes: +0 tab, +1 colour, +2 title, +4 title in
  the list, +6 text at the right, +8 when it is open (`None`, `CD06`, `PRVM`, or `MI01`.. for a message that must have been given),
  +12 number of the group of objects to mark (-1 none, -2 question marks), +16 what moves it to the next stage (`None`, `prvm`, `DDP2`),
  +20 number of stages, +24 stages of 0x24 bytes: +0 text, +2 film name (as a text), +4 picture less one, +6 number of facts,
  +8 facts (left and right text, two bytes each). Tags are stored as little-endian words, so they read backwards in a hex editor.
- `XXXXTEXT.IDF`: the texts, ended by 0. `XXXXGRFX.IDF`: the pictures, in the video decoder's format. `SMFDGRFX.IDF`: the buttons.
XXXX is BLAC, CRIM, DRAC, KHYB or KREM. The game always copies 0x60 bytes per entry, also from chunks that are shorter.

## Level files: chunks
Order of the readers in the table at 0x80075134, all in crates/strike/src/level.rs. `VERS` comes first.
WRLD names of the other files; TERN ground; RCNT, PRXA, PROX zones and what happens in them; PATH, PPNT, PNDP, PNOD routes, their points and
junctions; ZOBJ objects that count for a zone; ALRT, WHEN events; CCNT counters; SEQN sequences; TIMR countdowns; MVAR mission variables;
OTYP kinds of object; OBJT placed objects (0x24 bytes each); LIGT light; WTYP weapons; PTWP, WEAP weapons carried; PYSQ, PYKF camera
moves; IOLH, IOLI groups of objects and their members. The meaning of single fields is in the comments there, where it is known.
