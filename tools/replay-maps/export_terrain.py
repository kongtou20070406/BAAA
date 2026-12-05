"""Export each multiplayer map's terrain bake: terrain classes (forest, road, water...) and a height grid.

The game keeps a per-map BakeTexture in MapSettings: an RGBAFloat texture, 3 m per pixel, covering exactly
MapSize. Its green channel times 30 is a small terrain class index (the replay renderer reads class 2 as
woodland to fade units under canopy); its red channel is the terrain height, Y = 1000 * R - 100
(docs/validation/replay-map-assets.md). Writes per map:

- terrain-classes.png (mode L, row 0 = north edge, cropped to the playable map dimensions) and terrain-classes.json
  with the class histogram;
- terrain-heights.bin and terrain-heights.json: heights every HEIGHT_STEP metres, box-filtered, as
  little-endian int16 decimetres; row 0 is the north edge (scene z = -MapSize.y), column 0 the west edge.
  Maps without a 3D export are drawn as a heightfield from this grid.
"""

import argparse
import json
import re
from pathlib import Path

import numpy as np
import UnityPy
from PIL import Image
from scipy.ndimage import map_coordinates, uniform_filter

HEIGHT_STEP = 30  # metres between height samples
BAKE_PIXEL = 3  # metres per BakeTexture pixel


def slug(scene):
    return re.sub(r"[^a-z0-9]+", "-", scene.lower()).strip("-")


def bake(texture):
    if texture.m_TextureFormat != 20:
        raise ValueError("Expected RGBAFloat terrain bake")
    raw = np.frombuffer(texture.get_image_data(), "<f4").reshape(texture.m_Height, texture.m_Width, 4)
    # Texture rows start at the south edge; flip so row 0 is north like the minimap.
    return raw[::-1]


def classes(raw):
    return (raw[:, :, 1] * 30).round().clip(0, 255).astype(np.uint8)


def heights(raw, size_xz):
    """Height grid nodes at x = 0, STEP, ..., MapSize.x and north to south every STEP metres."""
    height = raw[:, :, 0].astype(np.float64) * 1000 - 100
    if height.shape[1] * BAKE_PIXEL != size_xz[0] or height.shape[0] * BAKE_PIXEL != size_xz[1]:
        raise ValueError("BakeTexture does not cover MapSize at 3 m per pixel")
    smooth = uniform_filter(height, size=HEIGHT_STEP // BAKE_PIXEL, mode="nearest")
    cols, rows = int(size_xz[0] // HEIGHT_STEP) + 1, int(size_xz[1] // HEIGHT_STEP) + 1
    # Pixel centres sit at (i + 0.5) * 3 m; grid node k sits at k * STEP metres from the north-west corner.
    pr, pc = np.meshgrid(np.arange(rows) * HEIGHT_STEP / BAKE_PIXEL - 0.5, np.arange(cols) * HEIGHT_STEP / BAKE_PIXEL - 0.5, indexing="ij")
    grid = map_coordinates(smooth, [pr, pc], order=1, mode="nearest")
    return np.round(grid * 10).clip(-32768, 32767).astype("<i2")


def run(args):
    streams = args.game / "BrokenArrow_Data" / "StreamingAssets"
    bundles = streams / "aa" / "PC"
    scenes = {json.loads((p / "meta.json").read_bytes())["sceneName"] for p in (streams / "SharedMissions").glob("*_network")}
    done = []
    for path in sorted([*bundles.glob("mapsettings_assets_mapsettings*.bundle"), *bundles.glob("dlc_*_assets_all_*.bundle")]):
        env = UnityPy.load(str(path))
        for obj in env.objects:
            if obj.type.name != "MonoBehaviour" or obj.peek_name() not in scenes:
                continue
            config = obj.read_typetree()
            texture = config.get("BakeTexture", {}).get("m_PathID")
            if not texture:
                continue
            raw = bake(obj.assets_file.objects[texture].read())
            index = classes(raw)
            dest = args.out / slug(config["m_Name"])
            if not dest.is_dir():
                continue
            size_xz = [config["MapSize"]["x"], config["MapSize"]["y"]]
            grid = heights(raw, size_xz)
            (dest / "terrain-heights.bin").write_bytes(grid.tobytes())
            (dest / "terrain-heights.json").write_text(json.dumps({
                "scene": config["m_Name"], "cols": int(grid.shape[1]), "rows": int(grid.shape[0]), "step": HEIGHT_STEP,
                "origin": [0.0, -size_xz[1]], "scale": 0.1, "min": round(float(grid.min()) / 10, 1), "max": round(float(grid.max()) / 10, 1),
                "note": "int16 little-endian decimetres, row-major; row 0 is the north edge (scene z = origin[1]), column 0 the west edge (scene x = origin[0]). Scene z is -Unity z.",
            }, indent=2) + "\n", encoding="utf-8")
            Image.fromarray(index, "L").save(dest / "terrain-classes.png", optimize=True)
            values, counts = np.unique(index, return_counts=True)
            info = {
                "scene": config["m_Name"],
                "size": [int(index.shape[1]), int(index.shape[0])],
                "mapSizeXZ": size_xz,
                "classes": {str(int(v)): round(int(c) / index.size, 5) for v, c in zip(values, counts)},
                "sceneToPixel": [index.shape[1] / size_xz[0], 0, index.shape[0] / size_xz[1], index.shape[0]],
                "note": "Pixel (0, 0) is the north-west map corner. Unlike the square minimap sprite, the bake has no margins.",
            }
            (dest / "terrain-classes.json").write_text(json.dumps(info, indent=2) + "\n", encoding="utf-8")
            done.append(dest.name)
    print("terrain classes and heights", len(done), " ".join(done))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--game", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path, help="Directory created by export_maps.py")
    run(parser.parse_args())
