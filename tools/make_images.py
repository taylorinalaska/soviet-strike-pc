"""Build flat RAM images (base 0x80010000): EXE + BSS zeros + one overlay at 0x80097f44."""
import struct, sys
r, out = sys.argv[1:3]
exe = open(r + '/SLUS_000.61', 'rb').read()
pc, = struct.unpack_from('<I', exe, 16); body = exe[2048:]
for n, f in (('game', 'GAMECD'), ('fend', 'FENDCD')):
    ov = open('%s/DATA/%s.OVL' % (r, f), 'rb').read()
    open('%s/%s.bin' % (out, n), 'wb').write(body + bytes(0x87f44 - len(body)) + ov)
gp = 0
for i in range(64):
    w, = struct.unpack_from('<I', body, pc - 0x80010000 + i*4)
    print('%08x %08x' % (pc + i*4, w), end='  ' if i % 6 != 5 else '\n')
    if w >> 16 == 0x3c1c: gp = (w & 0xffff) << 16
    if w >> 16 == 0x279c: gp += (w & 0xffff) - (0x10000 if w & 0x8000 else 0)
print('\ngp %08x' % gp)
