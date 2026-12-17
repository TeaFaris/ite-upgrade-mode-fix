"""draws tools/itefix.ico (the icon of the exe): the same red keyboard as the window icon in itefix.py.
    python3 tools/make_icon.py
"""
import os
from PIL import Image, ImageDraw

S = 256
img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
d = ImageDraw.Draw(img)
d.rounded_rectangle((8, 40, S - 8, S - 40), radius=28, fill="#c42b1c")
key, gap, top = 28, 10, 70
x0 = (S - 6 * key - 5 * gap) // 2
for row in range(2):
    for col in range(6):
        x = x0 + col * (key + gap)
        y = top + row * (key + gap)
        d.rounded_rectangle((x, y, x + key, y + key), radius=5, fill="#ffffff")
d.rounded_rectangle((66, top + 2 * (key + gap), S - 66, top + 2 * (key + gap) + key), radius=5, fill="#ffffff")
out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "itefix.ico")
img.save(out, sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
print(out)
