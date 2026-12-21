mod output;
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
    id: String,
    name: String,
    output: String,
    ready: Mutex<HashSet<String>>,
    transfer: Mutex<String>,
    report: Mutex<Option<(Instant, Value)>>,
    clock: Mutex<Option<(Instant, Value)>>,
    grace: f64,
    sink: output::Sink,
}
type Shared = Arc<Player>;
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
    async fn request(&self, path: &str, data: Option<Value>) -> Result<Incoming> {
        let stream = TcpStream::connect(self.host).await?;
        stream.set_nodelay(true)?;
        let (mut sender, conn) =
            hyper::client::conn::http1::handshake(hyper_util::rt::TokioIo::new(stream)).await?;
        tokio::spawn(async move {
            let _ = conn.await;
        });
        let req = Request::builder()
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
        if r.status() == StatusCode::UNAUTHORIZED {
            *self.clock.lock().unwrap() = Some((
                Instant::now(),
                json!({"clips":[],"position":0.,"playing":false,"revoked":true}),
            ));
        }
        if !r.status().is_success() {
            return Err(r.status().to_string().into());
        }
        Ok(r.into_body())
    }
    async fn poll(&self) -> Result<()> {
        let report = json!({"id":self.id,"name":self.name,"output":self.output,"version":env!("CARGO_PKG_VERSION"),"transfer":*self.transfer.lock().unwrap(),"renderer":self.report.lock().unwrap().as_ref().filter(|(at,_)|at.elapsed().as_secs()<3).map(|(_,r)|r)});
        let now = Instant::now();
        let body = self.request("/playback/clock", Some(report)).await?;
        let mut v: Value = serde_json::from_slice(
            &http_body_util::Limited::new(body, 2 << 20)
                .collect()
                .await?
                .to_bytes(),
        )?;
        let route = v["output"].as_str().unwrap_or(&self.output).to_owned();
        let clips = v["clips"].as_array_mut().ok_or("Invalid schedule")?;
        clips.retain(|x| x["clip"]["output"] == route);
        *self.clock.lock().unwrap() = Some((now + now.elapsed() / 2, v));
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
            self.request(&format!("/media/{hash}"), None),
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
async fn clock(State(p): State<Shared>, Json(report): Json<Value>) -> Json<Value> {
    if report.to_string().len() < 1500 {
        *p.report.lock().unwrap() = Some((Instant::now(), report));
    }
    let lock = p.clock.lock().unwrap();
    let Some((at, v)) = &*lock else {
        return Json(json!({"offline":true,"output":p.output}));
    };
    let ready = p.ready.lock().unwrap();
    let mut clock = v.clone();
    for x in clock["clips"].as_array_mut().unwrap() {
        x["ready"] = json!(ready.contains(x["clip"]["hash"].as_str().unwrap_or("")))
    }
    Json(
        json!({"clock":clock,"age":at.elapsed().as_secs_f64(),"grace":p.grace,"transfer":*p.transfer.lock().unwrap(),"output":clock["output"].as_str().unwrap_or(&p.output),"sink":p.sink.status()}),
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
fn prompt(name: &str, label: &str, default: &str) -> String {
    if let Ok(s) = env::var(format!("PILOTAV_{name}")) {
        return s;
    }
    println!("{label} [{default}]");
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).unwrap();
    if line.trim().is_empty() {
        default.into()
    } else {
        line.trim().into()
    }
}
#[tokio::main]
async fn main() -> Result<()> {
    let host = prompt("SHOW", "Show Engine IP:port", "127.0.0.1:8731").parse()?;
    let key = prompt("PLAYBACK_KEY", "Individual key from Playback", "");
    if key.len() != 32 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Invalid Playback key".into());
    }
    let output = setting("OUTPUT", "Program");
    let root = PathBuf::from(setting("CACHE", "pilotav-cache"));
    fs::create_dir_all(&root).await?;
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
    let grace = setting("GRACE", "3").parse::<f64>()?;
    if !(0.25..=300.).contains(&grace) {
        return Err("Invalid grace".into());
    }
    let listener = tokio::net::TcpListener::bind((
        "127.0.0.1",
        setting("PLAYBACK_PORT", "8732").parse::<u16>()?,
    ))
    .await?;
    let p = Arc::new(Player {
        host,
        key,
        root,
        id,
        output,
        name: setting(
            "PLAYER_NAME",
            &env::var("COMPUTERNAME")
                .or_else(|_| env::var("HOSTNAME"))
                .unwrap_or_else(|_| "PilotAV Playback".into()),
        ),
        grace,
        ready: Mutex::default(),
        transfer: Mutex::default(),
        report: Mutex::default(),
        clock: Mutex::default(),
        sink: output::Sink::new(),
    });
    tokio::spawn(p.clone().sync());
    let q = p.clone();
    tokio::spawn(async move {
        loop {
            let ok = matches!(
                timeout(Duration::from_millis(800), q.poll()).await,
                Ok(Ok(()))
            );
            sleep(Duration::from_millis(if ok { 45 } else { 350 })).await;
        }
    });
    let path = format!("/{}", random());
    let url = format!("http://{}{path}/", listener.local_addr()?);
    println!("Open Playback on this computer at {url}");
    if env::var_os("PILOTAV_SHOW").is_none() {
        let launcher = if cfg!(windows) {
            "explorer.exe"
        } else if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        let _ = std::process::Command::new(launcher).arg(&url).spawn();
    }
    let app = Router::new()
        .route(
            &format!("{path}/"),
            get(|| async { Html(include_str!("../web/index.html")) }),
        )
        .nest(
            &path,
            Router::new()
                .route("/clock", post(clock))
                .route("/file/{hash}", get(file))
                .route(
                    "/frame",
                    post(output::frame).layer(axum::extract::DefaultBodyLimit::max(10 << 20)),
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
