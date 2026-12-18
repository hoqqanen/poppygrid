//! Photo -> per-card binary ink masks.
//!
//! Pipeline per photo:
//!   1. decode (HEIC via macOS `sips`, cached as PNG), convert to gray
//!   2. coarse card segmentation at 1/4 scale: Otsu "paper" threshold, morphological
//!      closing (bridges ink strokes), hole fill, connected components
//!   3. reject components touching the photo border (partial cards), wrong aspect/size
//!   4. coarse quad from min-area rect + hull, refined at full res by fitting each
//!      edge's paper->felt transition with a robust line fit
//!   5. perspective-rectify to a fixed portrait size, adaptive (illumination
//!      normalised) threshold for black ink
//! Then de-duplicate cards seen in several photos.

use crate::geom::*;
use anyhow::{bail, Context, Result};
use image::{GrayImage, Luma, Rgb, RgbImage};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Gray {
    pub w: usize,
    pub h: usize,
    pub d: Vec<f32>,
}

impl Gray {
    pub fn from_rgb(img: &RgbImage) -> Gray {
        let (w, h) = (img.width() as usize, img.height() as usize);
        let d = img
            .as_raw()
            .chunks_exact(3)
            .map(|p| 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32)
            .collect();
        Gray { w, h, d }
    }
    #[inline]
    pub fn get(&self, x: usize, y: usize) -> f32 {
        self.d[y * self.w + x]
    }
    /// Bilinear sample; pixel (i,j) has its centre at (i+0.5, j+0.5).
    #[inline]
    pub fn sample(&self, x: f64, y: f64) -> f32 {
        let x = (x - 0.5).clamp(0.0, (self.w - 1) as f64);
        let y = (y - 0.5).clamp(0.0, (self.h - 1) as f64);
        let x0 = x.floor() as usize;
        let y0 = y.floor() as usize;
        let x1 = (x0 + 1).min(self.w - 1);
        let y1 = (y0 + 1).min(self.h - 1);
        let fx = (x - x0 as f64) as f32;
        let fy = (y - y0 as f64) as f32;
        let a = self.get(x0, y0) * (1.0 - fx) + self.get(x1, y0) * fx;
        let b = self.get(x0, y1) * (1.0 - fx) + self.get(x1, y1) * fx;
        a * (1.0 - fy) + b * fy
    }
    pub fn downscale(&self, f: usize) -> Gray {
        let (w, h) = (self.w / f, self.h / f);
        let mut d = vec![0.0; w * h];
        let inv = 1.0 / (f * f) as f32;
        for y in 0..h {
            for x in 0..w {
                let mut s = 0.0;
                for yy in 0..f {
                    let row = (y * f + yy) * self.w + x * f;
                    for xx in 0..f {
                        s += self.d[row + xx];
                    }
                }
                d[y * w + x] = s * inv;
            }
        }
        Gray { w, h, d }
    }
}

fn sample_rgb(img: &RgbImage, x: f64, y: f64) -> [u8; 3] {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let x = (x - 0.5).clamp(0.0, (w - 1) as f64);
    let y = (y - 0.5).clamp(0.0, (h - 1) as f64);
    let x0 = x.floor() as u32;
    let y0 = y.floor() as u32;
    let x1 = (x0 + 1).min(w as u32 - 1);
    let y1 = (y0 + 1).min(h as u32 - 1);
    let fx = (x - x0 as f64) as f32;
    let fy = (y - y0 as f64) as f32;
    let (p00, p10, p01, p11) = (img.get_pixel(x0, y0), img.get_pixel(x1, y0), img.get_pixel(x0, y1), img.get_pixel(x1, y1));
    let mut out = [0u8; 3];
    for c in 0..3 {
        let a = p00[c] as f32 * (1.0 - fx) + p10[c] as f32 * fx;
        let b = p01[c] as f32 * (1.0 - fx) + p11[c] as f32 * fx;
        out[c] = (a * (1.0 - fy) + b * fy).round() as u8;
    }
    out
}

fn otsu(hist: &[u64]) -> usize {
    let total: u64 = hist.iter().sum();
    let sum: f64 = hist.iter().enumerate().map(|(i, &c)| i as f64 * c as f64).sum();
    let (mut wb, mut sb, mut best, mut best_t) = (0u64, 0f64, -1f64, 0usize);
    for t in 0..hist.len() {
        wb += hist[t];
        if wb == 0 {
            continue;
        }
        let wf = total - wb;
        if wf == 0 {
            break;
        }
        sb += t as f64 * hist[t] as f64;
        let mb = sb / wb as f64;
        let mf = (sum - sb) / wf as f64;
        let between = wb as f64 * wf as f64 * (mb - mf).powi(2);
        if between > best {
            best = between;
            best_t = t;
        }
    }
    best_t
}

/// Square dilation of radius r using separable sliding counts.
fn dilate(m: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    let mut tmp = vec![false; w * h];
    for y in 0..h {
        let row = &m[y * w..(y + 1) * w];
        let mut pre = vec![0u32; w + 1];
        for x in 0..w {
            pre[x + 1] = pre[x] + row[x] as u32;
        }
        for x in 0..w {
            let a = x.saturating_sub(r);
            let b = (x + r + 1).min(w);
            tmp[y * w + x] = pre[b] > pre[a];
        }
    }
    let mut out = vec![false; w * h];
    let mut pre = vec![0u32; h + 1];
    for x in 0..w {
        for y in 0..h {
            pre[y + 1] = pre[y] + tmp[y * w + x] as u32;
        }
        for y in 0..h {
            let a = y.saturating_sub(r);
            let b = (y + r + 1).min(h);
            out[y * w + x] = pre[b] > pre[a];
        }
    }
    out
}

fn erode(m: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    let inv: Vec<bool> = m.iter().map(|&b| !b).collect();
    dilate(&inv, w, h, r).into_iter().map(|b| !b).collect()
}

/// Label 4-connected components of `true` pixels. Returns (labels, count); label 0 = background.
fn label(m: &[bool], w: usize, h: usize, eight: bool) -> (Vec<u32>, usize) {
    let mut lab = vec![0u32; w * h];
    let mut n = 0u32;
    let mut stack = Vec::new();
    for s in 0..w * h {
        if !m[s] || lab[s] != 0 {
            continue;
        }
        n += 1;
        lab[s] = n;
        stack.push(s);
        while let Some(p) = stack.pop() {
            let (x, y) = ((p % w) as isize, (p / w) as isize);
            let mut visit = |dx: isize, dy: isize, stack: &mut Vec<usize>| {
                let (nx, ny) = (x + dx, y + dy);
                if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                    let q = ny as usize * w + nx as usize;
                    if m[q] && lab[q] == 0 {
                        lab[q] = n;
                        stack.push(q);
                    }
                }
            };
            visit(1, 0, &mut stack);
            visit(-1, 0, &mut stack);
            visit(0, 1, &mut stack);
            visit(0, -1, &mut stack);
            if eight {
                visit(1, 1, &mut stack);
                visit(-1, 1, &mut stack);
                visit(1, -1, &mut stack);
                visit(-1, -1, &mut stack);
            }
        }
    }
    (lab, n as usize)
}

#[derive(Clone, Debug)]
pub struct Detected {
    pub quad: [Pt; 4], // ordered clockwise from top-left, full-res coords
    pub refined: bool,
}

#[derive(Default)]
pub struct DetectDebug {
    pub rejected: Vec<([Pt; 4], &'static str)>,
}

const COARSE: usize = 4;

/// Per-pixel paper/background threshold: midpoint of local low/high percentiles over a
/// wide neighbourhood; falls back to the global threshold where there is no contrast.
fn local_threshold(d: &[f32], w: usize, h: usize, global: f32) -> Vec<f32> {
    let bs = 24;
    let nb = 3; // neighbourhood radius in blocks
    let (gw, gh) = ((w + bs - 1) / bs, (h + bs - 1) / bs);
    let mut hists = vec![[0u32; 64]; gw * gh];
    for y in 0..h {
        for x in 0..w {
            hists[(y / bs) * gw + x / bs][(d[y * w + x].clamp(0.0, 255.0) as usize) / 4] += 1;
        }
    }
    let mut tgrid = vec![global; gw * gh];
    for by in 0..gh {
        for bx in 0..gw {
            let mut hsum = [0u32; 64];
            for yy in by.saturating_sub(nb)..(by + nb + 1).min(gh) {
                for xx in bx.saturating_sub(nb)..(bx + nb + 1).min(gw) {
                    for k in 0..64 {
                        hsum[k] += hists[yy * gw + xx][k];
                    }
                }
            }
            let tot: u32 = hsum.iter().sum();
            let pct = |p: f32| {
                let target = (tot as f32 * p) as u32;
                let mut acc = 0;
                for k in 0..64 {
                    acc += hsum[k];
                    if acc > target {
                        return (k * 4 + 2) as f32;
                    }
                }
                254.0
            };
            let (lo, hi) = (pct(0.10), pct(0.95));
            if hi > 1.8 * lo && hi - lo > 40.0 {
                tgrid[by * gw + bx] = 0.5 * (lo + hi);
            }
        }
    }
    let mut out = vec![0f32; w * h];
    for y in 0..h {
        let fy = ((y as f32 + 0.5) / bs as f32 - 0.5).clamp(0.0, (gh - 1) as f32);
        let (y0, ty) = (fy.floor() as usize, fy - fy.floor());
        let y1 = (y0 + 1).min(gh - 1);
        for x in 0..w {
            let fx = ((x as f32 + 0.5) / bs as f32 - 0.5).clamp(0.0, (gw - 1) as f32);
            let (x0, tx) = (fx.floor() as usize, fx - fx.floor());
            let x1 = (x0 + 1).min(gw - 1);
            let a = tgrid[y0 * gw + x0] * (1.0 - tx) + tgrid[y0 * gw + x1] * tx;
            let b = tgrid[y1 * gw + x0] * (1.0 - tx) + tgrid[y1 * gw + x1] * tx;
            out[y * w + x] = a * (1.0 - ty) + b * ty;
        }
    }
    out
}

pub fn detect_cards(g: &Gray) -> (Vec<Detected>, f32, DetectDebug) {
    let mut dbg = DetectDebug::default();
    let c = g.downscale(COARSE);
    let (w, h) = (c.w, c.h);
    let mut hist = [0u64; 256];
    for &v in &c.d {
        hist[v.clamp(0.0, 255.0) as usize] += 1;
    }
    let thr = otsu(&hist) as f32;
    // Local threshold so shadowed cards still read as paper: compare to the local mean.
    let lt = local_threshold(&c.d, w, h, thr);
    let light: Vec<bool> = (0..w * h).map(|i| c.d[i] > lt[i]).collect();
    // Progressive closing: small radii first so neighbouring cards don't merge; a card
    // split by a thick ink stroke fails the shape tests and is retried at a larger
    // radius once its already-accepted neighbours have been removed.
    let mut claimed = vec![false; w * h];
    let min_area = w * h / 300;
    let mut cands: Vec<([Pt; 4], f64)> = Vec::new();
    let radii = [2usize, 4, 7, 10];
    for (ri, &r) in radii.iter().enumerate() {
        let last = ri + 1 == radii.len();
        let block = dilate(&claimed, w, h, r + 2);
        let avail: Vec<bool> = (0..w * h).map(|i| light[i] && !block[i]).collect();
        let closed = erode(&dilate(&avail, w, h, r), w, h, r);
        // Hole fill: anything not reachable from the border through non-card pixels.
        let bg: Vec<bool> = closed.iter().map(|&b| !b).collect();
        let (bl, _) = label(&bg, w, h, false);
        let mut outside = vec![false; bl.iter().copied().max().unwrap_or(0) as usize + 1];
        for x in 0..w {
            outside[bl[x] as usize] = true;
            outside[bl[(h - 1) * w + x] as usize] = true;
        }
        for y in 0..h {
            outside[bl[y * w] as usize] = true;
            outside[bl[y * w + w - 1] as usize] = true;
        }
        let filled: Vec<bool> = (0..w * h).map(|i| closed[i] || !outside[bl[i] as usize]).collect();
        let (lab, n) = label(&filled, w, h, false);

        struct Comp {
            area: usize,
            x0: usize,
            y0: usize,
            x1: usize,
            y1: usize,
            boundary: Vec<Pt>,
        }
        let mut comps: Vec<Comp> = (0..=n)
            .map(|_| Comp { area: 0, x0: usize::MAX, y0: usize::MAX, x1: 0, y1: 0, boundary: vec![] })
            .collect();
        for y in 0..h {
            for x in 0..w {
                let l = lab[y * w + x] as usize;
                if l == 0 {
                    continue;
                }
                let cp = &mut comps[l];
                cp.area += 1;
                cp.x0 = cp.x0.min(x);
                cp.y0 = cp.y0.min(y);
                cp.x1 = cp.x1.max(x);
                cp.y1 = cp.y1.max(y);
                let edge = x == 0
                    || y == 0
                    || x == w - 1
                    || y == h - 1
                    || lab[y * w + x - 1] as usize != l
                    || lab[y * w + x + 1] as usize != l
                    || lab[(y - 1) * w + x] as usize != l
                    || lab[(y + 1) * w + x] as usize != l;
                if edge {
                    let s = COARSE as f64;
                    for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                        cp.boundary.push(((x as f64 + dx) * s, (y as f64 + dy) * s));
                    }
                }
            }
        }
        let claim = |l: usize, claimed: &mut Vec<bool>| {
            for i in 0..w * h {
                if lab[i] as usize == l {
                    claimed[i] = true;
                }
            }
        };
        for (l, cp) in comps.into_iter().enumerate().skip(1) {
            if cp.area < min_area {
                continue;
            }
            let hull = convex_hull(cp.boundary);
            let (rect, rarea) = min_area_rect(&hull);
            let rect = order_quad(rect);
            let touches = cp.x0 <= 1 || cp.y0 <= 1 || cp.x1 + 2 >= w || cp.y1 + 2 >= h;
            let s1 = dist(rect[0], rect[1]);
            let s2 = dist(rect[1], rect[2]);
            let aspect = s1.min(s2) / s1.max(s2);
            let fill = (cp.area * COARSE * COARSE) as f64 / rarea;
            let shape_ok = (0.5..=0.75).contains(&aspect) && fill >= 0.9;
            if touches {
                // a partial card: take it out of play so it can't merge later
                if shape_ok || fill >= 0.9 {
                    claim(l, &mut claimed);
                }
                if last || shape_ok {
                    dbg.rejected.push((rect, "border"));
                }
                continue;
            }
            if !shape_ok {
                if last {
                    dbg.rejected.push((rect, "shape"));
                }
                continue;
            }
            claim(l, &mut claimed);
            // Coarse corners: hull point nearest each rect corner.
            let mut quad = rect;
            for k in 0..4 {
                quad[k] = *hull
                    .iter()
                    .min_by(|a, b| dist(**a, rect[k]).partial_cmp(&dist(**b, rect[k])).unwrap())
                    .unwrap();
            }
            cands.push((order_quad(quad), rarea));
        }
    }
    // Cards in one photo are all about the same size.
    let mut areas: Vec<f64> = cands.iter().map(|c| c.1).collect();
    areas.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let med = if areas.is_empty() { 0.0 } else { areas[areas.len() / 2] };
    let mut out = Vec::new();
    for (q, a) in cands {
        if a < 0.6 * med || a > 1.6 * med {
            dbg.rejected.push((q, "size"));
            continue;
        }
        match refine_quad(g, &q, thr) {
            Some(rq) => out.push(Detected { quad: rq, refined: true }),
            None => out.push(Detected { quad: q, refined: false }),
        }
    }
    (out, thr, dbg)
}

/// Refine each edge by locating the paper -> background transition along normals.
fn refine_quad(g: &Gray, q: &[Pt; 4], paper_thr: f32) -> Option<[Pt; 4]> {
    let mut lines = Vec::with_capacity(4);
    for i in 0..4 {
        let a = q[i];
        let b = q[(i + 1) % 4];
        let len = dist(a, b);
        let d = ((b.0 - a.0) / len, (b.1 - a.1) / len);
        let n = (d.1, -d.0); // outward for clockwise-on-screen ordering
        let mut pts = Vec::new();
        let samples = 120;
        let reach = 28i32;
        for s in 0..samples {
            let t = 0.06 + 0.88 * s as f64 / (samples - 1) as f64;
            let p = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            let prof: Vec<f32> = (-reach..=reach)
                .map(|k| g.sample(p.0 + n.0 * k as f64, p.1 + n.1 * k as f64))
                .collect();
            let mut best = (0.0f32, 0usize);
            for j in 2..prof.len() - 2 {
                let drop = (prof[j - 2] + prof[j - 1]) - (prof[j + 1] + prof[j + 2]);
                if drop > best.0 {
                    best = (drop, j);
                }
            }
            let j = best.1;
            if best.0 < 30.0 || j < 5 || j + 5 >= prof.len() {
                continue;
            }
            // inside must be paper, outside must not be
            let _ = paper_thr;
            if prof[j - 5] < 1.5 * prof[j + 5] || prof[j - 5] < 60.0 {
                continue;
            }
            // sub-pixel: where the profile crosses the midpoint between the two levels
            let hi = prof[j - 4];
            let lo = prof[j + 4];
            let mid = 0.5 * (hi + lo);
            let mut off = j as f64;
            for k in j - 3..j + 3 {
                if prof[k] >= mid && prof[k + 1] < mid {
                    off = k as f64 + ((prof[k] - mid) / (prof[k] - prof[k + 1])) as f64;
                    break;
                }
            }
            let dd = off - reach as f64 + 0.5; // boundary between samples
            pts.push((p.0 + n.0 * dd, p.1 + n.1 * dd));
        }
        if pts.len() < samples / 4 {
            return None;
        }
        let (line, rms) = fit_line_robust(&pts)?;
        if rms > 3.0 {
            return None;
        }
        lines.push(line);
    }
    let mut out = [(0.0, 0.0); 4];
    for i in 0..4 {
        let p = intersect(&lines[(i + 3) % 4], &lines[i])?;
        if dist(p, q[i]) > 40.0 {
            return None;
        }
        out[i] = p;
    }
    Some(out)
}

/// Put a quad into portrait orientation: edge 0 (q0->q1) is a short edge.
fn portrait(q: [Pt; 4]) -> [Pt; 4] {
    let e0 = dist(q[0], q[1]) + dist(q[2], q[3]);
    let e1 = dist(q[1], q[2]) + dist(q[3], q[0]);
    if e0 > e1 {
        [q[1], q[2], q[3], q[0]]
    } else {
        q
    }
}

pub struct Warped {
    pub gray: Vec<f32>,
    pub color: RgbImage,
}

/// Rectify the quad to w x h. `margin` (output px) is trimmed off every side so no
/// background bleeds into the edge rows.
fn warp(img: &RgbImage, g: &Gray, q: &[Pt; 4], w: usize, h: usize, margin: f64) -> Warped {
    let (wf, hf) = (w as f64, h as f64);
    let dst = [(-margin, -margin), (wf + margin, -margin), (wf + margin, hf + margin), (-margin, hf + margin)];
    let hm = homography(&dst, q);
    let mut gray = vec![0f32; w * h];
    let mut color = RgbImage::new(w as u32, h as u32);
    for y in 0..h {
        for x in 0..w {
            let (sx, sy) = apply_h(&hm, x as f64 + 0.5, y as f64 + 0.5);
            gray[y * w + x] = g.sample(sx, sy);
            color.put_pixel(x as u32, y as u32, Rgb(sample_rgb(img, sx, sy)));
        }
    }
    Warped { gray, color }
}

/// Illumination-normalised ink threshold. Returns mask with 1 = ink.
pub fn ink_mask(g: &[f32], w: usize, h: usize) -> (Vec<u8>, f32) {
    let bs = 32;
    let (gw, gh) = ((w + bs - 1) / bs, (h + bs - 1) / bs);
    let mut grid = vec![0f32; gw * gh];
    for by in 0..gh {
        for bx in 0..gw {
            let mut v: Vec<f32> = Vec::with_capacity(bs * bs);
            for y in by * bs..((by + 1) * bs).min(h) {
                for x in bx * bs..((bx + 1) * bs).min(w) {
                    v.push(g[y * w + x]);
                }
            }
            let k = (v.len() as f32 * 0.95) as usize;
            let k = k.min(v.len() - 1);
            v.select_nth_unstable_by(k, |a, b| a.partial_cmp(b).unwrap());
            grid[by * gw + bx] = v[k];
        }
    }
    // Blocks lying inside big ink areas have no paper: mark invalid, inpaint from neighbours.
    let mut sorted = grid.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let paper = sorted[sorted.len() * 3 / 4];
    let mut valid: Vec<bool> = grid.iter().map(|&v| v >= 0.7 * paper).collect();
    while valid.iter().any(|v| !v) {
        let (g0, v0) = (grid.clone(), valid.clone());
        let mut progressed = false;
        for by in 0..gh {
            for bx in 0..gw {
                if v0[by * gw + bx] {
                    continue;
                }
                let (mut s, mut c) = (0f32, 0);
                for yy in by.saturating_sub(1)..(by + 2).min(gh) {
                    for xx in bx.saturating_sub(1)..(bx + 2).min(gw) {
                        if v0[yy * gw + xx] {
                            s += g0[yy * gw + xx];
                            c += 1;
                        }
                    }
                }
                if c > 0 {
                    grid[by * gw + bx] = s / c as f32;
                    valid[by * gw + bx] = true;
                    progressed = true;
                }
            }
        }
        if !progressed {
            break;
        }
    }
    // Max over a neighbourhood: blocks that are mostly ink borrow nearby paper level.
    let mut grid2 = grid.clone();
    for by in 0..gh {
        for bx in 0..gw {
            let mut m = 0f32;
            for yy in by.saturating_sub(1)..(by + 2).min(gh) {
                for xx in bx.saturating_sub(1)..(bx + 2).min(gw) {
                    m = m.max(grid[yy * gw + xx]);
                }
            }
            grid2[by * gw + bx] = m;
        }
    }
    let bgat = |x: usize, y: usize| -> f32 {
        let fx = ((x as f32 + 0.5) / bs as f32 - 0.5).clamp(0.0, (gw - 1) as f32);
        let fy = ((y as f32 + 0.5) / bs as f32 - 0.5).clamp(0.0, (gh - 1) as f32);
        let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(gw - 1), (y0 + 1).min(gh - 1));
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let a = grid2[y0 * gw + x0] * (1.0 - tx) + grid2[y0 * gw + x1] * tx;
        let b = grid2[y1 * gw + x0] * (1.0 - tx) + grid2[y1 * gw + x1] * tx;
        a * (1.0 - ty) + b * ty
    };
    let mut ratio = vec![0f32; w * h];
    let mut hist = vec![0u64; 256];
    for y in 0..h {
        for x in 0..w {
            let r = g[y * w + x] / bgat(x, y).max(1.0);
            ratio[y * w + x] = r;
            hist[((r * 200.0) as usize).min(255)] += 1;
        }
    }
    let t = (otsu(&hist) as f32 / 200.0).clamp(0.35, 0.7);
    let mut m: Vec<u8> = ratio.iter().map(|&r| (r < t) as u8).collect();
    // Drop isolated specks (dust, paper texture).
    let mb: Vec<bool> = m.iter().map(|&v| v == 1).collect();
    let (lab, n) = label(&mb, w, h, true);
    let mut sizes = vec![0usize; n + 1];
    for &l in &lab {
        sizes[l as usize] += 1;
    }
    for i in 0..w * h {
        if lab[i] != 0 && sizes[lab[i] as usize] < 10 {
            m[i] = 0;
        }
    }
    fill_specular_holes(&mut m, w, h);
    (m, t)
}

/// Glossy ink blobs reflect light, leaving bright "holes" inside thick black areas.
/// Fill enclosed paper regions whose surrounding ring (RING px thick) is entirely ink;
/// genuine paper enclosed by thin strokes fails that test and is kept.
fn fill_specular_holes(m: &mut [u8], w: usize, h: usize) {
    const RING: isize = 7;
    let paper: Vec<bool> = m.iter().map(|&v| v == 0).collect();
    let (lab, n) = label(&paper, w, h, false);
    let mut pix: Vec<Vec<usize>> = vec![Vec::new(); n + 1];
    let mut border = vec![false; n + 1];
    for i in 0..w * h {
        let l = lab[i] as usize;
        if l == 0 {
            continue;
        }
        if pix[l].len() <= 4000 {
            pix[l].push(i);
        }
        let (x, y) = (i % w, i / w);
        if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
            border[l] = true;
        }
    }
    for l in 1..=n {
        if border[l] || pix[l].len() > 4000 {
            continue;
        }
        let ok = pix[l].iter().all(|&i| {
            let (x, y) = ((i % w) as isize, (i / w) as isize);
            for dy in -RING..=RING {
                for dx in -RING..=RING {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                        return false;
                    }
                    let q = ny as usize * w + nx as usize;
                    if m[q] == 0 && lab[q] as usize != l {
                        return false;
                    }
                }
            }
            true
        });
        if ok {
            for &i in &pix[l] {
                m[i] = 1;
            }
        }
    }
}

// ---------------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Sighting {
    pub photo: String,
    pub quad: [[f64; 2]; 4],
    pub area: f64,
    pub refined: bool,
    /// distance to the representative's mask (0 for the representative)
    pub dist: f64,
    /// sighting is rotated 180 relative to the representative
    pub flipped: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct CardInfo {
    pub id: String,
    pub mask: String,
    pub photo: String,
    pub ink_fraction: f64,
    pub threshold: f32,
    pub sightings: Vec<Sighting>,
    /// position in the photographed grid (None if its photos couldn't be linked)
    #[serde(default)]
    pub grid: Option<crate::layout::GridPos>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct CardsFile {
    pub width: usize,
    pub height: usize,
    pub aspect: f64,
    pub photos: Vec<PhotoInfo>,
    pub cards: Vec<CardInfo>,
    #[serde(default)]
    pub layout: Option<crate::layout::LayoutInfo>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PhotoInfo {
    pub name: String,
    pub debug: String,
    pub detected: usize,
}

fn photo_inputs(raw: &Path) -> Result<Vec<PathBuf>> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(raw)
        .with_context(|| format!("reading {}", raw.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            matches!(
                p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(),
                Some("heic" | "jpg" | "jpeg" | "png")
            )
        })
        .collect();
    v.sort();
    Ok(v)
}

fn load_photo(p: &Path, cache: &Path) -> Result<RgbImage> {
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let path = if ext == "heic" {
        let out = cache.join(format!("{}.png", p.file_stem().unwrap().to_string_lossy()));
        if !out.exists() {
            let st = Command::new("sips")
                .args(["-s", "format", "png"])
                .arg(p)
                .arg("--out")
                .arg(&out)
                .output()
                .context("running sips (macOS) to decode HEIC")?;
            if !st.status.success() {
                bail!("sips failed on {}", p.display());
            }
        }
        out
    } else {
        p.to_path_buf()
    };
    Ok(image::open(&path).with_context(|| format!("decoding {}", path.display()))?.to_rgb8())
}

/// Clockwise quarter turns needed to display the photo upright (EXIF orientation).
fn display_rotation(p: &Path, cache: &Path) -> u8 {
    use image::{metadata::Orientation, ImageDecoder};
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let jpg = if ext == "heic" {
        // sips keeps the orientation tag when writing JPEG; a tiny thumbnail is enough
        let out = cache.join(format!("{}.thumb.jpg", p.file_stem().unwrap().to_string_lossy()));
        if !out.exists() {
            let ok = Command::new("sips")
                .args(["-s", "format", "jpeg", "-Z", "64"])
                .arg(p)
                .arg("--out")
                .arg(&out)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);
            if !ok {
                return 0;
            }
        }
        out
    } else if ext == "jpg" || ext == "jpeg" {
        p.to_path_buf()
    } else {
        return 0;
    };
    let Ok(f) = std::fs::File::open(&jpg) else { return 0 };
    let Ok(mut dec) = image::codecs::jpeg::JpegDecoder::new(std::io::BufReader::new(f)) else { return 0 };
    match dec.orientation() {
        Ok(Orientation::Rotate90) | Ok(Orientation::Rotate90FlipH) => 1,
        Ok(Orientation::Rotate180) | Ok(Orientation::FlipVertical) => 2,
        Ok(Orientation::Rotate270) | Ok(Orientation::Rotate270FlipH) => 3,
        _ => 0,
    }
}

fn draw_line(img: &mut RgbImage, a: Pt, b: Pt, c: [u8; 3], thick: i32) {
    let n = (dist(a, b).ceil() as usize).max(1);
    for i in 0..=n {
        let t = i as f64 / n as f64;
        let (x, y) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        for dy in -thick..=thick {
            for dx in -thick..=thick {
                let (px, py) = (x as i32 + dx, y as i32 + dy);
                if px >= 0 && py >= 0 && (px as u32) < img.width() && (py as u32) < img.height() {
                    img.put_pixel(px as u32, py as u32, Rgb(c));
                }
            }
        }
    }
}

struct RawCard {
    photo: String,
    quad: [Pt; 4],
    refined: bool,
    area: f64,
    mask: Vec<u8>,
    color: RgbImage,
    threshold: f32,
}

fn thumb(mask: &[u8], w: usize, h: usize, tw: usize, th: usize, rot180: bool) -> Vec<f32> {
    let mut t = vec![0f32; tw * th];
    for y in 0..h {
        for x in 0..w {
            let (xx, yy) = if rot180 { (w - 1 - x, h - 1 - y) } else { (x, y) };
            t[(yy * th / h) * tw + xx * tw / w] += mask[y * w + x] as f32;
        }
    }
    let cell = (w * h) as f32 / (tw * th) as f32;
    t.iter_mut().for_each(|v| *v /= cell);
    t
}

pub fn run(raw: &Path, out: &Path, card_w: usize) -> Result<()> {
    let t0 = std::time::Instant::now();
    let cache = out.join("cache");
    let cards_dir = out.join("cards");
    let debug_dir = out.join("debug");
    for d in [&cache, &cards_dir, &debug_dir] {
        std::fs::create_dir_all(d)?;
    }
    for e in std::fs::read_dir(&cards_dir)? {
        std::fs::remove_file(e?.path())?;
    }
    let inputs = photo_inputs(raw)?;
    if inputs.is_empty() {
        bail!("no photos found in {}", raw.display());
    }
    println!("decoding + detecting in {} photos…", inputs.len());

    // Pass 1: detect.
    let dets: Vec<(String, Vec<Detected>, Vec<[Pt; 4]>)> = inputs
        .par_iter()
        .map(|p| -> Result<_> {
            let img = load_photo(p, &cache)?;
            let g = Gray::from_rgb(&img);
            let (d, _, dbg) = detect_cards(&g);
            let name = p.file_stem().unwrap().to_string_lossy().to_string();
            // Debug overlay at 1/3 scale.
            let s = 3u32;
            let mut small = image::imageops::resize(&img, img.width() / s, img.height() / s, image::imageops::FilterType::Triangle);
            let sc = |p: Pt| (p.0 / s as f64, p.1 / s as f64);
            for (q, _why) in &dbg.rejected {
                for i in 0..4 {
                    draw_line(&mut small, sc(q[i]), sc(q[(i + 1) % 4]), [220, 40, 40], 1);
                }
            }
            for det in &d {
                let c = if det.refined { [40, 220, 60] } else { [240, 200, 0] };
                for i in 0..4 {
                    draw_line(&mut small, sc(det.quad[i]), sc(det.quad[(i + 1) % 4]), c, 1);
                }
            }
            small.save(debug_dir.join(format!("{name}.jpg")))?;
            let partial = dbg.rejected.iter().filter(|r| r.1 == "border").map(|r| r.0).collect();
            Ok((name, d, partial))
        })
        .collect::<Result<Vec<_>>>()?;

    let mut aspects: Vec<f64> = dets
        .iter()
        .flat_map(|(_, d, _)| d.iter().filter(|x| x.refined))
        .map(|d| {
            let q = portrait(d.quad);
            (dist(q[0], q[1]) + dist(q[2], q[3])) / (dist(q[1], q[2]) + dist(q[3], q[0]))
        })
        .collect();
    aspects.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let aspect = aspects[aspects.len() / 2];
    let card_h = (card_w as f64 / aspect).round() as usize;
    let total: usize = dets.iter().map(|d| d.1.len()).sum();
    println!(
        "  {} card sightings ({} refined), median aspect {:.4} (IQR {:.4}–{:.4}) -> {}x{}",
        total,
        aspects.len(),
        aspect,
        aspects[aspects.len() / 4],
        aspects[aspects.len() * 3 / 4],
        card_w,
        card_h
    );

    // Pass 2: rectify + threshold.
    let margin = card_w as f64 * 0.006;
    let raws: Vec<RawCard> = inputs
        .par_iter()
        .zip(dets.par_iter())
        .map(|(p, (name, ds, _))| -> Result<Vec<RawCard>> {
            let img = load_photo(p, &cache)?;
            let g = Gray::from_rgb(&img);
            Ok(ds
                .iter()
                .map(|d| {
                    let q = portrait(d.quad);
                    let wp = warp(&img, &g, &q, card_w, card_h, margin);
                    let (mask, threshold) = ink_mask(&wp.gray, card_w, card_h);
                    RawCard {
                        photo: name.clone(),
                        quad: q,
                        refined: d.refined,
                        area: polygon_area(&q),
                        mask,
                        color: wp.color,
                        threshold,
                    }
                })
                .collect())
        })
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .flatten()
        .collect();

    // De-duplicate: compare coarse thumbnails at 0 and 180 degrees.
    let (tw, th) = (24usize, (24.0 / aspect).round() as usize);
    let thumbs: Vec<Vec<f32>> = raws.iter().map(|r| thumb(&r.mask, card_w, card_h, tw, th, false)).collect();
    let thumbs_r: Vec<Vec<f32>> = raws.iter().map(|r| thumb(&r.mask, card_w, card_h, tw, th, true)).collect();
    let n = raws.len();
    let dfn = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f32>() as f64 / a.len() as f64;
    let mut dmat = vec![(0f64, false); n * n];
    for i in 0..n {
        for j in 0..n {
            let d0 = dfn(&thumbs[i], &thumbs[j]);
            let d1 = dfn(&thumbs[i], &thumbs_r[j]);
            dmat[i * n + j] = if d1 < d0 { (d1, true) } else { (d0, false) };
        }
    }
    let mut nn: Vec<f64> = (0..n)
        .map(|i| (0..n).filter(|&j| j != i).map(|j| dmat[i * n + j].0).fold(f64::MAX, f64::min))
        .collect();
    nn.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!("  nearest-neighbour thumb distances: {:?}", nn.iter().map(|v| (v * 1000.0).round() / 1000.0).collect::<Vec<_>>());
    // Threshold: largest gap in the sorted NN distances within a plausible range.
    let dup_thr = {
        let mut best = (0.0, 0.05);
        for k in 0..nn.len().saturating_sub(1) {
            let (a, b) = (nn[k], nn[k + 1]);
            if a > 0.003 && a < 0.05 && b - a > best.0 {
                best = (b - a, 0.5 * (a + b));
            }
        }
        best.1
    };
    println!("  duplicate threshold {:.4}", dup_thr);
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(p: &mut Vec<usize>, x: usize) -> usize {
        let mut r = x;
        while p[r] != r {
            r = p[r];
        }
        p[x] = r;
        r
    }
    for i in 0..n {
        for j in i + 1..n {
            if raws[i].photo != raws[j].photo && dmat[i * n + j].0 < dup_thr {
                let (a, b) = (find(&mut parent, i), find(&mut parent, j));
                parent[a] = b;
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
    for i in 0..n {
        let r = find(&mut parent, i);
        groups.entry(r).or_default().push(i);
    }
    let mut groups: Vec<Vec<usize>> = groups.into_values().collect();
    // Representative: the largest (highest resolution) refined sighting.
    for g in groups.iter_mut() {
        g.sort_by(|&a, &b| {
            (raws[b].refined, raws[b].area as i64).cmp(&(raws[a].refined, raws[a].area as i64))
        });
    }
    groups.sort_by(|a, b| (raws[a[0]].photo.clone(), a[0]).cmp(&(raws[b[0]].photo.clone(), b[0])));

    // Where is each card in the photographed grid? Number cards in reading order.
    let photo_names: Vec<String> = dets.iter().map(|d| d.0.clone()).collect();
    let pidx = |name: &str| photo_names.iter().position(|p| p == name).unwrap();
    let mut obs = Vec::new();
    for (gi, g) in groups.iter().enumerate() {
        for &k in g {
            let q = raws[k].quad;
            let flipped = k != g[0] && dmat[g[0] * n + k].1;
            let pts = if flipped { [q[2], q[3], q[0], q[1]] } else { q };
            obs.push(crate::layout::Obs { photo: pidx(&raws[k].photo), card: gi, pts });
        }
    }
    let partials: Vec<(usize, [Pt; 4])> =
        dets.iter().enumerate().flat_map(|(p, d)| d.2.iter().map(move |q| (p, *q))).collect();
    let display_rot: Vec<u8> = inputs.iter().map(|p| display_rotation(p, &cache)).collect();
    println!("  display rotation (clockwise quarter turns) per photo: {:?}", display_rot);
    let (positions, layout) = crate::layout::compute(&photo_names, &display_rot, groups.len(), &obs, &partials);
    let mut order: Vec<(Vec<usize>, Option<crate::layout::GridPos>)> = groups.into_iter().zip(positions).collect();
    order.sort_by_key(|(_, gp)| gp.as_ref().map(|g| (g.row, g.col)).unwrap_or((usize::MAX, usize::MAX)));
    println!(
        "  layout: {} rows × {} cols, {} cells empty but with a cut-off card, {} conflicts, {} unlinked photos",
        layout.rows,
        layout.cols,
        layout.partial_cells.len(),
        layout.conflicts.len(),
        layout.unplaced_photos.len()
    );

    let cards: Vec<CardInfo> = order
        .par_iter()
        .enumerate()
        .map(|(ci, (g, gpos))| -> Result<CardInfo> {
            let rep = &raws[g[0]];
            let id = format!("card_{ci:03}");
            // Store every card upright as it lay on the floor (as the photos display).
            let mut gpos = gpos.clone();
            let flip = gpos.as_ref().map(|g| g.rot == 2).unwrap_or(false);
            if let Some(gp) = gpos.as_mut() {
                if flip {
                    gp.rot = 0;
                }
            }
            let mut gi = GrayImage::new(card_w as u32, card_h as u32);
            for (i, &v) in rep.mask.iter().enumerate() {
                gi.put_pixel((i % card_w) as u32, (i / card_w) as u32, Luma([if v == 1 { 0 } else { 255 }]));
            }
            let mut color = rep.color.clone();
            if flip {
                image::imageops::rotate180_in_place(&mut gi);
                image::imageops::rotate180_in_place(&mut color);
            }
            gi.save(cards_dir.join(format!("{id}.png")))?;
            color.save(cards_dir.join(format!("{id}.jpg")))?;
            let ink = rep.mask.iter().map(|&v| v as f64).sum::<f64>() / rep.mask.len() as f64;
            let sightings = g
                .iter()
                .map(|&k| {
                    let r = &raws[k];
                    let (d, fl) = if k == g[0] { (0.0, false) } else { dmat[g[0] * n + k] };
                    // quad corners in stored-mask order (top-left first)
                    let q = if flip { [r.quad[2], r.quad[3], r.quad[0], r.quad[1]] } else { r.quad };
                    Sighting {
                        photo: r.photo.clone(),
                        quad: q.map(|p| [p.0, p.1]),
                        area: r.area,
                        refined: r.refined,
                        dist: d,
                        flipped: fl,
                    }
                })
                .collect();
            Ok(CardInfo {
                mask: format!("cards/{id}.png"),
                photo: format!("cards/{id}.jpg"),
                id,
                ink_fraction: ink,
                threshold: rep.threshold,
                sightings,
                grid: gpos,
            })
        })
        .collect::<Result<Vec<_>>>()?;

    let photos = dets
        .iter()
        .map(|(name, d, _)| PhotoInfo { name: name.clone(), debug: format!("debug/{name}.jpg"), detected: d.len() })
        .collect();
    let file = CardsFile { width: card_w, height: card_h, aspect, photos, cards, layout: Some(layout) };
    std::fs::write(out.join("cards.json"), serde_json::to_string_pretty(&file)?)?;
    let multi = file.cards.iter().filter(|c| c.sightings.len() > 1).count();
    println!(
        "extracted {} unique cards from {} sightings ({} seen more than once) in {:.1}s",
        file.cards.len(),
        n,
        multi,
        t0.elapsed().as_secs_f64()
    );
    Ok(())
}
