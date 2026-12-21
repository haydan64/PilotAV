//! Only the signed schedule from the paired Show may create output processes.
use super::*;
use pilotav_routing::{Config, Output};
use serde::Serialize;
use std::process::{Child, Command, Stdio};

#[derive(Serialize, Clone)]
pub struct Screen {
    pub id: String,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    primary: bool,
}
#[cfg(windows)]
pub fn displays() -> Vec<Screen> {
    use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::*};
    unsafe extern "system" fn add(monitor: HMONITOR, _dc: HDC, _r: *mut RECT, arg: isize) -> i32 {
        // SAFETY: EnumDisplayMonitors invokes the callback synchronously with our Vec.
        unsafe {
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(monitor, &mut info.monitorInfo) != 0 {
                let r = info.monitorInfo.rcMonitor;
                let id = String::from_utf16_lossy(&info.szDevice)
                    .trim_end_matches('\0')
                    .to_string();
                (*(arg as *mut Vec<Screen>)).push(Screen {
                    id,
                    x: r.left,
                    y: r.top,
                    w: r.right - r.left,
                    h: r.bottom - r.top,
                    primary: info.monitorInfo.dwFlags & 1 != 0,
                });
            }
        }
        1
    }
    let mut screens = vec![];
    // SAFETY: the pointer remains valid until enumeration returns.
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(add),
            &mut screens as *mut _ as isize,
        );
    }
    screens.sort_by_key(|s: &Screen| !s.primary);
    screens
}
#[cfg(not(windows))]
pub fn displays() -> Vec<Screen> {
    let mut screens = vec![];
    if let Ok(out) = Command::new("xrandr").arg("--listmonitors").output() {
        for line in String::from_utf8_lossy(&out.stdout).lines().skip(1) {
            let fields = line.split_whitespace().collect::<Vec<_>>();
            if fields.len() != 4 {
                continue;
            }
            let nums = fields[2]
                .replace("x", "+")
                .replace("-", "+-")
                .split('+')
                .filter_map(|n| n.split('/').next()?.parse::<i32>().ok())
                .collect::<Vec<_>>();
            if let [w, h, x, y] = nums.as_slice() {
                screens.push(Screen {
                    id: fields[3].into(),
                    x: *x,
                    y: *y,
                    w: *w,
                    h: *h,
                    primary: fields[1].contains('*'),
                })
            }
        }
    }
    screens.sort_by_key(|s| !s.primary);
    screens
}
fn browser() -> Result<PathBuf> {
    #[cfg(windows)]
    for root in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
        if let Some(root) = env::var_os(root) {
            for suffix in [
                "Google/Chrome/Application/chrome.exe",
                "Microsoft/Edge/Application/msedge.exe",
            ] {
                let path = PathBuf::from(&root).join(suffix);
                if path.is_file() {
                    return Ok(path);
                }
            }
        }
    }
    #[cfg(not(windows))]
    for path in [
        "/usr/bin/google-chrome",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    ] {
        if std::path::Path::new(path).is_file() {
            return Ok(path.into());
        }
    }
    Err("Install Chrome, Edge or Chromium on this computer".into())
}
struct Window(
    Child,
    #[cfg(windows)] Option<std::os::windows::io::OwnedHandle>,
);

impl Window {
    fn spawn(cmd: &mut Command) -> std::io::Result<Self> {
        #[cfg(not(windows))]
        return cmd.spawn().map(Self);
        #[cfg(windows)]
        {
            use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
            use windows_sys::Win32::System::JobObjects::*;
            // Each renderer has its own profile and process tree. Closing this
            // private job releases descendants even if Playback crashes.
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: null arguments create an unnamed, non-inheritable job.
            let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if raw.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            // SAFETY: this is the only owner of the newly created handle.
            let job = unsafe { OwnedHandle::from_raw_handle(raw) };
            // SAFETY: the pointer and size refer to the same live limits object.
            if unsafe {
                SetInformationJobObject(
                    raw,
                    JobObjectExtendedLimitInformation,
                    std::ptr::from_ref(&limits).cast(),
                    std::mem::size_of_val(&limits) as u32,
                )
            } == 0
            {
                return Err(std::io::Error::last_os_error());
            }
            let window = Self(cmd.spawn()?, Some(job));
            // SAFETY: both handles remain owned by window during assignment.
            if unsafe { AssignProcessToJobObject(raw, window.0.as_raw_handle()) } == 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(window)
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        #[cfg(windows)]
        drop(self.1.take());
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
struct Channel {
    window: Option<Window>,
    sink: output::Sink,
    audio: audio::Sink,
    started: Instant,
    error: String,
    report: Option<(Instant, Value)>,
}
pub struct Manager {
    pub url: String,
    pub screens: Vec<Screen>,
    pub audio_devices: Vec<Value>,
    channels: Vec<Channel>,
    current: Option<Config>,
}
impl Manager {
    pub fn new(url: String) -> Self {
        Self {
            url,
            screens: displays(),
            audio_devices: audio::devices(),
            channels: vec![],
            current: None,
        }
    }
    pub fn apply(&mut self, c: Option<Config>, root: &std::path::Path) {
        if self.current == c {
            return;
        }
        self.channels.clear();
        self.current = c;
        if let Some(c) = &self.current {
            for (i, out) in c.outputs.iter().enumerate() {
                let mut error = String::new();
                let window = if out.enabled {
                    match launch(out, &self.screens, root, &self.url, i) {
                        Ok(w) => w,
                        Err(e) => {
                            error = e.to_string();
                            None
                        }
                    }
                } else {
                    None
                };
                self.channels.push(Channel {
                    window,
                    sink: output::Sink::new(out.clone()),
                    audio: audio::Sink::new(out.clone()),
                    started: Instant::now(),
                    error,
                    report: None,
                });
            }
        }
    }
    pub fn telemetry(&mut self) -> Vec<Value> {
        self.channels
            .iter_mut()
            .enumerate()
            .map(|(i, ch)| {
                if let Some(w) = &mut ch.window
                    && w.0.try_wait().ok().flatten().is_some()
                {
                    ch.error = "Renderer closed. Stop and start to reopen.".into();
                }
                let output = &self.current.as_ref().unwrap().outputs[i];
                let mut v = ch
                    .report
                    .as_ref()
                    .filter(|(at, _)| at.elapsed().as_secs() < 3)
                    .map(|(_, v)| v.clone())
                    .unwrap_or_else(|| json!({"running":false}));
                v["name"] = json!(output.name);
                v["audio"] = ch.audio.telemetry();
                let status = ch.sink.status();
                if !ch.error.is_empty() {
                    v["error"] = json!(ch.error)
                } else if let Some(error) = ch.audio.error() {
                    v["error"] = json!(error)
                } else if status.starts_with("Error") {
                    v["error"] = json!(status)
                } else if output.enabled
                    && v["running"] != true
                    && ch.started.elapsed().as_secs() > 8
                {
                    v["error"] = json!("Renderer not responding")
                }
                v
            })
            .collect()
    }
    pub fn report(&mut self, i: usize, report: Value) -> (String, u32) {
        if let Some(ch) = self.channels.get_mut(i) {
            if report.is_object() && report.to_string().len() < 1400 {
                ch.report = Some((Instant::now(), report))
            }
            return (ch.sink.status(), ch.audio.rate());
        }
        (String::new(), 0)
    }
    pub fn audio(&self, i: usize, bytes: Bytes) -> StatusCode {
        self.channels
            .get(i)
            .map_or(StatusCode::NOT_FOUND, |ch| ch.audio.push(bytes))
    }
    pub fn frame(&self, i: usize, bytes: Bytes) -> StatusCode {
        let Some(ch) = self.channels.get(i) else {
            return StatusCode::NOT_FOUND;
        };
        ch.sink.push(bytes)
    }
}
fn launch(
    o: &Output,
    screens: &[Screen],
    root: &std::path::Path,
    url: &str,
    i: usize,
) -> Result<Option<Window>> {
    if env::var_os("PILOTAV_NO_BROWSER").is_some() {
        return Ok(None);
    }
    let mut cmd = Command::new(browser()?);
    let profile = std::path::absolute(root)?.join(format!("renderer-{i}"));
    cmd.arg(format!("--user-data-dir={}", profile.display()))
        .args([
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-timer-throttling",
            "--disable-renderer-backgrounding",
            "--disable-backgrounding-occluded-windows",
            "--autoplay-policy=no-user-gesture-required",
            "--disable-session-crashed-bubble",
            "--force-device-scale-factor=1",
        ]);
    let page = format!("{url}?channel={i}");
    if cfg!(debug_assertions) && env::var_os("PILOTAV_TEST_HEADLESS").is_some() {
        cmd.args(["--headless=new", "--mute-audio"]).arg(page);
    } else if o.display() {
        let screen = if o.destination.is_empty() {
            screens.first()
        } else {
            Some(
                screens
                    .iter()
                    .find(|s| s.id == o.destination)
                    .ok_or("Selected display is disconnected")?,
            )
        };
        let (x, y, w, h) = screen.map_or((0, 0, o.width as i32, o.height as i32), |s| {
            (s.x, s.y, s.w, s.h)
        });
        cmd.arg(format!("--window-position={x},{y}"));
        if o.mode == "fullscreen" {
            cmd.arg("--kiosk")
                .arg(format!("--window-size={w},{h}"))
                .arg(page);
        } else {
            cmd.arg(format!("--window-size={},{}", o.width, o.height))
                .arg(format!("--app={page}"));
        }
    } else {
        cmd.arg("--headless=new");
        if cfg!(windows) || o.audio_route() != "default" {
            cmd.arg("--mute-audio");
        }
        cmd.arg(page);
    }
    cmd.stdout(Stdio::null())
        .stderr(Stdio::null())
        .stdin(Stdio::null());
    Ok(Some(Window::spawn(&mut cmd)?))
}
