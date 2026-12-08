# Custom Names and Face Recognition Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Turn `nametag.py` into a one-window app: live preview, people list with 25-char names and "Add face", per-face recognised Minecraft-font tags on the OBS Virtual Camera.

**Architecture:** Pure logic (tag rendering, overlay, people file, matching, tracking) moves to `core.py` and is unit-tested. `nametag.py` becomes the tkinter app: camera loop on `after()`, YuNet detect, then tracker, then SFace recognise every N frames, then overlay, then virtual cam plus preview.

**Tech Stack:** Python 3.14, opencv-python 5.1 (`FaceDetectorYN`, `FaceRecognizerSF`), Pillow (installed, `ImageFont`/`ImageTk`), tkinter (stdlib), pyvirtualcam.

**Spec:** `docs/superpowers/specs/2026-12-08-names-and-faces-design.md`

## Global Constraints
- Name limit 25 chars, everywhere names enter (entry box, JSON load).
- Tag: `fonts/Minecraft.ttf`, white text, background RGBA (0,0,0,204), padding 0.25 × font size, render size 64, cached per text.
- `people.json` and `fonts/` are gitignored. Never commit face data.
- Constants: `TAG_HEIGHT_SCALE = 0.3`, `TAG_GAP = 0.15`, `SMOOTHING = 0.3`, `LOST_HOLD_FRAMES = 10`, `MATCH_THRESHOLD = 0.363`, `RECOGNIZE_EVERY = 5`, `NAME_SWITCH_VOTES = 3`, `CAMERA_INDEX = 0`, `FRAME_SIZE = (1280, 720)`.
- No new dependencies. README install line becomes `pip install opencv-python pyvirtualcam pillow`.
- Commit to `main` of github.com/AbstractJosh/Minecraft-Nametag-Camera at the end of each task.

## Review Focus
1. Corrupt or hand-edited `people.json` (bad JSON, missing keys, name > 25 chars): start empty or truncate, keep the bad file as `people.json.bad`, don't crash. (Task 2 tests)
2. A face leaves and re-enters, or two people swap sides: no tag sticks to the wrong person for more than a few frames, and a re-entering face gets a fresh track. (Task 3 tests)
3. `fonts/Minecraft.ttf` missing: print a warning, use Pillow's default font, keep running. (Task 1 test)
4. "Add face" with no face in view: status line says so, nothing saved. (Task 4 manual)
5. Empty name, or an empty unknown text: no tag drawn for that face. (Task 1 test, `render_tag("")` returns None)

---

### Task 1: Tag rendering and overlay sizing (`core.py`)

**Files:**
- Create: `core.py`. Move `overlay_tag` here unchanged and add `render_tag`.
- Modify: `nametag.py` (import `overlay_tag` from core; remove `placeholder_tag`, `load_tag` and `TAG_FILE`)
- Test: `test_nametag.py` (keep the existing overlay asserts, importing from `core`)

**Interfaces:**
- Produces: `MAX_NAME = 25`. `render_tag(text: str, font_path: Path) -> np.ndarray | None`, which returns BGRA uint8 or None for empty or whitespace-only text, truncates to 25 and is `functools.lru_cache`d.

- [ ] **Step 1: Write the failing tests**
```python
t = render_tag("Josh", FONT)                 # FONT = Path("fonts/Minecraft.ttf")
assert t.shape[2] == 4 and t[2, 2, 3] == 204 and t[2, 2, :3].tolist() == [0, 0, 0]  # corner = bg
assert (t[..., :3] == 255).any()             # some white text
assert render_tag("", FONT) is None and render_tag("   ", FONT) is None
long_ = render_tag("x" * 40, FONT)
assert long_.shape == render_tag("x" * 25, FONT).shape   # truncated to 25
assert render_tag("Josh", Path("missing.ttf")) is not None  # falls back, no crash
```
- [ ] **Step 2: Run `python test_nametag.py`.** Expected: ImportError for `core`.
- [ ] **Step 3: Implement `render_tag`.** Pillow `ImageFont.truetype(font_path, 64)`, falling back to `ImageFont.load_default(64)` with a one-time warning. Measure with `font.getbbox(text)`, draw on an RGBA image filled `(0,0,0,204)`, then convert RGBA to BGRA numpy.
- [ ] **Step 4: Run `python test_nametag.py`.** Expected: `ok`.
- [ ] **Step 5: Commit** ("Render tags with Minecraft font; move overlay to core").

### Task 2: People file and matching (`core.py`)

**Interfaces:**
- Produces:
  - `load_people(path: Path) -> dict`, returning `{"unknown": str, "people": [{"name": str, "faces": [list[float]]}]}`. A missing file gives empty defaults. Bad JSON or a wrong shape renames the file to `<path>.bad` and returns defaults. Names are truncated to 25.
  - `save_people(path: Path, data: dict) -> None`, which writes atomically (tmp file then `os.replace`).
  - `best_match(feature: np.ndarray, people: list[dict], threshold: float) -> str | None`. This takes the cosine score against every stored sample and returns the name with the highest score, if that score is at least the threshold. Compute the cosine with numpy so it can be tested without the model.

- [ ] **Step 1: Write the failing tests** (in a temp dir via `tempfile.TemporaryDirectory`)
```python
p = d / "people.json"
assert load_people(p) == {"unknown": "", "people": []}
save_people(p, {"unknown": "???", "people": [{"name": "A" * 30, "faces": [[1, 0]]}]})
data = load_people(p)
assert data["people"][0]["name"] == "A" * 25 and data["unknown"] == "???"
p.write_text("{not json")
assert load_people(p)["people"] == [] and (d / "people.json.bad").exists()
people = [{"name": "A", "faces": [[1, 0]]}, {"name": "B", "faces": [[0, 1], [0.7, 0.7]]}]
assert best_match(np.array([0.9, 0.1]), people, 0.363) == "A"
assert best_match(np.array([0.1, 0.9]), people, 0.363) == "B"
assert best_match(np.array([-1, 0]), people, 0.363) is None
assert best_match(np.array([1, 0]), [], 0.363) is None
```
- [ ] **Step 2: Run.** Expected: ImportError for `load_people`.
- [ ] **Step 3: Implement** the three functions above.
- [ ] **Step 4: Run `python test_nametag.py`.** Expected: `ok`.
- [ ] **Step 5: Commit** ("people.json storage and face matching").

### Task 3: Multi-face tracker with sticky names (`core.py`)

**Interfaces:**
- Produces:
  - `class Track`, with fields `face` (latest YuNet row, an ndarray of 15), `smooth` (ndarray `[anchor_x, anchor_y, height, angle]`), `lost` (int), `name` (str | None), `named` (bool), `candidate` (str | None), `votes` (int) and `age` (int, frames since created).
  - `Track.vote(result: str | None) -> None`. The first call sets `name` and `named = True`. After that, a result different from `name` increments `votes` when it equals `candidate` (otherwise `candidate = result` and `votes = 1`). At `NAME_SWITCH_VOTES` the result becomes `name`. A result equal to `name` resets `votes = 0`.
  - `class Tracker` with a `tracks: list[Track]` attribute and `update(faces: list[np.ndarray]) -> None`. It greedily matches detections to tracks by nearest face centre, within one face-width of the detection, closest pairs first. Matched tracks get the new `face`, `lost = 0`, EMA'd `smooth` and `age += 1`. Unmatched detections become new tracks with `smooth` = target. Unmatched tracks get `lost += 1` and are dropped once `lost > LOST_HOLD_FRAMES`.
  - `tag_target(face_row) -> np.ndarray`, giving `[anchor_x, anchor_y, height, angle]`. Use the anchor and angle math from today's `nametag.py` loop, with `height = TAG_HEIGHT_SCALE * face_h`.

- [ ] **Step 1: Write the failing tests**
```python
def face(x, y, w=100):  # YuNet-shaped row, level eyes
    return np.array([x, y, w, w, x+30, y+40, x+70, y+40, 0, 0, 0, 0, 0, 0, 0.99], np.float32)
tr = Tracker(); tr.update([face(100, 100), face(500, 100)])
left, right = tr.tracks
tr.update([face(505, 102), face(103, 101)])          # order swapped, small moves
assert tr.tracks[0] is left and left.face[0] == 103 and right.face[0] == 505
tr.update([face(900, 100)])                            # far away: new track; both old ones lost=1
assert len(tr.tracks) == 3 and left.lost == 1
for _ in range(LOST_HOLD_FRAMES): tr.update([face(900, 100)])
assert len(tr.tracks) == 1
t = tr.tracks[0]
t.vote("A"); assert t.name == "A"
t.vote("B"); t.vote("B"); assert t.name == "A"
t.vote("B"); assert t.name == "B"
t.vote("A"); t.vote("B"); t.vote("A"); t.vote("A"); assert t.name == "B"  # broken streak
t.vote(None); t.vote(None); t.vote(None); assert t.name is None            # unknown is a result too
```
- [ ] **Step 2: Run.** Expected: ImportError for `Tracker`.
- [ ] **Step 3: Implement** `Track`, `Tracker` and `tag_target`.
- [ ] **Step 4: Run `python test_nametag.py`.** Expected: `ok`.
- [ ] **Step 5: Commit** ("Multi-face tracker with sticky names").

### Task 4: The app (`nametag.py`)

**Interfaces:**
- Consumes: everything in Tasks 1-3.

- [ ] **Step 1: Startup.** Download `face_detection_yunet_2023mar.onnx` (if missing) and `face_recognition_sface_2021dec.onnx` from `https://github.com/opencv/opencv_zoo/raw/main/models/face_recognition_sface/face_recognition_sface_2021dec.onnx`. Open the camera and the virtual camera with today's error messages. Load `people.json` and build `cv2.FaceRecognizerSF.create(model, "")`.
- [ ] **Step 2: Window** (`tk.Tk`, sketch in spec).
  - The preview is a `tk.Label` showing `ImageTk.PhotoImage`, scaled to 640 px wide.
  - The people frame is rebuilt when a person is added or deleted. Each row has an `Entry` (`validate="key"`, `validatecommand` rejects anything over 25 characters), a sample-count label, "Add face" and "x".
  - "+ Add person" adds `{"name": "", "faces": []}`. The unknown `Entry` has the same 25-character limit. There's also a status label.
  - Every edit calls `save_people`.
- [ ] **Step 3: Frame loop.** Schedule with `root.after(1, step)`.
  - Read a frame, detect, then `tracker.update`.
  - For each track with `lost == 0` and (`not named` or `age % RECOGNIZE_EVERY == 0`), run `vote(best_match(recognizer.feature(recognizer.alignCrop(frame, face)).ravel(), people, MATCH_THRESHOLD))`.
  - For each track with `lost <= LOST_HOLD_FRAMES`, use text = its name, or `data["unknown"]` when the name is None. If `render_tag(text)` gives a tag, call `overlay_tag(frame, tag, ax, ay, h * tag.shape[1] / tag.shape[0], angle)`.
  - Then `cam.send`, update the preview, and reschedule.
- [ ] **Step 4: Add face.** Take the largest current detection and append `feature.ravel().tolist()` to that person's `faces`. Save, refresh the count, then show the status "Added face for <name> (n samples). Add 2-3 from different angles." With no detection, show the status "No face in view" and save nothing. Renaming a person changes their tags immediately, because names are read from `data` each frame.
- [ ] **Step 5: Close.** `WM_DELETE_WINDOW` releases the camera, closes the virtual camera and destroys the window.
- [ ] **Step 6: Tidy the repo.** Add `people.json`, `people.json.bad`, `fonts/` and `nametag.png` to `.gitignore`. Update the README: install line, where to put the font, how to add people, and a privacy note that `people.json` holds face data and is never committed. Delete `nametag.png`.
- [ ] **Step 7: Manual check.** Run `python nametag.py` and confirm:
  - The window opens and the preview moves.
  - Add a person, type a name and "Add face" three times. Your tag shows that name in the Minecraft font on a dark see-through box.
  - Renaming updates the tag live, and a 26th character is refused.
  - With the unknown text set to "???", a second face (another person, or a photo on a phone) gets "???".
  - Closing the window frees the camera.
- [ ] **Step 8: Run `python test_nametag.py`.** Expected: `ok`. Then commit and push ("Control panel with per-person names and face recognition").
