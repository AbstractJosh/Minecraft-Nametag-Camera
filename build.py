"""Build "Nametag Camera.exe": python build.py

Draws icon.ico if it's missing, runs PyInstaller (one folder, no console), then puts the face models,
your fonts/ and your people.json next to the exe. Output: dist/Nametag Camera/Nametag Camera.exe
"""

import shutil
import sys
from pathlib import Path

from PIL import Image, ImageDraw

HERE = Path(__file__).parent
ICON = HERE / "icon.ico"
APP = "Nametag Camera"


def make_icon(path=ICON):
    """Pixel-art empty avatar with a nametag above it, drawn on a 32x32 grid."""
    img = Image.new("RGBA", (32, 32))
    d = ImageDraw.Draw(img)
    avatar = (176, 186, 200, 255)
    d.rectangle((2, 2, 29, 10), fill=(24, 24, 28, 225))  # nametag background
    for x0, x1 in ((5, 8), (10, 12), (14, 18), (20, 22), (24, 26)):  # blocky "letters"
        d.rectangle((x0, 5, x1, 7), fill=(255, 255, 255, 255))
    d.ellipse((10, 13, 21, 24), fill=avatar)  # head
    d.ellipse((4, 25, 27, 42), fill=avatar)  # shoulders, cut off by the bottom edge
    sizes = [16, 24, 32, 48, 64, 128, 256]
    big = img.resize((256, 256), Image.NEAREST)  # keep the pixels crisp
    big.save(path, sizes=[(s, s) for s in sizes])
    return path


def build():
    import PyInstaller.__main__

    if not ICON.exists():
        make_icon()
    PyInstaller.__main__.run([
        "--noconfirm", "--windowed", "--name", APP, "--icon", str(ICON),
        "--add-data", f"{ICON};.", "--add-data", f"{HERE / 'ui'};ui",
        str(HERE / "nametag.py"),
    ])
    out = HERE / "dist" / APP
    for model in HERE.glob("*.onnx"):  # so the first launch doesn't have to download them
        shutil.copy2(model, out / model.name)
    if (HERE / "fonts").exists():
        shutil.copytree(HERE / "fonts", out / "fonts", dirs_exist_ok=True)
    if (HERE / "people.json").exists() and not (out / "people.json").exists():  # never overwrite saved people
        shutil.copy2(HERE / "people.json", out / "people.json")
    print(f"\nBuilt: {out / (APP + '.exe')}")


if __name__ == "__main__":
    make_icon() if "--icon" in sys.argv else build()
