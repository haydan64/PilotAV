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
pub struct EffectPreset {
    pub name: String,
    pub layers: Vec<Effect>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub enum EffectOrder {
    #[default]
    Forward,
    Reverse,
    #[serde(rename = "Center out")]
    CenterOut,
    #[serde(rename = "Edges in")]
    EdgesIn,
    #[serde(rename = "Mirror out")]
    MirrorOut,
    #[serde(rename = "Mirror in")]
    MirrorIn,
}

impl EffectOrder {
    // Mirror the second half a half-cycle away from its partner, even at
    // zero spread. An odd center fixture stays in the first half.
    fn delay(&self, i: usize, count: usize, spread: f64) -> f64 {
        let edge = i.min(count - 1 - i);
        let pairs = count.div_ceil(2);
        let fraction = match self {
            Self::Forward => i as f64 / count as f64,
            Self::Reverse => (count - 1 - i) as f64 / count as f64,
            Self::CenterOut | Self::MirrorOut => (pairs - 1 - edge) as f64 / pairs as f64,
            Self::EdgesIn | Self::MirrorIn => edge as f64 / pairs as f64,
        };
        let mirrored = i >= pairs && matches!(self, Self::MirrorIn | Self::MirrorOut);
        fraction * spread + if mirrored { 180. } else { 0. }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Effect {
    /// A linked instance keeps its clip window and source time. Its layers
    /// always come from the current show, including after timeline undo.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linked: Option<u32>,
    pub source_offset: f64,
    #[serde(default)]
    pub spread: f64,
    #[serde(default)]
    pub order: EffectOrder,
    pub preset: String,
    pub param: String,
    pub low: f64,
    pub high: f64,
    pub frequency: f64,
    pub phase: f64,
    #[serde(default)]
    pub start: f64,
    // None means this effect fills its host clip, including extensions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<f64>,
}
impl Effect {
    fn varies_by_member(&self) -> bool {
        self.linked.is_some()
            || self.spread != 0.
            || matches!(self.order, EffectOrder::MirrorIn | EffectOrder::MirrorOut)
    }

    fn advance_source(&mut self, seconds: f64) {
        if self.linked.is_some() {
            self.source_offset += seconds;
        } else {
            self.phase += seconds * self.frequency * 360.;
        }
    }

    pub fn channels(&self) -> Vec<&str> {
        match self.preset.as_str() {
            "Rainbow" | "Color sweep" | "Sunset" | "Aurora" => vec!["red", "green", "blue"],
            "White bloom" => vec!["red", "green", "blue", "white"],
            "Circle" | "Figure eight" | "Diagonal sweep" => vec!["pan", "tilt"],
            "Lens breathe" | "Zoom counterfocus" => vec!["zoom", "focus"],
            "Pan sweep" => vec!["pan"],
            "Tilt sweep" => vec!["tilt"],
            "Pulse" | "Strobe" | "Sine" | "Triangle" | "Sawtooth" | "Chase" | "Flicker" => {
                vec![&self.param]
            }
            _ => vec![],
        }
    }
    fn valid(&self) -> bool {
        self.linked.is_none()
            && !self.channels().is_empty()
            && (0.01..=10.).contains(&self.frequency)
            && (0.0..=100.).contains(&self.low)
            && (self.low..=100.).contains(&self.high)
            && (0.0..=720.).contains(&self.spread)
            && self.phase.is_finite()
            && self.length.is_none_or(|d| d > 0.)
    }

    fn evaluate(&self, local: f64, out: &mut Values, member: usize, count: usize) {
        let dt = local - self.start;
        if self.length.is_some_and(|length| dt < 0. || dt >= length) {
            return;
        }
        // Stagger only the oscillator. All members share the same clip window.
        let delay = self.order.delay(member, count, self.spread);
        // Normalize periodic phases just like individually authored fixtures
        // before sampling. Flicker uses the whole cycle number as its seed.
        let phase = self.phase - delay;
        let phase = if self.preset == "Flicker" {
            phase
        } else {
            phase.rem_euclid(360.)
        };
        let cycle = dt * self.frequency + phase / 360.;
        let u = cycle.rem_euclid(1.);
        let wave = |x: f64| 0.5 - 0.5 * (std::f64::consts::TAU * x).cos();
        for (i, p) in self.channels().into_iter().enumerate() {
            let a = match self.preset.as_str() {
                "Rainbow" => {
                    (((u - i as f64 / 3.).rem_euclid(1.) * 6. - 3.).abs() - 1.).clamp(0., 1.)
                }
                "Color sweep" => [wave(u), 0., 1. - wave(u)][i],
                "Sunset" => [1., 0.15 + 0.45 * wave(u), 0.35 * (1. - wave(u))][i],
                "Aurora" => [0.35 * wave(u), wave(u + 0.25), 1. - 0.5 * wave(u)][i],
                "White bloom" => [wave(u), 0.6 * wave(u), 0.25 * wave(u), wave(u).powi(4)][i],
                "Circle" => wave(u + i as f64 / 4.),
                "Figure eight" => [wave(u), wave(2. * u + 0.25)][i],
                "Diagonal sweep" | "Zoom counterfocus" => [wave(u), 1. - wave(u)][i],
                "Lens breathe" => [wave(u), 0.25 + 0.5 * wave(u)][i],
                "Chase" => f64::from(u < 0.25),
                "Strobe" => f64::from(u < 0.5),
                "Pulse" => wave(u).powi(3),
                "Triangle" => 1. - (u * 2. - 1.).abs(),
                "Sawtooth" => u,
                "Flicker" => (((cycle.floor() + 1.) * 12.9898).sin() * 43758.5453).rem_euclid(1.),
                _ => wave(u),
            };
            out.insert(p.to_owned(), self.low + (self.high - self.low) * a);
        }
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Transition {
    #[serde(default)]
    pub enter: f64,
    #[serde(default)]
    pub exit: f64,
    #[serde(default)]
    pub cross: bool,
    #[serde(default)]
    pub smooth: bool,
}
impl Transition {
    fn empty(&self) -> bool {
        self.enter == 0. && self.exit == 0.
    }
    fn weight(&self, dt: f64, length: f64) -> f64 {
        let mut w: f64 = 1.;
        if self.enter > 0. {
            w = w.min(dt / self.enter)
        }
        if self.exit > 0. {
            w = w.min((length - dt) / self.exit)
        }
        if self.smooth {
            w * w * (3. - 2. * w)
        } else {
            w
        }
    }
}
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Clip {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<Effect>,
    #[serde(default, skip_serializing_if = "Transition::empty")]
    pub transition: Transition,
    pub start: f64,
    pub length: f64,
    pub offset: f64,
    pub keys: Map<String, Vec<Key>>,
}
impl Clip {
    fn values(
        &self,
        local: f64,
        member: usize,
        count: usize,
        library: &Map<u32, EffectPreset>,
    ) -> Values {
        let mut values = self
            .keys
            .iter()
            .filter_map(|(p, keys)| sample(keys, local).map(|v| (p.clone(), v)))
            .collect();
        for effect in &self.effects {
            if let Some(id) = effect.linked {
                let dt = local - effect.start;
                if effect.length.is_some_and(|length| dt < 0. || dt >= length) {
                    continue;
                }
                if let Some(preset) = library.get(&id) {
                    for layer in &preset.layers {
                        layer.evaluate(dt + effect.source_offset, &mut values, member, count);
                    }
                }
            } else {
                effect.evaluate(local, &mut values, member, count)
            }
        }
        values
    }
    pub fn end(&self) -> f64 {
        self.start + self.length
    }
    pub fn slice(&self, start: f64, end: f64) -> Self {
        Self {
            start,
            length: end - start,
            offset: self.offset + start - self.start,
            keys: self.keys.clone(),
            effects: self.effects.clone(),
            transition: Transition {
                enter: if start == self.start {
                    self.transition.enter
                } else {
                    0.
                },
                exit: if end == self.end() {
                    self.transition.exit
                } else {
                    0.
                },
                ..self.transition.clone()
            },
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Track {
    pub target: String,
    pub clips: Vec<Clip>,
}
impl Track {
    /// Paint in source time. Fold intersecting clips into a single host;
    /// preserve keys outside the stroke and leave merely touching clips alone.
    pub fn paint(&mut self, brush: Clip) {
        let first = self.clips.partition_point(|c| c.end() <= brush.start);
        let last = self.clips.partition_point(|c| c.start < brush.end());
        if first >= last {
            self.clips.insert(first, brush);
            return;
        }
        let start = brush.start.min(self.clips[first].start);
        let end = brush.end().max(self.clips[last - 1].end());
        let offset = self.clips[first..last]
            .iter()
            .map(|c| c.offset - (c.start - start))
            .fold(0., f64::max);
        let mut merged = Clip {
            start,
            length: end - start,
            offset,
            ..Default::default()
        };
        merged.transition = self.clips[first].transition.clone();
        merged.transition.exit = self.clips[last - 1].transition.exit;
        for c in self.clips.drain(first..last) {
            let shift = offset + (c.start - start) - c.offset;
            for (p, keys) in c.keys {
                let dst = merged.keys.entry(p).or_default();
                if last - first > 1 {
                    dst.retain(|k| k.time < offset + c.start - start);
                }
                if last - first > 1
                    && !keys.iter().any(|k| k.time == c.offset)
                    && let Some(value) = sample(&keys, c.offset)
                {
                    dst.push(Key {
                        time: offset + (c.start - start),
                        value,
                        curve: Curve::Linear,
                    });
                }
                for mut k in keys {
                    if last - first > 1 && (k.time < c.offset || k.time > c.offset + c.length) {
                        continue;
                    }
                    k.time = (k.time + shift).max(0.);
                    dst.push(k);
                }
            }
            for mut e in c.effects {
                if e.length.is_none() && (start != c.start || end > c.start + c.length) {
                    e.length = Some(c.length);
                    e.advance_source(c.offset);
                    e.start = c.offset;
                }
                e.start += shift;
                merged.effects.push(e);
            }
        }
        let from = offset + (brush.start - start);
        for (p, keys) in brush.keys {
            let dst = merged.keys.entry(p).or_default();
            for mut key in keys {
                key.time += from;
                dst.retain(|old| (old.time - key.time).abs() > 1e-9);
                dst.push(key);
            }
            dst.sort_by(|a, b| a.time.total_cmp(&b.time));
        }
        for mut e in brush.effects {
            e.start = from;
            e.advance_source(brush.offset);
            if start != brush.start || end != brush.start + brush.length {
                e.length = Some(brush.length);
            }
            merged.effects.push(e);
        }
        self.clips.insert(first, merged);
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
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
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
#[derive(Clone, Serialize, Deserialize)]
pub struct MediaClip {
    pub hash: String,
    pub name: String,
    pub output: String,
    pub start: f64,
    pub offset: f64,
    pub length: f64,
    pub volume: f64,
    pub opacity: f64,
    pub fade_in: f64,
    pub fade_out: f64,
    pub audio_only: bool,
}
impl MediaClip {
    pub fn valid(&self) -> bool {
        self.hash.len() == 64
            && self
                .hash
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            && !self.name.trim().is_empty()
            && self.name.len() <= 512
            && !self.output.is_empty()
            && self.output.len() <= 64
            && [
                self.start,
                self.offset,
                self.length,
                self.fade_in,
                self.fade_out,
            ]
            .into_iter()
            .all(|x| (0.0..=604800.).contains(&x))
            && self.length > 0.
            && self.fade_in + self.fade_out <= self.length + 1e-8
            && (0.0..=1.).contains(&self.volume)
            && (0.0..=1.).contains(&self.opacity)
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct PlaybackTrack {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub clips: Vec<MediaClip>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Timeline {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub playback: Vec<PlaybackTrack>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media: Vec<MediaClip>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub master: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub obs_track: Option<ObsTrack>,
    pub name: String,
    pub position: f64,
    #[serde(skip)]
    pub playing: bool,
    #[serde(skip)]
    pub resting: Resting,
    pub tracks: Vec<Track>,
    pub markers: Vec<Marker>,
}
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub enum Resting {
    #[default]
    Released,
    Holding,
    Stopped,
}
impl Timeline {
    pub fn pause(&mut self) {
        if self.playing {
            self.playing = false;
            self.resting = Resting::Holding;
        }
    }
    pub fn release(&mut self, rewind: bool) {
        self.playing = false;
        self.resting = if rewind {
            self.position = 0.;
            Resting::Stopped
        } else {
            Resting::Released
        };
    }
    pub fn state(&self) -> &'static str {
        if self.playing {
            return "Playing";
        }
        match self.resting {
            Resting::Holding => "Holding",
            Resting::Stopped => "Stopped",
            Resting::Released => "Released",
        }
    }
    pub fn media_clips(&self) -> impl Iterator<Item = &MediaClip> {
        self.media
            .iter()
            .chain(self.playback.iter().flat_map(|track| &track.clips))
    }
    fn end_with_media(&self, media_end: f64) -> f64 {
        self.tracks
            .iter()
            .filter_map(|t| t.clips.last())
            .map(Clip::end)
            .chain(self.media_clips().map(|c| c.start + c.length))
            .fold(media_end, f64::max)
            .max(self.markers.last().map_or(0., |m| m.time))
    }
    /// Limit a remote renderer's clock extrapolation to the next hold or
    /// loop. Position comes from the worker, not the programming snapshot.
    pub fn projection_boundary(&self, position: f64) -> Option<(f64, Option<f64>)> {
        let mut i = self.markers.partition_point(|m| m.time <= position);
        loop {
            let next = self.markers.get(i);
            if i > 0 && self.markers[i - 1].repeat {
                let start = self.markers[i - 1].time;
                let end = match next {
                    Some(m) => m.time,
                    None if self.obs_track.is_none() => self.end_with_media(0.),
                    // OBS duration is local runtime information.
                    None => return None,
                };
                if end > start && position < end {
                    return Some((end, Some(start)));
                }
            }
            let m = next?;
            if m.pause {
                return Some((m.time, None));
            }
            i += 1;
        }
    }
    pub fn advance(&mut self, dt: f64, next: bool) {
        self.advance_to(dt, next, 0., self.master);
    }
    fn advance_to(&mut self, dt: f64, next: bool, media_end: f64, main: bool) {
        let i = self.markers.partition_point(|m| m.time <= self.position);
        if next {
            // At a hold, GO starts this cue's segment instead of skipping it.
            if !self.playing && i > 0 && self.markers[i - 1].time == self.position {
                self.playing = true;
                return;
            }
            if let Some(m) = self.markers.get(i) {
                self.position = m.time;
                self.resting = Resting::Holding;
                self.playing = !m.pause
            } else {
                self.pause()
            }
            return;
        }
        if !self.playing {
            return;
        }
        let end = self.end_with_media(media_end);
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
            } else if main && i == self.markers.len() {
                // Content bounds release fixture ownership, never the master clock.
                // A configured final-segment loop above still uses the finite end.
                self.position = target;
                break;
            } else if i == self.markers.len() || self.markers[i].pause {
                self.position = boundary;
                if i == self.markers.len() {
                    self.release(false)
                } else {
                    self.pause()
                }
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
/// Label numbering is handled by the console. Frames on the wire are always
/// contiguous ordinals, including when a drop-frame label skips numbers.
#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum FrameRate {
    #[serde(rename = "23.976")]
    FilmNtsc,
    #[serde(rename = "24")]
    Film,
    #[serde(rename = "25")]
    Pal,
    #[serde(rename = "29.97")]
    Ntsc,
    #[serde(rename = "29.97 DF")]
    NtscDrop,
    #[default]
    #[serde(rename = "30")]
    Thirty,
    #[serde(rename = "50")]
    Fifty,
    #[serde(rename = "59.94")]
    DoubleNtsc,
    #[serde(rename = "59.94 DF")]
    DoubleNtscDrop,
    #[serde(rename = "60")]
    Sixty,
}
impl FrameRate {
    fn is_default(&self) -> bool {
        *self == Self::Thirty
    }
    pub fn seconds(self, frame: u64) -> f64 {
        let (num, den) = match self {
            Self::FilmNtsc => (24000, 1001),
            Self::Film => (24, 1),
            Self::Pal => (25, 1),
            Self::Ntsc | Self::NtscDrop => (30000, 1001),
            Self::Thirty => (30, 1),
            Self::Fifty => (50, 1),
            Self::DoubleNtsc | Self::DoubleNtscDrop => (60000, 1001),
            Self::Sixty => (60, 1),
        };
        frame as f64 * f64::from(den) / f64::from(num)
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Show {
    #[serde(default, skip_serializing_if = "FrameRate::is_default")]
    pub frame_rate: FrameRate,
    #[serde(default)]
    pub lighting: LightingSettings,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub effect_presets: Map<u32, EffectPreset>,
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
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LightingSettings {
    pub priority: Option<u8>,
    pub overrides: Map<u16, u8>,
    pub disabled: BTreeSet<u16>,
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub pap: Map<u16, Vec<u8>>,
}
impl LightingSettings {
    pub fn effective(&self, universe: u16, fallback: u8) -> u8 {
        self.overrides
            .get(&universe)
            .copied()
            .or(self.priority)
            .unwrap_or(fallback)
    }
}
pub type Owners = Map<u32, Map<String, String>>;
impl Show {
    pub fn validate(&self) -> Result<()> {
        self.patch.validate()?;
        let settings = &self.lighting;
        if settings.priority.is_some_and(|v| v > 200)
            || settings.overrides.values().any(|v| *v > 200)
            || settings
                .overrides
                .keys()
                .chain(&settings.disabled)
                .chain(settings.pap.keys())
                .any(|u| !(1..=63999).contains(u))
        {
            return Err("Use output universes 1-63999 and priorities 0-200".into());
        }
        if settings
            .pap
            .values()
            .any(|slots| slots.len() != 512 || slots.iter().any(|v| *v > 200))
        {
            return Err("Per-address priority requires 512 values in 0-200".into());
        }
        for (&id, preset) in &self.effect_presets {
            if id == 0
                || preset.name.trim().is_empty()
                || preset.name.chars().count() > 80
                || !(1..=16).contains(&preset.layers.len())
                || preset.layers.iter().any(|fx| {
                    !fx.valid()
                        || fx.start != 0.
                        || fx.length.is_some()
                        || fx.param.trim().is_empty()
                        || fx.param.len() > 80
                })
            {
                return Err("Check effect number, name, layers, rate and levels".into());
            }
        }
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
        if self.timelines.iter().filter(|t| t.master).count() > 1 {
            return Err("Only one main timeline can provide timecode".into());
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
            let mut receivers = BTreeSet::new();
            if t.playback.len() > 128
                || t.playback.iter().any(|tr| {
                    tr.name.trim().is_empty()
                        || tr.name.len() > 256
                        || tr.id.is_empty()
                        || tr.id.len() > 64
                        || !receivers.insert(&tr.id)
                })
            {
                return Err("Choose a different Playback Engine for each track".into());
            }
            if t.playback.iter().any(|tr| {
                tr.clips
                    .windows(2)
                    .any(|pair| pair[0].start + pair[0].length > pair[1].start + 1e-8)
            }) {
                return Err(
                    "Clips overlap on this Playback Engine. Choose an empty time or trim the clip."
                        .into(),
                );
            }
            if t.media_clips().count() > 512 || t.media_clips().any(|c| !c.valid()) {
                return Err("Invalid media clip, fade, level or output".into());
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
                if self.timelines.iter().any(|child| {
                    child.master && track.target.strip_prefix('@') == Some(&child.name)
                }) {
                    return Err("The main timeline cannot be embedded".into());
                }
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
                    if c.transition.enter < 0. || c.transition.exit < 0. {
                        return Err("Negative transition time".into());
                    }
                    for e in &c.effects {
                        let layers = if let Some(id) = e.linked {
                            if e.length.is_some_and(|n| n <= 0.) || !e.source_offset.is_finite() {
                                return Err("Invalid linked effect timing".into());
                            }
                            &self
                                .effect_presets
                                .get(&id)
                                .ok_or("Linked effect missing or still in use")?
                                .layers[..]
                        } else {
                            std::slice::from_ref(e)
                        };
                        for layer in layers {
                            if !layer.valid()
                                || layer
                                    .channels()
                                    .iter()
                                    .any(|p| !ids.iter().any(|id| self.base[id].contains_key(*p)))
                            {
                                return Err(format!(
                                    "Check effect parameters and support on {}",
                                    track.target
                                ));
                            }
                        }
                    }
                    if nested != (c.keys.is_empty() && c.effects.is_empty()) {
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
    fn visit(
        &self,
        t: &Timeline,
        time: f64,
        depth: usize,
        apply: &mut impl FnMut(u32, &str, f64, f64),
    ) {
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
            // The patch validator already proved group members are unique
            // and patched. Borrow their pick order on the common group path.
            let resolved;
            let group = tr.target.split_once(' ').and_then(|(prefix, number)| {
                if !prefix.eq_ignore_ascii_case("group") {
                    return None;
                }
                self.patch.groups.get(&number.parse::<u32>().ok()?)
            });
            let ids = if let Some(members) = group {
                members
            } else {
                let Ok(selected) = self.patch.select(&tr.target, &[]) else {
                    continue;
                };
                resolved = selected;
                &resolved
            };
            let sample = |member| {
                let mut values = c.values(local, member, ids.len(), &self.effect_presets);
                let weight = c.transition.weight(time - c.start, c.length);
                let mut tails = Values::new();
                let mut exiting = Values::new();
                if c.transition.cross && time < c.start + c.transition.enter && i > 0 {
                    let prev = &tr.clips[i - 1];
                    if (prev.end() - c.start).abs() < 1e-6 {
                        for (p, from) in prev.values(
                            prev.offset + prev.length - 1e-9,
                            member,
                            ids.len(),
                            &self.effect_presets,
                        ) {
                            if let Some(to) = values.remove(&p) {
                                tails.insert(p, (to - from) * weight + from);
                            } else {
                                exiting.insert(p, from);
                            }
                        }
                    }
                }
                (values, tails, exiting, weight)
            };
            let staggered = c.effects.iter().any(Effect::varies_by_member)
                || (c.transition.cross
                    && i > 0
                    && tr.clips[i - 1].effects.iter().any(Effect::varies_by_member));
            let mut frame = sample(0);
            for (member, &id) in ids.iter().enumerate() {
                if staggered && member != 0 {
                    frame = sample(member);
                }
                let (values, tails, exiting, weight) = &frame;
                let weight = *weight;
                for (p, v) in values {
                    apply(id, p, *v, weight)
                }
                for (p, v) in exiting {
                    apply(id, p, *v, 1. - weight)
                }
                for (p, v) in tails {
                    apply(id, p, *v, 1.)
                }
            }
        }
    }
    pub fn evaluate(&self) -> (Look, Owners) {
        self.evaluate_with_preview(None)
    }
    /// Temporary lighting output only. The timeline clock, OBS and recorded snapshots
    /// remain independent of a paused look.
    pub fn evaluate_with_preview(&self, preview: Option<&str>) -> (Look, Owners) {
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
        for t in self.timelines.iter().rev().filter(|t| {
            t.playing || t.resting == Resting::Holding || Some(t.name.as_str()) == preview
        }) {
            self.visit(t, t.position, 0, &mut |id, p, value, weight| {
                if let Some(x) = v.get_mut(&id).and_then(|f| f.get_mut(p)) {
                    *x += (value - *x) * weight;
                    owners.entry(id).or_default().insert(
                        p.into(),
                        if t.playing || t.resting == Resting::Holding {
                            t.name.clone()
                        } else {
                            format!("Preview · {}", t.name)
                        },
                    );
                }
            });
        }
        (v, owners)
    }
    /// A parent can reach the edited clip on a later tick. Treat its entire
    /// nested graph as live even while the playhead is outside the embed.
    pub fn on_stage(&self, index: usize, preview: Option<&str>) -> bool {
        let Some(target) = self.timelines.get(index) else {
            return true;
        };
        let mut seen = BTreeSet::new();
        let mut pending: Vec<_> = self
            .timelines
            .iter()
            .filter(|t| {
                t.playing || t.resting == Resting::Holding || Some(t.name.as_str()) == preview
            })
            .collect();
        while let Some(t) = pending.pop() {
            if t.name == target.name {
                return true;
            }
            if seen.insert(&t.name) {
                for tr in &t.tracks {
                    if let Some(name) = tr.target.strip_prefix('@')
                        && let Some(child) = self.timelines.iter().find(|x| x.name == name)
                    {
                        pending.push(child);
                    }
                }
            }
        }
        false
    }
    pub fn main_index(&self) -> Option<usize> {
        self.timelines.iter().position(|t| t.master).or_else(|| {
            self.timelines.iter().position(|t| {
                !self.timelines.iter().any(|p| {
                    p.tracks
                        .iter()
                        .any(|tr| tr.target.strip_prefix('@') == Some(t.name.as_str()))
                })
            })
        })
    }
    /// Resolve a nested scene in its parent's clock. Higher nested tracks
    /// override the parent's OBS lane only while their clip is active.
    pub fn scene_at<'a>(&'a self, t: &'a Timeline, position: f64) -> Option<(&'a SceneClip, f64)> {
        for track in &t.tracks {
            let Some(name) = track.target.strip_prefix('@') else {
                continue;
            };
            let i = track.clips.partition_point(|c| c.end() <= position);
            if let Some(c) = track.clips.get(i).filter(|c| c.start <= position)
                && let Some(child) = self.timelines.iter().find(|t| t.name == name)
                && let Some((scene, start)) = self.scene_at(child, position - c.start + c.offset)
            {
                return Some((scene, c.start - c.offset + start));
            }
        }
        t.obs_track.as_ref()?.active(position).map(|c| (c, c.start))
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
        self.tick_with_outputs(dt, media.into_iter());
    }
    pub fn tick_with_outputs<'a>(
        &mut self,
        dt: f64,
        media: impl Iterator<Item = (&'a str, f64)> + Clone,
    ) {
        for call in &mut self.calls {
            call.elapsed += dt
        }
        // Legacy shows can have an implicit master. Resolve it before borrowing
        // the timelines mutably, just as the timecode transport does.
        let main = self.main_index();
        for (index, t) in self.timelines.iter_mut().enumerate() {
            let end = media
                .clone()
                .filter(|(name, _)| {
                    *name == t.name && t.obs_track.as_ref().is_some_and(|o| !o.clips.is_empty())
                })
                .max_by(|a, b| a.1.total_cmp(&b.1))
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
            t.advance_to(dt, false, end, main == Some(index))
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
        for t in self
            .timelines
            .iter()
            .filter(|t| t.playing || t.resting == Resting::Holding)
        {
            self.visit(t, t.position, 0, &mut |id, p, _, _| {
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

#[test]
fn merged_brush_quarter_cycle() {
    for (preset, expected) in [
        ("Sunset", &["red", "green", "blue"][..]),
        ("Aurora", &["red", "green", "blue"]),
        ("White bloom", &["red", "green", "blue", "white"]),
        ("Figure eight", &["pan", "tilt"]),
        ("Diagonal sweep", &["pan", "tilt"]),
        ("Lens breathe", &["zoom", "focus"]),
        ("Zoom counterfocus", &["zoom", "focus"]),
    ] {
        let fx = Effect {
            linked: None,
            source_offset: 0.,
            spread: 0.,
            order: EffectOrder::Forward,
            preset: preset.into(),
            param: expected.join("/"),
            low: 10.,
            high: 90.,
            frequency: 0.5,
            phase: 0.,
            start: 2.,
            length: Some(3.),
        };
        assert_eq!(fx.channels(), expected);
        let mut out = Values::new();
        fx.evaluate(2.5, &mut out, 0, 1);
        let levels: &[f64] = match preset {
            "Sunset" => &[90., 40., 24.],
            "Aurora" => &[24., 90., 70.],
            "White bloom" => &[50., 34., 20., 15.],
            _ => &[50., 50.],
        };
        for (key, level) in expected.iter().zip(levels) {
            assert!((out[*key] - level).abs() < 1e-8, "{preset} {key}");
        }
        out.clear();
        fx.evaluate(5., &mut out, 0, 1);
        assert!(out.is_empty());
    }
}

#[test]
fn mirrored_fans_and_double_laps() {
    for i in 0..4 {
        for order in [EffectOrder::MirrorIn, EffectOrder::MirrorOut] {
            for spread in [0., 360.] {
                assert_eq!(
                    order.delay(7 - i, 8, spread) - order.delay(i, 8, spread),
                    180.
                );
            }
        }
        assert_eq!(
            EffectOrder::Reverse.delay(i, 8, 720.) - EffectOrder::Reverse.delay(i + 4, 8, 720.),
            360.
        );
    }
}
