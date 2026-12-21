//! Local speaker output for PCM packets from the renderer.
use super::E_FAIL;
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
    System::Threading::{CreateEventW, WaitForSingleObject},
};
use windows::Win32::{
    Media::Multimedia::{DRV_QUERYFUNCTIONINSTANCEID, DRV_QUERYFUNCTIONINSTANCEIDSIZE},
    System::{
        Com::*,
        Threading::{AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW},
    },
};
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
// Keep saved wave device indices and labels, but resolve them to the exact
// endpoint before opening the stream. A missing route must never fall back.
fn endpoint(device: &str) -> Result<IMMDevice> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        if device == "default" {
            return enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia);
        }
        let index = devices()
            .into_iter()
            .find(|(id, name)| device == format!("device:{id}:{name}"))
            .ok_or_else(|| Error::new(E_FAIL, "Selected audio device disconnected"))?
            .0;
        let handle = Some(HWAVEOUT(index as usize as *mut _));
        let mut bytes = 0u32;
        if waveOutMessage(
            handle,
            DRV_QUERYFUNCTIONINSTANCEIDSIZE,
            (&raw mut bytes) as usize,
            0,
        ) != 0
            || !(4..=65536).contains(&bytes)
        {
            return Err(Error::new(E_FAIL, "Cannot resolve output endpoint"));
        }
        let mut id = vec![0u16; bytes as usize / 2 + 1];
        if waveOutMessage(
            handle,
            DRV_QUERYFUNCTIONINSTANCEID,
            id.as_mut_ptr() as usize,
            bytes as usize,
        ) != 0
        {
            return Err(Error::new(E_FAIL, "Cannot identify output endpoint"));
        }
        enumerator.GetDevice(PCWSTR(id.as_ptr()))
    }
}
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}
struct Priority(Option<HANDLE>);
impl Drop for Priority {
    fn drop(&mut self) {
        if let Some(h) = self.0 {
            unsafe {
                let _ = AvRevertMmThreadCharacteristics(h);
            }
        }
    }
}
pub struct Speakers {
    render: IAudioRenderClient,
    client: IAudioClient,
    event: Completion,
    _priority: Priority,
    _apt: Apartment,
    buffer: Vec<u8>,
    frames: u32,
    target: u32,
    started: bool,
    pub rate: u32,
    pub mix_rate: u32,
    pub starved: u64,
}
impl Speakers {
    pub fn open(device: &str) -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let apt = Apartment;
            let client: IAudioClient = endpoint(device)?.Activate(CLSCTX_ALL, None)?;
            let mix = client.GetMixFormat()?;
            let mix_rate = (*mix).nSamplesPerSec;
            CoTaskMemFree(Some(mix.cast()));
            // Stereo float is the native shared-mode mix format on Windows.
            // Keep the existing 48 kHz renderer fallback on uncommon device rates.
            let rate = match mix_rate {
                48000 | 96000 => mix_rate,
                _ => 48000,
            };
            let format = Wave {
                wFormatTag: 3,
                nChannels: 2,
                nSamplesPerSec: rate,
                nAvgBytesPerSec: rate * 8,
                nBlockAlign: 8,
                wBitsPerSample: 32,
                cbSize: 0,
            };
            let event = Completion(CreateEventW(None, false, false, None)?);
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                    | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                    | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                600000,
                0,
                &format,
                None,
            )?;
            client.SetEventHandle(event.0)?;
            let render = client.GetService()?;
            let frames = rate / 100;
            let capacity = client.GetBufferSize()?;
            let target = (capacity / frames).min(4) * frames;
            if target < frames {
                return Err(Error::new(E_FAIL, "Audio device buffer too small"));
            }
            let priority = Priority(AvSetMmThreadCharacteristicsW(w!("Audio"), &mut 0).ok());
            Ok(Self {
                render,
                client,
                event,
                _priority: priority,
                _apt: apt,
                buffer: vec![0; frames as usize * 4],
                frames,
                target,
                started: false,
                rate,
                mix_rate,
                starved: 0,
            })
        }
    }
    pub fn write(&mut self, fill: impl FnOnce(&mut [u8]) -> bool) -> Result<bool> {
        unsafe {
            // Use actual device padding, independent of callback batching. Prime
            // before Start and only request space available in this endpoint.
            loop {
                let padding = self.client.GetCurrentPadding()?;
                if padding + self.frames <= self.target {
                    if self.started && padding == 0 {
                        self.starved += 1;
                    }
                    break;
                }
                if !self.started {
                    self.client.Start()?;
                    self.started = true;
                }
                if WaitForSingleObject(self.event.0, 500) != WAIT_OBJECT_0 {
                    return Err(Error::new(E_FAIL, "Audio device clock stopped"));
                }
            }
            if !fill(&mut self.buffer) {
                return Ok(false);
            }
            let ptr = self.render.GetBuffer(self.frames)?;
            let samples =
                std::slice::from_raw_parts_mut(ptr.cast::<f32>(), self.frames as usize * 2);
            for (out, input) in samples.iter_mut().zip(self.buffer.as_chunks::<2>().0) {
                *out = i16::from_le_bytes([input[0], input[1]]) as f32 / 32768.;
            }
            self.render.ReleaseBuffer(self.frames, 0)?;
            Ok(true)
        }
    }
}
impl Drop for Speakers {
    fn drop(&mut self) {
        if self.started {
            unsafe {
                let _ = self.client.Stop();
            }
        }
    }
}

#[test]
fn missing_device_fails_closed() {
    assert!(Speakers::open("device:4294967295:Missing").is_err());
}
