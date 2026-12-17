//! Sends frames to the OBS Virtual Camera: the shared-memory queue its DirectShow filter reads,
//! ported from obs-studio's shared/obs-shared-memory-queue/shared-memory-queue.c (what pyvirtualcam
//! uses). OBS must be installed for the camera device to exist; it doesn't need to be running.

use image::RgbImage;
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::System::Memory::*;
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Registry::{HKEY, HKEY_CLASSES_ROOT, KEY_READ, RegCloseKey, RegOpenKeyExW};
use windows::core::w;

pub const DEVICE: &str = "OBS Virtual Camera";

#[repr(C)]
struct Header {
    write_idx: u32,
    read_idx: u32,
    state: u32,
    offsets: [u32; 3],
    kind: u32,
    cx: u32,
    cy: u32,
    interval: u64, // 100 ns units
    reserved: [u32; 8],
}

const STATE_STARTING: u32 = 1;
const STATE_READY: u32 = 2;
const STATE_STOPPING: u32 = 3;
const FRAME_HEADER_SIZE: u32 = 32; // each slot starts with its u64 timestamp

pub struct VirtualCam {
    handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    offsets: [u32; 3],
    nv12: Vec<u8>,
    clock: (i64, i64), // QPC start, frequency
}

impl VirtualCam {
    pub fn new(width: u32, height: u32, fps: f64) -> Result<VirtualCam, String> {
        unsafe {
            let mut key = HKEY::default();
            let obs = w!("CLSID\\{A3FCE0F5-3493-419F-958A-ABA1250EC20B}");
            if RegOpenKeyExW(HKEY_CLASSES_ROOT, obs, None, KEY_READ, &mut key).is_err() {
                return Err("OBS Virtual Camera device not found. Is OBS installed?".into());
            }
            let _ = RegCloseKey(key);

            let name = w!("OBSVirtualCamVideo");
            if let Ok(h) = OpenFileMappingW(FILE_MAP_READ.0, false, name) {
                let _ = CloseHandle(h);
                return Err("The OBS Virtual Camera is already in use.".into());
            }
            let align = |v: u32| (v + 31) & !31;
            let frame_size = width * height * 3 / 2;
            let mut size = align(size_of::<Header>() as u32);
            let mut offsets = [0; 3];
            for o in &mut offsets {
                *o = size;
                size = align(size + frame_size + FRAME_HEADER_SIZE);
            }
            let handle = CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, size, name)
                .map_err(|e| format!("virtual camera output could not be started: {e}"))?;
            let view = MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, 0);
            if view.Value.is_null() {
                let _ = CloseHandle(handle);
                return Err("virtual camera output could not be started".into());
            }
            (view.Value as *mut Header).write(Header {
                write_idx: 0,
                read_idx: 0,
                state: STATE_STARTING,
                offsets,
                kind: 0, // video
                cx: width,
                cy: height,
                interval: (10_000_000.0 / fps) as u64,
                reserved: [0; 8],
            });
            let (mut start, mut freq) = (0, 0);
            let _ = QueryPerformanceCounter(&mut start);
            let _ = QueryPerformanceFrequency(&mut freq);
            Ok(VirtualCam { handle, view, offsets, nv12: vec![0; frame_size as usize], clock: (start, freq.max(1)) })
        }
    }

    pub fn send(&mut self, frame: &RgbImage) {
        rgb_to_nv12(frame, &mut self.nv12);
        unsafe {
            let base = self.view.Value as *mut u8;
            let header = base as *mut Header;
            let inc = std::ptr::read_volatile(&(*header).write_idx).wrapping_add(1);
            std::ptr::write_volatile(&mut (*header).write_idx, inc);
            let slot = base.add(self.offsets[(inc % 3) as usize] as usize);
            let mut now = 0;
            let _ = QueryPerformanceCounter(&mut now);
            let ns = ((now - self.clock.0) as f64 * 1e9 / self.clock.1 as f64) as u64;
            (slot as *mut u64).write_unaligned(ns);
            std::ptr::copy_nonoverlapping(self.nv12.as_ptr(), slot.add(FRAME_HEADER_SIZE as usize), self.nv12.len());
            std::ptr::write_volatile(&mut (*header).read_idx, inc);
            std::ptr::write_volatile(&mut (*header).state, STATE_READY);
        }
    }
}

impl Drop for VirtualCam {
    fn drop(&mut self) {
        unsafe {
            std::ptr::write_volatile(&mut (*(self.view.Value as *mut Header)).state, STATE_STOPPING);
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.handle);
        }
    }
}

/// RGB to NV12 (BT.601 limited range, libyuv's integer formulas; chroma averaged over 2x2).
pub fn rgb_to_nv12(frame: &RgbImage, out: &mut [u8]) {
    let (w, h) = (frame.width() as usize, frame.height() as usize);
    let px = frame.as_raw();
    let (y_plane, uv_plane) = out.split_at_mut(w * h);
    for (i, p) in px.chunks_exact(3).enumerate() {
        let (r, g, b) = (p[0] as i32, p[1] as i32, p[2] as i32);
        y_plane[i] = ((66 * r + 129 * g + 25 * b + 0x1080) >> 8) as u8;
    }
    for y in (0..h - h % 2).step_by(2) {
        for x in (0..w - w % 2).step_by(2) {
            let at = |dx: usize, dy: usize, c: usize| px[((y + dy) * w + x + dx) * 3 + c] as i32;
            let avg = |c| (at(0, 0, c) + at(1, 0, c) + at(0, 1, c) + at(1, 1, c) + 2) >> 2;
            let (r, g, b) = (avg(0), avg(1), avg(2));
            let i = (y / 2) * w + x;
            uv_plane[i] = ((112 * b - 74 * g - 38 * r + 0x8080) >> 8) as u8;
            uv_plane[i + 1] = ((112 * r - 94 * g - 18 * b + 0x8080) >> 8) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn nv12_colours() {
        let px = |r, g, b| image::RgbImage::from_pixel(2, 2, image::Rgb([r, g, b]));
        let mut out = vec![0; 6];
        super::rgb_to_nv12(&px(255, 255, 255), &mut out);
        assert_eq!(out, [235, 235, 235, 235, 128, 128]); // video-range white, no colour
        super::rgb_to_nv12(&px(0, 0, 0), &mut out);
        assert_eq!(out, [16, 16, 16, 16, 128, 128]);
        super::rgb_to_nv12(&px(255, 0, 0), &mut out);
        assert!(out[4] < 128 && out[5] > 200); // red: low U, high V
    }
}
