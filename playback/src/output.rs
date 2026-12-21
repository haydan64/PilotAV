//! Optional video outputs run outside the show and clock threads.
use super::*;
use pilotav_routing::Output;
use std::{
    ffi::{CString, c_void},
    io::Write,
    process::{Command, Stdio},
    sync::mpsc,
};
pub struct Sink {
    size: usize,
    tx: Option<mpsc::SyncSender<Bytes>>,
    status: Arc<Mutex<String>>,
}
impl Sink {
    pub fn status(&self) -> String {
        self.status.lock().unwrap().clone()
    }
    pub fn new(out: Output) -> Self {
        let size = out.bytes();
        let mode = if !out.enabled || out.display() || out.mode == "none" {
            String::new()
        } else {
            out.mode.clone()
        };
        let status = Arc::new(Mutex::new(mode.clone()));
        if mode.is_empty() {
            return Self {
                size,
                tx: None,
                status,
            };
        }
        let (tx, rx) = mpsc::sync_channel::<Bytes>(1);
        let msg = status.clone();
        std::thread::spawn(move || {
            #[cfg(windows)]
            if mode == "camera" {
                if let Err(e) = camera(&out, rx) {
                    *msg.lock().unwrap() = format!("Error: {e}");
                }
                return;
            }
            while let Ok(first) = rx.recv() {
                *msg.lock().unwrap() = mode.clone();
                if let Err(e) = run(&out, first, &rx) {
                    *msg.lock().unwrap() = format!("Error: {e}");
                    break;
                }
            }
        });
        Self {
            size,
            tx: Some(tx),
            status,
        }
    }
}
impl Sink {
    pub fn push(&self, bytes: Bytes) -> StatusCode {
        if bytes.len() != self.size {
            return StatusCode::BAD_REQUEST;
        }
        match &self.tx {
            None => StatusCode::NOT_FOUND,
            Some(tx) => match tx.try_send(bytes) {
                Ok(()) => StatusCode::NO_CONTENT,
                Err(mpsc::TrySendError::Full(_)) => StatusCode::TOO_MANY_REQUESTS,
                Err(_) => StatusCode::SERVICE_UNAVAILABLE,
            },
        }
    }
}
#[cfg(windows)]
fn camera(out: &Output, rx: mpsc::Receiver<Bytes>) -> Result<()> {
    let dll = env::current_exe()?.with_file_name("pilotav_camera.dll");
    let mut camera =
        pilotav_camera::Publisher::start(&dll, &out.name, out.width, out.height, out.fps)?;
    for frame in rx {
        camera.send(&frame)?;
    }
    Ok(())
}
fn run(out: &Output, first: Bytes, rx: &mpsc::Receiver<Bytes>) -> Result<()> {
    let frames = std::iter::once(first).chain(std::iter::from_fn(|| {
        rx.recv_timeout(Duration::from_secs(2)).ok()
    }));
    if out.mode == "omt" {
        return omt(out, frames);
    }
    let mut cmd = Command::new(setting("FFMPEG", "ffmpeg"));
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgba",
        "-s",
        &format!("{}x{}", out.width, out.height),
        "-r",
        &out.fps.to_string(),
        "-i",
        "pipe:0",
        "-an",
    ]);
    if out.mode == "srt" {
        let addr = &out.destination;
        let dest = addr.parse::<SocketAddr>()?;
        cmd.args([
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-tune",
            "zerolatency",
            "-g",
            "30",
            "-f",
            "mpegts",
            &format!("srt://{dest}?mode=caller&pkt_size=1316"),
        ]);
    } else if out.mode == "camera" {
        #[cfg(windows)]
        return Err("Use native camera worker".into());
        #[cfg(target_os = "linux")]
        {
            let device = setting("CAMERA_DEVICE", "");
            if !device
                .strip_prefix("/dev/video")
                .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            {
                return Err(
                    "Set PILOTAV_CAMERA_DEVICE to a dedicated /dev/videoN loopback device".into(),
                );
            }
            cmd.args(["-pix_fmt", "yuyv422", "-f", "v4l2", &device]);
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            // Operator-supplied native bridge accepts width, height, fps and raw RGBA on stdin.
            let bridge = setting("CAMERA_BRIDGE", "");
            if bridge.is_empty() {
                return Err("Configure PILOTAV_CAMERA_BRIDGE for virtual camera output".into());
            }
            cmd = Command::new(bridge);
            cmd.args([
                out.width.to_string(),
                out.height.to_string(),
                out.fps.to_string(),
            ]);
        }
    } else {
        return Err("Choose camera, omt or srt:IP:port".into());
    }
    let mut child = cmd.stdin(Stdio::piped()).spawn()?;
    let mut stdin = child.stdin.take().unwrap();
    let result = frames.into_iter().try_for_each(|f| stdin.write_all(&f));
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    result?;
    Ok(())
}
// Public libomt.h OMTMediaFrame ABI. Keep the native handle on one worker.
#[repr(C)]
#[derive(Default)]
struct Frame {
    kind: i32,
    timestamp: i64,
    codec: i32,
    width: i32,
    height: i32,
    stride: i32,
    flags: i32,
    numerator: i32,
    denominator: i32,
    aspect: f32,
    colorspace: i32,
    sample_rate: i32,
    channels: i32,
    samples: i32,
    data: *mut u8,
    len: i32,
    compressed: *mut u8,
    compressed_len: i32,
    metadata: *mut u8,
    metadata_len: i32,
}
fn omt(out: &Output, frames: impl Iterator<Item = Bytes>) -> Result<()> {
    let path = if let Some(path) = env::var_os("PILOTAV_LIBOMT") {
        PathBuf::from(path)
    } else {
        env::current_exe()?.with_file_name(libloading::library_filename("omt"))
    };
    if !path.is_file() {
        return Err("Install libomt and libvmx beside PilotAV Playback".into());
    }
    if !path.is_absolute() {
        return Err("Supply the absolute libomt path".into());
    }
    let name = CString::new(out.destination.as_bytes())?;
    // SAFETY: Only load the locally installed runtime. The sender and
    // each contiguous BGRA buffer outlive the synchronous calls using them.
    unsafe {
        let lib = libloading::Library::new(path)?;
        let create = lib.get::<unsafe extern "C" fn(*const std::ffi::c_char, i32) -> *mut c_void>(
            b"omt_send_create",
        )?;
        let send = lib.get::<unsafe extern "C" fn(*mut c_void, *mut Frame) -> i32>(b"omt_send")?;
        let destroy = lib.get::<unsafe extern "C" fn(*mut c_void)>(b"omt_send_destroy")?;
        let handle = create(name.as_ptr(), 0);
        if handle.is_null() {
            return Err("OMT sender unavailable".into());
        }
        let mut buf = vec![0; out.bytes()];
        for bytes in frames {
            buf.copy_from_slice(&bytes);
            for pixel in buf.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2)
            }
            let mut frame = Frame {
                kind: 2,
                timestamp: -1,
                codec: 0x41524742,
                width: out.width as i32,
                height: out.height as i32,
                stride: (out.width * 4) as i32,
                numerator: out.fps as i32,
                denominator: 1,
                aspect: out.width as f32 / out.height as f32,
                colorspace: 709,
                data: buf.as_mut_ptr(),
                len: buf.len() as i32,
                ..Default::default()
            };
            send(handle, &mut frame);
        }
        destroy(handle);
    }
    Ok(())
}
