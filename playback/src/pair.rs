use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};

#[derive(Serialize, Deserialize)]
pub struct Pair {
    pub host: SocketAddr,
    pub id: String,
    pub key: String,
    pub secret: String,
}
pub struct Local {
    path: PathBuf,
    _lock: File,
}
impl Local {
    pub fn open() -> Result<Self> {
        // Changing a media cache or the working directory cannot change ownership.
        let base = if cfg!(windows) {
            env::var_os("LOCALAPPDATA").map(PathBuf::from)
        } else {
            env::var_os("XDG_STATE_HOME")
                .map(PathBuf::from)
                .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
        };
        let root = base
            .ok_or("Cannot find the local user data folder")?
            .join("PilotAV/Playback");
        fs::create_dir_all(&root)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(root.join("running.lock"))?;
        lock.try_lock().map_err(|_|"Playback is already running for this user. Close it before resetting or starting another instance.")?;
        Ok(Self {
            path: root.join("owner.json"),
            _lock: lock,
        })
    }
    pub fn read(&self) -> Result<Option<Pair>> {
        match fs::read(&self.path) {
            Ok(data) => Ok(Some(serde_json::from_slice(&data).map_err(
                |_| "Cannot read Playback ownership. Repair the file or run --reset.",
            )?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
    pub fn save(&self, p: &Player) -> Result<()> {
        let tmp = self.path.with_extension(random());
        let mut options = fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let f = options.open(&tmp)?;
        serde_json::to_writer(
            &f,
            &Pair {
                host: p.host,
                id: p.id.clone(),
                key: p.key.clone(),
                secret: p.secret.clone(),
            },
        )?;
        f.sync_all()?;
        drop(f);
        fs::rename(tmp, &self.path)?;
        Ok(())
    }
    pub fn reset(&self) -> Result<()> {
        match fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}
pub fn verify(secret: &str, challenge: &str, envelope: Value) -> Result<Value> {
    let payload = envelope["payload"].as_str().ok_or("Missing schedule")?;
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes())?;
    mac.update(challenge.as_bytes());
    mac.update(payload.as_bytes());
    mac.verify_slice(&STANDARD.decode(envelope["tag"].as_str().ok_or("Missing signature")?)?)
        .map_err(|_| "Show Engine ownership check failed")?;
    Ok(serde_json::from_str(payload)?)
}
