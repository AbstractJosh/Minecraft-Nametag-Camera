//! YuNet face detection and SFace face features, ported from OpenCV's FaceDetectorYN and
//! FaceRecognizerSF (objdetect/src/face_detect.cpp, face_recognize.cpp) so the features match
//! the ones already saved in people.json.

use image::RgbImage;
use ort::session::Session;
use ort::value::Tensor;

/// A YuNet row: x, y, w, h, then right eye, left eye, nose, right and left mouth corner (x, y), then score.
pub type Face = [f32; 15];

pub type Result<T> = ort::Result<T>;

const NMS_THRESHOLD: f32 = 0.3; // OpenCV's default
const STRIDES: [usize; 3] = [8, 16, 32];

/// ONNX Runtime from onnxruntime.dll: one next to the exe if there is one, else the one Windows
/// ships for Windows ML (System32, 1.17 on Windows 11).
fn session(model: &[u8]) -> Result<Session> {
    static ENV: std::sync::OnceLock<ort::environment::Environment> = std::sync::OnceLock::new();
    let env = match ENV.get() {
        Some(env) => env,
        None => {
            let env = ort::init().with_name("nametag").build()?;
            ENV.get_or_init(|| env)
        }
    };
    Session::builder(env)?.commit_from_memory(model)
}

pub struct Detector {
    session: Session,
    pad_w: usize,
    pad_h: usize,
    pub score_threshold: f32,
}

impl Detector {
    pub fn new(model: &[u8], w: u32, h: u32, score_threshold: f32) -> Result<Self> {
        let pad = |v: u32| (v as usize - 1) / 32 * 32 + 32;
        Ok(Self { session: session(&any_size(model))?, pad_w: pad(w), pad_h: pad(h), score_threshold })
    }

    pub fn detect(&mut self, img: &RgbImage) -> Result<Vec<Face>> {
        // BGR, 0..255, padded with black at the right and bottom
        let mut input = vec![0f32; 3 * self.pad_h * self.pad_w];
        let plane = self.pad_h * self.pad_w;
        for (x, y, p) in img.enumerate_pixels() {
            let i = y as usize * self.pad_w + x as usize;
            input[i] = p[2] as f32;
            input[plane + i] = p[1] as f32;
            input[2 * plane + i] = p[0] as f32;
        }
        let input = Tensor::from_array(([1, 3, self.pad_h, self.pad_w], input))?;
        let out = self.session.run(ort::inputs![input])?;
        let blob = |kind: &str, stride: usize| -> Result<&[f32]> {
            Ok(out[format!("{kind}_{stride}").as_str()].try_extract_tensor::<f32>()?.1)
        };

        let mut faces = Vec::new();
        for stride in STRIDES {
            let (cols, rows) = (self.pad_w / stride, self.pad_h / stride);
            let (cls, obj, bbox, kps) = (blob("cls", stride)?, blob("obj", stride)?, blob("bbox", stride)?, blob("kps", stride)?);
            let s = stride as f32;
            for r in 0..rows {
                for c in 0..cols {
                    let idx = r * cols + c;
                    let score = (cls[idx].clamp(0.0, 1.0) * obj[idx].clamp(0.0, 1.0)).sqrt();
                    if score < self.score_threshold {
                        continue;
                    }
                    let (cf, rf) = (c as f32, r as f32);
                    let (cx, cy) = ((cf + bbox[idx * 4]) * s, (rf + bbox[idx * 4 + 1]) * s);
                    let (bw, bh) = (bbox[idx * 4 + 2].exp() * s, bbox[idx * 4 + 3].exp() * s);
                    let mut f = [0f32; 15];
                    f[..4].copy_from_slice(&[cx - bw / 2.0, cy - bh / 2.0, bw, bh]);
                    for n in 0..5 {
                        f[4 + 2 * n] = (kps[idx * 10 + 2 * n] + cf) * s;
                        f[5 + 2 * n] = (kps[idx * 10 + 2 * n + 1] + rf) * s;
                    }
                    f[14] = score;
                    faces.push(f);
                }
            }
        }
        Ok(nms(faces))
    }
}

/// The YuNet file was exported for 640x640 input and ONNX Runtime enforces that, where OpenCV
/// doesn't. Drop the graph's stored shapes (input/output shapes and value_info) so it takes any size.
fn any_size(model: &[u8]) -> Vec<u8> {
    let drop_shape = |value_info: &[u8]| {
        // ValueInfoProto.type (2) -> TypeProto.tensor_type (1) -> TypeProto.Tensor.shape (2)
        edit(value_info, &|f, ty| Some(if f == 2 { edit(ty, &|f, t| Some(if f == 1 { edit(t, &|f, x| (f != 2).then(|| x.to_vec())) } else { t.to_vec() })) } else { ty.to_vec() }))
    };
    // ModelProto.graph (7) -> GraphProto.input (11), output (12), value_info (13)
    edit(model, &|f, graph| {
        Some(if f != 7 {
            graph.to_vec()
        } else {
            edit(graph, &|f, v| match f {
                11 | 12 => Some(drop_shape(v)),
                13 => None,
                _ => Some(v.to_vec()),
            })
        })
    })
}

/// Re-encode a protobuf message, passing every length-delimited field through `f(field, bytes)`:
/// None drops the field, Some(bytes) keeps it with these contents. Other fields are copied as they are.
fn edit(msg: &[u8], f: &dyn Fn(u64, &[u8]) -> Option<Vec<u8>>) -> Vec<u8> {
    fn varint(b: &[u8], i: &mut usize) -> u64 {
        let mut v = 0;
        for shift in (0..64).step_by(7) {
            let byte = b[*i];
            *i += 1;
            v |= ((byte & 0x7f) as u64) << shift;
            if byte < 0x80 {
                break;
            }
        }
        v
    }
    fn put(out: &mut Vec<u8>, mut v: u64) {
        while v >= 0x80 {
            out.push(v as u8 | 0x80);
            v >>= 7;
        }
        out.push(v as u8);
    }
    let (mut out, mut i) = (Vec::with_capacity(msg.len()), 0);
    while i < msg.len() {
        let start = i;
        let key = varint(msg, &mut i);
        match key & 7 {
            0 => drop(varint(msg, &mut i)),
            1 => i += 8,
            5 => i += 4,
            2 => {
                let len = varint(msg, &mut i) as usize;
                let body = &msg[i..i + len];
                i += len;
                if let Some(body) = f(key >> 3, body) {
                    put(&mut out, key);
                    put(&mut out, body.len() as u64);
                    out.extend_from_slice(&body);
                }
                continue;
            }
            _ => panic!("unsupported protobuf wire type"),
        }
        out.extend_from_slice(&msg[start..i]);
    }
    out
}

/// cv::dnn::NMSBoxes on integer boxes: best score first, drop anything overlapping a kept box by > NMS_THRESHOLD IoU.
fn nms(mut faces: Vec<Face>) -> Vec<Face> {
    faces.sort_by(|a, b| b[14].total_cmp(&a[14]));
    let rect = |f: &Face| (f[0] as i32 as f32, f[1] as i32 as f32, f[2] as i32 as f32, f[3] as i32 as f32);
    let mut kept: Vec<Face> = Vec::new();
    for f in faces {
        let (x, y, w, h) = rect(&f);
        let overlaps = kept.iter().any(|k| {
            let (kx, ky, kw, kh) = rect(k);
            let iw = ((x + w).min(kx + kw) - x.max(kx)).max(0.0);
            let ih = ((y + h).min(ky + kh) - y.max(ky)).max(0.0);
            let inter = iw * ih;
            inter / (w * h + kw * kh - inter) > NMS_THRESHOLD
        });
        if !overlaps {
            kept.push(f);
        }
    }
    kept
}

pub struct Recognizer {
    session: Session,
}

/// Where SFace expects the five landmarks in its 112x112 input.
const TEMPLATE: [[f32; 2]; 5] =
    [[38.2946, 51.6963], [73.5318, 51.5014], [56.0252, 71.7366], [41.5493, 92.3655], [70.7299, 92.2041]];
const TEMPLATE_MEAN: [f32; 2] = [56.0262, 71.9008];

impl Recognizer {
    pub fn new(model: &[u8]) -> Result<Self> {
        Ok(Self { session: session(model)? })
    }

    /// The 128-number SFace feature of `face` in `img`.
    pub fn feature(&mut self, img: &RgbImage, face: &Face) -> Result<Vec<f32>> {
        let aligned = align_crop(img, face);
        let mut input = vec![0f32; 3 * 112 * 112];
        for (x, y, p) in aligned.enumerate_pixels() {
            let i = (y * 112 + x) as usize;
            for c in 0..3 {
                input[c * 112 * 112 + i] = p[c] as f32; // RGB: OpenCV swaps its BGR here
            }
        }
        let out = self.session.run(ort::inputs![Tensor::from_array(([1, 3, 112, 112], input))?])?;
        Ok(out[0].try_extract_tensor::<f32>()?.1.to_vec())
    }
}

/// Rotate, scale and shift the face so its landmarks sit on TEMPLATE (least-squares similarity,
/// what OpenCV's Umeyama gives for a non-mirrored face), sampled bilinearly into 112x112.
pub fn align_crop(img: &RgbImage, face: &Face) -> RgbImage {
    let src: Vec<[f32; 2]> = (0..5).map(|n| [face[4 + 2 * n], face[5 + 2 * n]]).collect();
    let mean = [src.iter().map(|p| p[0]).sum::<f32>() / 5.0, src.iter().map(|p| p[1]).sum::<f32>() / 5.0];
    let (mut a, mut b, mut norm) = (0.0f64, 0.0f64, 0.0f64);
    for (s, d) in src.iter().zip(TEMPLATE) {
        let (sx, sy) = ((s[0] - mean[0]) as f64, (s[1] - mean[1]) as f64);
        let (dx, dy) = ((d[0] - TEMPLATE_MEAN[0]) as f64, (d[1] - TEMPLATE_MEAN[1]) as f64);
        a += sx * dx + sy * dy;
        b += sx * dy - sy * dx;
        norm += sx * sx + sy * sy;
    }
    let (a, b) = (a / norm.max(1e-9), b / norm.max(1e-9));
    // forward: d = [a -b; b a] (s - mean) + TEMPLATE_MEAN; we need the inverse for sampling
    let k = a * a + b * b;
    let (ia, ib) = (a / k, -b / k);
    let mut out = RgbImage::new(112, 112);
    for (x, y, p) in out.enumerate_pixels_mut() {
        let (dx, dy) = (x as f64 - TEMPLATE_MEAN[0] as f64, y as f64 - TEMPLATE_MEAN[1] as f64);
        let sx = ia * dx - ib * dy + mean[0] as f64;
        let sy = ib * dx + ia * dy + mean[1] as f64;
        *p = bilinear(img, sx as f32, sy as f32);
    }
    out
}

/// Bilinear sample; outside the image counts as black (OpenCV's BORDER_CONSTANT).
fn bilinear(img: &RgbImage, x: f32, y: f32) -> image::Rgb<u8> {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let px = |xi: i64, yi: i64| -> [f32; 3] {
        if xi < 0 || yi < 0 || xi >= img.width() as i64 || yi >= img.height() as i64 {
            return [0.0; 3];
        }
        let p = img.get_pixel(xi as u32, yi as u32);
        [p[0] as f32, p[1] as f32, p[2] as f32]
    };
    let (x0, y0) = (x0 as i64, y0 as i64);
    let (p00, p10, p01, p11) = (px(x0, y0), px(x0 + 1, y0), px(x0, y0 + 1), px(x0 + 1, y0 + 1));
    let mut o = [0u8; 3];
    for c in 0..3 {
        let top = p00[c] * (1.0 - fx) + p10[c] * fx;
        let bottom = p01[c] * (1.0 - fx) + p11[c] * fx;
        o[c] = (top * (1.0 - fy) + bottom * fy).round().clamp(0.0, 255.0) as u8;
    }
    image::Rgb(o)
}
