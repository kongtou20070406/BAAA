"""Bake Broken Arrow map priors. Run with the path to the read-only ba_gnn_dataset directory."""
import argparse
import hashlib
import json
import os
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

os.environ["CUDA_VISIBLE_DEVICES"] = "-1"
sys.dont_write_bytecode = True

import numpy as np
import torch

ROOT = Path(__file__).resolve().parents[1]
MAPS = ROOT / "public/replay-maps"
OUTPUT = ROOT / "src/shared/gnn-anchors.json"

# Alpha, Bravo in replay world (x, z). Coordinate-wise medians of team_spawns
# in the supplied 100-match opener_dataset.json (per-match values at 0.1 wu).
# Tallinn is absent there. Its two spawn samples come from public 1.3.0.1
# replays 10038956 and 10037551, using the same first-50s ground-unit extractor.
# Pinning only the team frames keeps the bake offline and independent of player logs.
SPAWNS = {
    "airbase": ((1779.7, -5877.3), (7390.5, -4571.35)),
    "airport": ((6373.8, -2491.05), (3035.9, -6830.6)),
    "baltiisk": ((5179.6, -7439.7), (6588.7, -2865.4)),
    "central-village": ((4016.6, -1203.4), (3556.8, -7903.1)),
    "chernyakhovsk": ((6201.2, -545.7), (2807.1, -4349.7)),
    "coal-mountain": ((4804.1, -6904.7), (2937.6, -2097.0)),
    "coast": ((5571.6, -5970.0), (3576.4, -1034.95)),
    "dam": ((5086.5, -869.0), (4332.3, -5776.8)),
    "daugavpils": ((2205.85, -7680.4), (6155.5, -1778.1)),
    "frontiers": ((3418.8, -1602.1), (6305.3, -7298.6)),
    "ignalina-powerplant": ((8323.2, -3213.3), (1559.5, -5396.7)),
    "jelgava": ((1958.15, -6960.65), (6747.75, -7838.9)),
    "kadaga-military-base": ((2338.7, -6693.2), (6594.1, -2808.1)),
    "kaliningrad": ((3810.2, -782.8), (4503.7, -5463.3)),
    "klaipeda": ((2715.7, -2645.6), (9504.3, -4371.0)),
    "narva": ((3146.7, -2724.9), (2989.3, -7961.7)),
    "oil-refinery": ((2401.4, -5848.75), (6908.5, -5686.45)),
    "parnu": ((8631.4, -4497.75), (2944.35, -2771.55)),
    "river": ((5706.4, -1135.1), (2637.9, -7844.0)),
    "ruda": ((1380.2, -2120.1), (7121.1, -2148.8)),
    "suwalki": ((4151.3, -8271.8), (2713.2, -1872.3)),
    "tallinn-harbour": ((8592.15, -4342.7), (1687.85, -1545.2)),
}


def bake(dataset):
    sys.path.insert(0, str(dataset.resolve()))
    import terrain_graph as terrain
    from probe_strong_inference import ResidualGATv2
    from train_eval_gatv2 import add_self_loops, sector_candidate_indices

    terrain.MAPS_ROOT = str(MAPS)
    torch.set_num_threads(1)
    model = ResidualGATv2().eval()
    with np.load(dataset / "exported_weights/residual_gatv2_fp16.npz", allow_pickle=False) as weights:
        mean, std = (weights[k].astype(np.float32) for k in ("scaler_mean", "scaler_std"))
        model.load_state_dict({k: torch.from_numpy(weights[k].astype(np.float32)) for k in model.state_dict()})

    slugs = [item["slug"] for item in json.loads((MAPS / "index.json").read_bytes())]
    if set(slugs) != SPAWNS.keys():
        raise ValueError("Map index and verified team frames differ")
    road_col = terrain.NODE_FEAT_NAMES.index("road_95")
    forest_col = terrain.NODE_FEAT_NAMES.index("forest_95")
    lines = []
    for slug in slugs:
        field = terrain.MapField(slug)
        # Read v2 directly. The reference builder would regenerate a missing cache in the input directory.
        with np.load(dataset / f"map_graphs_cache/{slug}_graph_v2.npz", allow_pickle=False) as cache:
            graph = dict(cache)
        graph["field"] = field
        gx, gz = graph["gx"], graph["gz"]
        node_at = {(x, z): i for i, (x, z) in enumerate(zip(gx, gz))}
        # Same eligible sectors as evaluation, pooled before map-wide top-5 NMS.
        eligible = np.unique(np.concatenate([sector_candidate_indices(graph, i) for i in range(len(field.objs))]))
        alpha, bravo = SPAWNS[slug]
        sides = {}
        for side, own, other in (("alpha", alpha, bravo), ("bravo", bravo, alpha)):
            nodes, edges = terrain.featurize_team_view(graph, own, other)
            src, dst, edges = add_self_loops(len(nodes), graph["edge_src"], graph["edge_dst"], edges)
            logits = model(torch.from_numpy((nodes - mean) / std), src, dst, edges).numpy()
            if not np.isfinite(logits).all():
                raise ValueError(f"{slug}/{side}: non-finite model output")
            sides[side] = {}
            for role in ("recon", "airDefense"):
                scores = logits[eligible, terrain.ROLES.index(role)]
                picks = terrain.select_top_k_nms(gx[eligible], gz[eligible], scores, k=5, nms_wu=160)
                if len(picks) != 5:
                    raise ValueError(f"{slug}/{side}/{role}: only {len(picks)} eligible picks")
                rows = []
                for x, z, score in picks:
                    i = node_at[x, z]
                    obj = field.objs[graph["nearest_obj_idx"][i]]
                    tags = []
                    if nodes[i, road_col] >= 0.05 or graph["center_cls"][i] in (terrain.CLS_ROAD, terrain.CLS_RUNWAY):
                        tags.append("road")
                    if nodes[i, forest_col] >= 0.14 or graph["center_cls"][i] == terrain.CLS_FOREST:
                        tags.append("forest")
                    dh = graph["h"][i] - obj["h"]
                    tags.append("elev" if dh >= 3 else "low" if dh <= -3 else "level")
                    # Packed row schema shared with map-brief.ts: [world x, world z, logit, objective name, tags].
                    rows.append([round(x), round(z), round(score, 3), obj["name"], tags])
                sides[side][role] = rows
        lines.append(f'  "{slug}":' + json.dumps(sides, separators=(",", ":"), allow_nan=False))
    return ("{\n" + ",\n".join(lines) + "\n}\n").encode("utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dataset", type=Path)
    parser.add_argument("--check", action="store_true", help="compare regenerated bytes with the committed JSON")
    args = parser.parse_args()
    with torch.inference_mode():
        payload = bake(args.dataset)
    if args.check:
        if OUTPUT.read_bytes() != payload:
            raise SystemExit("Regenerated priors differ from gnn-anchors.json")
    else:
        with TemporaryDirectory(dir=OUTPUT.parent) as staging:
            staged = Path(staging) / OUTPUT.name
            staged.write_bytes(payload)
            staged.replace(OUTPUT)
    print(f"{len(SPAWNS)} maps, {len(payload)} bytes, SHA-256 {hashlib.sha256(payload).hexdigest()}")
