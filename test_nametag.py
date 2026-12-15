import tempfile
from pathlib import Path

import cv2
import numpy as np

from core import (
    REF_FACE_HEIGHT, SCAN_HOLD, SCAN_STEPS, FaceScan,
    OneEuro,
    find_font,
    LOST_HOLD_FRAMES, TAG_HEIGHT_SCALE, Track, Tracker, best_match, load_people, overlay_tag,
    render_tag, save_people, tag_target,
)

FONT = find_font(Path(__file__).parent / "fonts")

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

# --- font lookup: any .ttf/.otf in fonts/ ---
with tempfile.TemporaryDirectory() as tmp:
    d = Path(tmp)
    assert find_font(d) is None
    (d / "readme.txt").write_text("x")
    (d / "Whatever-Name.otf").write_bytes(b"")
    assert find_font(d) == d / "Whatever-Name.otf"
assert find_font(Path("no-such-dir")) is None

# --- render_tag ---
t = render_tag("Josh", FONT)
assert t.shape[2] == 4 and t[2, 2, 3] == 102 and t[2, 2, :3].tolist() == [0, 0, 0]  # corner = bg
assert (t[..., :3] == 255).any()  # some white text
assert render_tag("", FONT) is None and render_tag("   ", FONT) is None
assert render_tag("x" * 40, FONT).shape == render_tag("x" * 25, FONT).shape  # truncated to 25
assert render_tag("Josh", Path("missing.ttf")) is not None  # falls back, no crash
assert render_tag("Josh", None) is not None  # no font file at all

# flush outline like the game: ~1 font-pixel of background around the letters
def ink(img):
    return np.where((img[..., :3] > 200).all(axis=2))

big = render_tag("Alexander01998", FONT)
rows, cols = ink(big)
unit = (rows.max() - rows.min() + 1) / 7  # caps are 7 font-pixels tall, no descenders in this name
assert cols.min() <= 1.5 * unit and big.shape[1] - 1 - cols.max() <= 1.5 * unit  # flush left/right
assert rows.min() <= 1.5 * unit and big.shape[0] - 1 - rows.max() <= 2.5 * unit  # flush top, room for descender
assert render_tag("aaa", FONT).shape[0] == render_tag("Hg", FONT).shape[0]  # same height for every name
g = render_tag("g", FONT)
assert ink(g)[0].max() < g.shape[0] - 1 or (g[-1, :, 3] == 102).any()  # descender inside the box
from PIL import ImageFont
if FONT:
    l, t_, r, b = ImageFont.truetype(str(FONT), 64).getbbox("g")
    assert ink(g)[0].max() - ink(g)[0].min() + 1 >= (b - t_) - 2  # descender not cut off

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

# --- 3D turn: yaw squeezes the tag and makes the far edge shorter ---
def tag_rows_cols(yaw=0.0, pitch=0.0):
    f = np.zeros((200, 200, 3), np.uint8)
    overlay_tag(f, np.full((20, 40, 4), 255, np.uint8), 100, 120, 80, 0, yaw, pitch)
    on = f[..., 0] > 128
    cols = np.where(on.any(axis=0))[0]
    return on, cols

on0, cols0 = tag_rows_cols()
on50, cols50 = tag_rows_cols(yaw=50)
assert 0 < len(cols50) < len(cols0) - 15  # visibly narrower, still there
left_h, right_h = on50[:, cols50[2]].sum(), on50[:, cols50[-3]].sum()
assert right_h < left_h  # yaw > 0: right edge turned away from the camera
onp, _ = tag_rows_cols(pitch=30)
rows = np.where(onp.any(axis=1))[0]
assert onp[rows[1]].sum() > onp[rows[-2]].sum() + 8  # looking down: top tips toward the camera, clearly wider
onu, _ = tag_rows_cols(pitch=-30)
rows_u = np.where(onu.any(axis=1))[0]
assert onu[rows_u[1]].sum() < onu[rows_u[-2]].sum() - 8  # looking up: top tips away, clearly narrower

# --- camera look: the tag is softened and compressed like the webcam, nothing else changes ---
def sharpness(img):
    return cv2.Laplacian(cv2.cvtColor(img, cv2.COLOR_BGR2GRAY), cv2.CV_64F).var()

crisp = np.full((200, 400, 3), 90, np.uint8)
lofi = crisp.copy()
name_tag = render_tag("Alexander01998", FONT)
overlay_tag(crisp, name_tag, 200, 120, 300, 0)
overlay_tag(lofi, name_tag, 200, 120, 300, 0, lofi=True)
assert sharpness(lofi) < 0.6 * sharpness(crisp)  # visibly softer
assert abs(int(lofi[100:115, 60:340].mean()) - int(crisp[100:115, 60:340].mean())) < 15  # same tag, not erased
assert (lofi[:60] == 90).all() and (lofi[160:] == 90).all()  # pixels away from the tag untouched
mid = (np.where((crisp != 90).any(axis=2).any(axis=1))[0]).mean().astype(int)  # a row through the tag
def edge_step(img):  # steepest jump across the tag's left outline
    row = img[mid, 30:52, 1].astype(int)  # background strip before the first letter
    return np.abs(np.diff(row)).max()
assert edge_step(lofi) < 0.5 * edge_step(crisp)  # outline is feathered, not a hard line

# --- One Euro smoothing: steady when still, keeps up when moving ---
rng = np.random.default_rng(0)
f = OneEuro(np.array([100.0]))
out = [f(np.array([100.0 + rng.normal(0, 3)]))[0] for _ in range(90)]
assert np.std(out[30:]) < 0.75  # sitting still: 3px of landmark noise becomes < 0.75px of wobble
f = OneEuro(np.array([100.0]))
for i in range(30):
    y = f(np.array([100.0 + 10 * i]))[0]  # moving 300 px/s
assert 100 + 10 * 29 - y < 30  # follows fast moves without a big lag
f = OneEuro(np.array([100.0]))
for _ in range(30):
    y = f(np.array([150.0]))[0]
assert abs(y - 150) < 2  # settles on a new spot

# --- tracking ---
def face(x, y, w=100, nose_dx=0.0, nose_dy=0.0):  # YuNet-shaped row: box, eyes, nose, mouth corners
    return np.array([x, y, w, w, x + 30, y + 40, x + 70, y + 40, x + 50 + nose_dx, y + 60 + nose_dy,
                     x + 35, y + 80, x + 65, y + 80, 0.99], np.float32)

ax, ay, h, ang, yaw, pitch = tag_target(face(100, 100))
assert (round(ax), round(ang)) == (150, 0)
assert round(tag_target(face(0, 0, w=REF_FACE_HEIGHT))[2]) == round(TAG_HEIGHT_SCALE * REF_FACE_HEIGHT)  # normal distance
near, far = tag_target(face(0, 0, w=200))[2], tag_target(face(0, 0, w=100))[2]
assert near / far > 2.5  # face twice as big -> tag ~3x as big: distance is exaggerated
assert ay < 100 - 0.4 * 100  # sits well above the face box (on top of the head)
assert abs(yaw) < 1 and abs(pitch) < 1  # frontal face: no turn
assert tag_target(face(100, 100, nose_dx=15))[4] > 15  # nose to image-right: turned right
assert tag_target(face(100, 100, nose_dx=-15))[4] < -15
assert tag_target(face(100, 100, nose_dy=8))[5] > 5  # nose dropped toward mouth: looking down
assert abs(tag_target(face(100, 100, nose_dx=500))[4]) <= 75  # clamped: never edge-on
assert tag_target(face(100, 100, nose_dx=15))[0] < 150 - 5  # top of skull sits behind the face, opposite the nose
assert tag_target(face(100, 100, nose_dy=8))[1] > ay  # looking down: top of the head comes down toward the camera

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
for _ in range(10):
    t.vote(None)
assert t.name == "B"  # a turned head failing recognition never drops a known name
t2 = Track(face(0, 0)); t2.vote(None); assert t2.name is None and t2.named  # strangers stay unknown
t2.vote("A"); t2.vote("A"); t2.vote("A"); assert t2.name == "A"  # ...until recognised

# --- FaceScan: straight on first, then each turn measured from it ---
def posed(dx=0.0, dy=0.0, size=150):
    """A YuNet-style row looking straight on, nose moved by (dx, dy) eye-distances."""
    e = size * 0.4
    return np.float32([100, 100, size, size, 150 - e / 2, 160, 150 + e / 2, 160,
                       150 + dx * e, 160 + 0.5 * e + dy * e, 140, 160 + e, 160, 160 + e])

scan, calls = FaceScan(), []
grab = lambda f: calls.append(f) or len(calls)
scan.update(None, grab); assert scan.title == "Can't see your face" and not calls
scan.update(posed(size=40), grab); assert scan.title == "Come a bit closer"
for _ in range(SCAN_HOLD - 1):
    scan.update(posed(), grab)
assert not calls  # has to hold the pose first
scan.update(posed(), grab); assert list(scan.samples) == ["center"] and scan.title == SCAN_STEPS["left"][0]
for nose in [(0.5, 0), (-0.5, 0), (0, -0.3), (0, 0.3)]:  # left, right, up, down
    for _ in range(SCAN_HOLD):
        scan.update(posed(*nose), grab)
assert list(scan.samples) == ["center", "left", "right", "up", "down"] and scan.done and len(calls) == 5
scan.update(posed(), grab); assert len(calls) == 5  # finished scans ignore frames

# window server: page, state, edits, and refusing anything that isn't this window
import json, tempfile, urllib.error, urllib.request
import nametag

eng = nametag.Engine(Path(tempfile.mkdtemp()) / "people.json")
base = f"http://127.0.0.1:{nametag.serve(eng).server_address[1]}"


def call(path, body=None, headers=None):
    req = urllib.request.Request(base + path, None if body is None else json.dumps(body).encode(),
                                 {"X-Nametag": "1", **(headers or {})})
    try:
        with urllib.request.urlopen(req, timeout=5) as r:
            return r.status, r.read()
    except urllib.error.HTTPError as e:
        return e.code, e.read()


assert call("/")[0] == 200 and b"Nametag Camera" in call("/")[1]
assert call("/fonts/..%2Fnametag.py")[0] == 404 and call("/fonts/../nametag.py")[0] == 404
assert call("/api/people", {}, {"X-Nametag": ""})[0] == 403  # cross-site posts can't send the header
assert call("/api/state", headers={"Host": "evil.example"})[0] == 403  # DNS rebinding
assert call("/api/people", {})[0] == 200
assert call("/api/people/0/name", {"name": "x" * 40})[0] == 200
assert call("/api/unknown", {"text": "???"})[0] == 200
st = json.loads(call("/api/state")[1])
assert st["phase"] == "starting" and st["unknown"] == "???"
assert st["people"] == [{"name": "x" * 25, "faces": 0, "live": False}]  # 25-character limit
assert call("/api/people/0/scan", {})[0] == 200 and json.loads(call("/api/state")[1])["scan"]["got"] == []
assert call("/api/scan/stop", {})[0] == 200 and json.loads(call("/api/state")[1])["scan"] is None
call("/api/people/0/scan", {})  # removing the player mid-scan ends the scan
assert call("/api/people/5/name", {"name": "a"})[0] == 404 and call("/api/people/x/remove", {})[0] == 404
assert call("/api/people/0/remove", {})[0] == 200 and json.loads(call("/api/state")[1])["people"] == []
assert json.loads(call("/api/state")[1])["scan"] is None
assert nametag.load_people(eng.path)["unknown"] == "???"  # saved to disk

print("ok")
