//! Edge matching: chains and grids of rectangular cards and square crops.
//!
//! Representation
//! --------------
//! A *region* is a rectangle of a card mask (the full card, or a W×W square crop at
//! vertical offset y that keeps the middle third of the card's height).
//! Each region has 4 physical sides; each side is summarised as a 256-bin bitset
//! (bin = ink present in a thin band along the side) in both reading directions,
//! giving 8 signatures per region. Bitsets make a seam comparison a handful of
//! popcounts.
//!
//! A *piece* is a region placed with a rotation (multiple of 90° clockwise). Its
//! placed T/R/B/L sides are just indices into the region's 8 signatures, so rotations
//! cost nothing. Sides are read left→right (T, B) and top→bottom (L, R), so a
//! horizontal seam compares A.R with B.L and a vertical seam A.B with B.T directly.
//!
//! Seam score: with tolerance-dilated bitsets, a *crossing* is a run of ink that meets
//! ink on the other side (a stroke continuing across the seam); *unmatched* counts ink
//! bins on either side with nothing opposite. cost = unmatched − α·crossings, and a
//! seam needs `crossings ≥ min_cross` (so empty–empty seams never count).
//!
//! Search
//! ------
//! For every piece we precompute its K best right- and below-neighbours (brute-force
//! popcount scan, parallel, ≤ `per_card` entries per neighbour card for diversity).
//! Chains and grids are then filled cell by cell in raster order with a beam search
//! over the kNN graph; cells with both a left and an upper neighbour check the second
//! seam exactly.

use anyhow::{Context, Result};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;

use crate::extract::CardsFile;

const L: usize = 256;
const NW: usize = L / 64;

#[derive(Clone, Debug)]
pub struct Params {
    pub alpha: f32,
    pub min_cross: u32,
    pub k: usize,
    pub per_card: usize,
    pub beam: usize,
    pub top: usize,
    pub crop_step: usize,
    pub band: usize,
    pub tol: usize,
    pub max_chain: usize,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            alpha: 6.0,
            min_cross: 2,
            k: 48,
            per_card: 3,
            beam: 30000,
            top: 40,
            crop_step: 16,
            band: 4,
            tol: 3,
            max_chain: 5,
        }
    }
}

#[derive(Clone, Copy)]
struct Sig {
    a: [u64; NW],
    d: [u64; NW],
}

impl Sig {
    fn from_bits(bits: &[bool], tol: usize) -> Sig {
        let mut a = [0u64; NW];
        let mut d = [0u64; NW];
        for i in 0..L {
            if bits[i] {
                a[i / 64] |= 1 << (i % 64);
                for j in i.saturating_sub(tol)..(i + tol + 1).min(L) {
                    d[j / 64] |= 1 << (j % 64);
                }
            }
        }
        Sig { a, d }
    }
}

/// (crossings, unmatched bins) for a seam between two sides read in the same direction.
/// A crossing is a contiguous run of ink that meets ink on the other side (within
/// tolerance) — i.e. one stroke continuing across the seam. Unmatched bins are ink on
/// either side with nothing opposite: strokes that dead-end, or width mismatch.
#[inline]
fn seam_counts(x: &Sig, y: &Sig) -> (u32, u32) {
    let (mut cross, mut u) = (0, 0);
    let mut carry = 0u64;
    for i in 0..NW {
        let m = (x.a[i] & y.d[i]) | (y.a[i] & x.d[i]);
        let prev = (m << 1) | carry;
        carry = m >> 63;
        cross += (m & !prev).count_ones();
        u += (x.a[i] & !y.d[i]).count_ones() + (y.a[i] & !x.d[i]).count_ones();
    }
    (cross, u)
}

struct Mask {
    w: usize,
    h: usize,
    ii: Vec<u32>, // integral image (w+1)*(h+1)
}

impl Mask {
    fn load(path: &Path) -> Result<Mask> {
        let img = image::open(path).with_context(|| format!("loading {}", path.display()))?.to_luma8();
        let (w, h) = (img.width() as usize, img.height() as usize);
        let mut ii = vec![0u32; (w + 1) * (h + 1)];
        for y in 0..h {
            let mut row = 0;
            for x in 0..w {
                row += (img.get_pixel(x as u32, y as u32)[0] < 128) as u32;
                ii[(y + 1) * (w + 1) + x + 1] = ii[y * (w + 1) + x + 1] + row;
            }
        }
        Ok(Mask { w, h, ii })
    }
    #[inline]
    fn sum(&self, x0: usize, y0: usize, x1: usize, y1: usize) -> u32 {
        let w1 = self.w + 1;
        self.ii[y1 * w1 + x1] + self.ii[y0 * w1 + x0] - self.ii[y0 * w1 + x1] - self.ii[y1 * w1 + x0]
    }
    /// Ink bits for the 4 sides (T, R, B, L) of a region, canonical reading direction.
    fn sides(&self, x0: usize, y0: usize, w: usize, h: usize, band: usize) -> [Vec<bool>; 4] {
        let horiz = |ya: usize, yb: usize| -> Vec<bool> {
            (0..L)
                .map(|i| {
                    let xa = x0 + i * w / L;
                    let xb = (x0 + (i + 1) * w / L).max(xa + 1);
                    let s = self.sum(xa, ya, xb, yb);
                    s as f32 >= 0.4 * ((xb - xa) * (yb - ya)) as f32
                })
                .collect()
        };
        let vert = |xa: usize, xb: usize| -> Vec<bool> {
            (0..L)
                .map(|i| {
                    let ya = y0 + i * h / L;
                    let yb = (y0 + (i + 1) * h / L).max(ya + 1);
                    let s = self.sum(xa, ya, xb, yb);
                    s as f32 >= 0.4 * ((xb - xa) * (yb - ya)) as f32
                })
                .collect()
        };
        [
            horiz(y0, y0 + band),
            vert(x0 + w - band, x0 + w),
            horiz(y0 + h - band, y0 + h),
            vert(x0, x0 + band),
        ]
    }
}

#[derive(Clone, Copy, Serialize, Debug)]
pub struct Piece {
    pub card: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub rot: u8,
    #[serde(skip)]
    sides: [u32; 4], // sig index for placed T, R, B, L
}

/// Placed side -> (physical side, reversed) after `r` clockwise quarter turns.
fn rot_map(r: u8) -> [(usize, bool); 4] {
    let mut m = [(0, false), (1, false), (2, false), (3, false)];
    for _ in 0..r {
        m = [(m[3].0, !m[3].1), m[0], (m[1].0, !m[1].1), m[2]];
    }
    m
}

struct PieceSet {
    pieces: Vec<Piece>,
    sigs: Vec<Sig>,
    right: Vec<Vec<(u32, f32)>>,
    below: Vec<Vec<(u32, f32)>>,
}

impl PieceSet {
    fn build(masks: &[Mask], square: bool, p: &Params) -> PieceSet {
        let mut pieces = Vec::new();
        let mut sigs = Vec::new();
        for (ci, m) in masks.iter().enumerate() {
            let (w, h) = (m.w, m.h);
            let regions: Vec<(usize, usize, usize)> = if square {
                // square W×W at offset y must contain rows [H/3, 2H/3]
                let lo = ((2 * h) as f64 / 3.0 - w as f64).ceil().max(0.0) as usize;
                let hi = ((h as f64 / 3.0).floor() as usize).min(h - w);
                let mut ys: Vec<usize> = (lo..=hi).step_by(p.crop_step.max(1)).collect();
                if *ys.last().unwrap() != hi {
                    ys.push(hi);
                }
                ys.into_iter().map(|y| (y, w, w)).collect()
            } else {
                vec![(0, w, h)]
            };
            for (y, rw, rh) in regions {
                let base = sigs.len() as u32;
                for bits in m.sides(0, y, rw, rh, p.band) {
                    let rev: Vec<bool> = bits.iter().rev().copied().collect();
                    sigs.push(Sig::from_bits(&bits, p.tol));
                    sigs.push(Sig::from_bits(&rev, p.tol));
                }
                let rots: &[u8] = if square { &[0, 1, 2, 3] } else { &[0, 2] };
                for &r in rots {
                    let mm = rot_map(r);
                    let sides = mm.map(|(s, rv)| base + (s * 2) as u32 + rv as u32);
                    let (pw, ph) = if r % 2 == 1 { (rh, rw) } else { (rw, rh) };
                    let _ = (pw, ph);
                    pieces.push(Piece { card: ci as u32, y: y as u32, w: rw as u32, h: rh as u32, rot: r, sides });
                }
            }
        }
        let mut ps = PieceSet { pieces, sigs, right: vec![], below: vec![] };
        ps.right = ps.knn(1, 3, p);
        ps.below = ps.knn(2, 0, p);
        ps
    }

    #[inline]
    fn cost(&self, a: u32, b: u32, p: &Params) -> Option<f32> {
        let (m, u) = seam_counts(&self.sigs[a as usize], &self.sigs[b as usize]);
        if m < p.min_cross {
            None
        } else {
            Some(u as f32 - p.alpha * m as f32)
        }
    }

    /// For each piece, best K pieces whose side `theirs` meets our side `mine`.
    fn knn(&self, mine: usize, theirs: usize, p: &Params) -> Vec<Vec<(u32, f32)>> {
        // pieces are stored grouped by card
        let mut groups: Vec<(usize, usize)> = Vec::new();
        let mut s = 0;
        for i in 1..=self.pieces.len() {
            if i == self.pieces.len() || self.pieces[i].card != self.pieces[s].card {
                groups.push((s, i));
                s = i;
            }
        }
        self.pieces
            .par_iter()
            .map(|a| {
                let sa = a.sides[mine];
                let mut cands: Vec<(u32, f32)> = Vec::new();
                let mut buf: Vec<(u32, f32)> = Vec::new();
                for &(g0, g1) in &groups {
                    if self.pieces[g0].card == a.card {
                        continue;
                    }
                    buf.clear();
                    for qi in g0..g1 {
                        if let Some(c) = self.cost(sa, self.pieces[qi].sides[theirs], p) {
                            buf.push((qi as u32, c));
                        }
                    }
                    buf.sort_by(|x, y| x.1.partial_cmp(&y.1).unwrap());
                    cands.extend(buf.iter().take(p.per_card));
                }
                cands.sort_by(|x, y| x.1.partial_cmp(&y.1).unwrap());
                cands.truncate(p.k);
                cands
            })
            .collect()
    }
}

#[derive(Clone)]
struct State {
    cells: Vec<u32>,
    cost: f32,
}

/// Beam search filling a rows×cols grid in raster order. Calls `emit` with the beam
/// after each completed cell (so chains get results for every length).
fn beam_search(ps: &PieceSet, rows: usize, cols: usize, p: &Params, mut emit: impl FnMut(usize, &[State])) {
    let n = rows * cols;
    let mut beam: Vec<State> = (0..ps.pieces.len() as u32).map(|i| State { cells: vec![i], cost: 0.0 }).collect();
    for t in 1..n {
        let (r, c) = (t / cols, t % cols);
        let mut next: Vec<State> = beam
            .par_iter()
            .flat_map_iter(|s| {
                let used: Vec<u32> = s.cells.iter().map(|&i| ps.pieces[i as usize].card).collect();
                let cands = if c > 0 { &ps.right[s.cells[t - 1] as usize] } else { &ps.below[s.cells[t - cols] as usize] };
                let up = if c > 0 && r > 0 { Some(s.cells[t - cols]) } else { None };
                cands.iter().filter_map(move |&(q, c1)| {
                    let qp = &ps.pieces[q as usize];
                    if used.contains(&qp.card) {
                        return None;
                    }
                    let mut cost = s.cost + c1;
                    if let Some(u) = up {
                        cost += ps.cost(ps.pieces[u as usize].sides[2], qp.sides[0], p)?;
                    }
                    let mut cells = s.cells.clone();
                    cells.push(q);
                    Some(State { cells, cost })
                })
            })
            .collect();
        next.par_sort_unstable_by(|a, b| a.cost.partial_cmp(&b.cost).unwrap());
        // Diversity: at most 3 states per card/rotation sequence (they differ only by crop).
        let mut seen: HashMap<Vec<u32>, u8> = HashMap::new();
        let mut kept = Vec::with_capacity(p.beam);
        for s in next {
            let key: Vec<u32> = s.cells.iter().map(|&i| {
                let pc = &ps.pieces[i as usize];
                pc.card * 4 + pc.rot as u32
            }).collect();
            let e = seen.entry(key).or_insert(0);
            if *e < 3 {
                *e += 1;
                kept.push(s);
                if kept.len() >= p.beam {
                    break;
                }
            }
        }
        beam = kept;
        emit(t + 1, &beam);
        if beam.is_empty() {
            break;
        }
    }
}

#[derive(Serialize)]
pub struct SeamOut {
    /// index of the two cells
    pub a: usize,
    pub b: usize,
    pub crossings: u32,
    pub unmatched: u32,
    pub cost: f32,
}

#[derive(Serialize)]
pub struct ResultOut {
    pub cost: f32,
    pub crossings: u32,
    pub unmatched: u32,
    pub cells: Vec<Piece>,
    pub seams: Vec<SeamOut>,
}

#[derive(Serialize)]
pub struct GroupOut {
    pub key: String,
    pub title: String,
    pub mode: String,
    pub rows: usize,
    pub cols: usize,
    pub searched_ms: u128,
    pub results: Vec<ResultOut>,
}

#[derive(Serialize)]
pub struct MatchFile {
    pub card_ids: Vec<String>,
    pub card_w: usize,
    pub card_h: usize,
    pub params: String,
    pub groups: Vec<GroupOut>,
}

fn describe(ps: &PieceSet, s: &State, rows: usize, cols: usize, p: &Params) -> ResultOut {
    let mut seams = Vec::new();
    let pc = |i: usize| &ps.pieces[s.cells[i] as usize];
    let mut add = |a: usize, b: usize, sa: u32, sb: u32| {
        let (m, u) = seam_counts(&ps.sigs[sa as usize], &ps.sigs[sb as usize]);
        seams.push(SeamOut { a, b, crossings: m, unmatched: u, cost: u as f32 - p.alpha * m as f32 });
    };
    for r in 0..rows {
        for c in 0..cols {
            let i = r * cols + c;
            if c + 1 < cols {
                add(i, i + 1, pc(i).sides[1], pc(i + 1).sides[3]);
            }
            if r + 1 < rows {
                add(i, i + cols, pc(i).sides[2], pc(i + cols).sides[0]);
            }
        }
    }
    let crossings = seams.iter().map(|s| s.crossings).sum();
    let unmatched = seams.iter().map(|s| s.unmatched).sum();
    ResultOut { cost: s.cost, crossings, unmatched, cells: s.cells.iter().map(|&i| ps.pieces[i as usize]).collect(), seams }
}

/// Canonical card-id layout under the grid's symmetries (180° always; 90° for square n×n).
fn canon_key(ps: &PieceSet, s: &State, rows: usize, cols: usize, square: bool) -> Vec<u32> {
    let ids: Vec<u32> = s.cells.iter().map(|&i| ps.pieces[i as usize].card).collect();
    let mut variants = vec![ids.clone(), ids.iter().rev().copied().collect()];
    if square && rows == cols {
        let n = rows;
        let rot90 = |v: &Vec<u32>| -> Vec<u32> {
            let mut o = vec![0; n * n];
            for r in 0..n {
                for c in 0..n {
                    o[c * n + (n - 1 - r)] = v[r * n + c];
                }
            }
            o
        };
        let a = rot90(&ids);
        let b = rot90(&a);
        let c = rot90(&b);
        variants.extend([a, b, c]);
    }
    if square && rows == 1 {
        // a horizontal square chain is the same as its vertical counterpart; reversal covers it
    }
    variants.into_iter().min().unwrap()
}

fn top_results(ps: &PieceSet, beam: &[State], rows: usize, cols: usize, square: bool, p: &Params) -> Vec<ResultOut> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for s in beam {
        if seen.insert(canon_key(ps, s, rows, cols, square)) {
            out.push(describe(ps, s, rows, cols, p));
            if out.len() >= p.top {
                break;
            }
        }
    }
    out
}

pub fn run(data: &Path, p: &Params) -> Result<()> {
    let t0 = std::time::Instant::now();
    let cards: CardsFile = serde_json::from_str(&std::fs::read_to_string(data.join("cards.json")).context("read cards.json — run `extract` first")?)?;
    let masks: Vec<Mask> = cards.cards.par_iter().map(|c| Mask::load(&data.join(&c.mask))).collect::<Result<_>>()?;
    println!("loaded {} masks in {:.0} ms", masks.len(), t0.elapsed().as_millis());

    let mut groups = Vec::new();
    for square in [false, true] {
        let tb = std::time::Instant::now();
        let ps = PieceSet::build(&masks, square, p);
        let mode = if square { "square" } else { "rect" };
        let nn_avg = ps.right.iter().map(|v| v.len()).sum::<usize>() as f32 / ps.pieces.len() as f32;
        println!(
            "[{mode}] {} pieces, {} side signatures, kNN built in {:.0} ms (avg {:.1} right-neighbours)",
            ps.pieces.len(),
            ps.sigs.len(),
            tb.elapsed().as_millis(),
            nn_avg
        );
        let mut shapes: Vec<(String, String, usize, usize, bool)> = Vec::new();
        // chains: emitted at every length from one beam search
        let chain_dirs: &[(&str, bool)] = if square { &[("h", false)] } else { &[("h", false), ("v", true)] };
        for &(dir, vertical) in chain_dirs {
            let ts = std::time::Instant::now();
            let (rows, cols) = if vertical { (p.max_chain, 1) } else { (1, p.max_chain) };
            let mut emitted: Vec<GroupOut> = Vec::new();
            beam_search(&ps, rows, cols, p, |len, beam| {
                let (r, c) = if vertical { (len, 1) } else { (1, len) };
                let title = match (square, vertical) {
                    (false, false) => format!("Rect chain ×{len} — side by side (long-edge seams)"),
                    (false, true) => format!("Rect chain ×{len} — stacked (short-edge seams)"),
                    (true, _) => format!("Square chain ×{len}"),
                };
                emitted.push(GroupOut {
                    key: format!("{mode}-chain-{dir}-{len}"),
                    title,
                    mode: mode.into(),
                    rows: r,
                    cols: c,
                    searched_ms: ts.elapsed().as_millis(),
                    results: top_results(&ps, beam, r, c, square, p),
                });
            });
            for g in &emitted {
                println!("  {:<28} {:>4} results, best cost {:>8.1}  ({} ms)", g.key, g.results.len(), g.results.first().map(|r| r.cost).unwrap_or(f32::NAN), g.searched_ms);
            }
            groups.extend(emitted);
        }
        let grids: &[(usize, usize)] = if square { &[(2, 2), (2, 3), (3, 3)] } else { &[(2, 2), (2, 3), (3, 2), (3, 3)] };
        for &(r, c) in grids {
            shapes.push((format!("{mode}-grid-{r}x{c}"), format!("{} grid {r}×{c}", if square { "Square" } else { "Rect" }), r, c, square));
        }
        for (key, title, r, c, sq) in shapes {
            let ts = std::time::Instant::now();
            let mut last: Vec<State> = Vec::new();
            beam_search(&ps, r, c, p, |len, beam| {
                if len == r * c {
                    last = beam.to_vec();
                }
            });
            let results = top_results(&ps, &last, r, c, sq, p);
            let g = GroupOut { key, title, mode: mode.into(), rows: r, cols: c, searched_ms: ts.elapsed().as_millis(), results };
            println!("  {:<28} {:>4} results, best cost {:>8.1}  ({} ms)", g.key, g.results.len(), g.results.first().map(|r| r.cost).unwrap_or(f32::NAN), g.searched_ms);
            groups.push(g);
        }
    }
    let out = MatchFile {
        card_ids: cards.cards.iter().map(|c| c.id.clone()).collect(),
        card_w: cards.width,
        card_h: cards.height,
        params: format!("{p:?}"),
        groups,
    };
    std::fs::write(data.join("matches.json"), serde_json::to_string(&out)?)?;
    println!("wrote matches.json in {:.2}s total", t0.elapsed().as_secs_f64());
    Ok(())
}
