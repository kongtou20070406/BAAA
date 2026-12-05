"""Export building and large-prop instances for the multiplayer maps that use baked heightfields."""

import argparse
import json
import tempfile
from pathlib import Path

import numpy as np
import trimesh

from export_airbase import PlayerArchive, StructureBanks, serialized


def instanced_glb(models, poses_by_name):
    """One mesh node per template. EXT_mesh_gpu_instancing stores each placement as binary TRS."""
    def add_instances(buffers, tree):
        extension = "EXT_mesh_gpu_instancing"
        tree["extensionsUsed"] = [extension]
        tree["extensionsRequired"] = [extension]
        accessors = tree["accessors"]
        for node in tree["nodes"]:
            if "mesh" not in node:
                continue
            name = node["name"]
            poses = poses_by_name[name].copy()
            # Reflect the Unity basis across Z: translation.z and quaternion.x/y change sign.
            poses[:, [2, 3, 4]] *= -1
            poses[:, 3:7] /= np.linalg.norm(poses[:, 3:7], axis=1, keepdims=True)
            attributes = {}
            for attr, values in (("TRANSLATION", poses[:, :3]), ("ROTATION", poses[:, 3:7]), ("SCALE", poses[:, 7:])):
                key = (name, attr)
                view = len(buffers)
                buffers[key] = values.astype("<f4", copy=False).tobytes()
                attributes[attr] = len(accessors)
                accessors[key] = {"bufferView": view, "componentType": 5126, "count": len(values),
                                  "type": f"VEC{values.shape[1]}"}
            node["extensions"] = {extension: {"attributes": attributes}}

    return models.export(file_type="glb", include_normals=False, buffer_postprocessor=add_instances)


def run(game, maps):
    source = game / "BrokenArrow_Data"
    archive = PlayerArchive(source / "data.unity3d")
    with tempfile.TemporaryDirectory(prefix="bax-buildings-") as scratch:
        scratch = Path(scratch)
        managers = serialized(archive.extract("globalgamemanagers", scratch))
        banks = StructureBanks(source, archive, managers, scratch)
        for entry in json.loads((maps / "index.json").read_bytes()):
            if entry["imageKind"] != "MinimapImageColored":
                continue
            dest = (maps / entry["path"]).parent
            if (dest / f"{dest.name}-lowpoly.glb").is_file():
                continue  # Full terrain GLBs already contain their own buildings and props.
            scene = entry["sceneName"]
            models = trimesh.Scene()
            poses_by_name, stats, skipped = {}, [], []
            for name, poses, model, info in banks.for_scene(scene, skipped):
                models.add_geometry(model, geom_name=name, node_name=name)
                poses_by_name[name] = poses
                stats.append({"name": name, "instances": len(poses), **info})
            data = instanced_glb(models, poses_by_name)
            (dest / "buildings.glb").write_bytes(data)
            buildings = sum(m["instances"] for m in stats if m["kind"] == "building")
            props = sum(m["instances"] for m in stats if m["kind"] == "prop")
            summary = {"scene": scene, "buildingInstances": buildings, "propInstances": props, "buildings": stats,
                       "skippedDecor": sorted(skipped), "glbBytes": len(data)}
            (dest / "buildings.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
            print(f"{scene}: {buildings} buildings, {props} props, {len(data):,} bytes", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--game", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True, help="Directory written by export_maps.py")
    args = parser.parse_args()
    run(args.game, args.out)
