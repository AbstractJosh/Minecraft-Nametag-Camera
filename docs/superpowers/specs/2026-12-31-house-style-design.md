# House style: make Nametag Camera look like Cheetah and InPerson8

Approved 2026-12-31. A small change: one page restyled, a new logo, two lines of window setup.

**Why.** Cheetah and InPerson8 share one look. Nametag Camera should read as the third app of the set.

**Goals**
- Same tokens as `InPerson8/ui/style.css`: near-black page, dark grey cards, cream main buttons, gold accent, soft red for problems and delete, Instrument Sans, 8px and 12px corners, thin outlines, sentence case.
- Gold means live or on camera. A player's card is outlined in gold while they are on camera.
- Live status sits in a footer bar.
- Add face is cream until that player has a face saved, then a plain button.
- New logo in the family's pattern, a gold circle with a white shape: a blocky head under a nametag. Used in the window, the taskbar and the exe, in place of the pixel-art icon.

**Stays.** Layout, features, the server API, and the tag previews in the user's Minecraft font.

**Left out.** A welcome screen (this window gets opened mid-call) and light mode (the other two have none).

**Approaches**
- *Restyle the page in place, keep the Windows title bar but dark* (picked). Cheetah's main window works this way.
- *Frameless with our own window buttons, like InPerson8.* Needs drag, resize and button code in Rust for little visible gain.
- *One stylesheet shared by the three apps.* They are separate repositories and this one builds into a single exe, so sharing costs more than copying about 15 tokens.
