"""Draw a nametag above your head in the webcam feed and send it to the OBS Virtual Camera."""

import math
import sys
import urllib.request
from pathlib import Path

import cv2
import numpy as np

from core import overlay_tag, render_tag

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
FONT = HERE / "fonts" / "Minecraft.ttf"


def main():
    import pyvirtualcam

    if not MODEL.exists():
        print("Downloading face model (once)...")
        urllib.request.urlretrieve(MODEL_URL, MODEL)
    tag = render_tag("Player", FONT)  # per-person names arrive in the control panel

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
