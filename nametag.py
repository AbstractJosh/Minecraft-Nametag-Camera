"""Draw nametag.png above your head in the webcam feed and send it to the OBS Virtual Camera."""

import math
import sys
import urllib.request
from pathlib import Path

import cv2
import numpy as np

# --- settings: tune these live ---
CAMERA_INDEX = 0
FRAME_SIZE = (1280, 720)  # requested; the camera may give something else
TAG_WIDTH_SCALE = 1.2  # tag width / face width
TAG_GAP = 0.15  # gap between top of face box and tag, in face heights
SMOOTHING = 0.3  # weight of each new frame (lower = steadier but laggier)
LOST_HOLD_FRAMES = 10  # keep the tag this many frames after losing the face

HERE = Path(__file__).parent
MODEL = HERE / "face_detection_yunet_2023mar.onnx"
MODEL_URL = (
    "https://github.com/opencv/opencv_zoo/raw/main/models/"
    "face_detection_yunet/face_detection_yunet_2023mar.onnx"
)
TAG_FILE = HERE / "nametag.png"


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


def placeholder_tag():
    tag = np.zeros((80, 400, 4), np.uint8)
    tag[..., 3] = 160  # translucent black box
    text, font, scale, thick = "Player", cv2.FONT_HERSHEY_SIMPLEX, 1.6, 3
    (w, h), _ = cv2.getTextSize(text, font, scale, thick)
    cv2.putText(tag, text, ((400 - w) // 2, (80 + h) // 2), font, scale,
                (255, 255, 255, 255), thick, cv2.LINE_AA)
    return tag


def load_tag():
    if not TAG_FILE.exists():
        cv2.imwrite(str(TAG_FILE), placeholder_tag())
        print(f"No nametag.png found, wrote a placeholder to {TAG_FILE}")
    tag = cv2.imread(str(TAG_FILE), cv2.IMREAD_UNCHANGED)
    if tag is None:
        sys.exit(f"Can't read {TAG_FILE}")
    if tag.dtype != np.uint8:  # 16-bit PNGs
        tag = (tag / 257).astype(np.uint8)
    if tag.ndim == 2:
        tag = cv2.cvtColor(tag, cv2.COLOR_GRAY2BGRA)
    elif tag.shape[2] == 3:
        tag = cv2.cvtColor(tag, cv2.COLOR_BGR2BGRA)
    return tag


def main():
    import pyvirtualcam

    if not MODEL.exists():
        print("Downloading face model (once)...")
        urllib.request.urlretrieve(MODEL_URL, MODEL)
    tag = load_tag()

    cap = cv2.VideoCapture(CAMERA_INDEX)  # OpenCV 5 can't open DirectShow cameras by index
    cap.set(cv2.CAP_PROP_FRAME_WIDTH, FRAME_SIZE[0])
    cap.set(cv2.CAP_PROP_FRAME_HEIGHT, FRAME_SIZE[1])
    ok, frame = cap.read()
    if not ok:
        sys.exit(f"Camera {CAMERA_INDEX} not available (in use by another app, or wrong CAMERA_INDEX)")
    h, w = frame.shape[:2]
    detector = cv2.FaceDetectorYN.create(str(MODEL), "", (w, h))

    try:
        cam = pyvirtualcam.Camera(w, h, fps=30, fmt=pyvirtualcam.PixelFormat.BGR)
    except RuntimeError as e:
        sys.exit(f"OBS Virtual Camera unavailable ({e}).\n"
                 "If OBS has its virtual camera started, stop it there; otherwise install OBS.")

    smooth = None  # [anchor_x, anchor_y, width, angle]
    lost = LOST_HOLD_FRAMES + 1
    window = "nametag - press Q to quit"
    print(f"Sending {w}x{h} to {cam.device}. Press Q in the preview window to quit.")

    with cam:
        while True:
            ok, frame = cap.read()
            if not ok:
                break
            _, faces = detector.detect(frame)
            if faces is not None and len(faces):
                x, y, fw, fh, rx, ry, lx, ly = max(faces, key=lambda f: f[2] * f[3])[:8]
                # eye line angle in image coords; negate for cv2's counter-clockwise convention
                # ponytail: no angle unwrapping, a face is never rolled near ±180°
                angle = -math.degrees(math.atan2(ly - ry, lx - rx))
                a = math.radians(angle)
                lift = fh / 2 + TAG_GAP * fh  # face centre -> tag bottom, along head's "up"
                target = np.array([
                    x + fw / 2 - math.sin(a) * lift,
                    y + fh / 2 - math.cos(a) * lift,
                    TAG_WIDTH_SCALE * fw,
                    angle,
                ])
                if lost > LOST_HOLD_FRAMES:  # reappeared: jump, don't slide from the old spot
                    smooth = target
                else:
                    smooth = smooth + SMOOTHING * (target - smooth)
                lost = 0
            else:
                lost += 1

            if smooth is not None and lost <= LOST_HOLD_FRAMES:
                overlay_tag(frame, tag, *smooth)

            cam.send(frame)
            cv2.imshow(window, frame)
            if cv2.waitKey(1) & 0xFF in (ord("q"), ord("Q")):
                break
            if cv2.getWindowProperty(window, cv2.WND_PROP_VISIBLE) < 1:
                break

    cap.release()
    cv2.destroyAllWindows()


if __name__ == "__main__":
    main()
