"""Add new native functions to the comparison tables and docs/symbols.tsv. Args: module names in crates/strike/src.
A function is taken if its doc comment ends with (0xADDRESS) and it takes the surroundings `w` first."""
import re, sys, os
root = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
FEND = {'menu', 'pages', 'credits', 'saves', 'front'}  # their overlay addresses belong to the front end, listed without the top bit
lib = os.path.join(root, 'crates/strike/src/tables.rs'); s = open(lib, encoding='utf8').read()
sym = open(os.path.join(root, 'docs/symbols.tsv'), encoding='utf8').read()
tables = {'COMMON': [], 'GAME': [], 'FEND': []}
for m in sys.argv[1:]:
    src = open(os.path.join(root, f'crates/strike/src/{m}.rs'), encoding='utf8').read()
    for a, front, name, args, ret in re.findall(r'(0x8[0-9a-f]{7})( in the menus)?\)\n(?:#\[.*\]\n)?pub fn (\w+)\((.*?)\)( -> [^{]+)? \{', src):
        a = int(a, 16); t = 'COMMON'
        if a >= 0x80097f44: t = 'FEND' if m in FEND or front else 'GAME'
        if t == 'FEND': a &= 0x1fffffff
        if '0x%08x ' % a in s: continue
        n = len(re.findall(r'\w+: ', args)) - 1
        tables[t].append(f"    0x{a:08x} {m}::{name}({' '.join(map(str, range(n)))}) {'true' if ret else 'false'};\n")
        sym += f'{a:08x}\t{m}_{name}\n'
for t, lines in tables.items():
    i = s.index(f'macro_rules! {t.lower()}_table '); i = s.index('\n} } }\n', i) + 1
    s = s[:i] + ''.join(lines) + s[i:]; print(t, len(lines))
open(lib, 'w', encoding='utf8', newline='\n').write(s)
open(os.path.join(root, 'docs/symbols.tsv'), 'w', encoding='utf8', newline='\n').write(sym)
