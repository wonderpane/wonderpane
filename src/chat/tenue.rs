// Effets du chat steampunk (le costume, lui, est dessiné dans `steampunk.atlas`) : jetpack et engrenages du dormeur.
// Pour un autre thème : ajouter un fichier sur ce modèle et l'appeler depuis `mod.rs`.

pub const ORDRE_SPECIAL: &str = "Jetpack !";

pub struct Moment {
    pub sens: i32,
    pub vol: bool,
    pub pousse: bool, // les réacteurs crachent
    pub sommeil: bool,
    pub t: f32,
}

fn melanger(d: &mut u32, couleur: u32, a: f32) {
    if a <= 0.0 {
        return;
    }
    let mut r = 0u32;
    for (k, c) in [(0, couleur & 0xff), (8, (couleur >> 8) & 0xff), (16, (couleur >> 16) & 0xff), (24, 255)] {
        let v = c as f32 * a + ((*d >> k) & 0xff) as f32 * (1.0 - a);
        r |= (v.round().min(255.0) as u32) << k;
    }
    *d = r;
}

/// Pinceau minimal dans l'image du chat ; les abscisses sont données pour un chat tourné à droite.
struct Toile<'a> {
    dst: &'a mut [u32],
    largeur: i32,
    ax: f32,
    ay: f32,
    s: f32,
    sens: f32,
}

impl Toile<'_> {
    fn point(&self, x: f32, y: f32) -> (f32, f32) {
        (self.ax + self.sens * x * self.s, self.ay + y * self.s)
    }

    /// Segment à bouts ronds (un disque si les deux points sont confondus).
    fn trait_(&mut self, a: (f32, f32), b: (f32, f32), rayon: f32, couleur: u32, alpha: f32) {
        let (a, b) = (self.point(a.0, a.1), self.point(b.0, b.1));
        let r = rayon * self.s;
        let hauteur = self.dst.len() as i32 / self.largeur;
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l2 = (dx * dx + dy * dy).max(1e-6);
        for py in ((a.1.min(b.1) - r - 1.0) as i32).max(0)..((a.1.max(b.1) + r + 2.0) as i32).min(hauteur) {
            for px in ((a.0.min(b.0) - r - 1.0) as i32).max(0)..((a.0.max(b.0) + r + 2.0) as i32).min(self.largeur) {
                let (x, y) = (px as f32 + 0.5, py as f32 + 0.5);
                let u = (((x - a.0) * dx + (y - a.1) * dy) / l2).clamp(0.0, 1.0);
                let d = (x - a.0 - u * dx).hypot(y - a.1 - u * dy);
                melanger(&mut self.dst[(py * self.largeur + px) as usize], couleur, (r + 0.5 - d).clamp(0.0, 1.0) * alpha);
            }
        }
    }

    fn disque(&mut self, x: f32, y: f32, r: f32, couleur: u32, alpha: f32) {
        self.trait_((x, y), (x, y), r, couleur, alpha);
    }

    fn engrenage(&mut self, x: f32, y: f32, r: f32, angle: f32, alpha: f32) {
        for i in 0..8 {
            let a = angle + i as f32 * std::f32::consts::FRAC_PI_4;
            let (c, s) = (a.cos(), a.sin());
            self.trait_((x + c * r * 0.7, y + s * r * 0.7), (x + c * r * 1.2, y + s * r * 1.2), r * 0.2, 0xc79a45, alpha);
        }
        self.disque(x, y, r * 0.85, 0x3a2408, alpha);
        self.disque(x, y, r * 0.68, 0xd8ae55, alpha);
        self.disque(x, y, r * 0.25, 0x4a2f0c, alpha);
    }

    /// Deux réservoirs de laiton couchés sur le dos (pose de vol).
    fn jetpack(&mut self, t: f32, pousse: bool) {
        for (i, (ox, oy)) in [(-8.0f32, -7.0f32), (0.0, 0.0)].into_iter().enumerate() {
            let tuyere = (-44.0 + ox, -63.0 + oy);
            if pousse {
                let v = 0.8 + 0.2 * (t * 37.0 + i as f32 * 2.0).sin() + 0.15 * (t * 61.0).sin();
                let bout = |l: f32| (tuyere.0 - l * v, tuyere.1 + l * 0.55 * v);
                for k in 0..5 {
                    let p = (t * 1.8 + k as f32 / 5.0 + i as f32 * 0.1).fract();
                    let q = bout(24.0 + 42.0 * p);
                    self.disque(q.0, q.1 - 8.0 * p, 4.0 + 7.0 * p, 0xe8e2d6, 0.5 * (1.0 - p));
                }
                self.trait_(tuyere, bout(26.0), 5.0, 0xff7a1a, 0.85);
                self.trait_(tuyere, bout(17.0), 3.4, 0xffc33d, 0.95);
                self.trait_(tuyere, bout(9.0), 2.0, 0xfff6d0, 1.0);
            }
            let tete = (-6.0 + ox, -80.0 + oy);
            self.trait_(tuyere, (tuyere.0 + 8.0, tuyere.1 - 3.6), 5.5, 0x4a2f0c, 1.0);
            self.trait_((-36.0 + ox, -66.5 + oy), tete, 10.0, 0x3a2408, 1.0);
            self.trait_((-36.0 + ox, -66.5 + oy), tete, 8.6, if i == 0 { 0x9c742f } else { 0xc79a45 }, 1.0);
            self.trait_((-34.0 + ox, -70.0 + oy), (tete.0 - 1.0, tete.1 - 3.5), 2.0, 0xf6e2a6, 0.9);
            for f in [0.3f32, 0.72] {
                let (x, y) = (-36.0 + 30.0 * f + ox, -66.5 - 13.5 * f + oy);
                self.trait_((x - 3.8, y - 8.0), (x + 3.8, y + 8.0), 1.5, 0x6d4a1c, 1.0);
            }
        }
        // Sangle autour du ventre.
        self.trait_((-18.0, -68.0), (-6.0, -44.0), 2.6, 0x5a2a14, 1.0);
    }

    fn reves(&mut self, t: f32) {
        for k in 0..3 {
            let p = (t * 0.28 + k as f32 / 3.0).fract();
            let alpha = (p * 4.0).min(1.0) * (1.0 - p);
            let x = 40.0 + 22.0 * p + 6.0 * (p * 9.0).sin();
            self.engrenage(x, -70.0 - 62.0 * p, 5.0 + 6.0 * p, t * 1.6 + k as f32, alpha);
        }
    }
}

/// `ax`, `ay` : position des pattes dans l'image ; `s` : échelle.
pub fn dessiner(dst: &mut [u32], largeur: i32, ax: i32, ay: i32, s: f32, m: &Moment) {
    let mut toile = Toile { dst, largeur, ax: ax as f32, ay: ay as f32, s, sens: m.sens as f32 };
    if m.vol {
        toile.jetpack(m.t, m.pousse);
    }
    if m.sommeil {
        toile.reves(m.t);
    }
}
