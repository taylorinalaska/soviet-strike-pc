"""Count original game functions and how many have a checked native replacement."""
import os, re
r = os.path.join(os.path.dirname(__file__), '..')
# The disassembler cut these functions in two; the second part belongs to the function on the right.
PARTS = {0x80098d00: 0x80098b1c, 0x8009a04c: 0x80099f84, 0x8009aa0c: 0x8009a974, 0x8009accc: 0x8009ab38, 0x8009b1e8: 0x8009b088, 0x8009b228: 0x8009b088}
DATA = {0x80098204, 0x8009831c}
f = {}
for w in ('game', 'fend'):
    for l in open(f'{r}/decomp/{w}/functions.tsv'):
        a, n, s, *_ = l.rstrip('\n').split('\t'); a = int(a, 16)
        if 0x80010000 <= a < 0x8005b5fc: f[('exe', a)] = max(int(s), f.get(('exe', a), 0))
        elif a >= 0x80097f44:
            if w == 'fend':
                if a in DATA: continue
                a = PARTS.get(a, a)
            f[(w, a)] = f.get((w, a), 0) + int(s)
# Functions that nothing in the original refers to (developer tools and leftovers); there is nothing to port.
import subprocess, sys
unused = {int(l.split()[0], 16) for l in subprocess.run([sys.executable, '-I', f'{r}/tools/unused.py'], capture_output=True, text=True).stdout.splitlines()}
print('left out because nothing uses them: %d functions, %d bytes' % (sum(q[1] in unused for q in f), sum(v for q, v in f.items() if q[1] in unused)))
f = {q: v for q, v in f.items() if q[1] not in unused}
done = {int(l, 16) for n in ('checked', 'explored') for l in open(f'{r}/docs/{n}.txt') if l.strip()} # written by tools/check.sh and explore.py
for k in ('exe', 'game', 'fend'): print(k, 'functions', sum(1 for q in f if q[0] == k), 'bytes', sum(v for q, v in f.items() if q[0] == k))
# The front end's overlay functions are listed without the top bit.
d = [q for q in f if (q[1] & 0x1fffffff if q[0] == 'fend' and q[1] >= 0x80097f44 else q[1]) in done]
print('native and matching the original: %d of %d functions, %d of %d bytes (%.1f%%)' % (len(d), len(f), sum(f[q] for q in d), sum(f.values()), 100*sum(f[q] for q in d)/sum(f.values())))
# Native functions that wait for buttons or files cannot be compared call by call. These were played and their pictures compared.
p = {int(l.split()[0], 16) for l in open(f'{r}/docs/played.txt') if l.strip() and l[0] != '#'} - done
p = [q for q in f if (q[1] & 0x1fffffff if q[0] == 'fend' and q[1] >= 0x80097f44 else q[1]) in p]
print('native and only checked by playing: %d functions, %d bytes' % (len(p), sum(f[q] for q in p)))
# Their work is done by native code of another shape.
o = {int(l.split()[0], 16) for l in open(f'{r}/docs/replaced.txt') if l.strip() and l[0] != '#'}
o = [q for q in f if q[1] in o and q not in d and q not in p]
print('replaced by other native code: %d functions, %d bytes' % (len(o), sum(f[q] for q in o)))
left = [q for q in f if q not in d and q not in p and q not in o]
print('still original: %d functions, %d bytes:' % (len(left), sum(f[q] for q in left)), ' '.join('%08x' % q[1] for q in sorted(left, key=lambda q: q[1])))
