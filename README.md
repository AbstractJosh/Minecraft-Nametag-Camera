# Minecraft-Nametag-Camera

Puts a Minecraft-style nametag over every face in your webcam feed and sends it to the **OBS Virtual Camera**, so Discord or OBS can use it like a normal webcam. OBS must be installed (for the virtual camera driver) but doesn't need to be running.

**Run it:** open `dist/Nametag Camera/Nametag Camera.exe` (pin it to Start or make a desktop shortcut). Your people, face data and font live in that folder next to the exe.

**Build the exe** (after changing the code):
```
pip install opencv-python pyvirtualcam pillow pywebview pyinstaller
python build.py
```
It copies the face models, `fonts/` and your `people.json` into `dist/Nametag Camera/` (never overwriting saved people there). To run from source instead: `python nametag.py`.

1. Put a Minecraft font (.ttf or .otf, any name) in `fonts/` (not included in this repo). Without it a default font is used.
2. In the window: **Add player**, type a name (max 25 characters), then press **Add face** 2-3 times while that person is the biggest face in view, turning slightly between presses.
3. Pick **OBS Virtual Camera** as your camera in Discord / OBS. Closing the window stops the camera.

- **Tag for unknown faces** sets the tag for anyone not registered; leave it blank for no tag.
- Names and face data are saved to `people.json`. It holds face data, so it's gitignored: never commit it.
- Tuning knobs (tag size, gap, smoothing, camera-look softness, recognition threshold) are at the top of `core.py`; `CAMERA_INDEX` is in `nametag.py`.
- Don't press "Start Virtual Camera" inside OBS while this runs; they share the same device.
- The window is a web page in a WebView2 window (built into Windows 10/11); its files are in `ui/`.
- Self-check: `python test_nametag.py`
