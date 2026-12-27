"""Function addresses that the original's data points to, but that the PC game has no native function for. Run: python -I tools/gaps.py
A call to one of these would stop the game. Prints nothing if all is well."""
import os, re, struct
r = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
src = open(f'{r}/crates/strike/src/tables.rs', encoding='utf8').read()
native = {int(a, 16) for a in re.findall(r'^\s+(0x[0-9a-f]{8}) \w+::', src, re.M)}
host = {int(a.replace('_', ''), 16) for a in re.findall(r'0x800[5678]_[0-9a-f]{4}', open(f'{r}/crates/pc/src/lib.rs', encoding='utf8').read())}
# Tables inside the console's interrupt and graphics libraries, which the PC game does not use.
INSIDE = [(0x8007c428, 0x8007c43c), (0x8007c4a8, 0x8007c4e4)]
for w in ('game', 'fend'):
    f = {int(l.split('\t')[0], 16) for l in open(f'{r}/decomp/{w}/functions.tsv')} - {0x20000000}
    image = next(p for p in os.listdir(f'{r}/decomp/images') if p.startswith(w))
    d = open(f'{r}/decomp/images/{image}', 'rb').read()
    base = 0x80010000
    for o in range(0, len(d) - 3, 4):
        v = struct.unpack_from('<I', d, o)[0]
        at = base + o
        if any(a <= at < b for a, b in INSIDE): continue
        if v in f and not (v in native or v in host or (w == 'fend' and v >= 0x80097f44 and v & 0x1fffffff in native)): print(f'{w} {at:08x} points to {v:08x}')
