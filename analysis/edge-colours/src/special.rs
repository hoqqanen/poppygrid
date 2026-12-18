// Variant: a face-up special card s plus a table of k cards; a 2x2 must use s and 3 table cards.
// For a given s, the relevant structure is the "link" of s: the triples {a,b,c} such that
// {s,a,b,c} is a 2x2. A table is dead for s when it contains no link triple.
use crate::core::*;
use crate::rule_deck;
use rayon::prelude::*;
use std::time::{Duration, Instant};

#[inline]
fn blocked(hg: &Hg, s: usize, v: usize, set: &[usize], mask: u64) -> bool {
    set.iter().any(|&a| hg.tr(s, a, v) & mask != 0)
}

/// Largest table (not containing s) with no 2x2 through s: local search.
pub fn link_free_heur(hg: &Hg, s: usize, iters: usize, rng: &mut Rng) -> usize {
    let n = hg.n;
    let mut set: Vec<usize> = vec![];
    let mut mask = 0u64;
    let mut order: Vec<usize> = (0..n).filter(|&v| v != s).collect();
    let greedy = |set: &mut Vec<usize>, mask: &mut u64, order: &mut Vec<usize>, rng: &mut Rng| {
        rng.shuffle(order);
        for &v in order.iter() { if *mask >> v & 1 == 0 && !blocked(hg, s, v, set, *mask) { set.push(v); *mask |= 1 << v; } }
    };
    greedy(&mut set, &mut mask, &mut order, rng);
    let mut best = set.len();
    for _ in 0..iters {
        let (s0, m0) = (set.clone(), mask);
        let outs: Vec<usize> = order.iter().copied().filter(|&v| mask >> v & 1 == 0).collect();
        if outs.is_empty() { break; }
        let v = outs[rng.below(outs.len())];
        set.push(v); mask |= 1 << v;
        loop {
            let mut hit = None;
            for &a in set.iter() { if a == v { continue; } let x = hg.tr(s, a, v) & mask; if x != 0 { hit = Some([a, x.trailing_zeros() as usize]); break; } }
            match hit { None => break, Some(h) => { let u = h[rng.below(2)]; set.retain(|&q| q != u); mask &= !(1 << u); } }
        }
        if rng.below(4) == 0 && set.len() > 1 { let i = rng.below(set.len()); if set[i] != v { mask &= !(1 << set[i]); set.swap_remove(i); } }
        greedy(&mut set, &mut mask, &mut order, rng);
        best = best.max(set.len());
        if set.len() + 1 < s0.len() && rng.below(10) != 0 { set = s0; mask = m0; }
    }
    best
}

/// Exact version by branch and bound. Returns (size, proven).
pub fn link_free_exact(hg: &Hg, s: usize, lower: usize, limit: Duration) -> (usize, bool) {
    let n = hg.n;
    let deadline = Instant::now() + limit;
    // cards in no link triple of s are always safe to add
    let mut ldeg = vec![0u32; n];
    for a in 0..n { for b in a + 1..n { if a == s || b == s { continue; }
        let x = hg.tr(s, a, b); if x != 0 { let c = x.count_ones(); ldeg[a] += c; ldeg[b] += c; } } }
    let free_cnt = (0..n).filter(|&v| v != s && ldeg[v] == 0).count();
    let mut live: Vec<usize> = (0..n).filter(|&v| v != s && ldeg[v] > 0).collect();
    live.sort_by_key(|&v| std::cmp::Reverse(ldeg[v]));
    let cand = live.iter().fold(0u64, |m, &v| m | 1 << v);
    let mut best = lower.saturating_sub(free_cnt);
    let (mut nodes, mut to) = (0u64, false);
    fn rec(hg: &Hg, s: usize, live: &[usize], set: &mut Vec<usize>, mut cand: u64, best: &mut usize, nodes: &mut u64, dl: Instant, to: &mut bool) {
        if set.len() > *best { *best = set.len(); }
        *nodes += 1;
        if *nodes % 4096 == 0 && Instant::now() > dl { *to = true; }
        if *to { return; }
        for &v in live {
            if cand >> v & 1 == 0 { continue; }
            if set.len() + cand.count_ones() as usize <= *best { return; }
            cand &= !(1 << v);
            let mut nc = cand;
            for &a in set.iter() { nc &= !hg.tr(s, a, v); }
            set.push(v);
            rec(hg, s, live, set, nc, best, nodes, dl, to);
            set.pop();
            if *to { return; }
        }
    }
    rec(hg, s, &live, &mut vec![], cand, &mut best, &mut nodes, deadline, &mut to);
    (best + free_cnt, !to)
}

/// Number of 2x2s using s whose other three cards are on the table.
pub fn sets_with(hg: &Hg, s: usize, table: &[usize], mask: u64) -> usize {
    let mut c = 0;
    for i in 0..table.len() { for j in i + 1..table.len() { c += (hg.tr(s, table[i], table[j]) & mask).count_ones() as usize; } }
    c / 3
}

const BINS: [(usize, usize); 12] = [(0, 0), (1, 1), (2, 2), (3, 3), (4, 4), (5, 6), (7, 9), (10, 14), (15, 19), (20, 29), (30, 49), (50, usize::MAX)];
fn lab(b: (usize, usize)) -> String { if b.0 == b.1 { format!("{}", b.0) } else if b.1 == usize::MAX { format!("{}+", b.0) } else { format!("{}-{}", b.0, b.1) } }

pub fn report(name: &str, d: &Deck, ru: Rules) -> String {
    let hg = build(d, ru);
    let n = hg.n;
    // plain guarantee for reference
    let mut rng = Rng::new(5);
    let (a, _) = free_heur(&hg, 5000, &mut rng);
    let (alpha, ex) = free_exact(&hg, a, Duration::from_secs(20));
    // per-special guarantee
    let per: Vec<(usize, bool)> = (0..n).into_par_iter().map(|s| {
        let mut r = Rng::new(100 + s as u64);
        let h = link_free_heur(&hg, s, 3000, &mut r);
        let (e, ok) = link_free_exact(&hg, s, h, Duration::from_secs(4));
        (e.max(h) + 1, ok)
    }).collect();
    let mut gs: Vec<usize> = per.iter().map(|x| x.0).collect();
    let all_ex = per.iter().all(|x| x.1);
    gs.sort();
    let dead = (0..n).filter(|&s| hg.deg[s] == 0).count();
    let q = |f: f64| gs[((gs.len() - 1) as f64 * f).round() as usize];
    let mut out = format!("=== {name}\n  no special: G={}{}\n  with special: guaranteed table size per special card: min {}  25% {}  median {}  75% {}  90% {}  worst {}{}   (specials in no 2x2 at all: {dead})\n",
        alpha + 1, if ex { "" } else { "?" }, q(0.0), q(0.25), q(0.5), q(0.75), q(0.9), gs[gs.len() - 1], if all_ex { "" } else { " (some '?' = lower bounds)" });
    out += &format!("  table k: mean #2x2 using the special | P(>=1) | histogram % {}\n", BINS.iter().map(|&b| format!("{:>6}", lab(b))).collect::<String>());
    let mut perm: Vec<usize> = (0..n).collect();
    for k in [3usize, 4, 5, 6, 7, 8, 10, 12, 15, 20] {
        if k + 1 > n { continue; }
        let trials = 40000;
        let mut v = Vec::with_capacity(trials);
        for _ in 0..trials {
            rng.shuffle(&mut perm);
            let s = perm[0];
            let table = &perm[1..=k];
            let mask = table.iter().fold(0u64, |m, &x| m | 1 << x);
            v.push(sets_with(&hg, s, table, mask));
        }
        let mean = v.iter().sum::<usize>() as f64 / trials as f64;
        let p1 = v.iter().filter(|&&x| x > 0).count() as f64 / trials as f64;
        let h: String = BINS.iter().map(|&(lo, hi)| {
            let p = v.iter().filter(|&&x| x >= lo && x <= hi).count() as f64 / trials as f64 * 100.0;
            if p == 0.0 { format!("{:>6}", ".") } else if p < 0.1 { format!("{:>6}", "<.1") } else { format!("{:>6.1}", p) }
        }).collect();
        out += &format!("  {:>3}  {:>6.2}  {:>5.2}               |{}\n", k, mean, p1, h);
    }
    out
}

pub fn run() {
    let ru = Rules { rot: 2, chiral: false };
    let mut decks: Vec<(String, Deck)> = vec![];
    for n in [30usize, 45, 60] { for c in [2usize, 3, 4, 5] {
        let mut rng = Rng::new(42 + n as u64 * 10 + c as u64);
        decks.push((format!("uniform N={n} C={c}/axis"), random_deck(n, ru, &uniform_profile(c, 2 * n), &uniform_profile(c, 2 * n), &mut rng)));
    } }
    for (n, f) in [(30usize, 3usize), (45, 2)] {
        let p = heavy_profile(2, 0.25, f, 2 * n);
        let mut rng = Rng::new(7 + n as u64 + f as u64);
        decks.push((format!("rule N={n} K=2 f={f} rho=.25 ({} rare cols)", 2 * (p.len() - 2)), rule_deck(n, &p, &p, 2, &mut rng)));
    }
    let p = heavy_profile(2, 0.25, 2, 90);
    let (od, _) = crate::optimize(45, ru, &p, &p, 2500, 11);
    decks.push((format!("optimized N=45 K=2 f=2 rho=.25 ({} rare cols)", 2 * (p.len() - 2)), od));
    for (name, d) in &decks { println!("{}", report(name, d, ru)); }
}

/// Per-special guarantee (table size), computed exactly where the time limit allows.
pub fn per_special(hg: &Hg) -> Vec<(usize, bool)> {
    (0..hg.n).into_par_iter().map(|s| {
        let mut r = Rng::new(100 + s as u64);
        let h = link_free_heur(hg, s, 3000, &mut r);
        let (e, ok) = link_free_exact(hg, s, h, Duration::from_secs(4));
        (e.max(h) + 1, ok)
    }).collect()
}

/// Repair a deck so that no card has the same colour on opposite edges (L != R, T != B),
/// by swapping edges within the same axis. Colour counts are unchanged.
pub fn no_repeats(mut d: Deck, rng: &mut Rng) -> Deck {
    let n = d.len();
    for _ in 0..200000 {
        let bad: Vec<(usize, usize)> = (0..n).flat_map(|c| [(c, 1usize), (c, 0usize)]).filter(|&(c, e)| d[c][e] == d[c][e + 2]).collect();
        if bad.is_empty() { break; }
        let (c, e) = bad[rng.below(bad.len())];
        let c2 = rng.below(n);
        let e2 = e + 2 * rng.below(2);
        if c2 == c { continue; }
        let mut nd = d.clone();
        let t = nd[c][e]; nd[c][e] = nd[c2][e2]; nd[c2][e2] = t;
        let ok = |x: &Card| x[0] != x[2] && x[1] != x[3];
        let before = [&d[c], &d[c2]].iter().filter(|x| ok(x)).count();
        let after = [&nd[c], &nd[c2]].iter().filter(|x| ok(x)).count();
        if after >= before { d = nd; }
    }
    d
}

pub fn run2() {
    let ru = Rules { rot: 2, chiral: false };
    println!("Per-special guaranteed table size, grouped by whether the special repeats a colour on opposite edges.");
    println!("'fixed' = same colour counts, rearranged so no card has L=R or T=B.\n");
    let mut jobs = vec![];
    for n in [30usize, 45, 60] { for c in [2usize, 3, 4, 5] { jobs.push((n, c, false)); jobs.push((n, c, true)); } }
    for (n, c, fix) in jobs {
        let mut rng = Rng::new(42 + n as u64 * 10 + c as u64);
        let mut d = random_deck(n, ru, &uniform_profile(c, 2 * n), &uniform_profile(c, 2 * n), &mut rng);
        if fix { d = no_repeats(d, &mut rng); }
        let hg = build(&d, ru);
        let mut r2 = Rng::new(5);
        let (a, _) = free_heur(&hg, 5000, &mut r2);
        let (alpha, _) = free_exact(&hg, a, Duration::from_secs(10));
        let per = per_special(&hg);
        let mut groups: [Vec<usize>; 3] = [vec![], vec![], vec![]];
        for s in 0..n { let k = (d[s][1] == d[s][3]) as usize + (d[s][0] == d[s][2]) as usize; groups[k].push(per[s].0); }
        let fmt = |v: &Vec<usize>| if v.is_empty() { "        -      ".to_string() } else {
            let mut w = v.clone(); w.sort(); format!("{:>3} cards: {:>2}-{:<2}", w.len(), w[0], w[w.len() - 1]) };
        let worst = per.iter().map(|x| x.0).max().unwrap();
        let mut all: Vec<usize> = per.iter().map(|x| x.0).collect(); all.sort();
        let ex = if per.iter().all(|x| x.1) { "" } else { "?" };
        println!("N={n:<2} C={c} {:<8} G(no special)={:<2} | special: median {:>2} worst {:>2}{ex} | no repeats: {} | one: {} | both: {}",
            if fix { "fixed" } else { "random" }, alpha + 1, all[n / 2], worst, fmt(&groups[0]), fmt(&groups[1]), fmt(&groups[2]));
    }
}

pub fn run3() {
    let ru = Rules { rot: 2, chiral: false };
    for n in [30usize, 45, 60] { for c in [3usize, 4, 5] {
        let mut rng = Rng::new(42 + n as u64 * 10 + c as u64);
        let d = random_deck(n, ru, &uniform_profile(c, 2 * n), &uniform_profile(c, 2 * n), &mut rng);
        let d = no_repeats(d, &mut rng);
        println!("{}", report(&format!("no-repeat N={n} C={c}/axis"), &d, ru));
    } }
}

/// Number of equal-colour pairs among a card's 4 edges (0 = all four colours different).
fn clashes(x: &Card) -> usize {
    let mut c = 0;
    for i in 0..4 { for j in i + 1..4 { if x[i] == x[j] { c += 1; } } }
    c
}

/// Repair a deck so every card shows 4 different colours (no colour next to or opposite itself),
/// by swapping edges within the same axis. Colour counts per axis are unchanged.
/// Assumes both axes use the same colour ids (pass vertical labels already mapped to 0..C).
pub fn all_distinct(mut d: Deck, rng: &mut Rng) -> Option<Deck> {
    let n = d.len();
    for _ in 0..500000 {
        let bad: Vec<usize> = (0..n).filter(|&c| clashes(&d[c]) > 0).collect();
        if bad.is_empty() { return Some(d); }
        let c = bad[rng.below(bad.len())];
        let e = rng.below(4);
        let c2 = rng.below(n);
        let e2 = (e % 2) + 2 * rng.below(2); // same axis
        if c2 == c { continue; }
        let before = clashes(&d[c]) + clashes(&d[c2]);
        let t = d[c][e]; d[c][e] = d[c2][e2]; d[c2][e2] = t;
        let after = clashes(&d[c]) + clashes(&d[c2]);
        if after > before || (after == before && rng.below(2) == 0) { let t = d[c][e]; d[c][e] = d[c2][e2]; d[c2][e2] = t; }
    }
    None
}
