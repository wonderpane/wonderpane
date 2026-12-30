// Contrôle du cadrage : pendant un dessin, on relève chaque texte (son encre), chaque cadre et chaque
// aiguille, en unités de la planche 2576 x 1449. Éteint en temps normal : rien n'est relevé.
// Les champs ne sont lus que par le test.
#![cfg_attr(not(test), allow(dead_code))]
use std::cell::RefCell;

use windows::Win32::Graphics::Direct2D::ID2D1RenderTarget;
use windows_numerics::Matrix3x2;

/// Marge à garder à l'intérieur d'un cadre, et taille de texte minimale.
pub const MARGE: f32 = 12.0;
pub const MINI: f32 = 24.0;

#[derive(Clone, Copy, Debug)]
pub enum Cadre {
    /// Gauche, haut, droite, bas.
    Boite([f32; 4]),
    /// Centre et rayon.
    Rond(f32, f32, f32),
}

pub struct Texte {
    pub s: String,
    pub taille: f32,
    pub boite: [f32; 4],
    /// Coupé par des points de suspension.
    pub tronque: bool,
}

/// Une aiguille : pivot, longueurs avant et arrière, angles extrêmes en degrés.
pub struct Aiguille {
    pub x: f32,
    pub y: f32,
    pub bout: f32,
    pub queue: f32,
    pub angles: (f32, f32),
}

#[derive(Default)]
pub struct Releve {
    pub textes: Vec<Texte>,
    pub cadres: Vec<Cadre>,
    pub aiguilles: Vec<Aiguille>,
}

thread_local! {
    static RELEVE: RefCell<Option<Releve>> = const { RefCell::new(None) };
}


pub fn commencer() {
    RELEVE.with(|r| *r.borrow_mut() = Some(Releve::default()));
}


pub fn finir() -> Releve {
    RELEVE.with(|r| r.borrow_mut().take()).unwrap_or_default()
}

/// Repartir d'un relevé vide : une page dessinée en plusieurs images ne compte que la dernière.
pub fn vider() {
    RELEVE.with(|r| {
        if let Some(r) = r.borrow_mut().as_mut() {
            *r = Releve::default();
        }
    });
}

pub fn actif() -> bool {
    RELEVE.with(|r| r.borrow().is_some())
}

/// Du repère courant de la cible à la planche : échelle et décalage.
unsafe fn vers_planche(rt: &ID2D1RenderTarget) -> (f32, f32, f32, f32) {
    let mut m = Matrix3x2::default();
    rt.GetTransform(&mut m);
    let s = rt.GetSize();
    let (k, dx, dy) = crate::commun::cadrage(s.width, s.height);
    (m.M11 / k, m.M22 / k, (m.M31 - dx) / k, (m.M32 - dy) / k)
}

unsafe fn boite_planche(rt: &ID2D1RenderTarget, [g, h, d, b]: [f32; 4]) -> [f32; 4] {
    let (kx, ky, x, y) = vers_planche(rt);
    [g * kx + x, h * ky + y, d * kx + x, b * ky + y]
}

pub unsafe fn texte(rt: &ID2D1RenderTarget, s: &str, taille: f32, boite: [f32; 4], tronque: bool) {
    if !actif() {
        return;
    }
    let (kx, ..) = vers_planche(rt);
    let t = Texte { s: s.into(), taille: taille * kx, boite: boite_planche(rt, boite), tronque };
    RELEVE.with(|r| {
        if let Some(r) = r.borrow_mut().as_mut() {
            // L'ombre portée : le même texte, à quelques unités. Seul le texte du dessus compte.
            if r.textes.last().is_some_and(|a| a.s == t.s && (a.boite[0] - t.boite[0]).abs() < 12.0 && (a.boite[1] - t.boite[1]).abs() < 12.0) {
                r.textes.pop();
            }
            r.textes.push(t);
        }
    });
}

/// Un cadre dessiné par le programme, ou celui du décor où la page écrit.
pub unsafe fn cadre(rt: &ID2D1RenderTarget, b: [f32; 4]) {
    if !actif() {
        return;
    }
    let c = Cadre::Boite(boite_planche(rt, b));
    RELEVE.with(|r| {
        if let Some(r) = r.borrow_mut().as_mut() {
            r.cadres.push(c);
        }
    });
}

pub unsafe fn cadre_rond(rt: &ID2D1RenderTarget, x: f32, y: f32, rayon: f32) {
    if !actif() {
        return;
    }
    let (kx, ky, dx, dy) = vers_planche(rt);
    let c = Cadre::Rond(x * kx + dx, y * ky + dy, rayon * kx);
    RELEVE.with(|r| {
        if let Some(r) = r.borrow_mut().as_mut() {
            r.cadres.push(c);
        }
    });
}

pub unsafe fn aiguille(rt: &ID2D1RenderTarget, x: f32, y: f32, bout: f32, queue: f32, angles: (f32, f32)) {
    if !actif() {
        return;
    }
    let (kx, ky, dx, dy) = vers_planche(rt);
    let a = Aiguille { x: x * kx + dx, y: y * ky + dy, bout: bout * kx, queue: queue * kx, angles };
    RELEVE.with(|r| {
        if let Some(r) = r.borrow_mut().as_mut() {
            r.aiguilles.push(a);
        }
    });
}

#[cfg(test)]
fn aire(c: &Cadre) -> f32 {
    match *c {
        Cadre::Boite([g, h, d, b]) => (d - g) * (b - h),
        Cadre::Rond(_, _, r) => 3.14 * r * r,
    }
}

#[cfg(test)]
fn contient(c: &Cadre, x: f32, y: f32) -> bool {
    match *c {
        Cadre::Boite([g, h, d, b]) => (g..=d).contains(&x) && (h..=b).contains(&y),
        Cadre::Rond(cx, cy, r) => (x - cx).hypot(y - cy) <= r,
    }
}

/// La marge la plus faible entre une boîte et le bord intérieur de son cadre.
#[cfg(test)]
fn marge(c: &Cadre, [g, h, d, b]: [f32; 4]) -> f32 {
    match *c {
        Cadre::Boite([cg, ch, cd, cb]) => (g - cg).min(h - ch).min(cd - d).min(cb - b),
        Cadre::Rond(x, y, r) => [(g, h), (d, h), (g, b), (d, b)].iter().map(|p| r - (p.0 - x).hypot(p.1 - y)).fold(f32::MAX, f32::min),
    }
}

/// Ce qui ne respecte pas les règles, une ligne par défaut.
#[cfg(test)]
pub fn defauts(r: &Releve) -> Vec<String> {
    let mut v = Vec::new();
    let court = |s: &str| s.chars().take(40).collect::<String>();
    let ou = |b: [f32; 4]| format!("[{:.0} {:.0} {:.0} {:.0}]", b[0], b[1], b[2], b[3]);
    for (i, t) in r.textes.iter().enumerate() {
        let (cx, cy) = ((t.boite[0] + t.boite[2]) * 0.5, (t.boite[1] + t.boite[3]) * 0.5);
        if t.taille < MINI - 0.05 {
            v.push(format!("petit ({:.1}) « {} »", t.taille, court(&t.s)));
        }
        if t.tronque && t.s.chars().any(|c| "€$£%".contains(c)) {
            v.push(format!("chiffre coupé « {} »", t.s));
        }
        match r.cadres.iter().filter(|c| contient(c, cx, cy)).min_by(|a, b| aire(a).total_cmp(&aire(b))) {
            None => v.push(format!("hors cadre « {} » {}", court(&t.s), ou(t.boite))),
            Some(c) if marge(c, t.boite) < MARGE - 0.5 => v.push(format!("marge {:.0} « {} » {} dans {c:?}", marge(c, t.boite), court(&t.s), ou(t.boite))),
            _ => {}
        }
        for u in &r.textes[i + 1..] {
            let (a, b) = (t.boite, u.boite);
            if a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3] {
                v.push(format!("chevauche « {} » {} et « {} » {}", court(&t.s), ou(a), court(&u.s), ou(b)));
            }
        }
    }
    // Un cadre posé dans un autre (carte dans le panneau du décor) garde la même marge.
    for (i, c) in r.cadres.iter().enumerate() {
        let Cadre::Boite(b) = *c else { continue };
        let (x, y) = ((b[0] + b[2]) * 0.5, (b[1] + b[3]) * 0.5);
        for (j, p) in r.cadres.iter().enumerate() {
            if i != j && matches!(p, Cadre::Boite(_)) && aire(p) > aire(c) * 1.02 && contient(p, x, y) && marge(p, b) < MARGE - 0.5 {
                v.push(format!("carte {} à {:.0} du bord de {p:?}", ou(b), marge(p, b)));
            }
        }
    }
    // Les aiguilles sur toute leur course, contre les textes qui ne sont pas des graduations.
    for a in &r.aiguilles {
        for t in &r.textes {
            if t.s.chars().all(|c| c.is_ascii_digit() || "+−kM".contains(c)) {
                continue;
            }
            let touche = (0..=100).any(|i| {
                let angle = (a.angles.0 + (a.angles.1 - a.angles.0) * i as f32 / 100.0).to_radians();
                (0..=40).any(|j| {
                    let d = -a.queue + (a.bout + a.queue) * j as f32 / 40.0;
                    let (x, y) = (a.x + d * angle.cos(), a.y + d * angle.sin());
                    x > t.boite[0] - 4.0 && x < t.boite[2] + 4.0 && y > t.boite[1] - 4.0 && y < t.boite[3] + 4.0
                })
            });
            if touche {
                v.push(format!("aiguille sur « {} » {}", court(&t.s), ou(t.boite)));
            }
        }
    }
    v
}
