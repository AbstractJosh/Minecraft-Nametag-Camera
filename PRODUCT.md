# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Stack

Delegated: plain HTML/CSS/JS page rendered in a pywebview window (WebView2 on Windows), served by the Python app; no framework and no build step. Chosen because the UI is one screen, the camera/tracking core is Python, and the app ships as a PyInstaller `Nametag Camera.exe`.

## Users

The owner and a few friends they send the app to, on Windows PCs. They are on camera in Discord calls or streams (OBS) and want a Minecraft-style nametag floating above each person's head. Friends receive the app without the owner's help, so first-time setup must explain itself.

## Product Purpose

Nametag Camera reads the webcam, finds every face, and draws a Minecraft-style nametag above each head that follows it in 3D (tilt, turn, lean, distance). The result goes out as the "OBS Virtual Camera" device, so Discord, OBS or any video app can pick it like a normal webcam. Success: you pick "OBS Virtual Camera" in Discord and the tag is just there, stuck to your head, with the right name on the right person.

## Positioning

It recognises specific people: each registered person gets their own name over their own head, and strangers get an optional "unknown" tag. The tag is shot as if it were in the room (perspective, camera softness and compression), not pasted on top.

## Operating Context

- Used alongside Discord and/or OBS while a call or stream is live. Sometimes set up and minimised; sometimes left open beside Discord/OBS to change names or the unknown tag mid-session.
- The window shows a live preview of exactly what the virtual camera sends.
- Registering a face: add a person, type a name, press "Add face" and follow the guided face scan (straight on, left, right, up, down) while they are the biggest face on camera; it saves the face by itself once it has all five views.
- Requires OBS to be installed (for the virtual camera driver), not running. Only one program can use the webcam at a time.

## Capabilities and Constraints

- Names (and the unknown tag) are at most 25 characters; the tag shows exactly what was typed. Blank unknown tag = strangers get no tag.
- Face data is stored as numbers (no photos) in `people.json` next to the exe; it is never committed to the public repo.
- States the UI must cover: starting camera (up to ~15 s), downloading face models (first run without bundled models), live, camera stopped, webcam unavailable, OBS Virtual Camera unavailable/in use, no face in view when adding a face, person with no face samples yet.
- Tuning values (tag size, smoothing, camera look) live in `core.py`, not in the UI.
- Ships as a one-folder PyInstaller build launched by double-clicking `Nametag Camera.exe`; no console window.

## Brand Commitments

- Name: "Nametag Camera".
- App icon: pixel-art empty avatar head with a nametag above it (`icon.ico`), used for the exe, window and taskbar.
- The nametag itself is Minecraft-style: white text in a Minecraft pixel font on a black 40%-opacity box that hugs the text. The font file is user-supplied in `fonts/` and is not redistributed in the repo.

## Evidence on Hand

- `icon.ico` (pixel-art avatar + nametag).
- The user's Minecraft font in `fonts/` (local only, licence unconfirmed).
- No screenshots, testimonials or user data to show; do not invent any.

## Product Principles

- The tag on camera is the product; the window exists to set it up and confirm it's working.
- Glanceable status: whether it's live and what Discord is receiving should be obvious at a look.
- Self-explanatory for a friend opening it for the first time, without slowing down the owner.
- Never lose someone's saved faces by accident.
