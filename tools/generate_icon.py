"""Generate GK-Shot's shared raster, Windows icon, and source SVG (Pillow)."""
from pathlib import Path
from PIL import Image, ImageDraw

root = Path(__file__).resolve().parents[1]
out = root / "assets"
out.mkdir(exist_ok=True)
size = 1024
tile = Image.new("RGBA", (size, size))
mask = Image.new("L", tile.size)
ImageDraw.Draw(mask).rounded_rectangle((40, 40, 984, 984), radius=228, fill=255)
pixels = tile.load()
for y in range(size):
    for x in range(size):
        t = (x + y) / (size * 2)
        pixels[x, y] = (int(15 + 19*t), int(31 + 35*t), int(45 + 38*t), 255)
tile.putalpha(mask)
d = ImageDraw.Draw(tile)
mint = (130, 245, 206, 255)
# A bold G doubles as an open capture frame; the gold pixel is the shutter.
d.arc((238,238,786,786),start=45,end=315,fill=mint,width=88)
d.rounded_rectangle((507,476,788,564),radius=44,fill=mint)
d.rounded_rectangle((700,512,788,688),radius=44,fill=mint)
d.rounded_rectangle((683,233,807,357),radius=34,fill=(255,205,102,255))
image = tile.resize((512,512),Image.Resampling.LANCZOS)
image.save(out / "gk-shot.png")
image.save(out / "gk-shot.ico", sizes=[(16,16),(20,20),(24,24),(32,32),(48,48),(64,64),(128,128),(256,256)])
(out / "gk-shot.svg").write_text('''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024"><defs><linearGradient id="g" x2="1" y2="1"><stop stop-color="#0f1f2d"/><stop offset="1" stop-color="#224253"/></linearGradient></defs><rect x="40" y="40" width="944" height="944" rx="228" fill="url(#g)"/><path d="M706 318A274 274 0 1 0 706 706V520H551" stroke="#82f5ce" stroke-width="88" stroke-linecap="round" stroke-linejoin="round" fill="none"/><rect x="683" y="233" width="124" height="124" rx="34" fill="#ffcd66"/></svg>''',encoding="utf-8")
print(out / "gk-shot.ico")
