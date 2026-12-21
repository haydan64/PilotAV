use super::*;
use axum::{
    body::Body,
    extract::{Path, Query},
    response::Response,
};
use sha2::{Digest, Sha256};
use std::result::Result;
use tokio::{fs as disk, io::AsyncWriteExt};
use tokio_util::io::ReaderStream;

pub struct Library {
    root: PathBuf,
    devices: Mutex<HashMap<String, (Instant, Value)>>,
    key: Mutex<Option<String>>,
}
impl Library {
    pub fn new(data: &std::path::Path) -> Self {
        let root = env::var_os("PILOTAV_MEDIA")
            .map(PathBuf::from)
            .unwrap_or_else(|| data.join("media"));
        fs::create_dir_all(&root).expect("Create media folder");
        Self {
            root,
            devices: Mutex::default(),
            key: Mutex::default(),
        }
    }
    pub fn disconnect(&self) {
        *self.key.lock().unwrap() = None;
        self.devices.lock().unwrap().clear()
    }
    fn check(&self, h: &HeaderMap) -> Result<(), (StatusCode, String)> {
        let key = self.key.lock().unwrap();
        if key
            .as_ref()
            .is_some_and(|k| h.get("authorization").is_some_and(|v| v == k))
        {
            Ok(())
        } else {
            Err(denied())
        }
    }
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
            let d = a.desk.lock().unwrap();
            info["used"] = json!(
                d.show
                    .timelines
                    .iter()
                    .filter(|t| t.media.iter().any(|c| c.hash == hash))
                    .map(|t| &t.name)
                    .collect::<Vec<_>>()
            );
            files.push(info)
        }
    }
    let devices = a
        .media
        .devices
        .lock()
        .unwrap()
        .values()
        .map(|(at, v)| json!({"online":at.elapsed().as_secs()<3,"report":v}))
        .collect::<Vec<_>>();
    Ok(Json(
        json!({"files":files,"devices":devices,"enabled":a.media.key.lock().unwrap().is_some()}),
    ))
}
async fn enable(State(a): State<Shared>, h: HeaderMap, Json(v): Json<Value>) -> Api {
    operator(&a, &h)?;
    let key = (v["enable"] == true).then(token);
    *a.media.key.lock().unwrap() = key.clone();
    a.media.devices.lock().unwrap().clear();
    Ok(Json(json!({"key":key})))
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
    if a.media.check(&h).is_err() {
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
        .checked_sub(1 + t.media.len())
        .ok_or("Too many playback layers")?;
    for c in &t.media {
        let start = origin + c.start;
        let lo = start.max(window.0);
        let hi = (start + c.length).min(window.1);
        if lo < hi {
            clips.push(json!({"clip":c,"start":start,"from":lo,"until":hi}))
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
    a.media.check(&h)?;
    let id = report["id"]
        .as_str()
        .filter(|s| s.len() <= 64)
        .ok_or_else(|| bad("Missing identity".into()))?
        .to_owned();
    if report.to_string().len() > 4096 {
        return Err(bad("Oversized device report".into()));
    }
    {
        let mut devices = a.media.devices.lock().unwrap();
        devices.retain(|_, (at, _)| at.elapsed().as_secs() < 3600);
        if devices.len() >= 128 && !devices.contains_key(&id) {
            return Err(bad("Device limit".into()));
        }
        devices.insert(id, (Instant::now(), report));
    }
    let d = a.desk.lock().unwrap();
    let mut clips = vec![];
    let t = d.show.main_index().map(|i| &d.show.timelines[i]);
    if let Some(t) = t {
        collect(&d.show, t, 0., (0., f64::MAX), &mut clips, &mut 1024).map_err(bad)?
    }
    Ok(Json(
        json!({"clips":clips,"position":t.map_or(0.,|t|t.position),"playing":t.is_some_and(|t|t.playing),"revision":d.rev}),
    ))
}
pub fn routes() -> Router<Shared> {
    Router::new()
        .route("/media", get(library).post(upload))
        .route("/media/{hash}", get(download))
        .route("/playback/link", post(enable))
        .route("/playback/clock", post(clock))
}
