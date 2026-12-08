---
name: Nametag Camera
description: A broadcast desk for a webcam that puts Minecraft nametags over real heads.
colors:
  night-arena-ink: "#0d0f14"
  plate: "#1c2230"
  plate-lit: "#252d3e"
  seam: "#2c3446"
  seam-raised: "#3a445a"
  broadcast-white: "#e8ecf2"
  muted-steel: "#8f99ab"
  signal-red: "#ff4655"
  on-cam-cyan: "#3fd0ff"
  on-cam-cyan-hi: "#7fe0ff"
  standby-amber: "#f5b942"
  sky-slate: "#4a5670"
typography:
  display:
    fontFamily: "Barlow Condensed, Barlow, Segoe UI, sans-serif"
    fontSize: "22px"
    fontWeight: 700
    lineHeight: 1.1
    letterSpacing: "0.06em"
  headline:
    fontFamily: "Barlow Condensed, Barlow, Segoe UI, sans-serif"
    fontSize: "20px"
    fontWeight: 700
    lineHeight: 1
    letterSpacing: "0.06em"
  title:
    fontFamily: "Barlow Condensed, Barlow, Segoe UI, sans-serif"
    fontSize: "16px"
    fontWeight: 700
    lineHeight: 1
    letterSpacing: "0.1em"
  body:
    fontFamily: "Barlow, Segoe UI, sans-serif"
    fontSize: "15px"
    fontWeight: 400
    lineHeight: 1.45
  body-small:
    fontFamily: "Barlow, Segoe UI, sans-serif"
    fontSize: "14px"
    fontWeight: 400
    lineHeight: 1.45
  label:
    fontFamily: "Barlow Condensed, Barlow, Segoe UI, sans-serif"
    fontSize: "12px"
    fontWeight: 700
    lineHeight: 1
    letterSpacing: "0.1em"
  button:
    fontFamily: "Barlow Condensed, Barlow, Segoe UI, sans-serif"
    fontSize: "15px"
    fontWeight: 700
    lineHeight: 1
    letterSpacing: "0.08em"
  nametag:
    fontFamily: "Nametag, monospace"
    fontSize: "16px"
    fontWeight: 400
    lineHeight: 1
rounded:
  none: "0px"
spacing:
  xs: "4px"
  sm: "8px"
  md: "10px"
  lg: "16px"
  xl: "24px"
components:
  button-primary:
    backgroundColor: "{colors.on-cam-cyan}"
    textColor: "{colors.night-arena-ink}"
    typography: "{typography.button}"
    rounded: "{rounded.none}"
    padding: "9px 14px 8px"
  button-primary-hover:
    backgroundColor: "{colors.on-cam-cyan-hi}"
  button-secondary:
    backgroundColor: "transparent"
    textColor: "{colors.broadcast-white}"
    typography: "{typography.button}"
    rounded: "{rounded.none}"
    padding: "9px 14px 8px"
  button-secondary-hover:
    backgroundColor: "{colors.plate-lit}"
  button-quiet:
    backgroundColor: "transparent"
    textColor: "{colors.muted-steel}"
    rounded: "{rounded.none}"
    padding: "8px"
  button-danger:
    backgroundColor: "{colors.signal-red}"
    textColor: "{colors.night-arena-ink}"
    typography: "{typography.button}"
    rounded: "{rounded.none}"
    padding: "9px 14px 8px"
  input-text:
    backgroundColor: "{colors.night-arena-ink}"
    textColor: "{colors.broadcast-white}"
    rounded: "{rounded.none}"
    padding: "8px 10px"
  player-plate:
    backgroundColor: "{colors.plate}"
    rounded: "{rounded.none}"
    padding: "12px"
  player-plate-live:
    backgroundColor: "{colors.plate-lit}"
  live-bug:
    backgroundColor: "{colors.signal-red}"
    textColor: "{colors.night-arena-ink}"
    rounded: "{rounded.none}"
    padding: "5px 9px 4px"
  nametag:
    backgroundColor: "rgb(0 0 0 / .4)"
    textColor: "#ffffff"
    typography: "{typography.nametag}"
    padding: "3px 3px 2px"
---

# Design System: Nametag Camera

## Overview

**Creative North Star: "The Broadcast Desk"**

The window is an esports production desk, not a settings utility. The camera preview is the player cam that Discord receives, framed with a broadcast lower-third; everyone registered is a player plate on a roster. Night-arena ink sits under slate plates separated by one-pixel seams, and two signal colours do all the talking: red means on air or destructive, cyan means act here or on camera.

Density is operator-grade: compact plates, condensed uppercase labels, tabular numbers for device and face counts. Everything is square-cornered and flat; state is told by colour and border, never by lift. The one element allowed to break the house type is the nametag itself, drawn in the user's Minecraft font as white on 40% black, because the tag on camera is the product.

**Key Characteristics:**
- Dark, flat, square: 0px radius everywhere, 1px seams, no shadows.
- Two signal colours with fixed meanings (red = live / destructive, cyan = primary action / on camera).
- Barlow Condensed uppercase for every heading, label and button; Barlow for sentences.
- The live nametag preview inside each plate is the signature.

## Colors

A night-arena ink ground with slate plates, carried by two broadcast signal colours and one standby amber.

### Primary
- **On-Cam Cyan** (#3fd0ff): the primary action fill (Add face), the on-camera plate border and "On camera" label, the lower-third lead block, filled face-meter segments, focus rings, caret, text selection, and the device name in the output line. Hover lifts to **On-Cam Cyan Hi** (#7fe0ff).

### Secondary
- **Signal Red** (#ff4655): the LIVE bug fill, "Off air" bug and screen titles, and the destructive Remove button. Never decorative.

### Tertiary
- **Standby Amber** (#f5b942): the Starting bug, the face meter of a player with no faces, and failure notes. Warning and waiting only.

### Neutral
- **Night-Arena Ink** (#0d0f14): page ground, input wells, starting/error screen, scrollbar track; also the text colour on cyan and red fills.
- **Plate** (#1c2230): header bar and player plates.
- **Plate Lit** (#252d3e): on-camera plate and button hover fill.
- **Seam** (#2c3446): 1px borders on header, plates and cam frame.
- **Seam Raised** (#3a445a): input and secondary button borders, empty meter segments, dashed empty/add borders, scrollbar thumb.
- **Broadcast White** (#e8ecf2): primary text.
- **Muted Steel** (#8f99ab): secondary text, labels, hints, counts, hovered borders.
- **Sky Slate** (#4a5670): the strip behind each nametag preview, standing in for sky so the 40% black box reads as it will on camera.

### Named Rules
**The Two Signals Rule.** Red means live or destructive; cyan means primary action or on camera. Neither colour is used for anything else, and no third accent joins them (amber is a state, not an accent).

**The Ink-On-Signal Rule.** Text on a red or cyan fill is Night-Arena Ink, never white.

## Typography

**Display Font:** Barlow Condensed (with Barlow, Segoe UI, sans-serif)
**Body Font:** Barlow (with Segoe UI, sans-serif)
**Tag Font:** the user's Minecraft font, loaded as "Nametag" (monospace fallback); served locally, never redistributed.

**Character:** Condensed uppercase with wide tracking reads like broadcast graphics; plain Barlow keeps instructions friendly and legible. Both are self-hosted woff2 at 400 and 700 only.

### Hierarchy
- **Display** (700, 22px, 1.1, 0.06em, uppercase): camera screen state titles (Starting camera, errors).
- **Headline** (700, 20px, 1, 0.06em, uppercase): the app name in the header bar.
- **Title** (700, 16px, 1, 0.1em, uppercase, Muted Steel): section labels such as Roster.
- **Body** (400, 15px, 1.45): base text; screen messages capped at 46ch.
- **Body Small** (400, 14px): hints, notes, status, output line, meter text, confirmation copy.
- **Label** (700, 12px, 0.1em, uppercase, Muted Steel): field labels; "On camera" uses 0.12em in cyan. The LIVE bug is 13px at 0.14em.
- **Button** (700, 15px, 1, 0.08em, uppercase): every button and the lower-third (13px in narrow cams).
- **Nametag** (16px, 1, Minecraft font, white on rgb(0 0 0 / .4)): live tag previews only.

### Named Rules
**The Condensed Caps Rule.** Anything that labels, titles or commands is Barlow Condensed uppercase with positive tracking; anything that explains is Barlow sentence case.

**The Real Tag Rule.** The Minecraft font appears only inside a nametag preview, white on 40% black, hugging the text. It is never used for UI chrome.

## Layout

A fixed 56px header bar over a two-column main grid: the stage (camera, hint, unknown-faces plate) takes the flexible column, the roster takes `clamp(320px, 34vw, 400px)` and scrolls on its own. 24px gutter and page padding. Below 720px the columns stack and the roster stops scrolling independently. The camera is a 16:9 container; under 420px of cam width the lower-third shrinks and drops its second block.

Spacing rhythm: 4px inside fields, 8-10px inside plates and action rows, 12px plate padding, 14-16px between stage and roster blocks, 24px at the page edge. Numbers that change (resolution, fps, face counts) use tabular figures.

## Elevation & Depth

Flat. There are no shadows. Depth is tonal: Ink ground, Plate surfaces, Plate Lit for the active state, separated by 1px Seam borders. Overlays on the camera (lower-third second block, stopped screen) use translucent ink, rgb(13 15 20 / .82-.85).

### Named Rules
**The Seam Rule.** Surfaces separate by a 1px seam or a tonal step, never by shadow or blur.

## Shapes

Square corners everywhere (0px), including inputs and buttons. Solid 1px borders for surfaces and controls; dashed 1px borders mark placeholders and the add-a-player affordance. The face meter is three flat 16x6px segments with 3px gaps. Icons are inline 16px stroked SVG with square caps.

## Components

### Buttons
- **Shape:** square (0px), 1px border, 9px 14px 8px padding, 7px icon gap.
- **Primary:** On-Cam Cyan fill and border, ink text; hover to Cyan Hi. One per plate (Add face).
- **Secondary:** transparent, Seam Raised border, white text; hover Plate Lit fill with Muted Steel border.
- **Quiet:** borderless Muted Steel icon button (8px padding); hover white text on Plate Lit.
- **Danger:** Signal Red fill, ink text; appears only inside a remove confirmation.
- **Add (dashed):** full-width secondary with a dashed border, 11px 14px 10px.
- **States:** press nudges down 1px; disabled is 45% opacity with no hover; focus is a 2px cyan outline offset 2px. Transitions 150ms on the house ease `cubic-bezier(.16, 1, .3, 1)`.

### Inputs / Fields
- **Style:** Ink well, 1px Seam Raised border, 0px radius, 8px 10px padding, Barlow 700 16px, cyan caret.
- **Hover / Focus:** border to Muted Steel on hover, to cyan on focus (border replaces the outline).
- **Label:** Label style above the field with a 4px gap.

### Player Plate (signature)
- **Structure:** Plate surface, 1px Seam border, 12px padding, 10px internal gap: tag strip row, name field, action row (Add face, face meter, quiet remove).
- **Live preview:** the nametag strip re-renders the Minecraft-font tag as the name is typed.
- **On camera:** border turns cyan, surface lifts to Plate Lit, "On camera" label appears; 200ms transition.
- **No faces:** meter text turns amber.
- **Remove:** the action row swaps for an inline confirmation (danger Remove, secondary Keep), focus on Keep.

### Live Bug
Condensed 13px caps at 0.14em in a 1px current-colour box. Starting is amber outline, Live is a solid red fill with ink text, Off air is red outline.

### Player Cam and Lower-Third
16:9 black frame with a Seam border. The lower-third sits 20px off the bottom-left: a cyan block with ink text, then a translucent ink block with white regular-weight text. State screens fill the frame on ink; Starting runs a slow plate-tone sweep (1.6s linear), which reduced motion removes.

## Do's and Don'ts

### Do:
- **Do** keep every corner at 0px and every separator at 1px.
- **Do** use cyan for the single primary action in a plate and for on-camera state, and red only for live and destructive.
- **Do** put ink text on cyan and red fills.
- **Do** set labels, titles and buttons in Barlow Condensed uppercase with 0.06-0.14em tracking.
- **Do** show names in the real Minecraft font on the 40% black box over Sky Slate wherever a tag is previewed.
- **Do** respect reduced motion by dropping all transitions and the starting sweep.

### Don't:
- **Don't** add shadows, blur or rounded corners to plates, buttons or inputs.
- **Don't** use red for emphasis or decoration, or cyan for non-actions.
- **Don't** use the Minecraft font for interface text.
- **Don't** introduce a third accent colour; amber stays reserved for waiting and warnings.
