"""Export installed Broken Arrow multiplayer minimaps and authored zone geometry."""

import argparse
import base64
import gc
import hashlib
import json
import math
import re
import sys
import zipfile
from pathlib import Path

import numpy as np
import UnityPy
from PIL import Image, ImageDraw, ImageFont
from scipy.spatial.transform import Rotation
from layouts import startup_layouts


def write_json(path, value):
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False, allow_nan=False) + "\n", encoding="utf-8")


def slug(scene):
    return re.sub(r"[^a-z0-9]+", "-", scene.lower()).strip("-")


def components(value, axes):
    return [value[axis] for axis in axes]


def geometry(obj, shape, project):
    center = components(obj["pos"], "XYZ")
    scale = components(obj["scale"], "XYZ")
    quat = components(obj["rotate"], "XYZW") if "rotate" in obj else [0, 0, 0, 1]
    if shape == "Box":
        unit = [(-1, -1), (1, -1), (1, 1), (-1, 1)]
    elif shape == "Circle":
        unit = [(math.cos(a), math.sin(a)) for a in np.arange(64) * (2 * math.pi / 64)]
    else:
        raise ValueError(f"Unknown zone shape {shape}")
    local = [[x * scale[0] / 2, 0, z * scale[2] / 2] for x, z in unit]
    xyz = Rotation.from_quat(quat).apply(local) + center
    ring = xyz[:, [0, 2]].tolist()
    return {
        "uid": obj["_uid"], "name": obj["_dname"], "shape": shape,
        "centerXYZ": center, "scaleXYZ": scale, "rotationXYZW": quat,
        "outlineXZ": ring, "outlinePixels": [project(x, z) for x, z in ring],
        "centerPixels": project(center[0], center[2]),
    }


def scenario(mission, decode, project):
    meta = json.loads((mission / "meta.json").read_bytes())
    archive = next(mission.glob("*.bascr"))
    with zipfile.ZipFile(archive) as source:
        head, objects, graph = [decode(source.read(name + ".bam")) for name in ("head", "objects", "nodes")]
    if head["map"] != meta["sceneName"]:
        raise ValueError(f"Scene mismatch in {archive}")
    zones, areas = [], []
    for obj in objects:
        if obj["_type"] == 7:
            areas.append(geometry(obj, "Box", project))
        if obj["_type"] != 15:
            continue
        zone = geometry(obj, {0: "Box", 1: "Circle"}[obj["zoneType"]], project)
        zone.update(label=obj["hudText"] or obj["_dname"], icon=obj["ZoneIcon"], zoneType=obj["zoneType"],
                    visibleOnLoad=obj["ozVisible"], captureReady=obj["capReady"],
                    captureSeconds=obj["capTime"])
        zones.append(zone)
    return {
        "sceneName": head["map"], "scenario": head["name"], "missionSha256": hashlib.sha256(archive.read_bytes()).hexdigest(),
        "initialPlayableZoneUid": head["spz"], "playableZones": areas, "objectives": zones,
        "teamUids": [o["_uid"] for o in sorted((o for o in objects if o["_type"] == 3 and o.get("teamSide") in (0, 1)),
                                               key=lambda o: o["teamSide"])],
        "lobbySizeOptions": [option for option in meta.get("pblOpt", []) if option["name"] == "ui_lobby_Size_Title"],
    }, graph


def preview(base, data):
    image = Image.new("RGBA", base.size, (49, 55, 56, 255))
    image.alpha_composite(base.convert("RGBA"))
    layer = Image.new("RGBA", base.size)
    draw = ImageDraw.Draw(layer)
    for area in data["playableZones"]:
        if area["uid"] == data["initialPlayableZoneUid"]:
            draw.polygon([tuple(p) for p in area["outlinePixels"]], outline=(205, 213, 212, 145), width=2)
    for zone in data["objectives"]:
        draw.polygon([tuple(p) for p in zone["outlinePixels"]], fill=(255, 184, 64, 65),
                     outline=(255, 201, 99, 255), width=3)
    image.alpha_composite(layer)
    draw = ImageDraw.Draw(image)
    font = ImageFont.load_default(size=17)
    for zone in data["objectives"]:
        x, y = zone["centerPixels"]
        top = min(p[1] for p in zone["outlinePixels"])
        draw.text((x, top - 3), zone["label"], anchor="mb", font=font,
                  fill="#fff4ce", stroke_width=2, stroke_fill="#202626")
    return image.convert("RGB")


def sprite_image(obj):
    sprite = obj.read()
    texture = sprite.m_RD.texture.deref().read()
    if (sprite.m_Rect.width, sprite.m_Rect.height) != (texture.m_Width, texture.m_Height):
        return sprite.image.convert("RGBA")
    return texture.image.convert("RGBA")


def baked_image(texture):
    if texture.m_TextureFormat != 20:
        raise ValueError("Expected RGBAFloat terrain bake")
    raw = np.frombuffer(texture.get_image_data(), "<f4").reshape(texture.m_Height, texture.m_Width, 4)
    classes = (raw[::-1, :, 1] * 30).round().astype(int)
    palette = np.full((256, 3), [78, 83, 80], dtype=np.uint8)
    for key, rgb in {1: (65, 72, 65), 2: (59, 85, 55), 3: (136, 135, 125),
                     4: (65, 97, 112), 6: (162, 152, 136), 8: (129, 122, 105)}.items():
        palette[key] = rgb
    return Image.fromarray(palette[classes]).resize((1200, 1200), Image.Resampling.NEAREST).convert("RGBA")


def run(args):
    sys.path.insert(0, str(args.ba_units / "tools"))
    from extract_database import DEFAULT_KEY, DEFAULT_MARKER, decrypt_blob

    def decode(raw):
        return json.loads(decrypt_blob(base64.b64encode(raw), DEFAULT_KEY.encode(), DEFAULT_MARKER.encode()))

    streams = args.game / "BrokenArrow_Data" / "StreamingAssets"
    bundles = streams / "aa" / "PC"
    missions = {json.loads((p / "meta.json").read_bytes())["sceneName"]: p
                for p in (streams / "SharedMissions").glob("*_network")}
    # These three sprites are referenced across bundles, including across DLC groups.
    external = {}
    atlas_names = {"CoalMountain", "Daugavpils", "KadagaMilitaryBase"}
    for pattern in ("defaultlocalgroup_assets_*", "mapsettings_assets_mapsettingskadagamilitarybase_*"):
        filename = next(bundles.glob(pattern + ".bundle"))
        env = UnityPy.load(str(filename))
        for obj in env.objects:
            if obj.type.name == "Sprite" and obj.peek_name() in atlas_names:
                external[obj.assets_file.name, obj.path_id] = (sprite_image(obj), filename.name)
        del env
        gc.collect()

    index = []
    for path in sorted([*bundles.glob("mapsettings_assets_mapsettings*.bundle"), *bundles.glob("dlc_*_assets_all_*.bundle")]):
        env = UnityPy.load(str(path))
        for obj in env.objects:
            if obj.type.name != "MonoBehaviour" or obj.peek_name() not in missions:
                continue
            config = obj.read_typetree()
            if "MinimapImageColored" not in config:
                continue
            name = config["m_Name"]
            ref = config["MinimapImageColored"]
            asset_file = obj.assets_file
            kind = "MinimapImageColored"
            image_bundle = path.name
            if ref["m_FileID"]:
                cab = asset_file.externals[ref["m_FileID"] - 1].path.split("/")[-1]
                image, image_bundle = external[cab, ref["m_PathID"]]
            elif ref["m_PathID"]:
                image = sprite_image(asset_file.objects[ref["m_PathID"]])
            else:
                kind = "BakeTexture terrain classes"
                image = baked_image(asset_file.objects[config["BakeTexture"]["m_PathID"]].read())
            width, height = components(config["MapSize"], "xy")
            px = image.width / max(width, height)
            x0, y0 = (image.width - width * px) / 2, (image.height - height * px) / 2

            def project(x, z):
                return [x0 + px * x, y0 + px * (height - z)]

            data, graph = scenario(missions[name], decode, project)
            data["startupLayouts"] = startup_layouts(graph, data)
            data.update(mapSizeXZ=[width, height], imageSize=list(image.size), imageKind=kind,
                        mapSettingsBundle=path.name, imageBundle=image_bundle,
                        spritePathID=str(ref["m_PathID"]), worldXZToPixelRows=[[px, 0, x0], [0, -px, y0 + height * px]])
            dest = args.out / slug(name)
            dest.mkdir(parents=True, exist_ok=True)
            image.save(dest / "minimap.png")
            preview(image, data).save(dest / "objectives.png")
            write_json(dest / "map.json", data)
            write_json(dest / "scenario-graph.json", graph)
            index.append({"sceneName": name, "scenario": data["scenario"], "path": f"{slug(name)}/map.json",
                          "objectives": len(data["objectives"]), "imageKind": kind})
        del env
        gc.collect()
    if sorted(i["sceneName"] for i in index) != sorted(missions):
        raise ValueError("Map settings and installed multiplayer missions do not match")
    write_json(args.out / "index.json", sorted(index, key=lambda i: i["sceneName"]))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--game", required=True, type=Path)
    parser.add_argument("--ba-units", required=True, type=Path, help="Checkout with tools/extract_database.py")
    parser.add_argument("--out", required=True, type=Path)
    run(parser.parse_args())
