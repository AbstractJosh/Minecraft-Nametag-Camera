import tempfile
from pathlib import Path

import numpy as np

from core import best_match, load_people, overlay_tag, render_tag, save_people

FONT = Path(__file__).parent / "fonts" / "Minecraft.ttf"

# --- overlay_tag ---
frame = np.zeros((100, 100, 3), np.uint8)
tag = np.full((10, 20, 4), 255, np.uint8)  # opaque white 20x10
overlay_tag(frame, tag, cx=50, bottom_y=50, width=20, angle_deg=0)
assert frame[45, 50].tolist() == [255, 255, 255]  # inside the tag
assert frame[55, 50].tolist() == [0, 0, 0]  # below bottom_y untouched
assert frame[45, 70].tolist() == [0, 0, 0]  # beyond width untouched

half = tag.copy()
half[..., 3] = 128
f2 = np.zeros((100, 100, 3), np.uint8)
overlay_tag(f2, half, 50, 50, 20, 0)
assert 120 <= f2[45, 50, 0] <= 135  # ~50% blend

f3 = np.zeros((100, 100, 3), np.uint8)
overlay_tag(f3, tag, cx=5, bottom_y=3, width=40, angle_deg=30)  # mostly off-frame
overlay_tag(f3, tag, cx=-500, bottom_y=-500, width=40, angle_deg=0)  # fully off: no-op
overlay_tag(f3, tag, cx=50, bottom_y=50, width=0.4, angle_deg=0)  # tiny width: no crash

# --- render_tag ---
t = render_tag("Josh", FONT)
assert t.shape[2] == 4 and t[2, 2, 3] == 204 and t[2, 2, :3].tolist() == [0, 0, 0]  # corner = bg
assert (t[..., :3] == 255).any()  # some white text
assert render_tag("", FONT) is None and render_tag("   ", FONT) is None
assert render_tag("x" * 40, FONT).shape == render_tag("x" * 25, FONT).shape  # truncated to 25
assert render_tag("Josh", Path("missing.ttf")) is not None  # falls back, no crash

# --- people file ---
with tempfile.TemporaryDirectory() as tmp:
    d = Path(tmp)
    p = d / "people.json"
    assert load_people(p) == {"unknown": "", "people": []}
    save_people(p, {"unknown": "???", "people": [{"name": "A" * 30, "faces": [[1, 0]]}]})
    data = load_people(p)
    assert data["people"][0]["name"] == "A" * 25 and data["unknown"] == "???"
    p.write_text("{not json")
    assert load_people(p)["people"] == [] and (d / "people.json.bad").exists()
    p.write_text('{"people": [{"faces": []}]}')  # right JSON, wrong shape
    assert load_people(p) == {"unknown": "", "people": []}

# --- matching ---
people = [{"name": "A", "faces": [[1, 0]]}, {"name": "B", "faces": [[0, 1], [0.7, 0.7]]}]
assert best_match(np.array([0.9, 0.1]), people, 0.363) == "A"
assert best_match(np.array([0.1, 0.9]), people, 0.363) == "B"
assert best_match(np.array([-1, 0]), people, 0.363) is None
assert best_match(np.array([1, 0]), [], 0.363) is None
assert best_match(np.array([1, 0]), [{"name": "C", "faces": []}], 0.363) is None  # no samples yet

print("ok")
