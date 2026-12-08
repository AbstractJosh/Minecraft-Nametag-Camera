"""Nametag Camera: puts a Minecraft-style nametag over every face in the webcam feed and sends it
to the OBS Virtual Camera. The window shows the preview and lets you name people and register faces."""

import ctypes
import os
import sys
import threading
import tkinter as tk
import traceback
import urllib.request
from pathlib import Path
from tkinter import messagebox, ttk

# OpenCV's Media Foundation hardware transforms hang while opening some USB webcams; must be set before cv2 loads
os.environ.setdefault("OPENCV_VIDEOIO_MSMF_ENABLE_HW_TRANSFORMS", "0")

import cv2
import numpy as np
import sv_ttk
from PIL import Image, ImageTk

from core import (
    find_font,
    MATCH_THRESHOLD, MAX_NAME, RECOGNIZE_EVERY, Tracker, best_match,
    load_people, overlay_tag, render_tag, save_people,
)

CAMERA_INDEX = 0
FRAME_SIZE = (1280, 720)  # requested; the camera may give something else
PREVIEW_WIDTH = 640
CAMERA_TIMEOUT = 15  # seconds
DETECT_SCORE = 0.6  # face-detector confidence; lower keeps turned heads tracked (default 0.9)

APP = "Nametag Camera"
FROZEN = getattr(sys, "frozen", False)
HERE = Path(sys.executable).parent if FROZEN else Path(__file__).parent  # user data lives next to the exe
RES = Path(getattr(sys, "_MEIPASS", HERE))  # files bundled inside the exe
ICON = RES / "icon.ico"
FONT = find_font(HERE / "fonts")  # whatever .ttf/.otf is in fonts/
PEOPLE = HERE / "people.json"
ZOO = "https://github.com/opencv/opencv_zoo/raw/main/models/"
DETECT_MODEL = HERE / "face_detection_yunet_2023mar.onnx"
RECOG_MODEL = HERE / "face_recognition_sface_2021dec.onnx"

# colours that sit well on the Sun Valley dark theme
MUTED = "#9a9a9a"
PILL = {"starting": "#8a6d1f", "live": "#2e7d4f", "error": "#a33a3a"}


def area(face):
    return face[2] * face[3]


def fail(message):
    """No console in the exe, so errors go in a dialog."""
    messagebox.showerror(APP, message)
    os._exit(1)  # a thread stuck in the camera driver would block a normal exit


def fetch(path, url):
    if not path.exists():
        part = path.with_name(path.name + ".part")
        urllib.request.urlretrieve(url, part)
        os.replace(part, path)  # never leave a half-downloaded model behind


def open_camera():
    """Open the webcam and read one frame. A stuck camera driver can block forever inside OpenCV,
    so do it on a thread and give up after CAMERA_TIMEOUT seconds with a readable message."""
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
        fail(f"The webcam didn't start within {CAMERA_TIMEOUT} seconds.\n\n"
             "Close other apps that might be using it, or unplug and replug it, then open Nametag Camera again.")
    return result["cap"], result["frame"]


class App:
    def __init__(self, root):
        self.root = root
        self.cap = self.cam = None
        self.data = load_people(PEOPLE)
        self.tracker = Tracker()
        self.raw, self.faces = None, []  # last clean frame and its detections, for "Add face"
        self.tag_images = []  # keep PhotoImages alive

        root.title(APP)
        if ICON.exists():
            root.iconbitmap(default=str(ICON))
        root.resizable(False, False)
        root.protocol("WM_DELETE_WINDOW", self.close)
        root.report_callback_exception = self.crashed
        self.limit = (root.register(lambda s: len(s) <= MAX_NAME), "%P")

        # header: icon, title, live status
        header = ttk.Frame(root, padding=(16, 14, 16, 6))
        header.grid(row=0, column=0, columnspan=2, sticky="ew")
        header.columnconfigure(2, weight=1)
        if ICON.exists():
            self.logo = ImageTk.PhotoImage(Image.open(ICON).resize((28, 28), Image.NEAREST))
            ttk.Label(header, image=self.logo).grid(row=0, column=0, padx=(0, 10))
        ttk.Label(header, text=APP, font=("Segoe UI Semibold", 16)).grid(row=0, column=1)
        self.pill = tk.Label(header, font=("Segoe UI Semibold", 9), fg="white", padx=10, pady=3)
        self.pill.grid(row=0, column=3)

        # preview
        card = ttk.Frame(root, style="Card.TFrame", padding=6)
        card.grid(row=1, column=0, sticky="n", padx=(16, 8), pady=(6, 16))
        self.preview = ttk.Label(card)
        self.preview.pack()
        self.show_placeholder("Starting camera…")

        # sidebar
        side = ttk.Frame(root, padding=(8, 6, 16, 16), width=340)
        side.grid(row=1, column=1, sticky="nsew")
        ttk.Label(side, text="People", font=("Segoe UI Semibold", 13)).pack(anchor="w")
        ttk.Label(side, text="Everyone you add gets their own nametag.", foreground=MUTED).pack(anchor="w")
        self.cards = ttk.Frame(side)
        self.cards.pack(fill="x", pady=(10, 6))
        ttk.Button(side, text="+  Add person", command=self.add_person).pack(fill="x")

        ttk.Separator(side).pack(fill="x", pady=16)
        ttk.Label(side, text="Unknown faces", font=("Segoe UI Semibold", 13)).pack(anchor="w")
        ttk.Label(side, text="Shown on anyone not in the list. Leave blank for no tag.",
                  foreground=MUTED, wraplength=320).pack(anchor="w")
        unknown = tk.StringVar(value=self.data["unknown"])
        unknown.trace_add("write", lambda *_: self.set_unknown(unknown.get()))
        ttk.Entry(side, textvariable=unknown, validate="key", validatecommand=self.limit).pack(fill="x", pady=(8, 0))

        self.status = ttk.Label(side, foreground=MUTED, wraplength=320, justify="left")
        self.status.pack(anchor="w", side="bottom", pady=(16, 0))

        self.build_cards()
        self.set_pill("starting", "●  Starting…")

    # --- startup ---
    def start(self):
        import pyvirtualcam

        if not (DETECT_MODEL.exists() and RECOG_MODEL.exists()):
            self.show_placeholder("Downloading face models (once, about 40 MB)…")
            self.root.update()
            try:
                fetch(DETECT_MODEL, ZOO + "face_detection_yunet/" + DETECT_MODEL.name)
                fetch(RECOG_MODEL, ZOO + "face_recognition_sface/" + RECOG_MODEL.name)
            except OSError as e:
                fail(f"Couldn't download the face models ({e}).\n\nCheck your internet connection and try again.")

        self.cap, frame = open_camera()
        h, w = frame.shape[:2]
        self.detector = cv2.FaceDetectorYN.create(str(DETECT_MODEL), "", (w, h))
        self.detector.setScoreThreshold(DETECT_SCORE)
        self.recognizer = cv2.FaceRecognizerSF.create(str(RECOG_MODEL), "")
        try:
            self.cam = pyvirtualcam.Camera(w, h, fps=30, fmt=pyvirtualcam.PixelFormat.BGR)
        except RuntimeError:
            fail("The OBS Virtual Camera isn't available.\n\n"
                 "If OBS has its virtual camera switched on, stop it there. If OBS isn't installed, install it "
                 "(it provides the virtual camera), then open Nametag Camera again.")
        self.set_pill("live", f"●  Live · {self.cam.device}")
        if not self.data["people"]:
            self.say("Click “+ Add person”, type a name, then press “Add face” while they're on camera.")
        self.step()

    # --- look ---
    def set_pill(self, state, text):
        self.pill.config(text=text, bg=PILL[state])

    def say(self, text):
        self.status.config(text=text)

    def show_placeholder(self, text):
        img = np.full((480, PREVIEW_WIDTH, 3), 24, np.uint8)
        (tw, th), _ = cv2.getTextSize(text, cv2.FONT_HERSHEY_SIMPLEX, 0.7, 1)
        cv2.putText(img, text, ((PREVIEW_WIDTH - tw) // 2, 240 + th // 2), cv2.FONT_HERSHEY_SIMPLEX, 0.7,
                    (170, 170, 170), 1, cv2.LINE_AA)
        self.photo = ImageTk.PhotoImage(Image.fromarray(img))
        self.preview.config(image=self.photo)

    def tag_preview(self, name):
        """The person's nametag as it will appear, for their card."""
        tag = render_tag(name, FONT)
        if tag is None:
            return None
        h = 26
        img = Image.fromarray(cv2.cvtColor(tag, cv2.COLOR_BGRA2RGBA))
        img = img.resize((max(1, round(img.width * h / img.height)), h), Image.LANCZOS)
        photo = ImageTk.PhotoImage(img)
        self.tag_images.append(photo)
        return photo

    # --- people ---
    def build_cards(self):
        for child in self.cards.winfo_children():
            child.destroy()
        self.tag_images.clear()
        if not self.data["people"]:
            ttk.Label(self.cards, text="No one added yet.", foreground=MUTED).pack(anchor="w", pady=4)
        for person in self.data["people"]:
            card = ttk.Frame(self.cards, style="Card.TFrame", padding=10)
            card.pack(fill="x", pady=4)
            card.columnconfigure(0, weight=1)

            tag = ttk.Label(card)
            tag.grid(row=0, column=0, columnspan=3, sticky="w", pady=(0, 8))
            name = tk.StringVar(value=person["name"])
            name.trace_add("write", lambda *_, p=person, v=name, t=tag: self.rename(p, v.get(), t))
            self.show_tag(tag, person["name"])
            ttk.Entry(card, textvariable=name, validate="key", validatecommand=self.limit).grid(
                row=1, column=0, columnspan=3, sticky="ew")

            faces = ttk.Label(card)
            faces.grid(row=2, column=0, sticky="w", pady=(8, 0))
            self.show_face_count(faces, person)
            ttk.Button(card, text="Add face", style="Accent.TButton",
                       command=lambda p=person, f=faces: self.add_face(p, f)).grid(row=2, column=1, padx=6, pady=(8, 0))
            ttk.Button(card, text="Remove", command=lambda p=person: self.delete(p)).grid(row=2, column=2, pady=(8, 0))

    def show_tag(self, label, name):
        photo = self.tag_preview(name)
        if photo:
            label.config(image=photo, text="")
        else:
            label.config(image="", text="Type a name below", foreground=MUTED)

    def show_face_count(self, label, person):
        n = len(person["faces"])
        if n:
            label.config(text=f"●  {n} face sample{'s' if n > 1 else ''}", foreground="#5fbf7f")
        else:
            label.config(text="●  No face yet", foreground="#d9a441")

    def save(self):
        save_people(PEOPLE, self.data)

    def rename(self, person, name, tag_label):
        person["name"] = name
        self.show_tag(tag_label, name)
        self.save()

    def set_unknown(self, text):
        self.data["unknown"] = text
        self.save()

    def add_person(self):
        self.data["people"].append({"name": "", "faces": []})
        self.save()
        self.build_cards()
        self.say("Type their name, then press “Add face” 2–3 times while they're the biggest face on camera, "
                 "turning their head a little each time.")

    def delete(self, person):
        who = person["name"] or "this person"
        if not messagebox.askyesno(APP, f"Remove {who}?\n\nTheir saved face samples will be deleted."):
            return
        self.data["people"] = [p for p in self.data["people"] if p is not person]
        for t in self.tracker.tracks:  # forget it on faces already recognised as them
            if t.name is person:
                t.name, t.named = None, False
        self.save()
        self.build_cards()
        self.say(f"Removed {who}.")

    def add_face(self, person, count_label):
        if not self.faces:
            self.say("No face in view. Make sure the person is on camera, then try again.")
            return
        face = max(self.faces, key=area)
        feature = self.recognizer.feature(self.recognizer.alignCrop(self.raw, face))
        person["faces"].append(feature.ravel().tolist())
        self.save()
        for t in self.tracker.tracks:  # re-check everyone now, so the new tag shows straight away
            t.named = False
        self.show_face_count(count_label, person)
        n = len(person["faces"])
        tip = " Add one or two more from slightly different angles." if n < 3 else ""
        self.say(f"Saved a face sample for {person['name'] or 'this person'}.{tip}")

    # --- camera loop ---
    def step(self):
        ok, frame = self.cap.read()
        if not ok:
            self.set_pill("error", "●  Camera stopped")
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

    def crashed(self, exc, value, tb):
        """Unexpected error inside the window: log it next to the app and say so, instead of dying silently."""
        log = HERE / "nametag-error.log"
        log.write_text("".join(traceback.format_exception(exc, value, tb)), encoding="utf-8")
        messagebox.showerror(APP, f"Something went wrong: {value}\n\nDetails were saved to {log}.")

    def close(self):
        if self.cap is not None:
            self.cap.release()
        if self.cam is not None:
            self.cam.close()
        self.root.destroy()


def main():
    if sys.platform == "win32":  # own taskbar icon instead of Python's when run from source
        ctypes.windll.shell32.SetCurrentProcessExplicitAppUserModelID("NametagCamera")
    root = tk.Tk()
    root.withdraw()
    sv_ttk.set_theme("dark")
    root.update()  # let the theme repaint plain tk widgets now, not after we've coloured them
    app = App(root)
    root.deiconify()
    root.update()  # paint the window before the (slow) camera start
    root.after(50, app.start)
    root.mainloop()


if __name__ == "__main__":
    main()
