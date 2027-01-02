# Copyright (C) 2026 ItsAlphaNeon
# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Generate the Haze logo data from crates/ui/app/assets/logo/logo-*-lemon*.svg.

    python -m eng.scripts.assets.logo            (run from the repository root)
    python -m eng.scripts.assets.logo --rs       (logo.rs only: no Pillow needed)

Writes:
  crates/project/session/src/logo.rs    the full-colour logo's parts (the startup splash), those the Nightly logo has
                                   instead, and the greyscale mark (drawn in one tint), as absolute M/L/Q/C/Z path data
  crates/ui/app/assets/haze{,-nightly}.{ico,png,icns}  application icons from assets/icon
  crates/ui/app/assets/haze-desktop.{ico,png}  installer and desktop icons
  crates/ui/kit/icons/icon.png  the icon source for design tools
"""
import argparse
import os
import re
import xml.etree.ElementTree as ET

from eng.scripts.common.process import ROOT as WORKSPACE_ROOT
from eng.scripts.assets import tabler_icons as tg

ROOT = str(WORKSPACE_ROOT)
ASSETS = os.path.join(ROOT, "crates", "ui", "app", "assets")

# The full-colour logo's parts, back to front: constant name and the id of the path (or of its group) in the SVG.
PARTS = [("LABEL", "Label"), ("SHIMMER", "Shimmer"), ("RECORD", "Record"), ("CENTER", "Record_Center"), ("RIND", "Rind")]
SLICES = ["Slice_1", "Slice_2", "Slice_3", "Slice_4"]
# The parts only the Nightly logo has, or has differently; the rest it shares with the full-colour logo.
NIGHTLY_PARTS = [("NIGHTLY_CRATERS", "Craters"), ("NIGHTLY_RECORD", "Record"), ("NIGHTLY_STARS", "Stars")]
NIGHTLY_SHARED = ["Label", "Record_Center", "Rind"] + SLICES


def layers(svg):
    root = ET.parse(svg).getroot()
    vb = [float(v) for v in root.attrib["viewBox"].split()]
    style = "".join(e.text or "" for e in root.iter() if e.tag.endswith("style"))
    colors = dict(re.findall(r"\.([\w-]+)\{fill:(#[0-9a-fA-F]{6})\}", style))
    out = []
    for el in root.iter():
        if el.tag.endswith("path"):
            out.append((colors.get(el.attrib.get("class"), "#000000"), tg.convert(el.attrib["d"])))
    return vb, out


def parts_by_id(svg):
    """Path data by id: a path's own, or its group's when the path has none (the label)."""
    found = {}
    for el in ET.parse(svg).getroot().iter():
        if el.tag.endswith("path") and "id" in el.attrib:
            found[el.attrib["id"]] = el.attrib["d"]
        elif el.tag.endswith("g") and "id" in el.attrib:
            paths = [c for c in el if c.tag.endswith("path") and "id" not in c.attrib]
            if len(paths) == 1:
                found[el.attrib["id"]] = paths[0].attrib["d"]
    return found


def d_string(cmds):
    return " ".join(c[0] + "".join(" " + tg.fmt(v) for v in c[1:]) for c in cmds)


def write_rs():
    vb, grey = layers(os.path.join(ASSETS, "logo", "logo-greyscale-lemon.svg"))
    colour = parts_by_id(os.path.join(ASSETS, "logo", "logo-colored-lemon.svg"))
    d = {name: d_string(tg.convert(colour[sid])) for name, sid in PARTS}
    slices = [d_string(tg.convert(colour[sid])) for sid in SLICES]
    # The greyscale mark is the coloured one's shapes without the label and the shimmer.
    shared = [d["RECORD"], d["CENTER"], d["RIND"]] + slices
    assert [d_string(cmds) for _, cmds in grey] == shared, "the greyscale and full-colour logos differ in shape"
    nightly = parts_by_id(os.path.join(ASSETS, "logo", "logo-colored-lemon-nightly.svg"))
    for sid in NIGHTLY_SHARED:
        assert nightly[sid] == colour[sid], "the Nightly and full-colour logos differ in " + sid
    lines = tg.HEADER + [
        "//! Haze logo, generated from `assets/logo/logo-colored-lemon.svg` and `logo-greyscale-lemon.svg` by",
        "//! `eng/scripts/assets/logo.py`: do not edit. Absolute M/L/Q/C/Z path data in viewBox units.",
        "",
        "pub const VIEW_W: f32 = %s;" % tg.fmt(vb[2]),
        "pub const VIEW_H: f32 = %s;" % tg.fmt(vb[3]),
        "",
        "// The full-colour logo's parts, back to front (the startup splash). The greyscale mark is the same shapes without",
        "// the label and the shimmer seen through the record's two windows.",
    ]
    lines += ['pub const %s: &str = "%s";' % (name, d[name]) for name, _ in PARTS]
    lines.append("pub const SLICES: [&str; 4] = [")
    lines += ['    "%s",' % s for s in slices]
    lines += [
        "];",
        "",
        "// The Nightly logo's own parts (`logo-colored-lemon-nightly.svg`): the moon's craters on the label, the record",
        "// without its two windows, and the stars on it. The rest it shares with the full-colour logo.",
    ]
    lines += ['pub const %s: &str = "%s";' % (name, d_string(tg.convert(nightly[sid]))) for name, sid in NIGHTLY_PARTS]
    lines += [
        "",
        "/// The greyscale mark, drawn in one tint (`icons::logo`).",
        "pub const PATHS: &[&str] = &[RECORD, CENTER, RIND, SLICES[0], SLICES[1], SLICES[2], SLICES[3]];",
    ]
    with open(os.path.join(ROOT, "crates", "project", "session", "src", "logo.rs"), "w",
              encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")


def write_icons():
    import shutil
    from pathlib import Path

    from PIL import Image

    source = Path(ROOT) / "assets" / "icon"
    with Image.open(source / "haze-icon-1024.png") as image:
        icon = image.convert("RGBA")
    assets = Path(ASSETS)
    # Keep the supplied Windows icon and 256 px image for all distribution channels.
    for name in ("haze", "haze-nightly", "haze-desktop"):
        shutil.copyfile(source / "haze.ico", assets / f"{name}.ico")
        shutil.copyfile(source / "haze-icon-256.png", assets / f"{name}.png")
        if name != "haze-desktop":
            icon.save(assets / f"{name}.icns", format="ICNS")
    icon.resize((1500, 1500), Image.Resampling.LANCZOS).save(
        Path(ROOT) / "crates" / "ui" / "kit" / "icons" / "icon.png"
    )
    kit = Path(ROOT) / "crates" / "ui" / "kit" / "icons"
    shutil.copyfile(source / "haze-icon.psd", kit / "icon.psd")
    with Image.open(source / "haze-wordmark.png") as image:
        wordmark = image.convert("RGBA")
    lockup = Image.new("RGBA", (1500, 1500))
    lockup.alpha_composite(icon.resize((1100, 1100), Image.Resampling.LANCZOS), (200, 32))
    lockup.alpha_composite(wordmark, ((1500 - wordmark.width) // 2, 1167))
    lockup.save(kit / "icon-with-name.png")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rs", action="store_true", help="Generate only the Rust path data")
    args = parser.parse_args(argv)
    write_rs()
    if not args.rs:
        write_icons()


if __name__ == "__main__":
    main()
