//! One writer owns the running transport. Desk edits replace a single pending
//! program. Neither a slow reader nor a stalled publisher can block a tick.
use super::*;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

pub(super) struct Program {
    pub desk: Desk,
    pub source: Arc<Show>,
}

pub(super) struct Sample {
    pub source: Arc<Show>,
    pub at: Instant,
    pub rev: u64,
    pub jump: u64,
    pub allowed: bool,
    pub clocks: Vec<(f64, bool, Resting)>,
    elapsed: Vec<f64>,
    timing: Timing,
    frames: u64,
    status: String,
    locate: Option<ActiveLocate>,
    frame: Option<Arc<Frame>>,
}

impl Program {
    pub fn sample(&self) -> Arc<Sample> {
        let d = &self.desk;
        Arc::new(Sample {
            source: self.source.clone(),
            at: d.at,
            rev: d.rev,
            jump: d.jump,
            allowed: !d.sandbox,
            clocks: d
                .show
                .timelines
                .iter()
                .map(|t| (t.position, t.playing, t.resting))
                .collect(),
            elapsed: d.show.calls.iter().map(|c| c.elapsed).collect(),
            timing: d.timing.clone(),
            frames: d.frames,
            status: d.status.clone(),
            locate: d.locate.clone(),
            frame: d.cache.clone(),
        })
    }
}

pub(super) struct Bus {
    pending: Mutex<Option<Program>>,
    latest: Mutex<Arc<Sample>>,
    permit: AtomicU64,
    pub exiting: AtomicBool,
    duration: Vec<AtomicU64>,
}
impl Bus {
    pub fn new(program: &Program) -> Self {
        Self {
            pending: Mutex::new(None),
            latest: Mutex::new(program.sample()),
            permit: AtomicU64::new(0),
            exiting: AtomicBool::new(false),
            duration: program.desk.obs.iter().map(|_| AtomicU64::new(0)).collect(),
        }
    }
    pub fn sample(&self) -> Arc<Sample> {
        self.latest.lock().unwrap().clone()
    }
    pub fn stop(&self) {
        self.permit.store(0, Ordering::Release)
    }
    pub fn shutdown(&self) {
        self.stop();
        self.exiting.store(true, Ordering::Release)
    }
    pub fn authorize(&self, epoch: u64) {
        self.permit.store(epoch, Ordering::Release)
    }
    pub fn permitted(&self, epoch: u64) -> bool {
        epoch != 0 && self.permit.load(Ordering::Acquire) == epoch
    }
    pub fn fault(&self, epoch: u64) {
        let _ = self
            .permit
            .compare_exchange(epoch, 0, Ordering::AcqRel, Ordering::Acquire);
    }
    pub fn duration(&self, device: usize, seconds: f64) {
        self.duration[device].store(seconds.to_bits(), Ordering::Release)
    }
    pub fn publish(&self, d: &mut Desk) {
        for (device, link) in d.obs.iter().enumerate() {
            self.duration(device, link.duration);
        }
        let program = d.program();
        let previous = self.pending.lock().unwrap().replace(program);
        drop(previous);
    }
    pub fn receive(&self, current: &mut Program) {
        if let Some(mut next) = self.pending.try_lock().ok().and_then(|mut p| p.take()) {
            next.desk.timing = std::mem::take(&mut current.desk.timing);
            next.desk.frames = current.desk.frames;
            *current = next;
        }
        for (link, value) in current.desk.obs.iter_mut().zip(&self.duration) {
            link.duration = f64::from_bits(value.load(Ordering::Acquire));
        }
    }
    pub fn report(&self, current: &Program) {
        let sample = current.sample();
        if let Ok(mut slot) = self.latest.try_lock() {
            let old = std::mem::replace(&mut *slot, sample);
            drop(slot);
            drop(old);
        }
    }
}
impl Desk {
    pub(super) fn program(&mut self) -> Program {
        // Prepare mutable evaluation data on the editing side. Undo history
        // and browser caches never cross the handoff.
        let source = self.programming();
        let desk = Desk {
            show: self.show.clone(),
            at: self.at,
            rev: self.rev,
            epoch: self.epoch,
            jump: self.jump,
            armed: self.armed,
            sandbox: self.sandbox,
            release_id: self.release_id,
            preview: self.preview.clone(),
            locate: self.locate.clone(),
            obs: self.obs.clone(),
            status: self.status.clone(),
            name: String::new(),
            last: String::new(),
            recovery: false,
            shutting_down: false,
            generation: 0,
            frames: 0,
            timing: Timing::default(),
            cache: None,
            revision_snapshot: None,
            undo: vec![],
            redo: vec![],
        };
        Program { desk, source }
    }
    pub(super) fn sync_live(&mut self, bus: &Bus) {
        let s = bus.sample();
        self.timing = s.timing.clone();
        self.frames = s.frames;
        if self.armed && !bus.permitted(self.epoch) {
            self.armed = false
        }
        if self.rev != s.rev || self.at >= s.at {
            return;
        }
        self.status = s.status.clone();
        self.at = s.at;
        let moving = self.show.advancing() || self.locate.is_some();
        for (t, &(position, playing, resting)) in self.show.timelines.iter_mut().zip(&s.clocks) {
            t.position = position;
            t.playing = playing;
            t.resting = resting;
        }
        for (call, &elapsed) in self.show.calls.iter_mut().zip(&s.elapsed) {
            call.elapsed = elapsed
        }
        self.locate = s.locate.clone();
        if moving {
            self.cache = s.frame.clone();
            if self.cache.is_some() {
                self.generation += 1
            }
        }
    }
}
