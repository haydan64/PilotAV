mod audio;
mod cli;
mod managed;
mod output;
mod pair;
#[cfg(any(windows, test))]
mod pcm;
use axum::{
    Json, Router,
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{Html, Response},
    routing::{get, post},
};
use http_body_util::{BodyExt, Full};
use hyper::{
    Request,
    body::{Bytes, Incoming},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicBool, Ordering};
use std::{
    collections::HashSet,
    env,
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    fs,
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
    net::TcpStream,
    time::{sleep, timeout},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
struct Player {
    root: PathBuf,
    host: SocketAddr,
    key: String,
    secret: String,
    local: pair::Local,
    claimed: AtomicBool,
    id: String,
    name: String,
    boot: String,
    ready: Mutex<HashSet<String>>,
    transfer: Mutex<String>,
    manager: Mutex<managed::Manager>,
    clock: Mutex<Option<(Instant, Value)>>,
}
type Shared = Arc<Player>;
// Allow the existing one-second fade, then tear down native sinks even
// when the renderer has stopped polling its local control endpoint.
fn expire_output(v: &mut Value, age: Duration) -> bool {
    if v["active"] != true || age.as_secs_f64() < v["config"]["grace"].as_f64().unwrap_or(3.) + 1. {
        return false;
    }
    v["active"] = json!(false);
    v["expired"] = json!(true);
    true
}
#[test]
fn output_expires_after_grace_and_fade() {
    let mut v = json!({"active":true,"config":{"grace":0.25}});
    assert!(!expire_output(&mut v, Duration::from_millis(1249)));
    assert!(expire_output(&mut v, Duration::from_millis(1250)));
    assert_eq!(v["active"], false);
    assert!(!expire_output(&mut v, Duration::from_secs(10)));
}
fn random() -> String {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).expect("OS random");
    bytes[6] = (bytes[6] & 15) | 64;
    bytes[8] = (bytes[8] & 63) | 128;
    let x = format!("{:032x}", u128::from_be_bytes(bytes));
    format!(
        "{}-{}-{}-{}-{}",
        &x[..8],
        &x[8..12],
        &x[12..16],
        &x[16..20],
        &x[20..]
    )
}
impl Player {
    async fn request(&self, path: &str, data: Option<Value>, challenge: &str) -> Result<Incoming> {
        let stream = TcpStream::connect(self.host).await?;
        stream.set_nodelay(true)?;
        let (mut sender, conn) =
            hyper::client::conn::http1::handshake(hyper_util::rt::TokioIo::new(stream)).await?;
        tokio::spawn(async move {
            let _ = conn.await;
        });
        let mut builder = Request::builder().header("x-challenge", challenge);
        if !self.claimed.load(Ordering::Acquire) && path == "/playback/clock" {
            builder = builder.header("x-offer", &self.secret)
        }
        let req = builder
            .uri(path)
            .method(if data.is_some() { "POST" } else { "GET" })
            .header("host", self.host.to_string())
            .header("authorization", &self.key)
            .header("x-player-id", &self.id)
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from(
                data.map(|x| x.to_string()).unwrap_or_default(),
            )))?;
        let r = sender.send_request(req).await?;
        if !r.status().is_success() {
            return Err(r.status().to_string().into());
        }
        Ok(r.into_body())
    }
    async fn poll(&self) -> Result<()> {
        let stopped = self.clock.lock().unwrap().as_ref().and_then(|(_, v)| {
            if v["active"] == false {
                v["stop"].as_u64()
            } else {
                None
            }
        });
        let report = {
            let mut manager = self.manager.lock().unwrap();
            let outputs = manager.telemetry();
            let renderer = outputs
                .iter()
                .find(|o| o["running"] == true)
                .or(outputs.first());
            json!({"stopped":stopped,"id":self.id,"name":self.name,"boot":self.boot,"screens":manager.screens,"audio_devices":manager.audio_devices,"native_audio":cfg!(windows),"version":env!("CARGO_PKG_VERSION"),"transfer":*self.transfer.lock().unwrap(),"renderer":renderer,"outputs":outputs})
        };
        let now = Instant::now();
        let challenge = random();
        let body = self
            .request("/playback/clock", Some(report), &challenge)
            .await?;
        let envelope: Value = serde_json::from_slice(
            &http_body_util::Limited::new(body, 2 << 20)
                .collect()
                .await?
                .to_bytes(),
        )?;
        if envelope["pending"] == true && !self.claimed.load(Ordering::Acquire) {
            return Ok(());
        }
        let v = pair::verify(&self.secret, &challenge, envelope)?;
        // Project the worker sample from the midpoint of this exchange.
        // An old show server omits sample_age and retains midpoint behavior.
        let midpoint = now + now.elapsed() / 2;
        if v["released"] == true {
            self.manager.lock().unwrap().apply(None, &self.root);
            self.local.reset()?;
            *self.clock.lock().unwrap() = Some((
                Instant::now(),
                json!({"revoked":true,"clips":[],"playing":false,"position":0}),
            ));
            return Ok(());
        }
        if !self.claimed.load(Ordering::Acquire) {
            self.local.save(self)?;
            self.claimed.store(true, Ordering::Release);
            println!("  Claimed by {}. Output: {}", self.host, v["output"]);
        }
        let cfg: pilotav_routing::Config = serde_json::from_value(v["config"].clone())?;
        if !cfg.valid() || !v["clips"].is_array() {
            return Err("Invalid configuration from Show Engine".into());
        }
        let enabled = v["active"] == true;
        let age = v["sample_age"].as_f64().unwrap_or_default();
        if enabled && !(0.0..=1.).contains(&age) {
            return Err("Stale show clock".into());
        }
        let sampled = midpoint
            .checked_sub(Duration::from_secs_f64(age.clamp(0., 1.)))
            .unwrap_or(midpoint);
        let mut manager = self.manager.lock().unwrap();
        manager.apply(enabled.then_some(cfg), &self.root);
        *self.clock.lock().unwrap() = Some((sampled, v));
        Ok(())
    }
    async fn cache(&self, hash: &str) -> Result<()> {
        let dest = self.root.join(hash);
        let mut buf = vec![0; 262144];
        if let Ok(mut f) = fs::File::open(&dest).await {
            let mut digest = Sha256::new();
            loop {
                let n = f.read(&mut buf).await?;
                if n == 0 {
                    break;
                }
                digest.update(&buf[..n]);
            }
            if format!("{:x}", digest.finalize()) == hash {
                return Ok(());
            }
        }
        let tmp = self.root.join(format!("{}.part", self.id));
        let mut f = fs::File::create(&tmp).await?;
        let mut body = timeout(
            Duration::from_secs(8),
            self.request(&format!("/media/{hash}"), None, ""),
        )
        .await??;
        let mut digest = Sha256::new();
        let mut size = 0u64;
        while let Some(frame) = timeout(Duration::from_secs(10), body.frame()).await? {
            if let Ok(data) = frame?.into_data() {
                size += data.len() as u64;
                if size > 32 << 30 {
                    return Err("Media too large".into());
                }
                f.write_all(&data).await?;
                digest.update(&data);
                *self.transfer.lock().unwrap() = format!("Downloading {} MiB", size >> 20);
            }
        }
        if format!("{:x}", digest.finalize()) != hash {
            return Err("Media integrity failure".into());
        }
        f.flush().await?;
        drop(f);
        fs::rename(tmp, dest).await?;
        Ok(())
    }
    async fn sync(self: Arc<Self>) {
        loop {
            let pending = {
                let clock = self.clock.lock().unwrap();
                let ready = self.ready.lock().unwrap();
                let mut pending = vec![];
                if let Some((at, v)) = &*clock
                    && at.elapsed().as_secs() < 3
                {
                    for x in v["clips"].as_array().unwrap() {
                        if let Some(s) = x["clip"]["hash"].as_str()
                            && s.len() == 64
                            && s.bytes().all(|b| b.is_ascii_hexdigit())
                            && !ready.contains(s)
                            && !pending.iter().any(|p| p == s)
                        {
                            pending.push(s.to_string())
                        }
                    }
                }
                pending
            };
            let mut retry = false;
            for hash in pending {
                match self.cache(&hash).await {
                    Ok(()) => {
                        self.ready.lock().unwrap().insert(hash);
                    }
                    Err(e) => {
                        retry = true;
                        *self.transfer.lock().unwrap() = format!("Cache error: {e}");
                    }
                }
            }
            if !retry {
                *self.transfer.lock().unwrap() = "Ready".into()
            }
            sleep(Duration::from_millis(if retry { 3000 } else { 200 })).await;
        }
    }
}
#[derive(serde::Deserialize)]
struct Channel {
    #[serde(default)]
    channel: usize,
}
async fn pcm(
    State(p): State<Shared>,
    axum::extract::Query(q): axum::extract::Query<Channel>,
    upgrade: axum::extract::WebSocketUpgrade,
) -> Response {
    use axum::extract::ws::Message;
    // Audio stays on its own persistent loopback socket under the random
    // renderer path. Bound messages before allocating an entire payload.
    upgrade
        .max_frame_size(7680)
        .max_message_size(7680)
        .on_upgrade(move |mut socket| async move {
            while let Some(Ok(msg)) = socket.recv().await {
                match msg {
                    Message::Binary(b) => {
                        let status = p.manager.lock().unwrap().audio(q.channel, b);
                        if !matches!(
                            status,
                            StatusCode::NO_CONTENT | StatusCode::TOO_MANY_REQUESTS
                        ) {
                            break;
                        }
                    }
                    Message::Ping(_) | Message::Pong(_) => (),
                    _ => break,
                }
            }
        })
}
async fn frame(
    State(p): State<Shared>,
    axum::extract::Query(q): axum::extract::Query<Channel>,
    bytes: Bytes,
) -> StatusCode {
    p.manager.lock().unwrap().frame(q.channel, bytes)
}
async fn clock(
    State(p): State<Shared>,
    axum::extract::Query(q): axum::extract::Query<Channel>,
    Json(report): Json<Value>,
) -> Json<Value> {
    let (status, rate) = p.manager.lock().unwrap().report(q.channel, report);
    let lock = p.clock.lock().unwrap();
    let Some((at, v)) = &*lock else {
        return Json(
            json!({"offline":true,"host":p.host,"claimed":p.claimed.load(Ordering::Acquire)}),
        );
    };
    let ready = p.ready.lock().unwrap();
    let mut clock = v.clone();
    let out = &v["config"]["outputs"][q.channel];
    let source = out["source"].as_str().unwrap_or("");
    let active = v["active"] == true && out["enabled"] == true;
    if let Some(clips) = clock["clips"].as_array_mut() {
        clips.retain_mut(|x| {
            x["ready"] = json!(ready.contains(x["clip"]["hash"].as_str().unwrap_or("")));
            if source.is_empty() {
                !x["receiver"].is_null() || x["clip"]["output"] == v["output"]
            } else {
                x["receiver"].is_null() && x["clip"]["output"] == source
            }
        });
    }
    Json(
        json!({"clock":clock,"channel":out,"audio_rate":rate,"native_audio":cfg!(windows),"active":active,"age":at.elapsed().as_secs_f64(),"grace":v["config"]["grace"].as_f64().unwrap_or(3.),"sink":status}),
    )
}
fn range(header: Option<&str>, size: u64) -> Option<(u64, u64)> {
    if size == 0 {
        return None;
    }
    let Some(s) = header else {
        return Some((0, size - 1));
    };
    let (a, b) = s.strip_prefix("bytes=")?.split_once('-')?;
    if a.is_empty() {
        let suffix = b.parse::<u64>().ok()?;
        return (suffix > 0).then(|| (size.saturating_sub(suffix), size - 1));
    }
    let start = a.parse::<u64>().ok()?;
    let end = if b.is_empty() {
        size - 1
    } else {
        b.parse::<u64>().ok()?.min(size - 1)
    };
    (start <= end).then_some((start, end))
}
async fn file(
    State(p): State<Shared>,
    Path(hash): Path<String>,
    h: HeaderMap,
) -> std::result::Result<Response, StatusCode> {
    if !p.ready.lock().unwrap().contains(&hash) {
        return Err(StatusCode::NOT_FOUND);
    }
    let mut file = fs::File::open(p.root.join(hash))
        .await
        .map_err(|_| StatusCode::NOT_FOUND)?;
    let size = file
        .metadata()
        .await
        .map_err(|_| StatusCode::NOT_FOUND)?
        .len();
    let req = h.get("range").and_then(|x| x.to_str().ok());
    let (lo, hi) = range(req, size).ok_or(StatusCode::RANGE_NOT_SATISFIABLE)?;
    file.seek(std::io::SeekFrom::Start(lo))
        .await
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    let len = hi - lo + 1;
    let mut r = Response::builder()
        .header("accept-ranges", "bytes")
        .header("content-length", len)
        .header("content-type", "application/octet-stream")
        .header("content-security-policy", "default-src 'none'; sandbox");
    if req.is_some() {
        r = r
            .status(206)
            .header("content-range", format!("bytes {lo}-{hi}/{size}"))
    }
    Ok(r.body(Body::from_stream(tokio_util::io::ReaderStream::new(
        file.take(len),
    )))
    .unwrap())
}
fn setting(name: &str, default: &str) -> String {
    env::var(format!("PILOTAV_{name}")).unwrap_or_else(|_| default.into())
}
#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        cli::finish(&e.to_string());
        std::process::exit(1)
    }
}
async fn run() -> Result<()> {
    let local = pair::Local::open()?;
    if matches!(env::args().nth(1).as_deref(), Some("--reset" | "reset")) {
        local.reset()?;
        println!("Playback ownership cleared. Restart Playback to offer it to a Show Engine.");
        return Ok(());
    }
    let owner = local.read()?;
    let claimed = owner.is_some();
    if cli::interactive() {
        println!(
            "\n  PilotAV  /  Playback   v{}\n  Configure and start outputs from Show Engine > Playback.",
            env!("CARGO_PKG_VERSION")
        );
    }

    let root = PathBuf::from(setting("CACHE", "pilotav-cache"));
    fs::create_dir_all(&root)
        .await
        .map_err(|e| format!("Cannot create media cache at {}. {e}", root.display()))?;
    let pair = if let Some(pair) = owner {
        if let Ok(s) = env::var("PILOTAV_SHOW")
            && cli::address(&s) != Some(pair.host)
        {
            return Err(format!(
                "Owned by {}. Remove it in Playback there or run pilotav-playback --reset locally.",
                pair.host
            )
            .into());
        }
        println!("  Reconnecting to the owning Show Engine at {}", pair.host);
        pair
    } else {
        let host = cli::host().await?;
        let identity = root.join("identity");
        let id = match fs::read_to_string(&identity).await {
            Ok(id) => id,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let id = random();
                fs::write(identity, &id).await?;
                id
            }
            Err(e) => return Err(e.into()),
        };
        pair::Pair {
            host,
            id,
            key: random(),
            secret: random(),
        }
    };
    let port = setting("PLAYBACK_PORT", "8732")
        .parse::<u16>()
        .map_err(|_| "Check PILOTAV_PLAYBACK_PORT")?;
    let listener=match tokio::net::TcpListener::bind(("127.0.0.1",port)).await{
     Ok(l)=>l,
     Err(e) if e.kind()==std::io::ErrorKind::AddrInUse=>return Err(format!("Port {port} is in use. Check for an existing Playback window or choose another PILOTAV_PLAYBACK_PORT.").into()),
     Err(e)=>return Err(e.into())
    };
    let path = format!("/{}", random());
    let url = format!("http://{}{path}/", listener.local_addr()?);
    let player = Player {
        host: pair.host,
        key: pair.key,
        secret: pair.secret,
        id: pair.id,
        local,
        claimed: AtomicBool::new(claimed),
        root,
        boot: random(),
        name: setting(
            "PLAYER_NAME",
            &env::var("COMPUTERNAME")
                .or_else(|_| env::var("HOSTNAME"))
                .unwrap_or_else(|_| "PilotAV Playback".into()),
        ),
        ready: Mutex::default(),
        transfer: Mutex::default(),
        manager: Mutex::new(managed::Manager::new(url.clone())),
        clock: Mutex::default(),
    };
    if !claimed {
        println!(
            "  Waiting for claim. Open http://{}/#Playback and click Claim beside {}.",
            player.host, player.name
        )
    }
    let p = Arc::new(player);
    println!("  Local renderer {url}");
    tokio::spawn(p.clone().sync());
    let screens = p.clone();
    tokio::spawn(async move {
        loop {
            sleep(Duration::from_secs(8)).await;
            if let Ok((list, devices)) =
                tokio::task::spawn_blocking(|| (managed::displays(), audio::devices())).await
            {
                let mut manager = screens.manager.lock().unwrap();
                manager.screens = list;
                manager.audio_devices = devices;
            }
        }
    });
    let watchdog = p.clone();
    tokio::spawn(async move {
        loop {
            sleep(Duration::from_millis(100)).await;
            let mut manager = watchdog.manager.lock().unwrap();
            let mut clock = watchdog.clock.lock().unwrap();
            if let Some((at, v)) = clock.as_mut()
                && expire_output(v, at.elapsed())
            {
                manager.apply(None, &watchdog.root);
            }
        }
    });
    let q = p.clone();
    tokio::spawn(async move {
        let mut last = None;
        loop {
            let ok = matches!(
                timeout(Duration::from_millis(800), q.poll()).await,
                Ok(Ok(()))
            );
            if q.clock
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|(_, v)| v["revoked"] == true)
            {
                println!(
                    "  Released by Show Engine. Close and restart Playback to join another show."
                );
                break;
            }
            if cli::interactive() && last != Some(ok) {
                println!(
                    "  {}",
                    if ok {
                        "Show Engine online."
                    } else {
                        "Show Engine unavailable or ownership not verified. Retrying..."
                    }
                );
            }
            last = Some(ok);
            sleep(Duration::from_millis(
                if ok && q.claimed.load(Ordering::Acquire) {
                    45
                } else {
                    600
                },
            ))
            .await;
        }
    });
    let app = Router::new()
        .route(
            &format!("{path}/"),
            get(|| async { Html(include_str!("../web/index.html")) }),
        )
        .nest(
            &path,
            Router::new()
                .route("/clock", post(clock))
                .route("/pcm", get(pcm))
                .route("/file/{hash}", get(file))
                .route(
                    "/frame",
                    post(frame).layer(axum::extract::DefaultBodyLimit::max(10 << 20)),
                ),
        )
        .with_state(p);
    axum::serve(listener, app).await?;
    Ok(())
}
#[test]
fn decoder_ranges() {
    assert_eq!(range(Some("bytes=20-"), 100), Some((20, 99)));
    assert_eq!(range(Some("bytes=-5"), 100), Some((95, 99)));
    assert_eq!(range(Some("bytes=101-"), 100), None);
}
