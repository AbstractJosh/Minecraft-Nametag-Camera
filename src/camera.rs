//! Webcam capture through Media Foundation's source reader, which decodes MJPEG/YUY2/NV12 webcams
//! to RGB32 for us (what OpenCV's MSMF backend does too).

use image::RgbImage;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree};
use windows::core::Result;

const STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

pub struct Camera {
    reader: IMFSourceReader,
    pub width: u32,
    pub height: u32,
    stride: i32, // bytes per row; negative = bottom-up
}

impl Camera {
    /// Open webcam number `index` at the native mode closest to `want` (fastest frame rate on ties).
    pub fn open(index: usize, want: (u32, u32)) -> Result<Camera> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 1)?;
            let attrs = attrs.unwrap();
            attrs.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID)?;
            let mut list = std::ptr::null_mut();
            let mut count = 0;
            MFEnumDeviceSources(&attrs, &mut list, &mut count)?;
            let devices: Vec<Option<IMFActivate>> =
                (0..count as usize).map(|i| std::ptr::read(list.add(i))).collect(); // takes ownership of each
            CoTaskMemFree(Some(list as _));
            let device = devices.get(index).cloned().flatten().ok_or_else(|| windows::core::Error::from(MF_E_NOT_FOUND))?;
            let source: IMFMediaSource = device.ActivateObject()?;

            let mut rattrs = None;
            MFCreateAttributes(&mut rattrs, 1)?;
            let rattrs = rattrs.unwrap();
            rattrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?; // let MF convert to RGB32
            let reader = MFCreateSourceReaderFromMediaSource(&source, &rattrs)?;

            let mut best: Option<((u32, i64), IMFMediaType)> = None;
            let mut i = 0;
            while let Ok(t) = reader.GetNativeMediaType(STREAM, i) {
                i += 1;
                let Ok(size) = t.GetUINT64(&MF_MT_FRAME_SIZE) else { continue };
                let (w, h) = ((size >> 32) as u32, size as u32);
                let fps = t.GetUINT64(&MF_MT_FRAME_RATE).map_or(0, |r| ((r >> 32) * 1000 / (r as u32).max(1) as u64) as i64);
                let key = (w.abs_diff(want.0) + h.abs_diff(want.1), -fps);
                if best.as_ref().is_none_or(|(k, _)| key < *k) {
                    best = Some((key, t));
                }
            }
            if let Some((_, t)) = best {
                reader.SetCurrentMediaType(STREAM, None, &t)?;
            }
            let rgb = MFCreateMediaType()?;
            rgb.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            rgb.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            reader.SetCurrentMediaType(STREAM, None, &rgb)?;
            let current = reader.GetCurrentMediaType(STREAM)?;
            let size = current.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let (width, height) = ((size >> 32) as u32, size as u32);
            let stride = current.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(width as i32 * 4, |s| s as i32);
            Ok(Camera { reader, width, height, stride })
        }
    }

    /// Read the next frame into `frame` (resized to fit). Ok(false) when the camera stopped sending.
    pub fn read(&self, frame: &mut RgbImage) -> Result<bool> {
        unsafe {
            loop {
                let mut flags = 0u32;
                let mut sample = None;
                self.reader.ReadSample(STREAM, 0, None, Some(&mut flags), None, Some(&mut sample))?;
                if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 | MF_SOURCE_READERF_ERROR.0 as u32) != 0 {
                    return Ok(false);
                }
                let Some(sample) = sample else { continue }; // a stream tick, no picture yet
                let buffer = sample.ConvertToContiguousBuffer()?;
                let mut data = std::ptr::null_mut();
                let mut len = 0u32;
                buffer.Lock(&mut data, None, Some(&mut len))?;
                let bytes = std::slice::from_raw_parts(data, len as usize);
                let (w, h) = (self.width, self.height);
                if frame.dimensions() != (w, h) {
                    *frame = RgbImage::new(w, h);
                }
                let pitch = self.stride.unsigned_abs() as usize;
                for y in 0..h as usize {
                    let src_row = if self.stride < 0 { h as usize - 1 - y } else { y };
                    let Some(row) = bytes.get(src_row * pitch..src_row * pitch + w as usize * 4) else { break };
                    let out = &mut frame.as_mut()[y * w as usize * 3..(y + 1) * w as usize * 3];
                    for (o, p) in out.chunks_exact_mut(3).zip(row.chunks_exact(4)) {
                        o.copy_from_slice(&[p[2], p[1], p[0]]); // BGRx -> RGB
                    }
                }
                buffer.Unlock()?;
                return Ok(true);
            }
        }
    }
}
