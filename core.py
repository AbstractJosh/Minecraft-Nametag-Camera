"""Pure logic for the nametag camera: tag drawing, people file, matching, tracking."""

import functools
import json
import math
import os

import cv2
import numpy as np
from PIL import Image, ImageDraw, ImageFont

# --- settings: tune these live ---
TAG_HEIGHT_SCALE = 0.4  # tag height / face height, at REF_FACE_HEIGHT
REF_FACE_HEIGHT = 150  # face height (camera px) of a normal sitting distance
DISTANCE_POWER = 1.6  # tag size ~ face size ** this; 1 = real-world, higher = exaggerates near/far
TAG_GAP = 0.5  # gap between top of face box and tag, in face heights
# One Euro smoothing of [x, y, height, roll, yaw, pitch]: heavy when still, light when moving.
SMOOTH_MIN_CUTOFF = (0.3, 0.3, 0.3, 0.2, 0.2, 0.2)  # Hz; lower = less wobble when sitting still
SMOOTH_BETA = 0.005  # higher = less lag when moving fast
FRAME_RATE = 30  # ponytail: fixed rate for the filter; measure real frame times if the loop drifts far off 30fps
TAG_RESOLUTION = 0.5  # draw the tag at this fraction of camera resolution so it's as soft as the webcam
TAG_JPEG_QUALITY = 35  # compress the tag like the webcam stream (lower = blockier)
TAG_FEATHER = 1.2  # blur on the tag's outline, in camera pixels (higher = softer edges)
LOST_HOLD_FRAMES = 15  # keep a face's tag this many frames after losing it
SKULL_DEPTH = 0.35  # how far behind the face the top of the head pivots, in face heights
PERSPECTIVE = 2.5  # camera distance for the 3D turn, in tag widths (lower = stronger effect)
NOSE_DEPTH = 0.6  # nose tip in front of the eyes, in eye distances (drives the yaw estimate)
NOSE_LEVEL = 0.5  # nose height between eyes (0) and mouth (1) when looking straight ahead
PITCH_GAIN = 150  # degrees of pitch per unit the nose moves away from NOSE_LEVEL
PITCH_TIP = 0.8  # how strongly the tag visibly tips when looking up/down
MAX_YAW, MAX_PITCH = 75, 45  # clamp so the tag never goes edge-on
MATCH_THRESHOLD = 0.363  # SFace cosine score needed to count as a known person
RECOGNIZE_EVERY = 5  # re-check who each face is every N frames
NAME_SWITCH_VOTES = 3  # a face's name changes only after N agreeing checks in a row

# Guided face scan (Add face). Yaw/pitch come from tag_target, so these are its degrees, not real ones.
SCAN_CENTER_YAW = 10  # within this many degrees counts as looking straight at the camera
SCAN_TURN = 22  # degrees of yaw from straight-on that counts as turned left/right
SCAN_TILT = 12  # degrees of pitch from straight-on that counts as chin up/down
SCAN_HOLD = 4  # frames a pose must hold before it's captured (rides out landmark jitter)
SCAN_MIN_FACE = 90  # face height in camera px; smaller asks them to come closer
SCAN_STEPS = {  # pose: (instruction, hint), in the order they're asked for
    "center": ("Look straight at the camera", "Hold still for a moment."),
    "left": ("Turn your head left", "Slowly, until the left arrow lights up."),
    "right": ("Turn your head right", "Slowly, until the right arrow lights up."),
    "up": ("Tilt your chin up", "Just a little, until the top arrow lights up."),
    "down": ("Tilt your chin down", "Just a little, until the bottom arrow lights up."),
}

MAX_NAME = 25
TAG_FONT_SIZE = 64
TAG_BG = (0, 0, 0, 102)  # black, 40% opacity


def overlay_tag(frame, tag, cx, bottom_y, width, angle_deg, yaw_deg=0.0, pitch_deg=0.0, lofi=False):
    """Alpha-blend BGRA `tag` into BGR `frame` in place as a flat card `width` px wide whose
    bottom-centre is pinned at (cx, bottom_y). It is turned in 3D like the head: `yaw_deg` > 0 turns
    it toward image-right, `pitch_deg` > 0 (looking down) tips its top toward the camera, and `angle_deg` rolls it
    counter-clockwise on screen. Anything off-frame is clipped. `lofi` softens and compresses the
    tag (TAG_RESOLUTION, TAG_JPEG_QUALITY) so it matches the webcam's look."""
    th = tag.shape[0] * width / tag.shape[1]
    if width < 1 or th < 1:
        return
    if tag.shape[1] > 2 * width:  # area-shrink first so the pixel font doesn't shimmer when warped
        tag = cv2.resize(tag, (round(width), max(1, round(th))), interpolation=cv2.INTER_AREA)
    h0, w0 = tag.shape[:2]

    yaw, pitch, roll = (math.radians(v) for v in (yaw_deg, pitch_deg, angle_deg))
    focal = PERSPECTIVE * width
    dst = []
    for x, y in ((-width / 2, th), (width / 2, th), (width / 2, 0), (-width / 2, 0)):  # TL TR BR BL, y up
        x, z = x * math.cos(yaw), x * math.sin(yaw)  # turn about the vertical axis
        # tip about the bottom edge; looking down brings the top toward the camera. Real depth is
        # too small to see on a wide, short card, so the top's depth is PITCH_TIP tag-widths.
        y, z = y * math.cos(pitch), z - (y / th) * math.sin(pitch) * PITCH_TIP * width
        x, y = x * math.cos(roll) - y * math.sin(roll), x * math.sin(roll) + y * math.cos(roll)
        s = focal / (focal + z)  # perspective: further away = smaller
        dst.append((cx + x * s, bottom_y - y * s))
    dst = np.float32(dst)

    H, W = frame.shape[:2]
    pad = math.ceil(3 * TAG_FEATHER) + 2 if lofi else 0  # room for the feathered edge to spread
    x0, y0 = np.floor(dst.min(axis=0)).astype(int) - pad
    x1, y1 = np.ceil(dst.max(axis=0)).astype(int) + pad
    fx0, fy0, fx1, fy1 = max(x0, 0), max(y0, 0), min(x1, W), min(y1, H)
    if fx0 >= fx1 or fy0 >= fy1:
        return
    src = np.float32([[0, 0], [w0, 0], [w0, h0], [0, h0]])
    m = cv2.getPerspectiveTransform(src, dst - np.float32([fx0, fy0]))
    card = cv2.warpPerspective(tag, m, (fx1 - fx0, fy1 - fy0), borderValue=(0, 0, 0, 0))
    alpha = card[..., 3].astype(np.float32) / 255
    if lofi:  # feather the outline like a lens would; the card is black outside, so this just fades it
        alpha = cv2.GaussianBlur(alpha, (0, 0), TAG_FEATHER)
    alpha = alpha[..., None]
    roi = frame[fy0:fy1, fx0:fx1]
    blended = (card[..., :3] * alpha + roi * (1 - alpha)).astype(np.uint8)
    if lofi:  # re-shoot just the tag's footprint through a soft, compressed "camera"
        h, w = blended.shape[:2]
        small = cv2.resize(blended, (max(1, round(w * TAG_RESOLUTION)), max(1, round(h * TAG_RESOLUTION))),
                           interpolation=cv2.INTER_AREA)
        _, jpg = cv2.imencode(".jpg", small, [cv2.IMWRITE_JPEG_QUALITY, TAG_JPEG_QUALITY])
        soft = cv2.resize(cv2.imdecode(jpg, cv2.IMREAD_COLOR), (w, h), interpolation=cv2.INTER_LINEAR)
        footprint = cv2.GaussianBlur((alpha[..., 0] > 0.01).astype(np.float32), (0, 0), 1.0)[..., None]
        blended = (soft * footprint + blended * (1 - footprint)).astype(np.uint8)
    roi[:] = blended


def find_font(folder):
    """The first .ttf/.otf file in `folder` (any name), or None."""
    fonts = sorted(p for p in folder.glob("*") if p.suffix.lower() in (".ttf", ".otf"))
    return fonts[0] if fonts else None


@functools.cache
def _font(font_path):
    try:
        return ImageFont.truetype(str(font_path), TAG_FONT_SIZE)
    except (OSError, TypeError, AttributeError):
        print(f"Font {font_path} not usable, using the default font. Put a .ttf/.otf in fonts/.")
        return ImageFont.load_default(TAG_FONT_SIZE)


@functools.lru_cache(maxsize=64)
def render_tag(text, font_path):
    """BGRA image of `text` (cut to 25 chars) in white on the tag background, or None if blank."""
    text = text[:MAX_NAME]
    if not text.strip():
        return None
    font = _font(font_path)
    # Hug the letters like the game does: one font-pixel of background around them. A font-pixel
    # is a seventh of the cap height; top/bottom come from "H"/"g" so every tag is the same height.
    _, cap_top, _, baseline = font.getbbox("H")
    unit = (baseline - cap_top) / 7
    top = cap_top - unit
    bottom = max(font.getbbox("g")[3], baseline + unit)
    # horizontal extent from the actual ink: some pixel fonts pad each glyph's box with spacing
    _, _, w0, h0 = font.getbbox(text)
    probe = Image.new("L", (int(w0) + 2, int(h0) + 2))
    ImageDraw.Draw(probe).text((0, 0), text, font=font, fill=255)
    left, _, right, _ = probe.getbbox() or (0, 0, w0, h0)
    left, right = left - unit, right + unit
    img = Image.new("RGBA", (round(right - left), round(bottom - top)), TAG_BG)
    ImageDraw.Draw(img).text((-left, -top), text, font=font, fill=(255, 255, 255, 255))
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
    """[anchor_x, anchor_y, tag_height, roll, yaw, pitch] for a YuNet face row. The anchor is the
    tag's bottom-centre: a point on top of the head, moved the way the head turns it."""
    x, y, fw, fh, rx, ry, lx, ly, nx, ny, mrx, mry, mlx, mly = (float(v) for v in face[:14])
    r = math.atan2(ly - ry, lx - rx)  # eye-line roll in image coords (y down)

    def level(px, py):  # point relative to the eye midpoint, with the roll undone
        dx, dy = px - (rx + lx) / 2, py - (ry + ly) / 2
        return dx * math.cos(r) + dy * math.sin(r), -dx * math.sin(r) + dy * math.cos(r)

    eye_dist = max(math.hypot(lx - rx, ly - ry), 1.0)
    nose_x, nose_y = level(nx, ny)
    _, mouth_y = level((mrx + mlx) / 2, (mry + mly) / 2)
    yaw = math.degrees(math.atan2(nose_x / eye_dist, NOSE_DEPTH))
    yaw = max(-MAX_YAW, min(MAX_YAW, yaw))
    pitch = (nose_y / max(mouth_y, 1.0) - NOSE_LEVEL) * PITCH_GAIN
    pitch = max(-MAX_PITCH, min(MAX_PITCH, pitch))

    # negate for cv2's counter-clockwise convention
    # ponytail: no angle unwrapping, a face is never rolled near ±180°
    roll = -math.degrees(r)
    a = math.radians(roll)
    lift = (fh / 2 + TAG_GAP * fh) * math.cos(math.radians(pitch))  # looking down brings the top forward
    side = -math.sin(math.radians(yaw)) * SKULL_DEPTH * fh  # skull centre sits behind the face
    ox, oy = side * math.cos(a) - lift * math.sin(a), side * math.sin(a) + lift * math.cos(a)  # y up
    height = TAG_HEIGHT_SCALE * REF_FACE_HEIGHT * (fh / REF_FACE_HEIGHT) ** DISTANCE_POWER
    return np.array([x + fw / 2 + ox, y + fh / 2 - oy, height, roll, yaw, pitch])


class FaceScan:
    """Walks one person through looking straight on, left, right, up and down, keeping one face
    sample per pose. Left/right/up/down are measured from their own straight-on pose, so a face
    whose neutral pitch reads off still works. "left" is the person's left (nose to image-right)."""

    def __init__(self):
        self.samples = {}  # pose -> feature
        self.base = None  # (yaw, pitch) looking straight on
        self.pose, self.held = None, 0
        self.title, self.message = SCAN_STEPS["center"]

    @property
    def done(self):
        return len(self.samples) == len(SCAN_STEPS)

    def pose_of(self, yaw, pitch):
        if self.base is None:
            return "center" if abs(yaw) < SCAN_CENTER_YAW else None
        dy, dp = yaw - self.base[0], pitch - self.base[1]
        if abs(dy) >= SCAN_TURN and abs(dy) >= abs(dp):
            return "left" if dy > 0 else "right"
        if abs(dp) >= SCAN_TILT:
            return "down" if dp > 0 else "up"
        return None

    def update(self, face, feature):
        """Feed this frame's face row (or None). `feature(face)` is called only when a pose is captured."""
        if self.done:
            return
        if face is None or face[3] < SCAN_MIN_FACE:
            self.pose = None
            self.title, self.message = (
                ("Can't see your face", "Look at the camera, with nobody else closer to it.") if face is None
                else ("Come a bit closer", "Your face is too small for a good scan."))
            return
        _, _, _, _, yaw, pitch = tag_target(face)
        pose = self.pose_of(yaw, pitch)
        self.held, self.pose = (self.held + 1 if pose == self.pose else 1), pose
        if pose is not None and pose not in self.samples and self.held >= SCAN_HOLD:
            self.samples[pose] = feature(face)
            if pose == "center":
                self.base = (yaw, pitch)
        todo = [p for p in SCAN_STEPS if p not in self.samples]
        self.title, self.message = SCAN_STEPS[todo[0]] if todo else ("Face added", "")


class OneEuro:
    """One Euro filter (Casiez et al. 2012): a low-pass whose cutoff rises with speed, so values
    hold still when the head is still and keep up when it moves."""

    def __init__(self, x, min_cutoff=SMOOTH_MIN_CUTOFF[0], beta=SMOOTH_BETA, d_cutoff=0.5):
        self.x = np.asarray(x, np.float64).copy()
        self.dx = np.zeros_like(self.x)
        self.min_cutoff, self.beta, self.d_cutoff = min_cutoff, beta, d_cutoff

    @staticmethod
    def _alpha(cutoff):
        return 1 / (1 + FRAME_RATE / (2 * math.pi * cutoff))

    def __call__(self, x):
        x = np.asarray(x, np.float64)
        self.dx += self._alpha(self.d_cutoff) * ((x - self.x) * FRAME_RATE - self.dx)
        self.x += self._alpha(self.min_cutoff + self.beta * np.abs(self.dx)) * (x - self.x)
        return self.x.copy()


class Track:
    """One face followed across frames, with a smoothed tag position and a sticky name."""

    def __init__(self, face):
        self.face = face
        self.smooth = tag_target(face)
        self.filter = OneEuro(self.smooth, np.array(SMOOTH_MIN_CUTOFF))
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
        elif result is None and self.name is not None:
            return  # a turned head failing recognition never drops a known name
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
            t.smooth = t.filter(tag_target(t.face))
        for ti, t in enumerate(self.tracks):
            if ti not in used_t:
                t.lost += 1
        self.tracks = [t for t in self.tracks if t.lost <= LOST_HOLD_FRAMES]
        self.tracks += [Track(f) for di, f in enumerate(faces) if di not in used_d]
