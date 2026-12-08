"""Pure logic for the nametag camera: tag drawing, people file, matching, tracking."""

import functools
import json
import math
import os

import cv2
import numpy as np
from PIL import Image, ImageDraw, ImageFont

# --- settings: tune these live ---
TAG_HEIGHT_SCALE = 0.3  # tag height / face height
TAG_GAP = 0.15  # gap between top of face box and tag, in face heights
SMOOTHING = 0.3  # weight of each new frame (lower = steadier but laggier)
LOST_HOLD_FRAMES = 10  # keep a face's tag this many frames after losing it
MATCH_THRESHOLD = 0.363  # SFace cosine score needed to count as a known person
RECOGNIZE_EVERY = 5  # re-check who each face is every N frames
NAME_SWITCH_VOTES = 3  # a face's name changes only after N agreeing checks in a row

MAX_NAME = 25
TAG_FONT_SIZE = 64
TAG_BG = (0, 0, 0, 204)  # black, 80% opacity


def overlay_tag(frame, tag, cx, bottom_y, width, angle_deg):
    """Alpha-blend BGRA `tag` into BGR `frame` in place, `width` px wide, rotated
    `angle_deg` (counter-clockwise on screen) with its bottom-centre at (cx, bottom_y)."""
    tw = int(round(width))
    th = int(round(tag.shape[0] * width / tag.shape[1]))
    if tw < 1 or th < 1:
        return
    img = cv2.resize(tag, (tw, th), interpolation=cv2.INTER_AREA)

    # rotate about the tag's centre onto a canvas big enough for the corners
    m = cv2.getRotationMatrix2D((tw / 2, th / 2), angle_deg, 1.0)
    cos, sin = abs(m[0, 0]), abs(m[0, 1])
    nw, nh = int(math.ceil(tw * cos + th * sin)), int(math.ceil(tw * sin + th * cos))
    m[0, 2] += nw / 2 - tw / 2
    m[1, 2] += nh / 2 - th / 2
    img = cv2.warpAffine(img, m, (nw, nh), borderValue=(0, 0, 0, 0))

    # tag centre sits half a tag-height "up" (along the rotated axis) from the anchor
    a = math.radians(angle_deg)
    centre_x = cx - math.sin(a) * th / 2
    centre_y = bottom_y - math.cos(a) * th / 2
    x0, y0 = int(round(centre_x - nw / 2)), int(round(centre_y - nh / 2))

    H, W = frame.shape[:2]
    fx0, fy0 = max(x0, 0), max(y0, 0)
    fx1, fy1 = min(x0 + nw, W), min(y0 + nh, H)
    if fx0 >= fx1 or fy0 >= fy1:
        return
    src = img[fy0 - y0 : fy1 - y0, fx0 - x0 : fx1 - x0]
    alpha = src[..., 3:4].astype(np.float32) / 255
    roi = frame[fy0:fy1, fx0:fx1]
    roi[:] = (src[..., :3] * alpha + roi * (1 - alpha)).astype(np.uint8)


@functools.cache
def _font(font_path):
    try:
        return ImageFont.truetype(str(font_path), TAG_FONT_SIZE)
    except OSError:
        print(f"Font {font_path} not found, using the default font. Put Minecraft.ttf in fonts/.")
        return ImageFont.load_default(TAG_FONT_SIZE)


@functools.lru_cache(maxsize=64)
def render_tag(text, font_path):
    """BGRA image of `text` (cut to 25 chars) in white on the tag background, or None if blank."""
    text = text[:MAX_NAME]
    if not text.strip():
        return None
    font = _font(font_path)
    left, _, right, _ = font.getbbox(text)
    ascent, descent = font.getmetrics()  # fixed height, so every tag is the same height
    pad = round(0.25 * TAG_FONT_SIZE)
    img = Image.new("RGBA", (right - left + 2 * pad, ascent + descent + 2 * pad), TAG_BG)
    ImageDraw.Draw(img).text((pad - left, pad), text, font=font, fill=(255, 255, 255, 255))
    tag = cv2.cvtColor(np.asarray(img), cv2.COLOR_RGBA2BGRA)
    tag.flags.writeable = False  # cached and shared between frames
    return tag


def load_people(path):
    """Read people.json. A missing file gives empty defaults; a broken one is kept as .bad."""
    empty = {"unknown": "", "people": []}
    if not path.exists():
        return empty
    try:
        raw = json.loads(path.read_text(encoding="utf-8"))
        return {
            "unknown": str(raw.get("unknown", ""))[:MAX_NAME],
            "people": [
                {"name": str(p["name"])[:MAX_NAME], "faces": [[float(x) for x in f] for f in p["faces"]]}
                for p in raw.get("people", [])
            ],
        }
    except (ValueError, TypeError, KeyError, AttributeError):
        bad = path.with_name(path.name + ".bad")
        os.replace(path, bad)
        print(f"{path.name} was unreadable, moved it to {bad.name} and started fresh")
        return empty


def save_people(path, data):
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_text(json.dumps(data), encoding="utf-8")
    os.replace(tmp, path)  # atomic: a crash mid-write never leaves a half file


def best_match(feature, people, threshold):
    """The person dict whose closest face sample has the highest cosine score >= threshold, else None.
    Returns the dict itself (not the name) so a rename shows on an already-recognised face."""
    f = np.asarray(feature, np.float32).ravel()
    f = f / (np.linalg.norm(f) or 1)
    best, best_score = None, threshold
    for person in people:
        if not person["faces"]:
            continue
        samples = np.asarray(person["faces"], np.float32)
        samples = samples / np.linalg.norm(samples, axis=1, keepdims=True)
        score = float((samples @ f).max())
        if score >= best_score:
            best, best_score = person, score
    return best


def tag_target(face):
    """[anchor_x, anchor_y, tag_height, angle] for a YuNet face row (anchor = tag's bottom-centre)."""
    x, y, fw, fh, rx, ry, lx, ly = (float(v) for v in face[:8])
    # eye line angle in image coords; negate for cv2's counter-clockwise convention
    # ponytail: no angle unwrapping, a face is never rolled near ±180°
    angle = -math.degrees(math.atan2(ly - ry, lx - rx))
    a = math.radians(angle)
    lift = fh / 2 + TAG_GAP * fh  # face centre -> tag bottom, along the head's "up"
    return np.array([x + fw / 2 - math.sin(a) * lift, y + fh / 2 - math.cos(a) * lift,
                     TAG_HEIGHT_SCALE * fh, angle])


class Track:
    """One face followed across frames, with a smoothed tag position and a sticky name."""

    def __init__(self, face):
        self.face = face
        self.smooth = tag_target(face)
        self.lost = 0
        self.age = 0
        self.name = None
        self.named = False
        self.candidate = None
        self.votes = 0

    def vote(self, result):
        """Feed one recognition result; the name only changes after NAME_SWITCH_VOTES in a row."""
        if not self.named:
            self.name, self.named = result, True
        elif result == self.name:
            self.candidate, self.votes = None, 0
        elif result == self.candidate:
            self.votes += 1
        else:
            self.candidate, self.votes = result, 1
        if self.votes >= NAME_SWITCH_VOTES:
            self.name, self.candidate, self.votes = result, None, 0


class Tracker:
    def __init__(self):
        self.tracks = []

    def update(self, faces):
        """Match this frame's face rows to tracks by nearest centre (within one face-width)."""
        def centre(f):
            return np.array([f[0] + f[2] / 2, f[1] + f[3] / 2])

        pairs = sorted(
            (float(np.linalg.norm(centre(t.face) - centre(f))), ti, di)
            for ti, t in enumerate(self.tracks)
            for di, f in enumerate(faces)
        )
        used_t, used_d = set(), set()
        for dist, ti, di in pairs:
            if ti in used_t or di in used_d or dist > faces[di][2]:
                continue
            used_t.add(ti)
            used_d.add(di)
            t = self.tracks[ti]
            t.face, t.lost, t.age = faces[di], 0, t.age + 1
            t.smooth = t.smooth + SMOOTHING * (tag_target(t.face) - t.smooth)
        for ti, t in enumerate(self.tracks):
            if ti not in used_t:
                t.lost += 1
        self.tracks = [t for t in self.tracks if t.lost <= LOST_HOLD_FRAMES]
        self.tracks += [Track(f) for di, f in enumerate(faces) if di not in used_d]
