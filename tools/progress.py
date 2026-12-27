"""Count original game functions and how many have a checked native replacement."""
import os, re
r = os.path.join(os.path.dirname(__file__), '..')
f = {}
for w in ('game', 'fend'):
    for l in open(f'{r}/decomp/{w}/functions.tsv'):
        a, n, s, *_ = l.rstrip('\n').split('\t'); a = int(a, 16)
        if 0x80010000 <= a < 0x8005b5fc: f[('exe', a)] = max(int(s), f.get(('exe', a), 0))
        elif a >= 0x80097f44: f[(w, a)] = int(s)
done = {int(l, 16) for l in open(f'{r}/docs/checked.txt') if l.strip()} # written by tools/check.sh
for k in ('exe', 'game', 'fend'): print(k, 'functions', sum(1 for q in f if q[0] == k), 'bytes', sum(v for q, v in f.items() if q[0] == k))
# The front end's overlay functions are listed without the top bit.
d = [q for q in f if (q[1] & 0x1fffffff if q[0] == 'fend' and q[1] >= 0x80097f44 else q[1]) in done]
print('native and matching the original: %d of %d functions, %d of %d bytes (%.1f%%)' % (len(d), len(f), sum(f[q] for q in d), sum(f.values()), 100*sum(f[q] for q in d)/sum(f.values())))
