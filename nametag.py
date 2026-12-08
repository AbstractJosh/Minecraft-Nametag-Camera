"""Nametag Camera: puts a Minecraft-style nametag over every face in the webcam feed and sends it
to the OBS Virtual Camera. The window shows the preview and lets you name people and register faces."""

import os
import sys
import threading
import tkinter as tk
import urllib.request
from pathlib import Path

# OpenCV's Media Foundation hardware transforms hang while opening some USB webcams; must be set before cv2 loads
os.environ.setdefault("OPENCV_VIDEOIO_MSMF_ENABLE_HW_TRANSFORMS", "0")

import cv2
from PIL import Image, ImageTk

from core import (
    find_font,
    MATCH_THRESHOLD, MAX_NAME, RECOGNIZE_EVERY, LOST_HOLD_FRAMES, Tracker, best_match,
    load_people, overlay_tag, render_tag, save_people,
)

CAMERA_INDEX = 0
FRAME_SIZE = (1280, 720)  # requested; the camera may give something else
PREVIEW_WIDTH = 640
CAMERA_TIMEOUT = 15  # seconds
DETECT_SCORE = 0.6  # face-detector confidence; lower keeps turned heads tracked (default 0.9)

HERE = Path(__file__).parent
FONT = find_font(HERE / "fonts")  # whatever .ttf/.otf is in fonts/
PEOPLE = HERE / "people.json"
ZOO = "https://github.com/opencv/opencv_zoo/raw/main/models/"
DETECT_MODEL = HERE / "face_detection_yunet_2023mar.onnx"
RECOG_MODEL = HERE / "face_recognition_sface_2021dec.onnx"


def fetch(path, url):
    if not path.exists():
        print(f"Downloading {path.name} (once)...")
        part = path.with_name(path.name + ".part")
        urllib.request.urlretrieve(url, part)
        os.replace(part, path)  # never leave a half-downloaded model behind


def open_camera():
    """Open the webcam and read one frame. A stuck camera driver can block forever inside OpenCV,
    so do it on a thread and give up after CAMERA_TIMEOUT seconds with a readable message."""
    print(f"Opening camera {CAMERA_INDEX}...")
    result = {}

    def worker():
        cap = cv2.VideoCapture(CAMERA_INDEX)  # OpenCV 5 can't open DirectShow cameras by index
        cap.set(cv2.CAP_PROP_FRAME_WIDTH, FRAME_SIZE[0])
        cap.set(cv2.CAP_PROP_FRAME_HEIGHT, FRAME_SIZE[1])
        ok, frame = cap.read()
        result.update(cap=cap, ok=ok, frame=frame)

    thread = threading.Thread(target=worker, daemon=True)
    thread.start()
    thread.join(CAMERA_TIMEOUT)
    if thread.is_alive() or not result.get("ok"):
        print(f"Camera {CAMERA_INDEX} didn't start within {CAMERA_TIMEOUT}s. Close other apps using it, "
              "or unplug and replug the webcam. Wrong camera? Change CAMERA_INDEX in nametag.py.")
        os._exit(1)  # a thread stuck in the camera driver would block a normal exit
    return result["cap"], result["frame"]


def area(face):
    return face[2] * face[3]


class App:
    def __init__(self, root, cap, cam, detector, recognizer):
        self.root, self.cap, self.cam = root, cap, cam
        self.detector, self.recognizer = detector, recognizer
        self.data = load_people(PEOPLE)
        self.tracker = Tracker()
        self.raw, self.faces = None, []  # last clean frame and its detections, for "Add face"

        root.title("Nametag Camera")
        root.protocol("WM_DELETE_WINDOW", self.close)
        self.preview = tk.Label(root)
        self.preview.grid(row=0, column=0, padx=8, pady=8)
        side = tk.Frame(root)
        side.grid(row=0, column=1, sticky="n", padx=8, pady=8)

        self.limit = (root.register(lambda s: len(s) <= MAX_NAME), "%P")
        tk.Label(side, text="People", font=("Segoe UI", 11, "bold")).pack(anchor="w")
        self.rows = tk.Frame(side)
        self.rows.pack(anchor="w", fill="x")
        tk.Button(side, text="+ Add person", command=self.add_person).pack(anchor="w", pady=(4, 12))

        tk.Label(side, text="Unknown faces (blank = no tag):").pack(anchor="w")
        unknown = tk.StringVar(value=self.data["unknown"])
        unknown.trace_add("write", lambda *_: self.set_unknown(unknown.get()))
        tk.Entry(side, textvariable=unknown, width=28, validate="key", validatecommand=self.limit).pack(anchor="w")

        self.status = tk.Label(side, wraplength=320, justify="left", fg="#555",
                               text="Add a person, type a name, then press Add face 2-3 times "
                                    "from different angles.")
        self.status.pack(anchor="w", pady=(12, 0))

        self.build_rows()
        self.root.after(1, self.step)

    # --- people panel ---
    def build_rows(self):
        for child in self.rows.winfo_children():
            child.destroy()
        for i, person in enumerate(self.data["people"]):
            name = tk.StringVar(value=person["name"])
            name.trace_add("write", lambda *_, p=person, v=name: self.rename(p, v.get()))
            tk.Entry(self.rows, textvariable=name, width=28, validate="key",
                     validatecommand=self.limit).grid(row=i, column=0, pady=2)
            count = tk.Label(self.rows, text=f"({len(person['faces'])})", width=4)
            count.grid(row=i, column=1)
            tk.Button(self.rows, text="Add face",
                      command=lambda p=person, c=count: self.add_face(p, c)).grid(row=i, column=2, padx=2)
            tk.Button(self.rows, text="x", width=2,
                      command=lambda p=person: self.delete(p)).grid(row=i, column=3)

    def save(self):
        save_people(PEOPLE, self.data)

    def rename(self, person, name):
        person["name"] = name
        self.save()

    def set_unknown(self, text):
        self.data["unknown"] = text
        self.save()

    def add_person(self):
        self.data["people"].append({"name": "", "faces": []})
        self.save()
        self.build_rows()

    def delete(self, person):
        self.data["people"] = [p for p in self.data["people"] if p is not person]
        for t in self.tracker.tracks:  # forget it on faces already recognised as them
            if t.name is person:
                t.name, t.named = None, False
        self.save()
        self.build_rows()

    def add_face(self, person, count_label):
        if not self.faces:
            self.status.config(text="No face in view.")
            return
        face = max(self.faces, key=area)
        feature = self.recognizer.feature(self.recognizer.alignCrop(self.raw, face))
        person["faces"].append(feature.ravel().tolist())
        self.save()
        n = len(person["faces"])
        count_label.config(text=f"({n})")
        self.status.config(text=f"Added face for {person['name'] or '(unnamed)'} ({n} samples). "
                                "Add 2-3 from different angles. Uses the biggest face in view.")

    # --- camera loop ---
    def step(self):
        ok, frame = self.cap.read()
        if not ok:
            self.status.config(text="Camera stopped sending frames.")
            self.root.after(500, self.step)
            return
        _, faces = self.detector.detect(frame)
        self.faces = [] if faces is None else list(faces)
        self.raw = frame.copy()
        self.tracker.update(self.faces)

        for t in self.tracker.tracks:
            if t.lost == 0 and (not t.named or t.age % RECOGNIZE_EVERY == 0):
                feature = self.recognizer.feature(self.recognizer.alignCrop(self.raw, t.face))
                t.vote(best_match(feature, self.data["people"], MATCH_THRESHOLD))
            text = t.name["name"] if t.name is not None else self.data["unknown"]
            tag = render_tag(text, FONT)
            if tag is not None:
                ax, ay, h, roll, yaw, pitch = t.smooth
                overlay_tag(frame, tag, ax, ay, h * tag.shape[1] / tag.shape[0], roll, yaw, pitch, lofi=True)

        self.cam.send(frame)
        small = cv2.resize(frame, (PREVIEW_WIDTH, round(frame.shape[0] * PREVIEW_WIDTH / frame.shape[1])))
        self.photo = ImageTk.PhotoImage(Image.fromarray(cv2.cvtColor(small, cv2.COLOR_BGR2RGB)))
        self.preview.config(image=self.photo)
        self.root.after(1, self.step)

    def close(self):
        self.cap.release()
        self.cam.close()
        self.root.destroy()


def main():
    import pyvirtualcam

    fetch(DETECT_MODEL, ZOO + "face_detection_yunet/" + DETECT_MODEL.name)
    fetch(RECOG_MODEL, ZOO + "face_recognition_sface/" + RECOG_MODEL.name)

    cap, frame = open_camera()
    h, w = frame.shape[:2]
    detector = cv2.FaceDetectorYN.create(str(DETECT_MODEL), "", (w, h))
    detector.setScoreThreshold(DETECT_SCORE)
    recognizer = cv2.FaceRecognizerSF.create(str(RECOG_MODEL), "")

    try:
        cam = pyvirtualcam.Camera(w, h, fps=30, fmt=pyvirtualcam.PixelFormat.BGR)
    except RuntimeError as e:
        sys.exit(f"OBS Virtual Camera unavailable ({e}).\n"
                 "If OBS has its virtual camera started, stop it there; otherwise install OBS.")
    print(f"Sending {w}x{h} to {cam.device}. Close the window to stop.")

    App(tk.Tk(), cap, cam, detector, recognizer)
    tk.mainloop()


if __name__ == "__main__":
    main()
