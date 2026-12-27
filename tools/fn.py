"""Print decompiled C for the functions containing the given addresses: fn.py game|fend addr..."""
import re, sys, os
d = os.path.join(os.path.dirname(__file__), '..', 'decomp', sys.argv[1])
fs = sorted((int(l.split('\t')[0], 16)) for l in open(d + '/functions.tsv'))
sym = {}
p = os.path.join(d, '..', 'symbols_psyq.tsv')
for l in open(p):
    a, n, *_ = l.split('\t'); sym.setdefault('FUN_' + a, n)
p = os.path.join(d, '..', '..', 'docs', 'symbols.tsv')
if os.path.exists(p):
    for l in open(p):
        if l.strip() and l[0] != '#': a, n, *_ = l.rstrip('\n').split('\t'); sym['FUN_' + a] = n
src = open(d + '/all.c').read().split('// ==== ')
src = {s[:8]: s[9:] for s in src if s}
for a in sys.argv[2:]:
    a = int(a, 16); f = max(x for x in fs if x <= a)
    t = re.sub(r'FUN_[0-9a-f]{8}', lambda m: sym.get(m.group(), m.group()), src['%08x' % f])
    print('// %08x' % f, re.sub(r'\n\s*\n+', '\n', t))
