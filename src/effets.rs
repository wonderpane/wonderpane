// Le temps qu'il fait, en couche légère par-dessus le décor de chaque page. Tout est déduit de l'heure :
// aucune particule n'est mémorisée. Les opacités restent basses pour que le texte se lise.
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

use windows::Win32::Graphics::Direct2D::*;

use crate::commun::{col, ellipse, pt, rect};
use crate::meteo::{self, Effets};

pub const INTENSITES: [&str; 3] = ["Discrète", "Normale", "Marquée"];
const FORCE: [f32; 3] = [0.6, 1.0, 1.6];

static ACTIF: AtomicU32 = AtomicU32::new(0);
static INTENSITE: AtomicUsize = AtomicUsize::new(1);
static ESSAI: AtomicUsize = AtomicUsize::new(0);

pub fn regler(actif: bool, intensite: usize, essai: usize) {
    ACTIF.store(u32::from(actif), Ordering::Relaxed);
    INTENSITE.store(intensite.min(2), Ordering::Relaxed);
    ESSAI.store(essai.min(6), Ordering::Relaxed);
}

/// Les effets à montrer en ce moment.
pub fn courants() -> Effets {
    if ACTIF.load(Ordering::Relaxed) == 0 {
        return Effets::default();
    }
    match ESSAI.load(Ordering::Relaxed) {
        0 => meteo::actuel().map(|t| meteo::effets(&t)).unwrap_or_default(),
        i => meteo::essai(i),
    }
}

/// Nombre pseudo-aléatoire stable, de 0 à 1.
fn hasard(i: u32, sel: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B1) ^ sel.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 13;
    (x >> 8) as f32 / 16_777_216.0
}

/// Dessine sur toute la surface (coordonnées en pixels, transformation identité).
pub unsafe fn dessiner(rt: &ID2D1RenderTarget, b: &ID2D1SolidColorBrush, largeur: f32, hauteur: f32) {
    let e = courants();
    if e == Effets::default() {
        return;
    }
    static DEPART: OnceLock<Instant> = OnceLock::new();
    let t = DEPART.get_or_init(Instant::now).elapsed().as_secs_f32();
    let force = FORCE[INTENSITE.load(Ordering::Relaxed)];
    let k = hauteur / 1080.0;
    let teinte = |c: u32, a: f32| {
        b.SetColor(&col(c, (a * force).min(0.6)));
        b
    };

    if e.soleil > 0.0 {
        // Halo chaud venant du coin haut droit.
        let souffle = 1.0 + 0.04 * (t * 0.4).sin();
        for i in 0..6 {
            let r = hauteur * (0.18 + 0.17 * i as f32) * souffle;
            rt.FillEllipse(&ellipse(largeur * 0.92, -hauteur * 0.05, r, r), teinte(0xffc267, 0.045 * e.soleil));
        }
        rt.FillRectangle(&rect(0.0, 0.0, largeur, hauteur), teinte(0xffb04a, 0.04 * e.soleil));
    }
    if e.nuages > 0.15 {
        rt.FillRectangle(&rect(0.0, 0.0, largeur, hauteur), teinte(0x6d7a8c, 0.08 * e.nuages));
        for i in 0..5u32 {
            let l = largeur * (0.16 + 0.12 * hasard(i, 2));
            let x = ((hasard(i, 1) + t * (0.004 + 0.003 * hasard(i, 3))) % 1.0) * (largeur + 2.0 * l) - l;
            let y = hauteur * (0.02 + 0.3 * hasard(i, 4));
            for j in 0..4u32 {
                let dx = (hasard(i * 7 + j, 5) - 0.5) * l * 1.4;
                let dy = (hasard(i * 7 + j, 6) - 0.5) * l * 0.25;
                rt.FillEllipse(&ellipse(x + dx, y + dy, l * 0.55, l * 0.2), teinte(0xc3ccd9, 0.035 * e.nuages));
            }
        }
    }
    if e.brume > 0.0 {
        rt.FillRectangle(&rect(0.0, 0.0, largeur, hauteur), teinte(0xaab4bd, 0.12 * e.brume));
        for i in 0..7u32 {
            let y = hauteur * (0.35 + 0.1 * i as f32) + (t * 0.15 + i as f32).sin() * 14.0 * k;
            let x = largeur * (0.5 + 0.45 * (t * 0.03 + i as f32 * 1.7).sin());
            rt.FillEllipse(&ellipse(x, y, largeur * 0.55, 46.0 * k), teinte(0xc9d1d6, 0.06 * e.brume));
        }
    }
    if e.pluie > 0.0 {
        let n = (380.0 * e.pluie * largeur / 1920.0) as u32;
        for i in 0..n {
            let v = 0.9 + 0.5 * hasard(i, 12);
            let p = (hasard(i, 11) + t * v) % 1.0;
            let y = p * (hauteur + 60.0 * k) - 30.0 * k;
            let x = hasard(i, 10) * (largeur + 120.0 * k) - p * 100.0 * k;
            let l = (24.0 + 26.0 * hasard(i, 13)) * k;
            rt.DrawLine(pt(x, y), pt(x - l * 0.14, y + l), teinte(0xc8dcf8, 0.26 + 0.24 * hasard(i, 14)), 1.7 * k, None);
        }
    }
    if e.neige > 0.0 {
        let n = (240.0 * e.neige * largeur / 1920.0) as u32;
        for i in 0..n {
            let v = 0.05 + 0.07 * hasard(i, 22);
            let p = (hasard(i, 21) + t * v) % 1.0;
            let y = p * (hauteur + 20.0 * k) - 10.0 * k;
            let x = hasard(i, 20) * largeur + (t * 0.7 + i as f32).sin() * 18.0 * k;
            let r = (1.8 + 2.8 * hasard(i, 23)) * k;
            rt.FillEllipse(&ellipse(x, y, r, r), teinte(0xf6f9fd, 0.4 + 0.3 * hasard(i, 24)));
        }
    }
    if e.orage > 0.0 {
        // Un éclair de temps en temps : deux lueurs brèves.
        let cycle = (t / 7.0) as u32;
        let dans = t - cycle as f32 * 7.0 - 5.0 * hasard(cycle, 30);
        if (0.0..0.12).contains(&dans) || (0.22..0.3).contains(&dans) {
            rt.FillRectangle(&rect(0.0, 0.0, largeur, hauteur), teinte(0xdfe8ff, 0.09 * e.orage));
        }
    }
}
