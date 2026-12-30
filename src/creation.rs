// Génération au démarrage : lit le coffre Obsidian, calcule la disposition du graphe et crée la nébuleuse.
// Aucun titre de note n'est conservé : seulement positions, couleurs, liens et un drapeau « hub ».
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::f32::consts::PI;
use std::path::{Path, PathBuf};

pub const NW: usize = 1600;
pub const NH: usize = 900;
const W: f32 = 3840.0;
const H: f32 = 2160.0;

const SKIP: [&str; 2] = ["CLAUDE", "AGENTS"];
/// Couleur des notes hors rubrique.
const NEUTRE: u32 = 0x9AA3B5;

#[cfg(feature = "perso")]
#[path = "creation_perso.rs"]
mod rubriques;

/// Une rubrique (un pôle et une couleur du graphe) par dossier de premier niveau.
#[cfg(not(feature = "perso"))]
mod rubriques {
    pub const EXC: [&str; 0] = [];
    pub const DECOUPE: &str = "";
    const COULEURS: [u32; 8] = [0xE05252, 0xE0B152, 0xB1E052, 0x52E052, 0x52E0B1, 0x52B1E0, 0xA68AE8, 0xE052B1];

    pub fn rubriques(notes: &[String]) -> Vec<(String, u32)> {
        let noms: std::collections::BTreeSet<&String> = notes.iter().filter(|c| *c != super::RACINE).collect();
        noms.into_iter().cloned().zip(COULEURS.into_iter().cycle()).collect()
    }
}
use rubriques::{rubriques, DECOUPE, EXC};

/// Rubrique des notes posées à la racine du coffre.
const RACINE: &str = "racine";

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn f(&mut self) -> f32 {
        ((self.next() >> 40) as f32 + 0.5) / 16777216.0
    }
    fn gauss(&mut self) -> f32 {
        let u1 = self.f();
        let u2 = self.f();
        (-2.0 * u1.ln()).sqrt() * (2.0 * PI * u2).cos()
    }
}

fn walk(dir: &Path, parts: &mut Vec<String>, out: &mut BTreeMap<String, (PathBuf, String)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            if parts.is_empty() && (EXC.contains(&name.as_str()) || name.starts_with('.')) {
                continue;
            }
            parts.push(name);
            walk(&p, parts, out);
            parts.pop();
        } else if let Some(stem) = name.strip_suffix(".md") {
            if SKIP.contains(&stem) {
                continue;
            }
            let cl = if parts.is_empty() {
                RACINE.to_string()
            } else if parts[0] == DECOUPE {
                parts.get(1).cloned().unwrap_or_else(|| RACINE.to_string())
            } else {
                parts[0].clone()
            };
            out.insert(stem.to_string(), (p, cl));
        }
    }
}

fn links(text: &str) -> Vec<String> {
    let mut clean = String::new();
    for (i, seg) in text.split("```").enumerate() {
        if i % 2 == 0 {
            clean.push_str(seg);
            clean.push('\n');
        }
    }
    let mut clean2 = String::new();
    for (i, seg) in clean.split('`').enumerate() {
        if i % 2 == 0 {
            clean2.push_str(seg);
        }
    }
    let mut out = Vec::new();
    let mut rest = clean2.as_str();
    while let Some(p) = rest.find("[[") {
        rest = &rest[p + 2..];
        let end = rest.find(|c: char| c == ']' || c == '|' || c == '#' || c == '^').unwrap_or(rest.len());
        let name = rest[..end].trim();
        if !name.is_empty() {
            out.push(name.to_string());
        }
        rest = &rest[end..];
    }
    out
}

fn pct(sorted: &[f32], p: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let pos = p / 100.0 * (sorted.len() - 1) as f32;
    let lo = pos.floor() as usize;
    let hi = (lo + 1).min(sorted.len() - 1);
    let fr = pos - lo as f32;
    sorted[lo] * (1.0 - fr) + sorted[hi] * fr
}

fn equalize(v: &[f32], lo: f32, hi: f32, k: f32) -> Vec<f32> {
    let n = v.len();
    let mut idx: Vec<usize> = (0..n).collect();
    idx.sort_by(|&a, &b| v[a].partial_cmp(&v[b]).unwrap_or(std::cmp::Ordering::Equal));
    let mut rank = vec![0f32; n];
    for (r, &i) in idx.iter().enumerate() {
        rank[i] = (r as f32 + 0.5) / n as f32;
    }
    let mn = v.iter().cloned().fold(f32::MAX, f32::min);
    let mx = v.iter().cloned().fold(f32::MIN, f32::max);
    let span = (mx - mn).max(1e-6);
    (0..n).map(|i| lo + ((1.0 - k) * (v[i] - mn) / span + k * rank[i]) * (hi - lo)).collect()
}

/// Lit le coffre et renvoie le graphe au format texte attendu par le programme (aucun nom de note).
pub fn graph_text(vault: &Path) -> Option<String> {
    let mut found: BTreeMap<String, (PathBuf, String)> = BTreeMap::new();
    walk(vault, &mut Vec::new(), &mut found);
    if found.len() < 5 {
        return None;
    }
    let names: Vec<String> = found.keys().cloned().collect();
    let n = names.len();
    let idx: HashMap<&str, usize> = names.iter().enumerate().map(|(i, s)| (s.as_str(), i)).collect();
    let mut eset: BTreeSet<(usize, usize)> = BTreeSet::new();
    for (i, nm) in names.iter().enumerate() {
        let path = &found[nm].0;
        let Ok(txt) = std::fs::read_to_string(path) else { continue };
        for l in links(&txt) {
            if let Some(&j) = idx.get(l.as_str()) {
                if j != i {
                    eset.insert((i.min(j), i.max(j)));
                }
            }
        }
    }
    if eset.is_empty() {
        return None;
    }
    let edges: Vec<(usize, usize)> = eset.into_iter().collect();
    let mut deg = vec![0usize; n];
    for &(a, b) in &edges {
        deg[a] += 1;
        deg[b] += 1;
    }
    let cluster: Vec<String> = names.iter().map(|nm| found[nm].1.clone()).collect();
    let is_hub: Vec<bool> = names.iter().map(|nm| nm.starts_with("Hub - ")).collect();

    // --- disposition : ressorts + répulsion + gravité par pôle
    let poles = rubriques(&cluster);
    let ctr = |c: &str| -> [f32; 2] {
        match poles.iter().position(|o| o.0 == c) {
            Some(k) => {
                let a = 2.0 * PI * k as f32 / poles.len() as f32 + 0.35;
                [a.cos() * 2.1, a.sin() * 1.15]
            }
            None => [0.0, 0.0],
        }
    };
    let cc: Vec<[f32; 2]> = cluster.iter().map(|c| ctr(c)).collect();
    let mut rng = Rng(0x2545F4914F6CDD1D);
    let mut pos: Vec<[f32; 2]> = cc.iter().map(|c| [c[0] + rng.gauss() * 0.25, c[1] + rng.gauss() * 0.25]).collect();
    let k = 0.30f32;
    for it in 0..900 {
        let t = 0.25 * (1.0 - it as f32 / 900.0) + 0.004;
        let mut force = vec![[0f32; 2]; n];
        for i in 0..n {
            for j in 0..n {
                if i == j {
                    continue;
                }
                let dx = pos[i][0] - pos[j][0];
                let dy = pos[i][1] - pos[j][1];
                let d2 = dx * dx + dy * dy + 1e-3;
                let hm = if is_hub[i] && is_hub[j] { 15.0 } else { 1.0 };
                let f = k * k / d2 * hm;
                force[i][0] += dx * f;
                force[i][1] += dy * f;
            }
        }
        for &(a, b) in &edges {
            let dvx = pos[b][0] - pos[a][0];
            let dvy = pos[b][1] - pos[a][1];
            let dist = (dvx * dvx + dvy * dvy + 1e-6).sqrt();
            let fx = dvx * dist / k;
            let fy = dvy * dist / k;
            force[a][0] += fx;
            force[a][1] += fy;
            force[b][0] -= fx;
            force[b][1] -= fy;
        }
        for i in 0..n {
            force[i][0] += 2.6 * (cc[i][0] - pos[i][0]) + 0.02 * (-pos[i][0]);
            force[i][1] += 2.6 * (cc[i][1] - pos[i][1]) + 0.02 * (-pos[i][1]);
        }
        for i in 0..n {
            let ln = (force[i][0] * force[i][0] + force[i][1] * force[i][1]).sqrt() + 1e-9;
            let s = ln.min(t) / ln;
            pos[i][0] += force[i][0] * s;
            pos[i][1] += force[i][1] * s;
        }
    }
    let x0 = pos.iter().map(|p| p[0]).fold(f32::MAX, f32::min);
    let x1 = pos.iter().map(|p| p[0]).fold(f32::MIN, f32::max);
    let y0 = pos.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
    let y1 = pos.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
    let mut p: Vec<[f32; 2]> = pos
        .iter()
        .map(|q| {
            [
                0.08 * W + (q[0] - x0) / (x1 - x0).max(1e-6) * 0.84 * W,
                0.11 * H + (q[1] - y0) / (y1 - y0).max(1e-6) * 0.78 * H,
            ]
        })
        .collect();

    // --- répartition sur tout l'écran : égalisation par axe puis répulsion douce
    let (mx, my) = (220.0f32, 160.0f32);
    let xs: Vec<f32> = p.iter().map(|q| q[0]).collect();
    let ys: Vec<f32> = p.iter().map(|q| q[1]).collect();
    let ex = equalize(&xs, mx, W - mx, 0.65);
    let ey = equalize(&ys, my, H - my, 0.65);
    for i in 0..n {
        p[i] = [ex[i], ey[i]];
    }
    for it in 0..500 {
        let mut f = vec![[0f32; 2]; n];
        for i in 0..n {
            for j in 0..n {
                if i == j {
                    continue;
                }
                let dx = p[i][0] - p[j][0];
                let dy = p[i][1] - p[j][1];
                let d = (dx * dx + dy * dy).sqrt() + 1e-3;
                let mind = if is_hub[i] || is_hub[j] { 430.0 } else { 300.0 };
                let rep = (mind - d).max(0.0) / mind;
                f[i][0] += dx / d * rep * 60.0;
                f[i][1] += dy / d * rep * 60.0;
            }
        }
        for &(i, j) in &edges {
            let vx = p[j][0] - p[i][0];
            let vy = p[j][1] - p[i][1];
            let l = (vx * vx + vy * vy).sqrt() + 1e-3;
            let s = (l - 420.0) / l * 0.012;
            f[i][0] += s * vx;
            f[i][1] += s * vy;
            f[j][0] -= s * vx;
            f[j][1] -= s * vy;
        }
        let damp = 1.0 - it as f32 / 600.0;
        for i in 0..n {
            p[i][0] = (p[i][0] + f[i][0].clamp(-25.0, 25.0) * damp).clamp(mx, W - mx);
            p[i][1] = (p[i][1] + f[i][1].clamp(-25.0, 25.0) * damp).clamp(my, H - my);
        }
    }
    for ax in 0..2 {
        let mut v: Vec<f32> = p.iter().map(|q| q[ax]).collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let q0 = pct(&v, 1.0);
        let q1 = pct(&v, 99.0);
        let (lo, hi) = if ax == 0 { (mx, W - mx) } else { (my, H - my) };
        let sc = if (q1 - q0).abs() < 1e-3 { 1.0 } else { (hi - lo) / (q1 - q0) };
        for q in p.iter_mut() {
            q[ax] = (lo + (q[ax] - q0) * sc).clamp(lo - 60.0, hi + 60.0);
        }
    }

    // --- sortie
    let mut out = format!("{} {}\n{} {}\n", W as i32, H as i32, n, edges.len());
    for i in 0..n {
        let mut r = 5.0 + 2.3 * (deg[i] as f32).sqrt();
        if is_hub[i] {
            r = (r * 1.5).max(18.0);
        }
        // Petit coffre : des bulles plus grosses, sinon l'écran paraît vide.
        r *= (30.0 / n as f32).sqrt().clamp(1.0, 2.2);
        let c = poles.iter().find(|o| o.0 == cluster[i]).map_or(NEUTRE, |o| o.1);
        out.push_str(&format!(
            "{:.1} {:.1} {:.2} {} {} {} {}\n",
            p[i][0],
            p[i][1],
            r,
            (c >> 16) & 255,
            (c >> 8) & 255,
            c & 255,
            if is_hub[i] { 1 } else { 0 }
        ));
    }
    for &(a, b) in &edges {
        out.push_str(&format!("{} {}\n", a, b));
    }
    Some(out)
}

// ---------------------------------------------------------------- nébuleuse

fn hash2(ix: i32, iy: i32, seed: u32) -> f32 {
    let mut h = (ix as u32).wrapping_mul(0x9E3779B1) ^ (iy as u32).wrapping_mul(0x85EBCA77) ^ seed.wrapping_mul(0xC2B2AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / 16777216.0
}

fn vnoise(x: f32, y: f32, seed: u32) -> f32 {
    let fx0 = x.floor();
    let fy0 = y.floor();
    let fx = x - fx0;
    let fy = y - fy0;
    let (ix, iy) = (fx0 as i32, fy0 as i32);
    let u = fx * fx * (3.0 - 2.0 * fx);
    let v = fy * fy * (3.0 - 2.0 * fy);
    let a = hash2(ix, iy, seed);
    let b = hash2(ix + 1, iy, seed);
    let c = hash2(ix, iy + 1, seed);
    let d = hash2(ix + 1, iy + 1, seed);
    let top = a + (b - a) * u;
    let bot = c + (d - c) * u;
    top + (bot - top) * v
}

fn fbm(x: f32, y: f32, seed: u32, base: f32, octv: u32, gain: f32) -> f32 {
    let (mut acc, mut a, mut tot) = (0.0f32, 1.0f32, 0.0f32);
    for o in 0..octv {
        let n = base * (1u32 << o) as f32;
        acc += a * vnoise(x * n, y * n, seed.wrapping_add(o.wrapping_mul(7919)));
        tot += a;
        a *= gain;
    }
    acc / tot
}

fn ss(x: f32, a: f32, b: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn gauss_blur(src: &[f32], w: usize, h: usize, sigma: f32) -> Vec<f32> {
    let rad = (sigma * 3.0).ceil() as i32;
    let mut ker: Vec<f32> = (-rad..=rad).map(|i| (-((i * i) as f32) / (2.0 * sigma * sigma)).exp()).collect();
    let s: f32 = ker.iter().sum();
    for k in ker.iter_mut() {
        *k /= s;
    }
    let mut tmp = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut acc = 0.0;
            for (ki, k) in ker.iter().enumerate() {
                let xx = (x as i32 + ki as i32 - rad).clamp(0, w as i32 - 1) as usize;
                acc += src[y * w + xx] * k;
            }
            tmp[y * w + x] = acc;
        }
    }
    let mut out = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut acc = 0.0;
            for (ki, k) in ker.iter().enumerate() {
                let yy = (y as i32 + ki as i32 - rad).clamp(0, h as i32 - 1) as usize;
                acc += tmp[yy * w + x] * k;
            }
            out[y * w + x] = acc;
        }
    }
    out
}

struct Pole {
    dens: Vec<f32>, // grille 400 x 225
    col: [f32; 3],
    seed: u32,
}

const GWC: usize = NW / 4;
const GHC: usize = NH / 4;

fn sample(d: &[f32], x: usize, y: usize) -> f32 {
    let gx = x as f32 * (GWC - 1) as f32 / (NW - 1) as f32;
    let gy = y as f32 * (GHC - 1) as f32 / (NH - 1) as f32;
    let x0 = gx.floor() as usize;
    let y0 = gy.floor() as usize;
    let x1 = (x0 + 1).min(GWC - 1);
    let y1 = (y0 + 1).min(GHC - 1);
    let fx = gx - x0 as f32;
    let fy = gy - y0 as f32;
    let a = d[y0 * GWC + x0] * (1.0 - fx) + d[y0 * GWC + x1] * fx;
    let b = d[y1 * GWC + x0] * (1.0 - fx) + d[y1 * GWC + x1] * fx;
    a * (1.0 - fy) + b * fy
}

fn shade(x: usize, y: usize, poles: &[Pole], out: &mut [f32]) {
    let mut ds = [0f32; 32];
    let mut any = false;
    for (i, p) in poles.iter().take(32).enumerate() {
        ds[i] = sample(&p.dens, x, y);
        if ds[i] > 0.03 {
            any = true;
        }
    }
    if !any {
        return;
    }
    let fx = x as f32;
    let fy = y as f32;
    let nwf = NW as f32;
    let wx = fbm(fx / nwf, fy / nwf, 11, 2.0, 5, 0.55);
    let wy = fbm(fx / nwf, fy / nwf, 12, 2.0, 5, 0.55);
    for (i, p) in poles.iter().take(32).enumerate() {
        let d = ds[i];
        if d <= 0.03 {
            continue;
        }
        let tx = fx + (wx - 0.5) * 325.0;
        let ty = fy + (wy - 0.5) * 325.0;
        let tex = fbm(tx / nwf, ty / nwf, p.seed, 4.0, 7, 0.55);
        let ridge = 1.0 - (2.0 * tex - 1.0).abs();
        let wisp = 0.35 * ss(tex, 0.40, 0.70) + ss(ridge, 0.72, 0.97).powf(1.8);
        let mut gas = d.min(1.2) * (0.05 + 2.1 * wisp);
        if gas > 0.002 {
            let ux = fx + (wx - 0.5) * 187.5;
            let uy = fy + (wy - 0.5) * 187.5;
            let dust = ss(fbm(ux / nwf, uy / nwf, p.seed.wrapping_add(50), 4.0, 6, 0.55), 0.55, 0.78);
            gas *= 1.0 - 0.55 * dust;
            let core = ss(d, 0.9, 1.6) * 0.18;
            let wh = [1.0f32, 0.95, 0.9];
            for c in 0..3 {
                out[c] += gas * (p.col[c] * (1.0 - core) + wh[c] * core) * 0.30;
            }
        }
    }
}

/// Crée la nébuleuse (BGRA 8 bits, NW x NH) à partir du graphe ; `salt` la rend différente à chaque démarrage.
pub fn nebula(text: &str, salt: u32) -> Vec<u8> {
    let tok: Vec<&str> = text.split_ascii_whitespace().collect();
    let f = |i: usize| -> f32 { tok.get(i).and_then(|s| s.parse().ok()).unwrap_or(0.0) };
    let (gw, gh) = (f(0).max(1.0), f(1).max(1.0));
    let n = f(2) as usize;
    let m = f(3) as usize;
    let mut nodes: Vec<(f32, f32, [u8; 3], bool)> = Vec::with_capacity(n);
    for i in 0..n {
        let b = 4 + i * 7;
        nodes.push((f(b), f(b + 1), [f(b + 3) as u8, f(b + 4) as u8, f(b + 5) as u8], f(b + 6) > 0.5));
    }
    let mut edges: Vec<(usize, usize)> = Vec::with_capacity(m);
    for k in 0..m {
        let b = 4 + n * 7 + k * 2;
        edges.push((f(b) as usize, f(b + 1) as usize));
    }
    let mut keys: Vec<[u8; 3]> = Vec::new();
    for nd in &nodes {
        if !keys.contains(&nd.2) {
            keys.push(nd.2);
        }
    }
    keys.sort();

    let sx = GWC as f32 / gw;
    let sy = GHC as f32 / gh;
    let mut poles: Vec<Pole> = Vec::new();
    for (pi, key) in keys.iter().enumerate() {
        let mut sp = vec![0f32; GWC * GHC];
        let mut splat = |x: f32, y: f32, w: f32| {
            let xi = (x * sx) as i32;
            let yi = (y * sy) as i32;
            if xi >= 0 && yi >= 0 && (xi as usize) < GWC && (yi as usize) < GHC {
                sp[yi as usize * GWC + xi as usize] += w;
            }
        };
        for nd in &nodes {
            if nd.2 == *key {
                splat(nd.0, nd.1, if nd.3 { 7.0 } else { 1.0 });
            }
        }
        for &(a, b) in &edges {
            if a >= n || b >= n {
                continue;
            }
            if nodes[a].2 == *key || nodes[b].2 == *key {
                for t in 0..14 {
                    let tt = t as f32 / 13.0;
                    splat(nodes[a].0 + (nodes[b].0 - nodes[a].0) * tt, nodes[a].1 + (nodes[b].1 - nodes[a].1) * tt, 0.22);
                }
            }
        }
        let d1 = gauss_blur(&sp, GWC, GHC, 21.25);
        let d2 = gauss_blur(&sp, GWC, GHC, 8.75);
        let mut d: Vec<f32> = d1.iter().zip(d2.iter()).map(|(a, b)| a + 0.7 * b).collect();
        let mut sorted = d.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let norm = pct(&sorted, 99.7);
        if norm > 1e-9 {
            for v in d.iter_mut() {
                *v /= norm;
            }
        }
        let mut col = [key[0] as f32 / 255.0, key[1] as f32 / 255.0, key[2] as f32 / 255.0];
        for c in col.iter_mut() {
            *c = c.powf(1.1);
        }
        let mxc = col.iter().cloned().fold(0.0f32, f32::max).max(1e-6);
        let tint = [0.15f32, 0.16, 0.19];
        for c in 0..3 {
            col[c] = col[c] / mxc * 0.8 + tint[c];
        }
        let seed = (101 + pi as u32).wrapping_mul(2654435761).wrapping_add(salt);
        poles.push(Pole { dens: d, col, seed });
    }

    // --- gaz : calcul réparti sur les cœurs du processeur (une seule fois)
    let threads = std::thread::available_parallelism().map(|v| v.get()).unwrap_or(4).clamp(1, 8);
    let rows_per = (NH + threads - 1) / threads;
    let mut acc = vec![0f32; NW * NH * 3];
    {
        let poles_ref: &[Pole] = &poles;
        std::thread::scope(|s| {
            for (ci, chunk) in acc.chunks_mut(rows_per * NW * 3).enumerate() {
                s.spawn(move || {
                    let y0 = ci * rows_per;
                    for (ry, row) in chunk.chunks_mut(NW * 3).enumerate() {
                        let y = y0 + ry;
                        for x in 0..NW {
                            shade(x, y, poles_ref, &mut row[x * 3..x * 3 + 3]);
                        }
                    }
                });
            }
        });
    }
    // léger flou (2 passes de moyenne 3x3 séparable)
    let mut tmp = vec![0f32; acc.len()];
    for _ in 0..2 {
        for y in 0..NH {
            for x in 0..NW {
                let xl = x.saturating_sub(1);
                let xr = (x + 1).min(NW - 1);
                for c in 0..3 {
                    tmp[(y * NW + x) * 3 + c] = (acc[(y * NW + xl) * 3 + c] + acc[(y * NW + x) * 3 + c] + acc[(y * NW + xr) * 3 + c]) / 3.0;
                }
            }
        }
        for y in 0..NH {
            let yu = y.saturating_sub(1);
            let yd = (y + 1).min(NH - 1);
            for x in 0..NW {
                for c in 0..3 {
                    acc[(y * NW + x) * 3 + c] = (tmp[(yu * NW + x) * 3 + c] + tmp[(y * NW + x) * 3 + c] + tmp[(yd * NW + x) * 3 + c]) / 3.0;
                }
            }
        }
    }

    // --- composition : fond sombre neutre, gaz, vignettage, courbe douce, légère trame anti-bandes
    let mut out = vec![0u8; NW * NH * 4];
    let base = [5.0f32 / 255.0, 7.0 / 255.0, 14.0 / 255.0];
    for y in 0..NH {
        for x in 0..NW {
            let ex = (x as f32 - NW as f32 / 2.0) / (NW as f32 / 2.0);
            let ey = (y as f32 - NH as f32 / 2.0) / (NH as f32 / 2.0);
            let rr = (ex * ex + ey * ey).sqrt();
            let vgrad = (1.0 - 0.9 * rr * 0.6).clamp(0.0, 1.0);
            let vig = 1.0 - 0.40 * ss(rr, 0.65, 1.3);
            let dith = (hash2(x as i32, y as i32, 999) - 0.5) * 0.008;
            let mut px = [0u8; 3];
            for c in 0..3 {
                let v = (base[c] * (0.6 + 0.8 * vgrad) + acc[(y * NW + x) * 3 + c]) * vig;
                let v = (1.0 - (-v).exp()).max(0.0).powf(0.93) + dith;
                px[c] = (v.clamp(0.0, 1.0) * 255.0) as u8;
            }
            let o = (y * NW + x) * 4;
            out[o] = px[2];
            out[o + 1] = px[1];
            out[o + 2] = px[0];
            out[o + 3] = 255;
        }
    }
    out
}

#[cfg(all(test, not(feature = "perso")))]
mod tests {
    #[test]
    fn une_rubrique_par_dossier() {
        let notes = ["B", super::RACINE, "A", "B"].map(String::from);
        let r = super::rubriques(&notes);
        assert_eq!(r.iter().map(|o| o.0.as_str()).collect::<Vec<_>>(), ["A", "B"]);
        assert_ne!(r[0].1, r[1].1);
    }
}
