import tempfile
from pathlib import Path

import numpy as np

from core import (
    LOST_HOLD_FRAMES, TAG_HEIGHT_SCALE, Tracker, best_match, load_people, overlay_tag,
    render_tag, save_people, tag_target,
)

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
assert best_match(np.array([0.9, 0.1]), people, 0.363) is people[0]
assert best_match(np.array([0.1, 0.9]), people, 0.363) is people[1]  # same dict, so renames show live
assert best_match(np.array([-1, 0]), people, 0.363) is None
assert best_match(np.array([1, 0]), [], 0.363) is None
assert best_match(np.array([1, 0]), [{"name": "C", "faces": []}], 0.363) is None  # no samples yet

# --- tracking ---
def face(x, y, w=100):  # YuNet-shaped row, level eyes
    return np.array([x, y, w, w, x + 30, y + 40, x + 70, y + 40, 0, 0, 0, 0, 0, 0, 0.99], np.float32)

ax, ay, h, ang = tag_target(face(100, 100))
assert (round(ax), round(h), round(ang)) == (150, round(TAG_HEIGHT_SCALE * 100), 0) and ay < 100

tr = Tracker()
tr.update([face(100, 100), face(500, 100)])
left, right = tr.tracks
tr.update([face(505, 102), face(103, 101)])  # order swapped, small moves
assert tr.tracks[0] is left and left.face[0] == 103 and right.face[0] == 505
tr.update([face(900, 100)])  # far away: new track; both old ones lost=1
assert len(tr.tracks) == 3 and left.lost == 1
for _ in range(LOST_HOLD_FRAMES):
    tr.update([face(900, 100)])
assert len(tr.tracks) == 1

t = tr.tracks[0]
t.vote("A"); assert t.name == "A" and t.named
t.vote("B"); t.vote("B"); assert t.name == "A"
t.vote("B"); assert t.name == "B"
t.vote("A"); t.vote("B"); t.vote("A"); t.vote("A"); assert t.name == "B"  # broken streak
t.vote(None); t.vote(None); t.vote(None); assert t.name is None  # unknown is a result too

print("ok")
