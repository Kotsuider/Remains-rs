"""Compare isolated AIR captures with PIP_DUMP output. Requires Pillow."""
import argparse
from pathlib import Path
import zlib

from PIL import Image, ImageChops, ImageStat


def compare(lines, folder, page):
    size = (1200, 800)
    header, = [line.split() for line in lines if line.startswith(f"PAGE {page} ")]
    data = bytes.fromhex("".join(line.split()[2] for line in lines if line.startswith(f"PIX {page} ")))
    if len(data) != int(header[2]):
        raise ValueError(f"Incomplete page {page}")
    air = Image.frombytes("RGBA", size, zlib.decompress(data), "raw", "ARGB")
    rust = Image.frombytes("RGBa", size, (folder / f"pip{page}.rgba").read_bytes())
    # Compare on black. tiny-skia stores premultiplied channels, AIR returns straight ARGB.
    air = air.convert("RGBa")
    images = [Image.merge("RGB", image.split()[:3]) for image in (air, rust)]
    diff = ImageChops.difference(*images)
    maximum = ImageChops.lighter
    r, g, b = diff.split()
    hist = maximum(maximum(r, g), b).histogram()
    mae = sum(ImageStat.Stat(diff).mean) / 3
    print(f"{page}: mean absolute RGB error {mae:.3f}/255, max channel error >16: "
          f"{100 * sum(hist[17:]) / sum(hist):.2f}%")
    sheet = Image.new("RGB", (2400, 800))
    for i, image in enumerate(images):
        sheet.paste(image, (1200 * i, 0))
    sheet.save(folder / f"pair{page}.png")
    diff.save(folder / f"diff{page}.png")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    parser.add_argument("folder", type=Path)
    args = parser.parse_args()
    lines = args.log.read_text(encoding="utf-8").splitlines()
    for page in [5, 53, 6, 2]:
        compare(lines, args.folder, page)
