---
name: Nametag Camera
description: A quiet dark window for a webcam that puts Minecraft nametags over real heads.
colors:
  page: "#0b0b0c"
  card: "#151516"
  raised: "#1f1f21"
  raised-hi: "#2a2a2c"
  text: "#f4f2ee"
  text-hover: "#dcd9d2"
  secondary: "#a8a7a3"
  muted: "#8b8a87"
  accent: "#dfa94f"
  bad: "#f0868a"
  off: "#333336"
  sky: "#55555a"
typography:
  heading:
    fontFamily: "Instrument Sans, Segoe UI, system-ui, sans-serif"
    fontSize: "16px"
    fontWeight: 600
    lineHeight: 1.5
  app-name:
    fontFamily: "Instrument Sans, Segoe UI, system-ui, sans-serif"
    fontSize: "15px"
    fontWeight: 600
    lineHeight: 1.6
  body:
    fontFamily: "Instrument Sans, Segoe UI, system-ui, sans-serif"
    fontSize: "14px"
    fontWeight: 400
    lineHeight: 1.43
  small:
    fontFamily: "Instrument Sans, Segoe UI, system-ui, sans-serif"
    fontSize: "13px"
    fontWeight: 400
    lineHeight: 1.54
  nametag:
    fontFamily: "Nametag, monospace"
    fontSize: "16px"
    fontWeight: 400
    lineHeight: 1
rounded:
  sm: "6px"
  md: "8px"
  lg: "12px"
spacing:
  xs: "4px"
  sm: "8px"
  md: "12px"
  lg: "16px"
components:
  button:
    backgroundColor: "{colors.raised}"
    textColor: "{colors.text}"
    typography: "{typography.small}"
    rounded: "{rounded.md}"
    padding: "0 12px"
    height: "32px"
  button-hover:
    backgroundColor: "{colors.raised-hi}"
  button-primary:
    backgroundColor: "{colors.text}"
    textColor: "{colors.page}"
    rounded: "{rounded.md}"
  button-primary-hover:
    backgroundColor: "{colors.text-hover}"
  button-danger:
    backgroundColor: "{colors.raised}"
    textColor: "{colors.bad}"
  button-icon:
    textColor: "{colors.muted}"
    rounded: "{rounded.sm}"
    size: "28px"
  input-text:
    backgroundColor: "{colors.page}"
    textColor: "{colors.text}"
    rounded: "{rounded.md}"
    padding: "0 10px"
    height: "36px"
  card:
    backgroundColor: "{colors.card}"
    rounded: "{rounded.lg}"
    padding: "12px"
  nametag:
    backgroundColor: "rgb(0 0 0 / 40%)"
    textColor: "#ffffff"
    typography: "{typography.nametag}"
    padding: "3px 3px 2px"
---

# Design System: Nametag Camera

## Overview

**Creative North Star: "One of the set"**

Nametag Camera is the third app beside Cheetah and InPerson8, and it uses their house style as it is. The reference is `InPerson8/ui/style.css`: the tokens at the top of `ui/index.html` carry the same names and values. When the house style changes there, change it here.

The window is near-black with dark grey cards, cream text and one gold accent. It stays quiet so that the preview and the names stand out.

## Colors

- **Page** (#0b0b0c): the window, and the wells of text fields.
- **Card** (#151516): player cards, the unknown-faces card, the face scan.
- **Raised** (#1f1f21) and **Raised Hi** (#2a2a2c): buttons, and buttons under the pointer.
- **Text** (#f4f2ee), **Secondary** (#a8a7a3), **Muted** (#8b8a87): main text, supporting text, icons and placeholders.
- **Accent** (#dfa94f): the circle in the logo. It marks what is live, on camera or already captured, plus focus rings, the caret and selected text.
- **Bad** (#f0868a): problems, off air, and removing a player.
- **Off** (#333336): the unfilled part of a meter.
- **Sky** (#55555a): behind a tag preview, so its 40% black box shows.
- **Lines:** Text at 10%, or 18% for dashed outlines, hovered fields and the dialog.

**The Gold Means On Rule.** Gold says something is live, on camera or done. It never fills a button.

**The Cream Button Rule.** Cream marks the next thing to do: Add face for a player with no face yet, Done after a scan. Every other button is Raised.

## Typography

Instrument Sans at 400 and 600, self-hosted, always in sentence case. Headings are 16px, body text is 14px, and buttons, notes and status are 13px. Numbers that change use tabular figures.

**The Real Tag Rule.** The Minecraft font appears only inside a tag preview, white on 40% black, hugging the text. The font is the user's own file.

## Layout

A 48px header with the logo, name and version, then two columns, then a 52px footer with the live status. The left column holds the preview, the Discord hint and the unknown-faces card. The right column holds the player cards, `clamp(320px, 34vw, 400px)` wide. The cards scroll on their own, and Add player stays in view below them. The page margin is 16px, and the gap between cards is 12px. Below 720px the columns stack.

The window keeps the normal Windows title bar, set to dark.

## Elevation & Depth

Flat, with no shadows. Surfaces step from Page to Card to Raised and are outlined with a 1px line. The face scan dims the window behind it with 60% black.

## Shapes

Corners are 12px on cards, the preview, Add player and the dialog, 8px on buttons, fields and captions, and 6px on icon buttons and tag strips. Icons are drawn on a 24px grid with a 1.5px round stroke and shown at 16px. The logo is a gold circle with a white shape, like the other two: a blocky head under a nametag. The same drawing is `#mark` in `ui/index.html` and, on a near-black rounded square, `icon.ico`.

## Components

- **Player card:** tag preview, name field, then Add face, the face meter and the bin. The preview changes as the name is typed. While the player is on camera, the outline turns gold and "On camera" appears. The bin swaps the bottom row for a question with Remove and Keep, with the focus on Keep.
- **Face meter:** five 12x4px bars that fill in gold, with the count beside them. Hidden until there is a face.
- **Preview:** 16:9 with a caption at the bottom left, naming who is on camera. The starting, off-air and error screens cover it.
- **Live status:** a 6px dot and one line. The dot is gold when live, Bad when off air and Muted while starting. The size, frame rate and faces in view are on the right.
- **Face scan:** a dialog with a mirrored preview and four round arrows. The next arrow is outlined in gold and pulses. Captured ones are filled with gold.
- **Update notice:** a Card strip under the header with one line of 13px text and underlined text buttons, as in InPerson8. The version number at the right of the header is a Muted text button that looks for updates.
- **Buttons:** 32px tall. They shrink to 98% when pressed. Colours change over 150ms with `cubic-bezier(0.22, 1, 0.36, 1)`.

## Do's and Don'ts

- **Do** copy a value from InPerson8 or Cheetah before inventing one.
- **Do** keep text in sentence case.
- **Do** drop all motion when Windows asks for reduced motion.
- **Don't** use gold for decoration or for buttons.
- **Don't** use the Minecraft font for interface text.
- **Don't** add shadows, gradients or a second accent colour. The moving sheen on the starting screen is the only gradient.
