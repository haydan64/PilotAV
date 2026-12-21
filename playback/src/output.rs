//! Optional video outputs run outside the show and clock threads.
use super::*;
use std::{
    ffi::{CString, c_void},
    io::Write,
    process::{Command, Stdio},
    sync::mpsc,
};
const WIDTH: usize = 1280;
const HEIGHT: usize = 720;
pub struct Sink {
    tx: Option<mpsc::SyncSender<Bytes>>,
    status: Arc<Mutex<String>>,
}
impl Sink {
    pub fn status(&self) -> String {
        self.status.lock().unwrap().clone()
    }
    pub fn new() -> Self {
        let mode = if env::var_os("PILOTAV_SHOW").is_some() {
            setting("VIDEO_OUT", "")
        } else {
            prompt(
                "VIDEO_OUT",
                "Additional video output (camera, omt, srt:IP:port or blank for display only)",
                "",
            )
        };
        let status = Arc::new(Mutex::new(mode.clone()));
        if mode.is_empty() {
            return Self { tx: None, status };
        }
        let (tx, rx) = mpsc::sync_channel::<Bytes>(1);
        let msg = status.clone();
        std::thread::spawn(move || {
            while let Ok(first) = rx.recv() {
                *msg.lock().unwrap() = mode.clone();
                if let Err(e) = run(&mode, first, &rx) {
                    *msg.lock().unwrap() = format!("Error: {e}");
                    break;
                }
            }
        });
        Self {
            tx: Some(tx),
            status,
        }
    }
}
pub async fn frame(State(p): State<Shared>, bytes: Bytes) -> StatusCode {
    if bytes.len() != WIDTH * HEIGHT * 4 {
        return StatusCode::BAD_REQUEST;
    }
    match &p.sink.tx {
        None => StatusCode::NOT_FOUND,
        Some(tx) => match tx.try_send(bytes) {
            Ok(()) => StatusCode::NO_CONTENT,
            Err(mpsc::TrySendError::Full(_)) => StatusCode::TOO_MANY_REQUESTS,
            Err(_) => StatusCode::SERVICE_UNAVAILABLE,
        },
    }
}
fn run(mode: &str, first: Bytes, rx: &mpsc::Receiver<Bytes>) -> Result<()> {
    let frames = std::iter::once(first).chain(std::iter::from_fn(|| {
        rx.recv_timeout(Duration::from_secs(2)).ok()
    }));
    if mode == "omt" {
        return omt(frames);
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
        "1280x720",
        "-r",
        "30",
        "-i",
        "pipe:0",
        "-an",
    ]);
    if let Some(addr) = mode.strip_prefix("srt:") {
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
    } else if mode == "camera" {
        cmd = Command::new(setting("PYTHON", "python"));
        cmd.args(["-u", "-c", include_str!("camera.py")]);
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
fn omt(frames: impl Iterator<Item = Bytes>) -> Result<()> {
    let path = PathBuf::from(env::var("PILOTAV_LIBOMT")?);
    if !path.is_absolute() {
        return Err("Supply the absolute libomt path".into());
    }
    let name = CString::new(setting("OMT_NAME", "PilotAV"))?;
    // SAFETY: Only load an operator-configured local runtime. The sender and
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
        let mut buf = vec![0; WIDTH * HEIGHT * 4];
        for bytes in frames {
            buf.copy_from_slice(&bytes);
            for pixel in buf.chunks_exact_mut(4) {
                pixel.swap(0, 2)
            }
            let mut frame = Frame {
                kind: 2,
                timestamp: -1,
                codec: 0x41524742,
                width: WIDTH as i32,
                height: HEIGHT as i32,
                stride: (WIDTH * 4) as i32,
                numerator: 30,
                denominator: 1,
                aspect: 16. / 9.,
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
