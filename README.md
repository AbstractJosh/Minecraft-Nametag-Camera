# Minecraft-Nametag-Camera

Puts an image (`nametag.png`) above your head in your webcam feed and sends it to the **OBS Virtual Camera**, so Discord or OBS can use it like a normal webcam. OBS must be installed (for the virtual camera driver) but doesn't need to be running.

```
pip install opencv-python pyvirtualcam
python nametag.py
```

Then pick **OBS Virtual Camera** as your camera in Discord / OBS. Press Q in the preview window to quit.

- Swap in your own `nametag.png` (transparent PNG works best). A placeholder is created if none exists.
- Tune `CAMERA_INDEX`, `TAG_WIDTH_SCALE`, `TAG_GAP`, `SMOOTHING` at the top of `nametag.py`.
- Don't press "Start Virtual Camera" inside OBS while this runs; they share the same device.
- Self-check: `python test_nametag.py`
