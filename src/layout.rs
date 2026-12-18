//! Reconstruct where each card sits in the physical grid it was photographed in.
//!
//! The photos overlap, so cards seen in more than one photo tie the photos together.
//! Each photo gets a 2-D similarity transform (rotation, scale, translation) into a
//! shared frame: photos are placed greedily (most already-placed cards first), then
//! all transforms are refined a few times against the averaged card corners, ignoring
//! outlier cards. The shared frame is the seed photo's frame, deskewed so card edges are
//! axis-aligned and turned to the photo's EXIF display orientation. Card centres are then grouped into
//! rows and columns by the gaps between them.
//!
//! Cards that were only ever cut off by a photo edge can't be extracted, but their
//! partial outlines still land in the shared frame; empty grid cells they cover are
//! reported so the gaps are explained.

use crate::geom::{dist, Pt};
use serde::{Deserialize, Serialize};

/// One card seen in one photo: 4 corners in the photo's pixel frame, in the card's
/// canonical (mask) order: [mask top-left, top-right, bottom-right, bottom-left].
pub struct Obs {
    pub photo: usize,
    pub card: usize,
    pub pts: [Pt; 4],
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct GridPos {
    pub row: usize,
    pub col: usize,
    /// "x,y" = column,row counted from 1 in the displayed photo orientation, e.g. "4,2"
    pub label: String,
    /// centre in the shared frame, in card-short-side units
    pub x: f64,
    pub y: f64,
    /// clockwise quarter turns that rotate the mask into its orientation on the floor
    pub rot: u8,
    /// RMS disagreement between photos about this card's corners (card-short-side units)
    pub spread: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PartialCell {
    pub row: usize,
    pub col: usize,
    pub label: String,
    pub photos: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct LayoutInfo {
    pub rows: usize,
    pub cols: usize,
    /// photos that could not be linked to the others (share no card)
    pub unplaced_photos: Vec<String>,
    /// grid cells with no extracted card but where a cut-off card was seen
    pub partial_cells: Vec<PartialCell>,
    /// cells claimed by more than one card (should be empty)
    pub conflicts: Vec<String>,
}

/// x' = a·x − b·y + tx,  y' = b·x + a·y + ty
#[derive(Clone, Copy, Debug)]
struct Sim {
    a: f64,
    b: f64,
    tx: f64,
    ty: f64,
}

impl Sim {
    const ID: Sim = Sim { a: 1.0, b: 0.0, tx: 0.0, ty: 0.0 };
    fn apply(&self, p: Pt) -> Pt {
        (self.a * p.0 - self.b * p.1 + self.tx, self.b * p.0 + self.a * p.1 + self.ty)
    }
    /// Least-squares similarity mapping src -> dst (Umeyama, no reflection).
    fn fit(src: &[Pt], dst: &[Pt]) -> Option<Sim> {
        let n = src.len() as f64;
        if src.len() < 2 {
            return None;
        }
        let ms = (src.iter().map(|p| p.0).sum::<f64>() / n, src.iter().map(|p| p.1).sum::<f64>() / n);
        let md = (dst.iter().map(|p| p.0).sum::<f64>() / n, dst.iter().map(|p| p.1).sum::<f64>() / n);
        let (mut sxx, mut sxy, mut ss) = (0.0, 0.0, 0.0);
        for (s, d) in src.iter().zip(dst) {
            let (sx, sy) = (s.0 - ms.0, s.1 - ms.1);
            let (dx, dy) = (d.0 - md.0, d.1 - md.1);
            sxx += sx * dx + sy * dy;
            sxy += sx * dy - sy * dx;
            ss += sx * sx + sy * sy;
        }
        if ss < 1e-9 {
            return None;
        }
        let (a, b) = (sxx / ss, sxy / ss);
        Some(Sim { a, b, tx: md.0 - (a * ms.0 - b * ms.1), ty: md.1 - (b * ms.0 + a * ms.1) })
    }
}

#[allow(dead_code)]
fn row_label(r: usize) -> String {
    // A..Z, AA..AZ, ...
    let mut s = String::new();
    let mut n = r + 1;
    while n > 0 {
        let m = (n - 1) % 26;
        s.insert(0, (b'A' + m as u8) as char);
        n = (n - 1) / 26;
    }
    s
}

pub fn label(row: usize, col: usize) -> String {
    // x,y = column,row, both from 1
    format!("{},{}", col + 1, row + 1)
}

pub fn compute(
    photo_names: &[String],
    display_rot: &[u8],
    n_cards: usize,
    obs: &[Obs],
    partials: &[(usize, [Pt; 4])],
) -> (Vec<Option<GridPos>>, LayoutInfo) {
    let np = photo_names.len();
    let by_photo: Vec<Vec<&Obs>> = (0..np).map(|p| obs.iter().filter(|o| o.photo == p).collect()).collect();
    let mut xf: Vec<Option<Sim>> = vec![None; np];
    let mut glob: Vec<Option<[Pt; 4]>> = vec![None; n_cards];

    let recompute_glob = |xf: &[Option<Sim>], skip: &[bool]| -> Vec<Option<[Pt; 4]>> {
        let mut acc = vec![([(0.0, 0.0); 4], 0usize); n_cards];
        for (k, o) in obs.iter().enumerate() {
            if skip[k] {
                continue;
            }
            if let Some(t) = xf[o.photo] {
                for i in 0..4 {
                    let p = t.apply(o.pts[i]);
                    acc[o.card].0[i].0 += p.0;
                    acc[o.card].0[i].1 += p.1;
                }
                acc[o.card].1 += 1;
            }
        }
        acc.into_iter()
            .map(|(s, n)| if n == 0 { None } else { Some(s.map(|p| (p.0 / n as f64, p.1 / n as f64))) })
            .collect()
    };

    // Greedy placement, seeded by the photo with the most cards.
    let seed = (0..np).max_by_key(|&p| by_photo[p].len()).unwrap();
    xf[seed] = Some(Sim::ID);
    let no_skip = vec![false; obs.len()];
    glob = recompute_glob(&xf, &no_skip);
    loop {
        let next = (0..np)
            .filter(|&p| xf[p].is_none())
            .map(|p| (p, by_photo[p].iter().filter(|o| glob[o.card].is_some()).count()))
            .filter(|&(_, n)| n >= 1)
            .max_by_key(|&(_, n)| n);
        let Some((p, _)) = next else { break };
        let (mut s, mut d) = (Vec::new(), Vec::new());
        for o in &by_photo[p] {
            if let Some(g) = glob[o.card] {
                s.extend(o.pts);
                d.extend(g);
            }
        }
        xf[p] = Sim::fit(&s, &d);
        if xf[p].is_none() {
            break;
        }
        glob = recompute_glob(&xf, &no_skip);
    }

    // Card size in the shared frame, for thresholds.
    let short_side = {
        let mut v: Vec<f64> = glob.iter().flatten().map(|q| dist(q[0], q[1]).min(dist(q[1], q[2]))).collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        if v.is_empty() { 1.0 } else { v[v.len() / 2] }
    };

    // Refine: re-fit every photo against the consensus, dropping outlier observations.
    let mut skip = vec![false; obs.len()];
    for _ in 0..6 {
        for p in 0..np {
            if xf[p].is_none() {
                continue;
            }
            let (mut s, mut d) = (Vec::new(), Vec::new());
            for (k, o) in obs.iter().enumerate() {
                if o.photo != p || skip[k] {
                    continue;
                }
                if let Some(g) = glob[o.card] {
                    s.extend(o.pts);
                    d.extend(g);
                }
            }
            if let Some(t) = Sim::fit(&s, &d) {
                xf[p] = Some(t);
            }
        }
        glob = recompute_glob(&xf, &skip);
        for (k, o) in obs.iter().enumerate() {
            if let (Some(t), Some(g)) = (xf[o.photo], glob[o.card]) {
                let err = (0..4).map(|i| dist(t.apply(o.pts[i]), g[i])).sum::<f64>() / 4.0;
                skip[k] = err > 0.25 * short_side;
            }
        }
    }

    // Deskew: dominant card-edge angle (mod 90°), kept near the seed photo's axes.
    let (mut c4, mut s4) = (0.0, 0.0);
    for q in glob.iter().flatten() {
        for i in 0..4 {
            let (a, b) = (q[i], q[(i + 1) % 4]);
            let ang = (b.1 - a.1).atan2(b.0 - a.0);
            let w = dist(a, b);
            c4 += w * (4.0 * ang).cos();
            s4 += w * (4.0 * ang).sin();
        }
    }
    let theta = s4.atan2(c4) / 4.0;
    let (ct, st) = ((-theta).cos(), (-theta).sin());
    // ...then turn into the orientation the seed photo is displayed in (EXIF), so the
    // grid reads the way the photos look.
    let turns = display_rot.get(seed).copied().unwrap_or(0) % 4;
    let deskew = |p: Pt| {
        let mut v = ((ct * p.0 - st * p.1) / short_side, (st * p.0 + ct * p.1) / short_side);
        for _ in 0..turns {
            v = (-v.1, v.0); // 90° clockwise on screen (y down)
        }
        v
    };

    let mut cards: Vec<Option<(Pt, [Pt; 4], f64)>> = vec![None; n_cards];
    for c in 0..n_cards {
        if let Some(g) = glob[c] {
            let q = g.map(deskew);
            let ctr = (q.iter().map(|p| p.0).sum::<f64>() / 4.0, q.iter().map(|p| p.1).sum::<f64>() / 4.0);
            // spread: RMS of corner disagreement among this card's observations
            let (mut e, mut n) = (0.0, 0);
            for (k, o) in obs.iter().enumerate() {
                if o.card == c && !skip[k] {
                    if let Some(t) = xf[o.photo] {
                        for i in 0..4 {
                            e += dist(deskew(t.apply(o.pts[i])), q[i]).powi(2);
                            n += 1;
                        }
                    }
                }
            }
            cards[c] = Some((ctr, q, if n > 0 { (e / n as f64).sqrt() } else { 0.0 }));
        }
    }

    // Extents of a card along x and y in the deskewed frame.
    let placed: Vec<usize> = (0..n_cards).filter(|&c| cards[c].is_some()).collect();
    let ext = |f: fn(&Pt) -> f64| {
        let mut v: Vec<f64> = placed
            .iter()
            .map(|&c| {
                let q = cards[c].unwrap().1;
                let vs: Vec<f64> = q.iter().map(f).collect();
                vs.iter().cloned().fold(f64::MIN, f64::max) - vs.iter().cloned().fold(f64::MAX, f64::min)
            })
            .collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        v[v.len() / 2]
    };
    let (ex, ey) = (ext(|p| p.0), ext(|p| p.1));
    let xs: Vec<f64> = placed.iter().map(|&c| cards[c].unwrap().0 .0).collect();
    let ys: Vec<f64> = placed.iter().map(|&c| cards[c].unwrap().0 .1).collect();
    // A hand-laid grid drifts (rows/columns slowly slant), so global x/y clustering is
    // unreliable. Instead walk the neighbour graph: each step right is col+1, each step
    // down is row+1, measured in local pitches.
    let np_ = placed.len();
    let nearest_step = |along_x: bool| -> f64 {
        let mut v: Vec<f64> = (0..np_)
            .filter_map(|i| {
                (0..np_)
                    .filter(|&j| j != i)
                    .filter_map(|j| {
                        let (dx, dy) = (xs[j] - xs[i], ys[j] - ys[i]);
                        let (a, b, ea) = if along_x { (dx, dy, ey) } else { (dy, dx, ex) };
                        (a > 0.0 && b.abs() < 0.5 * ea).then_some(a)
                    })
                    .min_by(|a, b| a.partial_cmp(b).unwrap())
            })
            .collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        if v.is_empty() { if along_x { ex * 1.3 } else { ey * 1.3 } } else { v[v.len() / 2] }
    };
    let (px, py) = (nearest_step(true), nearest_step(false));
    // edges (i, j, dcol, drow), short ones first so the walk prefers direct neighbours
    let mut edges: Vec<(f64, usize, usize, i64, i64)> = Vec::new();
    for i in 0..np_ {
        for j in 0..np_ {
            if i == j {
                continue;
            }
            let (dx, dy) = (xs[j] - xs[i], ys[j] - ys[i]);
            let (fc, fr) = (dx / px, dy / py);
            let (rc, rr) = (fc.round(), fr.round());
            let horiz = dy.abs() < 0.5 * ey && rc >= 1.0 && rc <= 2.0 && (fc - rc).abs() < 0.3;
            let vert = dx.abs() < 0.5 * ex && rr >= 1.0 && rr <= 2.0 && (fr - rr).abs() < 0.3;
            if horiz {
                edges.push((fc.abs(), i, j, rc as i64, 0));
            } else if vert {
                edges.push((fr.abs(), i, j, 0, rr as i64));
            }
        }
    }
    edges.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    let mut adj: Vec<Vec<(usize, i64, i64)>> = vec![Vec::new(); np_];
    for &(_, i, j, dc, dr) in &edges {
        adj[i].push((j, dc, dr));
        adj[j].push((i, -dc, -dr));
    }
    let mut cell: Vec<Option<(i64, i64)>> = vec![None; np_];
    let mut comp_off = 0i64; // separate components (shouldn't happen) are placed below
    for start in 0..np_ {
        if cell[start].is_some() {
            continue;
        }
        cell[start] = Some((0, comp_off));
        let mut queue = std::collections::VecDeque::from([start]);
        let mut maxr = comp_off;
        while let Some(i) = queue.pop_front() {
            let (c, r) = cell[i].unwrap();
            maxr = maxr.max(r);
            for &(j, dc, dr) in &adj[i] {
                if cell[j].is_none() {
                    cell[j] = Some((c + dc, r + dr));
                    queue.push_back(j);
                }
            }
        }
        comp_off = maxr + 2;
    }
    let minc = cell.iter().flatten().map(|v| v.0).min().unwrap_or(0);
    let minr = cell.iter().flatten().map(|v| v.1).min().unwrap_or(0);
    let cx: Vec<usize> = cell.iter().map(|v| (v.unwrap().0 - minc) as usize).collect();
    let cy: Vec<usize> = cell.iter().map(|v| (v.unwrap().1 - minr) as usize).collect();
    let nrows = cy.iter().copied().max().map(|m| m + 1).unwrap_or(0);
    let ncols = cx.iter().copied().max().map(|m| m + 1).unwrap_or(0);

    let mut out: Vec<Option<GridPos>> = vec![None; n_cards];
    let mut occupied = std::collections::HashMap::new();
    let mut conflicts = Vec::new();
    for (k, &c) in placed.iter().enumerate() {
        let (ctr, q, spread) = cards[c].unwrap();
        let (row, col) = (cy[k], cx[k]);
        // mask +x axis = q0 -> q1; pick the quarter turn that best matches it
        let d = (q[1].0 - q[0].0, q[1].1 - q[0].1);
        let rot = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)]
            .iter()
            .enumerate()
            .max_by(|a, b| (a.1 .0 * d.0 + a.1 .1 * d.1).partial_cmp(&(b.1 .0 * d.0 + b.1 .1 * d.1)).unwrap())
            .unwrap()
            .0 as u8;
        if let Some(prev) = occupied.insert((row, col), c) {
            conflicts.push(format!("{} (cards {} and {})", label(row, col), prev, c));
        }
        out[c] = Some(GridPos { row, col, label: label(row, col), x: ctr.0, y: ctr.1, rot, spread });
    }

    // Cut-off cards: map their partial outlines, keep the ones over empty cells.
    let mut partial_cells: Vec<PartialCell> = Vec::new();
    for (p, quad) in partials {
        let Some(t) = xf[*p] else { continue };
        let q: Vec<Pt> = quad.iter().map(|&v| deskew(t.apply(v))).collect();
        let ctr = (q.iter().map(|p| p.0).sum::<f64>() / 4.0, q.iter().map(|p| p.1).sum::<f64>() / 4.0);
        // position relative to the nearest placed card, in local pitches
        let Some(k) = (0..np_).min_by(|&a, &b| {
            dist((xs[a], ys[a]), ctr).partial_cmp(&dist((xs[b], ys[b]), ctr)).unwrap()
        }) else { continue };
        let (fc, fr) = ((ctr.0 - xs[k]) / px, (ctr.1 - ys[k]) / py);
        let (rc, rr) = (fc.round(), fr.round());
        // a partial outline's centre is biased toward the visible part; be lenient
        if (fc - rc).abs() > 0.45 || (fr - rr).abs() > 0.45 {
            continue;
        }
        let (col, row) = (cx[k] as i64 + rc as i64, cy[k] as i64 + rr as i64);
        if col < 0 || row < 0 || col as usize >= ncols || row as usize >= nrows {
            continue;
        }
        let (row, col) = (row as usize, col as usize);
        if occupied.contains_key(&(row, col)) {
            continue;
        }
        let name = photo_names[*p].clone();
        match partial_cells.iter_mut().find(|pc| pc.row == row && pc.col == col) {
            Some(pc) => {
                if !pc.photos.contains(&name) {
                    pc.photos.push(name)
                }
            }
            None => partial_cells.push(PartialCell { row, col, label: label(row, col), photos: vec![name] }),
        }
    }
    partial_cells.sort_by_key(|p| (p.row, p.col));

    let info = LayoutInfo {
        rows: nrows,
        cols: ncols,
        unplaced_photos: (0..np).filter(|&p| xf[p].is_none()).map(|p| photo_names[p].clone()).collect(),
        partial_cells,
        conflicts,
    };
    (out, info)
}
