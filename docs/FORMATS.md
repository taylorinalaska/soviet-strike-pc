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
