# Custom names and face recognition: design

Builds on `2026-12-08-nametag-design.md` (head-tracked tag on the OBS Virtual Camera).

## Intent
The user streams or calls with their webcam, using `nametag.py` to put a Minecraft-style nametag over heads. They want to type what the tags say and to have a handful of known people (themselves included) get their own tag automatically. Other people may walk into view.

## Goals
- A control panel in the same program as the camera: live preview, a list of people, a name box for each and "Add face" to register a face from the live video.
- Every face in view gets checked. Registered people get their own tag. Everyone else gets the "unknown" tag, and leaving that blank means no tag.
- The tag shows exactly what was typed, at most **25 characters**. It is drawn in **`fonts/Minecraft.ttf`** in white text on a **black background at 80% opacity**.
- Name changes show on the camera immediately, with no restart.
- Tags don't flicker between people standing close together.

## Non-goals
- Random name generation, colours or styles per name, more than a handful of people, running the editor on another machine.

## Anti-goals
- Saving people's face data anywhere public. `people.json` holds face data and never goes in the repo.
- A heavyweight app. Use only what's installed: OpenCV, Pillow, tkinter (stdlib), pyvirtualcam.

## Constraints
- One program owns the webcam, so face registration happens in the same process as the camera.
- `fonts/Minecraft.ttf` was supplied by the user and its licence is unknown. It stays out of the repo (gitignored) and the README says where to put it. If it's missing, fall back to Pillow's default font with a printed warning.
- Python 3.14 on Windows. OpenCV 5.1 has `cv2.FaceDetectorYN` and `cv2.FaceRecognizerSF`.

## Approaches
- **B. One program with a control panel (picked).** The camera loop and the panel share one process, so "Add face" uses the live frame directly. It's the lightest option: no communication between programs. The cost is that closing the panel stops the camera.
- A. A separate `namer.py` app talking to the camera script through `people.json` plus a request file for snapshots. This means two programs and file signalling, and was rejected.

## Design

### Window (tkinter, same process)
```
+-------------------------------------+---------------------------------+
|                                     | People                          |
|        live preview (scaled)        | [Josh____________] (3) [Add face] [x] |
|   shows the same frame sent to the  | [Sam_____________] (1) [Add face] [x] |
|   virtual camera                    | [+ Add person]                  |
|                                     | Unknown faces: [???_______]     |
|                                     | status: "Added face for Josh"   |
+-------------------------------------+---------------------------------+
```
- The name boxes can't take more than 25 characters (tkinter `validatecommand`), and longer names in the JSON are cut to 25 on load. Edits save to `people.json` and take effect on the next frame.
- The number in brackets is how many face samples that person has. "Add face" stores one sample from the largest face in the current frame; if there's no face, the status says so. The status line suggests adding 2-3 samples from different angles.
- `[x]` deletes the person (no confirm dialog, YAGNI).
- The camera loop runs on tkinter's `after()` timer, not a thread. Closing the window releases the webcam and the virtual camera.

### Data: `people.json` (next to the script, gitignored)
```json
{"unknown": "", "people": [{"name": "Josh", "faces": [[128 floats], ...]}]}
```
It stores embeddings only, no photos. The file is written whenever something changes. A missing or corrupt file starts empty; a corrupt file is renamed to `people.json.bad` rather than overwritten.

### Recognition
- SFace model `face_recognition_sface_2021dec.onnx` is downloaded once next to the script, like the YuNet model.
- An embedding is `recognizer.feature(recognizer.alignCrop(frame, face_row))`. A face matches the person with the highest cosine score over all their samples, if that score is at least `MATCH_THRESHOLD = 0.363` (OpenCV's published SFace cosine threshold). Otherwise it's unknown.

### Multiple faces and stable tags
- Detections are matched to existing tracks by nearest face centre, within one face-width. Unmatched detections start new tracks, and a track is dropped after `LOST_HOLD_FRAMES` frames unseen. Each track keeps its own smoothed `[anchor_x, anchor_y, height, angle]`, as `nametag.py` does today.
- Each track is recognised every `RECOGNIZE_EVERY = 5` frames. A new track uses its first result straight away. After that, its name only changes when a different result comes back `NAME_SWITCH_VOTES = 3` times in a row.

### Tag look
- Rendered with Pillow: white text, padding of 0.25 × font size all round, background RGBA (0,0,0,204). Rendered once per distinct text at font size 64 and cached.
- Tag size follows face height, not text length, so long names get wider tags instead of tinier text: tag height = `TAG_HEIGHT_SCALE (0.3)` × face height. This replaces `TAG_WIDTH_SCALE`, and `overlay_tag` gets `width = height × tag aspect ratio`.
- `nametag.png` and the placeholder are no longer used.

## Left to the builder
- Exact widget styling, preview scale and file layout. Split into modules only if `nametag.py` gets unwieldy.
- The final defaults for `TAG_HEIGHT_SCALE` and the thresholds, tuned live.

## Claude's calls (for the user to check)
- The unknown tag defaults to blank, so strangers are untagged until you type something.
- Face samples are stored as numbers only, no photos, in a gitignored `people.json`.
- Tag height follows face size, so long names make wider tags.
- `fonts/` is gitignored until you confirm the font's licence.
- Two faces matching the same person both show that name. This is rare with a handful of people, and adding a one-name-per-face rule is easy if it happens.
- Startup errors (camera busy, virtual camera unavailable) exit with the same one-line messages as today.
