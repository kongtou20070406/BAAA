"""Build a textured Airbase GLB from the installed scene, terrain, building banks and large decor props."""

import argparse
import gc
import json
import struct
import tempfile
from pathlib import Path

import numpy as np
import trimesh
import UnityPy
from PIL import Image
from scipy.spatial.transform import Rotation
from UnityPy.helpers.MeshHelper import MeshHandler

from unity_archive import PlayerArchive
import building_blocks
from building_blocks import block_model, top_heights


FLIP_Z = np.diag([1, 1, -1, 1])

# Decor kept as props: the few large solid structures, as tall as a three-storey house and covering
# at least 100 m2 seen from above (oil and gas tanks, refinery columns, silo blocks, container
# stacks). Cars, lamps, fences, single farm silos and lattice pylons (large bounds, little cover)
# stay out; rocks are terrain, already in the base map and the height field.
PROP_MIN_HEIGHT = 10.0
PROP_MIN_COVER = 100.0


def serialized(path):
    return UnityPy.Environment().load_file(path.read_bytes(), name=path.name)


def xyz(value):
    return [value.x, value.y, value.z]


def matrix(position, quat, scale):
    result = np.eye(4)
    result[:3, :3] = Rotation.from_quat(quat).as_matrix() @ np.diag(scale)
    result[:3, 3] = position
    return result


def transform(go):
    tr = go.m_Component[0].component.deref().read()
    r = tr.m_LocalRotation
    return tr, matrix(xyz(tr.m_LocalPosition), [r.x, r.y, r.z, r.w], xyz(tr.m_LocalScale))


def world_matrix(go, root=None):
    tr, local = transform(go)
    if go.object_reader.path_id == root:
        return np.eye(4)
    if tr.m_Father.m_PathID:
        parent = tr.m_Father.deref().read().m_GameObject.deref().read()
        return world_matrix(parent, root) @ local
    return local


def terrain(level, terrain_file, base_image, map_data):
    stride = 64
    tiles, errors = [], []
    for obj in level.objects.values():
        if obj.type.name != "Terrain":
            continue
        component = obj.read()
        go = component.m_GameObject.deref().read()
        if not go.m_Name.startswith("tile_terrain_"):
            continue
        tr = world_matrix(go)
        if not np.allclose(tr[:3, :3], np.eye(3)):
            raise ValueError("Rotated or scaled terrain tile")
        ptr = component.m_TerrainData
        if level.externals[ptr.m_FileID - 1].path != terrain_file.name:
            raise ValueError("Unexpected external TerrainData reference")
        h = terrain_file.objects[ptr.m_PathID].read().m_Heightmap
        n = h.m_Resolution
        if (n - 1) % stride or h.m_Holes:
            raise ValueError("Unsupported terrain grid or holes")
        full = np.asarray(h.m_Heights, dtype=np.float32).reshape(n, n)
        full *= h.m_Scale.y / 32767
        full += tr[1, 3]
        low = full[::stride, ::stride].copy()
        # Evaluate the actual two triangles of each coarse cell at native samples.
        samples = np.arange(0, n - 1, 8)
        cell = samples // stride
        u, v = np.meshgrid(samples % stride / stride, samples % stride / stride)
        i, j = np.meshgrid(cell, cell)
        ll, lr, ul, ur = low[j, i], low[j, i+1], low[j+1, i], low[j+1, i+1]
        fit = np.where(u >= v, ll + u*(lr-ll) + v*(ur-lr), ll + v*(ul-ll) + u*(ur-ul))
        errors.append(np.abs(full[np.ix_(samples, samples)] - fit).ravel())
        tiles.append((tr[0, 3], tr[2, 3], h.m_Scale.x, h.m_Scale.z, n, low))
    xs = sorted(set(round(t[0], 2) for t in tiles))
    zs = sorted(set(round(t[1], 2) for t in tiles))
    if len(tiles) != 9 or (len(xs), len(zs)) != (3, 3):
        raise ValueError("Expected the nine Airbase gameplay terrain tiles")
    cells = (tiles[0][4] - 1) // stride
    size = 3 * cells + 1
    grid = np.full((size, size, 3), np.nan)
    seam_error = 0.
    for x, z, dx, dz, n, low in tiles:
        col = xs.index(round(x, 2)) * cells
        row = zs.index(round(z, 2)) * cells
        gx, gz = np.meshgrid(x + np.arange(0, n, stride) * dx, z + np.arange(0, n, stride) * dz)
        section = grid[row:row+cells+1, col:col+cells+1]
        shared = np.isfinite(section[:, :, 1])
        if shared.any():
            seam_error = max(seam_error, np.abs(section[:, :, 1][shared] - low[shared]).max())
        section[:] = np.stack([gx, low, -gz], axis=-1)
    if not np.isfinite(grid).all():
        raise ValueError("Missing terrain samples")
    idx = np.arange(size * size).reshape(size, size)
    ll, lr, ul, ur = idx[:-1, :-1], idx[:-1, 1:], idx[1:, :-1], idx[1:, 1:]
    faces = np.stack([ll, lr, ur, ll, ur, ul], axis=-1).reshape(-1, 3)
    vertices = grid.reshape(-1, 3)
    world = np.column_stack([vertices[:, 0], -vertices[:, 2], np.ones(len(vertices))])
    pixels = world @ np.asarray(map_data["worldXZToPixelRows"]).T
    uv = np.clip(pixels / base_image.size, 0, 1)
    uv[:, 1] = 1 - uv[:, 1]
    backdrop = Image.new("RGBA", base_image.size, "#444b48")
    backdrop.alpha_composite(base_image.convert("RGBA"))
    material = trimesh.visual.material.PBRMaterial(baseColorTexture=backdrop.convert("RGB"),
                                                   metallicFactor=0, roughnessFactor=1)
    mesh = trimesh.Trimesh(vertices, faces, process=False,
                           visual=trimesh.visual.TextureVisuals(uv=uv, material=material))
    diff = np.concatenate(errors)
    stats = {"tiles": len(tiles), "nativeGridPerTile": tiles[0][4], "sampleStride": stride,
             "nativeGridTriangles": sum(2*(t[4]-1)**2 for t in tiles), "triangles": len(faces),
             "vertices": len(vertices), "maxTileSeamHeightDifference": float(seam_error),
             "heightErrorSampleCount": len(diff), "heightErrorP95": float(np.percentile(diff, 95)),
             "heightErrorMax": float(diff.max()), "boundsGLTF": mesh.bounds.tolist()}
    return mesh, stats


def building_placements(obj):
    raw = obj.get_raw_data()
    at = 28  # player MonoBehaviour header, followed by two aligned Unity strings
    for _ in range(2):
        length, = struct.unpack_from("<I", raw, at)
        name = raw[at+4:at+4+length].decode()
        at = (at + 4 + length + 3) & ~3
    count, = struct.unpack_from("<I", raw, at)
    at += 4
    if len(raw) != at + count * 40 + 4 or raw[-4:] != b"\1\0\0\0":
        raise ValueError(f"Unexpected transform bank layout or disabled bank: {name}")
    poses = np.frombuffer(raw, "<f4", count=count*10, offset=at).reshape(count, 10)
    if not np.isfinite(poses).all() or not np.allclose(np.linalg.norm(poses[:, 3:7], axis=1), 1, atol=1e-3):
        raise ValueError(f"Invalid placement for {name}")
    return name, poses


def component(go, kind):
    return next(x.component.deref().read() for x in go.m_Component if x.component.deref().type.name == kind)


def mesh_objects(go):
    """Game objects with a mesh in a prefab hierarchy (prefabs without an LODGroup)."""
    found = []
    if any(x.component.deref().type.name == "MeshFilter" for x in go.m_Component):
        found.append(go)
    for child in go.m_Component[0].component.deref().read().m_Children:
        found += mesh_objects(child.deref().read().m_GameObject.deref().read())
    return found


def template_mesh(prefab):
    """The prefab's coarsest geometric LOD (not the impostor) as one mesh in prefab space."""
    go = prefab.deref().read()
    try:
        lod = component(go, "LODGroup")
    except StopIteration:
        renderers = mesh_objects(go)
    else:
        for level in reversed(lod.m_LODs):
            renderers = [r.renderer.deref().read().m_GameObject.deref().read() for r in level.renderers if r.renderer.m_PathID]
            # Some construction sites call the billboard renderer after the building. Its
            # TightMesh is a sub-metre XY polygon expanded by the game's impostor shader.
            if renderers and all("imp" not in r.m_Name.lower()
                                 and component(r, "MeshFilter").m_Mesh.deref().peek_name() != "TightMesh"
                                 for r in renderers):
                break
        else:
            raise ValueError(f"No geometric LOD for {go.m_Name}")
    if not renderers:
        raise ValueError(f"No mesh in {go.m_Name}")
    parts = []
    for renderer in renderers:
        source = component(renderer, "MeshFilter").m_Mesh.deref().read()
        data = MeshHandler(source)
        data.process()
        faces = np.concatenate([group for group in data.get_triangles() if group])
        part = trimesh.Trimesh(data.m_Vertices, faces, process=False)
        if data.m_Normals:
            normals = np.asarray(data.m_Normals)[:, :3][faces[:, 0]]
            if np.einsum("ij,ij->i", part.face_normals, normals).mean() < 0:
                part.faces = np.fliplr(part.faces)
        part.apply_transform(world_matrix(renderer, prefab.m_PathID))
        parts.append(part)
    mesh = trimesh.util.concatenate(parts)
    mesh.merge_vertices()
    mesh.update_faces(mesh.nondegenerate_faces())
    return mesh


def plan_cover(mesh, scale):
    """Area (m2) the mesh covers seen from above, sampled on a 1 m grid and scaled like the instances."""
    lo, hi = mesh.bounds
    xs = np.arange(lo[0] + 0.5, hi[0], 1.0)
    zs = np.arange(lo[2] + 0.5, hi[2], 1.0)
    if not len(xs) or not len(zs):
        return 0.0
    grid = np.stack(np.meshgrid(xs, zs, indexing="ij"), axis=-1).reshape(-1, 2)
    return float(np.isfinite(top_heights(mesh.triangles, grid)).sum() * scale[0] * scale[2])


def building_model(mesh, name):
    original = len(mesh.faces)
    method, info = "geometric LOD", {}
    if original > 96:
        # Decimation tore curved roofs, the convex hull filled courtyards and twin arches, and voxel
        # columns kept ragged outlines; a few plain blocks keep the massing (see building_blocks.py).
        mesh, info = block_model(mesh)
        method = "blocks"
    if not len(mesh.faces):
        raise ValueError(f"Empty building mesh {name}")
    mesh.apply_transform(FLIP_Z)
    mesh.visual = trimesh.visual.ColorVisuals(mesh, face_colors=[177, 175, 161, 255])
    return mesh, original, method, info


class StructureBanks:
    """One game's placement banks and prefab geometry, shared across scene exports."""

    def __init__(self, source, archive, managers, scratch):
        rm = next(o.read() for o in managers.objects.values() if o.type.name == "ResourceManager")
        self.scenes = {}
        for key, ptr in rm.m_Container:
            parts = key.split("/")
            if len(parts) == 4 and parts[0] == "scenecompressor" and parts[2] in ("buildings", "decor"):
                self.scenes.setdefault(parts[1], []).append((parts[2], ptr))
        filenames = {managers.externals[p.m_FileID - 1].path for banks in self.scenes.values() for _, p in banks}
        self.bank_filename, = filenames
        self.sources = serialized(archive.extract(self.bank_filename, scratch))
        self.bundle_path, = (source / "StreamingAssets/aa/PC").glob("mapresources_assets_all_*.bundle")
        env = UnityPy.load(str(self.bundle_path))
        bundle = next(o.read() for o in env.objects if o.type.name == "AssetBundle")
        self.prefabs = {Path(k).stem.lower(): v.asset for k, v in bundle.m_Container if k.endswith(".prefab")}
        self.decor = {}
        self.cover = {}
        self.models = {}

    def decor_mesh(self, name):
        stem = name.removeprefix("decor_").lower()
        if "rock" in stem:
            return None
        keys = [k for k in (stem, name.lower()) if k in self.prefabs] or [k for k in self.prefabs if k.endswith("_" + stem)]
        if len(keys) == 1:
            try:
                return template_mesh(self.prefabs[keys[0]])
            except (ValueError, StopIteration):
                return None

    def for_scene(self, scene_name, skipped):
        banks = self.scenes[scene_name.lower()]
        if not any(kind == "buildings" for kind, _ in banks):
            raise ValueError(f"No building placements for {scene_name}")
        for kind, ptr in banks:
            name, poses = building_placements(self.sources.objects[ptr.m_PathID])
            size = {}
            if kind == "decor":
                if name not in self.decor:
                    self.decor[name] = self.decor_mesh(name)
                mesh = self.decor[name]
                scale = np.median(np.abs(poses[:, 7:]), axis=0)
                if mesh is None or mesh.extents[1] * scale[1] < PROP_MIN_HEIGHT:
                    skipped.append(name)
                    continue
                if name not in self.cover:
                    self.cover[name] = plan_cover(mesh, np.ones(3))
                cover = self.cover[name] * scale[0] * scale[2]
                if cover < PROP_MIN_COVER:
                    skipped.append(name)
                    continue
                size = {"size": (mesh.extents * scale).round(1).tolist(), "planCover": round(cover)}
            if name not in self.models:
                mesh = (self.decor[name].copy() if kind == "decor"
                        else template_mesh(self.prefabs[name.removeprefix("building_").lower()]))
                self.models[name] = building_model(mesh, name)
            model, original, method, info = self.models[name]
            if kind == "buildings" and (model.extents <= 0).any():
                raise ValueError(f"{scene_name}: flat building template {name}")
            yield name, poses, model, {"kind": "prop" if kind == "decor" else "building", **size,
                                       "sourceLodTriangles": original, "triangles": len(model.faces),
                                       "method": method, **info}


def run(game, out):
    source = game / "BrokenArrow_Data"
    archive = PlayerArchive(source / "data.unity3d")
    map_data = json.loads((out / "map.json").read_bytes())
    if map_data["sceneName"] != "Airbase":
        raise ValueError("Expected the Airbase 2D export directory")
    scene = trimesh.Scene()
    models, skipped = [], []
    with tempfile.TemporaryDirectory(prefix="bax-airbase-") as scratch:
        scratch = Path(scratch)
        managers = serialized(archive.extract("globalgamemanagers", scratch))
        settings = next(o.read() for o in managers.objects.values() if o.type.name == "BuildSettings")
        level_index = settings.scenes.index("Assets/Scenes/Airbase.unity")
        level = serialized(archive.extract(f"level{level_index}", scratch))
        src_terrain = next(o.read() for o in level.objects.values() if o.type.name == "Terrain")
        terrain_filename = level.externals[src_terrain.m_TerrainData.m_FileID-1].path
        assets = serialized(archive.extract(terrain_filename, scratch))
        with Image.open(out / "minimap.png") as image:
            ground, stats = terrain(level, assets, image, map_data)
        scene.add_geometry(ground, geom_name="terrain", node_name="Airbase terrain")
        del assets, level
        gc.collect()
        banks = StructureBanks(source, archive, managers, scratch)
        for name, poses, mesh, entry in banks.for_scene(map_data["sceneName"], skipped):
            scene.geometry[name] = mesh
            for i, pose in enumerate(poses):
                placement = matrix(pose[:3], pose[3:7], pose[7:])
                scene.graph.update(frame_to=f"{name}.{i}", matrix=FLIP_Z @ placement @ FLIP_Z, geometry=name)
            models.append({"name": name, "instances": len(poses), **entry})

    glb = out / "airbase-lowpoly.glb"
    glb.write_bytes(scene.export(file_type="glb"))
    count = lambda kind: sum(m["instances"] for m in models if m["kind"] == kind)
    summary = {"unityVersion": archive.unity_version, "level": level_index, "terrainMember": terrain_filename,
               "buildingBankMember": banks.bank_filename, "prefabBundle": banks.bundle_path.name, "terrain": stats,
               "blocks": {k.lower(): getattr(building_blocks, k) for k in (
                   "MIN_WIDTH", "MIN_PART", "MIN_HOLE", "TIER_ERROR", "TIER_SHARE", "MAX_TIERS", "MIN_TIER", "MIN_TOWER",
                   "TOWER_RISE", "TOWER_SHARE", "MAX_TOWERS", "FILL", "MAX_BOXES", "MIN_SIDE", "SNAP", "BUDGET")},
               "propRule": {"minHeight": PROP_MIN_HEIGHT, "minPlanCover": PROP_MIN_COVER, "skippedDecor": sorted(skipped)},
               "buildings": models, "buildingInstances": count("building"), "propInstances": count("prop"),
               "instancedTriangleCount": stats["triangles"] + sum(m["triangles"]*m["instances"] for m in models),
               "coordinateTransform": "glTF (x,y,z) = Unity (x,y,-z)", "glbBytes": glb.stat().st_size}
    (out / "3d.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--game", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True, help="Airbase directory created by export_maps.py")
    args = parser.parse_args()
    run(args.game, args.out)
