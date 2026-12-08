# Minecraft-Nametag-Camera

Puts a Minecraft-style nametag over every face in your webcam feed and sends it to the **OBS Virtual Camera**, so Discord or OBS can use it like a normal webcam. OBS must be installed (for the virtual camera driver) but doesn't need to be running.

```
pip install opencv-python pyvirtualcam pillow
python nametag.py
```

1. Put a Minecraft font (.ttf or .otf, any name) in `fonts/` (not included in this repo). Without it a default font is used.
2. In the window: **+ Add person**, type a name (max 25 characters), then press **Add face** 2-3 times while that person is the biggest face in view, turning slightly between presses.
3. Pick **OBS Virtual Camera** as your camera in Discord / OBS. Closing the window stops the camera.

- **Unknown faces** sets the tag for anyone not registered; leave it blank for no tag.
- Names and face data are saved to `people.json`. It holds face data, so it's gitignored: never commit it.
- Tuning knobs (tag size, gap, smoothing, camera-look softness, recognition threshold) are at the top of `core.py`; `CAMERA_INDEX` is in `nametag.py`.
- Don't press "Start Virtual Camera" inside OBS while this runs; they share the same device.
- Self-check: `python test_nametag.py`
