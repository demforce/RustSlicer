//! MT19937-64 stream shared by lightning branching and seam sampling.
pub(super) struct Twister {
    words: [u64; 312],
    i: usize,
}
impl Twister {
    pub(super) const fn new(seed: u64) -> Self {
        let mut words = [0; 312];
        words[0] = seed;
        let mut i = 1;
        while i < 312 {
            let x = words[i - 1];
            words[i] = 6364136223846793005_u64
                .wrapping_mul(x ^ (x >> 62))
                .wrapping_add(i as u64);
            i += 1;
        }
        Self { words, i: 0 }
    }
    pub(super) const fn next(&mut self) -> u64 {
        let i = self.i;
        self.i = (i + 1) % 312;
        let q = (self.words[i] & !0x7fff_ffff) | (self.words[self.i] & 0x7fff_ffff);
        let mut x = self.words[(i + 156) % 312]
            ^ (q >> 1)
            ^ if q & 1 == 0 { 0 } else { 0xb5026f5aa96619e9 };
        self.words[i] = x;
        x ^= (x >> 29) & 0x5555555555555555;
        x ^= (x << 17) & 0x71d67fffeda60000;
        x ^= (x << 37) & 0xfff7eee000000000;
        x ^ (x >> 43)
    }
}
