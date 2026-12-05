"""Pack the exported map assets into the small set the replay viewer loads (public/replay-maps).

Reads the directory written by export_maps.py, export_terrain.py and export_airbase.py (.local/replay-maps)
and writes, per multiplayer map:

- map.json: scene name, map size, objectives (uid, name, outline in scene coordinates) and the startup layouts;
- minimap.jpg: the colored minimap composited over the same backdrop as the 3D export, cropped to the map
  and stored as grayscale (the terrain shader only reads its luminance);
- terrain-classes.png / .json: the terrain-class bake, unchanged, with only the fields the viewer reads;
- terrain-heights.bin / .json: the height grid from the terrain bake;
- terrain.glb for a full 3D scene, or buildings.glb from export_buildings.py over the baked heightfield.

Plus index.json listing the maps. Test_map has no colored minimap and is skipped.

    python tools/replay-maps/pack_maps.py --maps .local/replay-maps --out public/replay-maps
"""

import argparse
import json
import shutil
from pathlib import Path

from PIL import Image

BACKDROP = "#444b48"  # same as export_airbase.py
JPEG_QUALITY = 82


def write_json(path, value, indent=None):
    text = json.dumps(value, ensure_ascii=False, separators=(",", ":") if indent is None else None, indent=indent)
    path.write_text(text + "\n", encoding="utf-8")


def minimap(source, data, dest):
    width, height = data["mapSizeXZ"]
    (px, _, x0), (_, npx, y0) = data["worldXZToPixelRows"]
    # Map corners in pixels: west edge x = 0, north edge Unity z = height.
    box = (round(x0), round(npx * height + y0), round(px * width + x0), round(y0))
    with Image.open(source) as image:
        backdrop = Image.new("RGBA", image.size, BACKDROP)
        backdrop.alpha_composite(image.convert("RGBA"))
    backdrop.crop(box).convert("L").save(dest, quality=JPEG_QUALITY, optimize=True, progressive=True)


def layouts(data):
    found = {"matchmaking": data["startupLayouts"]["matchmaking"]["objectiveUids"]}
    for key, layout in data["startupLayouts"].get("autoByAlphaBravoPlayers", {}).items():
        found[key] = layout["objectiveUids"]
    return found


def pack(maps, out):
    out.mkdir(parents=True, exist_ok=True)
    index = []
    for entry in json.loads((maps / "index.json").read_bytes()):
        if entry["imageKind"] != "MinimapImageColored":
            continue
        source = maps / Path(entry["path"]).parent
        slug = source.name
        data = json.loads((source / "map.json").read_bytes())
        dest = out / slug
        dest.mkdir(exist_ok=True)
        width, height = data["mapSizeXZ"]
        heights = json.loads((source / "terrain-heights.json").read_bytes())
        classes = json.loads((source / "terrain-classes.json").read_bytes())
        glb = source / f"{slug}-lowpoly.glb"
        buildings = source / "buildings.glb"
        if not glb.is_file() and not buildings.is_file():
            raise FileNotFoundError(f"{data['sceneName']}: run export_buildings.py before packing")
        write_json(dest / "map.json", {
            "scene": data["sceneName"],
            "size": [width, height],
            # Scene coordinates are (Unity X, Unity Y, -Unity Z).
            "bounds": {"xmin": 0, "xmax": width, "zmin": -height, "zmax": 0},
            "objectives": [
                {"uid": z["uid"], "name": z["name"], "outline": [[round(x, 1), round(-zz, 1)] for x, zz in z["outlineXZ"]]}
                for z in data["objectives"]
            ],
            "layouts": layouts(data),
            "heights": {k: heights[k] for k in ("cols", "rows", "step", "origin", "scale")},
            "terrain": "terrain.glb" if glb.exists() else None,
            **({"roads": "roads.bin.gz"} if (dest / "roads.bin.gz").is_file() else {}),
            **({"buildings": buildings.name} if not glb.exists() else {}),
        })
        minimap(source / "minimap.png", data, dest / "minimap.jpg")
        shutil.copyfile(source / "terrain-classes.png", dest / "terrain-classes.png")
        write_json(dest / "terrain-classes.json", {k: classes[k] for k in ("scene", "size", "sceneToPixel")})
        shutil.copyfile(source / "terrain-heights.bin", dest / "terrain-heights.bin")
        if glb.exists():
            shutil.copyfile(glb, dest / "terrain.glb")
        else:
            shutil.copyfile(buildings, dest / buildings.name)
        index.append({"scene": data["sceneName"], "slug": slug, "size": [width, height], "terrain": glb.exists(),
                      "buildings": True})
    write_json(out / "index.json", sorted(index, key=lambda m: m["scene"]), indent=2)
    total = sum(f.stat().st_size for f in out.rglob("*") if f.is_file())
    print(f"packed {len(index)} maps into {out}: {total / 1e6:.1f} MB")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--maps", type=Path, default=Path(".local/replay-maps"))
    parser.add_argument("--out", type=Path, default=Path("public/replay-maps"))
    args = parser.parse_args()
    pack(args.maps, args.out)
