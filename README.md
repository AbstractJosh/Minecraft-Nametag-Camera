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

Needs Rust (GNU toolchain) and MinGW, both per-user installs:

```
winget install Rustlang.Rustup BrechtSanders.WinLibs.POSIX.MSVCRT
rustup default stable-x86_64-pc-windows-gnu
cargo build --release
```

Output: `target/release/nametag-camera.exe`, a single file with the face models, window and fonts built in. Copy it into `dist/Nametag Camera/` as `Nametag Camera.exe`, next to your `fonts/` and `people.json`. The first build downloads the face models (about 40 MB) with curl.

Face detection runs on ONNX Runtime 1.17 or newer, loaded from `onnxruntime.dll`. Windows 11 ships one in System32 (Windows ML uses it). If yours doesn't, put `onnxruntime.dll` from an [ONNX Runtime release](https://github.com/microsoft/onnxruntime/releases) next to the exe.

To run from source: `cargo run --release` (uses this folder's `fonts/` and `people.json`). Self-check: `cargo test`.

## How it's put together

- `src/core.rs`: tag rendering, the 3D overlay, smoothing, tracking, the face scan and the people file. Tuning knobs (tag size, gap, smoothing, camera-look softness, recognition threshold) are at the top.
- `src/faces.rs`: YuNet face detection and SFace face features, ported from OpenCV's so the face data already saved keeps working.
- `src/camera.rs`: the webcam, through Windows Media Foundation.
- `src/vcam.rs`: OBS Virtual Camera output (the shared-memory frame queue OBS's camera device reads).
- `src/main.rs`: camera loop, plus a small server on 127.0.0.1 that feeds the window (live preview stream plus a JSON API for the roster), and the window itself (WebView2, built into Windows 10/11). `CAMERA_INDEX` and the window size are here.
- `ui/index.html`: the window's page. Barlow fonts in `ui/fonts/` (SIL Open Font License).
- `build.rs`: fetches the face models on the first build and gives the exe its pixel-art icon (`icon.ico`).

## Design

The window was designed with [Impeccable](https://github.com/pbakaus/impeccable) (installed in `.claude/` for Claude Code). `PRODUCT.md` records who it's for and what it must do, `DESIGN.md` records the visual system (the "Esports Player Cam" look: colours, type, the player plate), and `.impeccable/` holds its design brief and settings. Keep UI changes consistent with `DESIGN.md`.
