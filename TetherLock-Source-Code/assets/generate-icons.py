"""Regenerates the TetherLock icons (requires Pillow)."""
from PIL import Image, ImageDraw
import pathlib
here = pathlib.Path(__file__).parent
def logo(dot=None):
    im = Image.new("RGBA", (1024, 1024)); d = ImageDraw.Draw(im)
    accent, ink = (76, 184, 255, 255), (21, 27, 37, 255)
    d.rounded_rectangle((32, 32, 992, 992), 220, fill=ink)
    d.arc((322, 150, 702, 570), 180, 360, fill=accent, width=92)
    for x in (322, 610): d.rectangle((x, 350, x + 92, 490), fill=accent)
    d.rounded_rectangle((232, 450, 792, 850), 90, fill=accent)
    d.ellipse((452, 560, 572, 680), fill=ink); d.rounded_rectangle((482, 630, 542, 760), 30, fill=ink)
    if dot: d.ellipse((560, 560, 1016, 1016), fill=dot, outline=ink, width=40)
    return im.resize((256, 256), Image.LANCZOS)
sizes = [(s, s) for s in (16, 20, 24, 32, 48, 64, 256)]
logo().save(here / "tetherlock.ico", sizes=sizes)
logo((46, 204, 113, 255)).save(here / "tetherlock-armed.ico", sizes=sizes)
logo((231, 76, 60, 255)).save(here / "tetherlock-disarmed.ico", sizes=sizes)
(here / "tetherlock-logo-64.rgba").write_bytes(logo().resize((64, 64), Image.LANCZOS).tobytes())
