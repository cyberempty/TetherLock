"""Regenerates the TetherLock icons (requires Pillow): white hexagon with a keyhole."""
from PIL import Image, ImageDraw
import pathlib
here = pathlib.Path(__file__).parent
def logo(dot=None):
    im = Image.new("RGBA", (1024, 1024)); d = ImageDraw.Draw(im)
    tile, edge, white, ring = (18, 19, 21, 255), (52, 55, 60, 255), (255, 255, 255, 255), (8, 9, 10, 255)
    d.rounded_rectangle((0, 0, 1023, 1023), 236, fill=edge)
    d.rounded_rectangle((20, 20, 1003, 1003), 216, fill=tile)
    # Coordinates on a 100-unit grid, shrunk a little towards the centre.
    def p(x, y): return ((8 + .84 * x) * 10.24, (8 + .84 * y) * 10.24)
    hexagon = [p(50, 10), p(85, 30), p(85, 70), p(50, 90), p(15, 70), p(15, 30)]
    d.line(hexagon + hexagon[:2], fill=white, width=64, joint="curve")
    d.ellipse((*p(40, 33), *p(60, 53)), fill=white)
    d.polygon([p(45, 48), p(55, 48), p(58, 70), p(42, 70)], fill=white)
    if dot: d.ellipse((625, 625, 1014, 1014), fill=dot, outline=ring, width=52)
    return im.resize((256, 256), Image.LANCZOS)
sizes = [(s, s) for s in (16, 20, 24, 32, 48, 64, 256)]
logo().save(here / "tetherlock.ico", sizes=sizes)
logo((47, 224, 122, 255)).save(here / "tetherlock-armed.ico", sizes=sizes)
logo((255, 77, 77, 255)).save(here / "tetherlock-disarmed.ico", sizes=sizes)
logo((255, 169, 77, 255)).save(here / "tetherlock-pending.ico", sizes=sizes)  # orange: in between, e.g. waiting for the key
(here / "tetherlock-logo-64.rgba").write_bytes(logo().resize((64, 64), Image.LANCZOS).tobytes())
