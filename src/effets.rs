// Le temps qu'il fait : soleil, nuages et brume derrière ce que montre la page, pluie, neige et éclair devant. Tout est déduit de l'heure :
// aucune particule n'est mémorisée. Les opacités restent basses pour que le texte se lise.
use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

use windows::core::Interface;
use windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP;
use windows::Win32::Graphics::Direct2D::*;
use windows_numerics::Matrix3x2;

use crate::commun::{col, ellipse, pt, rect};
use crate::lutins::Lutins;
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

/// Quelque chose tombe ou clignote : la page est redessinée au moins 15 fois par seconde.
pub fn animes() -> bool {
    courants().anime()
}

/// Nombre pseudo-aléatoire stable, de 0 à 1.
fn hasard(i: u32, sel: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B1) ^ sel.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 13;
    (x >> 8) as f32 / 16_777_216.0
}

/// Longueur des gouttes et rayon des flocons, du plus petit au plus grand, sur un écran haut de 1080 pixels.
const GOUTTES: (f32, f32) = (24.0, 50.0);
const FLOCONS: (f32, f32) = (1.8, 4.6);
/// Images de la planche pour chacun : l'agrandissement reste sous 11 % pour les gouttes, 13 % pour les flocons.
const EXEMPLAIRES: usize = 4;
/// La pluie penche : ce qu'une goutte recule pour un pixel de hauteur.
const PENTE: f32 = 0.14;

/// Taille de l'exemplaire `i`, au milieu de sa part des tailles (en proportion).
fn exemplaire((min, max): (f32, f32), i: usize) -> f32 {
    min * (max / min).powf((i as f32 + 0.5) / EXEMPLAIRES as f32)
}

/// L'exemplaire le plus proche d'une taille.
fn choisir((min, max): (f32, f32), taille: f32) -> usize {
    ((((taille / min).ln() / (max / min).ln()).max(0.0) * EXEMPLAIRES as f32) as usize).min(EXEMPLAIRES - 1)
}

thread_local! {
    /// Gouttes et flocons en images, par cible de rendu et échelle ; None : cible sans lots d'images, tout est tracé.
    static LOTS: RefCell<Vec<(usize, f32, Option<Lutins>)>> = const { RefCell::new(Vec::new()) };
}

/// Une cible va disparaître : ne rien garder qui la retienne. Les autres referont leur planche.
pub fn liberer() {
    let _ = LOTS.try_with(|l| l.borrow_mut().clear());
    let _ = FLOUS.try_with(|f| f.borrow_mut().clear());
}

unsafe fn planche(rt: &ID2D1RenderTarget, k: f32) -> Option<Lutins> {
    let tailles = |t: (f32, f32), k: f32| std::array::from_fn::<f32, EXEMPLAIRES, _>(|i| exemplaire(t, i) * k);
    Lutins::averse(rt, 1.7 * k, &tailles(GOUTTES, k * PENTE.hypot(1.0)), &tailles(FLOCONS, k)).ok()
}

/// Profil des nuages : plein au centre, presque plat au bord, pour qu'aucun contour ne se voie.
fn fondu(u: f32) -> f32 {
    (1.0 - u * u).max(0.0).powi(2)
}

/// Un nuage fondu couvre plus large que son ellipse nette, pour garder à peu près la même présence.
pub const ETALE: f32 = 1.4;

thread_local! {
    /// Un pinceau fondu par couleur et par page (reconnue à son pinceau uni, commun à l'écran et à ses images gardées).
    static FLOUS: RefCell<Vec<(ID2D1SolidColorBrush, u32, ID2D1RadialGradientBrush)>> = const { RefCell::new(Vec::new()) };
}

/// Le pinceau fondu de couleur `c`, pour `tache`.
pub unsafe fn flou(rt: &ID2D1RenderTarget, b: &ID2D1SolidColorBrush, c: u32) -> Option<ID2D1RadialGradientBrush> {
    FLOUS.with(|f| {
        let mut f = f.borrow_mut();
        if let Some(p) = f.iter().find(|p| p.0 == *b && p.1 == c) {
            return Some(p.2.clone());
        }
        let etapes: [D2D1_GRADIENT_STOP; 11] = std::array::from_fn(|i| {
            let u = i as f32 / 10.0;
            D2D1_GRADIENT_STOP { position: u, color: col(c, fondu(u)) }
        });
        let etapes = rt.CreateGradientStopCollection(&etapes, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
        let p = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: pt(0.0, 0.0), gradientOriginOffset: pt(0.0, 0.0), radiusX: 1.0, radiusY: 1.0 };
        let p = rt.CreateRadialGradientBrush(&p, None, &etapes).ok()?;
        f.push((b.clone(), c, p.clone()));
        Some(p)
    })
}

/// Une ellipse sans bord visible. En rectangle : rien à découper en triangles pour le processeur.
pub unsafe fn tache(rt: &ID2D1RenderTarget, p: &ID2D1RadialGradientBrush, (x, y): (f32, f32), (rx, ry): (f32, f32), a: f32) {
    p.SetOpacity(a);
    p.SetTransform(&Matrix3x2 { M11: rx, M12: 0.0, M21: 0.0, M22: ry, M31: x, M32: y });
    rt.FillRectangle(&rect(x - rx, y - ry, x + rx, y + ry), p);
}

/// Ralentit soleil, nuages et brume sur une page redessinée toutes les `pas` secondes : 2 pixels au plus par image.
/// À pleine vitesse, rien n'y dépasse 0,0235 fois le grand côté de l'écran par seconde.
fn vitesse(pas: f32, cote: f32) -> f32 {
    (2.0 / (0.0235 * cote * pas)).min(1.0)
}

/// Ce que montre `fond` : une page gardée en image est à refaire quand il change.
pub type Fond = ([f32; 3], usize);

pub fn cle() -> Fond {
    let e = courants();
    ([e.soleil, e.nuages, e.brume], INTENSITE.load(Ordering::Relaxed))
}

/// Soleil, nuages et brume : juste après le décor, derrière tout le reste (pixels, transformation identité).
/// `pas` : secondes entre deux dessins ; 0 si la page est animée, infini si rien n'est régulier (nuages immobiles).
pub unsafe fn fond(rt: &ID2D1RenderTarget, b: &ID2D1SolidColorBrush, largeur: f32, hauteur: f32, pas: f32) {
    let e = courants();
    let t = temps() * vitesse(pas, largeur.max(hauteur));
    let force = FORCE[INTENSITE.load(Ordering::Relaxed)];
    let k = hauteur / 1080.0;
    let opacite = |a: f32| (a * force).min(0.6);
    let voile = |c: u32, a: f32| {
        b.SetColor(&col(c, opacite(a)));
        rt.FillRectangle(&rect(0.0, 0.0, largeur, hauteur), b);
    };

    if e.soleil > 0.0 {
        // Halo chaud venant du coin haut droit.
        let souffle = 1.0 + 0.04 * (t * 0.4).sin();
        if let Some(p) = flou(rt, b, 0xffc267) {
            for i in 0..6 {
                let r = hauteur * (0.18 + 0.17 * i as f32) * souffle * ETALE;
                tache(rt, &p, (largeur * 0.92, -hauteur * 0.05), (r, r), opacite(0.045 * e.soleil));
            }
        }
        voile(0xffb04a, 0.04 * e.soleil);
    }
    if e.nuages > 0.15 {
        voile(0x6d7a8c, 0.08 * e.nuages);
        if let Some(p) = flou(rt, b, 0xc3ccd9) {
            for i in 0..5u32 {
                let l = largeur * (0.16 + 0.12 * hasard(i, 2));
                // Il entre et sort tout entier, bord fondu compris.
                let m = l * (0.7 + 0.55 * ETALE);
                let x = ((hasard(i, 1) + t * (0.004 + 0.003 * hasard(i, 3))) % 1.0) * (largeur + 2.0 * m) - m;
                let y = hauteur * (0.02 + 0.3 * hasard(i, 4));
                // Ses quatre taches se recouvrent moins que des ellipses nettes : un peu plus denses, le milieu reste le même.
                for j in 0..4u32 {
                    let dx = (hasard(i * 7 + j, 5) - 0.5) * l * 1.4;
                    let dy = (hasard(i * 7 + j, 6) - 0.5) * l * 0.25;
                    tache(rt, &p, (x + dx, y + dy), (l * 0.55 * ETALE, l * 0.2 * ETALE), opacite(0.046 * e.nuages));
                }
            }
        }
    }
    if e.brume > 0.0 {
        voile(0xaab4bd, 0.12 * e.brume);
        if let Some(p) = flou(rt, b, 0xc9d1d6) {
            for i in 0..7u32 {
                let y = hauteur * (0.35 + 0.1 * i as f32) + (t * 0.15 + i as f32).sin() * 14.0 * k;
                let x = largeur * (0.5 + 0.45 * (t * 0.03 + i as f32 * 1.7).sin());
                tache(rt, &p, (x, y), (largeur * 0.55 * ETALE, 46.0 * k * ETALE), opacite(0.06 * e.brume));
            }
        }
    }
}

fn temps() -> f32 {
    static DEPART: OnceLock<Instant> = OnceLock::new();
    DEPART.get_or_init(Instant::now).elapsed().as_secs_f32()
}

/// Pluie, neige et éclair, par-dessus la page (coordonnées en pixels, transformation identité).
pub unsafe fn dessiner(rt: &ID2D1RenderTarget, b: &ID2D1SolidColorBrush, largeur: f32, hauteur: f32) {
    let e = courants();
    if !e.anime() {
        return;
    }
    let t = temps();
    if e.pluie <= 0.0 && e.neige <= 0.0 {
        return couche(rt, b, largeur, hauteur, &e, t, None);
    }
    LOTS.with(|lots| {
        let (mut lots, cle, k) = (lots.borrow_mut(), rt.as_raw() as usize, hauteur / 1080.0);
        let i = lots.iter().position(|l| l.0 == cle && l.1 == k).unwrap_or_else(|| {
            lots.push((cle, k, planche(rt, k)));
            lots.len() - 1
        });
        couche(rt, b, largeur, hauteur, &e, t, lots[i].2.as_ref());
    });
}

/// Ce qui tombe à l'instant `t` ; pluie et neige en un seul lot d'images si `lots` est là, sinon trait par trait.
unsafe fn couche(rt: &ID2D1RenderTarget, b: &ID2D1SolidColorBrush, largeur: f32, hauteur: f32, e: &Effets, t: f32, lots: Option<&Lutins>) {
    let force = FORCE[INTENSITE.load(Ordering::Relaxed)];
    let k = hauteur / 1080.0;
    let couleur = |c: u32, a: f32| col(c, (a * force).min(0.6));
    let teinte = |c: u32, a: f32| {
        b.SetColor(&couleur(c, a));
        b
    };
    if let Some(lu) = lots {
        lu.debuter();
    }

    if e.pluie > 0.0 {
        let n = (380.0 * e.pluie * largeur / 1920.0) as u32;
        for i in 0..n {
            let v = 0.9 + 0.5 * hasard(i, 12);
            let p = (hasard(i, 11) + t * v) % 1.0;
            let y = p * (hauteur + 60.0 * k) - 30.0 * k;
            let x = hasard(i, 10) * (largeur + 120.0 * k) - p * 100.0 * k;
            let l = GOUTTES.0 + (GOUTTES.1 - GOUTTES.0) * hasard(i, 13);
            let (de, vers) = (pt(x, y), pt(x - l * k * PENTE, y + l * k));
            let (c, a) = (0xc8dcf8, 0.26 + 0.24 * hasard(i, 14));
            match lots {
                Some(lu) => lu.barre(choisir(GOUTTES, l), de, vers, 1.7 * k, couleur(c, a)),
                None => rt.DrawLine(de, vers, teinte(c, a), 1.7 * k, None),
            }
        }
    }
    if e.neige > 0.0 {
        let n = (240.0 * e.neige * largeur / 1920.0) as u32;
        for i in 0..n {
            let v = 0.05 + 0.07 * hasard(i, 22);
            let p = (hasard(i, 21) + t * v) % 1.0;
            let y = p * (hauteur + 20.0 * k) - 10.0 * k;
            let x = hasard(i, 20) * largeur + (t * 0.7 + i as f32).sin() * 18.0 * k;
            let r = FLOCONS.0 + (FLOCONS.1 - FLOCONS.0) * hasard(i, 23);
            let (c, a) = (0xf6f9fd, 0.4 + 0.3 * hasard(i, 24));
            match lots {
                Some(lu) => lu.poser(&lu.halos[choisir(FLOCONS, r)], Matrix3x2 { M11: r * k, M12: 0.0, M21: 0.0, M22: r * k, M31: x, M32: y }, couleur(c, a)),
                None => rt.FillEllipse(&ellipse(x, y, r * k, r * k), teinte(c, a)),
            }
        }
    }
    if let Some(lu) = lots {
        lu.vider();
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commun;

    /// Chaque taille a un exemplaire assez proche pour que son bord garde la largeur d'un pixel.
    #[test]
    fn exemplaires_proches() {
        for (bornes, ecart) in [(GOUTTES, 1.11f32), (FLOCONS, 1.13)] {
            for i in 0..=100 {
                let t = bornes.0 + (bornes.1 - bornes.0) * i as f32 / 100.0;
                let e = exemplaire(bornes, choisir(bornes, t));
                assert!((t / e).max(e / t) < ecart, "{t} avec {e}");
            }
        }
    }

    #[test]
    fn nuages_lents_sur_une_page_gardee() {
        assert_eq!(vitesse(0.0, 1920.0), 1.0);
        assert_eq!(vitesse(f32::INFINITY, 1920.0), 0.0);
        for cote in [1080.0, 1920.0, 3840.0] {
            // Le plus rapide de chacun, en part de la largeur : nuages (marge comprise), brume, halo du soleil.
            for v in [0.007 * (1.0 + 2.0 * 0.28 * (0.7 + 0.55 * ETALE)), 0.45 * 0.03, 0.04 * 0.4 * 1.03 * ETALE] {
                for pas in [1.0f32, 2.0, 5.0, 12.0] {
                    assert!(v * cote * pas * vitesse(pas, cote) <= 2.0);
                }
            }
        }
    }

    #[test]
    fn nuage_sans_bord() {
        assert_eq!((fondu(0.0), fondu(1.0)), (1.0, 0.0));
        assert!(fondu(0.9) < 0.04);
        assert!((0..10).all(|i| fondu(i as f32 / 10.0) > fondu((i + 1) as f32 / 10.0)));
    }

    /// Repère relatif, comme `cout_du_rendu` (cerveau.rs) : temps du fil appelant, sans carte graphique.
    /// Sous la pluie, Horloge n'est refaite que toutes les 2 s : à 15 images/s, compter en plus 1/30 de son coût sans pluie.
    /// Affiche aussi l'écart entre la pluie (la neige) en lot et tracée : moyen et maximal, sur 255.
    /// `cargo test --release cout_des_effets -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn cout_des_effets() {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Direct2D::Common::*;
        use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
        use windows::Win32::Graphics::Imaging::{GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnDemand};
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        const IMAGES: u32 = 200;
        // Hors mesure : décor, polices et planches se préparent aux premières images.
        unsafe fn mesurer(nom: &str, mut image: impl FnMut()) {
            (0..5).for_each(|_| image());
            let debut = crate::cerveau::tests::temps_du_fil();
            (0..IMAGES).for_each(|_| image());
            println!("{nom} : {:.2} ms", (crate::cerveau::tests::temps_du_fil() - debut) / IMAGES as f64);
        }
        unsafe {
            crate::config::sans_dossier();
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).unwrap();
            let rtp = D2D1_RENDER_TARGET_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            commun::choisir_theme(5);
            crate::meteo::donnees_fictives();
            crate::agenda::donnees_fictives();
            crate::lieu::regler_en_memoire(crate::lieu::Lieu { agenda: "https://example.invalid/demo.ics".into(), ..crate::lieu::actuel() });
            for (w, h) in [(1920u32, 1080u32), (2560, 1440)] {
                println!("{w} × {h}");
                let image = commun::wic().unwrap().CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnDemand).unwrap();
                let rt = factory.CreateWicBitmapRenderTarget(&image, &rtp).unwrap();
                commun::hors_ecran(rt.clone());
                let solide = rt.CreateSolidColorBrush(&col(0xffffff, 1.0), None).unwrap();
                regler(true, 1, 0);
                // Codes météo sans autre effet que le leur, à pleine force.
                for (nom, code, nuages) in [("pluie", 65, 0.0), ("neige", 75, 0.0), ("nuages", 3, 1.0)] {
                    meteo::fixer(code, nuages);
                    mesurer(nom, || {
                        rt.BeginDraw();
                        rt.Clear(Some(&col(0x05070d, 1.0)));
                        fond(&rt, &solide, w as f32, h as f32, 0.0);
                        dessiner(&rt, &solide, w as f32, h as f32);
                        rt.EndDraw(None, None).unwrap();
                    });
                    if nom == "nuages" {
                        continue;
                    }
                    let lots = planche(&rt, h as f32 / 1080.0).expect("lots d'images");
                    let [a, b] = [Some(&lots), None].map(|lots| {
                        rt.BeginDraw();
                        rt.Clear(Some(&col(0x05070d, 1.0)));
                        couche(&rt, &solide, w as f32, h as f32, &courants(), 12.3, lots);
                        rt.EndDraw(None, None).unwrap();
                        let mut pixels = vec![0u8; (w * h * 4) as usize];
                        image.CopyPixels(std::ptr::null(), w * 4, &mut pixels).unwrap();
                        pixels
                    });
                    let ecarts = a.iter().zip(&b).map(|(a, b)| a.abs_diff(*b));
                    println!("{nom}, écart : {:.3} en moyenne, {} au plus", ecarts.clone().map(f64::from).sum::<f64>() / a.len() as f64, ecarts.max().unwrap());
                }
                let mut page = crate::horloge::Cible::creer(&factory, HWND::default(), w, h).unwrap();
                for (nom, actif) in [("Horloge sans pluie", false), ("Horloge sous la pluie", true)] {
                    regler(actif, 1, 4);
                    mesurer(nom, || assert!(!page.dessiner(1.0)));
                }
            }
            regler(false, 1, 0);
        }
    }
}
