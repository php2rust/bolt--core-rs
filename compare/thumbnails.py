"""Compares the smaller copies of images of the port with those of PHP: the
status, the headers, the size and the pixels.

    python3 compare/thumbnails.py [--only TEXT] [--show N]

BOLT_PHP_FOLDER and BOLT_RUST_FOLDER are the folders of the two sites. The program
makes images in the folder `public/files/compared` of both and removes them at
its end. It needs Pillow, and a PHP with the extension GD for all formats.

A PNG file must have the same pixels as in PHP. The other formats lose data, and
the programs that write them are not the same, so only the average difference
of the pixels counts.
"""

import argparse
import concurrent.futures
import io
import os
import pathlib
import shutil
import sys
import urllib.error
import urllib.parse
import urllib.request

from PIL import Image, ImageChops, ImageDraw, ImageSequence, ImageStat

from signed_in import PHP, RUST

SITES = [pathlib.Path(os.environ[name]) for name in ("BOLT_PHP_FOLDER", "BOLT_RUST_FOLDER")]
FOLDER = "compared"
HEADERS = ["content-type", "cache-control"]
# The largest average difference of a channel, from 0 to 255.
ALLOWED = {"PNG": 0, "GIF": 12, "JPEG": 5, "WEBP": 12, "AVIF": 12}
KNOWN = {
    # GD keeps the transparency in 7 bits. The port sends an image that has the
    # right size already as it is.
    "0×0/compared/clear.png": "7 bits",
    # PHP fails for a name without an extension.
    "320×240/compared": "no extension",
}
SHAPES = [
    "320×240", "320x240", "100×100×80×crop", "100x100x80xcrop", "200×50×80×c", "50×200×70×crop",
    "120×90×80×max", "900×900×80×max", "120×90×80×m", "150×150×80×fill", "900×700×80×fill", "150×150×f",
    "77×133×80×stretch", "77×133×50×s", "77×133×n", "90×90×80×contain", "90×90×80×crop-top-left",
    "90×40×80×crop-bottom-right", "40×90×80×crop-left", "90×90×80×crop-top", "70×80×80×crop-25-75",
    "70×80×80×crop-25-75-2", "70×80×80×crop-0-100-1.5", "70×80×80×crop-101-5", "61×47×80×crop-33-66-1.1",
    "0×100", "100×0", "0×0", "100", "×100", "abc×def", "-5×100", "80×10000×80×crop", "100×100×crop",
    "100×100×0", "100×100×101", "100×100×80×files", "100×100×80×crop×files", "100×100×80×crop×theme",
    "100×100×80×crop×nowhere", "100×100×80×other", "300×200", "600×400×80×crop", "1×1×80×crop", "1.5×80",
]
FEW = ["320×240", "100×100×80×crop", "150×150×80×fill", "77×133×100×stretch", "120×90×80×max", "70×80×20×crop-25-75-2"]


def gradient(size, mode="RGBA"):
    """A picture with colours and shapes, and transparent parts."""
    width, height = size
    image = Image.new("RGBA", size)
    image.putdata([
        (x * 255 // width, y * 255 // height, (x * y) % 256, 255 if x < width // 2 else y * 255 // height)
        for y in range(height)
        for x in range(width)
    ])
    draw = ImageDraw.Draw(image)
    draw.ellipse((width // 4, height // 4, width // 2, height // 2), fill=(250, 40, 20, 255))
    draw.rectangle((width // 2, height // 2, width - 10, height - 10), fill=(0, 0, 0, 0))
    return image.convert(mode)


def turned(orientation):
    exif = Image.Exif()
    exif[0x0112] = orientation
    return {"exif": exif, "quality": 92}


def make(folder):
    """The originals."""
    folder.mkdir(parents=True)
    photo = Image.open(SITES[0] / "public/files/kittens.jpg").convert("RGB")
    small = photo.resize((640, 426))
    photo.save(folder / "photo.jpg", quality=90)
    small.convert("L").save(folder / "grey.jpg")
    small.convert("CMYK").save(folder / "cmyk.jpg")
    for orientation in range(1, 9):
        small.save(folder / f"turned{orientation}.jpeg", **turned(orientation))
    gradient((301, 199)).save(folder / "clear.png")
    gradient((301, 199), "RGB").save(folder / "opaque.png")
    gradient((120, 260), "L").save(folder / "grey.png")
    gradient((120, 260), "LA").save(folder / "greyclear.png")
    gradient((200, 100), "RGB").quantize(64).save(folder / "palette.png")
    gradient((200, 100), "RGB").quantize(64).save(folder / "key.png", transparency=3)
    gradient((200, 100), "RGB").convert("1").save(folder / "two.png")
    gradient((200, 100), "RGB").quantize(64).save(folder / "still.gif")
    gradient((200, 100)).save(folder / "clear.gif")
    steps = []
    for step in range(4):
        frame = gradient((160, 120), "RGB")
        ImageDraw.Draw(frame).rectangle((step * 30, 10, step * 30 + 20, 60), fill=(255, 255, 0))
        steps.append(frame)
    steps[0].save(folder / "moving.gif", save_all=True, append_images=steps[1:], duration=[100, 200, 300, 50], loop=0)
    small.save(folder / "photo.webp", quality=90)
    gradient((301, 199)).save(folder / "clear.webp", lossless=True)
    small.save(folder / "photo.avif", quality=80)
    gradient((300, 200)).save(folder / "clear.avif", quality=90)
    gradient((301, 199)).save(folder / "wrong name.jpg", format="PNG")
    (folder / "UPPER.PNG").write_bytes((folder / "clear.png").read_bytes())
    (folder / "drawing.svg").write_text('<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"/>\n')
    (folder / "broken.png").write_text("This is not an image.\n")
    (folder / "short.jpg").write_bytes((folder / "photo.jpg").read_bytes()[:300])
    (folder / "text.txt").write_text("text\n")
    (folder / "below").mkdir()
    gradient((60, 40)).save(folder / "below/ünï.png")


def cases():
    """The paths to ask for."""
    for shape in SHAPES:
        yield f"{shape}/{FOLDER}/clear.png"
    names = sorted(path.relative_to(SITES[0] / "public/files").as_posix() for path in (SITES[0] / "public/files" / FOLDER).rglob("*") if path.is_file())
    for name in names:
        for shape in FEW:
            yield f"{shape}/{name}"
    yield from [
        "320×240/none.png", "320×240/none.svg", f"320×240/{FOLDER}",
        f"320×240/clear.png?path={FOLDER}",
        f"320×240/{FOLDER}/clear.png?path=nowhere", f"320×240/{FOLDER}/clear.png?location=files",
        f"320×240/{FOLDER}/clear.png?location=themes", "320×240/kittens.jpg?path=../files",
    ]


def ask(server, path):
    path, _, query = path.partition("?")
    address = f"{server}/thumbs/{urllib.parse.quote(path)}" + (f"?{query}" if query else "")
    try:
        with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(address, timeout=60) as answer:
            return answer.status, answer.headers, answer.read()
    except urllib.error.HTTPError as error:
        return error.code, error.headers, error.read()


def difference(php, rust):
    """What is not the same in two files with an image."""
    if php[:5] == b"<svg " or rust[:5] == b"<svg ":
        return [] if php == rust else ["other contents"]
    old, new = Image.open(io.BytesIO(php)), Image.open(io.BytesIO(rust))
    if (old.format, old.size) != (new.format, new.size):
        return [f"image: PHP {old.format} {old.size}, port {new.format} {new.size}"]
    kind, found = old.format, []
    frames = [[(frame.convert("RGBA"), frame.info.get("duration")) for frame in ImageSequence.Iterator(image)] for image in (old, new)]
    if [time for _, time in frames[0]] != [time for _, time in frames[1]]:
        found.append(f"times: PHP {[time for _, time in frames[0]]}, port {[time for _, time in frames[1]]}")
    if old.info.get("loop") != new.info.get("loop"):
        found.append(f"loops: PHP {old.info.get('loop')}, port {new.info.get('loop')}")
    for number, ((first, _), (second, _)) in enumerate(zip(*frames)):
        # The colour of a transparent pixel does not count.
        shown = []
        for image in (first, second):
            ground = Image.new("RGBA", image.size, (255, 255, 255, 255))
            ground.alpha_composite(image)
            shown.append((ground.convert("RGB"), image.getchannel("A")))
        colours = ImageStat.Stat(ImageChops.difference(shown[0][0], shown[1][0]))
        alpha = ImageStat.Stat(ImageChops.difference(shown[0][1], shown[1][1]))
        average = max(colours.mean + alpha.mean)
        if average > ALLOWED[kind]:
            largest = max(high for _, high in colours.extrema + alpha.extrema)
            found.append(f"pixels of picture {number} ({kind}): average {average:.2f}, largest {largest}")
    return found


def compare(path):
    # The second time the image comes from the cache.
    old, new = ask(PHP, path), ask(RUST, path)
    again = ask(RUST, path)
    found = []
    if old[0] != new[0]:
        found.append(f"status: PHP {old[0]}, port {new[0]}")
    if (again[0], again[2]) != (new[0], new[2]) and new[0] == 200:
        found.append("the second answer is not the same")
    if found or old[0] != 200:
        return path, old[0], found
    for name in HEADERS:
        if old[1][name] != new[1][name]:
            found.append(f"{name}: PHP {old[1][name]!r}, port {new[1][name]!r}")
    return path, old[0], found + difference(old[2], new[2])


def clean():
    for site in SITES:
        shutil.rmtree(site / "public/files" / FOLDER, ignore_errors=True)
        for copies in (site / "public/thumbs").glob("*"):
            shutil.rmtree(copies / FOLDER, ignore_errors=True)
        for copies in (site / "var/cache").rglob(f"thumbnails/**/{FOLDER}"):
            shutil.rmtree(copies, ignore_errors=True)


def saved(site):
    """The copies in the public folder. Glide does not know the locations: PHP
    also writes copies for locations that do not have the image."""
    folder = site / "public/thumbs"
    return {path.relative_to(folder).as_posix() for path in folder.rglob(f"{FOLDER}/**/*") if path.is_file() and path.relative_to(folder).parts[0].endswith("_files")}


def main():
    parser = argparse.ArgumentParser(description=__doc__.partition("\n")[0])
    parser.add_argument("--only", default="", help="the cases with this text")
    parser.add_argument("--show", type=int, default=20, help="how many differences to show")
    options = parser.parse_args()
    clean()
    try:
        for site in SITES:
            make(site / "public/files" / FOLDER)
        paths = [path for path in cases() if options.only in path]
        with concurrent.futures.ThreadPoolExecutor(4) as pool:
            results = list(pool.map(compare, paths))
        different = [(path, found) for path, _, found in results if found and path not in KNOWN]
        for path, found in different[: options.show]:
            print(f"DIFFERENT {path}", *found, sep="\n    ")
        files = [saved(site) for site in SITES]
        for name in sorted(files[0] ^ files[1])[: options.show]:
            print(f"SAVED only by {'PHP' if name in files[0] else 'the port'}: {name}")
        refused = sum(status != 200 for _, status, _ in results)
        print(f"{len(results)} images compared, {refused} answers are errors, {len(different)} different, "
              f"{len(files[0] ^ files[1])} saved by only one")
    finally:
        clean()
    return bool(different or files[0] ^ files[1])


if __name__ == "__main__":
    sys.exit(main())
