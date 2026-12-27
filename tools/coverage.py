"""Join call traces with the function list: calls, size, ported or not. Args: game|fend trace.tsv [limit]"""
import os, sys
r = os.path.join(os.path.dirname(__file__), '..')
which, tr = sys.argv[1:3]; lim = int(sys.argv[3]) if len(sys.argv) > 3 else 60
size = {}
for l in open(f'{r}/decomp/{which}/functions.tsv'):
    a, n, s, *_ = l.rstrip('\n').split('\t'); size[int(a, 16)] = int(s)
t = {int(l.split()[0], 16): int(l.split()[1]) for l in open(tr)}
game = lambda a: 0x80010000 <= a < 0x8005b5fc or a >= 0x80097f44
all_g = [a for a in size if game(a)]; ran = [a for a in t if game(a) and a < 0x80200000]
print(which, 'game functions', len(all_g), 'bytes', sum(size[a] for a in all_g), '| ran', len(ran), 'bytes', sum(size.get(a, 0) for a in ran), '| ran but unknown to the decompile', [hex(a) for a in ran if a not in size][:20])
done = {int(l, 16) for l in open(f'{r}/docs/checked.txt')}
ran = [a for a in ran if a not in done]
print('still to port among those that ran:', len(ran), 'bytes', sum(size.get(a, 0) for a in ran))
for a in sorted(ran, key=lambda a: -t[a])[:lim]: print('%08x size %5d calls %8d' % (a, size.get(a, 0), t[a]))
