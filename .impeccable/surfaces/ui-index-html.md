---
version: 1
slug: "ui-index-html"
primary_target: "ui/index.html"
related_targets: []
---

Scope: the Nametag Camera app window (ui/index.html served by src/main.rs inside a WebView2 window). Mode: Operate.

Audience and job: the owner and a few friends, on camera in Discord or OBS. They confirm the tag is live, register people, edit names and the unknown tag, sometimes mid-call.

Constraints: names are at most 25 characters; face data never leaves people.json; the Minecraft font is the user's file, served locally; ships inside Nametag Camera.exe with the logo as its icon.

## Direction contract

THESIS: The window is the third app of a set. It looks like Cheetah and InPerson8, and it refuses a style of its own.

OWN-WORLD: The tokens of InPerson8/ui/style.css. Near-black #0b0b0c page, #151516 cards, cream #f4f2ee text and main buttons, gold #dfa94f for live and on camera, #f0868a for problems. Instrument Sans in sentence case, 8px and 12px corners, thin outlines.

STORY: A friend opens it and sees the preview and "Live on OBS Virtual Camera". They read the hint, add a player, type a name, and press the cream Add face button. The meter fills, and the card gets a gold outline when that player is on camera.

FIRST VIEWPORT: Logo and name in a slim header. The preview takes about two thirds of the width, with the Discord hint and the unknown-faces card below it. Player cards and Add player fill the right column. The live status sits in a footer.

FORM: House style. seed: none (pinned) "i want to revamp the ui to look like my other projects cheetah and inperson8"

FINISH: unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance
