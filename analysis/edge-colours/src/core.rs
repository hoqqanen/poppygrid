// Core model: cards with 4 coloured edges (T,R,B,L clockwise), 2x2 detection,
// hand statistics, and the largest 2x2-free subset (the "guarantee" number).
use std::collections::HashSet;
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct Rng(pub u64);
impl Rng {
    pub fn new(s: u64) -> Self { let mut r = Rng(s.wrapping_mul(0x2545F4914F6CDD1D) ^ 0x9E3779B97F4A7C15); r.next(); r }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize { (self.next() % n as u64) as usize }
    pub fn f64(&mut self) -> f64 { (self.next() >> 11) as f64 / (1u64 << 53) as f64 }
    pub fn shuffle<T>(&mut self, v: &mut [T]) { for i in (1..v.len()).rev() { let j = self.below(i + 1); v.swap(i, j); } }
}

pub type Card = [u16; 4]; // top, right, bottom, left (clockwise)
pub type Deck = Vec<Card>;

/// rot: allowed orientations (1 = fixed, 2 = 0/180 like rectangular cards, 4 = square cards).
/// chiral: edges are barcodes read clockwise; type c matches only c^1 (a non-palindromic barcode
/// meets its own reversal). Otherwise colour c matches c.
#[derive(Clone, Copy, Debug)]
pub struct Rules { pub rot: usize, pub chiral: bool }

pub fn orients(r: usize) -> &'static [usize] { match r { 1 => &[0], 2 => &[0, 2], _ => &[0, 1, 2, 3] } }
#[inline] fn partner(c: u16, chiral: bool) -> u16 { if chiral { c ^ 1 } else { c } }

pub struct Hg {
    pub n: usize,
    pub t: Vec<u64>,     // t[a,b,c] = set of x with {a,b,c,x} a 2x2
    pub edges: usize,    // number of distinct 4-card sets that form a 2x2
    pub layouts: u64,    // number of distinct layouts (up to rotating the whole grid)
    pub deg: Vec<u32>,   // number of 2x2 sets each card is in
}
impl Hg {
    #[inline] pub fn tr(&self, a: usize, b: usize, c: usize) -> u64 { self.t[(a * self.n + b) * self.n + c] }
    #[inline] pub fn blocked(&self, v: usize, s: &[usize], smask: u64) -> bool {
        for i in 0..s.len() { for j in i + 1..s.len() { if self.tr(s[i], s[j], v) & smask != 0 { return true; } } }
        false
    }
}

pub fn build(deck: &[Card], ru: Rules) -> Hg {
    let n = deck.len();
    assert!(n <= 64);
    let os = orients(ru.rot);
    let r = os.len();
    let m = n * r;
    let w = (m + 63) / 64;
    let mut oe = vec![[0u16; 4]; m];
    for c in 0..n { for (k, &o) in os.iter().enumerate() { let e = deck[c]; let mut x = [0u16; 4]; for i in 0..4 { x[(i + o) % 4] = e[i]; } oe[c * r + k] = x; } }
    let mut hn = vec![0u64; m * w];
    let mut vn = vec![0u64; m * w];
    for a in 0..m { for b in 0..m {
        if a / r == b / r { continue; }
        if partner(oe[a][1], ru.chiral) == oe[b][3] { hn[a * w + b / 64] |= 1 << (b % 64); }
        if partner(oe[a][2], ru.chiral) == oe[b][0] { vn[a * w + b / 64] |= 1 << (b % 64); }
    } }
    let mut set: HashSet<u64> = HashSet::new();
    let mut arr = 0u64;
    let bits = |v: &[u64], i: usize| -> Vec<usize> {
        let mut out = vec![];
        for k in 0..w { let mut x = v[i * w + k]; while x != 0 { out.push(k * 64 + x.trailing_zeros() as usize); x &= x - 1; } }
        out
    };
    for a in 0..m {
        let ca = a / r;
        let hb = bits(&hn, a);
        let vc = bits(&vn, a);
        for &b in &hb { let cb = b / r;
            for &c in &vc { let cc = c / r; if cc == cb { continue; }
                for k in 0..w {
                    let mut x = hn[c * w + k] & vn[b * w + k];
                    while x != 0 {
                        let d = k * 64 + x.trailing_zeros() as usize; x &= x - 1;
                        let cd = d / r;
                        if cd == ca || cd == cb || cd == cc { continue; }
                        arr += 1;
                        set.insert((1u64 << ca) | (1u64 << cb) | (1u64 << cc) | (1u64 << cd));
                    }
                }
            }
        }
    }
    let mut t = vec![0u64; n * n * n];
    let mut deg = vec![0u32; n];
    for &e in &set {
        let mut v = [0usize; 4]; let mut x = e; for i in 0..4 { v[i] = x.trailing_zeros() as usize; x &= x - 1; }
        for i in 0..4 {
            deg[v[i]] += 1;
            let o: Vec<usize> = (0..4).filter(|&j| j != i).map(|j| v[j]).collect();
            let (a, b, c) = (o[0], o[1], o[2]);
            for (p, q, s) in [(a, b, c), (a, c, b), (b, a, c), (b, c, a), (c, a, b), (c, b, a)] { t[(p * n + q) * n + s] |= 1u64 << v[i]; }
        }
    }
    Hg { n, t, edges: set.len(), layouts: arr / r as u64, deg }
}

/// Deal a random permutation; return the hand size at which a 2x2 first exists (n+1 if never).
pub fn stop_time(hg: &Hg, rng: &mut Rng, perm: &mut Vec<usize>) -> usize {
    let n = hg.n;
    rng.shuffle(perm);
    let mut mask = 0u64;
    for k in 0..n {
        let v = perm[k];
        if hg.blocked(v, &perm[..k], mask) { return k + 1; }
        mask |= 1 << v;
    }
    n + 1
}

/// cdf[k] = P(a random k-card hand contains a 2x2), k = 0..=n
pub fn hand_cdf(hg: &Hg, samples: usize, seed: u64) -> Vec<f64> {
    let n = hg.n;
    let mut rng = Rng::new(seed);
    let mut perm: Vec<usize> = (0..n).collect();
    let mut hist = vec![0usize; n + 2];
    for _ in 0..samples { hist[stop_time(hg, &mut rng, &mut perm)] += 1; }
    let mut cdf = vec![0.0; n + 1];
    let mut acc = 0;
    for k in 0..=n { acc += hist[k]; cdf[k] = acc as f64 / samples as f64; }
    cdf
}
pub fn k_at(cdf: &[f64], p: f64) -> usize { cdf.iter().position(|&x| x >= p).unwrap_or(cdf.len()) }

/// Expected number of distinct 2x2 card-sets in a random k-hand (exact, by linearity).
pub fn expected_sets(hg: &Hg, k: usize) -> f64 {
    let n = hg.n as f64; let k = k as f64;
    hg.edges as f64 * (k * (k - 1.0) * (k - 2.0) * (k - 3.0)) / (n * (n - 1.0) * (n - 2.0) * (n - 3.0))
}

/// Largest 2x2-free subset, by iterated local search. Returns (size, mask).
pub fn free_heur(hg: &Hg, iters: usize, rng: &mut Rng) -> (usize, u64) {
    let n = hg.n;
    let mut s: Vec<usize> = vec![];
    let mut mask = 0u64;
    let mut order: Vec<usize> = (0..n).collect();
    let mut best = (0, 0u64);
    let greedy = |s: &mut Vec<usize>, mask: &mut u64, order: &mut Vec<usize>, rng: &mut Rng| {
        rng.shuffle(order);
        for &v in order.iter() { if *mask >> v & 1 == 0 && !hg.blocked(v, s, *mask) { s.push(v); *mask |= 1 << v; } }
    };
    greedy(&mut s, &mut mask, &mut order, rng);
    best = best.max((s.len(), mask));
    for _ in 0..iters {
        let (s0, m0) = (s.clone(), mask);
        // force a random outsider in, evict conflicts, re-greedy
        let outs: Vec<usize> = (0..n).filter(|&v| mask >> v & 1 == 0).collect();
        if outs.is_empty() { break; }
        let v = outs[rng.below(outs.len())];
        s.push(v); mask |= 1 << v;
        loop {
            let mut hit = None;
            'f: for i in 0..s.len() { for j in i + 1..s.len() {
                let (a, b) = (s[i], s[j]); if a == v || b == v { continue; }
                let x = hg.tr(a, b, v) & mask; if x != 0 { hit = Some([a, b, x.trailing_zeros() as usize]); break 'f; }
            } }
            match hit { None => break, Some(h) => { let u = h[rng.below(3)]; s.retain(|&q| q != u); mask &= !(1 << u); } }
        }
        if rng.below(4) == 0 && s.len() > 1 { let i = rng.below(s.len()); if s[i] != v { mask &= !(1 << s[i]); s.swap_remove(i); } }
        greedy(&mut s, &mut mask, &mut order, rng);
        if s.len() > best.0 { best = (s.len(), mask); }
        if s.len() + 1 < s0.len() && rng.below(10) != 0 { s = s0; mask = m0; }
    }
    best
}

/// Exact maximum 2x2-free subset by branch and bound, starting from a known lower bound.
/// Returns (size, proven_optimal).
pub fn free_exact(hg: &Hg, lower: usize, limit: Duration) -> (usize, bool) {
    let n = hg.n;
    let deadline = Instant::now() + limit;
    // dead cards (in no 2x2) are always free
    let dead: Vec<usize> = (0..n).filter(|&v| hg.deg[v] == 0).collect();
    let mut live: Vec<usize> = (0..n).filter(|&v| hg.deg[v] > 0).collect();
    live.sort_by_key(|&v| std::cmp::Reverse(hg.deg[v]));
    let mut cand = 0u64; for &v in &live { cand |= 1 << v; }
    let mut best = lower.saturating_sub(dead.len());
    let mut s: Vec<usize> = vec![];
    let mut nodes = 0u64;
    let mut timed_out = false;
    fn rec(hg: &Hg, live: &[usize], s: &mut Vec<usize>, smask: u64, mut cand: u64, best: &mut usize,
           nodes: &mut u64, deadline: Instant, to: &mut bool) {
        if s.len() > *best { *best = s.len(); }
        *nodes += 1;
        if *nodes % 4096 == 0 && Instant::now() > deadline { *to = true; }
        if *to { return; }
        for &v in live {
            if cand >> v & 1 == 0 { continue; }
            if s.len() + cand.count_ones() as usize <= *best { return; }
            cand &= !(1 << v);
            let mut nc = cand;
            for i in 0..s.len() { for j in i + 1..s.len() { nc &= !hg.tr(s[i], s[j], v); } }
            // also cards completing a 2x2 with v and one pair already handled above; nc ok.
            s.push(v);
            rec(hg, live, s, smask | 1 << v, nc, best, nodes, deadline, to);
            s.pop();
            if *to { return; }
        }
    }
    rec(hg, &live, &mut s, 0, cand, &mut best, &mut nodes, deadline, &mut timed_out);
    (best + dead.len(), !timed_out)
}

// ---------- deck generation ----------

/// A colour-frequency profile for one pool of edge slots: counts[i] = occurrences of colour i.
pub fn uniform_profile(colours: usize, total: usize) -> Vec<usize> {
    (0..colours).map(|i| total / colours + usize::from(i < total % colours)).collect()
}
/// k common colours share the non-rare edges evenly; the rest are rare colours of size f.
pub fn heavy_profile(k: usize, rare_frac: f64, f: usize, total: usize) -> Vec<usize> {
    let rare = ((total as f64 * rare_frac) / f as f64).round() as usize * f;
    let rare = rare.min(total);
    let mut p = if k > 0 { uniform_profile(k, total - rare) } else { vec![] };
    for _ in 0..rare / f { p.push(f); }
    p
}

/// Expand a profile into a list of edge labels (colour ids from `base`, two ids per colour if chiral).
pub fn pool(profile: &[usize], base: u16, chiral: bool) -> Vec<u16> {
    let mut v = vec![];
    for (i, &c) in profile.iter().enumerate() {
        for j in 0..c {
            let id = if chiral { base + 2 * i as u16 + (j % 2) as u16 } else { base + i as u16 };
            v.push(id);
        }
    }
    v
}

/// Random deck: with rot<=2 the horizontal (L/R) and vertical (T/B) edges are separate pools,
/// because they never meet. With rot=4 a single pool covers all edges.
pub fn random_deck(n: usize, ru: Rules, ph: &[usize], pv: &[usize], rng: &mut Rng) -> Deck {
    let mut d = vec![[0u16; 4]; n];
    if ru.rot == 4 {
        let mut p = pool(ph, 0, ru.chiral);
        assert_eq!(p.len(), 4 * n);
        rng.shuffle(&mut p);
        for c in 0..n { for e in 0..4 { d[c][e] = p[4 * c + e]; } }
    } else {
        let mut h = pool(ph, 0, ru.chiral);
        let mut v = pool(pv, 2000, ru.chiral);
        assert_eq!(h.len(), 2 * n); assert_eq!(v.len(), 2 * n);
        rng.shuffle(&mut h); rng.shuffle(&mut v);
        for c in 0..n { d[c][1] = h[2 * c]; d[c][3] = h[2 * c + 1]; d[c][0] = v[2 * c]; d[c][2] = v[2 * c + 1]; }
    }
    d
}

/// Count of occurrences of each edge label across the deck.
pub fn label_counts(d: &[Card]) -> std::collections::HashMap<u16, usize> {
    let mut m = std::collections::HashMap::new();
    for c in d { for &e in c { *m.entry(e).or_insert(0) += 1; } }
    m
}
