//! Bounded, in-process import. No resource is extracted to a filesystem.
use super::*;
use definition::{Definition, Mode, NamedRange, Parameter};
use roxmltree::{Document, Node, ParsingOptions};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Cursor, Read},
};
const MAX: usize = 32 * 1024 * 1024;
const XML: usize = 4 * 1024 * 1024;
const PROFILE: usize = 512 * 1024;
static SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn name(n: Node, field: &str) -> Result<String> {
    let s = n.attribute(field).unwrap_or("").trim();
    if s.is_empty() || s.chars().count() > 80 || s.chars().any(char::is_control) {
        return Err(format!(
            "Missing or invalid {field} on {}",
            n.tag_name().name()
        ));
    }
    Ok(s.into())
}
fn one<'a, 'b>(n: Node<'a, 'b>, tag: &str) -> Result<Node<'a, 'b>> {
    let mut it = n.children().filter(|c| c.has_tag_name(tag));
    match (it.next(), it.next()) {
        (Some(x), None) => Ok(x),
        _ => Err(format!("Expected one {tag} on {}", n.tag_name().name())),
    }
}
fn level(s: &str, wide: bool) -> Result<u16> {
    let (v, w) = s.split_once('/').ok_or("Invalid DMX value")?;
    let v = v.parse::<u16>().map_err(error)?;
    match (w, wide) {
        ("1" | "1s", _) if v > 255 => Err("Level exceeds one byte".into()),
        ("1", true) => Ok(v * 257),
        ("1s", true) => Ok(v << 8),
        ("1" | "1s", false) | ("2" | "2s", true) => Ok(v),
        ("2" | "2s", false) if v % 257 == 0 => Ok(v / 257),
        _ => Err(format!("Unsupported resolution {s}")),
    }
}
fn physical(n: Node) -> Result<Option<[f64; 2]>> {
    let pair = match (n.attribute("PhysicalFrom"), n.attribute("PhysicalTo")) {
        (None, None) => return Ok(None),
        (a, b) => [
            a.unwrap_or("0").parse::<f64>().map_err(error)?,
            b.unwrap_or("1").parse::<f64>().map_err(error)?,
        ],
    };
    if pair.iter().any(|v| !v.is_finite()) {
        return Err("Invalid physical range".into());
    }
    Ok(Some(pair))
}
fn attr(s: &str) -> Result<&'static str> {
    Ok(match s {
        "Shutter1" => "shutter",
        "Dimmer" => "intensity",
        "Pan" => "pan",
        "Tilt" => "tilt",
        "Zoom" => "zoom",
        "Focus" | "Focus1" => "focus",
        "Iris" => "iris",
        "ColorAdd_R" | "ColorRGB_Red" => "red",
        "ColorAdd_G" | "ColorRGB_Green" => "green",
        "ColorAdd_B" | "ColorRGB_Blue" => "blue",
        "ColorAdd_W" => "white",
        "ColorAdd_RY" | "ColorAdd_A" => "amber",
        "ColorAdd_UV" => "uv",
        "ColorAdd_C" => "cyan",
        "ColorAdd_M" => "magenta",
        "ColorAdd_Y" => "yellow",
        "ColorAdd_GY" => "lime",
        "ColorAdd_GC" => "mint",
        "ColorAdd_BC" => "lightblue",
        "ColorAdd_RM" => "pink",
        "ColorAdd_WW" => "warmwhite",
        "ColorAdd_CW" => "coolwhite",
        _ => return Err(format!("Unsupported attribute {s}")),
    })
}
fn slot(s: &str) -> Result<u16> {
    s.trim()
        .parse::<u16>()
        .ok()
        .filter(|v| (1..=512).contains(v))
        .ok_or_else(|| format!("Invalid DMX address {s}"))
}
fn channel(ch: Node) -> Result<Parameter> {
    let logical = one(ch, "LogicalChannel")?;
    let attribute = name(logical, "Attribute")?;
    let funcs: Vec<_> = logical
        .children()
        .filter(|n| n.has_tag_name("ChannelFunction"))
        .collect();
    let func = *funcs.first().ok_or("Missing channel function")?;
    if funcs.len() > 1 && attribute != "Shutter1" {
        return Err(format!("Unsupported switching {attribute}"));
    }
    if func.attribute("Attribute").is_some_and(|a| a != attribute)
        || ["ModeMaster", "Wheel", "DMXProfile", "Profile"]
            .iter()
            .any(|k| func.attribute(*k).is_some_and(|v| !v.is_empty()))
    {
        return Err(format!("Conditional or profiled channel {attribute}"));
    }
    let param = attr(&attribute)?;
    let mut offsets = ch.attribute("Offset").ok_or("Virtual channel")?.split(',');
    let coarse = slot(offsets.next().unwrap_or(""))?;
    let fine = offsets.next().map(slot).transpose()?;
    if offsets.next().is_some() {
        return Err("Only 8-bit and 16-bit controls are supported".into());
    }
    let wide = fine.is_some();
    let max = if wide { 65535 } else { 255 };
    if level(func.attribute("DMXFrom").unwrap_or("0/1"), wide)? != 0 {
        return Err("Channel function must begin at zero".into());
    }
    let mut initial = func
        .attribute("Default")
        .or_else(|| ch.attribute("Default"))
        .map(|v| level(v, wide).map(|x| f64::from(x) * 100. / f64::from(max)))
        .transpose()?;
    let mut ranges: Vec<NamedRange> = Vec::new();
    let mut initial_matches = 0;
    for (i, f) in funcs.iter().enumerate() {
        if i > 0
            && (!matches!(
                f.attribute("Attribute"),
                Some("Shutter1" | "Shutter1Strobe")
            ) || ["ModeMaster", "Wheel", "DMXProfile", "Profile"]
                .iter()
                .any(|k| f.has_attribute(*k)))
        {
            return Err("Unsupported shutter function".into());
        }
        let from = level(f.attribute("DMXFrom").unwrap_or("0/1"), wide)?;
        let until = funcs
            .get(i + 1)
            .map(|next| level(next.attribute("DMXFrom").unwrap_or("0/1"), wide))
            .transpose()?;
        if until.is_some_and(|n| n <= from) {
            return Err("Overlapping channel functions".into());
        }
        let high = until.map_or(max, |n| n - 1);
        if funcs.len() > 1
            && let Some(id) = ch.attribute("InitialFunction")
            && id.rsplit('.').next() == f.attribute("Name")
        {
            initial_matches += 1;
            let raw = level(f.attribute("Default").unwrap_or("0/1"), wide)?;
            if raw < from || raw > high {
                return Err("Shutter default outside function".into());
            }
            initial = Some(f64::from(raw) * 100. / f64::from(max));
        }
        let mut prev = None;
        for set in f.children().filter(|n| n.has_tag_name("ChannelSet")) {
            let low = level(set.attribute("DMXFrom").unwrap_or("0/1"), wide)?;
            if low < from || low > high || prev.is_some_and(|n| n >= low) {
                return Err("Unordered channel sets".into());
            }
            if prev.is_some() {
                ranges.last_mut().unwrap().high = low - 1;
            }
            prev = Some(low);
            if ranges.len() >= 512 {
                return Err("Too many named ranges".into());
            }
            ranges.push(NamedRange {
                name: if set.attribute("Name").unwrap_or("").trim().is_empty() {
                    String::new()
                } else {
                    name(set, "Name")?
                },
                low,
                high,
                physical: physical(set)?,
            });
        }
        if funcs.len() > 1 && prev.is_none() {
            ranges.push(NamedRange {
                name: name(*f, "Name")?,
                low: from,
                high,
                physical: physical(*f)?,
            });
        }
    }
    if funcs.len() > 1 && ch.has_attribute("InitialFunction") && initial_matches != 1 {
        return Err("Ambiguous initial function".into());
    }
    ranges.retain(|r| !r.name.is_empty());
    Ok(Parameter {
        name: param.into(),
        coarse,
        fine,
        initial,
        physical: if funcs.len() == 1 {
            physical(func)?
        } else {
            None
        },
        ranges,
    })
}

fn mode(m: Node, fixture: Node) -> Result<Mode> {
    // Only the built-in virtual intensity multiplying all emitters is representable.
    let mut followers = BTreeSet::new();
    let mut masters = BTreeSet::new();
    for r in m.descendants().filter(|n| n.has_tag_name("Relation")) {
        if r.attribute("Type") != Some("Multiply") || !followers.insert(name(r, "Follower")?) {
            return Err("Unsupported channel relations".into());
        }
        masters.insert(name(r, "Master")?);
    }
    let virtual_master = !masters.is_empty();
    if masters.len() > 1 {
        return Err("Multiple virtual masters unsupported".into());
    }
    let mut refs: BTreeMap<String, Vec<(String, u16)>> = BTreeMap::new();
    let mut names = BTreeSet::new();
    let mut index = BTreeMap::new();
    let mut trees = fixture.children().filter(|n| n.has_tag_name("Geometries"));
    if let Some(tree) = trees.next() {
        if trees.next().is_some() {
            return Err("Multiple geometry trees".into());
        }
        for n in tree.descendants() {
            if let Some(key) = n.attribute("Name") {
                index
                    .entry(key)
                    .and_modify(|v| *v = None)
                    .or_insert(Some(n));
            }
        }
        let root = if let Some(target) = m.attribute("Geometry") {
            let mut found = tree
                .descendants()
                .filter(|n| n.attribute("Name") == Some(target));
            let root = found.next().ok_or("Mode geometry not found")?;
            if found.next().is_some() {
                return Err("Ambiguous mode geometry".into());
            }
            root
        } else {
            tree
        };
        for r in root
            .descendants()
            .filter(|n| n.has_tag_name("GeometryReference"))
        {
            let geometry = name(r, "Geometry")?;
            let instance = name(r, "Name")?;
            if !names.insert(instance.clone()) || names.len() > 512 {
                return Err("Repeated or excessive geometry references".into());
            }
            let target = index
                .get(geometry.as_str())
                .copied()
                .flatten()
                .ok_or("Unknown or ambiguous referenced geometry")?;
            if !refs.contains_key(&geometry)
                && target
                    .descendants()
                    .any(|n| n.has_tag_name("GeometryReference"))
            {
                return Err("Ambiguous or nested geometry reference".into());
            }
            let b = one(r, "Break")?;
            if b.attribute("DMXBreak").unwrap_or("1") != "1" {
                return Err("Multiple DMX breaks unsupported".into());
            }
            let offset = slot(b.attribute("DMXOffset").unwrap_or("1"))? - 1;
            refs.entry(geometry).or_default().push((instance, offset));
        }
    }
    let mut controls = Vec::new();
    let mut counts = BTreeMap::new();
    let mut footprint = 0;
    let mut ranges = 0;
    for ch in one(m, "DMXChannels")?
        .children()
        .filter(|n| n.has_tag_name("DMXChannel"))
    {
        let geom = name(ch, "Geometry")?;
        if !index.is_empty() && index.get(geom.as_str()).copied().flatten().is_none() {
            return Err(format!("Unknown or ambiguous channel geometry {geom}"));
        }
        if virtual_master {
            let logical = one(ch, "LogicalChannel")?;
            let attr = name(logical, "Attribute")?;
            if ch.attribute("Offset").unwrap_or("").is_empty()
                && attr == "Dimmer"
                && masters.remove(&format!("{geom}_Dimmer"))
            {
                continue;
            }
            let function = name(one(logical, "ChannelFunction")?, "Name")?;
            if !attr.starts_with("ColorAdd_")
                || !followers.remove(&format!("{geom}_{attr}.{attr}.{function}"))
            {
                return Err("Unsupported virtual dimmer follower".into());
            }
        }
        let param = channel(ch)?;
        let direct = [(geom.clone(), 0)];
        let instances = refs.get(&geom);
        match ch.attribute("DMXBreak").unwrap_or("1") {
            "1" => {}
            "Overwrite" if instances.is_some() => {}
            _ => return Err("Unsupported DMX break or unresolved geometry reference".into()),
        }
        for (id, offset) in instances.map(Vec::as_slice).unwrap_or(&direct) {
            ranges += param.ranges.len();
            if controls.len() >= 512 || ranges > 4096 {
                return Err("Expanded mode exceeds import bounds".into());
            }
            let mut p = param.clone();
            p.coarse += offset;
            p.fine = p.fine.map(|f| f + offset);
            footprint = footprint.max(p.coarse).max(p.fine.unwrap_or(0));
            *counts.entry(p.name.clone()).or_insert(0usize) += 1;
            controls.push((id.clone(), p));
        }
    }
    if !masters.is_empty() || !followers.is_empty() {
        return Err("Incomplete dimmer relation".into());
    }
    let mut cells = BTreeMap::new();
    for (id, p) in &controls {
        if counts[&p.name] > 1 {
            let number = cells.len() + 1;
            cells.entry(id.clone()).or_insert(number);
        }
    }
    let parameters = controls
        .into_iter()
        .map(|(id, mut p)| {
            if let Some(i) = cells.get(&id) {
                p.name = format!("cell{i}.{}", p.name);
            }
            p
        })
        .collect();
    Ok(Mode {
        name: name(m, "Name")?,
        footprint,
        parameters,
    })
}

fn validate(d: &Definition, m: &str) -> Result<()> {
    d.compile(
        m,
        Fixture {
            label: "Preview".into(),
            model: String::new(),
            address: 0,
            universe: 0,
            profile: String::new(),
        },
    )?;
    Ok(())
}
fn parse(bytes: &[u8]) -> Result<(Definition, Vec<String>)> {
    if bytes.len() > MAX {
        return Err("Archive exceeds 32 MiB".into());
    }
    // GDTF packages in this size class do not need ZIP64 or split volumes.
    let end = bytes
        .windows(4)
        .rposition(|s| s == b"PK\x05\x06")
        .ok_or("Missing ZIP directory")?;
    let e = bytes.get(end..end + 22).ok_or("Truncated ZIP directory")?;
    let entries = u16::from_le_bytes([e[10], e[11]]) as usize;
    let directory_len = u32::from_le_bytes(e[12..16].try_into().unwrap()) as usize;
    let directory_start = u32::from_le_bytes(e[16..20].try_into().unwrap()) as usize;
    if entries == 0
        || entries > 2048
        || e[4..8] != [0; 4]
        || e[8..10] != e[10..12]
        || directory_len > 2 * 1024 * 1024
        || directory_start.checked_add(directory_len) != Some(end)
        || (end >= 20 && &bytes[end - 20..end - 16] == b"PK\x06\x07")
        || end + 22 + usize::from(u16::from_le_bytes([e[20], e[21]])) != bytes.len()
    {
        return Err("Invalid or oversized ZIP directory".into());
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(error)?;
    if archive.len() != entries
        || archive.has_duplicate_names()
        || archive.has_overlapping_entries().map_err(error)?
        || archive
            .file_names_raw()
            .filter(|n| n.eq_ignore_ascii_case(b"description.xml"))
            .count()
            != 1
    {
        return Err("Expected one description.xml and distinct non-overlapping entries".into());
    }
    let file = archive.by_name("description.xml").map_err(error)?;
    let size = file.size();
    if size > XML as u64 || file.is_dir() || file.is_symlink() || file.encrypted() {
        return Err("Expected regular description.xml under 4 MiB".into());
    }
    let mut xml = String::new();
    file.take(XML as u64 + 1)
        .read_to_string(&mut xml)
        .map_err(error)?;
    if xml.len() as u64 != size || xml.contains("<!DOCTYPE") || xml.contains('\0') {
        return Err("Invalid UTF-8 description or DTD".into());
    }
    let doc = Document::parse_with_options(
        &xml,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: 65000,
            ..Default::default()
        },
    )
    .map_err(error)?;
    let root = doc.root_element();
    if !root.has_tag_name("GDTF") || !matches!(root.attribute("DataVersion"), Some("1.1" | "1.2")) {
        return Err("Expected GDTF 1.1 or 1.2".into());
    }
    let fixture = one(root, "FixtureType")?;
    if fixture
        .children()
        .any(|n| n.has_tag_name("GeometryReference"))
    {
        return Err("Misplaced geometry reference".into());
    }
    let mut d = Definition {
        version: 1,
        manufacturer: name(fixture, "Manufacturer")?,
        model: name(fixture, "Name")?,
        modes: vec![],
    };
    let mut warnings = Vec::new();
    let mut seen = BTreeSet::new();
    let mut total = 0;
    for m in one(fixture, "DMXModes")?
        .children()
        .filter(|n| n.has_tag_name("DMXMode"))
    {
        let label = name(m, "Name")?;
        if !seen.insert(label.to_lowercase()) || seen.len() > 64 {
            return Err("Expected up to 64 distinct modes".into());
        }
        match mode(m, fixture) {
            Ok(value) => {
                // An explicitly advertised larger footprint can hide reserved trailing
                // slots. Never allocate the next fixture into that space.
                let lower = label.to_ascii_lowercase();
                if let Some(count) = lower
                    .strip_suffix(" channel mode")
                    .and_then(|v| v.parse::<u16>().ok())
                    && count != value.footprint
                {
                    warnings.push(format!("Skipped {label}: maps {} slots", value.footprint));
                    continue;
                }
                total += serde_json::to_vec(&value).map_err(error)?.len();
                if total > PROFILE {
                    return Err("Normalized definition exceeds 512 KiB".into());
                }
                d.modes.push(value);
                if let Err(reason) = validate(&d, &label) {
                    d.modes.pop();
                    warnings.push(format!("Skipped {label}: {reason}"));
                }
            }
            Err(reason) => warnings.push(format!("Skipped {label}: {reason}")),
        }
    }
    if d.modes.is_empty() {
        return Err(format!("No supported modes. {}", warnings.join(" ")));
    }
    Ok((d, warnings))
}

fn check(a: &App, h: &HeaderMap) -> std::result::Result<(), (StatusCode, String)> {
    if authorize(a, h)? != "operator" {
        return Err((StatusCode::FORBIDDEN, "Operator required".into()));
    }
    Ok(())
}
pub(super) async fn upload(State(a): State<Shared>, req: axum::extract::Request) -> Api {
    check(&a, req.headers())?;
    let permit = SLOT
        .try_acquire()
        .map_err(|_| (StatusCode::TOO_MANY_REQUESTS, "Fixture library busy".into()))?;
    let bytes = tokio::time::timeout(
        Duration::from_secs(30),
        axum::body::to_bytes(req.into_body(), MAX),
    )
    .await
    .map_err(|_| bad("Upload timed out".into()))?
    .map_err(|_| bad("Upload failed or exceeds 32 MiB".into()))?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let (d, warnings) = parse(&bytes)?;
        let data = serde_json::to_vec(&d).map_err(error)?;
        if data.len() > PROFILE {
            return Err("Normalized definition exceeds 512 KiB".to_string());
        }
        let id = format!("{:x}", Sha256::digest(&data));
        let folder = a.directory.join("fixtures");
        fs::create_dir_all(&folder).map_err(error)?;
        let path = folder.join(format!("{id}.json"));
        if !path.exists() {
            if fs::read_dir(&folder).map_err(error)?.take(256).count() >= 256 {
                return Err("Local library full (256 profiles)".into());
            }
            let tmp = folder.join(format!("{}.tmp", token()));
            fs::write(&tmp, data).map_err(error)?;
            fs::rename(tmp, path).map_err(error)?;
        }
        Ok(Json(json!({"id":id,"definition":d,"warnings":warnings})))
    })
    .await
    .map_err(|_| bad("Import worker stopped".into()))?
    .map_err(bad)
}
pub(super) async fn library(
    State(a): State<Shared>,
    h: HeaderMap,
    axum::extract::Query(q): axum::extract::Query<HashMap<String, String>>,
) -> Api {
    check(&a, &h)?;
    let permit = SLOT
        .try_acquire()
        .map_err(|_| (StatusCode::TOO_MANY_REQUESTS, "Fixture library busy".into()))?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        list_library(&a.directory, q)
    })
    .await
    .map_err(|_| bad("Library worker stopped".into()))?
    .map_err(bad)
}
fn list_library(
    directory: &std::path::Path,
    q: HashMap<String, String>,
) -> Result<Json<serde_json::Value>> {
    let folder = directory.join("fixtures");
    let mut rows = vec![];
    if folder.exists() {
        for file in fs::read_dir(folder).map_err(error)?.take(256) {
            let path = file.map_err(error)?.path();
            let Some(id) = path.file_stem().and_then(|v| v.to_str()) else {
                continue;
            };
            if id.len() != 64
                || path.extension().is_none_or(|v| v != "json")
                || q.get("id").is_some_and(|k| k != id)
            {
                continue;
            }
            let meta = fs::symlink_metadata(&path).map_err(error)?;
            if !meta.is_file() || meta.len() > PROFILE as u64 {
                continue;
            }
            let bytes = fs::read(&path).map_err(error)?;
            if format!("{:x}", Sha256::digest(&bytes)) != id {
                continue;
            }
            let d: Definition = serde_json::from_slice(&bytes).map_err(error)?;
            if q.contains_key("id") {
                return Ok(Json(json!(d)));
            }
            rows.push(json!({"id":id,"manufacturer":d.manufacturer,"model":d.model,"modes":d.modes.len()}));
        }
    }
    if q.contains_key("id") {
        return Err("Missing library profile".into());
    }
    Ok(Json(json!(rows)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    fn package(xml: &str) -> Vec<u8> {
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        out.start_file(
            "description.xml",
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
        out.write_all(xml.as_bytes()).unwrap();
        out.finish().unwrap().into_inner()
    }
    fn body(channels: &str) -> String {
        format!(r#"<DMXMode Name="Standard"><DMXChannels>{channels}</DMXChannels></DMXMode>"#)
    }
    fn channel(attr: &str, geom: &str, offset: &str) -> String {
        format!(
            r#"<DMXChannel Offset="{offset}" Geometry="{geom}"><LogicalChannel Attribute="{attr}"><ChannelFunction Attribute="{attr}"/></LogicalChannel></DMXChannel>"#
        )
    }
    fn fixture(modes: &str, extra: &str) -> String {
        format!(
            r#"<GDTF DataVersion="1.2"><FixtureType Manufacturer="Test" Name="Bar">{extra}<DMXModes>{modes}</DMXModes></FixtureType></GDTF>"#
        )
    }
    #[test]
    fn profiles() {
        let pixels = body(&(channel("ColorAdd_R", "A", "1") + &channel("ColorAdd_R", "B", "2")));
        let pan=channel("Pan","Head","1,2").replace("Attribute=\"Pan\"/>",r#"Attribute="Pan" Default="32768/2" PhysicalFrom="-270" PhysicalTo="270"><ChannelSet Name="Left" DMXFrom="0/2"/><ChannelSet Name="Right" DMXFrom="32768/2"/></ChannelFunction>"#);
        let modes = pixels
            + &body(&pan).replace("Standard", "Motion")
            + &body(&channel("Reset", "Body", "1")).replace("Standard", "Risk");
        let (d, w) = parse(&package(&fixture(&modes, ""))).unwrap();
        assert_eq!(w.len(), 1);
        assert_eq!(d.modes.len(), 2);
        assert_eq!(d.modes[0].parameters[0].name, "cell1.red");
        assert_eq!(d.modes[0].parameters[1].name, "cell2.red");
        let p = &d.modes[1].parameters[0];
        assert_eq!(p.fine, Some(2));
        assert_eq!(p.physical, Some([-270., 270.]));
        assert_eq!(p.ranges[0].high, 32767);
        assert!(p.initial.unwrap() > 50.);
    }
    #[test]
    fn legacy_led() {
        let channels = [
            "Dimmer",
            "ColorRGB_Green",
            "ColorRGB_Blue",
            "ColorAdd_A",
            "ColorAdd_W",
        ]
        .iter()
        .enumerate()
        .map(|(i, a)| channel(a, "Body", &(i + 1).to_string()))
        .collect::<String>();
        let modes = body(&channels).replace("Standard", "5 Channel Mode")
            + &body(&channels).replace("Standard", "7 Channel Mode");
        let (d, w) = parse(&package(&fixture(&modes, ""))).unwrap();
        assert_eq!(d.modes.len(), 1);
        assert_eq!(d.modes[0].parameters[3].name, "amber");
        assert!(w[0].contains("maps 5 slots"));
    }
    #[test]
    fn geometry_and_split_slots() {
        let xml=fixture(&body(&(channel("Pan","Pixel","1,3")+&channel("Dimmer","Pixel","2"))),
        r#"<Geometries><Geometry Name="Pixel"/><Geometry Name="Root"><GeometryReference Name="A" Geometry="Pixel"><Break DMXOffset="1"/></GeometryReference><GeometryReference Name="B" Geometry="Pixel"><Break DMXOffset="4"/></GeometryReference></Geometry></Geometries>"#).replace("1.2","1.1");
        let (d, _) = parse(&package(&xml)).unwrap();
        let (f, mut v) = d
            .compile(
                "Standard",
                Fixture {
                    model: String::new(),
                    profile: String::new(),
                    universe: 1,
                    address: 1,
                    label: "Pixel".into(),
                },
            )
            .unwrap();
        assert_eq!(
            f.profile,
            "cell1.pan,cell1.intensity,cell1.pan.fine,cell2.pan,cell2.intensity,cell2.pan.fine"
        );
        let mut patch = Patch::default();
        patch.add(1, 1, f).unwrap();
        v.insert("cell1.pan".into(), 4660. * 100. / 65535.);
        v.insert("cell2.pan".into(), 100.);
        assert_eq!(
            &patch.render(&Look::from([(1, v)]))[&1][..6],
            &[0x12, 0, 0x34, 255, 0, 255]
        );
        assert!(parse(&package(&xml.replace("DMXOffset=\"4\"", "DMXOffset=\"3\""))).is_err());
    }
    #[test]
    fn ambiguous_or_unsafe() {
        for c in [
            channel("Pan", "Head", "1,3"),
            channel("Pan", "Head", "2"),
            channel("Pan", "Head", "1") + &channel("Tilt", "Head", "1"),
            channel("Dimmer", "A", "1") + &channel("Dimmer", "A", "2"),
            channel("Reset", "A", "1"),
            channel("Pan", "Head", "1,1"),
        ] {
            assert!(parse(&package(&fixture(&body(&c), ""))).is_err());
        }
        let mode = body(&channel("Dimmer", "A", "1"));
        assert!(parse(&package(&fixture(&mode, "<GeometryReference/>"))).is_err());
        assert!(parse(&package(&format!("<!DOCTYPE GDTF>{}", fixture(&mode, "")))).is_err());
        assert!(parse(&package(&" ".repeat(XML + 1))).is_err());
        assert!(parse(b"bad").is_err());
        let mut wrong = package(&fixture(&mode, ""));
        let offset = wrong.len() - 6;
        wrong[offset..offset + 4].fill(0);
        assert!(parse(&wrong).is_err());
        for tree in [
            r#"<Geometries><Geometry Name="Other"/></Geometries>"#,
            r#"<Geometries><Geometry Name="A"/><Geometry Name="A"/></Geometries>"#,
        ] {
            assert!(parse(&package(&fixture(&mode, tree))).is_err());
        }
    }
    #[test]
    #[ignore = "Supply an external profile folder with PILOTAV_TEST_GDTF"]
    fn external() {
        for file in fs::read_dir(env::var("PILOTAV_TEST_GDTF").unwrap()).unwrap() {
            let p = file.unwrap().path();
            if p.extension().is_some_and(|e| e == "gdtf") {
                match parse(&fs::read(&p).unwrap()) {
                    Ok((d, w)) => println!(
                        "{} {} modes {} {:?}",
                        d.manufacturer,
                        d.model,
                        d.modes.len(),
                        w
                    ),
                    Err(e) => println!("{p:?}: rejected {e}"),
                }
            }
        }
    }
}
