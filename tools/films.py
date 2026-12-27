"""List what the films hold: chunk types, their number, largest size, picture size, sound. A film is a row of 2048-byte
sectors, each with dd cc bb aa, its number, and 0x7f8 bytes; the chunks run on over those. Args: files."""
import struct, sys, collections, os
for p in sys.argv[1:]:
    b = open(p, 'rb').read(); n = len(b) // 2048
    marks = {b[k*2048:k*2048+4].hex() for k in range(n)}
    order = all(struct.unpack('>I', b[k*2048+4:k*2048+8])[0] == k for k in range(n))
    d = b''.join(b[k*2048+8:(k+1)*2048] for k in range(n)); at = 0; c = collections.OrderedDict(); size = set(); last = ''
    while at + 8 <= len(d):
        t, s = d[at:at+4], struct.unpack('>I', d[at+4:at+8])[0]
        if s < 8 or s > 0x10000: at += 4 if s >= 0x4000 else 8; last = f'{t!r} {s:#x} at {at:#x} of {len(d):#x}'; c['odd'] = c.get('odd', 0) + 1; continue
        k = c.setdefault(t.decode('latin1'), [0, 0]); k[0] += 1; k[1] = max(k[1], s)
        if t == b'MDEC': size.add(struct.unpack('>HH', d[at+8:at+12]))
        at += s
    print(os.path.basename(p), n, marks, order, dict(c), size, last)
