// Full-game simulation of the target-card variant.
// Table of k cards + a face-up target. A move = target + 3 table cards forming a 2x2; those 4 cards
// are collected, the table is refilled with 3 cards and a new target is flipped. The game ends
// cleanly when the deck can no longer supply 3 refills + 1 target. A "stall" (bad deal) is a
// target with no 2x2 on the table before that point.
use crate::core::*;
use crate::special::no_repeats;
use rayon::prelude::*;

/// Returns (stalled, turns completed).
pub fn play(hg: &Hg, k: usize, rng: &mut Rng, perm: &mut Vec<usize>, sets: &mut Vec<[usize; 3]>) -> (bool, usize) {
    let n = hg.n;
    rng.shuffle(perm);
    let mut table: Vec<usize> = perm[..k].to_vec();
    let mut target = perm[k];
    let mut pos = k + 1;
    let mut turns = 0;
    loop {
        let mask = table.iter().fold(0u64, |m, &x| m | 1 << x);
        sets.clear();
        for i in 0..table.len() { for j in 0..table.len() {
            let (a, b) = (table[i], table[j]);
            if a >= b { continue; }
            let mut x = hg.tr(target, a, b) & mask & !((1u64 << (b + 1)) - 1); // c > b
            while x != 0 { let c = x.trailing_zeros() as usize; x &= x - 1; sets.push([a, b, c]); }
        } }
        if sets.is_empty() { return (true, turns); }
        let pick = sets[rng.below(sets.len())];
        table.retain(|x| !pick.contains(x));
        turns += 1;
        if n - pos < 4 { return (false, turns); }
        table.extend_from_slice(&perm[pos..pos + 3]);
        target = perm[pos + 3];
        pos += 4;
    }
}

pub fn p_stall(hg: &Hg, k: usize, games: usize, seed: u64) -> (f64, f64) {
    let mut rng = Rng::new(seed);
    let mut perm: Vec<usize> = (0..hg.n).collect();
    let mut sets = vec![];
    let (mut bad, mut turns) = (0usize, 0usize);
    for _ in 0..games { let (s, t) = play(hg, k, &mut rng, &mut perm, &mut sets); bad += s as usize; turns += t; }
    (bad as f64 / games as f64, turns as f64 / games as f64)
}

pub fn run() {
    let ru = Rules { rot: 2, chiral: false };
    let decks_per = 6;
    let games = 20000;
    println!("P(a whole game has a bad deal), random choice among available sets. {decks_per} printed decks per row, {games} shuffled games each.");
    println!("Decks: C colours per axis, balanced, no card with the same colour on opposite edges (no-repeat), unless marked 'random'.");
    println!("Cells: median deck / worst deck, in %.\n");
    let ks = [4usize, 5, 6, 7, 8, 9];
    print!("{:>3} {:>2} {:<7} {:>6} |", "N", "C", "deck", "turns");
    for k in ks { print!(" {:>13}", format!("table k={k}")); }
    println!();
    let mut cfg = vec![];
    for n in [24usize, 28, 32, 36, 40, 45] { for c in [3usize, 4, 5, 6] { cfg.push((n, c, true)); } }
    for n in [32usize, 45] { for c in [4usize, 5] { cfg.push((n, c, false)); } }
    let rows: Vec<String> = cfg.par_iter().map(|&(n, c, fix)| {
        let mut cells = vec![vec![]; ks.len()];
        let mut turns = 0.0;
        for s in 0..decks_per {
            let mut rng = Rng::new(9000 + n as u64 * 100 + c as u64 * 10 + s as u64);
            let mut d = random_deck(n, ru, &uniform_profile(c, 2 * n), &uniform_profile(c, 2 * n), &mut rng);
            if fix { d = no_repeats(d, &mut rng); }
            let hg = build(&d, ru);
            for (i, &k) in ks.iter().enumerate() {
                let (p, t) = p_stall(&hg, k, games, s as u64 * 7 + k as u64);
                cells[i].push(p * 100.0);
                if k == 6 { turns += t / decks_per as f64; }
            }
        }
        let mut row = format!("{:>3} {:>2} {:<7} {:>6.1} |", n, c, if fix { "norep" } else { "random" }, turns);
        for v in cells.iter_mut() {
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            row += &format!(" {:>13}", format!("{:.1}/{:.1}", v[v.len() / 2], v[v.len() - 1]));
        }
        row
    }).collect();
    for r in rows { println!("{r}"); }
}

/// For promising configs: options per turn and per-turn stall hazard.
pub fn run2() {
    let ru = Rules { rot: 2, chiral: false };
    let cfg = [(32usize, 3usize, 5usize), (32, 3, 6), (32, 4, 6), (32, 4, 7), (32, 5, 8), (32, 5, 9),
               (40, 3, 6), (40, 4, 7), (40, 5, 8), (40, 5, 9)];
    const B: [(usize, usize); 10] = [(1, 1), (2, 2), (3, 3), (4, 5), (6, 9), (10, 14), (15, 24), (25, 49), (50, 99), (100, usize::MAX)];
    let rows: Vec<String> = cfg.par_iter().map(|&(n, c, k)| {
        let mut hist = vec![0usize; B.len()];
        let mut opts = 0usize; let mut turns_seen = 0usize;
        let mut haz = vec![(0usize, 0usize); 16];
        for s in 0..6u64 {
            let mut rng = Rng::new(9000 + n as u64 * 100 + c as u64 * 10 + s);
            let d = no_repeats(random_deck(n, ru, &uniform_profile(c, 2 * n), &uniform_profile(c, 2 * n), &mut rng), &mut rng);
            let hg = build(&d, ru);
            let mut perm: Vec<usize> = (0..n).collect();
            for _ in 0..10000 {
                rng.shuffle(&mut perm);
                let mut table: Vec<usize> = perm[..k].to_vec();
                let mut target = perm[k];
                let mut pos = k + 1; let mut t = 0;
                loop {
                    let mask = table.iter().fold(0u64, |m, &x| m | 1 << x);
                    let mut sets = vec![];
                    for &a in &table { for &b in &table { if a >= b { continue; }
                        let mut x = hg.tr(target, a, b) & mask & !((1u64 << (b + 1)) - 1);
                        while x != 0 { let cc = x.trailing_zeros() as usize; x &= x - 1; sets.push([a, b, cc]); } } }
                    haz[t].0 += 1;
                    if sets.is_empty() { haz[t].1 += 1; break; }
                    opts += sets.len(); turns_seen += 1;
                    let bi = B.iter().position(|&(lo, hi)| sets.len() >= lo && sets.len() <= hi).unwrap(); hist[bi] += 1;
                    let pick = sets[rng.below(sets.len())];
                    table.retain(|x| !pick.contains(x)); t += 1;
                    if n - pos < 4 { break; }
                    table.extend_from_slice(&perm[pos..pos + 3]); target = perm[pos + 3]; pos += 4;
                }
            }
        }
        let h: String = hist.iter().map(|&x| format!("{:>6.1}", x as f64 / turns_seen as f64 * 100.0)).collect();
        let hz: String = haz.iter().take_while(|x| x.0 > 0).map(|x| format!("{:.2} ", x.1 as f64 / x.0 as f64 * 100.0)).collect();
        format!("N={n:<2} C={c} k={k} | mean options {:>5.1} |{h} | stall % by turn: {hz}", opts as f64 / turns_seen as f64)
    }).collect();
    println!("options available per turn (% of turns), and per-turn stall hazard, no-repeat decks");
    println!("{:<15} | {:>18} |{}", "", "", B.iter().map(|&(lo, hi)| format!("{:>6}", if lo == hi { format!("{lo}") } else if hi == usize::MAX { format!("{lo}+") } else { format!("{lo}-{hi}") })).collect::<String>());
    for r in rows { println!("{r}"); }
}

/// Bigger palettes with bigger tables: stall risk vs how hard the search is.
pub fn run3() {
    let ru = Rules { rot: 2, chiral: false };
    let mut cfg = vec![];
    for n in [32usize, 40] { for (c, ks) in [(3usize, vec![5usize, 6]), (4, vec![6, 7]), (5, vec![8, 9]), (6, vec![9, 10, 11]), (7, vec![10, 11, 12, 13]), (8, vec![11, 12, 13, 14])] {
        for k in ks { cfg.push((n, c, k)); } } }
    let rows: Vec<String> = cfg.par_iter().map(|&(n, c, k)| {
        let mut ps = vec![]; let mut opts = 0usize; let mut turns = 0usize; let mut games = 0usize;
        for s in 0..6u64 {
            let mut rng = Rng::new(9000 + n as u64 * 100 + c as u64 * 10 + s);
            let d = no_repeats(random_deck(n, ru, &uniform_profile(c, 2 * n), &uniform_profile(c, 2 * n), &mut rng), &mut rng);
            let hg = build(&d, ru);
            let mut perm: Vec<usize> = (0..n).collect();
            let mut bad = 0;
            for _ in 0..20000 {
                rng.shuffle(&mut perm);
                let mut table: Vec<usize> = perm[..k].to_vec(); let mut target = perm[k]; let mut pos = k + 1;
                games += 1;
                loop {
                    let mask = table.iter().fold(0u64, |m, &x| m | 1 << x);
                    let mut sets = vec![];
                    for &a in &table { for &b in &table { if a >= b { continue; }
                        let mut x = hg.tr(target, a, b) & mask & !((1u64 << (b + 1)) - 1);
                        while x != 0 { let cc = x.trailing_zeros() as usize; x &= x - 1; sets.push([a, b, cc]); } } }
                    if sets.is_empty() { bad += 1; break; }
                    opts += sets.len(); turns += 1;
                    let pick = sets[rng.below(sets.len())];
                    table.retain(|x| !pick.contains(x));
                    if n - pos < 4 { break; }
                    table.extend_from_slice(&perm[pos..pos + 3]); target = perm[pos + 3]; pos += 4;
                }
            }
            ps.push(bad as f64 / 200.0);
        }
        ps.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let tri = (k * (k - 1) * (k - 2) / 6) as f64;
        let mo = opts as f64 / turns as f64;
        format!("N={n:<2} C={c} k={k:<2} | bad game % median {:>5.1} worst {:>5.1} | turns/game {:>4.1} | options/turn {:>5.1} = {:>4.1}% of the {:>3} table triples",
            ps[3], ps[5], turns as f64 / games as f64, mo, mo / tri * 100.0, tri as usize)
    }).collect();
    for r in rows { println!("{r}"); }
}

/// Pick the printed deck: many no-repeat candidates, keep the one with the fewest bad games.
pub fn pick_deck() {
    let n: usize = std::env::args().nth(2).unwrap_or("36".into()).parse().unwrap();
    let c: usize = std::env::args().nth(3).unwrap_or("6".into()).parse().unwrap();
    let k: usize = std::env::args().nth(4).unwrap_or("10".into()).parse().unwrap();
    let distinct = std::env::args().nth(5).as_deref() == Some("distinct");
    let extra: u16 = std::env::args().nth(7).map(|x| x.parse().unwrap()).unwrap_or(0);
    let ru = Rules { rot: 2, chiral: false };
    // 'distinct': every card shows 4 different colours. Both axes share colour ids 0..C here,
    // which is fine for matching because top/bottom edges never meet left/right edges.
    let make_deck = |n: usize, c: usize, rng: &mut Rng| -> Option<Deck> {
        let d = random_deck(n, ru, &uniform_profile(c, 2 * n), &uniform_profile(c, 2 * n), rng);
        if distinct {
            // Long edges (left/right) print colours 0..C-1; short edges (top/bottom) print colours
            // extra..extra+C-1. Matching is unchanged, since each axis only meets itself; the extra
            // colours only reduce how often a card's long and short edges share a printed colour.
            let d: Deck = d.iter().map(|x| x.map(|e| if e >= 2000 { e - 2000 + extra } else { e })).collect();
            crate::special::all_distinct(d, rng)
        } else { Some(no_repeats(d, rng)) }
    };
    let ncand: u64 = std::env::args().nth(6).map(|x| x.parse().unwrap()).unwrap_or(400);
    let cands: Vec<(f64, u64)> = (0..ncand).into_par_iter().map(|s| {
        let mut rng = Rng::new(31337 + s);
        let d = match make_deck(n, c, &mut rng) { Some(d) => d, None => return (1.0, s) };
        let canon: std::collections::HashSet<Card> = d.iter().map(|x| (*x).min([x[2], x[3], x[0], x[1]])).collect();
        if canon.len() < n { return (1.0, s); } // identical cards (up to a 180 degree turn)
        let hg = build(&d, ru);
        (p_stall(&hg, k, 20000, s).0, s)
    }).collect();
    let mut sorted = cands.clone(); sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    // re-evaluate the top 10 with many more games, to avoid picking a lucky estimate
    let fin: Vec<(f64, u64)> = sorted[..10].par_iter().map(|&(_, s)| {
        let mut rng = Rng::new(31337 + s);
        let d = make_deck(n, c, &mut rng).unwrap();
        (p_stall(&build(&d, ru), k, 200000, 99 + s).0, s)
    }).collect();
    let best = fin.iter().cloned().fold((1.0, 0), |a, b| if b.0 < a.0 { b } else { a });
    let med = { let mut v: Vec<f64> = cands.iter().map(|x| x.0).collect(); v.sort_by(|a, b| a.partial_cmp(b).unwrap()); v[v.len() / 2] };
    let mut rng = Rng::new(31337 + best.1);
    let d = make_deck(n, c, &mut rng).unwrap();
    let hg = build(&d, ru);
    eprintln!("candidates: median deck {:.2}% bad games at k={k}; chosen deck {:.2}% (200k games)", med * 100.0, best.0 * 100.0);
    for kk in [8usize, 9, 10, 11, 12] { let (p, t) = p_stall(&hg, kk, 100000, 5); eprintln!("  chosen deck, table {kk}: {:.2}% bad games, {:.1} turns/game", p * 100.0, t); }
    // relabel colours 0..c-1 per axis (vertical labels start at 2000)
    println!("id,top,right,bottom,left");
    for (i, card) in d.iter().enumerate() {
        let f = |x: u16| if x >= 2000 { x - 2000 } else { x };
        println!("{},{},{},{},{}", i + 1, f(card[0]), f(card[1]), f(card[2]), f(card[3]));
    }
}
