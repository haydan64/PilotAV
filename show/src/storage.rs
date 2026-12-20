use pilotav_lighting::{Result, automation::Show};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

fn error(e: impl ToString) -> String {
    e.to_string()
}
pub fn path(dir: &Path, name: &str) -> Result<PathBuf> {
    if name.is_empty()
        || name.len() > 80
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || " _-".contains(c))
    {
        return Err("Use letters, numbers, spaces, - or _ for show names".into());
    }
    Ok(dir.join(format!("{name}.pilotav")))
}
pub fn snapshot(mut s: Show) -> Show {
    s.base = s.evaluate().0;
    s.manual.clear();
    s.calls.clear();
    for t in &mut s.timelines {
        t.playing = false
    }
    s
}
pub fn write(path: &Path, backup: &Path, show: &Show) -> Result<()> {
    let tmp = path.with_extension("pilotav.tmp");
    let mut z = ZipWriter::new(File::create(&tmp).map_err(error)?);
    z.start_file(
        "show.json",
        SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
    )
    .map_err(error)?;
    let bytes = serde_json::to_vec(&serde_json::json!({"version":1,"show":show})).map_err(error)?;
    if bytes.len() > LIMIT as usize {
        return Err("Show exceeds 64 MiB".into());
    }
    z.write_all(&bytes).map_err(error)?;
    z.finish().map_err(error)?.sync_all().map_err(error)?;
    if path.exists() && read(path).is_ok() {
        fs::create_dir_all(backup).map_err(error)?;
        let prev = backup.join(path.file_name().unwrap());
        let stage = prev.with_extension("bak.tmp");
        fs::copy(path, &stage).map_err(error)?;
        fs::rename(stage, prev).map_err(error)?;
    }
    fs::rename(tmp, path).map_err(error)
}
const LIMIT: u64 = 64 * 1024 * 1024;
fn decode(bytes: &[u8]) -> Result<Show> {
    let mut doc: serde_json::Value = serde_json::from_slice(bytes).map_err(error)?;
    let s: Show = match doc["version"].as_u64() {
        Some(0) => {
            let mut s = Show {
                patch: serde_json::from_value(doc["patch"].take()).map_err(error)?,
                ..Default::default()
            };
            for (&id, f) in &s.patch.fixtures {
                s.base.insert(id, f.home()?);
            }
            s
        }
        Some(1) => serde_json::from_value(doc["show"].take()).map_err(error)?,
        _ => return Err("Unsupported show version".into()),
    };
    s.validate()?;
    Ok(s)
}
pub fn read(path: &Path) -> Result<Show> {
    let mut z = ZipArchive::new(File::open(path).map_err(error)?).map_err(error)?;
    let mut bytes = vec![];
    z.by_name("show.json")
        .map_err(error)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(error)?;
    if bytes.len() > LIMIT as usize {
        return Err("Oversize show".into());
    }
    decode(&bytes)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restore() {
        let dir = std::env::temp_dir().join(format!("pilotav-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let p = path(&dir, "Test").unwrap();
        assert!(path(&dir, "../escape").is_err());
        let mut s =
            decode(br#"{"version":0,"patch":{"fixtures":{},"groups":{},"routes":{}}}"#).unwrap();
        assert!(decode(br#"{"version":2}"#).is_err());
        s.timelines.push(pilotav_lighting::automation::Timeline {
            name: "Act".into(),
            position: 9.,
            playing: true,
            ..Default::default()
        });
        for _ in 0..2 {
            write(&p, &dir.join("history"), &s).unwrap()
        }
        fs::write(&p, "broken").unwrap();
        assert!(read(&p).is_err());
        let t = &read(&dir.join("history/Test.pilotav")).unwrap().timelines[0];
        assert_eq!(t.position, 9.);
        assert!(!t.playing);
    }
}
