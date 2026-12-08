---
version: 1
slug: "ui-index-html"
primary_target: "ui/index.html"
related_targets: []
---

Scope: the Nametag Camera app window (ui/index.html served by nametag.py inside a pywebview window). Mode: Operate.

Audience and job: the owner and a few friends, on camera in Discord or OBS. They confirm the tag is live, register people, edit names and the unknown tag, sometimes mid-call.

Constraints: names are at most 25 characters; face data never leaves people.json; the Minecraft font is the user's file, served locally; ships inside Nametag Camera.exe with the pixel-avatar icon.

## Direction contract

THESIS: The window is a broadcast desk. The preview is the player cam that Discord receives, and everyone registered is a player plate on a roster. This refuses the category default of a grey settings utility with list rows.

OWN-WORLD: Night-arena ink #0d0f14 ground, #1c2230 plates, #e8ecf2 text, signal red #ff4655 only for LIVE and destructive, cyan #3fd0ff for primary action and on-camera. Barlow Condensed caps for headings, labels and buttons; Barlow for body. Square corners, one-pixel seams.

STORY: A friend opens it and sees LIVE plus the device it sends to. They read the hint, add a player, type a name, and press Add face. The plate fills its face meter and lights up when that player is on camera.

FIRST VIEWPORT: A header bar holds the app name, a LIVE bug and the output line. The player cam takes about two thirds of the width with a broadcast lower-third caption. The roster column holds player plates, Add player, and the unknown-faces plate. Add face sits inside each plate as the primary action.

FORM: Esports Player Cam, the pick candidate in my ordered list. seed:01a94197a6238034. Signature move: each plate shows the player's nametag rendered live in the real Minecraft font as they type, and plates light cyan when that player is on camera, like a broadcast's active-player highlight.

FINISH: unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance
