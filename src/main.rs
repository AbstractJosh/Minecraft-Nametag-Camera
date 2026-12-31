#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Nametag Camera: puts a Minecraft-style nametag over every face in the webcam feed and sends it
//! to the OBS Virtual Camera. The window (ui/index.html in a WebView2 window) shows the preview and
//! lets you name people and register faces; it talks to this file over a small server on 127.0.0.1.

mod camera;
mod core;
mod faces;
mod update;
mod vcam;

use std::collections::HashMap;
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use ab_glyph::FontVec;
use image::{RgbImage, RgbaImage, imageops};
use serde_json::{Value, json};
use tiny_http::{Header, Method, Request, Response};

use crate::camera::Camera;
use crate::core::*;
use crate::faces::{Detector, Face, Recognizer};
use crate::update::Release;
use crate::vcam::VirtualCam;

const CAMERA_INDEX: usize = 0;
const FRAME_SIZE: (u32, u32) = (1280, 720); // requested; the camera may give something else
const PREVIEW_WIDTH: u32 = 960;
const PREVIEW_QUALITY: u8 = 80;
const CAMERA_TIMEOUT: Duration = Duration::from_secs(15);
const DETECT_SCORE: f32 = 0.6; // face-detector confidence; lower keeps turned heads tracked (default 0.9)

const APP: &str = "Nametag Camera";
static DETECT_MODEL: &[u8] = include_bytes!("../face_detection_yunet_2023mar.onnx");
static RECOG_MODEL: &[u8] = include_bytes!("../face_recognition_sface_2021dec.onnx");
static INDEX_HTML: &[u8] = include_bytes!("../ui/index.html");
static ICON: &[u8] = include_bytes!("../icon.ico");
static UI_FONTS: [(&str, &[u8]); 2] = [
    ("instrument-sans-latin.woff2", include_bytes!("../ui/fonts/instrument-sans-latin.woff2")),
    ("instrument-sans-latin-ext.woff2", include_bytes!("../ui/fonts/instrument-sans-latin-ext.woff2")),
];

type Res<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Where people.json, fonts/ and the error log live: next to the exe (the project folder under cargo run).
fn home() -> PathBuf {
    if let Some(dir) = std::env::var_os("CARGO_MANIFEST_DIR") {
        return dir.into();
    }
    std::env::current_exe().ok().and_then(|p| p.parent().map(Into::into)).unwrap_or_default()
}

/// What the window says about updates. Phases: "" (nothing), checking, newest, offline, offered, downloading, ready, failed.
#[derive(Default)]
struct Update {
    phase: &'static str,
    release: Option<Release>,
}

struct State {
    data: People,
    tracker: Tracker,
    faces: Vec<Face>,                // this frame's detections
    scan: Option<(u64, FaceScan)>,   // (person id, scan) while the Add face screen is open
    phase: &'static str,
    title: String,
    message: String,
    device: &'static str,
    size: (u32, u32),
    fps: f64,
    tags: HashMap<String, Option<RgbaImage>>, // rendered tags by text
    update: Update,
}

/// Camera loop plus the people list. The window reads state() and calls the edit methods from
/// server threads; the state lock keeps those edits from landing mid-frame.
struct Engine {
    path: PathBuf,
    exe: PathBuf,
    font_path: Option<PathBuf>,
    font: FontVec,
    state: Mutex<State>,
    preview: Mutex<(u64, Arc<Vec<u8>>)>, // (frame number, JPEG) for the window
    frame_ready: Condvar,
}

impl Engine {
    fn new(path: PathBuf, font_path: Option<PathBuf>) -> Engine {
        let state = State {
            data: load_people(&path),
            tracker: Tracker::default(),
            faces: Vec::new(),
            scan: None,
            phase: "starting",
            title: "Starting camera".into(),
            message: "This can take up to 15 seconds.".into(),
            device: "",
            size: (0, 0),
            fps: 0.0,
            tags: HashMap::new(),
            update: Update::default(),
        };
        let font = load_font(font_path.as_deref());
        let exe = std::env::current_exe().unwrap_or_default();
        Engine { path, exe, font_path, font, state: Mutex::new(state), preview: Default::default(), frame_ready: Condvar::new() }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn fail(&self, title: &str, message: &str) {
        let mut s = self.lock();
        (s.phase, s.title, s.message) = ("error", title.into(), message.into());
    }

    // --- camera thread ---
    fn run(self: Arc<Self>) {
        let watchdog = self.clone(); // a stuck camera driver can block forever inside open()
        std::thread::spawn(move || {
            std::thread::sleep(CAMERA_TIMEOUT);
            if watchdog.lock().phase == "starting" {
                watchdog.fail(
                    "The webcam didn't start",
                    "Close other apps that might be using it, or unplug and replug it, then open Nametag Camera again.",
                );
            }
        });
        let error = match catch_unwind(AssertUnwindSafe(|| self.live())) {
            Ok(Ok(())) => return,
            Ok(Err(e)) => format!("{e:?}"),
            Err(panic) => panic.downcast_ref::<String>().cloned().or(panic.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default(),
        };
        let log = home().join("nametag-error.log");
        let _ = std::fs::write(&log, error);
        self.fail(
            "Something went wrong",
            &format!("Details were saved to {}. Close Nametag Camera and open it again.", log.display()),
        );
    }

    fn live(&self) -> Res<()> {
        let mut frame = RgbImage::new(0, 0);
        let mut last_frame = Instant::now();
        let cam = match Camera::open(CAMERA_INDEX, FRAME_SIZE) {
            Ok(cam) if matches!(cam.read(&mut frame), Ok(true)) => cam,
            _ => {
                self.fail(
                    "The webcam didn't start",
                    "Close other apps that might be using it, or unplug and replug it, then open Nametag Camera again.",
                );
                return Ok(());
            }
        };
        let (w, h) = frame.dimensions();
        let mut detector = Detector::new(DETECT_MODEL, w, h, DETECT_SCORE)?;
        let mut recognizer = Recognizer::new(RECOG_MODEL)?;
        let Ok(mut out) = VirtualCam::new(w, h, 30.0) else {
            self.fail(
                "OBS Virtual Camera isn't available",
                "If OBS has its virtual camera switched on, stop it there. If OBS isn't installed, install it (it provides the virtual camera), then open Nametag Camera again.",
            );
            return Ok(());
        };
        {
            let mut s = self.lock();
            (s.device, s.size, s.phase) = (vcam::DEVICE, (w, h), "live");
        }
        loop {
            self.step(&cam, &mut frame, &mut last_frame, &mut detector, &mut recognizer, &mut out)?;
        }
    }

    fn step(
        &self, cam: &Camera, frame: &mut RgbImage, last_frame: &mut Instant, detector: &mut Detector,
        recognizer: &mut Recognizer, out: &mut VirtualCam,
    ) -> Res<()> {
        let started = Instant::now();
        if !matches!(cam.read(frame), Ok(true)) {
            {
                let mut s = self.lock();
                (s.phase, s.title) = ("stopped", "Camera stopped".into());
                s.message = "The webcam stopped sending video. Check it's plugged in; it picks up again by itself.".into();
            }
            std::thread::sleep(Duration::from_millis(500));
            return Ok(());
        }
        let camera_rate = 1.0 / last_frame.elapsed().as_secs_f64().max(1e-3); // real frames/s, for the smoothing
        *last_frame = Instant::now();
        let found = detector.detect(frame)?;
        let raw = frame.clone(); // clean frame: recognition and the Add face screen
        let mut feature = |f: &Face| recognizer.feature(&raw, f);
        let scanning = {
            let mut guard = self.lock();
            let s = &mut *guard;
            s.faces = found;
            s.tracker.update(&s.faces, camera_rate.clamp(5.0, 60.0));
            if let Some((id, scan)) = &mut s.scan
                && !scan.done()
            {
                let biggest = s.faces.iter().max_by(|a, b| (a[2] * a[3]).total_cmp(&(b[2] * b[3])));
                scan.update(biggest, |f| feature(f).expect("face feature"));
                if scan.done() {
                    if let Some(p) = s.data.people.iter_mut().find(|p| p.id == *id) {
                        p.faces.extend(scan.samples.iter().map(|(_, f)| f.clone()));
                        let who = if p.name.is_empty() { "this player" } else { &p.name };
                        scan.message = format!(
                            "Saved {} views of {who}. Their tag shows up whenever they're on camera.",
                            scan.samples.len()
                        );
                    }
                    save_people(&self.path, &s.data)?;
                    for t in &mut s.tracker.tracks {
                        t.named = false; // re-check everyone now, so the new tag shows straight away
                    }
                }
            }
            for t in &mut s.tracker.tracks {
                if t.lost == 0 && (!t.named || t.age % RECOGNIZE_EVERY == 0) {
                    t.vote(best_match(&feature(&t.face)?, &s.data.people, MATCH_THRESHOLD));
                }
                let person = t.name.and_then(|id| s.data.people.iter().find(|p| p.id == id));
                let text = person.map_or(&s.data.unknown, |p| &p.name);
                if s.tags.len() > 64 {
                    s.tags.clear(); // ponytail: wipe instead of LRU; names rarely change
                }
                let tag = s.tags.entry(text.clone()).or_insert_with(|| render_tag(text, &self.font));
                if let Some(tag) = tag {
                    let [ax, ay, h, roll, yaw, pitch] = t.smooth;
                    let width = h * tag.width() as f64 / tag.height() as f64;
                    overlay_tag(frame, tag, ax, ay, width, roll, yaw, pitch, true);
                }
            }
            s.scan.is_some()
        };

        out.send(frame);
        // the Add face screen shows itself mirrored, so give it the frame without tags
        let shown = if scanning { &raw } else { &*frame };
        let jpeg = preview_jpeg(shown)?;
        {
            let mut p = self.preview.lock().unwrap_or_else(|e| e.into_inner());
            *p = (p.0 + 1, Arc::new(jpeg));
        }
        self.frame_ready.notify_all();
        let rate = 1.0 / started.elapsed().as_secs_f64().max(1e-3); // includes waiting for the camera: real frame rate
        let mut s = self.lock();
        s.phase = "live";
        s.fps = if s.fps == 0.0 { rate } else { s.fps * 0.9 + rate * 0.1 };
        Ok(())
    }

    // --- updates ---
    /// Look for a newer version. Only says that there is none, or no connection, if the user `asked`.
    fn check_update(&self, asked: bool) {
        {
            let mut s = self.lock();
            if matches!(s.update.phase, "checking" | "downloading" | "ready") {
                return;
            }
            s.update = Update { phase: if asked { "checking" } else { "" }, release: None };
        }
        let found = update::look(update::VERSION);
        self.lock().update = match found {
            Ok(Some(release)) => Update { phase: "offered", release: Some(release) },
            Ok(None) if asked => Update { phase: "newest", release: None },
            Err(_) if asked => Update { phase: "offline", release: None },
            _ => Update::default(), // the next start looks again
        };
    }

    fn install_update(&self) {
        let release = {
            let mut s = self.lock();
            let Some(release) = s.update.release.clone().filter(|_| matches!(s.update.phase, "offered" | "failed")) else { return };
            s.update.phase = "downloading";
            release
        };
        let result = update::install(&release, &self.exe);
        if let Err(e) = &result {
            let _ = std::fs::write(home().join("nametag-error.log"), format!("update: {e}"));
        }
        self.lock().update.phase = if result.is_ok() { "ready" } else { "failed" };
    }

    // --- what the window reads and edits ---
    fn state(&self) -> Value {
        let s = self.lock();
        let live: Vec<u64> = s.tracker.tracks.iter().filter(|t| t.lost == 0).filter_map(|t| t.name).collect();
        let name_of = |id: u64| s.data.people.iter().find(|p| p.id == id).map_or("", |p| p.name.as_str());
        let update = s.update.release.as_ref();
        json!({
            "version": update::shown(update::VERSION),
            "update": {
                "phase": s.update.phase, "version": update.map(|r| &r.version),
                "percent": update.filter(|_| s.update.phase == "downloading").map(|r| update::percent(r, &self.exe)),
            },
            "phase": s.phase, "title": s.title, "message": s.message,
            "device": s.device, "width": s.size.0, "height": s.size.1, "fps": s.fps.round() as i64,
            "faces": s.faces.len(), "unknown": s.data.unknown,
            "people": s.data.people.iter()
                .map(|p| json!({"name": p.name, "faces": p.faces.len(), "live": live.contains(&p.id)}))
                .collect::<Vec<_>>(),
            "scan": s.scan.as_ref().map(|(id, scan)| json!({
                "name": name_of(*id), "got": scan.samples.iter().map(|x| x.0).collect::<Vec<_>>(),
                "done": scan.done(), "title": scan.title, "message": scan.message,
            })),
        })
    }

    /// Apply a change to the people list and save it. Err(404) if `change` returns None.
    fn edit(&self, change: impl FnOnce(&mut State) -> Option<()>) -> Result<(), u16> {
        let mut s = self.lock();
        change(&mut s).ok_or(404u16)?;
        save_people(&self.path, &s.data).map_err(|_| 500u16)
    }

    /// POST api/people, api/unknown, api/scan/stop, api/people/<i>/(name|remove|scan), api/update/(check|never|install|restart)
    fn post(&self, path: &str, body: &Value) -> Result<(), u16> {
        let text = |key: &str| cut(body.get(key).and_then(Value::as_str).unwrap_or(""));
        let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
        match parts[..] {
            ["api", "people"] => self.edit(|s| {
                s.data.people.push(Person { name: String::new(), faces: Vec::new(), id: new_id() });
                Some(())
            }),
            ["api", "scan", "stop"] => {
                self.lock().scan = None;
                Ok(())
            }
            ["api", "unknown"] => self.edit(|s| {
                s.data.unknown = text("text");
                Some(())
            }),
            ["api", "update", action] => match action {
                "check" => {
                    if self.lock().data.skip_updates {
                        self.edit(|s| Some(s.data.skip_updates = false))?; // they want to know again
                    }
                    self.check_update(true);
                    Ok(())
                }
                "never" => self.edit(|s| {
                    s.data.skip_updates = true;
                    s.update = Update::default();
                    Some(())
                }),
                "install" => {
                    self.install_update();
                    Ok(())
                }
                "restart" if self.lock().update.phase == "ready" => update::restart(&self.exe).map_err(|_| 500),
                _ => Err(404),
            },
            ["api", "people", i, action] => {
                let i: usize = i.parse().map_err(|_| 404u16)?;
                match action {
                    "name" => self.edit(|s| {
                        s.data.people.get_mut(i)?.name = text("name");
                        Some(())
                    }),
                    "remove" => self.edit(|s| {
                        if i >= s.data.people.len() {
                            return None;
                        }
                        let id = s.data.people.remove(i).id;
                        if s.scan.as_ref().is_some_and(|(sid, _)| *sid == id) {
                            s.scan = None;
                        }
                        for t in s.tracker.tracks.iter_mut().filter(|t| t.name == Some(id)) {
                            (t.name, t.named) = (None, false); // forget it on faces already recognised as them
                        }
                        Some(())
                    }),
                    "scan" => {
                        let mut s = self.lock();
                        let id = s.data.people.get(i).ok_or(404u16)?.id;
                        s.scan = Some((id, FaceScan::default()));
                        Ok(())
                    }
                    _ => Err(404),
                }
            }
            _ => Err(404),
        }
    }
}

/// The window's preview: at most PREVIEW_WIDTH wide (the window scales it, so never upscale).
fn preview_jpeg(frame: &RgbImage) -> Res<Vec<u8>> {
    let small;
    let shown = if frame.width() > PREVIEW_WIDTH {
        let height = (frame.height() as f64 * PREVIEW_WIDTH as f64 / frame.width() as f64).round() as u32;
        small = imageops::resize(frame, PREVIEW_WIDTH, height, imageops::FilterType::Triangle);
        &small
    } else {
        frame
    };
    let mut jpeg = Vec::new();
    let (w, h) = (shown.width() as u16, shown.height() as u16);
    jpeg_encoder::Encoder::new(&mut jpeg, PREVIEW_QUALITY).encode(shown.as_raw(), w, h, jpeg_encoder::ColorType::Rgb)?;
    Ok(jpeg)
}

// --- the window's server: page, preview stream and a tiny JSON API, to this machine only ---

fn serve(engine: Arc<Engine>) -> std::io::Result<u16> {
    let server = tiny_http::Server::http("127.0.0.1:0").map_err(std::io::Error::other)?;
    let port = server.server_addr().to_ip().map_or(0, |a| a.port());
    std::thread::spawn(move || {
        for req in server.incoming_requests() {
            let engine = engine.clone();
            std::thread::spawn(move || handle(&engine, req));
        }
    });
    Ok(port)
}

fn respond(req: Request, code: u16, body: Vec<u8>, kind: &str) {
    let header = |k: &str, v: &str| Header::from_bytes(k, v).expect("valid header");
    let response = Response::from_data(body)
        .with_status_code(code)
        .with_header(header("Content-Type", kind))
        .with_header(header("Cache-Control", "no-store"));
    let _ = req.respond(response);
}

const JSON: &str = "application/json";

fn handle(engine: &Engine, mut req: Request) {
    let header = |name: &str| {
        req.headers()
            .iter()
            .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
            .map(|h| h.value.to_string())
            .unwrap_or_default()
    };
    // refuse pages from other sites (DNS rebinding) and cross-site form posts
    let local = header("Host").starts_with("127.0.0.1:");
    let from_window = header("X-Nametag") == "1";
    let url = req.url().to_string();
    let path = url.split('?').next().unwrap_or("");
    match req.method() {
        Method::Get if !local => respond(req, 403, b"{}".to_vec(), JSON),
        Method::Get if path == "/api/state" => respond(req, 200, engine.state().to_string().into_bytes(), JSON),
        Method::Get if path == "/stream" => stream(engine, req),
        Method::Get => match file(engine, path) {
            Some((bytes, kind)) => respond(req, 200, bytes, kind),
            None => respond(req, 404, b"not found".to_vec(), "text/plain"),
        },
        Method::Post if !local || !from_window => respond(req, 403, b"{}".to_vec(), JSON),
        Method::Post => {
            let mut body = String::new();
            let _ = req.as_reader().read_to_string(&mut body);
            let body: Value = serde_json::from_str(&body).unwrap_or(json!({}));
            match engine.post(&url, &body) {
                Ok(()) => respond(req, 200, br#"{"ok": true}"#.to_vec(), JSON),
                Err(code) => respond(req, code, br#"{"ok": false}"#.to_vec(), JSON),
            }
        }
        _ => respond(req, 404, b"not found".to_vec(), "text/plain"),
    }
}

fn file(engine: &Engine, path: &str) -> Option<(Vec<u8>, &'static str)> {
    match path {
        "/" => Some((INDEX_HTML.to_vec(), "text/html; charset=utf-8")),
        "/tag-font" => {
            let p = engine.font_path.as_deref()?;
            let otf = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("otf"));
            Some((std::fs::read(p).ok()?, if otf { "font/otf" } else { "font/ttf" }))
        }
        _ => {
            let name = path.strip_prefix("/fonts/")?;
            UI_FONTS.iter().find(|(n, _)| *n == name).map(|(_, b)| (b.to_vec(), "font/woff2"))
        }
    }
}

/// MJPEG: one part per new preview frame. Repeats the last one every second so a closed window is noticed.
fn stream(engine: &Engine, req: Request) {
    let mut out = req.into_writer();
    let head = "HTTP/1.1 200 OK\r\nContent-Type: multipart/x-mixed-replace; boundary=frame\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n";
    if out.write_all(head.as_bytes()).is_err() {
        return;
    }
    let mut last = 0;
    loop {
        let jpeg = {
            let p = engine.preview.lock().unwrap_or_else(|e| e.into_inner());
            let (p, _) = engine
                .frame_ready
                .wait_timeout_while(p, Duration::from_secs(1), |p| p.0 == last)
                .unwrap_or_else(|e| e.into_inner());
            last = p.0;
            p.1.clone()
        };
        if jpeg.is_empty() {
            continue;
        }
        let part = format!("--frame\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n", jpeg.len());
        let sent = out.write_all(part.as_bytes()).and_then(|_| out.write_all(&jpeg)).and_then(|_| out.write_all(b"\r\n"));
        if sent.and_then(|_| out.flush()).is_err() {
            return; // the window closed or reloaded the stream
        }
    }
}

// --- the window ---

fn app() -> Res<()> {
    use tao::dpi::LogicalSize;
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoop};
    use tao::window::{Icon, Theme, WindowBuilder};

    let home = home();
    let engine = Arc::new(Engine::new(home.join("people.json"), find_font(&home.join("fonts"))));
    update::begin(&engine.exe);
    let port = serve(engine.clone())?;
    if std::env::var_os("CARGO_MANIFEST_DIR").is_none() && !engine.lock().data.skip_updates {
        let engine = engine.clone();
        std::thread::spawn(move || engine.check_update(false));
    }
    std::thread::spawn(move || engine.run());

    let icon = image::load_from_memory_with_format(ICON, image::ImageFormat::Ico)?.to_rgba8();
    let (iw, ih) = icon.dimensions();
    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title(APP)
        .with_theme(Some(Theme::Dark))
        .with_inner_size(LogicalSize::new(898.0, 659.0))
        .with_min_inner_size(LogicalSize::new(760.0, 560.0))
        .with_window_icon(Icon::from_rgba(icon.into_raw(), iw, ih).ok())
        .build(&event_loop)?;
    let webview = wry::WebViewBuilder::new()
        .with_url(format!("http://127.0.0.1:{port}/"))
        .with_background_color((11, 11, 12, 255))
        .build(&window)?;
    event_loop.run(move |event, _, flow| {
        let _keep = (&window, &webview);
        *flow = ControlFlow::Wait;
        if let Event::WindowEvent { event: WindowEvent::CloseRequested, .. } = event {
            std::process::exit(0); // a thread stuck in the camera driver would block a normal exit
        }
    })
}

fn main() {
    if let Err(e) = app() {
        let log = home().join("nametag-error.log");
        let _ = std::fs::write(&log, format!("{e:?}"));
        let text = format!("Nametag Camera couldn't start. Details were saved to {}.", log.display());
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
        use windows::core::HSTRING;
        unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(APP), MB_ICONERROR) };
    }
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::net::TcpStream;

    fn call(port: u16, path: &str, body: Option<&str>, headers: &[(&str, &str)]) -> (u16, String) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let get = |k: &str, default: String| headers.iter().find(|h| h.0 == k).map_or(default, |h| h.1.to_string());
        let method = if body.is_some() { "POST" } else { "GET" };
        let body = body.unwrap_or("");
        let req = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nX-Nametag: {}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
            get("Host", format!("127.0.0.1:{port}")),
            get("X-Nametag", "1".into()),
            body.len()
        );
        s.write_all(req.as_bytes()).unwrap();
        let mut resp = Vec::new();
        s.read_to_end(&mut resp).unwrap();
        let resp = String::from_utf8_lossy(&resp).to_string();
        let code = resp[9..12].parse().unwrap();
        (code, resp.split_once("\r\n\r\n").map_or("", |x| x.1).to_string())
    }

    #[test]
    fn window_server() {
        let dir = std::env::temp_dir().join(format!("nametag-server-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let engine = Arc::new(Engine::new(dir.join("people.json"), None));
        let port = serve(engine.clone()).unwrap();
        let state = || serde_json::from_str::<Value>(&call(port, "/api/state", None, &[]).1).unwrap();

        let (code, page) = call(port, "/", None, &[]);
        assert!(code == 200 && page.contains("Nametag Camera"));
        assert_eq!(call(port, "/fonts/instrument-sans-latin.woff2", None, &[]).0, 200);
        assert_eq!(call(port, "/fonts/..%2Fmain.rs", None, &[]).0, 404);
        assert_eq!(call(port, "/fonts/../main.rs", None, &[]).0, 404);
        assert_eq!(call(port, "/api/people", Some("{}"), &[("X-Nametag", "")]).0, 403); // cross-site posts can't send it
        assert_eq!(call(port, "/api/state", None, &[("Host", "evil.example")]).0, 403); // DNS rebinding
        assert_eq!(call(port, "/api/people", Some("{}"), &[]).0, 200);
        let long = format!(r#"{{"name": "{}"}}"#, "x".repeat(40));
        assert_eq!(call(port, "/api/people/0/name", Some(&long), &[]).0, 200);
        assert_eq!(call(port, "/api/unknown", Some(r#"{"text": "???"}"#), &[]).0, 200);
        let st = state();
        assert!(st["phase"] == "starting" && st["unknown"] == "???");
        assert_eq!(st["people"], json!([{"name": "x".repeat(25), "faces": 0, "live": false}])); // 25-character limit
        assert_eq!(call(port, "/api/people/0/scan", Some("{}"), &[]).0, 200);
        assert_eq!(state()["scan"]["got"], json!([]));
        assert_eq!(call(port, "/api/scan/stop", Some("{}"), &[]).0, 200);
        assert!(state()["scan"].is_null());
        call(port, "/api/people/0/scan", Some("{}"), &[]); // removing the player mid-scan ends the scan
        assert_eq!(call(port, "/api/people/5/name", Some(r#"{"name": "a"}"#), &[]).0, 404);
        assert_eq!(call(port, "/api/people/x/remove", Some("{}"), &[]).0, 404);
        assert_eq!(call(port, "/api/people/0/remove", Some("{}"), &[]).0, 200);
        assert_eq!(state()["people"], json!([]));
        assert_eq!(state()["update"], json!({"phase": "", "version": null, "percent": null}));
        assert_eq!(call(port, "/api/update/install", Some("{}"), &[]).0, 200); // nothing was offered: does nothing
        assert_eq!(state()["update"]["phase"], "");
        assert_eq!(call(port, "/api/update/restart", Some("{}"), &[]).0, 404);
        assert_eq!(call(port, "/api/update/never", Some("{}"), &[("X-Nametag", "")]).0, 403);
        assert_eq!(call(port, "/api/update/never", Some("{}"), &[]).0, 200);
        assert!(load_people(&dir.join("people.json")).skip_updates);
        assert!(state()["scan"].is_null());
        assert_eq!(load_people(&dir.join("people.json")).unknown, "???"); // saved to disk
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
