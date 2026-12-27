"""List functions of the original that nothing refers to: no call, no address in data, none built in code.
Repeats until nothing changes, so functions used only by unused ones are found too."""
import struct, glob, os, re
r = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
def find(n): return [p for p in glob.glob(f'{r}/extracted/**/*', recursive=True) if os.path.basename(p).upper().startswith(n)][0]
exe = open(find('SLUS'), 'rb').read()[0x800:]
parts = [(0x80010000, exe)] + [(0x80097f44, open(find(n), 'rb').read()) for n in ('GAMECD.OVL', 'FENDCD.OVL')]
starts = sorted({int(l.split('\t')[0], 16) for l in open(f'{r}/decomp/game/functions.tsv')})
size = {int(l.split('\t')[0], 16): int(l.split('\t')[2]) for l in open(f'{r}/decomp/game/functions.tsv')}
known = set(starts); uses = {}  # function -> places that name it (part, address)
import bisect
for k, (base, b) in enumerate(parts):
    w = struct.unpack(f'<{len(b)//4}I', b[:len(b)//4*4]); hi = {}
    for i, v in enumerate(w):
        a = base + i * 4; t = None
        if v in known: uses.setdefault(v, set()).add((k, a))
        op = v >> 26
        if op in (2, 3): t = 0x80000000 | (v & 0x3ffffff) << 2
        elif op == 15: hi[v >> 16 & 31] = (v & 0xffff, i)
        elif op in (9, 13) and (v >> 21 & 31) in hi and i - hi[v >> 21 & 31][1] < 40:
            t = (hi[v >> 21 & 31][0] << 16) + ((v & 0xffff) - (0x10000 if op == 9 and v & 0x8000 else 0)) & 0xffffffff
        if t in known: uses.setdefault(t, set()).add((k, a))
def owner(k, a):
    if k: return None
    i = bisect.bisect_right(starts, a) - 1
    return starts[i] if i >= 0 and a < starts[i] + size[starts[i]] else None
dead = set()
while True:
    new = {f for f in starts if 0x80010000 <= f < 0x8005b5fc and f not in dead and all(owner(*u) in dead | {f} for u in uses.get(f, ()))}
    if not new: break
    dead |= new
if __name__ == '__main__':
    for f in sorted(dead): print(f'{f:08x} {size[f]}')
