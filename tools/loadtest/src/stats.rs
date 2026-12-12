//! Latency histogram and the weighted action mix. Pure code, unit tested.
use std::time::Duration;

/// Log-spaced buckets, 32 per e-fold (about 3% relative error), covering 1 microsecond to over 1 hour.
const PER_E: f64 = 32.0;
const BUCKETS: usize = 700;

#[derive(Clone)]
pub struct Hist {
    b: Vec<u64>,
    pub count: u64,
    pub max_us: u64,
}

impl Default for Hist {
    fn default() -> Self {
        Hist {
            b: vec![0; BUCKETS],
            count: 0,
            max_us: 0,
        }
    }
}

impl Hist {
    pub fn record(&mut self, d: Duration) {
        let us = (d.as_micros() as u64).max(1);
        let i = (((us as f64).ln() * PER_E) as usize).min(BUCKETS - 1);
        self.b[i] += 1;
        self.count += 1;
        self.max_us = self.max_us.max(us);
    }
    pub fn merge(&mut self, o: &Hist) {
        for (a, b) in self.b.iter_mut().zip(&o.b) {
            *a += b;
        }
        self.count += o.count;
        self.max_us = self.max_us.max(o.max_us);
    }
    /// Percentile `p` in 0..=100, in milliseconds (bucket midpoint, never above the largest value seen).
    pub fn pct_ms(&self, p: f64) -> f64 {
        if self.count == 0 {
            return 0.0;
        }
        let rank = ((p / 100.0) * self.count as f64).ceil().max(1.0) as u64;
        let mut seen = 0;
        for (i, n) in self.b.iter().enumerate() {
            seen += n;
            if seen >= rank {
                let us = ((i as f64 + 0.5) / PER_E).exp();
                return us.min(self.max_us as f64) / 1000.0;
            }
        }
        self.max_us as f64 / 1000.0
    }
}

/// xorshift64*: a tiny deterministic generator, enough for choosing actions and think times.
pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545F4914F6CDD1D)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Picks an index by weight.
pub fn pick(weights: &[u32], r: &mut Rng) -> usize {
    let total: u32 = weights.iter().sum();
    let mut x = r.below(total as usize) as u32;
    for (i, w) in weights.iter().enumerate() {
        if x < *w {
            return i;
        }
        x -= w;
    }
    weights.len() - 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_of_uniform_data_are_close() {
        let mut h = Hist::default();
        for ms in 1..=1000u64 {
            h.record(Duration::from_millis(ms));
        }
        for (p, want) in [(50.0, 500.0), (95.0, 950.0), (99.0, 990.0)] {
            let got = h.pct_ms(p);
            assert!((got - want).abs() / want < 0.04, "p{p}: {got} vs {want}");
        }
        assert_eq!(h.count, 1000);
        assert!(h.pct_ms(100.0) <= 1000.0);
    }

    #[test]
    fn empty_and_single_value() {
        assert_eq!(Hist::default().pct_ms(99.0), 0.0);
        let mut h = Hist::default();
        h.record(Duration::from_millis(40));
        assert!((h.pct_ms(50.0) - 40.0).abs() < 1.5);
    }

    #[test]
    fn merge_adds_counts() {
        let (mut a, mut b) = (Hist::default(), Hist::default());
        a.record(Duration::from_millis(10));
        b.record(Duration::from_millis(900));
        a.merge(&b);
        assert_eq!(a.count, 2);
        assert!(a.pct_ms(100.0) > 800.0);
    }

    #[test]
    fn mix_follows_weights() {
        let w = [70, 20, 10];
        let mut r = Rng(88172645463325252);
        let mut n = [0u32; 3];
        for _ in 0..100_000 {
            n[pick(&w, &mut r)] += 1;
        }
        for (got, want) in n.iter().zip([70_000f64, 20_000.0, 10_000.0]) {
            assert!((*got as f64 - want).abs() / want < 0.05, "{n:?}");
        }
    }

    #[test]
    fn zero_weight_is_never_picked() {
        let mut r = Rng(1);
        assert!((0..10_000).all(|_| pick(&[0, 5, 0], &mut r) == 1));
    }
}
