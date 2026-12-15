"""Nametag Camera: puts a Minecraft-style nametag over every face in the webcam feed and sends it
to the OBS Virtual Camera. The window (ui/index.html in a pywebview window) shows the preview and lets
you name people and register faces; it talks to this file over a small server on 127.0.0.1."""

import ctypes
import json
import os
import sys
import threading
import time
import traceback
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

# OpenCV's Media Foundation hardware transforms hang while opening some USB webcams; must be set before cv2 loads
os.environ.setdefault("OPENCV_VIDEOIO_MSMF_ENABLE_HW_TRANSFORMS", "0")

import cv2

from core import (
    find_font, FaceScan,
    MATCH_THRESHOLD, MAX_NAME, RECOGNIZE_EVERY, Tracker, best_match,
    load_people, overlay_tag, render_tag, save_people,
)

CAMERA_INDEX = 0
FRAME_SIZE = (1280, 720)  # requested; the camera may give something else
PREVIEW_WIDTH = 960
PREVIEW_QUALITY = 80
CAMERA_TIMEOUT = 15  # seconds
DETECT_SCORE = 0.6  # face-detector confidence; lower keeps turned heads tracked (default 0.9)

APP = "Nametag Camera"
FROZEN = getattr(sys, "frozen", False)
HERE = Path(sys.executable).parent if FROZEN else Path(__file__).parent  # user data lives next to the exe
RES = Path(getattr(sys, "_MEIPASS", HERE))  # files bundled inside the exe
ICON = RES / "icon.ico"
UI = RES / "ui"
FONT = find_font(HERE / "fonts")  # whatever .ttf/.otf is in fonts/
PEOPLE = HERE / "people.json"
LOG = HERE / "nametag-error.log"
ZOO = "https://github.com/opencv/opencv_zoo/raw/main/models/"
DETECT_MODEL = HERE / "face_detection_yunet_2023mar.onnx"
RECOG_MODEL = HERE / "face_recognition_sface_2021dec.onnx"


def area(face):
    return face[2] * face[3]


def fetch(path, url):
    if not path.exists():
        part = path.with_name(path.name + ".part")
        urllib.request.urlretrieve(url, part)
        os.replace(part, path)  # never leave a half-downloaded model behind


def open_camera():
    """Open the webcam and read one frame, or (None, None). A stuck camera driver can block forever inside
    OpenCV, so do it on a thread and give up after CAMERA_TIMEOUT seconds."""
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
        return None, None
    return result["cap"], result["frame"]


class Engine:
    """Camera loop plus the people list. The window reads state() and calls the edit methods from
    server threads; self.lock keeps those edits from landing mid-frame."""

    def __init__(self, people_path=PEOPLE):
        self.path = people_path
        self.data = load_people(people_path)
        self.lock = threading.Lock()
        self.tracker = Tracker()
        self.raw, self.faces = None, []  # last clean frame and its detections
        self.scan = None  # (person, FaceScan) while the Add face screen is open
        self.phase, self.title, self.message = "starting", "Starting camera", "This can take up to 15 seconds."
        self.device, self.size, self.fps = "", (0, 0), 0.0
        self.jpeg, self.frame_ready = None, threading.Condition()
        self.cap = self.cam = self.recognizer = None

    # --- camera thread ---
    def run(self):
        try:
            if self.start():
                while True:
                    self.step()
        except Exception:
            LOG.write_text(traceback.format_exc(), encoding="utf-8")
            self.fail("Something went wrong", f"Details were saved to {LOG}. Close Nametag Camera and open it again.")

    def fail(self, title, message):
        self.phase, self.title, self.message = "error", title, message

    def start(self):
        import pyvirtualcam

        if not (DETECT_MODEL.exists() and RECOG_MODEL.exists()):
            self.title, self.message = "Downloading face models", "Only the first time, about 40 MB."
            try:
                fetch(DETECT_MODEL, ZOO + "face_detection_yunet/" + DETECT_MODEL.name)
                fetch(RECOG_MODEL, ZOO + "face_recognition_sface/" + RECOG_MODEL.name)
            except OSError as e:
                return self.fail("Couldn't download the face models",
                                 f"{e}. Check your internet connection, then open Nametag Camera again.")
        self.title, self.message = "Starting camera", "This can take up to 15 seconds."
        self.cap, frame = open_camera()
        if self.cap is None:
            return self.fail("The webcam didn't start",
                             "Close other apps that might be using it, or unplug and replug it, "
                             "then open Nametag Camera again.")
        h, w = frame.shape[:2]
        self.detector = cv2.FaceDetectorYN.create(str(DETECT_MODEL), "", (w, h))
        self.detector.setScoreThreshold(DETECT_SCORE)
        self.recognizer = cv2.FaceRecognizerSF.create(str(RECOG_MODEL), "")
        try:
            self.cam = pyvirtualcam.Camera(w, h, fps=30, fmt=pyvirtualcam.PixelFormat.BGR)
        except RuntimeError:
            return self.fail("OBS Virtual Camera isn't available",
                             "If OBS has its virtual camera switched on, stop it there. If OBS isn't installed, "
                             "install it (it provides the virtual camera), then open Nametag Camera again.")
        self.device, self.size, self.phase = self.cam.device, (w, h), "live"
        return True

    def step(self):
        started = time.perf_counter()
        ok, frame = self.cap.read()
        if not ok:
            self.phase, self.title = "stopped", "Camera stopped"
            self.message = "The webcam stopped sending video. Check it's plugged in; it picks up again by itself."
            time.sleep(0.5)
            return
        _, faces = self.detector.detect(frame)
        with self.lock:
            self.faces = [] if faces is None else list(faces)
            self.raw = frame.copy()
            self.tracker.update(self.faces)
            if self.scan and not self.scan[1].done:
                self.scan_step(*self.scan)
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
        self.phase = "live"
        if self.scan:  # the Add face screen shows itself mirrored, so give it the frame without tags
            frame = self.raw
        small = cv2.resize(frame, (PREVIEW_WIDTH, round(frame.shape[0] * PREVIEW_WIDTH / frame.shape[1])))
        jpeg = cv2.imencode(".jpg", small, [cv2.IMWRITE_JPEG_QUALITY, PREVIEW_QUALITY])[1].tobytes()
        with self.frame_ready:
            self.jpeg = jpeg
            self.frame_ready.notify_all()
        rate = 1 / max(time.perf_counter() - started, 1e-3)  # includes waiting for the camera: real frame rate
        self.fps = rate if not self.fps else self.fps * 0.9 + rate * 0.1

    def scan_step(self, person, scan):
        scan.update(max(self.faces, key=area) if self.faces else None,
                    lambda face: self.recognizer.feature(self.recognizer.alignCrop(self.raw, face)).ravel().tolist())
        if scan.done:
            person["faces"] += scan.samples.values()
            self.save()
            scan.message = f"Saved {len(scan.samples)} views of {person['name'] or 'this player'}. Their tag shows up whenever they're on camera."
            for t in self.tracker.tracks:  # re-check everyone now, so the new tag shows straight away
                t.named = False

    # --- what the window reads and edits ---
    def state(self):
        with self.lock:
            on_camera = {id(t.name) for t in self.tracker.tracks if t.name is not None and t.lost == 0}
            return {
                "phase": self.phase, "title": self.title, "message": self.message,
                "device": self.device, "width": self.size[0], "height": self.size[1], "fps": round(self.fps),
                "faces": len(self.faces), "unknown": self.data["unknown"],
                "people": [{"name": p["name"], "faces": len(p["faces"]), "live": id(p) in on_camera}
                           for p in self.data["people"]],
                "scan": self.scan and {
                    "name": self.scan[0]["name"], "got": list(self.scan[1].samples), "done": self.scan[1].done,
                    "title": self.scan[1].title, "message": self.scan[1].message,
                },
            }

    def save(self):
        save_people(self.path, self.data)

    def add_person(self):
        with self.lock:
            self.data["people"].append({"name": "", "faces": []})
            self.save()

    def rename(self, i, name):
        with self.lock:
            self.data["people"][i]["name"] = str(name)[:MAX_NAME]
            self.save()

    def set_unknown(self, text):
        with self.lock:
            self.data["unknown"] = str(text)[:MAX_NAME]
            self.save()

    def remove(self, i):
        with self.lock:
            person = self.data["people"].pop(i)
            if self.scan and self.scan[0] is person:
                self.scan = None
            for t in self.tracker.tracks:  # forget it on faces already recognised as them
                if t.name is person:
                    t.name, t.named = None, False
            self.save()

    def start_scan(self, i):
        with self.lock:
            self.scan = (self.data["people"][i], FaceScan())

    def stop_scan(self):
        with self.lock:
            self.scan = None


class Handler(BaseHTTPRequestHandler):
    """Serves the window's page, the preview stream and a tiny JSON API, to this machine only."""
    FILES = {"/": UI / "index.html", "/icon.ico": ICON, "/tag-font": FONT}
    TYPES = {".html": "text/html; charset=utf-8", ".ico": "image/x-icon", ".woff2": "font/woff2",
             ".otf": "font/otf", ".ttf": "font/ttf"}

    def log_message(self, *args):  # no console in the exe
        pass

    def local(self):
        # refuse pages from other sites (DNS rebinding) and cross-site form posts
        return self.headers.get("Host", "").startswith("127.0.0.1:")

    def send(self, code, body, kind="application/json"):
        self.send_response(code)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        engine = self.server.engine
        path = self.path.split("?")[0]
        if not self.local():
            return self.send(403, b"{}")
        if path == "/api/state":
            return self.send(200, json.dumps(engine.state()).encode())
        if path == "/stream":
            return self.stream(engine)
        file = self.FILES.get(path)
        if path.startswith("/fonts/"):
            file = UI / "fonts" / Path(path).name  # .name: no ../ escapes
        if file is None or not file.is_file():
            return self.send(404, b"not found", "text/plain")
        self.send(200, file.read_bytes(), self.TYPES.get(file.suffix.lower(), "application/octet-stream"))

    def stream(self, engine):
        self.send_response(200)
        self.send_header("Content-Type", "multipart/x-mixed-replace; boundary=frame")
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        last = None
        try:
            while True:
                with engine.frame_ready:
                    engine.frame_ready.wait_for(lambda: engine.jpeg is not last, timeout=1)
                    jpeg = last = engine.jpeg
                if jpeg is None:
                    continue
                self.wfile.write(b"--frame\r\nContent-Type: image/jpeg\r\nContent-Length: "
                                 + str(len(jpeg)).encode() + b"\r\n\r\n" + jpeg + b"\r\n")
        except OSError:  # the window closed or reloaded the stream
            pass

    def do_POST(self):
        engine = self.server.engine
        if not self.local() or self.headers.get("X-Nametag") != "1":
            return self.send(403, b"{}")
        body = json.loads(self.rfile.read(int(self.headers.get("Content-Length") or 0)) or b"{}")
        parts = self.path.strip("/").split("/")  # api/people/<i>/<action>
        try:
            if parts == ["api", "people"]:
                engine.add_person()
            elif parts == ["api", "scan", "stop"]:
                engine.stop_scan()
            elif parts == ["api", "unknown"]:
                engine.set_unknown(body.get("text", ""))
            elif parts[:2] == ["api", "people"] and len(parts) == 4:
                i, action = int(parts[2]), parts[3]
                if action == "name":
                    engine.rename(i, body.get("name", ""))
                elif action == "remove":
                    engine.remove(i)
                elif action == "scan":
                    engine.start_scan(i)
                else:
                    raise IndexError
            else:
                raise IndexError
        except (IndexError, ValueError):
            return self.send(404, b'{"ok": false}')
        self.send(200, b'{"ok": true}')


def serve(engine):
    """Start the window's server on a free port; returns it (server.server_address has the port)."""
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    server.daemon_threads = True
    server.engine = engine
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


def main():
    try:
        import webview

        if sys.platform == "win32":  # own taskbar icon instead of Python's when run from source
            ctypes.windll.shell32.SetCurrentProcessExplicitAppUserModelID("NametagCamera")
        engine = Engine()
        port = serve(engine).server_address[1]
        threading.Thread(target=engine.run, daemon=True).start()
        webview.create_window(APP, f"http://127.0.0.1:{port}/", width=898, height=659, min_size=(760, 560),
                              background_color="#0d0f14")
        webview.start(icon=str(ICON) if ICON.exists() else None)
    except Exception:
        LOG.write_text(traceback.format_exc(), encoding="utf-8")
        ctypes.windll.user32.MessageBoxW(None, f"Nametag Camera couldn't start. Details were saved to {LOG}.", APP, 0x10)
    os._exit(0)  # a thread stuck in the camera driver would block a normal exit


if __name__ == "__main__":
    main()
