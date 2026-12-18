//! Small geometry toolkit: convex hull, min-area rectangle, line fitting, homography.

pub type Pt = (f64, f64);

fn cross(o: Pt, a: Pt, b: Pt) -> f64 {
    (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
}

/// Andrew's monotone chain. Returns hull in counter-clockwise order (math coords).
pub fn convex_hull(mut pts: Vec<Pt>) -> Vec<Pt> {
    pts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    pts.dedup();
    if pts.len() < 3 {
        return pts;
    }
    let mut lower: Vec<Pt> = Vec::new();
    for &p in &pts {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<Pt> = Vec::new();
    for &p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// Minimum-area enclosing rectangle of a convex hull. Returns (corners, area).
pub fn min_area_rect(hull: &[Pt]) -> ([Pt; 4], f64) {
    let n = hull.len();
    let mut best = ([(0.0, 0.0); 4], f64::INFINITY);
    for i in 0..n {
        let a = hull[i];
        let b = hull[(i + 1) % n];
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = dx.hypot(dy);
        if len < 1e-9 {
            continue;
        }
        let (ux, uy) = (dx / len, dy / len);
        let (vx, vy) = (-uy, ux);
        let (mut u0, mut u1, mut v0, mut v1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for p in hull {
            let u = p.0 * ux + p.1 * uy;
            let v = p.0 * vx + p.1 * vy;
            u0 = u0.min(u);
            u1 = u1.max(u);
            v0 = v0.min(v);
            v1 = v1.max(v);
        }
        let area = (u1 - u0) * (v1 - v0);
        if area < best.1 {
            let m = |u: f64, v: f64| (u * ux + v * vx, u * uy + v * vy);
            best = ([m(u0, v0), m(u1, v0), m(u1, v1), m(u0, v1)], area);
        }
    }
    best
}

pub fn polygon_area(q: &[Pt]) -> f64 {
    let n = q.len();
    let mut s = 0.0;
    for i in 0..n {
        let a = q[i];
        let b = q[(i + 1) % n];
        s += a.0 * b.1 - b.0 * a.1;
    }
    s.abs() / 2.0
}

pub fn dist(a: Pt, b: Pt) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// Order 4 points clockwise on screen (y down), starting from the top-left-most.
pub fn order_quad(q: [Pt; 4]) -> [Pt; 4] {
    let cx = q.iter().map(|p| p.0).sum::<f64>() / 4.0;
    let cy = q.iter().map(|p| p.1).sum::<f64>() / 4.0;
    let mut v = q.to_vec();
    v.sort_by(|a, b| {
        let aa = (a.1 - cy).atan2(a.0 - cx);
        let bb = (b.1 - cy).atan2(b.0 - cx);
        aa.partial_cmp(&bb).unwrap()
    });
    let start = (0..4)
        .min_by(|&i, &j| (v[i].0 + v[i].1).partial_cmp(&(v[j].0 + v[j].1)).unwrap())
        .unwrap();
    [v[start], v[(start + 1) % 4], v[(start + 2) % 4], v[(start + 3) % 4]]
}

/// A line as (point, unit direction).
#[derive(Clone, Copy, Debug)]
pub struct Line {
    pub p: Pt,
    pub d: Pt,
}

/// Total-least-squares line fit.
pub fn fit_line(pts: &[Pt]) -> Line {
    let n = pts.len() as f64;
    let cx = pts.iter().map(|p| p.0).sum::<f64>() / n;
    let cy = pts.iter().map(|p| p.1).sum::<f64>() / n;
    let (mut sxx, mut syy, mut sxy) = (0.0, 0.0, 0.0);
    for p in pts {
        let (dx, dy) = (p.0 - cx, p.1 - cy);
        sxx += dx * dx;
        syy += dy * dy;
        sxy += dx * dy;
    }
    let ang = 0.5 * (2.0 * sxy).atan2(sxx - syy);
    Line { p: (cx, cy), d: (ang.cos(), ang.sin()) }
}

pub fn line_residual(l: &Line, p: Pt) -> f64 {
    ((p.0 - l.p.0) * l.d.1 - (p.1 - l.p.1) * l.d.0).abs()
}

/// Robust line fit: iteratively drop outliers.
pub fn fit_line_robust(pts: &[Pt]) -> Option<(Line, f64)> {
    let mut cur: Vec<Pt> = pts.to_vec();
    if cur.len() < 8 {
        return None;
    }
    let mut line = fit_line(&cur);
    for _ in 0..4 {
        let mut res: Vec<f64> = cur.iter().map(|&p| line_residual(&line, p)).collect();
        let mut sorted = res.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let med = sorted[sorted.len() / 2];
        let thr = (3.0 * med).max(1.0);
        let keep: Vec<Pt> = cur
            .iter()
            .zip(res.drain(..))
            .filter(|(_, r)| *r <= thr)
            .map(|(p, _)| *p)
            .collect();
        if keep.len() < 8 {
            break;
        }
        cur = keep;
        line = fit_line(&cur);
    }
    let rms = (cur.iter().map(|&p| line_residual(&line, p).powi(2)).sum::<f64>() / cur.len() as f64).sqrt();
    Some((line, rms))
}

pub fn intersect(a: &Line, b: &Line) -> Option<Pt> {
    let det = a.d.0 * (-b.d.1) - a.d.1 * (-b.d.0);
    if det.abs() < 1e-9 {
        return None;
    }
    let rx = b.p.0 - a.p.0;
    let ry = b.p.1 - a.p.1;
    let t = (rx * (-b.d.1) - ry * (-b.d.0)) / det;
    Some((a.p.0 + t * a.d.0, a.p.1 + t * a.d.1))
}

/// Homography H (row-major, h33 = 1) mapping src[i] -> dst[i].
pub fn homography(src: &[Pt; 4], dst: &[Pt; 4]) -> [f64; 9] {
    let mut a = [[0.0f64; 9]; 8];
    for i in 0..4 {
        let (x, y) = src[i];
        let (u, v) = dst[i];
        a[2 * i] = [x, y, 1.0, 0.0, 0.0, 0.0, -x * u, -y * u, u];
        a[2 * i + 1] = [0.0, 0.0, 0.0, x, y, 1.0, -x * v, -y * v, v];
    }
    // Gaussian elimination with partial pivoting.
    for c in 0..8 {
        let piv = (c..8).max_by(|&i, &j| a[i][c].abs().partial_cmp(&a[j][c].abs()).unwrap()).unwrap();
        a.swap(c, piv);
        let d = a[c][c];
        for k in c..9 {
            a[c][k] /= d;
        }
        for r in 0..8 {
            if r != c {
                let f = a[r][c];
                if f != 0.0 {
                    for k in c..9 {
                        a[r][k] -= f * a[c][k];
                    }
                }
            }
        }
    }
    let mut h = [0.0; 9];
    for i in 0..8 {
        h[i] = a[i][8];
    }
    h[8] = 1.0;
    h
}

#[inline]
pub fn apply_h(h: &[f64; 9], x: f64, y: f64) -> Pt {
    let w = h[6] * x + h[7] * y + h[8];
    ((h[0] * x + h[1] * y + h[2]) / w, (h[3] * x + h[4] * y + h[5]) / w)
}
