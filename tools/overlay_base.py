"""Find an overlay's load address: score each candidate base by how many of the
overlay's jal targets land on a stack-allocating prologue inside the overlay,
and how many EXE jals leaving the EXE land on one."""
import collections, struct, sys
root = sys.argv[1]
exe = open(root + '/SLUS_000.61', 'rb').read()[2048:]
W = lambda b: struct.unpack('<%dI' % (len(b)//4), b[:len(b)//4*4])
jal = lambda ws: [((w & 0x3ffffff) << 2) | 0x80000000 for w in ws if w >> 26 == 3]
ew = W(exe); end = 0x80010000 + len(exe)
ext = collections.Counter(t for t in jal(ew) if not 0x80010000 <= t < end and t < 0x80200000)
print('exe end %x, external jal targets %d' % (end, len(ext)), [hex(x) for x in sorted(ext)][:40])
for n in ('GAMECD', 'FENDCD'):
    ov = W(open(root + '/DATA/%s.OVL' % n, 'rb').read())
    pro = [i*4 for i, w in enumerate(ov) if w >> 16 == 0x27bd and w & 0x8000]
    t = set(x for x in jal(ov) if not 0x80010000 <= x < end and x < 0x80200000)
    c = collections.Counter(x - p for x in t for p in pro)
    x = collections.Counter(a - p for a in ext for p in pro)
    print(n, 'size %x' % (len(ov)*4), 'prologues', len(pro), 'targets', len(t),
          'internal', [(hex(a), k) for a, k in c.most_common(4)], 'from exe', [(hex(a), k) for a, k in x.most_common(4)])
