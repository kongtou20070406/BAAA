"""Pack the existing game silhouettes for canvas replay captions (requires Pillow)."""
import json
from pathlib import Path

from PIL import Image

root = Path(__file__).resolve().parents[1]
catalog = json.loads((root / "crates/bax-engine/src/unit-variants.json").read_text(encoding="utf8"))
sources = sorted((root / "public/unit-icons").glob("*.webp"))
cols, width, height = 16, 96, 44
atlas = Image.new("RGBA", (cols * width, (len(sources) + cols - 1) // cols * height))
for i, path in enumerate(sources):
    with Image.open(path) as source:
        mask = source.convert("RGBA").getchannel("A")
        mask = mask.crop(mask.getbbox())
        mask.thumbnail((width - 2, height - 2), Image.Resampling.LANCZOS)
        x = (i % cols) * width + (width - mask.width) // 2
        y = (i // cols) * height + (height - mask.height) // 2
        atlas.paste("white", (x, y, x + mask.width, y + mask.height), mask)

out = root / "src/replay"
atlas.save(out / "caption-icons.webp", lossless=True)
slots = {p.name: i for i, p in enumerate(sources)}
index = dict(columns=cols, width=width, height=height, files=[p.name for p in sources],
             base={u["id"]: slots[u["thumbnail"]] for u in catalog["units"] if u.get("thumbnail") in slots})
(out / "caption-icons.json").write_bytes((json.dumps(index, separators=(",", ":")) + "\n").encode())
