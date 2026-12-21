//! Local speaker output for PCM packets from the renderer.
use super::{E_FAIL, E_INVALIDARG, PACKET};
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
    bytes: [u8; PACKET],
}
pub struct Speakers {
    handle: HWAVEOUT,
    slots: Box<[Buffer]>,
    next: usize,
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
        let mut handle = HWAVEOUT::default();
        if unsafe {
            waveOutOpen(
                Some(&mut handle),
                index,
                &pcm(),
                None,
                None,
                MIDI_WAVE_OPEN_TYPE(0),
            )
        } != 0
        {
            return Err(Error::new(E_FAIL, "Cannot open stereo audio output"));
        }
        let mut out = Self {
            handle,
            slots: (0..6)
                .map(|_| Buffer {
                    header: WAVEHDR::default(),
                    bytes: [0; PACKET],
                })
                .collect(),
            next: 0,
        };
        for buf in &mut out.slots {
            buf.header.lpData = PSTR(buf.bytes.as_mut_ptr());
            buf.header.dwBufferLength = PACKET as u32;
            if unsafe { waveOutPrepareHeader(handle, &mut buf.header, SIZE) } != 0 {
                return Err(E_FAIL.into());
            }
        }
        Ok(out)
    }
    pub fn send(&mut self, data: &[u8]) -> Result<()> {
        if data.len() != PACKET {
            return Err(E_INVALIDARG.into());
        }
        // Windows retains the boxed buffer until playback completes. Bound latency
        // by dropping a late packet instead of waiting on the renderer.
        let slot = &mut self.slots[self.next];
        if unsafe { (&raw const slot.header.dwFlags).read_unaligned() } & WHDR_INQUEUE != 0 {
            return Ok(());
        }
        slot.bytes.copy_from_slice(data);
        if unsafe { waveOutWrite(self.handle, &mut slot.header, SIZE) } != 0 {
            return Err(Error::new(E_FAIL, "Audio output failed"));
        }
        self.next = (self.next + 1) % self.slots.len();
        Ok(())
    }
}
impl Drop for Speakers {
    fn drop(&mut self) {
        unsafe {
            waveOutReset(self.handle);
            for slot in &mut self.slots {
                waveOutUnprepareHeader(self.handle, &mut slot.header, SIZE);
            }
            waveOutClose(self.handle);
        }
    }
}

#[test]
fn missing_device_fails_closed() {
    assert!(Speakers::open("device:4294967295:Missing").is_err());
}
