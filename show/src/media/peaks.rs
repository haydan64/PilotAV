//! Stream one media file at a time, away from the show and output threads.
//! Each 5 ms bin stores peak magnitude and RMS as linear unsigned bytes.
use super::*;
use symphonia::core::{
    audio::SampleBuffer, errors::Error, formats::FormatOptions, io::MediaSourceStream, probe::Hint,
};
use symphonia::default::{get_codecs, get_probe};
const HZ: usize = 200;
const MAX_BINS: usize = 16 * 1024 * 1024;
static ANALYSIS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Default)]
struct Peaks {
    bytes: Vec<u8>,
    peak: f32,
    energy: f64,
    count: usize,
}
impl Peaks {
    fn flush(&mut self) {
        if self.count > 0 {
            let rms = (self.energy / self.count as f64).sqrt();
            self.bytes
                .extend([(self.peak * 255.).round() as u8, (rms * 255.).round() as u8]);
            self.peak = 0.;
            self.energy = 0.;
            self.count = 0;
        }
    }
    fn add(&mut self, first: u64, rate: u32, channels: usize, samples: &[f32]) -> Option<()> {
        if rate == 0 || channels == 0 {
            return None;
        }
        for (i, frame) in samples.chunks_exact(channels).enumerate() {
            let bin = first.checked_add(i as u64)?.checked_mul(HZ as u64)? / rate as u64;
            if bin >= MAX_BINS as u64 {
                return None;
            }
            let index = bin as usize * 2;
            if index != self.bytes.len() {
                self.flush();
                if index < self.bytes.len() {
                    continue;
                }
                self.bytes.resize(index, 0);
            }
            for &v in frame {
                self.peak = self.peak.max(v.abs());
                self.energy += (v * v) as f64;
            }
            self.count += channels;
        }
        Some(())
    }
}
fn analyze(file: fs::File) -> Option<Vec<u8>> {
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let opts = FormatOptions {
        enable_gapless: true,
        ..Default::default()
    };
    let mut format = get_probe()
        .format(&Hint::new(), stream, &opts, &Default::default())
        .ok()?
        .format;
    let (id, timebase, mut decoder) = format.tracks().iter().find_map(|t| {
        let params = &t.codec_params;
        let decoder = get_codecs().make(params, &Default::default()).ok()?;
        Some((t.id, params.time_base?, decoder))
    })?;
    let mut peaks = Peaks::default();
    let mut buf: Option<SampleBuffer<f32>> = None;
    loop {
        let packet = match format.next_packet() {
            Ok(p) if p.track_id() == id => p,
            Ok(_) => continue,
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(_) => return None,
        };
        let audio = match decoder.decode(&packet) {
            Ok(a) => a,
            Err(Error::DecodeError(_)) => continue,
            Err(_) => return None,
        };
        let spec = *audio.spec();
        let channels = spec.channels.count();
        let n = audio.frames();
        if n == 0 {
            continue;
        }
        let size = n.checked_mul(channels)?;
        if size > 16 * 1024 * 1024 {
            return None;
        }
        if buf.as_ref().is_none_or(|b| b.capacity() < size) {
            buf = Some(SampleBuffer::new(n as u64, spec));
        }
        let samples = buf.as_mut()?;
        samples.copy_interleaved_ref(audio);
        // Timestamp each packet so a missing packet leaves a gap, not a shift.
        let first = packet.ts as u128 * timebase.numer as u128 * spec.rate as u128;
        let first = first.checked_div(timebase.denom as u128)?;
        peaks.add(
            first.try_into().ok()?,
            spec.rate,
            channels,
            samples.samples(),
        )?;
    }
    peaks.flush();
    (!peaks.bytes.is_empty()).then_some(peaks.bytes)
}
pub(super) async fn download(
    State(a): State<Shared>,
    h: HeaderMap,
    Path(hash): Path<String>,
) -> Result<Response, (StatusCode, String)> {
    operator(&a, &h)?;
    if !hash_ok(&hash) {
        return Err(bad("Invalid media".into()));
    }
    let path = a.media.root.join(hash);
    if !disk::try_exists(&path).await.map_err(io)? {
        return Err((StatusCode::NOT_FOUND, "Missing media".into()));
    }
    let cache = path.with_extension("peaks-v1");
    if !disk::try_exists(&cache).await.map_err(io)? {
        let guard = ANALYSIS.lock().await;
        if !disk::try_exists(&cache).await.map_err(io)? {
            let dest = cache.clone();
            tokio::task::spawn_blocking(move || {
                let _guard = guard;
                let file = fs::File::open(path).map_err(io)?;
                let bytes = analyze(file).ok_or_else(|| {
                    (
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "No decodable waveform".into(),
                    )
                })?;
                let tmp = dest.with_extension(token());
                fs::write(&tmp, bytes).map_err(io)?;
                fs::rename(&tmp, dest).map_err(io)
            })
            .await
            .map_err(|_| bad("Waveform analysis failed".into()))??;
        }
    }
    let file = disk::File::open(cache).await.map_err(io)?;
    Ok(Response::builder()
        .header("content-type", "application/octet-stream")
        .header("cache-control", "private, max-age=31536000, immutable")
        .body(Body::from_stream(ReaderStream::new(file)))
        .unwrap())
}
#[test]
fn louder_channel_and_timestamp_gap() {
    let mut p = Peaks::default();
    p.add(0, 48000, 2, &[0., -1., 0., 0.]).unwrap();
    p.add(480, 48000, 1, &[0.5]).unwrap();
    p.flush();
    assert_eq!(p.bytes, [255, 128, 0, 0, 128, 128]);
    assert!(p.add(u64::MAX, 48000, 1, &[1.]).is_none());
}
