"""Contact sheet: sheet.py out.png columns files..."""
import sys
from PIL import Image, ImageDraw
import os
o, c, fs = sys.argv[1], int(sys.argv[2]), sys.argv[3:]
W, H = 320, 256; r = (len(fs) + c - 1) // c
s = Image.new('RGB', (W*c, H*r))
for i, f in enumerate(fs):
    m = Image.open(f).convert('RGB').resize((W, 240)); x, y = i % c * W, i // c * H
    s.paste(m, (x, y)); ImageDraw.Draw(s).text((x+4, y+242), os.path.basename(f), fill='yellow')
s.save(o)
