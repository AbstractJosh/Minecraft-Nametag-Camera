# Minecraft-Nametag-Camera

Puts a Minecraft-style nametag over every face in your webcam feed and sends it to the **OBS Virtual Camera**, so Discord, OBS or any video app can use it like a normal webcam. It recognises the people you register and gives each of them their own tag; the tag follows the head in 3D (tilt, turn, lean, distance) and is softened to match the camera's look.

OBS must be installed (it provides the virtual camera driver) but doesn't need to be running.

## Use it

Open `dist/Nametag Camera/Nametag Camera.exe` (pin it to Start or make a desktop shortcut). Your people, face data and font live in that folder next to the exe.

1. Put a Minecraft font (.ttf or .otf, any name) in `fonts/` next to the exe (not included in this repo). Without it a default font is used.
2. Press **Add player**, type a name (max 25 characters), then press **Add face** and follow the face scan: look straight at the camera, then turn left, right, up and down as the arrows ask. The face is saved once all five views are captured, and the plate's meter fills.
3. In Discord: **Settings → Voice & Video → Camera → OBS Virtual Camera**.

The window:

- **Header:** the LIVE badge and what's being sent (device, resolution, fps, faces in view).
- **Player cam:** exactly what Discord sees; the caption names whoever is on camera.
- **Roster:** one plate per person. It shows their tag in your Minecraft font as you type, lights up cyan while they're on camera, and asks before removing anyone.
- **Tag for unknown faces:** shown over anyone not on the roster; leave it blank for no tag.

Closing the window stops the camera. Don't press "Start Virtual Camera" inside OBS while this runs; they share the same device. If the webcam or virtual camera can't start, the window says why and what to do.

Names and face data are saved to `people.json` (face data as numbers, no photos). It's gitignored: never commit it.

## Build the exe

```
pip install opencv-python pyvirtualcam pillow pywebview pyinstaller
python build.py
```

Output: `dist/Nametag Camera/Nametag Camera.exe`. The build copies the face models, `fonts/` and your `people.json` into that folder (never overwriting saved people there). `python build.py --icon` only redraws `icon.ico`. To run from source instead: `python nametag.py`.

Self-check: `python test_nametag.py` (prints `ok`).

## How it's put together

- `core.py`: face tracking, smoothing, tag rendering and the 3D overlay. Tuning knobs (tag size, gap, smoothing, camera-look softness, recognition threshold) are at the top.
- `nametag.py`: camera loop, OBS Virtual Camera output, and a small server on 127.0.0.1 that feeds the window (live preview stream plus a JSON API for the roster). `CAMERA_INDEX` and the default window size are here.
- `ui/index.html`: the window itself, a web page shown in a pywebview window (WebView2, built into Windows 10/11). Barlow fonts in `ui/fonts/` (SIL Open Font License).
- `build.py`: PyInstaller build and the pixel-art icon.

## Design

The window was designed with [Impeccable](https://github.com/pbakaus/impeccable) (installed in `.claude/` for Claude Code). `PRODUCT.md` records who it's for and what it must do, `DESIGN.md` records the visual system (the "Esports Player Cam" look: colours, type, the player plate), and `.impeccable/` holds its design brief and settings. Keep UI changes consistent with `DESIGN.md`.
