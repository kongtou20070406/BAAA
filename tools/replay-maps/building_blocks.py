"""Remodel a building or a large prop as a few plain blocks for the replay map (dev only).

The game's geometric LODs have thousands of triangles. Quadric decimation tore curved roofs (the
Airbase hangars), the convex hull filled courtyards and L-shapes, and voxel columns on a fixed grid
kept stepped roofs and ragged outlines that carried more detail than the unit models. Here each
template is reduced to its massing instead, the way an architect's block model does it:

1. The roof height is sampled on a fine grid (about 1 m) and anything narrower than MIN_WIDTH
   (railings, masts, thin wings) or smaller than MIN_PART (sheds, garages, kiosks) is left out.
2. Each separate part gets as few roof tiers as keep the mean roof error small; a tier's height is
   the mean roof height under it, so a gabled or arched roof becomes one flat block of the same volume.
   Towers rising well above their tier keep their own height.
3. Each tier is fitted with up to MAX_BOXES boxes, cut where that wastes the least area and never
   into slivers, or with an octagonal prism when it is round (tanks, silos, round towers). Edges
   within SNAP are aligned.

Coordinates are the prefab's: Y up, the ground at y = 0, foundations may reach below it.
"""

import math

import numpy as np
import trimesh
from scipy import ndimage

# Sample spacing (m) of the roof height map: 1/96 of the longer side, kept within these bounds.
RES = (0.75, 2.0)
# Parts narrower than this (m) are opened away; separate parts smaller than MIN_PART (m2) are dropped
# (sheds, garages, kiosks), and courtyards or light wells smaller than MIN_HOLE (m2) are filled in.
MIN_WIDTH = 3.0
MIN_PART = 60.0
MIN_HOLE = 80.0
# Roof tiers: as few as keep the mean roof error within max(TIER_ERROR m, TIER_SHARE x the height);
# a tier smaller than MIN_TIER of its part merges into the next lower one.
TIER_ERROR = 2.5
TIER_SHARE = 0.2
MAX_TIERS = 3
MIN_TIER = 0.15
# Towers (control towers, bell towers, plant towers) are too small to be a tier but are landmarks:
# a piece of at least MIN_TOWER m2 rising max(TOWER_RISE m, TOWER_SHARE x its tier) above its tier
# keeps its own height, up to MAX_TOWERS per part.
MIN_TOWER = 25.0
TOWER_RISE = 6.0
TOWER_SHARE = 0.4
MAX_TOWERS = 2
# A region filling FILL of its bounding box is one box; otherwise it is cut, up to MAX_BOXES boxes.
# A cut is made only when both sides are at least MIN_SIDE wide and MIN_PART in area: narrow wings
# and small annexes stay inside the neighbouring box instead of becoming slivers.
FILL = 0.8
MAX_BOXES = 4
MIN_SIDE = 5.0
# Box edges of one part closer than this (m) are aligned, so blocks line up instead of leaving ledges.
SNAP = 2.0
# Triangle budget per template; simpler settings are tried until the model fits.
BUDGET = 160


def top_heights(triangles, points, chunk=256):
    """Highest surface y above each (x, z) point; -inf where no triangle covers it."""
    a, b, c = triangles[:, 0], triangles[:, 1], triangles[:, 2]
    v0 = (b - a)[:, [0, 2]]
    v1 = (c - a)[:, [0, 2]]
    det = v0[:, 0] * v1[:, 1] - v1[:, 0] * v0[:, 1]
    keep = np.abs(det) > 1e-6  # walls seen edge-on do not define the roof
    # neighbouring triangles go into one chunk, which is then tested only against the points under it
    centre = ((a + b + c) / 3)[:, [0, 2]]
    order = np.flatnonzero(keep)[np.lexsort((centre[keep, 1] // 4, centre[keep, 0] // 4))]
    a, b, c, v0, v1, det = a[order], b[order], c[order], v0[order], v1[order], det[order]
    best = np.full(len(points), -np.inf)
    eps = 1e-4
    for s in range(0, len(a), chunk):
        sl = slice(s, s + chunk)
        corners = np.concatenate([a[sl], b[sl], c[sl]])[:, [0, 2]]
        lo, hi = corners.min(axis=0) - eps, corners.max(axis=0) + eps
        sel = np.flatnonzero(((points >= lo) & (points <= hi)).all(axis=1))
        if not len(sel):
            continue
        d = points[None, sel, :] - a[sl, None][:, :, [0, 2]]
        u = (d[..., 0] * v1[sl, None, 1] - v1[sl, None, 0] * d[..., 1]) / det[sl, None]
        w = (v0[sl, None, 0] * d[..., 1] - d[..., 0] * v0[sl, None, 1]) / det[sl, None]
        inside = (u >= -eps) & (w >= -eps) & (u + w <= 1 + eps)
        y = a[sl, None, 1] + u * (b[sl, None, 1] - a[sl, None, 1]) + w * (c[sl, None, 1] - a[sl, None, 1])
        best[sel] = np.maximum(best[sel], np.where(inside, y, -np.inf).max(axis=0))
    return best


def height_map(mesh):
    """Roof height (0 = nothing) on a grid over the footprint, with the cell edges along X and Z."""
    lo, hi = mesh.bounds
    res = min(max(max(hi[0] - lo[0], hi[2] - lo[2]) / 96, RES[0]), RES[1])
    nx = max(1, math.ceil((hi[0] - lo[0]) / res))
    nz = max(1, math.ceil((hi[2] - lo[2]) / res))
    xs = np.linspace(lo[0], hi[0], nx + 1)
    zs = np.linspace(lo[2], hi[2], nz + 1)
    cx, cz = np.meshgrid((xs[:-1] + xs[1:]) / 2, (zs[:-1] + zs[1:]) / 2, indexing="ij")
    h = top_heights(mesh.triangles, np.stack([cx.ravel(), cz.ravel()], axis=1)).reshape(nx, nz)
    return np.where(np.isfinite(h), np.maximum(h, 0), 0.0), xs, zs


def tiers(v, max_tiers):
    """1-D k-means on roof heights with as few tiers as keep the mean error small; returns (heights, labels)."""
    tolerance = max(TIER_ERROR, TIER_SHARE * float(v.max()))
    for k in range(1, max_tiers + 1):
        centres = np.quantile(v, (np.arange(k) + 0.5) / k)
        for _ in range(30):
            labels = np.abs(v[:, None] - centres[None]).argmin(axis=1)
            new = np.array([v[labels == i].mean() if (labels == i).any() else centres[i] for i in range(k)])
            if np.allclose(new, centres):
                break
            centres = new
        if np.abs(v - centres[labels]).mean() <= tolerance:
            break
    order = np.argsort(centres)
    labels = np.argsort(order)[labels]
    # small tiers join the next lower one (the lowest joins the next higher)
    while True:
        shares = np.bincount(labels, minlength=labels.max() + 1) / len(v)
        small = [i for i in range(len(shares)) if 0 < shares[i] < MIN_TIER]
        if not small or len(np.unique(labels)) == 1:
            break
        i = small[0]
        labels[labels == i] = i - 1 if i > 0 else i + 1
    used = np.unique(labels)
    labels = np.searchsorted(used, labels)
    return np.array([v[labels == i].mean() for i in range(len(used))]), labels


def towers(h, solid, level, structure, cell_area, limit):
    """Raise pieces standing well above their tier to their own mean height; the tiers keep the rest."""
    if not limit:
        return level
    rise = np.maximum(TOWER_RISE, TOWER_SHARE * level)
    pieces = clean(solid & (h - level > rise), structure, cell_area, MIN_TOWER)
    ids = np.unique(pieces[pieces > 0])
    if not len(ids):
        return level
    tiers_before = np.unique(level[solid])
    level = level.copy()
    for i in sorted(ids, key=lambda i: -(pieces == i).sum())[:limit]:
        piece = (pieces == i) & solid
        level[piece] = h[piece].mean()
    for y in tiers_before:  # the tiers lose their towers: their heights are the mean of what is left
        rest = solid & (level == y)
        if rest.any():
            level[rest] = h[rest].mean()
    return level


def clean(region, structure, cell_area, min_part):
    """Open away thin bits, fill small holes, drop small parts; returns the labelled parts."""
    region = ndimage.binary_opening(region, structure=structure) if structure.size > 1 else region
    holes, n = ndimage.label(ndimage.binary_fill_holes(region) & ~region)
    if n:
        sizes = ndimage.sum(np.ones_like(holes), holes, range(1, n + 1)) * cell_area
        region = region | np.isin(holes, 1 + np.flatnonzero(sizes < MIN_HOLE))
    parts, n = ndimage.label(region)
    if n:
        sizes = ndimage.sum(np.ones_like(parts), parts, range(1, n + 1)) * cell_area
        parts = np.where(np.isin(parts, 1 + np.flatnonzero(sizes >= min_part)), parts, 0)
    return parts


def tight(mask, i0=0, j0=0):
    rows, cols = np.flatnonzero(mask.any(axis=1)), np.flatnonzero(mask.any(axis=0))
    return i0 + rows[0], j0 + cols[0], mask[rows[0]:rows[-1] + 1, cols[0]:cols[-1] + 1]


def guillotine(region, max_boxes, dx, dz):
    """Cut a region into at most max_boxes bounding boxes, each cut where it wastes the least area."""
    big = lambda m: min(m.shape[0] * dx, m.shape[1] * dz) >= MIN_SIDE and m.sum() * dx * dz >= MIN_PART
    parts = [(*tight(region), False)]
    while len(parts) < max_boxes:
        open_parts = [k for k, (_, _, m, done) in enumerate(parts) if not done and m.sum() < FILL * m.size]
        if not open_parts:
            break
        k = max(open_parts, key=lambda k: parts[k][2].size - parts[k][2].sum())
        i0, j0, m, _ = parts[k]
        waste = m.size - m.sum()
        best = None
        for axis in (0, 1):
            for c in range(1, m.shape[axis]):
                a, b = (m[:c], m[c:]) if axis == 0 else (m[:, :c], m[:, c:])
                if not a.any() or not b.any():
                    continue
                ta, tb = tight(a), tight(b)
                if not big(ta[2]) or not big(tb[2]):
                    continue
                w = ta[2].size - ta[2].sum() + tb[2].size - tb[2].sum()
                if best is None or w < best[0]:
                    best = (w, axis, c)
        if best is None or waste - best[0] < 0.05 * m.size:
            parts[k] = (i0, j0, m, True)
            continue
        _, axis, c = best
        a, b = (m[:c], m[c:]) if axis == 0 else (m[:, :c], m[:, c:])
        ia, ja, ma = tight(a, i0, j0)
        ib, jb, mb = tight(b, i0 + (c if axis == 0 else 0), j0 + (c if axis == 1 else 0))
        parts[k:k + 1] = [(ia, ja, ma, False), (ib, jb, mb, False)]
    return [(i0, j0, i0 + m.shape[0], j0 + m.shape[1]) for i0, j0, m, _ in parts]


def round_shape(region, xs, zs):
    """(cx, cz, ax, az) of the octagon replacing a round region, or None when it is not round."""
    i0, j0, m = tight(region)
    x0, x1, z0, z1 = xs[i0], xs[i0 + m.shape[0]], zs[j0], zs[j0 + m.shape[1]]
    w, d = x1 - x0, z1 - z0
    fill = m.sum() / m.size
    if min(w, d) < 8 or max(w, d) > 1.3 * min(w, d) or not 0.68 <= fill <= 0.88:
        return None
    cx, cz = np.meshgrid((xs[i0:i0 + m.shape[0]] + xs[i0 + 1:i0 + m.shape[0] + 1]) / 2,
                         (zs[j0:j0 + m.shape[1]] + zs[j0 + 1:j0 + m.shape[1] + 1]) / 2, indexing="ij")
    ellipse = ((cx - (x0 + x1) / 2) / (w / 2)) ** 2 + ((cz - (z0 + z1) / 2) / (d / 2)) ** 2 <= 1
    if (ellipse & m).sum() / (ellipse | m).sum() < 0.85:
        return None
    # same area as the region: a regular octagon of circumradius R covers 2 sqrt(2) R^2
    area = m.sum() * (xs[1] - xs[0]) * (zs[1] - zs[0])
    s = math.sqrt(area / (2 * math.sqrt(2) * (w / 2) * (d / 2)))
    return (x0 + x1) / 2, (z0 + z1) / 2, s * w / 2, s * d / 2


def snap(values, priority):
    """Align coordinates closer than SNAP, keeping those with the lower priority number (outer tiers)."""
    reps, out = [], {}
    for v, _ in sorted(zip(values, priority), key=lambda p: p[1]):
        r = next((r for r in reps if abs(r - v) < SNAP), None)
        if r is None:
            reps.append(v)
            r = v
        out.setdefault(v, r)
    return [out[v] for v in values]


def surface(height, xs, zs, base):
    """Top faces per merged rectangle and side walls per merged run; no bottom (it sits in the ground)."""
    quads = []  # (four corners, outward normal)
    nx, nz = height.shape
    for y in np.unique(height[height > 0]):
        for i0, j0, i1, j1 in rectangles(height == y):
            quads.append(([(xs[i0], y, zs[j0]), (xs[i1 + 1], y, zs[j0]), (xs[i1 + 1], y, zs[j1 + 1]), (xs[i0], y, zs[j1 + 1])], (0, 1, 0)))
    padded = np.pad(height, 1)
    bottom = lambda h: h if h > 0 else base
    for k in range(nx + 1):  # walls across X: boundary k lies between cell k-1 and cell k
        left, right = padded[k, 1:-1], padded[k + 1, 1:-1]
        for facing, high, low in ((1, left, right), (-1, right, left)):
            j = 0
            while j < nz:
                if high[j] <= low[j]:
                    j += 1
                    continue
                j1 = j
                while j1 + 1 < nz and high[j1 + 1] == high[j] and low[j1 + 1] == low[j]:
                    j1 += 1
                y0, y1 = bottom(low[j]), high[j]
                quads.append(([(xs[k], y0, zs[j]), (xs[k], y0, zs[j1 + 1]), (xs[k], y1, zs[j1 + 1]), (xs[k], y1, zs[j])], (facing, 0, 0)))
                j = j1 + 1
    for k in range(nz + 1):  # walls across Z
        near, far = padded[1:-1, k], padded[1:-1, k + 1]
        for facing, high, low in ((1, near, far), (-1, far, near)):
            i = 0
            while i < nx:
                if high[i] <= low[i]:
                    i += 1
                    continue
                i1 = i
                while i1 + 1 < nx and high[i1 + 1] == high[i] and low[i1 + 1] == low[i]:
                    i1 += 1
                y0, y1 = bottom(low[i]), high[i]
                quads.append(([(xs[i], y0, zs[k]), (xs[i1 + 1], y0, zs[k]), (xs[i1 + 1], y1, zs[k]), (xs[i], y1, zs[k])], (0, 0, facing)))
                i = i1 + 1
    return polygons([(c, n) for c, n in quads])


def rectangles(mask):
    """Greedy cover of a boolean grid with axis-aligned rectangles (i0, j0, i1, j1), inclusive."""
    done = np.zeros_like(mask)
    out = []
    nx, nz = mask.shape
    for i in range(nx):
        for j in range(nz):
            if not mask[i, j] or done[i, j]:
                continue
            j1 = j
            while j1 + 1 < nz and mask[i, j1 + 1] and not done[i, j1 + 1]:
                j1 += 1
            i1 = i
            while i1 + 1 < nx and mask[i1 + 1, j:j1 + 1].all() and not done[i1 + 1, j:j1 + 1].any():
                i1 += 1
            done[i:i1 + 1, j:j1 + 1] = True
            out.append((i, j, i1, j1))
    return out


def prism(cx, cz, ax, az, y0, y1):
    """Octagonal prism with flat sides facing X and Z, walls and a top; (corners, outward normal) list."""
    angles = np.pi / 8 + np.arange(8) * np.pi / 4
    ring = [(cx + ax * math.cos(t), cz + az * math.sin(t)) for t in angles]
    out = []
    for k in range(8):
        (xa, za), (xb, zb) = ring[k], ring[(k + 1) % 8]
        mid = ((xa + xb) / 2 - cx, (za + zb) / 2 - cz)
        out.append(([(xa, y0, za), (xb, y0, zb), (xb, y1, zb), (xa, y1, za)], (mid[0], 0, mid[1])))
    out.append(([(x, y1, z) for x, z in ring], (0, 1, 0)))
    return out


def polygons(items):
    """Triangulate convex polygons (fan), each wound so its face normal points outward."""
    vertices, faces = [], []
    for corners, normal in items:
        p = np.asarray(corners, dtype=float)
        n = len(vertices)
        vertices.extend(p)
        flip = np.dot(np.cross(p[1] - p[0], p[2] - p[0]), normal) < 0
        for k in range(1, len(p) - 1):
            faces.append((n, n + k + 1, n + k) if flip else (n, n + k, n + k + 1))
    if not faces:
        return trimesh.Trimesh()
    return trimesh.Trimesh(np.asarray(vertices), np.asarray(faces), process=True)


def massing(h, xs, zs, max_boxes, max_tiers, min_part, max_towers):
    """Boxes (x0, z0, x1, z1, top) and octagons (cx, cz, ax, az, top) for a roof height map."""
    dx, dz = xs[1] - xs[0], zs[1] - zs[0]
    structure = np.ones((max(1, round(MIN_WIDTH / dx)), max(1, round(MIN_WIDTH / dz))), dtype=bool)
    parts = clean(h > 0.5, structure, dx * dz, min_part)
    if not parts.any():
        # nothing big enough: keep the largest part as it is
        parts, n = ndimage.label(h > 0.5)
        if not n:
            return [], []
        sizes = ndimage.sum(np.ones_like(parts), parts, range(1, n + 1))
        parts = (parts == 1 + int(np.argmax(sizes))).astype(int)
    boxes, octagons = [], []
    for p in np.unique(parts[parts > 0]):
        part = parts == p
        solid = part & (h > 0.5)
        heights, labels = tiers(h[solid], max_tiers)
        level = np.zeros(h.shape)
        level[solid] = heights[labels]
        level = towers(h, solid, level, structure, dx * dz, max_towers)
        level[part & ~solid] = level[solid].min()  # filled courtyards join the lowest tier
        own = []
        for t, top in enumerate(np.unique(level[part])):
            region = part if t == 0 else (part & (level >= top))
            pieces = clean(region, structure, dx * dz, MIN_TOWER) if t else region.astype(int)
            for q in np.unique(pieces[pieces > 0]):
                piece = pieces == q
                octagon = round_shape(piece, xs, zs)
                if octagon:
                    octagons.append((*octagon, top))
                    continue
                for i0, j0, i1, j1 in guillotine(piece, max_boxes, dx, dz):
                    own.append((xs[i0], zs[j0], xs[i1], zs[j1], top, t))
        if own:
            x = snap([b[0] for b in own] + [b[2] for b in own], [b[5] for b in own] * 2)
            z = snap([b[1] for b in own] + [b[3] for b in own], [b[5] for b in own] * 2)
            n = len(own)
            for k, b in enumerate(own):
                x0, x1, z0, z1 = x[k], x[n + k], z[k], z[n + k]
                if x1 - x0 > 0.5 and z1 - z0 > 0.5:
                    boxes.append((x0, z0, x1, z1, b[4]))
    return boxes, octagons


def assemble(boxes, octagons, base):
    items = []
    if boxes:
        gx = np.unique([v for b in boxes for v in (b[0], b[2])])
        gz = np.unique([v for b in boxes for v in (b[1], b[3])])
        cx, cz = (gx[:-1] + gx[1:]) / 2, (gz[:-1] + gz[1:]) / 2
        height = np.zeros((len(cx), len(cz)))
        for x0, z0, x1, z1, top in boxes:
            sel = np.ix_((cx > x0) & (cx < x1), (cz > z0) & (cz < z1))
            height[sel] = np.maximum(height[sel], top)
        grid = surface(height, gx, gz, base)
    else:
        grid = trimesh.Trimesh()
    for o in sorted(octagons, key=lambda o: o[4]):
        items += prism(*o[:4], base, o[4])
    parts = [m for m in (grid, polygons(items)) if len(m.faces)]
    return trimesh.util.concatenate(parts) if parts else trimesh.Trimesh()


def block_model(mesh):
    """Block model of a building mesh within the triangle budget. Returns (mesh, info)."""
    lo, hi = mesh.bounds
    base = min(lo[1], 0.0)
    h, xs, zs = height_map(mesh)
    for settings in ((MAX_BOXES, MAX_TIERS, MIN_PART, MAX_TOWERS), (2, 2, 2 * MIN_PART, 1), (1, 1, 4 * MIN_PART, 0)):
        boxes, octagons = massing(h, xs, zs, *settings)
        out = assemble(boxes, octagons, base)
        if len(out.faces) and len(out.faces) <= BUDGET:
            break
    if not len(out.faces):
        # flat props (slabs, ground plates): keep one box over the footprint
        return trimesh.creation.box(bounds=[lo, hi]), {"boxes": 1, "octagons": 0}
    return out, {"boxes": len(boxes), "octagons": len(octagons)}
