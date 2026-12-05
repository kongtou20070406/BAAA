"""Vectorize packed replay terrain classes into standalone, north-up SVG maps.

Install the optional exporter dependencies with: pip install rasterio shapely pillow
Run with --maps public/replay-maps (BA-Briefing: public/maps) --out <directory>.
"""

import argparse
import json
from pathlib import Path
from xml.etree import ElementTree as ET

import numpy as np
from PIL import Image
from rasterio.features import shapes
from shapely.geometry import shape


# Use the same class IDs as the replay renderer. Unclassified ground keeps the background color.
LAYERS = {2: ("forest", "#70816b"), 3: ("built", "#a59d91"), 4: ("water", "#7ca5af"),
          6: ("road", "#efeadc"), 8: ("runway", "#989da0")}


def ring_path(ring):
    points = list(ring.coords)[:-1]
    return "M" + " ".join(f"{x:g},{y:g}" for x, y in points) + "Z"


def export_map(entry, source, out, tolerance):
    with Image.open(source / "terrain-classes.png") as image:
        pixels = np.asarray(image.convert("L"))
    h, w = pixels.shape
    root = ET.Element("svg", xmlns="http://www.w3.org/2000/svg", viewBox=f"0 0 {w} {h}",
                      width=str(w), height=str(h))
    ET.SubElement(root, "title").text = entry["scene"]
    sx, sz = entry["size"]
    ET.SubElement(root, "desc").text = (f"Broken Arrow terrain classes. North up. Map {sx:g} × {sz:g} m. "
                                        f"Source resolution {sx/w:g} × {sz/h:g} m per pixel.")
    ET.SubElement(root, "rect", width=str(w), height=str(h), fill="#c9c6b4", id="ground")
    paths = {k: [] for k in LAYERS}
    for polygon, value in shapes(pixels, mask=np.isin(pixels, list(LAYERS))):
        geometry = shape(polygon).simplify(tolerance, preserve_topology=True)
        rings = [geometry.exterior, *geometry.interiors]
        paths[int(value)].append("".join(ring_path(ring) for ring in rings))
    for code, (name, color) in LAYERS.items():
        if paths[code]:
            group = ET.SubElement(root, "g", id=name, fill=color, attrib={"fill-rule": "evenodd"})
            for path in paths[code]:
                ET.SubElement(group, "path", d=path)
    ET.ElementTree(root).write(out, encoding="utf-8", xml_declaration=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--maps", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--tolerance", type=float, default=0.7,
                        help="Maximum outline simplification in source pixels; 0 keeps pixel edges exact")
    args = parser.parse_args()
    if not np.isfinite(args.tolerance) or args.tolerance < 0:
        parser.error("--tolerance must be a finite, non-negative number")
    args.out.mkdir(parents=True, exist_ok=True)
    for entry in json.loads((args.maps / "index.json").read_bytes()):
        target = args.out / (entry["slug"] + ".svg")
        export_map(entry, args.maps / entry["slug"], target, args.tolerance)
        print(f"{entry['scene']}: {target.stat().st_size:,} bytes", flush=True)
