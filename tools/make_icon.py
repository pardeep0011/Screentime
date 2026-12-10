"""Draws the Screen Time app icon: a macOS-style squircle in liquid glass.
Run:  python3 tools/make_icon.py     (needs Pillow + numpy)
Writes assets/icon.ico, assets/icon32.bgra, assets/icon16.bgra, assets/icon_preview.png
"""
import math, os
import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageChops

S = 1024
OUT = os.path.join(os.path.dirname(__file__), "..", "assets")
yy, xx = np.mgrid[0:S, 0:S].astype(np.float32)
cx = cy = (S - 1) / 2
nx, ny = (xx - cx) / (S / 2), (yy - cy) / (S / 2)

def to_img(a):  # float array HxWx4 (0..1) -> RGBA image
    return Image.fromarray((np.clip(a, 0, 1) * 255 + .5).astype(np.uint8), "RGBA")

# --- squircle mask (macOS-like superellipse) ---------------------------------
R = 0.94
f = (np.abs(nx / R) ** 5 + np.abs(ny / R) ** 5) ** (1 / 5)
edge = np.clip((1 - f) * (S / 2) * R * 1.0 + 0.5, 0, 1)  # ~1px AA edge
mask = Image.fromarray((edge * 255).astype(np.uint8), "L")

# --- deep glass background: violet -> blue -> cyan --------------------------
t = np.clip((nx * 0.55 + ny * 0.85) / 2 + 0.5, 0, 1)
c0, c1, c2 = np.array([76, 44, 214]), np.array([24, 104, 240]), np.array([0, 196, 240])
bg = np.where(t[..., None] < .55,
              c0 + (c1 - c0) * (t[..., None] / .55),
              c1 + (c2 - c1) * ((t[..., None] - .55) / .45)) / 255.0
bg = np.dstack([bg, np.ones((S, S), np.float32)])
base = to_img(bg)

# --- soft colored light orbs inside the glass --------------------------------
orbs = Image.new("RGBA", (S, S), (0, 0, 0, 0))
d = ImageDraw.Draw(orbs)
d.ellipse([60, 520, 620, 1080], fill=(255, 70, 160, 150))     # pink, lower left
d.ellipse([560, 20, 1060, 520], fill=(60, 255, 200, 110))     # mint, upper right
d.ellipse([300, 300, 760, 760], fill=(255, 190, 60, 60))      # warm center glow
orbs = orbs.filter(ImageFilter.GaussianBlur(130))
base = Image.alpha_composite(base, orbs)

# --- donut "screen time" ring in glass ---------------------------------------
SS = 2
ring = Image.new("RGBA", (S * SS, S * SS), (0, 0, 0, 0))
rd = ImageDraw.Draw(ring)
C = S * SS // 2
r_out, r_in = 335 * SS, 215 * SS
wid = r_out - r_in
mid = (r_out + r_in) // 2
cap = math.degrees((wid / 2) / mid)            # angle covered by a round end cap
segments = [  # nominal span (start deg, end deg) clockwise from 3 o'clock, with gaps between
    (-90, 6, (255, 255, 255)),
    (16, 96, (255, 214, 10)),
    (106, 176, (255, 80, 130)),
    (186, 262, (60, 235, 150)),
]
box = [C - r_out, C - r_out, C + r_out, C + r_out]   # arc width grows inward from this box
for a0, a1, col in segments:
    rd.arc(box, a0 + cap, a1 - cap, fill=col + (255,), width=wid)
    for a in (a0 + cap, a1 - cap):                    # round end caps
        x = C + mid * math.cos(math.radians(a)); y = C + mid * math.sin(math.radians(a))
        rd.ellipse([x - wid / 2, y - wid / 2, x + wid / 2, y + wid / 2], fill=col + (255,))
ring = ring.resize((S, S), Image.LANCZOS)
ring_a = ring.split()[3]

shadow = Image.new("RGBA", (S, S), (10, 10, 60, 0))
shadow.putalpha(ring_a.point(lambda v: int(v * 0.55)))
shadow = ImageChops.offset(shadow, 0, 26).filter(ImageFilter.GaussianBlur(26))
base = Image.alpha_composite(base, shadow)

glassy = ring.copy()
glassy.putalpha(ring_a.point(lambda v: int(v * 0.88)))      # slightly see-through
base = Image.alpha_composite(base, glassy)

# specular: bright top-lit gradient + crisp inner rim on the ring
grad = np.clip(1 - (yy / S) * 1.6, 0, 1) ** 1.4
hl = np.dstack([np.ones((S, S)), np.ones((S, S)), np.ones((S, S)), grad * 0.55]).astype(np.float32)
hl_img = to_img(hl); hl_img.putalpha(ImageChops.multiply(hl_img.split()[3], ring_a))
base = Image.alpha_composite(base, hl_img)
inner = ring_a.filter(ImageFilter.MinFilter(9))
rim = ImageChops.subtract(ring_a, inner)
rim_vert = np.clip(1 - (yy / S) * 1.3, 0.12, 1).astype(np.float32)
rim_img = Image.new("RGBA", (S, S), (255, 255, 255, 0))
rim_img.putalpha(ImageChops.multiply(rim, Image.fromarray((rim_vert * 200).astype(np.uint8), "L")))
base = Image.alpha_composite(base, rim_img)

# centre glass bead (like a lens)
bead = Image.new("RGBA", (S, S), (0, 0, 0, 0))
bd = ImageDraw.Draw(bead)
bd.ellipse([C // SS - 135, C // SS - 135, C // SS + 135, C // SS + 135], fill=(255, 255, 255, 46))
bd.ellipse([C // SS - 135, C // SS - 135, C // SS + 135, C // SS + 135], outline=(255, 255, 255, 120), width=5)
bd.ellipse([C // SS - 105, C // SS - 125, C // SS + 35, C // SS - 20], fill=(255, 255, 255, 70))
base = Image.alpha_composite(base, bead.filter(ImageFilter.GaussianBlur(1.2)))

# --- whole-icon glass: top gloss, edge rim light, bottom glow -----------------
gloss = Image.new("RGBA", (S, S), (0, 0, 0, 0))
gd = ImageDraw.Draw(gloss)
gd.ellipse([-120, -420, S + 120, 470], fill=(255, 255, 255, 105))
gloss = gloss.filter(ImageFilter.GaussianBlur(10))
base = Image.alpha_composite(base, gloss)

glow = np.clip((yy / S - 0.62) * 2.6, 0, 1) ** 2
bottom = np.dstack([np.full((S, S), .35), np.full((S, S), .85), np.ones((S, S)), glow * 0.38]).astype(np.float32)
base = Image.alpha_composite(base, to_img(bottom))

rim_in = np.clip((0.045 - (1 - f) ) / 0.045, 0, 1)  # thin band just inside the edge
rim_in = np.clip(1 - np.abs((1 - f) - 0.012) / 0.012, 0, 1)
vert = np.clip(1.05 - (yy / S) * 1.15, 0.18, 1)
rim_edge = np.dstack([np.ones((S, S)), np.ones((S, S)), np.ones((S, S)), rim_in * vert * 0.85]).astype(np.float32)
base = Image.alpha_composite(base, to_img(rim_edge))

base.putalpha(ImageChops.multiply(base.split()[3], mask))
icon = base

# --- write files --------------------------------------------------------------
os.makedirs(OUT, exist_ok=True)
sizes = [16, 24, 32, 48, 64, 128, 256]
imgs = {s: icon.resize((s, s), Image.LANCZOS) for s in sizes}
imgs[256].save(os.path.join(OUT, "icon.ico"), format="ICO", sizes=[(s, s) for s in sizes], append_images=[imgs[s] for s in sizes[:-1]])
for s in (16, 32):
    r, g, b, a = imgs[s].split()
    Image.merge("RGBA", (b, g, r, a)).save(os.path.join(OUT, f"_tmp{s}.png"))
    open(os.path.join(OUT, f"icon{s}.bgra"), "wb").write(Image.merge("RGBA", (b, g, r, a)).tobytes())
    os.remove(os.path.join(OUT, f"_tmp{s}.png"))
# preview on a neutral desktop-like background at a few sizes
prev = Image.new("RGBA", (860, 300), (58, 62, 74, 255))
x = 20
for s in (256, 128, 64, 32, 16):
    prev.alpha_composite(imgs[s], (x, 20 + (256 - s) // 2)); x += s + 24
prev.save(os.path.join(OUT, "icon_preview.png"))
print("icon written:", sorted(os.listdir(OUT)))
