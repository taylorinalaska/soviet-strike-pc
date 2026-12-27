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

## Streams, not decoded yet
.FSV and .WVE video start with aa bb cc dd and big-endian chunk sizes. .XA is standard CD audio. .WLD is streamed world data.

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
