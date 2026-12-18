mod core;
mod special;
mod game;
use crate::core::*;
use rayon::prelude::*;
use std::time::Duration;

pub struct Stats { pub sets: usize, pub layouts: u64, pub dead: usize, pub alpha: usize, pub exact: bool,
                   pub k50: usize, pub k90: usize, pub k99: usize, pub p: Vec<f64>, pub e8: f64 }

pub fn stats(d: &Deck, ru: Rules, seed: u64, exact_secs: f64) -> Stats {
    let hg = build(d, ru);
    let cdf = hand_cdf(&hg, 20000, seed);
    let mut rng = Rng::new(seed ^ 77);
    let (a, _) = free_heur(&hg, 3000, &mut rng);
    let (alpha, exact) = if exact_secs > 0.0 { free_exact(&hg, a, Duration::from_secs_f64(exact_secs)) } else { (a, false) };
    Stats { sets: hg.edges, layouts: hg.layouts, dead: hg.deg.iter().filter(|&&x| x == 0).count(), alpha, exact,
            k50: k_at(&cdf, 0.5), k90: k_at(&cdf, 0.9), k99: k_at(&cdf, 0.99), p: cdf, e8: expected_sets(&hg, 8) }
}

fn med(v: &mut Vec<f64>) -> f64 { v.sort_by(|a, b| a.partial_cmp(b).unwrap()); v[v.len() / 2] }

fn arg(i: usize, def: &str) -> String { std::env::args().nth(i).unwrap_or(def.to_string()) }

fn main() {
    let cmd = arg(1, "uniform");
    match cmd.as_str() {
        "uniform" => uniform(),
        "heavy" => heavy(),
        "opt" => opt(),
        "rule" => rule(),
        "draws" => draws(),
        "special" => special::run(),
        "special2" => special::run2(),
        "special3" => special::run3(),
        "game" => game::run(),
        "game2" => game::run2(),
        "game3" => game::run3(),
        "pickdeck" => game::pick_deck(),
        _ => eprintln!("unknown"),
    }
}

/// Balanced palettes: every colour used equally often. Sweep deck size and palette size.
fn uniform() {
    let rot: usize = arg(2, "2").parse().unwrap();
    let chiral = arg(3, "0") == "1";
    let seeds = 6;
    let ex: f64 = arg(4, "5").parse().unwrap();
    println!("rot={rot} chiral={chiral}  (C = colours per axis; rot=4: one shared palette)");
    println!("{:>3} {:>3} {:>8} {:>6} {:>5} {:>7} {:>4} {:>4} {:>4} {:>6}  P(hand has 2x2) k=6,8,10,12", "N", "C", "2x2sets", "E[#]@8", "dead", "alpha", "k50", "k90", "k99", "guar");
    for &n in &[30usize, 45, 60] {
        for &c in &[2usize, 3, 4, 5, 6, 8, 10, 12, 16, 20] {
            let ru = Rules { rot, chiral };
            let tot = if rot == 4 { 4 * n } else { 2 * n };
            let c_eff = if rot == 4 { c * 2 } else { c };
            let prof = uniform_profile(c_eff, tot);
            let res: Vec<Stats> = (0..seeds).into_par_iter().map(|s| {
                let mut rng = Rng::new(1000 * n as u64 + 10 * c as u64 + s as u64);
                let d = random_deck(n, ru, &prof, &prof, &mut rng);
                stats(&d, ru, s as u64, ex)
            }).collect();
            let m = |f: &dyn Fn(&Stats) -> f64| med(&mut res.iter().map(|s| f(s)).collect());
            let amin = res.iter().map(|s| s.alpha).min().unwrap();
            let amax = res.iter().map(|s| s.alpha).max().unwrap();
            let allex = res.iter().all(|s| s.exact);
            println!("{:>3} {:>3} {:>8.0} {:>6.2} {:>5.0} {:>3}-{:<3} {:>4.0} {:>4.0} {:>4.0} {:>5}{}  {:.2} {:.2} {:.2} {:.2}",
                n, c_eff, m(&|s| s.sets as f64), m(&|s| s.e8), m(&|s| s.dead as f64), amin, amax,
                m(&|s| s.k50 as f64), m(&|s| s.k90 as f64), m(&|s| s.k99 as f64), amax + 1, if allex { " " } else { "?" },
                m(&|s| s.p[6]), m(&|s| s.p[8]), m(&|s| s.p[10]), m(&|s| s.p[12.min(n)]));
        }
    }
}

pub fn is_free(hg: &Hg, mask: u64) -> bool {
    let v: Vec<usize> = (0..hg.n).filter(|&i| mask >> i & 1 == 1).collect();
    for i in 0..v.len() { for j in i + 1..v.len() { for k in j + 1..v.len() {
        if hg.tr(v[i], v[j], v[k]) & mask != 0 { return false; } } } }
    true
}

/// Heavy-tailed palettes, random assignment.
/// K common colours per axis + rare colours appearing f times, rare share rho of edges.
fn heavy() {
    let n: usize = arg(2, "45").parse().unwrap();
    let rot: usize = arg(3, "2").parse().unwrap();
    let ru = Rules { rot, chiral: false };
    let tot = if rot == 4 { 4 * n } else { 2 * n };
    println!("N={n} rot={rot}; per axis: K common colours + rare colours of size f covering rho of edge slots");
    println!("{:>3} {:>2} {:>5} {:>6} {:>8} {:>6} {:>5} {:>7} {:>4} {:>4} {:>5}  P k=6,8,10,12", "K", "f", "rho", "#cols", "2x2sets", "E@8", "dead", "alpha", "k50", "k90", "guar");
    for &k in &[2usize, 3, 4, 6] {
        for &f in &[2usize, 3, 5] {
            for &rho in &[0.0, 0.25, 0.5, 0.75] {
                if rho == 0.0 && f != 2 { continue; }
                let prof = heavy_profile(k, rho, f, tot);
                let res: Vec<Stats> = (0..6).into_par_iter().map(|s| {
                    let mut rng = Rng::new(7919 * k as u64 + 31 * f as u64 + (rho * 100.0) as u64 * 3 + s);
                    let d = random_deck(n, ru, &prof, &prof, &mut rng);
                    stats(&d, ru, s, 2.0)
                }).collect();
                let m = |f: &dyn Fn(&Stats) -> f64| med(&mut res.iter().map(|s| f(s)).collect());
                let amin = res.iter().map(|s| s.alpha).min().unwrap();
                let amax = res.iter().map(|s| s.alpha).max().unwrap();
                let allex = res.iter().all(|s| s.exact);
                println!("{:>3} {:>2} {:>5.2} {:>6} {:>8.0} {:>6.2} {:>5.0} {:>3}-{:<3} {:>4.0} {:>4.0} {:>4}{}  {:.2} {:.2} {:.2} {:.2}",
                    k, f, rho, prof.len(), m(&|s| s.sets as f64), m(&|s| s.e8), m(&|s| s.dead as f64), amin, amax,
                    m(&|s| s.k50 as f64), m(&|s| s.k90 as f64), amax + 1, if allex { " " } else { "?" },
                    m(&|s| s.p[6]), m(&|s| s.p[8]), m(&|s| s.p[10]), m(&|s| s.p[12]));
            }
        }
    }
}

/// Estimate of the largest 2x2-free set, with adversarial memory of earlier witnesses.
fn alpha_est(hg: &Hg, wit: &mut Vec<u64>, iters: usize, rng: &mut Rng) -> usize {
    let mut best = 0;
    for &w in wit.iter() { let c = w.count_ones() as usize; if c > best && is_free(hg, w) { best = c; } }
    let (a, m) = free_heur(hg, iters, rng);
    if a >= best { wit.push(m); if wit.len() > 400 { wit.drain(0..100); } }
    best.max(a)
}

fn mean_stop(hg: &Hg, perms: &[Vec<usize>]) -> f64 {
    let mut tot = 0usize;
    for p in perms {
        let mut mask = 0u64;
        let mut k = hg.n + 1;
        for i in 0..hg.n { if hg.blocked(p[i], &p[..i], mask) { k = i + 1; break; } mask |= 1 << p[i]; }
        tot += k;
    }
    tot as f64 / perms.len() as f64
}

/// Simulated annealing over colour placement with a fixed colour-frequency profile.
/// Moves swap two edge labels in the same pool, so frequencies never change.
/// Objective: largest 2x2-free set (adversarial guarantee) + small weight on mean deal-until-2x2.
pub fn optimize(n: usize, ru: Rules, ph: &[usize], pv: &[usize], steps: usize, seed: u64) -> (Deck, usize) {
    let mut rng = Rng::new(seed);
    let mut d = random_deck(n, ru, ph, pv, &mut rng);
    let perms: Vec<Vec<usize>> = (0..300).map(|_| { let mut p: Vec<usize> = (0..n).collect(); rng.shuffle(&mut p); p }).collect();
    let mut wit = vec![];
    let score = |d: &Deck, wit: &mut Vec<u64>, rng: &mut Rng| -> (f64, usize) {
        let hg = build(d, ru);
        let a = alpha_est(&hg, wit, 150, rng);
        (a as f64 + 0.05 * mean_stop(&hg, &perms), a)
    };
    let (mut cur, _) = score(&d, &mut wit, &mut rng);
    let mut best = (d.clone(), cur);
    for it in 0..steps {
        let temp = 0.6 * (1.0 - it as f64 / steps as f64) + 0.02;
        let mut nd = d.clone();
        let nsw = 1 + rng.below(2);
        for _ in 0..nsw {
            let (c1, c2) = (rng.below(n), rng.below(n));
            let (e1, e2) = if ru.rot == 4 { (rng.below(4), rng.below(4)) } else {
                let ax = rng.below(2); // 0: vertical (0,2), 1: horizontal (1,3)
                (ax + 2 * rng.below(2), ax + 2 * rng.below(2)) };
            let t = nd[c1][e1]; nd[c1][e1] = nd[c2][e2]; nd[c2][e2] = t;
        }
        let (s, _) = score(&nd, &mut wit, &mut rng);
        if s <= cur || rng.f64() < ((cur - s) / temp).exp() {
            d = nd; cur = s;
            if cur < best.1 { best = (d.clone(), cur); }
        }
    }
    // rescore the best: earlier, weaker heuristics could have missed a large free set
    let hg = build(&best.0, ru);
    let mut r2 = Rng::new(seed ^ 99);
    let a = alpha_est(&hg, &mut wit, 20000, &mut r2);
    let (ae, _) = free_exact(&hg, a, Duration::from_secs(20));
    (best.0, ae.max(a))
}

pub fn describe(d: &Deck, ru: Rules) -> String {
    // per-card structure: how many edges are "rare" (label count <= 3), and their placement
    let cnt = label_counts(d);
    let mut nr = [0usize; 5];
    let (mut adj, mut opp) = (0, 0);
    let mut live_corners = [0usize; 5];
    for c in d {
        let r: Vec<bool> = c.iter().map(|e| cnt[e] <= 3).collect();
        let k = r.iter().filter(|&&x| x).count();
        nr[k] += 1;
        if k == 2 { if r[0] == r[2] { opp += 1; } else { adj += 1; } }
        let lc = (0..4).filter(|&i| !r[i] && !r[(i + 1) % 4]).count();
        live_corners[lc] += 1;
    }
    let _ = ru;
    format!("rare-edges/card {:?}  (2-rare: {adj} adjacent, {opp} opposite)  common-corners/card {:?}", nr, live_corners)
}

fn opt() {
    let n: usize = arg(2, "45").parse().unwrap();
    let rot: usize = arg(3, "2").parse().unwrap();
    let steps: usize = arg(4, "1500").parse().unwrap();
    let mode = arg(5, "heavy");
    let ru = Rules { rot, chiral: false };
    let tot = if rot == 4 { 4 * n } else { 2 * n };
    let mut cfgs: Vec<(String, Vec<usize>)> = vec![];
    if mode == "uniform" {
        for c in [4usize, 5, 6, 8, 10, 12] { cfgs.push((format!("uniform C={c}"), uniform_profile(c, tot))); }
    } else {
        for k in [2usize, 3, 4] { for f in [2usize, 3] { for rho in [0.25, 0.5, 0.75] {
            cfgs.push((format!("K={k} f={f} rho={rho}"), heavy_profile(k, rho, f, tot)));
        } } }
    }
    let out: Vec<String> = cfgs.par_iter().enumerate().map(|(i, (name, p))| {
        let mut rng = Rng::new(i as u64 + 5);
        let rd = random_deck(n, ru, p, p, &mut rng);
        let rs = stats(&rd, ru, 1, 10.0);
        let (od, oa) = optimize(n, ru, p, p, steps, i as u64 + 11);
        let os = stats(&od, ru, 1, 0.0);
        format!("{name:<22} cols/axis={:<3} random: guar={:>2}{} k50={:>2} k90={:>2} | optimized: guar={:>2} k50={:>2} k90={:>2} sets={:>6} P8={:.2} P10={:.2}\n      random  {}\n      opt     {}",
            p.len(), rs.alpha + 1, if rs.exact { " " } else { "?" }, rs.k50, rs.k90, oa + 1, os.k50, os.k90, os.sets, os.p[8], os.p[10],
            describe(&rd, ru), describe(&od, ru))
    }).collect();
    for o in out { println!("{o}"); }
}

/// Heavy-tailed deck with a placement rule: rare edges are spread so no card gets more than one
/// until every card has one; a second rare edge always goes on the other axis (so the two are adjacent).
/// Everything else is random. `ph`/`pv` must list common colours first, then the rare ones.
pub fn rule_deck(n: usize, ph: &[usize], pv: &[usize], k: usize, rng: &mut Rng) -> Deck {
    let split = |p: &[usize], base: u16| { let all = pool(p, base, false); let nc: usize = p[..k].iter().sum(); (all[..nc].to_vec(), all[nc..].to_vec()) };
    let (mut hc, mut hr) = split(ph, 0);
    let (mut vc, mut vr) = split(pv, 2000);
    rng.shuffle(&mut hc); rng.shuffle(&mut hr); rng.shuffle(&mut vc); rng.shuffle(&mut vr);
    let mut d = vec![[u16::MAX; 4]; n];
    let mut order: Vec<usize> = (0..n).collect(); rng.shuffle(&mut order);
    // horizontal rare edges: one per card, cycling (a third round would mean 2 on one axis)
    for (i, r) in hr.drain(..).enumerate() { let c = order[i % n]; let side = if d[c][1] == u16::MAX && (rng.below(2) == 0 || d[c][3] != u16::MAX) { 1 } else { 3 }; d[c][side] = r; }
    // vertical rare edges: prefer cards with no rare edge yet
    let mut pref: Vec<usize> = (0..n).collect(); rng.shuffle(&mut pref);
    pref.sort_by_key(|&c| d[c].iter().filter(|&&e| e != u16::MAX).count());
    for (i, r) in vr.drain(..).enumerate() { let c = pref[i % n]; let side = if d[c][0] == u16::MAX && (rng.below(2) == 0 || d[c][2] != u16::MAX) { 0 } else { 2 }; d[c][side] = r; }
    for c in 0..n { for e in 0..4 { if d[c][e] == u16::MAX { d[c][e] = if e % 2 == 1 { hc.pop().unwrap() } else { vc.pop().unwrap() }; } } }
    d
}

fn rule() {
    let ru = Rules { rot: 2, chiral: false };
    println!("rot=2. Same colour counts; 'random' = edges shuffled freely, 'rule' = rare edges spread (<=1 per card, then 1 per axis).");
    println!("{:>3} {:>2} {:>2} {:>6} {:>8} | {:>12} {:>4} {:>4} | {:>12} {:>4} {:>4}", "N", "K", "f", "rho", "rareCols", "random guar", "k50", "k90", "rule guar", "k50", "k90");
    let mut cfgs = vec![];
    for n in [30usize, 45, 60] { for k in [2usize, 3] { for f in [2usize, 3] { for rho in [0.125, 0.25, 0.375, 0.5] { cfgs.push((n, k, f, rho)); } } } }
    let out: Vec<String> = cfgs.par_iter().map(|&(n, k, f, rho)| {
        let prof = heavy_profile(k, rho, f, 2 * n);
        let nrare = 2 * (prof.len() - k);
        let mut gs = [[0usize; 3]; 2];
        let reps = 4;
        let mut worst = [0usize; 2];
        for s in 0..reps {
            let mut rng = Rng::new((n * 1000 + k * 100 + f * 10) as u64 + (rho * 1000.0) as u64 + 7777 * s);
            let decks = [random_deck(n, ru, &prof, &prof, &mut rng), rule_deck(n, &prof, &prof, k, &mut rng)];
            for (j, d) in decks.iter().enumerate() {
                let st = stats(d, ru, s, 4.0);
                gs[j][0] += st.alpha + 1; gs[j][1] += st.k50; gs[j][2] += st.k90;
                worst[j] = worst[j].max(st.alpha + 1);
            }
        }
        let r = reps as f64;
        format!("{:>3} {:>2} {:>2} {:>6.3} {:>8} | {:>6.1} (max{:>3}) {:>4.1} {:>4.1} | {:>6.1} (max{:>3}) {:>4.1} {:>4.1}", n, k, f, rho, nrare,
            gs[0][0] as f64 / r, worst[0], gs[0][1] as f64 / r, gs[0][2] as f64 / r, gs[1][0] as f64 / r, worst[1], gs[1][1] as f64 / r, gs[1][2] as f64 / r)
    }).collect();
    for o in out { println!("{o}"); }
}

/// Number of distinct 2x2 card-sets inside a hand (each set is seen once from each of its 4 triples).
fn sets_in(hg: &Hg, hand: &[usize], mask: u64) -> usize {
    let mut c = 0;
    for i in 0..hand.len() { for j in i + 1..hand.len() { for k in j + 1..hand.len() {
        c += (hg.tr(hand[i], hand[j], hand[k]) & mask).count_ones() as usize; } } }
    c / 4
}

/// For decks whose guarantee is 9-10: distribution of the number of 2x2 sets in a random hand.
fn draws() {
    let ru = Rules { rot: 2, chiral: false };
    let mut decks: Vec<(String, Deck)> = vec![];
    for (n, c) in [(30usize, 4usize), (30, 5), (45, 4), (45, 5), (60, 4)] {
        let mut rng = Rng::new(42 + n as u64 * 10 + c as u64);
        decks.push((format!("uniform N={n} C={c}/axis"), random_deck(n, ru, &uniform_profile(c, 2 * n), &uniform_profile(c, 2 * n), &mut rng)));
    }
    for (n, f) in [(30usize, 2usize), (30, 3), (45, 2)] {
        let p = heavy_profile(2, 0.25, f, 2 * n);
        let mut rng = Rng::new(7 + n as u64 + f as u64);
        decks.push((format!("rule N={n} K=2 f={f} rho=.25 ({} rare cols)", 2 * (p.len() - 2)), rule_deck(n, &p, &p, 2, &mut rng)));
    }
    let p = heavy_profile(2, 0.25, 2, 90);
    let mut out: Vec<String> = decks.par_iter().map(|(name, d)| report_draws(name, d, ru)).collect();
    let (od, _) = optimize(45, ru, &p, &p, 2500, 11);
    out.push(report_draws(&format!("optimized N=45 K=2 f=2 rho=.25 ({} rare cols)", 2 * (p.len() - 2)), &od, ru));
    for o in out { println!("{o}\n"); }
}

const BINS: [(usize, usize); 13] = [(0, 0), (1, 1), (2, 2), (3, 3), (4, 4), (5, 6), (7, 9), (10, 14), (15, 19), (20, 29), (30, 49), (50, 99), (100, usize::MAX)];
fn bin_label(b: (usize, usize)) -> String { if b.0 == b.1 { format!("{}", b.0) } else if b.1 == usize::MAX { format!("{}+", b.0) } else { format!("{}-{}", b.0, b.1) } }

fn report_draws(name: &str, d: &Deck, ru: Rules) -> String {
    let hg = build(d, ru);
    let n = hg.n;
    let mut rng = Rng::new(3);
    let (a, _) = free_heur(&hg, 20000, &mut rng);
    let (alpha, exact) = free_exact(&hg, a, Duration::from_secs(60));
    let g = alpha + 1;
    let mut s = format!("=== {name}  G={g}{}  (2x2 sets in whole deck: {})\n", if exact { "" } else { "?" }, hg.edges);
    s += &format!("   k   mean median |{}\n", BINS.iter().map(|&b| format!("{:>6}", bin_label(b))).collect::<String>());
    let mut perm: Vec<usize> = (0..n).collect();
    let mut gh = vec![];
    for k in 6..=g.max(10) {
        let trials = 20000;
        let mut v = Vec::with_capacity(trials);
        for _ in 0..trials {
            rng.shuffle(&mut perm);
            let hand = &perm[..k];
            let mask = hand.iter().fold(0u64, |m, &x| m | 1 << x);
            v.push(sets_in(&hg, hand, mask));
        }
        v.sort();
        let mean = v.iter().sum::<usize>() as f64 / trials as f64;
        let h: Vec<f64> = BINS.iter().map(|&(lo, hi)| v.iter().filter(|&&x| x >= lo && x <= hi).count() as f64 / trials as f64 * 100.0).collect();
        s += &format!("  {:>2} {:>6.1} {:>6} |{}{}\n", k, mean, v[trials / 2],
            h.iter().map(|p| if *p == 0.0 { format!("{:>6}", ".") } else if *p < 0.1 { format!("{:>6}", "<.1") } else { format!("{:>6.1}", p) }).collect::<String>(),
            if k == g { "  <- G" } else { "" });
        if k == g { gh = h; }
    }
    s += &format!("  histogram at k=G={g} (% of hands):\n");
    for (b, p) in BINS.iter().zip(&gh) { if *p > 0.0 { s += &format!("  {:>7} {:>5.1}% {}\n", bin_label(*b), p, "#".repeat((p / 1.0).round() as usize)); } }
    s
}
