"""Match PsyQ SDK object signatures against a RAM image; write symbols.tsv (addr, name, lib, obj, versions)."""
import bisect, collections, glob, json, os, re, sys
image, sigdir, functions, out = sys.argv[1:5]
data = open(image, 'rb').read()[:0x6e800]; BASE = 0x80010000
vers = ['260','300','330','340','350','3610','3611']
hits = {}; perver = collections.Counter(); ambiguous = 0; cache = {}
for v in vers:
    for p in glob.glob(os.path.join(sigdir, v, '*.json')):
        lib = os.path.basename(p)[:-5]
        for o in json.load(open(p)):
            t = o.get('sig', '').split()
            fixed = [i for i, b in enumerate(t) if b != '??']
            if len(fixed) < 12: continue
            key = o['sig']
            if key not in cache:
                # anchor on the longest literal run, then verify the whole pattern
                best = cur = (0, 0); s = 0
                for i in range(len(t) + 1):
                    if i == len(t) or t[i] == '??':
                        if i - s > best[1]: best = (s, i - s)
                        s = i + 1
                lit = bytes(int(x, 16) for x in t[best[0]:best[0]+best[1]]); f = []; q = data.find(lit)
                chk = [(i, int(t[i], 16)) for i in fixed]
                while q >= 0:
                    a = q - best[0]
                    if a >= 0 and a % 4 == 0 and a + len(t) <= len(data) and all(data[a+i] == b for i, b in chk): f.append(a)
                    q = data.find(lit, q + 1)
                cache[key] = f
            f = cache[key]
            if len(f) > 1: ambiguous += 1
            if len(f) != 1: continue
            perver[v] += 1
            for l in o['labels']:
                if l['name'].startswith(('loc_', 'text_')): continue
                a = BASE + f[0] + l['offset']
                hits.setdefault((a, l['name']), [lib, o['name'], len(t), set()])[3].add(v)
print('objects matched once, by version:', dict(perver), 'ambiguous', ambiguous)
fs = [l.rstrip('\n').split('\t') for l in open(functions)]
size = {int(a, 16): int(n) for a, _, n, *_ in fs}
with open(out, 'w') as w:
    for (a, n), (lib, ob, ln, vs) in sorted(hits.items()):
        w.write('%08x\t%s\t%s\t%s\t%s\n' % (a, n, lib, ob, ','.join(sorted(vs))))
named = {a for a, _ in hits}
print('labels', len(hits), 'functions named', len(named & set(size)), 'of', len(size))
print('by lib', collections.Counter(h[0] for h in hits.values()).most_common())
lib_lo = min(named); print('named range %x..%x' % (lib_lo, max(named)))
print('unnamed functions below/above first named:', sum(a < lib_lo for a in size), sum(a > lib_lo and a not in named for a in size))
