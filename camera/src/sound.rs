//! Local speaker output for PCM packets from the renderer.
use super::{E_FAIL, PACKET};
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
    System::Threading::{CreateEventW, WaitForSingleObject},
};
pub const BLOCK: usize = PACKET / 2;
// DVS can report completions in batches longer than 30 ms.
const SLOTS: usize = 8;
struct Completion(HANDLE);
impl Drop for Completion {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
use windows::{Win32::Media::Audio::*, core::*};
pub(crate) type Wave = WAVEFORMATEX;
pub(crate) fn pcm() -> Wave {
    Wave {
        wFormatTag: 1,
        nChannels: 2,
        nSamplesPerSec: 48000,
        nAvgBytesPerSec: 192000,
        nBlockAlign: 4,
        wBitsPerSample: 16,
        cbSize: 0,
    }
}
pub fn devices() -> Vec<(u32, String)> {
    (0..unsafe { waveOutGetNumDevs() })
        .filter_map(|i| {
            let mut caps = WAVEOUTCAPSW::default();
            if unsafe {
                waveOutGetDevCapsW(i as usize, &mut caps, size_of::<WAVEOUTCAPSW>() as u32)
            } != 0
            {
                return None;
            }
            let name = caps.szPname;
            Some((
                i,
                String::from_utf16_lossy(
                    &name[..name.iter().position(|&v| v == 0).unwrap_or(name.len())],
                ),
            ))
        })
        .collect()
}
struct Buffer {
    header: WAVEHDR,
    bytes: [u8; BLOCK],
}
pub struct Speakers {
    handle: HWAVEOUT,
    slots: Box<[Buffer]>,
    next: usize,
    started: bool,
    completed: Completion,
}
const SIZE: u32 = size_of::<WAVEHDR>() as u32;
impl Speakers {
    pub fn open(device: &str) -> Result<Self> {
        let index = if device == "default" {
            WAVE_MAPPER
        } else {
            devices()
                .into_iter()
                .find(|(id, name)| device == format!("device:{id}:{name}"))
                .ok_or_else(|| Error::new(E_FAIL, "Selected audio device disconnected"))?
                .0
        };
        let completed = Completion(unsafe { CreateEventW(None, false, false, None)? });
        let mut handle = HWAVEOUT::default();
        if unsafe {
            waveOutOpen(
                Some(&mut handle),
                index,
                &pcm(),
                Some(completed.0.0 as usize),
                None,
                CALLBACK_EVENT,
            )
        } != 0
        {
            return Err(Error::new(E_FAIL, "Cannot open stereo audio output"));
        }
        let out = Self {
            handle,
            slots: (0..SLOTS)
                .map(|_| Buffer {
                    header: WAVEHDR::default(),
                    bytes: [0; BLOCK],
                })
                .collect(),
            next: 0,
            started: false,
            completed,
        };
        // Queue 80 ms before starting. Afterwards completion of the oldest
        // block clocks the next write, independently of network arrivals.
        if unsafe { waveOutPause(handle) } != 0 {
            return Err(Error::new(E_FAIL, "Cannot prime audio output"));
        }
        Ok(out)
    }
    fn wait_for_slot(&mut self) -> Result<()> {
        if !self.started {
            return Ok(());
        }
        let header = &raw mut self.slots[self.next].header;
        // Unprepare is the ownership check. A completion from a different
        // slot can also wake this event, so always check the result again.
        loop {
            match unsafe { waveOutUnprepareHeader(self.handle, header, SIZE) } {
                0 => return Ok(()),
                WAVERR_STILLPLAYING
                    if unsafe { WaitForSingleObject(self.completed.0, 500) } == WAIT_OBJECT_0 =>
                {
                    continue;
                }
                _ => return Err(Error::new(E_FAIL, "Audio device stopped consuming samples")),
            }
        }
    }
    pub fn write(&mut self, fill: impl FnOnce(&mut [u8; BLOCK]) -> bool) -> Result<bool> {
        self.wait_for_slot()?;
        let slot = &mut self.slots[self.next];
        if !fill(&mut slot.bytes) {
            return Ok(false);
        }
        slot.header = WAVEHDR {
            lpData: PSTR(slot.bytes.as_mut_ptr()),
            dwBufferLength: BLOCK as u32,
            ..Default::default()
        };
        unsafe {
            if waveOutPrepareHeader(self.handle, &mut slot.header, SIZE) != 0
                || waveOutWrite(self.handle, &mut slot.header, SIZE) != 0
            {
                return Err(Error::new(E_FAIL, "Audio output failed"));
            }
        }
        self.next = (self.next + 1) % SLOTS;
        if self.next == 0 && !self.started {
            if unsafe { waveOutRestart(self.handle) } != 0 {
                return Err(Error::new(E_FAIL, "Cannot start audio output"));
            }
            self.started = true;
        }
        Ok(true)
    }
}
impl Drop for Speakers {
    fn drop(&mut self) {
        unsafe {
            // The driver must release the headers before their backing storage.
            waveOutReset(self.handle);
            let mut busy = false;
            for slot in self.slots.iter_mut() {
                busy |= waveOutUnprepareHeader(self.handle, &mut slot.header, SIZE)
                    == WAVERR_STILLPLAYING;
            }
            waveOutClose(self.handle);
            if busy {
                std::mem::forget(std::mem::take(&mut self.slots));
            }
        }
    }
}

#[test]
fn missing_device_fails_closed() {
    assert!(Speakers::open("device:4294967295:Missing").is_err());
}
