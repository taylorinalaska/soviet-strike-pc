"""How close the graphics card's picture is to the original one: python tools/fine_check.py <folder of pcrun with FINE=960x720>
Shrinks each fine picture (gNNNNNN.png) to 320 x 240 and prints the average difference (0 to 255), and the worst
block of 16 x 16 after averaging within blocks, which shows things missing or misplaced. Worst blocks first."""
import glob, os, sys
from PIL import Image, ImageChops, ImageStat
rows = []
for g in glob.glob(sys.argv[1] + '/**/g*.png', recursive=True):
    f = os.path.join(os.path.dirname(g), 'f' + os.path.basename(g)[1:])
    a, b = Image.open(g).convert('RGB'), Image.open(f).convert('RGB')
    w = a.height * 4 // 3; x = (a.width - w) // 2
    a = a.crop((x, 0, x + w, a.height)).resize((320, 240), Image.BOX)
    c = ImageChops.difference(a.resize((20, 15), Image.BOX), b.resize((20, 15), Image.BOX)).convert('L')
    worst = max((v, k) for k, v in enumerate(c.getdata()))
    rows.append((worst[0], (worst[1] % 20 * 16, worst[1] // 20 * 16), sum(ImageStat.Stat(ImageChops.difference(a, b)).mean) / 3, g))
rows.sort(reverse=True)
print(f'{len(rows)} pictures, average {sum(r[2] for r in rows) / len(rows):.2f}')
for w, at, d, g in rows[:int(sys.argv[2]) if len(sys.argv) > 2 else 12]: print(f'block {w} at {at}, all {d:.2f} {g}')
