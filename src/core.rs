//! Pure logic for the nametag camera: tag drawing, people file, matching, tracking.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use ab_glyph::{Font, FontVec, Glyph, PxScale, ScaleFont, point};
use image::{Rgb, RgbImage, Rgba, RgbaImage, imageops};
use imageproc::geometric_transformations::{Border, Interpolation, Projection, warp_into};
use serde::{Deserialize, Serialize};

use crate::faces::Face;

// --- settings: tune these live ---
pub const TAG_HEIGHT_SCALE: f64 = 0.4; // tag height / face height, at REF_FACE_HEIGHT
pub const REF_FACE_HEIGHT: f64 = 150.0; // face height (camera px) of a normal sitting distance
pub const DISTANCE_POWER: f64 = 1.6; // tag size ~ face size ** this; 1 = real-world, higher = exaggerates near/far
pub const TAG_GAP: f64 = 0.5; // gap between top of face box and tag, in face heights
// One Euro smoothing of [x, y, height, roll, yaw, pitch]: heavy when still, light when moving.
pub const SMOOTH_MIN_CUTOFF: [f64; 6] = [0.3, 0.3, 0.3, 0.2, 0.2, 0.2]; // Hz; lower = less wobble when sitting still
pub const SMOOTH_BETA: f64 = 0.005; // higher = less lag when moving fast
pub const TAG_RESOLUTION: f64 = 0.5; // draw the tag at this fraction of camera resolution so it's as soft as the webcam
pub const TAG_JPEG_QUALITY: u8 = 35; // compress the tag like the webcam stream (lower = blockier)
pub const TAG_FEATHER: f64 = 1.2; // blur on the tag's outline, in camera pixels (higher = softer edges)
pub const LOST_HOLD_FRAMES: u32 = 15; // keep a face's tag this many frames after losing it
pub const SKULL_DEPTH: f64 = 0.35; // how far behind the face the top of the head pivots, in face heights
pub const PERSPECTIVE: f64 = 2.5; // camera distance for the 3D turn, in tag widths (lower = stronger effect)
pub const NOSE_DEPTH: f64 = 0.6; // nose tip in front of the eyes, in eye distances (drives the yaw estimate)
pub const NOSE_LEVEL: f64 = 0.5; // nose height between eyes (0) and mouth (1) when looking straight ahead
pub const PITCH_GAIN: f64 = 150.0; // degrees of pitch per unit the nose moves away from NOSE_LEVEL
pub const PITCH_TIP: f64 = 0.8; // how strongly the tag visibly tips when looking up/down
pub const MAX_YAW: f64 = 75.0; // clamp so the tag never goes edge-on
pub const MAX_PITCH: f64 = 45.0;
pub const MATCH_THRESHOLD: f32 = 0.363; // SFace cosine score needed to count as a known person
pub const RECOGNIZE_EVERY: u32 = 5; // re-check who each face is every N frames
pub const NAME_SWITCH_VOTES: u32 = 3; // a face's name changes only after N agreeing checks in a row

// Guided face scan (Add face). Yaw/pitch come from tag_target, so these are its degrees, not real ones.
pub const SCAN_CENTER_YAW: f64 = 10.0; // within this many degrees counts as looking straight at the camera
pub const SCAN_TURN: f64 = 22.0; // degrees of yaw from straight-on that counts as turned left/right
pub const SCAN_TILT: f64 = 12.0; // degrees of pitch from straight-on that counts as chin up/down
pub const SCAN_HOLD: u32 = 4; // frames a pose must hold before it's captured (rides out landmark jitter)
pub const SCAN_MIN_FACE: f32 = 90.0; // face height in camera px; smaller asks them to come closer
pub const SCAN_STEPS: [(&str, &str, &str); 5] = [
    // pose, instruction, hint; in the order they're asked for
    ("center", "Look straight at the camera", "Hold still for a moment."),
    ("left", "Turn your head left", "Slowly, until the left arrow lights up."),
    ("right", "Turn your head right", "Slowly, until the right arrow lights up."),
    ("up", "Tilt your chin up", "Just a little, until the top arrow lights up."),
    ("down", "Tilt your chin down", "Just a little, until the bottom arrow lights up."),
];

pub const MAX_NAME: usize = 25;
pub const TAG_FONT_SIZE: f32 = 64.0;
pub const TAG_BG: [u8; 4] = [0, 0, 0, 102]; // black, 40% opacity

/// Alpha-blend RGBA `tag` into `frame` in place as a flat card `width` px wide whose bottom-centre
/// is pinned at (cx, bottom_y). It is turned in 3D like the head: `yaw_deg` > 0 turns it toward
/// image-right, `pitch_deg` > 0 (looking down) tips its top toward the camera, and `angle_deg` rolls
/// it counter-clockwise on screen. Anything off-frame is clipped. `lofi` softens and compresses the
/// tag (TAG_RESOLUTION, TAG_JPEG_QUALITY) so it matches the webcam's look.
#[allow(clippy::too_many_arguments)]
pub fn overlay_tag(
    frame: &mut RgbImage, tag: &RgbaImage, cx: f64, bottom_y: f64, width: f64, angle_deg: f64, yaw_deg: f64,
    pitch_deg: f64, lofi: bool,
) {
    let th = tag.height() as f64 * width / tag.width() as f64;
    if !(width >= 1.0 && th >= 1.0) {
        return;
    }
    let shrunk;
    let tag = if tag.width() as f64 > 2.0 * width {
        // area-shrink first so the pixel font doesn't shimmer when warped
        shrunk = imageops::thumbnail(tag, width.round() as u32, (th.round() as u32).max(1));
        &shrunk
    } else {
        tag
    };
    let (w0, h0) = (tag.width() as f32, tag.height() as f32);

    let (yaw, pitch, roll) = (yaw_deg.to_radians(), pitch_deg.to_radians(), angle_deg.to_radians());
    let focal = PERSPECTIVE * width;
    let dst = [(-width / 2.0, th), (width / 2.0, th), (width / 2.0, 0.0), (-width / 2.0, 0.0)] // TL TR BR BL, y up
        .map(|(x, y)| {
            let (x, z) = (x * yaw.cos(), x * yaw.sin()); // turn about the vertical axis
            // tip about the bottom edge; looking down brings the top toward the camera. Real depth is
            // too small to see on a wide, short card, so the top's depth is PITCH_TIP tag-widths.
            let (y, z) = (y * pitch.cos(), z - (y / th) * pitch.sin() * PITCH_TIP * width);
            let (x, y) = (x * roll.cos() - y * roll.sin(), x * roll.sin() + y * roll.cos());
            let s = focal / (focal + z); // perspective: further away = smaller
            (cx + x * s, bottom_y - y * s)
        });

    let (fw, fh) = (frame.width() as i64, frame.height() as i64);
    let pad = if lofi { (3.0 * TAG_FEATHER).ceil() as i64 + 2 } else { 0 }; // room for the feathered edge to spread
    let x0 = dst.iter().map(|p| p.0).fold(f64::INFINITY, f64::min).floor() as i64 - pad;
    let y0 = dst.iter().map(|p| p.1).fold(f64::INFINITY, f64::min).floor() as i64 - pad;
    let x1 = dst.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max).ceil() as i64 + pad;
    let y1 = dst.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max).ceil() as i64 + pad;
    let (fx0, fy0, fx1, fy1) = (x0.max(0), y0.max(0), x1.min(fw), y1.min(fh));
    if fx0 >= fx1 || fy0 >= fy1 {
        return;
    }
    let (w, h) = ((fx1 - fx0) as u32, (fy1 - fy0) as u32);
    let to = dst.map(|(x, y)| ((x - fx0 as f64) as f32, (y - fy0 as f64) as f32));
    let Some(m) = Projection::from_control_points([(0.0, 0.0), (w0, 0.0), (w0, h0), (0.0, h0)], to) else {
        return;
    };
    let mut card = RgbaImage::new(w, h);
    warp_into(tag, m, Interpolation::Bilinear, Border::Constant(Rgba([0, 0, 0, 0])), &mut card);
    let mut alpha: Vec<f32> = card.pixels().map(|p| p[3] as f32 / 255.0).collect();
    if lofi {
        // feather the outline like a lens would; the card is black outside, so this just fades it
        alpha = gaussian_blur(&alpha, w as usize, h as usize, TAG_FEATHER);
    }
    let roi = |x: u32, y: u32| *frame.get_pixel(fx0 as u32 + x, fy0 as u32 + y);
    let mut blended = RgbImage::from_fn(w, h, |x, y| {
        let (c, r, a) = (card.get_pixel(x, y), roi(x, y), alpha[(y * w + x) as usize]);
        Rgb(std::array::from_fn(|i| (c[i] as f32 * a + r[i] as f32 * (1.0 - a)) as u8))
    });
    if lofi {
        // re-shoot just the tag's footprint through a soft, compressed "camera"
        let small_w = ((w as f64 * TAG_RESOLUTION).round() as u32).max(1);
        let small_h = ((h as f64 * TAG_RESOLUTION).round() as u32).max(1);
        let small = imageops::thumbnail(&blended, small_w, small_h);
        let mut jpg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, TAG_JPEG_QUALITY)
            .encode_image(&small)
            .expect("jpeg into memory");
        let decoded = image::load_from_memory_with_format(&jpg, image::ImageFormat::Jpeg).expect("own jpeg").to_rgb8();
        let soft = imageops::resize(&decoded, w, h, imageops::FilterType::Triangle);
        let inside: Vec<f32> = alpha.iter().map(|&a| if a > 0.01 { 1.0 } else { 0.0 }).collect();
        let footprint = gaussian_blur(&inside, w as usize, h as usize, 1.0);
        for (i, (b, s)) in blended.pixels_mut().zip(soft.pixels()).enumerate() {
            let f = footprint[i];
            *b = Rgb(std::array::from_fn(|c| (s[c] as f32 * f + b[c] as f32 * (1.0 - f)) as u8));
        }
    }
    imageops::replace(frame, &blended, fx0, fy0);
}

/// cv2.GaussianBlur on a float image: kernel radius round(4 sigma), mirrored (reflect-101) border.
fn gaussian_blur(src: &[f32], w: usize, h: usize, sigma: f64) -> Vec<f32> {
    let r = ((sigma * 4.0).round() as i64).max(1);
    let mut k: Vec<f32> = (-r..=r).map(|i| (-(i * i) as f64 / (2.0 * sigma * sigma)).exp() as f32).collect();
    let sum: f32 = k.iter().sum();
    k.iter_mut().for_each(|v| *v /= sum);
    let reflect = |i: i64, n: usize| -> usize {
        let n = n as i64;
        if n == 1 {
            return 0;
        }
        let mut i = i;
        while i < 0 || i >= n {
            i = if i < 0 { -i } else { 2 * (n - 1) - i };
        }
        i as usize
    };
    let mut tmp = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            tmp[y * w + x] = (-r..=r).map(|d| k[(d + r) as usize] * src[y * w + reflect(x as i64 + d, w)]).sum();
        }
    }
    let mut out = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            out[y * w + x] = (-r..=r).map(|d| k[(d + r) as usize] * tmp[reflect(y as i64 + d, h) * w + x]).sum();
        }
    }
    out
}

/// The first .ttf/.otf file in `folder` (any name), or None.
pub fn find_font(folder: &Path) -> Option<PathBuf> {
    let mut fonts: Vec<PathBuf> = std::fs::read_dir(folder)
        .ok()?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ttf") || e.eq_ignore_ascii_case("otf")))
        .collect();
    fonts.sort();
    fonts.into_iter().next()
}

/// The tag font, or a Windows system font if `path` is missing or unusable.
pub fn load_font(path: Option<&Path>) -> FontVec {
    if let Some(p) = path {
        match std::fs::read(p).ok().and_then(|b| FontVec::try_from_vec(b).ok()) {
            Some(f) => return f,
            None => eprintln!("Font {} not usable, using the default font. Put a .ttf/.otf in fonts/.", p.display()),
        }
    }
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    ["segoeui.ttf", "arial.ttf"]
        .iter()
        .find_map(|f| FontVec::try_from_vec(std::fs::read(Path::new(&windir).join("Fonts").join(f)).ok()?).ok())
        .expect("no usable font: put a .ttf/.otf in fonts/")
}

/// Lay `text` out on a baseline at y = 0 (y down) starting at x = `x`, and call `paint` with every
/// pixel's coverage.
fn draw_text(font: &FontVec, scale: PxScale, text: &str, x: f32, y: f32, mut paint: impl FnMut(i32, i32, f32)) {
    let sf = font.as_scaled(scale);
    let mut caret = x;
    let mut prev = None;
    for ch in text.chars() {
        let id = sf.glyph_id(ch);
        if let Some(p) = prev {
            caret += sf.kern(p, id);
        }
        let glyph: Glyph = id.with_scale_and_position(scale, point(caret, y));
        caret += sf.h_advance(id);
        prev = Some(id);
        if let Some(g) = font.outline_glyph(glyph) {
            let b = g.px_bounds();
            g.draw(|gx, gy, c| paint(b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32, c));
        }
    }
}

/// RGBA image of `text` (cut to 25 chars) in white on the tag background, or None if blank.
pub fn render_tag(text: &str, font: &FontVec) -> Option<RgbaImage> {
    let text: String = text.chars().take(MAX_NAME).collect();
    if text.trim().is_empty() {
        return None;
    }
    // TAG_FONT_SIZE pixels per em, like PIL's font size (ab_glyph's PxScale is ascent-to-descent)
    let scale = PxScale::from(TAG_FONT_SIZE * font.height_unscaled() / font.units_per_em()?);
    // Hug the letters like the game does: one font-pixel of background around them. A font-pixel
    // is a seventh of the cap height; top/bottom come from "H"/"g" so every tag is the same height.
    let ink_box = |t: &str| {
        let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        draw_text(font, scale, t, 0.0, 0.0, |x, y, c| {
            if c * 255.0 >= 0.5 {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
        });
        (x0 <= x1).then_some((x0 as f32, y0 as f32, x1 as f32, y1 as f32))
    };
    let (_, cap_top, _, _) = ink_box("H").unwrap_or((0.0, -TAG_FONT_SIZE * 0.7, 0.0, 0.0));
    let unit = -cap_top / 7.0; // baseline is y = 0
    let top = cap_top - unit;
    let bottom = ink_box("g").map_or(0.0, |b| b.3).max(unit);
    // horizontal extent from the actual ink: some pixel fonts pad each glyph's box with spacing
    let (left, right) = ink_box(&text).map_or((0.0, unit), |b| (b.0, b.2));
    let (left, right) = (left - unit, right + unit);
    let (w, h) = ((right - left).round().max(1.0) as u32, (bottom - top).round().max(1.0) as u32);
    let mut img = RgbaImage::from_pixel(w, h, Rgba(TAG_BG));
    draw_text(font, scale, &text, -left, -top, |x, y, c| {
        if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
            let p = img.get_pixel_mut(x as u32, y as u32);
            let c = c.min(1.0);
            // paste white through the coverage mask (grey stays grey: the background is black)
            let mix = |v: u8| (v as f32 * (1.0 - c) + 255.0 * c).round() as u8;
            let v = mix(p[0]);
            *p = Rgba([v, v, v, mix(p[3])]);
        }
    });
    Some(img)
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// A stable id for a person while the app runs, so a face keeps pointing at them through renames.
pub fn new_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Person {
    pub name: String,
    pub faces: Vec<Vec<f32>>,
    #[serde(skip, default = "new_id")]
    pub id: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct People {
    #[serde(default)]
    pub unknown: String,
    #[serde(default)]
    pub people: Vec<Person>,
    #[serde(default)]
    pub skip_updates: bool, // "Don't ask again"
}

pub fn cut(s: &str) -> String {
    s.chars().take(MAX_NAME).collect()
}

/// Read people.json. A missing file gives empty defaults; a broken one is kept as .bad.
pub fn load_people(path: &Path) -> People {
    let Ok(text) = std::fs::read_to_string(path) else {
        return People::default();
    };
    match serde_json::from_str::<People>(&text) {
        Ok(mut p) => {
            p.unknown = cut(&p.unknown);
            p.people.iter_mut().for_each(|person| person.name = cut(&person.name));
            p
        }
        Err(_) => {
            let bad = with_suffix(path, ".bad");
            let _ = std::fs::rename(path, &bad);
            eprintln!("{} was unreadable, moved it to {} and started fresh", path.display(), bad.display());
            People::default()
        }
    }
}

pub fn save_people(path: &Path, data: &People) -> std::io::Result<()> {
    let tmp = with_suffix(path, ".tmp");
    std::fs::write(&tmp, serde_json::to_string(data).expect("people serialise"))?;
    std::fs::rename(tmp, path) // atomic: a crash mid-write never leaves a half file
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    s.into()
}

/// Id of the person whose closest face sample has the highest cosine score >= threshold, else None.
/// An id (not the name) so a rename shows on an already-recognised face.
pub fn best_match(feature: &[f32], people: &[Person], threshold: f32) -> Option<u64> {
    let norm = |v: &[f32]| v.iter().map(|x| x * x).sum::<f32>().sqrt();
    let n = norm(feature);
    let n = if n == 0.0 { 1.0 } else { n };
    let mut best = None;
    let mut best_score = threshold;
    for person in people {
        for sample in &person.faces {
            let score = sample.iter().zip(feature).map(|(a, b)| a * b).sum::<f32>() / (norm(sample) * n);
            if score >= best_score {
                (best, best_score) = (Some(person.id), score);
            }
        }
    }
    best
}

/// [anchor_x, anchor_y, tag_height, roll, yaw, pitch] for a YuNet face row. The anchor is the
/// tag's bottom-centre: a point on top of the head, moved the way the head turns it.
pub fn tag_target(face: &Face) -> [f64; 6] {
    let v: [f64; 14] = std::array::from_fn(|i| face[i] as f64);
    let [x, y, fw, fh, rx, ry, lx, ly, nx, ny, mrx, mry, mlx, mly] = v;
    let r = (ly - ry).atan2(lx - rx); // eye-line roll in image coords (y down)
    let level = |px: f64, py: f64| {
        // point relative to the eye midpoint, with the roll undone
        let (dx, dy) = (px - (rx + lx) / 2.0, py - (ry + ly) / 2.0);
        (dx * r.cos() + dy * r.sin(), -dx * r.sin() + dy * r.cos())
    };
    let eye_dist = (lx - rx).hypot(ly - ry).max(1.0);
    let (nose_x, nose_y) = level(nx, ny);
    let (_, mouth_y) = level((mrx + mlx) / 2.0, (mry + mly) / 2.0);
    let yaw = (nose_x / eye_dist).atan2(NOSE_DEPTH).to_degrees().clamp(-MAX_YAW, MAX_YAW);
    let pitch = ((nose_y / mouth_y.max(1.0) - NOSE_LEVEL) * PITCH_GAIN).clamp(-MAX_PITCH, MAX_PITCH);

    // negate for the counter-clockwise convention
    // ponytail: no angle unwrapping, a face is never rolled near ±180°
    let roll = -r.to_degrees();
    let a = roll.to_radians();
    let lift = (fh / 2.0 + TAG_GAP * fh) * pitch.to_radians().cos(); // looking down brings the top forward
    let side = -yaw.to_radians().sin() * SKULL_DEPTH * fh; // skull centre sits behind the face
    let (ox, oy) = (side * a.cos() - lift * a.sin(), side * a.sin() + lift * a.cos()); // y up
    let height = TAG_HEIGHT_SCALE * REF_FACE_HEIGHT * (fh / REF_FACE_HEIGHT).powf(DISTANCE_POWER);
    [x + fw / 2.0 + ox, y + fh / 2.0 - oy, height, roll, yaw, pitch]
}

/// Walks one person through looking straight on, left, right, up and down, keeping one face
/// sample per pose. Left/right/up/down are measured from their own straight-on pose, so a face
/// whose neutral pitch reads off still works. "left" is the person's left (nose to image-right).
pub struct FaceScan {
    pub samples: Vec<(&'static str, Vec<f32>)>, // in the order captured
    base: Option<(f64, f64)>,                    // (yaw, pitch) looking straight on
    pose: Option<&'static str>,
    held: u32,
    pub title: String,
    pub message: String,
}

impl Default for FaceScan {
    fn default() -> Self {
        let (_, title, message) = SCAN_STEPS[0];
        Self { samples: Vec::new(), base: None, pose: None, held: 0, title: title.into(), message: message.into() }
    }
}

impl FaceScan {
    pub fn done(&self) -> bool {
        self.samples.len() == SCAN_STEPS.len()
    }

    fn has(&self, pose: &str) -> bool {
        self.samples.iter().any(|(p, _)| *p == pose)
    }

    fn pose_of(&self, yaw: f64, pitch: f64) -> Option<&'static str> {
        let Some((by, bp)) = self.base else {
            return (yaw.abs() < SCAN_CENTER_YAW).then_some("center");
        };
        let (dy, dp) = (yaw - by, pitch - bp);
        if dy.abs() >= SCAN_TURN && dy.abs() >= dp.abs() {
            return Some(if dy > 0.0 { "left" } else { "right" });
        }
        if dp.abs() >= SCAN_TILT {
            return Some(if dp > 0.0 { "down" } else { "up" });
        }
        None
    }

    /// Feed this frame's face row (or None). `feature(face)` is called only when a pose is captured.
    pub fn update(&mut self, face: Option<&Face>, mut feature: impl FnMut(&Face) -> Vec<f32>) {
        if self.done() {
            return;
        }
        let face = match face {
            Some(f) if f[3] >= SCAN_MIN_FACE => f,
            _ => {
                self.pose = None;
                let (t, m) = if face.is_none() {
                    ("Can't see your face", "Look at the camera, with nobody else closer to it.")
                } else {
                    ("Come a bit closer", "Your face is too small for a good scan.")
                };
                (self.title, self.message) = (t.into(), m.into());
                return;
            }
        };
        let [_, _, _, _, yaw, pitch] = tag_target(face);
        let pose = self.pose_of(yaw, pitch);
        self.held = if pose == self.pose { self.held + 1 } else { 1 };
        self.pose = pose;
        if let Some(p) = pose {
            if !self.has(p) && self.held >= SCAN_HOLD {
                self.samples.push((p, feature(face)));
                if p == "center" {
                    self.base = Some((yaw, pitch));
                }
            }
        }
        let (t, m) = SCAN_STEPS
            .iter()
            .find(|(p, _, _)| !self.has(p))
            .map_or(("Face added", ""), |&(_, t, m)| (t, m));
        (self.title, self.message) = (t.into(), m.into());
    }
}

/// One Euro filter (Casiez et al. 2012): a low-pass whose cutoff rises with speed, so values
/// hold still when the head is still and keep up when it moves.
pub struct OneEuro {
    x: Vec<f64>,
    dx: Vec<f64>,
    min_cutoff: Vec<f64>,
    beta: f64,
    d_cutoff: f64,
}

impl OneEuro {
    pub fn new(x: &[f64], min_cutoff: &[f64]) -> Self {
        Self { x: x.to_vec(), dx: vec![0.0; x.len()], min_cutoff: min_cutoff.to_vec(), beta: SMOOTH_BETA, d_cutoff: 0.5 }
    }

    fn alpha(cutoff: f64, rate: f64) -> f64 {
        1.0 / (1.0 + rate / (2.0 * std::f64::consts::PI * cutoff))
    }

    /// Feed the next value; `rate` is frames per second (the camera slows down in dim light).
    pub fn filter(&mut self, x: &[f64], rate: f64) -> Vec<f64> {
        for i in 0..self.x.len() {
            self.dx[i] += Self::alpha(self.d_cutoff, rate) * ((x[i] - self.x[i]) * rate - self.dx[i]);
            self.x[i] += Self::alpha(self.min_cutoff[i] + self.beta * self.dx[i].abs(), rate) * (x[i] - self.x[i]);
        }
        self.x.clone()
    }
}

/// One face followed across frames, with a smoothed tag position and a sticky name (a person id).
pub struct Track {
    pub face: Face,
    pub smooth: [f64; 6],
    filter: OneEuro,
    pub lost: u32,
    pub age: u32,
    pub name: Option<u64>,
    pub named: bool,
    candidate: Option<u64>,
    votes: u32,
}

impl Track {
    pub fn new(face: Face) -> Self {
        let smooth = tag_target(&face);
        let filter = OneEuro::new(&smooth, &SMOOTH_MIN_CUTOFF);
        Self { face, smooth, filter, lost: 0, age: 0, name: None, named: false, candidate: None, votes: 0 }
    }

    /// Feed one recognition result; the name only changes after NAME_SWITCH_VOTES in a row.
    pub fn vote(&mut self, result: Option<u64>) {
        if !self.named {
            (self.name, self.named) = (result, true);
        } else if result.is_none() && self.name.is_some() {
            return; // a turned head failing recognition never drops a known name
        } else if result == self.name {
            (self.candidate, self.votes) = (None, 0);
        } else if result == self.candidate {
            self.votes += 1;
        } else {
            (self.candidate, self.votes) = (result, 1);
        }
        if self.votes >= NAME_SWITCH_VOTES {
            (self.name, self.candidate, self.votes) = (result, None, 0);
        }
    }
}

#[derive(Default)]
pub struct Tracker {
    pub tracks: Vec<Track>,
}

impl Tracker {
    /// Match this frame's face rows to tracks by nearest centre (within one face-width). `rate` is
    /// the camera's frames per second, for the smoothing.
    pub fn update(&mut self, faces: &[Face], rate: f64) {
        let centre = |f: &Face| (f[0] + f[2] / 2.0, f[1] + f[3] / 2.0);
        let mut pairs = Vec::new();
        for (ti, t) in self.tracks.iter().enumerate() {
            for (di, f) in faces.iter().enumerate() {
                let ((ax, ay), (bx, by)) = (centre(&t.face), centre(f));
                pairs.push(((ax - bx).hypot(ay - by), ti, di));
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2))));
        let (mut used_t, mut used_d) = (vec![false; self.tracks.len()], vec![false; faces.len()]);
        for (dist, ti, di) in pairs {
            if used_t[ti] || used_d[di] || dist > faces[di][2] {
                continue;
            }
            (used_t[ti], used_d[di]) = (true, true);
            let t = &mut self.tracks[ti];
            (t.face, t.lost, t.age) = (faces[di], 0, t.age + 1);
            let s = t.filter.filter(&tag_target(&t.face), rate);
            t.smooth = s.try_into().expect("6 values");
        }
        for (t, used) in self.tracks.iter_mut().zip(&used_t) {
            if !used {
                t.lost += 1;
            }
        }
        self.tracks.retain(|t| t.lost <= LOST_HOLD_FRAMES);
        self.tracks.extend(faces.iter().zip(&used_d).filter(|(_, u)| !**u).map(|(f, _)| Track::new(*f)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME_RATE: f64 = 30.0; // a typical webcam

    fn font_path() -> Option<PathBuf> {
        find_font(&Path::new(env!("CARGO_MANIFEST_DIR")).join("fonts"))
    }
    fn font() -> FontVec {
        load_font(font_path().as_deref())
    }
    fn black(w: u32, h: u32) -> RgbImage {
        RgbImage::new(w, h)
    }
    fn white_tag(w: u32, h: u32, a: u8) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba([255, 255, 255, a]))
    }
    fn overlay(f: &mut RgbImage, t: &RgbaImage, cx: f64, by: f64, w: f64, ang: f64) {
        overlay_tag(f, t, cx, by, w, ang, 0.0, 0.0, false)
    }

    #[test]
    fn overlay_basics() {
        let mut frame = black(100, 100);
        overlay(&mut frame, &white_tag(20, 10, 255), 50.0, 50.0, 20.0, 0.0);
        assert_eq!(frame.get_pixel(50, 45).0, [255; 3]); // inside the tag
        assert_eq!(frame.get_pixel(50, 55).0, [0; 3]); // below bottom_y untouched
        assert_eq!(frame.get_pixel(70, 45).0, [0; 3]); // beyond width untouched

        let mut f2 = black(100, 100);
        overlay(&mut f2, &white_tag(20, 10, 128), 50.0, 50.0, 20.0, 0.0);
        assert!((120..=135).contains(&f2.get_pixel(50, 45)[0])); // ~50% blend

        let mut f3 = black(100, 100);
        let tag = white_tag(20, 10, 255);
        overlay(&mut f3, &tag, 5.0, 3.0, 40.0, 30.0); // mostly off-frame
        overlay(&mut f3, &tag, -500.0, -500.0, 40.0, 0.0); // fully off: no-op
        overlay(&mut f3, &tag, 50.0, 50.0, 0.4, 0.0); // tiny width: no crash
    }

    #[test]
    fn font_lookup() {
        let d = std::env::temp_dir().join(format!("nametag-fonts-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(find_font(&d), None);
        std::fs::write(d.join("readme.txt"), "x").unwrap();
        std::fs::write(d.join("Whatever-Name.otf"), "").unwrap();
        assert_eq!(find_font(&d), Some(d.join("Whatever-Name.otf")));
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(find_font(Path::new("no-such-dir")), None);
    }

    /// (rows, cols) of near-white pixels
    fn ink(img: &RgbaImage) -> (Vec<u32>, Vec<u32>) {
        img.enumerate_pixels().filter(|(_, _, p)| p[0] > 200 && p[1] > 200 && p[2] > 200).map(|(x, y, _)| (y, x)).unzip()
    }

    #[test]
    fn render_tag_shape() {
        let font = font();
        let t = render_tag("Josh", &font).unwrap();
        assert_eq!(t.get_pixel(2, 2).0, [0, 0, 0, 102]); // corner = bg
        assert!(t.pixels().any(|p| p[0] == 255)); // some white text
        assert!(render_tag("", &font).is_none() && render_tag("   ", &font).is_none());
        assert_eq!(
            render_tag(&"x".repeat(40), &font).unwrap().dimensions(),
            render_tag(&"x".repeat(25), &font).unwrap().dimensions()
        ); // truncated to 25
        assert!(render_tag("Josh", &load_font(Some(Path::new("missing.ttf")))).is_some()); // falls back
        assert!(render_tag("Josh", &load_font(None)).is_some()); // no font file at all

        // flush outline like the game: ~1 font-pixel of background around the letters
        let big = render_tag("Alexander01998", &font).unwrap();
        let (rows, cols) = ink(&big);
        let (rmin, rmax) = (*rows.iter().min().unwrap() as f32, *rows.iter().max().unwrap() as f32);
        let (cmin, cmax) = (*cols.iter().min().unwrap() as f32, *cols.iter().max().unwrap() as f32);
        let unit = (rmax - rmin + 1.0) / 7.0; // caps are 7 font-pixels tall, no descenders in this name
        assert!(cmin <= 1.5 * unit && big.width() as f32 - 1.0 - cmax <= 1.5 * unit); // flush left/right
        assert!(rmin <= 1.5 * unit && big.height() as f32 - 1.0 - rmax <= 2.5 * unit); // flush top, room for descender
        assert_eq!(render_tag("aaa", &font).unwrap().height(), render_tag("Hg", &font).unwrap().height()); // same height
        let g = render_tag("g", &font).unwrap();
        let (grows, _) = ink(&g);
        let last = g.height() - 1;
        assert!(*grows.iter().max().unwrap() < last || (0..g.width()).any(|x| g.get_pixel(x, last)[3] == 102)); // descender inside
    }

    #[test]
    fn people_file() {
        let d = std::env::temp_dir().join(format!("nametag-people-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("people.json");
        assert_eq!(load_people(&p), People::default());
        let person = Person { name: "A".repeat(30), faces: vec![vec![1.0, 0.0]], id: 1 };
        save_people(&p, &People { unknown: "???".into(), people: vec![person], skip_updates: true }).unwrap();
        let data = load_people(&p);
        assert_eq!((data.people[0].name.as_str(), data.unknown.as_str()), ("A".repeat(25).as_str(), "???"));
        assert!(data.skip_updates);
        std::fs::write(&p, "{not json").unwrap();
        assert!(load_people(&p).people.is_empty() && d.join("people.json.bad").exists());
        std::fs::write(&p, r#"{"people": [{"faces": []}]}"#).unwrap(); // right JSON, wrong shape
        assert_eq!(load_people(&p), People::default());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn matching() {
        let person = |id, faces: Vec<Vec<f32>>| Person { name: String::new(), faces, id };
        let people = [person(1, vec![vec![1.0, 0.0]]), person(2, vec![vec![0.0, 1.0], vec![0.7, 0.7]])];
        assert_eq!(best_match(&[0.9, 0.1], &people, 0.363), Some(1));
        assert_eq!(best_match(&[0.1, 0.9], &people, 0.363), Some(2));
        assert_eq!(best_match(&[-1.0, 0.0], &people, 0.363), None);
        assert_eq!(best_match(&[1.0, 0.0], &[], 0.363), None);
        assert_eq!(best_match(&[1.0, 0.0], &[person(3, vec![])], 0.363), None); // no samples yet
    }

    /// pixel-on mask and its non-empty columns, for a 40x20 white tag 80px wide
    fn turned(yaw: f64, pitch: f64) -> (Vec<Vec<bool>>, Vec<usize>) {
        let mut f = black(200, 200);
        overlay_tag(&mut f, &white_tag(40, 20, 255), 100.0, 120.0, 80.0, 0.0, yaw, pitch, false);
        let on: Vec<Vec<bool>> = (0..200).map(|y| (0..200).map(|x| f.get_pixel(x, y)[0] > 128).collect()).collect();
        let cols = (0..200).filter(|&x| on.iter().any(|row| row[x])).collect();
        (on, cols)
    }
    fn rows_of(on: &[Vec<bool>]) -> Vec<usize> {
        (0..on.len()).filter(|&y| on[y].iter().any(|&v| v)).collect()
    }
    fn width_at(on: &[Vec<bool>], y: usize) -> usize {
        on[y].iter().filter(|&&v| v).count()
    }

    #[test]
    fn turn_3d() {
        let (_, cols0) = turned(0.0, 0.0);
        let (on50, cols50) = turned(50.0, 0.0);
        assert!(!cols50.is_empty() && cols50.len() + 15 < cols0.len()); // visibly narrower, still there
        let height = |x: usize| on50.iter().filter(|row| row[x]).count();
        assert!(height(cols50[cols50.len() - 3]) < height(cols50[2])); // yaw > 0: right edge turned away
        let (onp, _) = turned(0.0, 30.0);
        let r = rows_of(&onp);
        assert!(width_at(&onp, r[1]) > width_at(&onp, r[r.len() - 2]) + 8); // looking down: top wider
        let (onu, _) = turned(0.0, -30.0);
        let r = rows_of(&onu);
        assert!(width_at(&onu, r[1]) + 8 < width_at(&onu, r[r.len() - 2])); // looking up: top narrower
    }

    fn laplacian_var(img: &RgbImage) -> f64 {
        let g = |x: u32, y: u32| {
            let p = img.get_pixel(x, y);
            0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64
        };
        let mut v = Vec::new();
        for y in 1..img.height() - 1 {
            for x in 1..img.width() - 1 {
                v.push(g(x - 1, y) + g(x + 1, y) + g(x, y - 1) + g(x, y + 1) - 4.0 * g(x, y));
            }
        }
        let mean = v.iter().sum::<f64>() / v.len() as f64;
        v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / v.len() as f64
    }

    #[test]
    fn camera_look() {
        let font = font();
        let grey = || RgbImage::from_pixel(400, 200, Rgb([90; 3]));
        let (mut crisp, mut lofi) = (grey(), grey());
        let tag = render_tag("Alexander01998", &font).unwrap();
        overlay_tag(&mut crisp, &tag, 200.0, 120.0, 300.0, 0.0, 0.0, 0.0, false);
        overlay_tag(&mut lofi, &tag, 200.0, 120.0, 300.0, 0.0, 0.0, 0.0, true);
        assert!(laplacian_var(&lofi) < 0.6 * laplacian_var(&crisp)); // visibly softer
        let mean = |img: &RgbImage| {
            let v: Vec<f64> =
                (100..115).flat_map(|y| (60..340).flat_map(move |x| (0..3).map(move |c| (x, y, c)))).map(|(x, y, c)| img.get_pixel(x, y)[c] as f64).collect();
            v.iter().sum::<f64>() / v.len() as f64
        };
        assert!((mean(&lofi) as i64 - mean(&crisp) as i64).abs() < 15); // same tag, not erased
        assert!((0..60).chain(160..200).all(|y| (0..400).all(|x| lofi.get_pixel(x, y).0 == [90; 3]))); // untouched
        let rows: Vec<u32> = (0..200).filter(|&y| (0..400).any(|x| crisp.get_pixel(x, y).0 != [90; 3])).collect();
        let mid = rows.iter().sum::<u32>() / rows.len() as u32; // a row through the tag
        let edge_step = |img: &RgbImage| (30..51).map(|x| (img.get_pixel(x + 1, mid)[1] as i32 - img.get_pixel(x, mid)[1] as i32).abs()).max().unwrap();
        assert!((edge_step(&lofi) as f64) < 0.5 * edge_step(&crisp) as f64); // outline is feathered
    }

    #[test]
    fn one_euro() {
        let mut seed = 1u64;
        let mut normal = move || {
            // Box-Muller over a tiny LCG
            let mut u = || {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                ((seed >> 11) as f64 + 1.0) / (1u64 << 53) as f64
            };
            let (a, b) = (u(), u());
            (-2.0 * a.ln()).sqrt() * (2.0 * std::f64::consts::PI * b).cos()
        };
        let mut f = OneEuro::new(&[100.0], &[0.3]);
        let out: Vec<f64> = (0..90).map(|_| f.filter(&[100.0 + 3.0 * normal()], FRAME_RATE)[0]).collect();
        let tail = &out[30..];
        let m = tail.iter().sum::<f64>() / tail.len() as f64;
        let std = (tail.iter().map(|x| (x - m).powi(2)).sum::<f64>() / tail.len() as f64).sqrt();
        assert!(std < 0.75, "{std}"); // sitting still: 3px of noise becomes < 0.75px of wobble
        let mut f = OneEuro::new(&[100.0], &[0.3]);
        let mut y = 0.0;
        for i in 0..30 {
            y = f.filter(&[100.0 + 10.0 * i as f64], FRAME_RATE)[0]; // moving 300 px/s
        }
        assert!(100.0 + 10.0 * 29.0 - y < 30.0); // follows fast moves without a big lag
        let mut f = OneEuro::new(&[100.0], &[0.3]);
        for _ in 0..30 {
            y = f.filter(&[150.0], FRAME_RATE)[0];
        }
        assert!((y - 150.0).abs() < 2.0); // settles on a new spot
    }

    /// YuNet-shaped row: box, eyes, nose, mouth corners
    fn face(x: f32, y: f32, w: f32, nose_dx: f32, nose_dy: f32) -> Face {
        [x, y, w, w, x + 30.0, y + 40.0, x + 70.0, y + 40.0, x + 50.0 + nose_dx, y + 60.0 + nose_dy, x + 35.0, y + 80.0, x + 65.0, y + 80.0, 0.99]
    }
    fn at(x: f32, y: f32) -> Face {
        face(x, y, 100.0, 0.0, 0.0)
    }

    #[test]
    fn tag_targets() {
        let [ax, ay, _, ang, yaw, pitch] = tag_target(&at(100.0, 100.0));
        assert_eq!((ax.round(), ang.round()), (150.0, 0.0));
        let rf = REF_FACE_HEIGHT as f32;
        assert_eq!(tag_target(&face(0.0, 0.0, rf, 0.0, 0.0))[2].round(), (TAG_HEIGHT_SCALE * REF_FACE_HEIGHT).round());
        let (near, far) = (tag_target(&face(0.0, 0.0, 200.0, 0.0, 0.0))[2], tag_target(&at(0.0, 0.0))[2]);
        assert!(near / far > 2.5); // face twice as big -> tag ~3x as big
        assert!(ay < 100.0 - 0.4 * 100.0); // sits well above the face box
        assert!(yaw.abs() < 1.0 && pitch.abs() < 1.0); // frontal face: no turn
        assert!(tag_target(&face(100.0, 100.0, 100.0, 15.0, 0.0))[4] > 15.0); // nose to image-right: turned right
        assert!(tag_target(&face(100.0, 100.0, 100.0, -15.0, 0.0))[4] < -15.0);
        assert!(tag_target(&face(100.0, 100.0, 100.0, 0.0, 8.0))[5] > 5.0); // looking down
        assert!(tag_target(&face(100.0, 100.0, 100.0, 500.0, 0.0))[4].abs() <= 75.0); // clamped
        assert!(tag_target(&face(100.0, 100.0, 100.0, 15.0, 0.0))[0] < 150.0 - 5.0); // skull behind the face
        assert!(tag_target(&face(100.0, 100.0, 100.0, 0.0, 8.0))[1] > ay); // looking down: top comes down
    }

    impl Tracker {
        fn update_at(&mut self, faces: &[Face]) {
            self.update(faces, FRAME_RATE)
        }
    }

    #[test]
    fn one_euro_follows_real_time() {
        // the same 1-second move seen at a dim-light 12 fps: knowing the real rate lags less than
        // assuming 30 fps does (sampling less often always adds some lag)
        let lag = |frames: usize, rate: f64| {
            let mut f = OneEuro::new(&[0.0], &[0.3]);
            let mut y = 0.0;
            for i in 1..=frames {
                y = f.filter(&[300.0 * i as f64 / frames as f64], rate)[0];
            }
            300.0 - y
        };
        let (at30, at12, at12_assuming30) = (lag(30, 30.0), lag(12, 12.0), lag(12, 30.0));
        assert!(at12 < 1.5 * at30 && at12 < 0.9 * at12_assuming30, "{at30} {at12} {at12_assuming30}");
    }

    #[test]
    fn tracking_and_votes() {
        let mut tr = Tracker::default();
        tr.update_at(&[at(100.0, 100.0), at(500.0, 100.0)]);
        tr.tracks[0].name = Some(10); // mark them to follow identity
        tr.tracks[1].name = Some(20);
        tr.update_at(&[at(505.0, 102.0), at(103.0, 101.0)]); // order swapped, small moves
        assert_eq!((tr.tracks[0].name, tr.tracks[0].face[0]), (Some(10), 103.0));
        assert_eq!(tr.tracks[1].face[0], 505.0);
        tr.update_at(&[at(900.0, 100.0)]); // far away: new track; both old ones lost=1
        assert_eq!((tr.tracks.len(), tr.tracks[0].lost), (3, 1));
        for _ in 0..LOST_HOLD_FRAMES {
            tr.update_at(&[at(900.0, 100.0)]);
        }
        assert_eq!(tr.tracks.len(), 1);

        let (a, b) = (Some(1), Some(2));
        let t = &mut tr.tracks[0];
        t.vote(a);
        assert!(t.name == a && t.named);
        t.vote(b);
        t.vote(b);
        assert_eq!(t.name, a);
        t.vote(b);
        assert_eq!(t.name, b);
        for r in [a, b, a, a] {
            t.vote(r);
        }
        assert_eq!(t.name, b); // broken streak
        for _ in 0..10 {
            t.vote(None);
        }
        assert_eq!(t.name, b); // a turned head failing recognition never drops a known name
        let mut t2 = Track::new(at(0.0, 0.0));
        t2.vote(None);
        assert!(t2.name.is_none() && t2.named); // strangers stay unknown
        for _ in 0..3 {
            t2.vote(a);
        }
        assert_eq!(t2.name, a); // ...until recognised
    }

    /// A YuNet-style row looking straight on, nose moved by (dx, dy) eye-distances.
    fn posed(dx: f32, dy: f32, size: f32) -> Face {
        let e = size * 0.4;
        let mut f = [100.0, 100.0, size, size, 150.0 - e / 2.0, 160.0, 150.0 + e / 2.0, 160.0, 150.0 + dx * e, 160.0 + 0.5 * e + dy * e, 140.0, 160.0 + e, 160.0, 160.0 + e, 0.0];
        f[14] = 0.99;
        f
    }

    #[test]
    fn face_scan() {
        let mut scan = FaceScan::default();
        let mut calls = 0;
        let mut grab = |_: &Face| {
            calls += 1;
            vec![calls as f32]
        };
        scan.update(None, &mut grab);
        assert_eq!(scan.title, "Can't see your face");
        scan.update(Some(&posed(0.0, 0.0, 40.0)), &mut grab);
        assert_eq!(scan.title, "Come a bit closer");
        for _ in 0..SCAN_HOLD - 1 {
            scan.update(Some(&posed(0.0, 0.0, 150.0)), &mut grab);
        }
        assert!(scan.samples.is_empty()); // has to hold the pose first
        scan.update(Some(&posed(0.0, 0.0, 150.0)), &mut grab);
        assert_eq!(scan.samples.len(), 1);
        assert_eq!(scan.title, SCAN_STEPS[1].1);
        for (dx, dy) in [(0.5, 0.0), (-0.5, 0.0), (0.0, -0.3), (0.0, 0.3)] {
            for _ in 0..SCAN_HOLD {
                scan.update(Some(&posed(dx, dy, 150.0)), &mut grab);
            }
        }
        let poses: Vec<&str> = scan.samples.iter().map(|s| s.0).collect();
        assert_eq!(poses, ["center", "left", "right", "up", "down"]);
        assert!(scan.done());
        scan.update(Some(&posed(0.0, 0.0, 150.0)), &mut grab); // finished scans ignore frames
        assert_eq!(scan.samples.len(), 5);
    }
}
