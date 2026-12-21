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
        t.release(false)
    }
    s
}
const HISTORY: usize = 10;
const HISTORY_BYTES: u64 = 128 * 1024 * 1024;

fn timestamp(path: &Path) -> Result<u64> {
    let modified = fs::metadata(path)
        .map_err(error)?
        .modified()
        .map_err(error)?;
    Ok(modified
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64)
}

pub fn list(dir: &Path) -> Result<Vec<(String, u64)>> {
    if !dir.exists() {
        return Ok(vec![]);
    }
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir).map_err(error)? {
        let entry = entry.map_err(error)?;
        let p = entry.path();
        if !entry.file_type().map_err(error)?.is_file()
            || p.extension().is_none_or(|ext| ext != "pilotav")
        {
            continue;
        }
        if let Some(name) = p.file_stem().and_then(|n| n.to_str())
            && path(dir, name).is_ok()
        {
            entries.push((name.to_owned(), timestamp(&p)?));
        }
    }
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    Ok(entries)
}
fn history_ids(z: &ZipArchive<File>) -> Vec<u64> {
    let mut ids: Vec<u64> = z
        .file_names()
        .filter_map(|n| {
            n.ok()?
                .strip_prefix("history/")?
                .strip_suffix(".json")?
                .parse()
                .ok()
        })
        .collect();
    ids.sort_unstable_by(|a, b| b.cmp(a));
    ids.dedup();
    ids.truncate(HISTORY);
    ids
}
pub fn versions(p: &Path) -> Result<Vec<u64>> {
    let z = ZipArchive::new(File::open(p).map_err(error)?).map_err(error)?;
    Ok(history_ids(&z))
}
fn save_history(p: &Path, z: &mut ZipWriter<File>) -> Result<()> {
    let mut old = ZipArchive::new(File::open(p).map_err(error)?).map_err(error)?;
    let ids = history_ids(&old);
    // Preserve strict ordering even when filesystem timestamps coincide.
    let newest = timestamp(p)?.max(
        ids.first()
            .copied()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or("Invalid version date")?,
    );
    let mut remaining = HISTORY_BYTES;
    let versions = std::iter::once((newest, "show.json".to_owned()))
        .chain(ids.into_iter().map(|id| (id, format!("history/{id}.json"))));
    for (id, key) in versions.take(HISTORY) {
        let entry = old.by_name(&key).map_err(error)?;
        if entry.size() > remaining {
            break;
        }
        let bytes = read_entry(entry)?;
        remaining = remaining
            .checked_sub(bytes.len() as u64)
            .ok_or("History too large")?;
        z.start_file(
            format!("history/{id}.json"),
            SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
        )
        .map_err(error)?;
        z.write_all(&bytes).map_err(error)?;
    }
    Ok(())
}
/// Validate and initialize imported channels before publishing a new archive.
pub fn create_from_patch(
    path: &Path,
    patch: pilotav_lighting::Patch,
    source: Option<&Path>,
) -> Result<()> {
    if path.extension().is_none_or(|s| s != "pilotav") || path.try_exists().map_err(error)? {
        return Err("Choose an unused .pilotav filename".into());
    }
    let mut show = source.map(read).transpose()?.unwrap_or_default();
    if !patch.groups.is_empty() || !patch.group_names.is_empty() || !patch.routes.is_empty() {
        return Err("Import fixtures only".into());
    }
    for (id, f) in patch.fixtures {
        if show.patch.fixtures.contains_key(&id) {
            return Err(format!("Channel {id} already exists"));
        }
        show.base.insert(id, f.home()?);
        show.patch.fixtures.insert(id, f);
    }
    publish(path, &show, source)
}
pub fn publish(path: &Path, show: &Show, source: Option<&Path>) -> Result<()> {
    if path.extension().is_none_or(|s| s != "pilotav") || path.try_exists().map_err(error)? {
        return Err("Choose an unused .pilotav filename".into());
    }
    show.validate()?;
    let staging = path.with_extension(format!("{}.tmp", crate::token()));
    let result = archive(&staging, show, source).and_then(|_| {
        // Atomic no-clobber publication, even if another writer won the race.
        fs::hard_link(&staging, path).map_err(error)
    });
    if staging.exists() {
        fs::remove_file(staging).map_err(error)?
    }
    result
}
pub fn write(path: &Path, backup: &Path, show: &Show, history: bool) -> Result<()> {
    show.validate()?;
    let previous = path.try_exists().map_err(error)?;
    if previous {
        read(path)
            .map_err(|e| format!("Existing show unreadable. Save under a different name. {e}"))?;
    }
    let tmp = path.with_extension("pilotav.tmp");
    archive(&tmp, show, (previous && history).then_some(path))?;
    if previous {
        fs::create_dir_all(backup).map_err(error)?;
        let prev = backup.join(path.file_name().unwrap());
        let stage = prev.with_extension("bak.tmp");
        fs::copy(path, &stage).map_err(error)?;
        File::options()
            .write(true)
            .open(&stage)
            .map_err(error)?
            .sync_all()
            .map_err(error)?;
        fs::rename(stage, prev).map_err(error)?;
    }
    fs::rename(tmp, path).map_err(error)
}
fn archive(tmp: &Path, show: &Show, source: Option<&Path>) -> Result<()> {
    let mut z = ZipWriter::new(File::create(tmp).map_err(error)?);
    z.start_file(
        "show.json",
        SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
    )
    .map_err(error)?;
    let bytes = serde_json::to_vec(&serde_json::json!({"version":2,"show":show})).map_err(error)?;
    if bytes.len() > LIMIT as usize {
        return Err("Show exceeds 64 MiB".into());
    }
    z.write_all(&bytes).map_err(error)?;
    if let Some(path) = source {
        save_history(path, &mut z)?;
    }
    z.finish().map_err(error)?.sync_all().map_err(error)?;

    Ok(())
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
        Some(2) if !doc["show"]["lighting"].is_object() => {
            return Err("Missing lighting settings".into());
        }
        Some(1 | 2) => serde_json::from_value(doc["show"].take()).map_err(error)?,
        _ => return Err("Unsupported show version".into()),
    };
    s.validate()?;
    Ok(s)
}
fn read_entry(entry: impl Read) -> Result<Vec<u8>> {
    let mut bytes = vec![];
    entry
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(error)?;
    if bytes.len() > LIMIT as usize {
        return Err("Oversize show".into());
    }
    Ok(bytes)
}
pub fn read_version(path: &Path, id: Option<u64>) -> Result<Show> {
    let mut z = ZipArchive::new(File::open(path).map_err(error)?).map_err(error)?;
    let name = id.map_or_else(|| "show.json".to_owned(), |i| format!("history/{i}.json"));
    let bytes = read_entry(z.by_name(&name).map_err(error)?)?;
    decode(&bytes)
}
pub fn read(path: &Path) -> Result<Show> {
    read_version(path, None)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restore() {
        let dir = std::env::temp_dir().join(format!("pilotav-test-{}", crate::token()));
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
            write(&p, &dir.join("history"), &s, true).unwrap()
        }
        for i in 1..=12 {
            s.timelines[0].position = i as f64;
            write(&p, &dir.join("history"), &s, true).unwrap();
        }
        let ids = versions(&p).unwrap();
        assert_eq!(ids.len(), 10);
        for (i, id) in ids.into_iter().enumerate() {
            let old = read_version(&p, Some(id)).unwrap();
            assert_eq!(old.timelines[0].position, (11 - i) as f64);
        }
        assert!(read_version(&p, Some(0)).is_err());
        assert_eq!(list(&dir).unwrap()[0].0, "Test");
        fs::write(&p, "broken").unwrap();
        assert!(read(&p).is_err());
        let t = &read(&dir.join("history/Test.pilotav")).unwrap().timelines[0];
        assert_eq!(t.position, 11.);
        assert!(write(&p, &dir.join("history"), &s, true).is_err());
        assert!(write(&p, &dir.join("history"), &s, false).is_err());
        assert_eq!(fs::read(&p).unwrap(), b"broken");
        assert!(!t.playing);
    }
}
