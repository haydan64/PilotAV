use super::*;
#[derive(Clone, Serialize, Deserialize)]
pub enum Curve {
    Linear,
    Hold,
    Smooth,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Key {
    pub time: f64,
    pub value: f64,
    pub curve: Curve,
}
pub fn sample(keys: &[Key], t: f64) -> Option<f64> {
    let i = keys.partition_point(|k| k.time <= t);
    if i == 0 {
        return keys.first().map(|k| k.value);
    }
    let a = &keys[i - 1];
    let Some(b) = keys.get(i) else {
        return Some(a.value);
    };
    let x = (t - a.time) / (b.time - a.time);
    let w = match a.curve {
        Curve::Hold => 0.,
        Curve::Linear => x,
        Curve::Smooth => x * x * (3. - 2. * x),
    };
    Some(a.value + (b.value - a.value) * w)
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Clip {
    pub start: f64,
    pub length: f64,
    pub offset: f64,
    pub keys: Map<String, Vec<Key>>,
}
impl Clip {
    pub fn end(&self) -> f64 {
        self.start + self.length
    }
    pub fn slice(&self, start: f64, end: f64) -> Self {
        Self {
            start,
            length: end - start,
            offset: self.offset + start - self.start,
            keys: self.keys.clone(),
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Track {
    pub target: String,
    pub clips: Vec<Clip>,
}
impl Track {
    /// A brush replaces only its own parameters. Split at clip edges so the
    /// original curves keep their source times even for trimmed clips.
    pub fn paint(&mut self, brush: Clip) {
        let mut cursor = brush.start;
        let mut out = Vec::new();
        for old in self.clips.drain(..) {
            if old.end() <= brush.start || old.start >= brush.end() {
                out.push(old);
                continue;
            }
            let start = old.start.max(brush.start);
            let end = old.end().min(brush.end());
            if old.start < start {
                out.push(old.slice(old.start, start))
            }
            if cursor < start {
                out.push(brush.slice(cursor, start))
            }
            let mut piece = brush.slice(start, end);
            let source = old.slice(start, end);
            let offset = piece.offset.max(source.offset);
            for keys in piece.keys.values_mut() {
                for key in keys {
                    key.time += offset - piece.offset
                }
            }
            piece.offset = offset;
            for (name, mut keys) in source.keys {
                if piece.keys.contains_key(&name) {
                    continue;
                }
                for key in &mut keys {
                    key.time += offset - source.offset
                }
                piece.keys.insert(name, keys);
            }
            out.push(piece);
            cursor = end;
            if old.end() > end {
                out.push(old.slice(end, old.end()))
            }
        }
        if cursor < brush.end() {
            out.push(brush.slice(cursor, brush.end()))
        }
        out.sort_by(|a, b| a.start.total_cmp(&b.start));
        self.clips = out;
    }
    pub fn overwrite(&mut self, c: Clip) {
        let mut out = vec![];
        for old in self.clips.drain(..) {
            if old.end() <= c.start || old.start >= c.end() {
                out.push(old);
                continue;
            }
            if old.start < c.start {
                out.push(old.slice(old.start, c.start))
            }
            if old.end() > c.end() {
                out.push(old.slice(c.end(), old.end()))
            }
        }
        out.push(c);
        out.sort_by(|a, b| a.start.total_cmp(&b.start));
        self.clips = out;
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Marker {
    pub time: f64,
    pub number: f64,
    pub pause: bool,
    pub repeat: bool,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct SceneClip {
    pub start: f64,
    pub scene: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<ObsSource>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct ObsSource {
    pub container: String,
    pub item: i64,
    pub source: String,
    pub keys: Map<String, Vec<Key>>,
}
impl SceneClip {
    fn validate_sources(&self) -> Result<()> {
        let mut seen = BTreeSet::new();
        let mut audio = BTreeSet::new();
        for s in &self.sources {
            if s.container.trim().is_empty()
                || s.source.trim().is_empty()
                || s.item < 0
                || s.keys.is_empty()
                || !seen.insert((&s.container, s.item))
            {
                return Err("Invalid or repeated OBS scene item".into());
            }
            for (p, keys) in &s.keys {
                let toggle = matches!(p.as_str(), "visible" | "mute");
                if (!toggle && p != "volume")
                    || (p != "visible" && !audio.insert((&s.source, p)))
                    || keys.is_empty()
                    || keys.windows(2).any(|pair| pair[0].time >= pair[1].time)
                    || keys.iter().any(|k| {
                        !k.time.is_finite()
                            || k.time < 0.
                            || !(0.0..=100.).contains(&k.value)
                            || (toggle
                                && (!matches!(k.curve, Curve::Hold)
                                    || (k.value != 0. && k.value != 100.)))
                    })
                {
                    return Err(format!("Check OBS {p} keyframes and shared audio targets"));
                }
            }
        }
        Ok(())
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct ObsTrack {
    pub start: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clips: Vec<SceneClip>,
}
impl ObsTrack {
    pub fn active(&self, position: f64) -> Option<&SceneClip> {
        let n = self.clips.partition_point(|clip| clip.start <= position);
        n.checked_sub(1).map(|i| &self.clips[i])
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Timeline {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub obs_track: Option<ObsTrack>,
    pub name: String,
    pub position: f64,
    #[serde(skip)]
    pub playing: bool,
    pub tracks: Vec<Track>,
    pub markers: Vec<Marker>,
}
impl Timeline {
    pub fn advance(&mut self, dt: f64, next: bool) {
        self.advance_to(dt, next, 0.);
    }
    fn advance_to(&mut self, dt: f64, next: bool, media_end: f64) {
        let i = self.markers.partition_point(|m| m.time <= self.position);
        if next {
            if let Some(m) = self.markers.get(i) {
                self.position = m.time;
                self.playing = !m.pause
            } else {
                self.playing = false
            }
            return;
        }
        if !self.playing {
            return;
        }
        let end = self
            .tracks
            .iter()
            .filter_map(|t| t.clips.last())
            .map(Clip::end)
            .fold(media_end, f64::max)
            .max(self.markers.last().map_or(0., |m| m.time));
        // A delayed tick can cross several non-stopping markers.
        let target = self.position + dt;
        for i in i..=self.markers.len() {
            let boundary = self.markers.get(i).map_or(end, |m| m.time);
            if target < boundary {
                self.position = target;
                break;
            }
            if i > 0 && self.markers[i - 1].repeat && boundary > self.markers[i - 1].time {
                let start = self.markers[i - 1].time;
                self.position = start + (target - boundary) % (boundary - start);
                break;
            } else if i == self.markers.len() || self.markers[i].pause {
                self.position = boundary;
                self.playing = false;
                break;
            }
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Cue {
    pub name: String,
    pub delay: f64,
    pub fade: f64,
    pub look: Look,
}
#[derive(Clone)]
pub struct Call {
    pub sheet: String,
    pub number: u32,
    pub elapsed: f64,
    pub from: Look,
    pub cue: Cue,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Show {
    pub patch: Patch,
    pub base: Look,
    pub manual: Look,
    pub sheets: Map<String, Map<u32, Cue>>,
    pub timelines: Vec<Timeline>,
    #[serde(default)]
    pub magic: Vec<magic::Sheet>,
    #[serde(skip)]
    pub calls: Vec<Call>,
}
pub type Owners = Map<u32, Map<String, String>>;
impl Show {
    pub fn validate(&self) -> Result<()> {
        self.patch.validate()?;
        magic::validate(&self.magic, &self.patch)?;
        for (id, f) in &self.patch.fixtures {
            if self
                .base
                .get(id)
                .ok_or("Missing snapshot")?
                .keys()
                .ne(f.home()?.keys())
            {
                return Err("Invalid snapshot".into());
            }
        }
        for look in [&self.base, &self.manual].into_iter().chain(
            self.sheets
                .values()
                .flat_map(|s| s.values().map(|c| &c.look)),
        ) {
            for (id, v) in look {
                let home = self.base.get(id).ok_or("Unknown channel")?;
                if !self.patch.fixtures.contains_key(id)
                    || v.iter()
                        .any(|(p, x)| !home.contains_key(p) || !(0.0..=100.).contains(x))
                {
                    return Err("Invalid fixture value".into());
                }
            }
        }
        if self
            .sheets
            .values()
            .flat_map(|s| s.values())
            .any(|c| c.delay < 0. || c.fade < 0.)
        {
            return Err("Negative timing".into());
        }
        let mut names = BTreeSet::new();
        for t in &self.timelines {
            if t.name.trim().is_empty()
                || !names.insert(&t.name)
                || t.position < 0.
                || t.markers.windows(2).any(|w| w[0].time >= w[1].time)
                || t.markers.iter().any(|m| m.time < 0.)
            {
                return Err("Check timeline name, position and marker order".into());
            }
            if t.obs_track
                .as_ref()
                .is_some_and(|track| !track.start.is_finite() || track.start < 0.)
            {
                return Err("OBS track start must be a non-negative time".into());
            }
            if let Some(track) = &t.obs_track
                && (track
                    .clips
                    .windows(2)
                    .any(|pair| pair[0].start >= pair[1].start)
                    || track.clips.iter().any(|clip| {
                        clip.start < 0.
                            || !clip.start.is_finite()
                            || clip.scene.trim().is_empty()
                            || clip.scene.len() > 1024
                    }))
            {
                return Err("Each OBS clip needs a scene and a unique, ordered start time".into());
            }
            if let Some(track) = &t.obs_track {
                for clip in &track.clips {
                    clip.validate_sources()?;
                }
            }
            for track in &t.tracks {
                let nested = track.target.starts_with('@');
                let ids = if nested {
                    vec![]
                } else {
                    self.patch.select(&track.target, &[])?
                };
                let mut end = 0.;
                for c in &track.clips {
                    if c.start < end || c.length <= 0. || !c.end().is_finite() || c.offset < 0. {
                        return Err("Invalid clip bounds or overlap".into());
                    }
                    end = c.end();
                    if nested != c.keys.is_empty() {
                        return Err("Nested clips use only timing. Lighting clips need keys".into());
                    }
                    for (p, keys) in &c.keys {
                        if !ids.iter().any(|id| self.base[id].contains_key(p))
                            || keys.is_empty()
                            || keys.windows(2).any(|w| w[0].time >= w[1].time)
                            || keys
                                .iter()
                                .any(|k| k.time < 0. || !(0.0..=100.).contains(&k.value))
                        {
                            return Err(format!("Check {p} support, key times and values"));
                        }
                    }
                }
            }
        }
        let mut costs = Map::new();
        for t in &self.timelines {
            self.nesting(t, &mut costs, 0)?;
        }
        Ok(())
    }
    fn nesting<'a>(
        &'a self,
        t: &'a Timeline,
        costs: &mut Map<&'a str, Option<(usize, usize)>>,
        depth: usize,
    ) -> Result<(usize, usize)> {
        if depth > 32 {
            return Err("Nesting too deep".into());
        }
        if let Some(cost) = costs.get(t.name.as_str()) {
            return cost.ok_or("Recursive timeline".into());
        }
        costs.insert(&t.name, None);
        let mut cost = 1;
        let mut height = 1;
        for tr in &t.tracks {
            if let Some(name) = tr.target.strip_prefix('@') {
                let child = self
                    .timelines
                    .iter()
                    .find(|c| c.name == name)
                    .ok_or("Unknown nested timeline")?;
                let (count, h) = self.nesting(child, costs, depth + 1)?;
                cost += count;
                height = height.max(h + 1);
                if cost > 4096 || height > 32 {
                    return Err("Nested timeline exceeds evaluation limits".into());
                }
            }
        }
        costs.insert(&t.name, Some((cost, height)));
        Ok((cost, height))
    }
    fn visit(&self, t: &Timeline, time: f64, depth: usize, apply: &mut impl FnMut(u32, &str, f64)) {
        if depth >= 32 {
            return;
        }
        for tr in t.tracks.iter().rev() {
            let i = tr.clips.partition_point(|c| c.end() <= time);
            let Some(c) = tr.clips.get(i).filter(|c| c.start <= time) else {
                continue;
            };
            let local = time - c.start + c.offset;
            if let Some(name) = tr.target.strip_prefix('@') {
                if let Some(child) = self.timelines.iter().find(|child| child.name == name) {
                    self.visit(child, local, depth + 1, apply)
                }
                continue;
            }
            for id in self.patch.select(&tr.target, &[]).unwrap_or_default() {
                for (p, keys) in &c.keys {
                    if let Some(value) = sample(keys, local) {
                        apply(id, p, value)
                    }
                }
            }
        }
    }
    pub fn evaluate(&self) -> (Look, Owners) {
        let mut v = self.base.clone();
        let mut owners = Owners::new();
        for call in &self.calls {
            let c = &call.cue;
            let w = if call.elapsed < c.delay {
                0.
            } else if c.fade == 0. {
                1.
            } else {
                ((call.elapsed - c.delay) / c.fade).min(1.)
            };
            for (id, params) in &c.look {
                for (p, x) in params {
                    let y = call.from[id][p];
                    v.get_mut(id).unwrap().insert(p.clone(), y + (x - y) * w);
                    owners
                        .entry(*id)
                        .or_default()
                        .insert(p.clone(), format!("{} Q{}", call.sheet, call.number));
                }
            }
        }
        for (id, params) in &self.manual {
            for (p, x) in params {
                v.get_mut(id).unwrap().insert(p.clone(), *x);
                owners
                    .entry(*id)
                    .or_default()
                    .insert(p.clone(), "Manual".into());
            }
        }
        for t in self.timelines.iter().rev().filter(|t| t.playing) {
            self.visit(t, t.position, 0, &mut |id, p, value| {
                if let Some(x) = v.get_mut(&id).and_then(|f| f.get_mut(p)) {
                    *x = value;
                    owners
                        .entry(id)
                        .or_default()
                        .insert(p.into(), t.name.clone());
                }
            });
        }
        (v, owners)
    }
    pub fn advancing(&self) -> bool {
        self.timelines.iter().any(|t| t.playing)
            || self
                .calls
                .iter()
                .any(|c| c.elapsed < c.cue.delay + c.cue.fade)
    }
    pub fn tick(&mut self, dt: f64) {
        self.tick_with_media(dt, None);
    }
    /// Extend a timeline to include media that lives outside the saved show.
    pub fn tick_with_media(&mut self, dt: f64, media: Option<(&str, f64)>) {
        for call in &mut self.calls {
            call.elapsed += dt
        }
        for t in &mut self.timelines {
            let end = media
                .filter(|(name, _)| *name == t.name)
                .map_or(0., |(_, end)| {
                    let last = t.obs_track.as_ref().and_then(|track| track.clips.last());
                    if last.is_some_and(|clip| t.position < clip.start || end == 0.) {
                        // An earlier video ending must not stop the clock before the next scene.
                        f64::INFINITY
                    } else if end == 0.
                        && t.tracks.iter().all(|track| track.clips.is_empty())
                        && t.markers.is_empty()
                    {
                        f64::INFINITY
                    } else {
                        (end + last.map_or_else(
                            || t.obs_track.as_ref().map_or(0., |track| track.start),
                            |clip| clip.start,
                        ))
                        .max(t.position)
                    }
                });
            t.advance_to(dt, false, end)
        }
    }
    pub fn go(&mut self, sheet: &str, n: u32) -> Result<()> {
        let cue = self
            .sheets
            .get(sheet)
            .and_then(|s| s.get(&n))
            .ok_or("Cue missing")?
            .clone();
        let from = self.evaluate().0;
        for id in cue.look.keys() {
            self.manual.remove(id);
        }
        self.calls.retain(|c| c.sheet != sheet);
        self.calls.push(Call {
            sheet: sheet.into(),
            number: n,
            from,
            elapsed: 0.,
            cue,
        });
        Ok(())
    }
    pub fn record(
        &mut self,
        sheet: &str,
        n: u32,
        ids: &[u32],
        name: String,
        delay: f64,
        fade: f64,
    ) -> Result<()> {
        let v = self.evaluate().0;
        let cues = self.sheets.entry(sheet.into()).or_default();
        let mut included: BTreeSet<_> = ids.iter().copied().collect();
        if let Some((_, old)) = cues.range(..=n).next_back() {
            included.extend(old.look.keys())
        }
        if included.is_empty() {
            return Err("Select fixtures to record".into());
        }
        let look = included
            .into_iter()
            .map(|id| (id, v[&id].clone()))
            .collect();
        cues.insert(
            n,
            Cue {
                name,
                delay,
                fade,
                look,
            },
        );
        Ok(())
    }
    pub fn command(&mut self, line: &str, selection: &[u32], sheet: &str) -> Result<Vec<u32>> {
        let lower = line.trim().to_lowercase();
        let words: Vec<_> = lower.split_whitespace().collect();
        match words.as_slice() {
            ["clear"] => return Ok(vec![]),
            ["release"] => {
                for id in selection {
                    self.manual.remove(id);
                }
                return Ok(selection.to_vec());
            }
            ["release", "cue"] => {
                self.calls.retain(|c| c.sheet != sheet);
                return Ok(selection.to_vec());
            }
            ["go", "to", "cue", n] | ["go", n] => {
                self.go(sheet, number(Some(n))?)?;
                return Ok(selection.to_vec());
            }
            ["next", "cue"] => {
                let last = self
                    .calls
                    .iter()
                    .find(|c| c.sheet == sheet)
                    .map(|c| c.number);
                let n = self
                    .sheets
                    .get(sheet)
                    .and_then(|s| s.keys().find(|&&n| last.is_none_or(|l| n > l)))
                    .ok_or("No next cue")?;
                self.go(sheet, *n)?;
                return Ok(selection.to_vec());
            }
            [op, n] | [op, "cue", n] if *op == "record" || *op == "update" => {
                let n = number(Some(n))?;
                let old = self.sheets.get(sheet).and_then(|s| s.get(&n));
                if *op == "update" && old.is_none() {
                    return Err("Cue missing".into());
                }
                self.record(
                    sheet,
                    n,
                    selection,
                    old.map_or(String::new(), |c| c.name.clone()),
                    old.map_or(0., |c| c.delay),
                    old.map_or(0., |c| c.fade),
                )?;
                return Ok(selection.to_vec());
            }
            _ => {}
        }
        let (sel, values) = match words.as_slice() {
            [rest @ .., "at", x] => (rest, Some(Values::from([("intensity".into(), level(x)?)]))),
            [rest @ .., "full"] => (rest, Some(Values::from([("intensity".into(), 100.)]))),
            [rest @ .., "out"] => (rest, Some(Values::from([("intensity".into(), 0.)]))),
            [rest @ .., "set", p, x] => (rest, Some(Values::from([(p.to_string(), level(x)?)]))),
            [rest @ .., "color", r, g, b] => (
                rest,
                Some(Values::from([
                    ("red".into(), level(r)?),
                    ("green".into(), level(g)?),
                    ("blue".into(), level(b)?),
                ])),
            ),
            [rest @ .., "home"] => (rest, None),
            _ => return self.patch.select(&lower, selection),
        };
        let ids = self.patch.select(&sel.join(" "), selection)?;
        let mut changes = Look::new();
        for &id in &ids {
            let params = match &values {
                Some(v) => v.clone(),
                None => self.patch.fixtures[&id].home()?,
            };
            changes.insert(id, params);
        }
        self.apply_manual(changes)?;
        Ok(ids)
    }
    pub fn apply_manual(&mut self, changes: Look) -> Result<()> {
        let mut controlled = BTreeSet::new();
        for t in self.timelines.iter().filter(|t| t.playing) {
            self.visit(t, t.position, 0, &mut |id, p, _| {
                controlled.insert((id, p.to_string()));
            });
        }
        for (&id, params) in &changes {
            for p in params.keys() {
                if !self.base.get(&id).ok_or("Channel missing")?.contains_key(p) {
                    return Err(format!("Channel {id} has no {p}"));
                }
                if controlled.contains(&(id, p.clone())) {
                    return Err("Pause timeline before editing".into());
                }
            }
        }
        for (id, values) in changes {
            self.manual.entry(id).or_default().extend(values);
        }
        Ok(())
    }
}
