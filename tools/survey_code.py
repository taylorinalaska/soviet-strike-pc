"""Survey BIOS calls, syscalls, COP2 commands and hardware registers used by the program images."""
import collections, struct, sys
B = 0x80010000; LIB = 0x8005b5fc; OV = 0x80097f44
for n in ('game', 'fend'):
    d = open(sys.argv[1] + '/%s.bin' % n, 'rb').read(); W = struct.unpack('<%dI' % (len(d)//4), d[:len(d)//4*4])
    lui = {}; bios = []; gte = collections.Counter(); io = collections.defaultdict(set); sysc = 0
    for i, w in enumerate(W):
        a = B + i*4; op = w >> 26; rs = w >> 21 & 31; rt = w >> 16 & 31; im = w & 0xffff
        if w == 0x01400008 and i and W[i-1] >> 16 in (0x240a, 0x340a):
            f = W[i+1]
            if f >> 16 in (0x2409, 0x3409): bios.append((W[i-1] & 0xff, f & 0xff, a - 4))
        if w == 0xc: sysc += 1
        if op == 0x12 and w >> 25 & 1 and (w & 0x3f) in (1,6,12,16,17,18,19,20,22,27,28,30,32,40,41,42,45,46,48,61,62,63): gte[(w & 0x3f, 'lib' if LIB <= a < 0x8007e800 else 'game')] += 1
        if op == 15: lui[rt] = (im, i)
        elif rs in lui and i - lui[rs][1] < 12 and lui[rs][0] in (0x1f80, 0xbf80) and op in (9, 13, 32, 33, 35, 36, 37, 40, 41, 43):
            io[im].add('lib' if LIB <= a < 0x8007e800 else 'game')
    print(n, 'BIOS', ' '.join('%X:%02X' % (t, f) for t, f, _ in sorted(set(bios))), 'syscalls', sysc)
    print(' GTE', {('%02x' % k[0], k[1]): v for k, v in sorted(gte.items())})
    print(' IO from game code', [hex(k) for k, v in sorted(io.items()) if 'game' in v])
