use super::*;
mod peaks;
use axum::{
    body::Body,
    extract::{Path, Query},
    response::Response,
};
use sha2::{Digest, Sha256};
use std::result::Result;
use tokio::{fs as disk, io::AsyncWriteExt};
use tokio_util::io::ReaderStream;

use base64::{Engine, engine::general_purpose::STANDARD};
use hmac::{Hmac, Mac};
#[derive(Clone, serde::Serialize, Deserialize)]
struct Receiver {
    #[serde(default)]
    config: pilotav_routing::Config,
    #[serde(skip)]
    active: Option<String>,
    id: String,
    secret: String,
    claimed: bool,
    released: bool,
    #[serde(skip)]
    stop: u64,
    #[serde(skip)]
    pending_stop: bool,
    #[serde(skip, default = "token")]
    start_ticket: String,
    handle: String,
    name: String,
    output: String,
    #[serde(skip)]
    last: Option<(Instant, Value)>,
}
pub struct Library {
    root: PathBuf,
    registry: PathBuf,
    devices: Mutex<HashMap<String, Receiver>>,
}
impl Library {
    pub fn new(data: &std::path::Path) -> Self {
        let root = env::var_os("PILOTAV_MEDIA")
            .map(PathBuf::from)
            .unwrap_or_else(|| data.join("media"));
        fs::create_dir_all(&root).expect("Create media folder");
        let registry = data.join("playback-pairs.json");
        let devices = match fs::read(&registry) {
            Ok(bytes) => serde_json::from_slice(&bytes).expect("Invalid playback-pairs.json"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => HashMap::new(),
            Err(e) => panic!("Cannot load playback pairs: {e}"),
        };
        Self {
            root,
            registry,
            devices: Mutex::new(devices),
        }
    }
    fn save(&self, devices: &HashMap<String, Receiver>) -> std::io::Result<()> {
        let saved = devices
            .iter()
            .filter(|(_, r)| r.claimed)
            .collect::<HashMap<_, _>>();
        let tmp = self.registry.with_extension(token());
        let mut options = fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let f = options.open(&tmp)?;
        serde_json::to_writer(&f, &saved)?;
        f.sync_all()?;
        drop(f);
        fs::rename(tmp, &self.registry)
    }
    pub fn output_counts(&self) -> (usize, usize) {
        self.devices
            .lock()
            .unwrap()
            .values()
            .fold((0, 0), |(active, pending), d| {
                (
                    active + usize::from(d.active.is_some()),
                    pending + usize::from(d.pending_stop),
                )
            })
    }
    pub fn stop_outputs(&self) {
        for device in self.devices.lock().unwrap().values_mut() {
            device.pending_stop |= device.active.is_some();
            device.start_ticket = token();
            device.stop += 1;
            device.active = None;
        }
    }
    fn list(&self) -> Value {
        let devices = self.devices.lock().unwrap();
        let mut rows=devices.values().filter(|d|!d.released&&(d.claimed||d.last.as_ref().is_some_and(|(at,_)|at.elapsed().as_secs()<5))).map(|d|{
       let report=d.last.as_ref().map(|(_,r)|r);
       json!({"config":d.config,"active":d.active.is_some(),"pendingStop":d.pending_stop,"startTicket":d.start_ticket,"id":d.id,"claimed":d.claimed,"handle":d.handle,"name":d.name,"output":d.output,"online":d.last.as_ref().is_some_and(|(at,_)|at.elapsed().as_secs()<3),"report":report})
     }).collect::<Vec<_>>();
        rows.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
        json!(rows)
    }
}
fn credential(h: &HeaderMap) -> &str {
    h.get("authorization")
        .and_then(|x| x.to_str().ok())
        .unwrap_or("")
}
fn operator(a: &App, h: &HeaderMap) -> Result<(), (StatusCode, String)> {
    if authorize(a, h)? != "operator" {
        return Err(denied());
    }
    Ok(())
}
fn io(e: std::io::Error) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}
fn hash_ok(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
async fn library(State(a): State<Shared>, h: HeaderMap) -> Api {
    operator(&a, &h)?;
    let programming = a.desk.lock().unwrap().programming();
    let mut files = vec![];
    let mut dir = disk::read_dir(&a.media.root).await.map_err(io)?;
    while let Some(f) = dir.next_entry().await.map_err(io)? {
        let p = f.path();
        if p.extension().is_some_and(|s| s == "json")
            && let Some(hash) = p
                .file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| hash_ok(s))
            && let Ok(bytes) = disk::read(&p).await
            && let Ok(mut info) = serde_json::from_slice::<Value>(&bytes)
            && info["hash"] == hash
            && disk::try_exists(a.media.root.join(hash))
                .await
                .unwrap_or(false)
        {
            info["used"] = json!(
                programming
                    .timelines
                    .iter()
                    .filter(|t| t.media_clips().any(|c| c.hash == hash))
                    .map(|t| &t.name)
                    .collect::<Vec<_>>()
            );
            files.push(info)
        }
    }
    Ok(Json(json!({"files":files,"devices":a.media.list()})))
}
async fn list(State(a): State<Shared>, h: HeaderMap) -> Api {
    operator(&a, &h)?;
    Ok(Json(a.media.list()))
}
async fn enable(State(a): State<Shared>, h: HeaderMap, Json(v): Json<Value>) -> Api {
    operator(&a, &h)?;
    if let Some(ip) = v["invite"].as_str() {
        let ip = ip
            .parse::<std::net::Ipv4Addr>()
            .map_err(|_| bad("Enter the Playback computer’s IPv4 address".into()))?;
        if ip.is_unspecified() || ip.is_multicast() || ip.is_broadcast() {
            return Err(bad("Use a single computer address".into()));
        }
        let bind = a
            .network
            .bind
            .parse::<std::net::SocketAddr>()
            .map_err(|_| bad("Check the Show binding".into()))?;
        let socket = UdpSocket::bind((bind.ip(), 0)).map_err(io)?;
        socket
            .send_to(
                format!("PilotAV/1 invite {}", bind.port()).as_bytes(),
                (ip, 8734),
            )
            .map_err(io)?;
        return Ok(Json(json!({})));
    }
    // Serialize run requests with global release, always desk before devices.
    let guard = (v["run"] == true).then(|| a.desk.lock().unwrap());
    if guard.as_ref().is_some_and(|d| d.sandbox) {
        return Err(bad("Leave rehearsal lock before starting playback".into()));
    }
    let mut devices = a.media.devices.lock().unwrap();
    let mut next = devices.clone();
    let handle = v["handle"]
        .as_str()
        .ok_or_else(|| bad("Select an engine".into()))?;
    let d = next
        .values_mut()
        .find(|r| r.handle == handle && !r.released)
        .ok_or_else(|| bad("Engine no longer available".into()))?;
    if let Some(run) = v["run"].as_bool() {
        if !d.claimed {
            return Err(bad("Claim this receiver first".into()));
        }
        if run {
            if v["startTicket"].as_str() != Some(d.start_ticket.as_str()) {
                return Err((
                    StatusCode::CONFLICT,
                    "Playback changed. Refresh and confirm again".into(),
                ));
            }
            if !d.config.outputs.iter().any(|o| o.enabled) {
                return Err(bad("Enable at least one output in Configure".into()));
            }
            let boot = d
                .last
                .as_ref()
                .filter(|(at, _)| at.elapsed().as_secs() < 3)
                .and_then(|(_, r)| r["boot"].as_str())
                .ok_or_else(|| bad("Receiver offline or requires a Playback update".into()))?;
            d.pending_stop = false;
            d.active = Some(boot.into())
        } else {
            d.pending_stop |= d.active.is_some();
            d.active = None;
            d.stop += 1
        }
        d.start_ticket = token();
        *devices = next;
        return Ok(Json(json!({})));
    }
    if v["remove"] == true && d.claimed {
        // Retain the signed release until an offline receiver can collect it.
        d.active = None;
        d.released = true;
        d.last = None;
    } else {
        if !d.claimed {
            if v["claim"] != true
                || d.last
                    .as_ref()
                    .is_none_or(|(at, _)| at.elapsed().as_secs() >= 5)
            {
                return Err(bad("Playback is no longer offering pairing".into()));
            }
            d.claimed = true;
        }
        let output = v["output"].as_str().unwrap_or("").trim();
        if output.is_empty() || output.len() > 64 {
            return Err(bad("Enter an output name".into()));
        }
        if d.active.is_some() {
            return Err(bad("Stop output before changing settings".into()));
        }
        if let Some(value) = v.get("config") {
            let config = serde_json::from_value::<pilotav_routing::Config>(value.clone())
                .map_err(|_| bad("Invalid output settings".into()))?;
            if !config.valid() {
                return Err(bad("Check output names, destinations and resolution. Use unique names and avoid duplicate destinations.".into()));
            }
            d.config = config;
        }
        if let Some(name) = v["name"].as_str() {
            if name.trim().is_empty() || name.chars().count() > 64 {
                return Err(bad("Enter a computer label".into()));
            }
            d.name = name.trim().into();
        }
        d.output = output.into();
    }
    d.start_ticket = token();
    a.media.save(&next).map_err(io)?;
    *devices = next;
    Ok(Json(json!({})))
}
#[derive(Deserialize)]
struct Upload {
    name: String,
    duration: f64,
}
async fn upload(
    State(a): State<Shared>,
    h: HeaderMap,
    Query(q): Query<Upload>,
    mut body: Body,
) -> Api {
    operator(&a, &h)?;
    if q.name.trim().is_empty() || q.name.len() > 512 || !(0.001..=604800.).contains(&q.duration) {
        return Err(bad("Invalid media metadata".into()));
    }
    let tmp = a.media.root.join(token());
    let result = async {
        let mut file = disk::File::create_new(&tmp).await.map_err(io)?;
        let mut digest = Sha256::new();
        let mut size = 0u64;
        use axum::body::HttpBody;
        while let Some(frame) =
            std::future::poll_fn(|cx| std::pin::Pin::new(&mut body).poll_frame(cx)).await
        {
            if let Ok(data) = frame.map_err(|e| bad(e.to_string()))?.into_data() {
                size += data.len() as u64;
                if size > 32 << 30 {
                    return Err(bad("32 GiB upload limit".into()));
                }
                digest.update(&data);
                file.write_all(&data).await.map_err(io)?;
            }
        }
        if size == 0 {
            return Err(bad("Empty media".into()));
        }
        file.flush().await.map_err(io)?;
        drop(file);
        let hash = format!("{:x}", digest.finalize());
        let dest = a.media.root.join(&hash);
        if !disk::try_exists(&dest).await.map_err(io)? {
            disk::rename(&tmp, &dest).await.map_err(io)?
        }
        let info = json!({"hash":hash,"name":q.name,"size":size,"duration":q.duration});
        disk::write(&tmp, info.to_string()).await.map_err(io)?;
        disk::rename(&tmp, dest.with_extension("json"))
            .await
            .map_err(io)?;
        Ok(Json(info))
    }
    .await;
    let _ = disk::remove_file(tmp).await;
    result
}
async fn download(
    State(a): State<Shared>,
    h: HeaderMap,
    Path(hash): Path<String>,
) -> Result<Response, (StatusCode, String)> {
    let paired = a
        .media
        .devices
        .lock()
        .unwrap()
        .get(credential(&h))
        .is_some_and(|d| {
            d.claimed
                && !d.released
                && d.last.as_ref().is_some_and(|(_, report)| {
                    report["id"].as_str() == h.get("x-player-id").and_then(|v| v.to_str().ok())
                })
        });
    if !paired {
        operator(&a, &h)?
    }
    if !hash_ok(&hash) {
        return Err(bad("Invalid media".into()));
    }
    let file = disk::File::open(a.media.root.join(hash))
        .await
        .map_err(|_| (StatusCode::NOT_FOUND, "Missing media".into()))?;
    let size = file.metadata().await.map_err(io)?.len();
    Ok(Response::builder()
        .header("content-length", size)
        .header("content-type", "application/octet-stream")
        .body(Body::from_stream(ReaderStream::new(file)))
        .unwrap())
}
// Flatten the main timeline and embedded children into output-relative clips.
// Bound expansion even for heavily reused nested timelines.
fn collect(
    show: &Show,
    t: &Timeline,
    origin: f64,
    window: (f64, f64),
    clips: &mut Vec<Value>,
    budget: &mut usize,
) -> Result<(), String> {
    *budget = budget
        .checked_sub(1 + t.media_clips().count())
        .ok_or("Too many playback layers")?;
    let shared = t.media.iter().map(|c| (None, c));
    let direct = t
        .playback
        .iter()
        .flat_map(|tr| tr.clips.iter().map(|c| (Some(&tr.id), c)));
    for (receiver, c) in shared.chain(direct) {
        let start = origin + c.start;
        let lo = start.max(window.0);
        let hi = (start + c.length).min(window.1);
        if lo < hi {
            clips.push(json!({"receiver":receiver,"clip":c,"start":start,"from":lo,"until":hi}))
        }
    }
    for tr in &t.tracks {
        if let Some(name) = tr.target.strip_prefix('@')
            && let Some(child) = show.timelines.iter().find(|x| x.name == name)
        {
            for c in &tr.clips {
                let start = origin + c.start;
                let lo = start.max(window.0);
                let hi = (start + c.length).min(window.1);
                if lo < hi {
                    collect(show, child, start - c.offset, (lo, hi), clips, budget)?
                }
            }
        }
    }
    Ok(())
}
async fn clock(State(a): State<Shared>, h: HeaderMap, Json(report): Json<Value>) -> Api {
    let id = report["id"]
        .as_str()
        .filter(|s| s.len() <= 64)
        .ok_or_else(|| bad("Missing identity".into()))?
        .to_owned();
    if report.to_string().len() > 32768 {
        return Err(bad("Oversized device report".into()));
    }
    let challenge = h
        .get("x-challenge")
        .and_then(|x| x.to_str().ok())
        .filter(|s| s.len() == 36)
        .ok_or_else(denied)?;
    let key = credential(&h);
    if key.len() != 36 || id.is_empty() {
        return Err(denied());
    }
    let (output, secret, stop, released, config, active) = {
        let mut devices = a.media.devices.lock().unwrap();
        if !devices.contains_key(key) {
            let secret = h
                .get("x-offer")
                .and_then(|x| x.to_str().ok())
                .filter(|x| x.len() == 36)
                .ok_or_else(denied)?;
            devices.retain(|_, d| {
                d.claimed
                    || d.last
                        .as_ref()
                        .is_some_and(|(at, _)| at.elapsed().as_secs() < 10)
            });
            if devices.values().filter(|d| !d.released).count() >= 128 {
                return Err(bad("Receiver limit".into()));
            }
            let name = report["name"]
                .as_str()
                .unwrap_or("Playback")
                .chars()
                .take(64)
                .collect();
            devices.insert(
                key.into(),
                Receiver {
                    handle: token(),
                    id: id.clone(),
                    secret: secret.into(),
                    name,
                    output: "Program".into(),
                    last: None,
                    claimed: false,
                    released: false,
                    stop: 0,
                    pending_stop: false,
                    start_ticket: token(),
                    config: Default::default(),
                    active: None,
                },
            );
        }
        let device = devices.get_mut(key).ok_or_else(denied)?;
        if device.id != id {
            return Err(denied());
        }
        if device
            .last
            .as_ref()
            .is_none_or(|(_, last)| last["boot"] != report["boot"])
        {
            device.start_ticket = token();
        }
        if device.active.as_deref() != report["boot"].as_str() {
            device.active = None
        }
        if device.pending_stop
            && report["stopped"].as_u64() == Some(device.stop)
            && report["outputs"].as_array().is_some_and(Vec::is_empty)
        {
            device.pending_stop = false;
        }
        device.last = Some((Instant::now(), report));
        if !device.claimed {
            return Ok(Json(json!({"pending":true})));
        }
        (
            device.output.clone(),
            device.secret.clone(),
            device.stop,
            device.released,
            device.config.clone(),
            device.active.is_some() && !device.released,
        )
    };
    let sample = a.live.sample();
    let sample_age = sample.at.elapsed().as_secs_f64();
    let show = &sample.source;
    let (position, playing) = show
        .main_index()
        .map(|i| {
            let (position, playing, _) = sample.clocks[i];
            (position, playing)
        })
        .unwrap_or((0., false));
    let allowed = sample.allowed;
    let revision = sample.rev;
    let mut clips = vec![];
    let t = show.main_index().map(|i| &show.timelines[i]);
    if !released && let Some(t) = t {
        collect(show, t, 0., (0., f64::MAX), &mut clips, &mut 1024).map_err(bad)?
    }
    // Resolve direct tracks before the named-feed filter used by older players.
    clips.retain_mut(|x| {
        if x["receiver"].is_null() {
            return x["clip"]["output"] == output
                || config
                    .outputs
                    .iter()
                    .any(|o| !o.source.is_empty() && x["clip"]["output"] == o.source);
        }
        if x["receiver"] != id {
            return false;
        }
        x["clip"]["output"] = json!(output);
        true
    });
    // A stop may have overtaken collection of a large nested schedule.
    let active = active
        && a.media
            .devices
            .lock()
            .unwrap()
            .get(key)
            .is_some_and(|device| {
                device.stop == stop && device.active.is_some() && !device.released
            });
    let boundary = t.and_then(|t| t.projection_boundary(position));
    let payload=json!({"boundary":boundary,"sample_age":sample_age,"jump":sample.jump,"config":config,"active":active && allowed,"output":output,"clips":clips,"position":position,"playing":playing,"revision":revision,"stop":stop,"released":released}).to_string();
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(challenge.as_bytes());
    mac.update(payload.as_bytes());
    Ok(Json(
        json!({"payload":payload,"tag":STANDARD.encode(mac.finalize().into_bytes())}),
    ))
}
pub fn routes() -> Router<Shared> {
    Router::new()
        .route("/media", get(library).post(upload))
        .route("/media/{hash}", get(download))
        .route("/media/{hash}/peaks", get(peaks::download))
        .route("/playback/link", get(list).post(enable))
        .route("/playback/clock", post(clock))
}
