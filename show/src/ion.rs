//! Offline Ion exports. Never open a socket or replace a source show.
use crate::storage;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, ffi::OsString, fs::File, io::Read, path::Path};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn text(input: impl Read) -> Result<String> {
    let mut s = String::new();
    input.take(16 * 1024 * 1024 + 1).read_to_string(&mut s)?;
    if s.len() > 16 * 1024 * 1024 {
        return Err("Input exceeds 16 MiB".into());
    }
    Ok(s.trim_start_matches('\u{feff}').to_owned())
}
// Quoted fields may include commas, newlines and escaped double quotes.
fn csv(s: &str, mut visit: impl FnMut(&BTreeMap<&str, &str>) -> Result<()>) -> Result<()> {
    let mut chars = s.chars().peekable();
    let mut header: Vec<String> = vec![];
    while chars.peek().is_some() {
        let mut row = vec![];
        loop {
            let mut field = String::new();
            if chars.next_if_eq(&'"').is_some() {
                loop {
                    match chars.next().ok_or("Unclosed quote")? {
                        '"' if chars.next_if_eq(&'"').is_none() => break,
                        c => field.push(c),
                    }
                }
            } else {
                while let Some(c) = chars.next_if(|c| !matches!(c, ',' | '\n' | '\r')) {
                    if c == '"' {
                        return Err("Unexpected quote".into());
                    }
                    field.push(c);
                }
            }
            row.push(field);
            if row.len() > 1024 {
                return Err("Too many columns".into());
            }
            match chars.next() {
                Some(',') => continue,
                Some('\r') => {
                    chars.next_if_eq(&'\n');
                }
                Some('\n') | None => (),
                _ => return Err("Unexpected text after quote".into()),
            }
            break;
        }
        if row.len() == 1 && row[0].is_empty() {
            continue;
        }
        if header.is_empty() {
            header = row;
            continue;
        }
        let map: BTreeMap<_, _> = header
            .iter()
            .zip(&row)
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        if map.len() != header.len() || row.len() != header.len() {
            return Err("Duplicate header or inconsistent row".into());
        }
        visit(&map)?;
    }
    Ok(())
}
fn patch(rows: &str, profiles: Value) -> Result<Value> {
    let mut fixtures = json!({});
    csv(rows, |row| {
        let get = |k: &str| row.get(k).copied().ok_or("Missing patch column");
        let id = get("Channel")?.parse::<u32>()?.to_string();
        if id == "0" || fixtures.get(&id).is_some() || get("Part")? != "1" {
            return Err(format!("Duplicate, invalid or multipart channel {id}").into());
        }
        let model = get("Fixture")?;
        let profile = profiles
            .get(model)
            .ok_or_else(|| format!("Missing profile for {model}"))?;
        let (u, a) = match (
            get("Universe")?,
            get("DMX Address")?,
            get("Absolute Address")?,
        ) {
            ("", "", "") => (0, 0),
            (u, a, total) => {
                let (u, a) = (u.parse::<u32>()?, a.parse::<u32>()?);
                if !(1..=63999).contains(&u)
                    || !(1..=512).contains(&a)
                    || (u - 1) * 512 + a != total.parse::<u32>()?
                {
                    return Err(format!("Inconsistent address on channel {id}").into());
                }
                (u, a)
            }
        };
        fixtures[id] =
            json!({"label":get("Label")?,"model":model,"profile":profile,"universe":u,"address":a});
        Ok(())
    })?;
    if fixtures == json!({}) {
        return Err("No fixtures".into());
    }
    Ok(json!({"fixtures":fixtures,"groups":{},"routes":{}}))
}
#[derive(Deserialize)]
struct Export {
    groups: Vec<Group>,
    sheets: Vec<Page>,
}
#[derive(Deserialize)]
struct Group {
    number: u32,
    channels: Vec<u32>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    name: String,
    view_box: [i32; 4],
    objects: Vec<Object>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Object {
    order: i64,
    target_type: String,
    target_number: u32,
    object_type: String,
    #[serde(default)]
    symbol: String,
    label: String,
    fill: String,
    center_x: f64,
    center_y: f64,
    width: f64,
    height: f64,
    rotation_degrees: f64,
}
fn merge(mut show: Value, data: Export, rows: &str) -> Result<Value> {
    for g in data.groups {
        let key = g.number.to_string();
        let members: Vec<_> = g
            .channels
            .into_iter()
            .filter(|n| {
                let exists = show["patch"]["fixtures"].get(n.to_string()).is_some();
                if !exists {
                    eprintln!("Group {key} omitted unpatched channel {n}")
                }
                exists
            })
            .collect();
        let group = &mut show["patch"]["groups"][&key];
        if members.is_empty() || (!group.is_null() && *group != json!(members)) {
            return Err(format!("Empty or conflicting group {key}").into());
        }
        *group = json!(members);
    }
    let mut palettes = json!({});
    csv(rows, |r| {
        let get = |k: &str| r.get(k).copied().ok_or("Missing palette column");
        let param = get("PARAMETER_TYPE_AS_TEXT")?.to_lowercase();
        if get("TARGET_TYPE_AS_TEXT")? == "Color_Palette"
            && matches!(param.as_str(), "red" | "green" | "blue" | "white")
        {
            let ch = get("CHANNEL")?;
            let level = get("LEVEL")?.parse::<f64>()?;
            if show["base"][ch].get(&param).is_none() || !(0.0..=100.).contains(&level) {
                return Err(format!("Check {param} on channel {ch}").into());
            }
            let entry = &mut palettes[get("TARGET_ID")?.parse::<u32>()?.to_string()][ch][param];
            if !entry.is_null() {
                return Err("Duplicate palette level".into());
            }
            *entry = json!(level)
        }
        Ok(())
    })?;
    if show["magic"].is_null() {
        show["magic"] = json!([])
    }
    for mut page in data.sheets {
        let [left, top, width, height] = page.view_box;
        let mut items = vec![];
        page.objects.sort_by_key(|o| o.order);
        for o in page.objects {
            let id = o.target_number.to_string();
            let mut shape = if o.object_type == "Ellipse" {
                "oval"
            } else {
                "button"
            };
            let kind = match o.target_type.as_str() {
                "Group" if show["patch"]["groups"].get(&id).is_some() => "group",
                "Channel" if show["patch"]["fixtures"].get(&id).is_some() => {
                    shape = match o.symbol.rsplit(['/', '\\']).next().and_then(|s| s.get(..3)) {
                        Some("003") => "wash",
                        Some("015") => "cyc",
                        Some("008") => "mover",
                        _ => "spot",
                    };
                    "fixture"
                }
                "Color_Palette" => "colorPalette",
                "Effect" => "effect",
                "Focus_Palette" => "focusPalette",
                _ => return Err(format!("Unknown target {} {id}", o.target_type).into()),
            };
            let (w, h) = (o.width as i32, o.height as i32);
            let mut item = json!({"kind":kind,"id":o.target_number,"shape":shape,"label":o.label,"color":o.fill,"x":o.center_x-left as f64-w as f64/2.,"y":o.center_y-top as f64-h as f64/2.,"w":w,"h":h,"angle":o.rotation_degrees as i32});
            if kind == "colorPalette" {
                item["levels"] = palettes.get(&id).ok_or("Missing palette levels")?.clone()
            }
            items.push(item);
        }
        let sheets = show["magic"].as_array_mut().ok_or("Invalid sheet list")?;
        if sheets.iter().any(|s| {
            s["name"]
                .as_str()
                .is_some_and(|n| n.to_lowercase() == page.name.to_lowercase())
        }) {
            return Err("Duplicate sheet".into());
        }
        sheets.push(json!({"name":page.name,"width":width,"height":height,"responsive":false,"items":items}));
    }
    Ok(show)
}
pub fn run(args: &[OsString]) -> Result<()> {
    match args{
 [flag,a,b,c,rest @ ..] if flag=="--ion-patch" && rest.len()<=1=>{
 let p=patch(&text(File::open(a)?)?,serde_json::from_str(&text(File::open(b)?)?)?)?;
 storage::create_from_patch(Path::new(c),serde_json::from_value(p)?,rest.first().map(Path::new))?;
 },
 [flag,a,b,c] if flag=="--ion-magic"=>{
 let source=Path::new(a);
 let show=serde_json::to_value(storage::read(source)?)?;
 let mut z=zip::ZipArchive::new(File::open(b)?)?;
 let data=serde_json::from_str(&text(z.by_name("MagicSheets.json")?)?)?;
 let out=merge(show,data,&text(z.by_name("PaletteLevels.csv")?)?)?;
 storage::publish(Path::new(c),&serde_json::from_value(out)?,Some(source))?;
 },
 _=>return Err("Use --ion-patch patch.csv profiles.json new.pilotav [source.pilotav] or --ion-magic source.pilotav rebuild.zip new.pilotav".into())
 }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn parse(data: &str) -> Result<Value> {
        patch(
            &format!("Channel,Part,Universe,DMX Address,Absolute Address,Label,Fixture\r\n{data}"),
            json!({"Wash":"RGB"}),
        )
    }
    #[test]
    fn addresses() {
        let p = parse("1,1,2,1,513,\"Side, left\",Wash\n3,1,,,,Spare,Wash").unwrap();
        let f = &p["fixtures"];
        assert_eq!(f["1"]["label"], "Side, left");
        assert_eq!(f["1"]["model"], "Wash");
        assert_eq!(f["3"]["address"], 0);
        assert_eq!(f["3"]["universe"], 0);
        for bad in [
            "1,1,2,1,512,,Wash",
            "1,1,1,,1,,Wash",
            "1,2,2,1,513,,Wash",
            "1,1,1,1,1,,Unknown",
            "1,1,1,1,1,,Wash\n1,1,1,8,8,,Wash",
            "1,1,1,1,1,\"bad,Wash",
        ] {
            assert!(parse(bad).is_err(), "{bad}")
        }
    }
    #[test]
    fn palettes() {
        let show = json!({"patch":parse("1,1,1,1,1,,Wash").unwrap(),"base":{"1":{"red":0}}});
        let data = json!({"groups":[{"number":2,"channels":[1,3]}],"sheets":[{"name":"Rig","viewBox":[10,0,800,600],"objects":[{"order":1,"targetType":"Color_Palette","targetNumber":4,"objectType":"Ellipse","label":"Red","fill":"#ff0000","centerX":90,"centerY":80,"width":60,"height":60,"rotationDegrees":0}]}]});
        let out=merge(show,serde_json::from_value(data).unwrap(),"PARAMETER_TYPE_AS_TEXT,TARGET_TYPE_AS_TEXT,CHANNEL,LEVEL,TARGET_ID\nRed,Color_Palette,1,90,4").unwrap();
        assert_eq!(out["patch"]["groups"]["2"], json!([1]));
        let item = &out["magic"][0]["items"][0];
        assert_eq!(item["x"], 50.);
        assert_eq!(item["levels"]["1"]["red"], 90.);
    }
}
