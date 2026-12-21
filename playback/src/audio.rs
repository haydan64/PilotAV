//! A separate bounded audio queue keeps sound independent of video backpressure.
use super::*;
use pilotav_routing::Output;
use std::sync::mpsc;
#[cfg(windows)]
pub fn devices() -> Vec<Value> {
    pilotav_camera::sound::devices()
        .into_iter()
        .take(64)
        .map(|(id, name)| json!({"id":format!("device:{id}:{name}"),"name":name}))
        .collect()
}
#[cfg(not(windows))]
pub fn devices() -> Vec<Value> {
    vec![]
}
#[derive(Default)]
struct Stats {
    rate: u32,
    mix_rate: u32,
    starved: u64,
    buffer_ms: usize,
    received_ms: u64,
    written_ms: u64,
    elapsed_ms: u64,
    underruns: u64,
    overruns: u64,
    full: u64,
}
pub struct Sink {
    stats: Arc<Mutex<Stats>>,
    tx: Option<mpsc::SyncSender<Bytes>>,
    error: Arc<Mutex<Option<String>>>,
}
impl Sink {
    pub fn new(o: Output) -> Self {
        let mut sink = Self {
            tx: None,
            stats: Arc::default(),
            error: Arc::default(),
        };
        if !o.enabled
            || o.audio_route() == "off"
            || (o.audio_route() == "default" && (o.display() || !cfg!(windows)))
        {
            return sink;
        }
        let (tx, rx) = mpsc::sync_channel(8);
        sink.tx = Some(tx);
        let error = sink.error.clone();
        let stats = sink.stats.clone();
        std::thread::spawn(move || {
            if let Err(e) = output(o, rx, stats) {
                *error.lock().unwrap() = Some(format!("Audio output failed · {e}"))
            }
        });
        sink
    }
    pub fn telemetry(&self) -> Value {
        let s = self.stats.lock().unwrap();
        json!({"sample_rate":s.rate,"mix_rate":s.mix_rate,"device_starvations":s.starved,"elapsed_ms":s.elapsed_ms,"received_ms":s.received_ms,"written_ms":s.written_ms,"buffer_ms":s.buffer_ms,"underruns":s.underruns,"overruns":s.overruns,"rejected":s.full})
    }
    pub fn error(&self) -> Option<String> {
        self.error.lock().unwrap().clone()
    }
    pub fn rate(&self) -> u32 {
        self.stats.lock().unwrap().rate
    }
    pub fn push(&self, b: Bytes) -> StatusCode {
        if b.len() != self.rate() as usize / 50 * 4 || b.is_empty() {
            return StatusCode::BAD_REQUEST;
        }
        match &self.tx {
            None => StatusCode::NOT_FOUND,
            Some(tx) => match tx.try_send(b) {
                Ok(()) => StatusCode::NO_CONTENT,
                Err(mpsc::TrySendError::Full(_)) => {
                    self.stats.lock().unwrap().full += 1;
                    StatusCode::TOO_MANY_REQUESTS
                }
                Err(_) => StatusCode::SERVICE_UNAVAILABLE,
            },
        }
    }
}
#[cfg(windows)]
fn output(o: Output, rx: mpsc::Receiver<Bytes>, stats: Arc<Mutex<Stats>>) -> Result<()> {
    if o.audio_route() == "mic" {
        let dll = env::current_exe()?.with_file_name("pilotav_camera.dll");
        stats.lock().unwrap().rate = 48000;
        let mut mic = pilotav_camera::Publisher::microphone(&dll, &o.name)?;
        for b in rx {
            mic.send(&b)?;
        }
    } else {
        let mut device = pilotav_camera::sound::Speakers::open(o.audio_route())?;
        let mut q = pcm::Queue::new(device.rate);
        {
            let mut s = stats.lock().unwrap();
            s.rate = device.rate;
            s.mix_rate = device.mix_rate;
        }
        let start = Instant::now();
        let mut received = 0;
        while device.write(|block| {
            loop {
                match rx.try_recv() {
                    Ok(b) => {
                        received += 20;
                        q.push(&b)
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => return false,
                }
            }
            q.render(block);
            let mut s = stats.lock().unwrap();
            s.elapsed_ms = start.elapsed().as_millis() as u64;
            s.received_ms = received;
            s.written_ms += 10;
            s.buffer_ms = q.buffered_ms();
            s.underruns = q.underruns;
            s.overruns = q.overruns;
            true
        })? {
            stats.lock().unwrap().starved = device.starved;
        }
    }
    Ok(())
}
#[cfg(not(windows))]
fn output(_: Output, _: mpsc::Receiver<Bytes>, _: Arc<Mutex<Stats>>) -> Result<()> {
    Err("Named devices and virtual microphones require Windows".into())
}
