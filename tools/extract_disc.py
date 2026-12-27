"""Extract the ISO9660 filesystem of a MODE2/2352 PS1 track.

usage: extract_disc.py <track1.bin> <outdir>
Form 1 files are written as 2048-byte sectors. Files containing any Form 2
sector (XA audio / streamed video) are written as raw 2352-byte sectors, .xa
appended. manifest.tsv records path, lba, size, form2 sector count.
"""
import os, struct, sys
SEC = 2352
def main(img, out):
    f = open(img, 'rb'); total = os.path.getsize(img) // SEC
    def raw(l):
        f.seek(l * SEC); return f.read(SEC)
    def data(l, size):
        n = (size + 2047) // 2048
        f.seek(l * SEC); b = f.read(n * SEC)
        return b''.join(b[i*SEC+24:i*SEC+2072] for i in range(n))[:size]
    pvd = raw(16)[24:2072]
    assert pvd[1:6] == b'CD001', 'no ISO9660 volume'
    print('system', pvd[8:40].strip(), 'volume', pvd[40:72].strip(), 'date', pvd[813:829], 'sectors', total)
    root = os.path.abspath(out); rows = []
    def walk(l, size, path):
        d = data(l, size); p = 0
        while p < len(d):
            n = d[p]
            if n == 0:
                p = (p // 2048 + 1) * 2048; continue
            r = d[p:p+n]; p += n
            lba, = struct.unpack_from('<I', r, 2); sz, = struct.unpack_from('<I', r, 10)
            nm = r[33:33+r[32]]
            if nm in (b'\0', b'\1'): continue
            name = nm.decode('ascii').split(';')[0]
            full = path + '/' + name if path else name
            dst = os.path.abspath(os.path.join(root, full))
            assert dst.startswith(root + os.sep), 'unsafe path ' + full
            if r[25] & 2:
                os.makedirs(dst, exist_ok=True); walk(lba, sz, full); continue
            cnt = (sz + 2047) // 2048
            if lba + cnt > total:
                rows.append((full, lba, sz, 'outside-track')); continue
            f.seek(lba * SEC); b = f.read(cnt * SEC)
            f2 = sum(1 for i in range(cnt) if b[i*SEC+18] & 0x20)
            os.makedirs(os.path.dirname(dst), exist_ok=True)
            if f2: open(dst + '.xa', 'wb').write(b)
            else: open(dst, 'wb').write(b''.join(b[i*SEC+24:i*SEC+2072] for i in range(cnt))[:sz])
            rows.append((full, lba, sz, f2))
    walk(struct.unpack_from('<I', pvd, 158)[0], struct.unpack_from('<I', pvd, 166)[0], '')
    rows.sort(key=lambda r: r[1])
    with open(os.path.join(root, 'manifest.tsv'), 'w') as m:
        for r in rows: m.write('\t'.join(map(str, r)) + '\n')
    print(len(rows), 'files')
main(sys.argv[1], sys.argv[2])
