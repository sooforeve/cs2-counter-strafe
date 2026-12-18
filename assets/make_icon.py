"""Generate the application icon (assets/icon.ico + assets/icon_preview.png).

Design: rounded dark-navy tile with two opposing counter-strafe arrows:
orange (forward) pointing right on top, cyan (reverse) pointing left below.
Run with Pillow + numpy installed.
"""
from pathlib import Path
import numpy as np
from PIL import Image, ImageDraw, ImageFilter

OUT = Path(__file__).resolve().parent
S = 1024          # design canvas
SS = 2            # supersampling factor
W = S * SS

def gmask():
    return Image.new("L", (W, W), 0)

# ---------- background tile ----------
top = np.array([34, 52, 80], dtype=np.float32)      # #223450
bottom = np.array([9, 16, 30], dtype=np.float32)    # #09101E
ramp = np.linspace(0.0, 1.0, W, dtype=np.float32)[:, None, None]
rgb = (top[None, None, :] * (1.0 - ramp) + bottom[None, None, :] * ramp)
bg = Image.fromarray(np.repeat(rgb, W, axis=1).astype(np.uint8), "RGB").convert("RGBA")

# soft coloured ambience: warm from the top-left, cool from the bottom-right
glow = Image.new("RGBA", (W, W), (0, 0, 0, 0))
gd = ImageDraw.Draw(glow)
gd.ellipse((-W * 0.25, -W * 0.30, W * 0.80, W * 0.55), fill=(255, 122, 40, 78))
gd.ellipse((W * 0.28, W * 0.50, W * 1.25, W * 1.25), fill=(30, 170, 255, 58))
glow = glow.filter(ImageFilter.GaussianBlur(W * 0.085))
bg = Image.alpha_composite(bg, glow)

# rounded-square silhouette
tile_mask = gmask()
d = ImageDraw.Draw(tile_mask)
d.rounded_rectangle((48 * SS, 48 * SS, (S - 48) * SS, (S - 48) * SS), radius=210 * SS, fill=255)
bg.putalpha(tile_mask)

# subtle rim light on the tile edge
rim = Image.new("RGBA", (W, W), (0, 0, 0, 0))
rd = ImageDraw.Draw(rim)
rd.rounded_rectangle((48 * SS, 48 * SS, (S - 48) * SS, (S - 48) * SS), radius=210 * SS, outline=(140, 190, 240, 72), width=10 * SS)
rim.putalpha(Image.composite(rim.getchannel("A"), gmask(), tile_mask))
bg = Image.alpha_composite(bg, rim)

# ---------- arrows ----------
Y_TOP, Y_BOT = 370, 654      # centres of the two arrows (roomy gap that stays visible at 16px)
T = 118                      # shaft thickness
H = 168                      # arrow-head half height
HEAD = 236                   # arrow-head length

def arrow_mask(y, thickness, half_h, head, pointing_right):
    m = gmask()
    dd = ImageDraw.Draw(m)
    # The shaft's rounded end sits fully inside the triangular head (its cap circle
    # clears the slanted edges), so nothing pokes out near the tip.
    if pointing_right:
        left, right, tip = 170, 763, 888
        dd.rounded_rectangle((left * SS, (y - thickness / 2) * SS, right * SS, (y + thickness / 2) * SS), radius=(thickness / 2) * SS, fill=255)
        dd.polygon([((tip - head) * SS, (y - half_h) * SS), (tip * SS, y * SS), ((tip - head) * SS, (y + half_h) * SS)], fill=255)
    else:
        left, right, tip = 1024 - 763, 1024 - 170, 1024 - 888
        dd.rounded_rectangle((left * SS, (y - thickness / 2) * SS, right * SS, (y + thickness / 2) * SS), radius=(thickness / 2) * SS, fill=255)
        dd.polygon([((tip + head) * SS, (y - half_h) * SS), (tip * SS, y * SS), ((tip + head) * SS, (y + half_h) * SS)], fill=255)
    return m

def paint(mask, c_top, c_bottom, glow_color):
    global bg
    # soft glow behind the glyph
    gm = mask.filter(ImageFilter.GaussianBlur(22 * SS))
    gcol = Image.new("RGBA", (W, W), glow_color + (0,))
    gcol.putalpha(gm.point(lambda v: int(v * 0.42)))
    bg = Image.alpha_composite(bg, gcol)
    # vertical gradient clipped by the glyph mask
    ct = np.array(c_top, dtype=np.float32)
    cb = np.array(c_bottom, dtype=np.float32)
    r = np.linspace(0.0, 1.0, W, dtype=np.float32)[:, None, None]
    arr = (ct[None, None, :] * (1.0 - r) + cb[None, None, :] * r)
    layer = Image.fromarray(np.repeat(arr, W, axis=1).astype(np.uint8), "RGB").convert("RGBA")
    layer.putalpha(mask)
    bg = Image.alpha_composite(bg, layer)

top_arrow = arrow_mask(Y_TOP, T, H, HEAD, True)
bot_arrow = arrow_mask(Y_BOT, T, H, HEAD, False)
# forward = warm amber/orange; reverse counter-strafe = cool cyan/blue
paint(top_arrow, (255, 186, 92), (255, 102, 24), (255, 120, 40))
paint(bot_arrow, (110, 238, 255), (24, 160, 255), (40, 180, 255))

# tiny centre mark: a white dot with orange/cyan halves is too fine for 16px, keep the two arrows clean
master = bg.resize((S, S), Image.LANCZOS)
master.save(OUT / "icon_preview.png")

# Windows icon: multi-resolution, PNG-compressed frames for 256px
sizes = [(16, 16), (20, 20), (24, 24), (32, 32), (40, 40), (48, 48), (64, 64), (128, 128), (256, 256)]
master.save(OUT / "icon.ico", format="ICO", sizes=sizes)

# Tray icon shown while the macro is paused: same artwork, desaturated and dimmed.
gray = master.convert("L").point(lambda v: int(v * 0.62)).convert("RGBA")
gray.putalpha(master.getchannel("A"))
gray.save(OUT / "icon_paused.ico", format="ICO", sizes=sizes)
print("icons written:", (OUT / "icon.ico").stat().st_size, (OUT / "icon_paused.ico").stat().st_size, "bytes")
