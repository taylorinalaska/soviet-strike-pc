"""Photographs of a run on one sheet: python tools/photos.py <out.png> <columns> <width of each> <png>..."""
import sys
from PIL import Image
out, cols, wide, files = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4:]
pics = [Image.open(f).convert('RGB') for f in files]
high = max(p.height * wide // p.width for p in pics)
s = Image.new('RGB', (cols * wide, (len(pics) + cols - 1) // cols * high))
for i, p in enumerate(pics): s.paste(p.resize((wide, p.height * wide // p.width)), (i % cols * wide, i // cols * high))
s.save(out)
