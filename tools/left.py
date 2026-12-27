"""Addresses that ran in the given traces and have no checked native version, in a range.
Args: game|fend from to trace.tsv..."""
import os, sys
r = os.path.join(os.path.dirname(__file__), '..')
which, lo, hi = sys.argv[1], int(sys.argv[2], 16), int(sys.argv[3], 16)
size = {int(l.split('\t')[0], 16): int(l.split('\t')[2]) for l in open(f'{r}/decomp/{which}/functions.tsv')}
done = {int(l, 16) for l in open(f'{r}/docs/checked.txt') if l.strip()}
ran = {int(l.split()[0], 16) for f in sys.argv[4:] for l in open(f)}
out = [a for a in sorted(ran) if lo <= a < hi and a in size and (a & 0x1fffffff if which == 'fend' and a >= 0x80097f44 else a) not in done]
print(' '.join('%08x' % a for a in out)); print(len(out), 'functions', sum(size[a] for a in out), 'bytes', file=sys.stderr)
