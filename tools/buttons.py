#!/usr/bin/env -S uv run -q --script
# /// script
# requires-python = ">=3.12"
# dependencies = ["numpy", "opencv-python-headless", "pillow"]
# ///
"""Makes a port's list of the buttons in its game's pictures (its format: crates/render/src/buttons.rs), from its textures as PNGs.

Why: a game has thousands of textures and a few with buttons, and looking for those by their shape found 135 wrong ones of 168. What works
is to see them all on sheets once, point at the buttons, and let this find the boxes and the other languages.

FOLDER (or a pattern, quoted: 'tex/en-*') has what wii-formats' example `textures` or WII_DUMP_TEXTURES leave, in it or under it:
tex1_WxH[_m]_HASH[_PALETTE]_FORMAT.png. It is game data, and so is all that this makes but the list: none of it goes to a repository.

  buttons.py sheets OUT FOLDER [--listed LIST] [--least TEXELS] [--skip WxH,...]    OUT-0.png...: every texture not in LIST yet, each block
        of one with several palettes in the palette that shows the most of it: in one alone, four atlases of a game went unseen
  buttons.py zoom OUT.png FOLDER HASH,X,Y,W,H...      pieces of them, 8 times larger, with a line each 10 texels
  buttons.py boxes POINTS FOLDER LIST [--solid 110]   the list, from what was pointed at. POINTS: a line with the start of a HASH (and how many
        texels to leave round its pieces: 2), and under it BUTTON X,Y [shape|round|itself], for the piece at that point, or BUTTON =X,Y,W,H
  buttons.py language LIST FOLDER OTHER OUT [HAND]    the same buttons in the textures of another language (OTHER). Those that a text beside them
        moved are said, and go in HAND: HASH BUTTON X Y W H to put one, HASH take BUTTON X Y to take one away
  buttons.py named LIST FOLDER OUT                    the textures of LIST by the name each has there: with `$`, in the palette that shows its buttons best
  buttons.py diff OUT.png BEFORE AFTER...             pictures of the same names in several folders: only where they differ, side by side

Then `cargo run -p wii-render --example buttons -- LIST NAMED OUT`, with the folder that `named` left, shows what becomes of each.
"""

import argparse
import functools
import glob
import os
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import cv2
import numpy as np
from PIL import Image, ImageDraw

GROUND = (80, 112, 96)
PAGE = 2048  # texels a side: a larger page is shrunk by who looks at it
Key = tuple[str, str, str]  # size, hash and format: the texture, whatever its palette


def split(texture: str) -> tuple[Key, str] | None:
    """What a texture's name says: which it is, and its palette ("" if it has none). None for its smaller levels and for other names."""
    part = texture.removesuffix("_arb").replace("_m_", "_").split("_")
    if part[0] != "tex1" or len(part) not in (4, 5) or part[-1].startswith("mip"):
        return None
    return (part[1], part[2], part[-1]), part[3] if len(part) == 5 else ""


def textures(folder: str) -> dict[Key, dict[str, str]]:
    """Every texture there: its file in each palette."""
    found: dict[Key, dict[str, str]] = {}
    for file in sorted(glob.glob(f"{folder}/**/*.png", recursive=True)):
        if "$" not in Path(file).stem and (said := split(Path(file).stem)):  # (`$`: what `named` left)
            found.setdefault(said[0], {}).setdefault(said[1], file)
    return found


def size(key: Key) -> tuple[int, int]:
    width, height = key[0].split("x")
    return int(width), int(height)


def name(key: Key, palettes: dict[str, str]) -> str:
    return "_".join(["tex1", key[0], key[1], *([] if "" in palettes else ["$"]), key[2]])


def begins(found: dict[Key, dict[str, str]], start: str) -> Key:
    keys = [key for key in found if key[1].startswith(start)]
    if len(keys) != 1:
        sys.exit(f"{start}: {len(keys)} textures begin so{''.join(f'{chr(10)}  {" ".join(key)}' for key in keys)}")
    return keys[0]


def read_list(file: str) -> dict[Key, list[list[str]]]:
    out: dict[Key, list[list[str]]] = {}
    for line in Path(file).read_text().splitlines():
        words = line.split("#")[0].split()
        if len(words) == 1:
            if not (said := split(words[0])):
                sys.exit(f"{file}: {words[0]} is no texture's name")
            spots = out.setdefault(said[0], [])
        elif words:
            spots.append(words)
    return out


def write_list(file: str, found: dict[Key, dict[str, str]], spots: dict[Key, list]) -> None:
    spots = {key: buttons for key, buttons in spots.items() if buttons}  # (a texture with none makes the port refuse the list)
    with open(file, "w") as out:
        out.write("# The game's textures that show buttons, and where (recomp-wii, crates/render/src/buttons.rs).\n")
        for key, buttons in spots.items():
            lines = dict.fromkeys(" ".join(map(str, button)) for button in buttons)
            out.write("\n" + "\n".join([name(key, found[key]), *lines]) + "\n")
    print(f"{file}: {len(spots)} textures, {sum(map(len, spots.values()))} buttons")


def by_hand(key: Key, box: list[str], line: str) -> tuple[int, int, int, int]:
    """A box written by hand, which has to be one that the port takes: 3 texels a side or more, and all of it on the texture."""
    width, height = size(key)
    if len(box) == 4 and all(number.isdigit() for number in box):
        x, y, w, h = map(int, box)
        if min(w, h) >= 3 and x + w <= width and y + h <= height:
            return x, y, w, h
    sys.exit(f"{key[1][:6]}: X,Y,W,H of 3 texels a side or more, on its {key[0]}: {line}")


def detail(piece: np.ndarray) -> float:
    """How much is drawn in what is solid of a piece: a flat colour has none, however bright."""
    solid = piece[..., 3] > 110
    return float(piece[..., :3][solid].std(axis=0).mean()) if solid.any() else 0.0


def rgba(file: str) -> np.ndarray:
    return np.array(Image.open(file).convert("RGBA")).astype(float)


def best_blocks(item: tuple[Key, dict[str, str]]) -> tuple[Key, int, np.ndarray]:
    """A texture on the ground, each block of it in the palette that shows the most there."""
    key, palettes = item
    (width, height), block = size(key), 32
    out, best = np.zeros((height, width, 3)), np.full((height // block + 1, width // block + 1), -1.0)
    for file in palettes.values():
        picture = rgba(file)
        if picture.shape[:2] != (height, width):
            continue
        alpha = picture[..., 3:] / 255
        laid = picture[..., :3] * alpha + np.array(GROUND) * (1 - alpha)
        for y in range(0, height, block):
            for x in range(0, width, block):
                solid, piece = alpha[y : y + block, x : x + block].mean(), laid[y : y + block, x : x + block]
                shown = (1 - abs(solid - 0.5)) * 20 + piece.std() * (0.3 if solid > 0.97 else 1)
                if shown > best[y // block, x // block]:
                    best[y // block, x // block] = shown
                    out[y : y + block, x : x + block] = piece
    return key, len(palettes), out.astype("uint8")


def sheets(args: argparse.Namespace) -> None:
    listed = read_list(args.listed) if args.listed else {}
    skipped = set(args.skip.split(","))
    todo = [(k, p) for k, p in textures(args.folder).items() if k not in listed and k[0] not in skipped and np.prod(size(k)) >= args.least]
    with ProcessPoolExecutor(max(1, (os.cpu_count() or 2) // 2)) as pool:
        made = sorted(pool.map(best_blocks, todo, chunksize=4), key=lambda m: -m[2].shape[0])
    x = y = row = pages = 0
    page = Image.new("RGB", (PAGE, PAGE))
    for key, palettes, picture in made:
        height, width = picture.shape[:2]
        if x + width > PAGE:
            x, y, row = 0, y + row, 0
        if y + height > PAGE:
            page.save(f"{args.out}-{pages}.png")
            page, pages, x, y, row = Image.new("RGB", (PAGE, PAGE)), pages + 1, 0, 0, 0
        page.paste(Image.fromarray(picture), (x, y))
        draw = ImageDraw.Draw(page)
        draw.text((x + 3, y + 3), f"{key[1][:6]} x{palettes}", fill="yellow")
        draw.rectangle((x, y, x + width - 1, y + height - 1), outline="yellow")
        x, row = x + width, max(row, height)
    page.save(f"{args.out}-{pages}.png")
    while (old := Path(f"{args.out}-{(pages := pages + 1)}.png")).exists():  # (of a longer run before)
        old.unlink()
    print(f"{len(made)} textures on sheets {args.out}-*.png")


def zoom(args: argparse.Namespace) -> None:
    found, rows = textures(args.folder), []
    for piece in args.pieces:
        start, *box = piece.split(",")
        x, y, w, h = map(int, box)

        def shown(cut: Image.Image) -> float:
            texels = np.array(cut).astype(float)
            return detail(texels) - 300 * abs((texels[..., 3] > 110).mean() - 0.45)

        cuts = [Image.open(f).convert("RGBA").crop((x, y, x + w, y + h)) for f in found[begins(found, start)].values()]
        best, ground = max(cuts, key=shown), Image.new("RGB", (w, h), GROUND)
        ground.paste(best, (0, 0), best)
        large = ground.resize((w * 8, h * 8), Image.Resampling.NEAREST)
        draw = ImageDraw.Draw(large)
        for i in range(-x % 10, w, 10):
            draw.line((i * 8, 0, i * 8, h * 8), fill="cyan" if (x + i) % 50 == 0 else "red")
        for i in range(-y % 10, h, 10):
            draw.line((0, i * 8, w * 8, i * 8), fill="cyan" if (y + i) % 50 == 0 else "red")
        draw.text((2, 2), piece, fill="yellow")
        rows.append(large)
    sheet, y = Image.new("RGB", (max(r.width for r in rows), sum(r.height + 6 for r in rows))), 0
    for row in rows:
        sheet.paste(row, (0, y))
        y += row.height + 6
    sheet.save(args.out)
    print(args.out, sheet.size)


def boxes(args: argparse.Namespace) -> None:
    found, out = textures(args.folder), {}
    for line in Path(args.points).read_text().splitlines():
        words = line.split("#")[0].split()
        if not words:
            continue
        if "," not in line.split("#")[0]:
            key, room = begins(found, words[0]), int(words[1]) if len(words) > 1 else 2
            # Of the palettes, one that leaves the most texels see-through: the others are for other pieces
            alpha = min((rgba(f)[..., 3] for f in found[key].values()), key=lambda a: abs((a > args.solid).mean() - 0.35))
            _, label, stats, _ = cv2.connectedComponentsWithStats((alpha > args.solid).astype("uint8"), connectivity=8)
            spots = out.setdefault(key, [])
            continue
        button, where, *more = words
        if where.startswith("="):
            x, y, w, h = by_hand(key, where[1:].split(","), line)
        else:
            px, py = map(int, where.split(","))
            if not (0 <= px < size(key)[0] and 0 <= py < size(key)[1]):
                sys.exit(f"{key[1][:6]}: not on its {key[0]}: {line}")
            piece = label[py, px]
            if piece == 0:
                near = label[max(0, py - 12) : py + 13, max(0, px - 12) : px + 13]
                if not near.any():
                    sys.exit(f"{key[1][:6]}: nothing at {where}")
                piece = np.bincount(near[near > 0]).argmax()
            x, y, w, h = (int(v) for v in stats[piece][:4])
            x, y, w, h = x - room, y - room, w + 2 * room, h + 2 * room
        left, top, (width, height) = max(0, x), max(0, y), size(key)
        spots.append((button, left, top, min(width, x + w) - left, min(height, y + h) - top, *more))
    for key in (key for key, spots in out.items() if not spots):
        print(f"{key[1][:6]}: no button under it, so it is left out")
    write_list(args.list, found, out)


@functools.lru_cache(100)
def grey(file: str) -> np.ndarray:
    texels = rgba(file).astype(np.float32)
    light = texels[..., 0] * 0.5 + texels[..., 1] * 0.3 + texels[..., 2] * 0.2
    return (light * (texels[..., 3] / 255) * 0.7 + texels[..., 3] * 0.3).astype(np.float32)


def elsewhere(job: tuple) -> tuple[dict[Key, list], list[str]]:
    """The buttons of a texture in those of the same size of another language, by their own texels in a palette both have."""
    key, spots, mine, others = job
    cv2.setNumThreads(1)
    found: dict[Key, list] = {}
    lost = []
    for button, *numbers in spots:
        x, y, w, h = map(int, numbers[:4])
        best = []
        # One palette for all, the one that shows it most: in a poorer one of its own, a wrong texture beat the right one (3 of 56 buttons)
        shared = [p for p in mine if any(p in palettes for palettes in others.values())]
        palette = max(shared, key=lambda p: grey(mine[p])[y : y + h, x : x + w].std(), default=None)
        for other, palettes in others.items():
            if palette not in palettes:
                continue
            off = cv2.matchTemplate(grey(palettes[palette]), grey(mine[palette])[y : y + h, x : x + w], cv2.TM_SQDIFF) / (w * h)
            # Several alike (a row of the same A): the nearest to where it was
            ys, xs = np.nonzero(off <= off.min() + 2)
            near = np.argmin(abs(ys - y) + abs(xs - x))
            best.append((float(off.min()), other, int(xs[near]), int(ys[near])))
        what = f"{key[1][:6]} {button} {x} {y} {w} {h}"
        if not best or min(best)[0] > 60:
            lost.append(f"{what}: not found")
            continue
        best.sort()
        off, other, there_x, there_y = best[0]
        if off > 3:
            lost.append(f"{what}: look at {other[1][:6]} {there_x} {there_y} (off by {off:.0f})")
        if alike := [b[1][1][:6] for b in best[1:] if b[0] <= off + 2]:
            lost.append(f"{what}: put in {other[1][:6]}, and it is the same in {' '.join(alike)}")
        found.setdefault(other, []).append((button, there_x, there_y, w, h, *numbers[4:]))
    return found, lost


def language(args: argparse.Namespace) -> None:
    mine, theirs, out = textures(args.folder), textures(args.other), {}
    jobs = []
    for key, spots in read_list(args.list).items():
        if key not in mine:
            print(f"{' '.join(key)}: not in {args.folder}")
        elif key not in theirs:  # (the same texture serves both)
            others = {k: p for k, p in theirs.items() if k[0] == key[0] and k[2] == key[2] and k not in mine}
            jobs.append((key, spots, mine[key], others))
    with ProcessPoolExecutor(max(1, (os.cpu_count() or 2) // 2)) as pool:
        for found, lost in pool.map(elsewhere, jobs):
            print("\n".join(lost), end="\n" if lost else "")
            for key, spots in found.items():
                out.setdefault(key, []).extend(spots)
    for line in Path(args.hand).read_text().splitlines() if args.hand else []:
        if words := line.split("#")[0].split():
            spots = out.setdefault(key := begins(theirs, words[0]), [])
            if words[1:2] == ["take"] and len(words) == 5 and words[3].isdigit() and words[4].isdigit():
                left = [s for s in spots if s[:3] != (words[2], int(words[3]), int(words[4]))]
                if len(left) == len(spots):
                    print(f"{args.hand}: nothing to take: {line}")
                spots[:] = left
            elif len(words) < 6 or words[1] == "take":
                sys.exit(f"{args.hand}: neither HASH BUTTON X Y W H nor HASH take BUTTON X Y: {line}")
            else:
                spots.append((words[1], *by_hand(key, words[2:6], line), *words[6:]))
    write_list(args.out, theirs, out)


def named(args: argparse.Namespace) -> None:
    found = textures(args.folder)
    Path(args.out).mkdir(parents=True, exist_ok=True)
    listed = read_list(args.list)
    for line in Path(args.list).read_text().splitlines():
        if len(words := line.split("#")[0].split()) != 1:
            continue
        key, palette = split(words[0])
        if key not in found or palette not in ("$", *found[key]):
            print(f"{words[0]}: not in {args.folder}")
            continue

        def shown(file: str, spots=listed[key]) -> float:
            texels, total = rgba(file), 0.0
            for _, *numbers in spots:
                x, y, w, h = map(int, numbers[:4])
                piece = texels[y : y + h, x : x + w]
                total += min(detail(piece), 70) - 150 * abs((piece[..., 3] > 110).mean() - 0.75)
            return total

        best = max(found[key].values(), key=shown) if palette == "$" else found[key][palette]
        Image.open(best).save(Path(args.out) / f"{words[0]}.png")
    print(args.out)


def laid(file: Path) -> np.ndarray | None:
    """A picture on the ground colour, so that a change in what is see-through is seen too."""
    if (picture := cv2.imread(str(file), cv2.IMREAD_UNCHANGED)) is None or picture.ndim == 2 or picture.shape[2] == 3:
        return cv2.imread(str(file))
    alpha = picture[..., 3:] / 255
    return (picture[..., :3] * alpha + np.array(GROUND[::-1]) * (1 - alpha)).astype("uint8")


def diff(args: argparse.Namespace) -> None:
    folders = [Path(args.before), *map(Path, args.after)]
    names = sorted(set.intersection(*({f.name for f in folder.glob("*.png")} for folder in folders)))
    same, tiles = 0, []
    for file in names:
        pictures = [laid(folder / file) for folder in folders]
        if any(p is None or p.shape != pictures[0].shape for p in pictures):
            print(file, "is not of one size")
            continue
        changed = np.max([np.abs(p.astype(int) - pictures[0]).max(2) for p in pictures[1:]], 0) > 12
        if not changed.any():
            same += 1
            continue
        _, _, stats, _ = cv2.connectedComponentsWithStats(cv2.dilate(changed.astype("uint8"), np.ones((25, 25))))
        for x, y, w, h, _ in stats[1:]:
            cuts = [p[max(0, y - 6) : y + h + 6, max(0, x - 6) : x + w + 6] for p in pictures]
            row = np.hstack([cv2.copyMakeBorder(c, 0, 0, 0, 4, cv2.BORDER_CONSTANT) for c in cuts])
            scale = min(1, 460 / row.shape[1], 200 / row.shape[0])
            row = cv2.resize(row, None, fx=scale, fy=scale, interpolation=cv2.INTER_AREA)
            tile = np.zeros((row.shape[0] + 14, 466, 3), "uint8")
            tile[14:, : row.shape[1]] = row
            cv2.putText(tile, f"{file[:-4]} {x},{y} {w}x{h}", (0, 11), 0, 0.4, (0, 255, 255))
            tiles.append(tile)
    columns: list[list[np.ndarray]] = [[], [], [], []]
    for tile in tiles:
        min(columns, key=lambda c: sum(t.shape[0] for t in c)).append(tile)
    sheet = np.zeros((max(1, *(sum(t.shape[0] for t in c) for c in columns)), 4 * 466, 3), "uint8")
    for at, column in enumerate(columns):
        y = 0
        for tile in column:
            sheet[y : y + tile.shape[0], at * 466 : (at + 1) * 466] = tile
            y += tile.shape[0]
    cv2.imwrite(args.out, sheet)
    print(f"{len(names)} pictures, {same} the same, {len(tiles)} places that are not: {args.out}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(required=True, metavar="COMMAND")

    def command(run, *names: str) -> argparse.ArgumentParser:
        made = commands.add_parser(run.__name__)
        for argument in names:
            made.add_argument(argument.rstrip("+?"), nargs=argument[-1] if argument[-1] in "+?" else None)
        made.set_defaults(run=run)
        return made

    seen = command(sheets, "out", "folder")
    seen.add_argument("--listed")
    seen.add_argument("--least", type=int, default=16 * 16)
    seen.add_argument("--skip", default="")
    command(zoom, "out", "folder", "pieces+")
    command(boxes, "points", "folder", "list").add_argument("--solid", type=int, default=110)
    command(language, "list", "folder", "other", "out", "hand?")
    command(named, "list", "folder", "out")
    command(diff, "out", "before", "after+")
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
