//! The packager appends Show, Playback, optional Windows camera and their lengths to this executable.
use std::{
    env, fs,
    io::{self, Read, Seek, SeekFrom, Write},
    path::PathBuf,
};
const TAG: &[u8; 8] = b"PAVSET02";
fn choose(label: &str) -> io::Result<String> {
    print!("{label} ");
    io::stdout().flush()?;
    let mut s = String::new();
    io::stdin().read_line(&mut s)?;
    Ok(s.trim().into())
}
fn main() -> io::Result<()> {
    let mut source = fs::File::open(env::current_exe()?)?;
    let len = source.seek(SeekFrom::End(-32))?;
    let mut footer = [0; 32];
    source.read_exact(&mut footer)?;
    if &footer[24..] != TAG {
        return Err(io::Error::other(
            "Build installer with python tools/package.py",
        ));
    }
    let show = u64::from_le_bytes(footer[..8].try_into().unwrap());
    let playback = u64::from_le_bytes(footer[8..16].try_into().unwrap());
    let camera = u64::from_le_bytes(footer[16..24].try_into().unwrap());
    let start = len
        .checked_sub(camera)
        .ok_or(io::Error::other("Invalid camera payload"))?
        .checked_sub(show)
        .and_then(|n| n.checked_sub(playback))
        .ok_or(io::Error::other("Invalid package"))?;
    println!(
        "PilotAV Setup  ·  {}\n1  PilotAV Engine\n2  PilotAV Playback\n3  Both",
        env!("CARGO_PKG_VERSION")
    );
    let mut args = env::args().skip(1);
    let mode = match args.next() {
        Some(m) => m,
        None => choose("Choose components [1/2/3]")?,
    };
    let selected = match mode.as_str() {
        "1" | "engine" => (true, false),
        "2" | "playback" => (false, true),
        "3" | "both" => (true, true),
        _ => return Err(io::Error::other("Choose engine, playback or both")),
    };
    let interactive = args.len() == 0;
    let dir = if let Some(d) = args.next() {
        PathBuf::from(d)
    } else {
        let base = env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".local")))
            .ok_or(io::Error::other("Choose an installation folder"))?
            .join("PilotAV");
        let d = choose(&format!("Installation folder [{}]", base.display()))?;
        if d.is_empty() { base } else { PathBuf::from(d) }
    };
    fs::create_dir_all(&dir)?;
    for (component, enabled, offset, bytes) in [
        ("pilotav-show", selected.0, start, show),
        ("pilotav-playback", selected.1, start + show, playback),
        (
            "pilotav_camera.dll",
            selected.1 && camera > 0,
            start + show + playback,
            camera,
        ),
    ] {
        if !enabled {
            continue;
        }
        let dest = if component.ends_with(".dll") {
            dir.join(component)
        } else {
            dir.join(format!("{component}{}", env::consts::EXE_SUFFIX))
        };
        let tmp = dir.join(format!("{component}.install-{}", std::process::id()));
        let mut out = fs::File::create_new(&tmp)?;
        source.seek(SeekFrom::Start(offset))?;
        if io::copy(&mut Read::by_ref(&mut source).take(bytes), &mut out)? != bytes {
            return Err(io::Error::other("Incomplete package"));
        }
        out.sync_all()?;
        drop(out);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755))?;
        }
        fs::rename(tmp, &dest)?;
        println!("Installed {}", dest.display());
    }
    for (name, data) in [
        ("LICENSE", include_str!("../../LICENSE")),
        (
            "Waveform-notices.txt",
            include_str!("../../docs/waveform-notices.txt"),
        ),
        ("Playback.md", include_str!("../../docs/playback.md")),
        (
            "Dependencies.md",
            include_str!("../../docs/dependencies.md"),
        ),
    ] {
        fs::write(dir.join(name), data)?;
    }
    if interactive {
        choose("Installation complete. Press Enter to exit.")?;
    }
    Ok(())
}
