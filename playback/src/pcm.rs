//! Stereo playout clocked by the device. Keep a small reserve for bursty
//! browser delivery. Slowly track clock drift without splicing whole packets.
use std::collections::VecDeque;
#[cfg(test)]
const MS: usize = 48;
#[cfg(test)]
const TARGET: usize = 60 * MS;

type Frame = [i16; 2];
#[derive(Default)]
pub struct Queue {
    samples: VecDeque<Frame>,
    ms: usize,
    phase: f64,
    fill: f64,
    ready: bool,
    last: Frame,
    fade: usize,
    pub underruns: u64,
    pub overruns: u64,
}
impl Queue {
    pub fn new(rate: u32) -> Self {
        let ms = (rate / 1000) as usize;
        Self {
            ms,
            samples: VecDeque::with_capacity(160 * ms),
            ..Default::default()
        }
    }

    pub fn push(&mut self, data: &[u8]) {
        self.samples.extend(data.as_chunks::<4>().0.iter().map(|v| {
            [
                i16::from_le_bytes([v[0], v[1]]),
                i16::from_le_bytes([v[2], v[3]]),
            ]
        }));
        if self.samples.len() > 140 * self.ms {
            self.overruns += 1;
            self.samples.drain(..self.samples.len() - 60 * self.ms);
            self.phase = 0.;
            self.fill = 0.;
            self.fade = 3 * self.ms;
        }
    }
    pub fn buffered_ms(&self) -> usize {
        self.samples.len() / self.ms
    }
    pub fn render(&mut self, out: &mut [u8]) {
        if !self.ready && self.samples.len() >= 60 * self.ms {
            self.ready = true;
            self.fade = 3 * self.ms;
            self.phase = 0.;
            self.fill = 0.;
        }
        // Smooth across 20 ms arrivals. Correct at most 0.2% for sustained
        // differences in the browser and device clocks. Leave short jitter alone.
        let error = self.samples.len() as f64 / self.ms as f64 - 55.;
        if self.ready {
            self.fill += 0.01 * (error - self.fill);
        }
        let step = 1. + self.fill.signum() * ((self.fill.abs() - 5.).max(0.) * 0.00015).min(0.002);
        for frame in out.as_chunks_mut::<4>().0 {
            if self.ready && self.samples.len() < 2 {
                self.ready = false;
                self.underruns += 1;
                self.fade = 3 * self.ms;
                self.samples.clear();
            }
            let mut next = [0; 2];
            if self.ready {
                let a = self.samples[0];
                let b = self.samples[1];
                for ch in 0..2 {
                    next[ch] =
                        (a[ch] as f64 + (b[ch] as f64 - a[ch] as f64) * self.phase).round() as i16;
                }
                self.phase += step;
                while self.phase >= 1. {
                    self.samples.pop_front();
                    self.phase -= 1.;
                }
            }
            if self.fade > 0 {
                for (value, prev) in next.iter_mut().zip(self.last) {
                    *value =
                        (prev as i32 + (*value as i32 - prev as i32) / self.fade as i32) as i16;
                }
                self.fade -= 1;
            }
            frame[..2].copy_from_slice(&next[0].to_le_bytes());
            frame[2..].copy_from_slice(&next[1].to_le_bytes());
            self.last = next;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bursty_delivery_and_drift() {
        for ppm in [-600, 0, 600] {
            let mut q = Queue::new(48000);
            let mut at = 0i64;
            let mut block = [0; 1920];
            for i in 0..6000 {
                // Two packets arrive together every 40 ms with alternating delays.
                if i % 2 == 0 {
                    while at <= i * 1_000_000 {
                        q.push(&[1, 2, 3, 4].repeat(960));
                        at += 2_000_000 + ppm * 2;
                    }
                }
                q.render(&mut block);
                if i > 12 {
                    assert!(block.as_chunks::<4>().0.iter().all(|s| *s == [1, 2, 3, 4]));
                }
            }
            assert_eq!((q.underruns, q.overruns), (0, 0));
        }
    }
    #[test]
    fn normal_playout_stays_within_one_packet_of_target() {
        let mut q = Queue::new(48000);
        let mut block = [0; 1920];
        for tick in 0..500 {
            if tick % 2 == 0 {
                q.push(&[0; 3840]);
            }
            q.render(&mut block);
            if tick >= 4 {
                assert!((40..=50).contains(&q.buffered_ms()));
            }
        }
        assert_eq!((q.underruns, q.overruns), (0, 0));
    }
    #[test]
    fn double_rate_retains_stereo_and_packet_timing() {
        let mut q = Queue::new(96000);
        let mut block = [0; 3840];
        for tick in 0..100 {
            if tick % 2 == 0 {
                q.push(&[32, 11, 1, 90].repeat(1920));
            }
            q.render(&mut block);
            if tick > 5 {
                assert!((40..=50).contains(&q.buffered_ms()));
                assert!(
                    block
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .all(|s| *s == [32, 11, 1, 90])
                );
            }
        }
        assert_eq!((q.underruns, q.overruns), (0, 0));
    }
    #[test]
    fn fades_to_silence_and_reprimes() {
        let mut q = Queue::new(48000);
        let mut block = [0; 1920];
        q.push(&[0, 64, 0, 192].repeat(TARGET));
        for _ in 0..5 {
            q.render(&mut block);
        }
        assert_eq!(q.last, [16384, -16384]);
        for _ in 0..2 {
            q.render(&mut block);
        }
        assert_eq!(q.last, [0, 0]);
        assert_eq!(q.underruns, 1);
        q.push(&[0, 64, 0, 192].repeat(TARGET));
        q.render(&mut block);
        assert!(i16::from_le_bytes([block[0], block[1]]) < 200);
        assert_eq!(q.last, [16384, -16384]);
    }
}
