//! Per-user DirectShow capture source. The Playback worker owns registration
//! and publishes bottom-up BGRX into a session-local, single-frame mailbox.
#![cfg(windows)]
use sha2::{Digest, Sha256};
use std::{mem::size_of, path::Path, ptr};
use windows::{
    Win32::{
        Foundation::*,
        System::{Memory::*, Registry::*, SystemInformation::GetTickCount64, Threading::*},
    },
    core::*,
};
mod filter;
pub mod sound;
pub const PACKET: usize = 960 * 4; // 20 ms stereo 48 kHz signed PCM16
const RING: u64 = 8;
const MIC: Format = Format {
    w: 0,
    h: 0,
    fps: 50,
};

#[derive(Clone, Copy, PartialEq)]
#[repr(C)]
struct Format {
    w: u32,
    h: u32,
    fps: u32,
}
impl Format {
    fn valid(self) -> bool {
        self == MIC
            || matches!((self.w, self.h), (854, 480) | (1280, 720) | (1920, 1080))
                && matches!(self.fps, 24 | 25 | 30 | 50 | 60)
    }
    fn size(self) -> usize {
        if self == MIC {
            PACKET
        } else {
            (self.w * self.h * 4) as usize
        }
    }
}
const HEADER: usize = 24;
const TOTAL: usize = HEADER + 1920 * 1080 * 4;
struct Mapping {
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    file: HANDLE,
    lock: HANDLE,
}
impl Drop for Mapping {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.lock);
            let _ = CloseHandle(self.file);
        }
    }
}
struct Guard(HANDLE, bool);
impl Drop for Guard {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            if self.1 {
                let _ = CloseHandle(self.0);
            }
        }
    }
}
impl Mapping {
    fn open(id: GUID, write: bool) -> Result<Self> {
        let name = HSTRING::from(format!(r"Local\PilotAV.Frame.1.{id:?}"));
        let mutex = HSTRING::from(format!(r"Local\PilotAV.Lock.1.{id:?}"));
        // Keep the handle open so new consumers can still resolve the name.
        unsafe {
            let file = if write {
                CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    None,
                    PAGE_READWRITE,
                    0,
                    TOTAL as u32,
                    &name,
                )?
            } else {
                OpenFileMappingW(FILE_MAP_READ.0, false, &name)?
            };
            let view = MapViewOfFile(
                file,
                if write { FILE_MAP_WRITE } else { FILE_MAP_READ },
                0,
                0,
                TOTAL,
            );
            if view.Value.is_null() {
                let err = Error::from_thread();
                let _ = CloseHandle(file);
                return Err(err);
            }
            match CreateMutexW(None, false, &mutex) {
                Ok(lock) => Ok(Self { view, lock, file }),
                Err(e) => {
                    let _ = UnmapViewOfFile(view);
                    let _ = CloseHandle(file);
                    Err(e)
                }
            }
        }
    }
    fn access<T>(&self, f: impl FnOnce(*mut u8) -> T) -> Result<T> {
        match unsafe { WaitForSingleObject(self.lock, 100) } {
            WAIT_OBJECT_0 | WAIT_ABANDONED => {
                let _guard = Guard(self.lock, false);
                Ok(f(self.view.Value.cast()))
            }
            _ => Err(E_FAIL.into()),
        }
    }
    fn format(&self) -> Result<Format> {
        let fmt = self.access(|p| unsafe { p.cast::<Format>().read() })?;
        if fmt.valid() {
            Ok(fmt)
        } else {
            Err(E_INVALIDARG.into())
        }
    }
    // Each consumer has its own cursor. Leave one packet of jitter buffer,
    // jump to the latest pair on overrun and never replay stale audio.
    fn audio(&self, cursor: &mut u64, dst: &mut [u8]) {
        let ok = self.access(|p| unsafe {
            let stamp = p.add(16).cast::<u64>().read();
            let end = p.add(HEADER).cast::<u64>().read();
            if stamp == 0 || GetTickCount64().abs_diff(stamp) > 150 || end < 2 {
                *cursor = 0;
                return false;
            }
            if end == *cursor {
                return false;
            }
            if *cursor == 0 || end.wrapping_sub(*cursor) > 4 {
                *cursor = end - 2;
            }
            let offset = HEADER + 8 + (*cursor % RING) as usize * PACKET;
            ptr::copy_nonoverlapping(p.add(offset), dst.as_mut_ptr(), PACKET);
            *cursor = cursor.wrapping_add(1);
            true
        });
        if !matches!(ok, Ok(true)) {
            dst.fill(0)
        }
    }
    fn read(&self, fmt: Format, dst: &mut [u8]) {
        // Never calculate copy sizes from shared memory. Stalled producers go black.
        let ok = self.access(|p| unsafe {
            let stamp = p.add(16).cast::<u64>().read();
            if stamp == 0
                || GetTickCount64().abs_diff(stamp) > 2000
                || p.cast::<Format>().read() != fmt
            {
                return false;
            }
            ptr::copy_nonoverlapping(p.add(HEADER), dst.as_mut_ptr(), dst.len());
            true
        });
        if !matches!(ok, Ok(true)) {
            dst.fill(0)
        }
    }
}
fn keys(id: GUID) -> [String; 2] {
    let category = if id.data1 == 0x57bdb23a {
        "33D9A762-90C8-11D0-BD43-00A0C911CE86"
    } else {
        "860BB310-5D01-11D0-BD3B-00A0C911CE86"
    };
    [
        format!(r"Software\Classes\CLSID\{{{id:?}}}"),
        format!(r"Software\Classes\CLSID\{{{category}}}\Instance\{{{id:?}}}"),
    ]
}
fn set(key: &str, name: &str, value: &str) -> Result<()> {
    let value = HSTRING::from(value);
    unsafe {
        let mut h = HKEY::default();
        RegCreateKeyW(HKEY_CURRENT_USER, &HSTRING::from(key), &mut h).ok()?;
        RegCloseKey(h).ok()?;
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            &HSTRING::from(name),
            REG_SZ.0,
            Some(value.as_ptr().cast()),
            ((value.len() + 1) * 2) as u32,
        )
        .ok()
    }
}
pub struct Publisher {
    id: GUID,
    map: Mapping,
    fmt: Format,
    _owner: Guard,
}
impl Publisher {
    pub fn id(&self) -> GUID {
        self.id
    }
    pub fn start(dll: &Path, name: &str, w: u32, h: u32, fps: u32) -> Result<Self> {
        if w == 0 {
            return Err(E_INVALIDARG.into());
        }
        Self::open(dll, name, Format { w, h, fps })
    }
    pub fn microphone(dll: &Path, name: &str) -> Result<Self> {
        Self::open(dll, name, MIC)
    }
    fn open(dll: &Path, name: &str, fmt: Format) -> Result<Self> {
        if !fmt.valid() || name.trim().is_empty() || name.chars().any(char::is_control) {
            return Err(E_INVALIDARG.into());
        }
        let path = dll
            .canonicalize()
            .map_err(|_| Error::new(E_FAIL, "Install PilotAV Camera alongside Playback"))?;
        let path = path.to_str().ok_or(E_INVALIDARG)?;
        let path = path.strip_prefix(r"\\?\").unwrap_or(path);
        let digest = Sha256::digest(name.trim().to_ascii_lowercase().as_bytes());
        let mut id = GUID::from_u128(
            0x57bdb239_f845_4e93_8000_000000000000
                | (u64::from_le_bytes(digest[..8].try_into().unwrap()) & 0x3fff_ffff_ffff_ffff)
                    as u128,
        );
        if fmt == MIC {
            id.data1 = 0x57bdb23a;
        }
        let map = Mapping::open(id, true)?;
        let owner = unsafe {
            CreateMutexW(
                None,
                false,
                &HSTRING::from(format!(r"Local\PilotAV.Owner.{id:?}")),
            )?
        };
        if !matches!(
            unsafe { WaitForSingleObject(owner, 0) },
            WAIT_OBJECT_0 | WAIT_ABANDONED
        ) {
            unsafe {
                let _ = CloseHandle(owner);
            }
            return Err(Error::new(E_FAIL, "Camera already publishing"));
        }
        let this = Self {
            id,
            map,
            fmt,
            _owner: Guard(owner, true),
        };
        this.map.access(|p| unsafe {
            p.cast::<Format>().write(fmt);
            if fmt == MIC {
                p.add(HEADER).cast::<u64>().write(0)
            }
            p.add(16).cast::<u64>().write(0)
        })?;
        let [class, device] = keys(id);
        let server = format!(r"{class}\InprocServer32");
        set(&server, "", path)?;
        set(&server, "ThreadingModel", "Both")?;
        set(&device, "CLSID", &format!("{{{id:?}}}"))?;
        let suffix = if fmt == MIC { " Mic" } else { "" };
        set(
            &device,
            "FriendlyName",
            &format!("PilotAV {}{suffix}", name.trim()),
        )?;
        Ok(this)
    }
    pub fn send(&mut self, rgba: &[u8]) -> Result<()> {
        if self.fmt.size() != rgba.len() {
            return Err(E_INVALIDARG.into());
        }
        if self.fmt == MIC {
            return self.map.access(|p| unsafe {
                let seq = p.add(HEADER).cast::<u64>();
                let n = seq.read();
                ptr::copy_nonoverlapping(
                    rgba.as_ptr(),
                    p.add(HEADER + 8 + (n % RING) as usize * PACKET),
                    PACKET,
                );
                seq.write(n.wrapping_add(1));
                p.add(16).cast::<u64>().write(GetTickCount64());
            });
        }
        let stride = self.fmt.w as usize * 4;
        self.map.access(|p| unsafe {
            let stamp = p.add(16).cast::<u64>();
            stamp.write(0);
            let out = std::slice::from_raw_parts_mut(p.add(HEADER), rgba.len());
            for (src, row) in rgba
                .chunks_exact(stride)
                .rev()
                .zip(out.chunks_exact_mut(stride))
            {
                for (s, d) in src
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(row.as_chunks_mut::<4>().0)
                {
                    d.copy_from_slice(&[s[2], s[1], s[0], 255]);
                }
            }
            stamp.write(GetTickCount64());
        })
    }
}
impl Drop for Publisher {
    fn drop(&mut self) {
        let _ = self
            .map
            .access(|p| unsafe { p.add(16).cast::<u64>().write(0) });
        for key in keys(self.id).iter().rev() {
            unsafe {
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key));
            }
        }
    }
}
