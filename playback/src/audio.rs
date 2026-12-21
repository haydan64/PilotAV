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
pub struct Sink {
    tx: Option<mpsc::SyncSender<Bytes>>,
    error: Arc<Mutex<Option<String>>>,
}
impl Sink {
    pub fn new(o: Output) -> Self {
        let mut sink = Self {
            tx: None,
            error: Arc::default(),
        };
        if !o.enabled
            || o.audio_route() == "off"
            || (o.audio_route() == "default" && (o.display() || !cfg!(windows)))
        {
            return sink;
        }
        let (tx, rx) = mpsc::sync_channel(4);
        sink.tx = Some(tx);
        let error = sink.error.clone();
        std::thread::spawn(move || {
            if let Err(e) = output(o, rx) {
                *error.lock().unwrap() = Some(format!("Audio output failed · {e}"))
            }
        });
        sink
    }
    pub fn error(&self) -> Option<String> {
        self.error.lock().unwrap().clone()
    }
    pub fn push(&self, b: Bytes) -> StatusCode {
        if b.len() != 3840 {
            return StatusCode::BAD_REQUEST;
        }
        match &self.tx {
            None => StatusCode::NOT_FOUND,
            Some(tx) => match tx.try_send(b) {
                Ok(()) => StatusCode::NO_CONTENT,
                Err(mpsc::TrySendError::Full(_)) => StatusCode::TOO_MANY_REQUESTS,
                Err(_) => StatusCode::SERVICE_UNAVAILABLE,
            },
        }
    }
}
#[cfg(windows)]
fn output(o: Output, rx: mpsc::Receiver<Bytes>) -> Result<()> {
    if o.audio_route() == "mic" {
        let dll = env::current_exe()?.with_file_name("pilotav_camera.dll");
        let mut mic = pilotav_camera::Publisher::microphone(&dll, &o.name)?;
        for b in rx {
            mic.send(&b)?;
        }
    } else {
        let mut device = pilotav_camera::sound::Speakers::open(o.audio_route())?;
        for b in rx {
            device.send(&b)?;
        }
    }
    Ok(())
}
#[cfg(not(windows))]
fn output(_: Output, _: mpsc::Receiver<Bytes>) -> Result<()> {
    Err("Named devices and virtual microphones require Windows".into())
}
