"""Function starts for one image: jal targets, code following each `jr ra` + delay slot, and traced calls.
args: image.bin out.txt trace.tsv..."""
import struct, sys
d = open(sys.argv[1], 'rb').read(); B = 0x80010000; BSS = 0x8007e800; OV = 0x80097f44
W = struct.unpack('<%dI' % (len(d)//4), d[:len(d)//4*4]); at = lambda a: W[(a-B)//4]
hi = B + len(W)*4; code = lambda a: B <= a < BSS or OV <= a < hi
OK = {0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,18,32,33,34,35,36,37,38,40,41,42,43,46,50,58}
SP = {0,2,3,4,6,7,8,9,12,13,16,17,18,19,24,25,26,27,32,33,34,35,36,37,38,39,42,43}
def valid(w): return (w >> 26) in OK and ((w >> 26) != 0 or (w & 63) in SP)
def looks(a):  # straight-line validity up to the first jr ra
    for k in range(2000):
        if not code(a): return False
        w = at(a)
        if not valid(w): return False
        if w == 0x03e00008: return True
        a += 4
    return False
# The main program calls into both overlays; such calls only count where the overlay itself agrees.
jal = {0x80000000 | (w & 0x3ffffff) << 2 for i, w in enumerate(W) if w >> 26 == 3 and (B + i * 4 >= OV or 0x80000000 | (w & 0x3ffffff) << 2 < OV)} | ({0x800a18d8} if 'fend' in sys.argv[1] else set())
s = {a for a in jal if code(a) and looks(a)}
for p in sys.argv[3:]: s |= {a for a in (int(l.split()[0], 16) for l in open(p)) if code(a)}
n0 = len(s); s.add(0x8005b62c)
# Data ends where the first function begins; walk forward from known functions only.
for start, end in ((min(a for a in s if a < BSS), BSS), (min(a for a in s if a >= OV), hi)):
    a = start; far = 0
    while a < end - 8:
        w = at(a)
        if w >> 26 in (1, 4, 5, 6, 7):  # track forward branches, so mid-function returns are not split
            t = a + 4 + ((w & 0xffff) - (0x10000 if w & 0x8000 else 0)) * 4; far = max(far, t)
        if w >> 26 == 2: t = 0x80000000 | (w & 0x3ffffff) << 2; far = max(far, t) if a < t < a + 0x4000 else far
        if (w == 0x03e00008) and far <= a + 4:
            n = a + 8
            while n < end and at(n) == 0: n += 4
            if n < end and looks(n): s.add(n)
            a = n; far = 0; continue
        a += 4
open(sys.argv[2], 'w').write('\n'.join('%08x' % a for a in sorted(s)))
print(sys.argv[1], 'seeds', n0, 'total', len(s))
