// Page « Ciel » : la voûte visible en ce moment à la ville choisie, la Lune, les planètes, le Soleil et le
// prochain passage de la station spatiale. Planche de 2576 x 1449. Recalcul une fois par minute.
use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows::core::{Result, HRESULT};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_UNKNOWN;
use windows_numerics::Matrix3x2;

use crate::astro::{self, Lieu, Passage, Position};
use crate::commun::{self, col, ellipse, pt, rect, rond, texte, Aligne, SANS, SERIF};
use crate::effets::ETALE;
use crate::etoiles::{CONSTELLATIONS, ETOILES};
use crate::langue::{anglais, tr};
use crate::meteo;

/// Cases de la fenêtre de réglages (bits de `Ecran::ciel`).
pub const TRAITS: u8 = 1;
pub const NOMS: u8 = 2;
pub const STATION: u8 = 4;

const CREME: u32 = 0xf1e6cc;
const DOUX: u32 = 0xc9b68f;
const OR: u32 = 0xecd7a4;
const LAITON: u32 = 0xb8965c;

/// Centre et rayon de la voûte sur la planche.
pub const CX: f32 = 1000.0;
pub const CY: f32 = 718.0;
pub const R: f32 = 610.0;
/// Le panneau d'un thème sans `[zones]` : gauche, haut, droite, bas sur la planche.
pub const PANNEAU: [f32; 4] = [1780.0, 70.0, 2460.0, 1245.0];

/// Aucun texte n'est dessiné plus petit sur la planche : ce qui ne tient pas est retiré.
const MINI: f32 = 24.0;
/// Tailles sur la planche des noms de la voûte (constellations et heures, planètes) et du panneau.
const NOM: f32 = 26.0;
const ASTRE: f32 = 28.0;
const TEXTE: f32 = 26.0;
const TITRE: f32 = 30.0;
const _: () = assert!(NOM >= MINI && ASTRE >= MINI && TEXTE >= MINI && TITRE >= MINI);

/// Place prise par un texte centré en `x`, de haut `y` (largeur estimée).
fn boite(s: &str, taille: f32, x: f32, y: f32) -> [f32; 4] {
    let l = 0.55 * taille * s.chars().count() as f32;
    [x - l * 0.5, y, x + l * 0.5, y + 1.3 * taille]
}

fn libre(prises: &[[f32; 4]], b: [f32; 4]) -> bool {
    prises.iter().all(|p| b[2] <= p[0] || b[0] >= p[2] || b[3] <= p[1] || b[1] >= p[3])
}

fn maintenant() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn lieu() -> Option<Lieu> {
    let m = crate::lieu::actuel();
    m.connu().then_some(Lieu { latitude: m.latitude, longitude: m.longitude })
}

/// Lever et coucher du Soleil aujourd'hui, pour la page Horloge.
pub fn lever_coucher() -> Option<(String, String)> {
    let v = calculer(maintenant(), lieu()?);
    Some((v.lever, v.coucher))
}

// ---------------------------------------------------------------- station : un fil à part

const JOUR: f64 = 86400.0;
static PASSAGE: Mutex<(Option<Passage>, bool)> = Mutex::new((None, false)); // passage, éléments connus
static ACTIF: AtomicBool = AtomicBool::new(false);
static FIL: OnceLock<std::thread::Thread> = OnceLock::new();

/// Éléments orbitaux de la station : le fichier gardé s'il a moins d'un jour, sinon CelesTrak.
fn elements(http: &mut crate::http::Http) -> Option<astro::Orbite> {
    let fichier = crate::config::dossier().map(|d| d.join("iss.tle"));
    let age = fichier.as_ref().and_then(|f| f.metadata().ok()?.modified().ok()?.elapsed().ok());
    let garde = || fichier.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| astro::tle(&t));
    if age.is_some_and(|a| a.as_secs_f64() < JOUR) {
        return garde();
    }
    let recu = http.get("celestrak.org", "/NORAD/elements/gp.php?CATNR=25544&FORMAT=TLE").ok().filter(|r| r.status == 200);
    if let Some(r) = recu {
        let texte = String::from_utf8_lossy(&r.body).into_owned();
        if let Some(o) = astro::tle(&texte) {
            if let Some(f) = &fichier {
                let _ = std::fs::write(f, &texte);
            }
            crate::dbg("station : éléments orbitaux reçus de CelesTrak");
            return Some(o);
        }
    }
    garde()
}

fn boucle() {
    let Ok(mut http) = crate::http::Http::new() else { return };
    let mut version = u32::MAX;
    let mut orbite: Option<astro::Orbite> = None;
    let mut essai = 0.0; // dernière tentative de lecture
    let mut calcule = 0.0;
    loop {
        if !ACTIF.load(Ordering::SeqCst) {
            std::thread::park();
            continue;
        }
        let Some(l) = lieu() else {
            std::thread::park_timeout(Duration::from_secs(60));
            continue;
        };
        let t = maintenant();
        // La ville a changé : refaire le calcul.
        if version != crate::lieu::version() {
            (version, calcule) = (crate::lieu::version(), 0.0);
        }
        // Une fois par jour ; nouvel essai dans l'heure si rien de récent.
        let vieux = orbite.is_none_or(|o| t - o.epoque > 2.0 * JOUR);
        if t - essai > if vieux { 3600.0 } else { JOUR } {
            essai = t;
            if let Some(o) = elements(&mut http) {
                orbite = Some(o);
                calcule = 0.0;
            }
        }
        // Au-delà de cinq jours, les éléments ne valent plus rien.
        let fini = PASSAGE.lock().is_ok_and(|p| p.0.is_some_and(|p| p.fin < t));
        if fini || t - calcule > 3600.0 {
            calcule = t;
            let o = orbite.filter(|o| t - o.epoque < 5.0 * JOUR);
            let p = o.and_then(|o| astro::prochain_passage(&o, t, l));
            if let Ok(mut e) = PASSAGE.lock() {
                *e = (p, o.is_some());
            }
        }
        std::thread::park_timeout(Duration::from_secs(60));
    }
}

/// Démarre ou endort le suivi de la station.
pub fn activer(oui: bool) {
    let oui = oui && lieu().is_some();
    if ACTIF.swap(oui, Ordering::SeqCst) == oui {
        return;
    }
    if let Some(f) = FIL.get() {
        f.unpark();
    } else if oui {
        let _ = FIL.set(crate::commun::fil("station", boucle).thread().clone());
    }
}

// ---------------------------------------------------------------- heures en clair

/// Écart entre l'heure locale et l'UTC, en secondes.
// ponytail: écart du moment appliqué aux jours suivants (faux d'une heure autour d'un changement d'heure).
fn decalage(t: f64) -> f64 {
    let h = crate::heure_locale();
    let local = f64::from(h.hour) * 3600.0 + f64::from(h.minute) * 60.0 + f64::from(h.second);
    let d = (local - t.rem_euclid(JOUR) + JOUR * 1.5).rem_euclid(JOUR) - JOUR * 0.5;
    (d / 900.0).round() * 900.0
}

fn heure(t: f64, d: f64) -> String {
    let m = ((t + d + 30.0).rem_euclid(JOUR) / 60.0) as u32;
    crate::unites::heure((m / 60) as u16, (m % 60) as u16)
}

const SEMAINE: [(&str, &str); 7] =
    [("Sunday", "dimanche"), ("Monday", "lundi"), ("Tuesday", "mardi"), ("Wednesday", "mercredi"), ("Thursday", "jeudi"), ("Friday", "vendredi"), ("Saturday", "samedi")];

fn jour_semaine(t: f64, d: f64) -> &'static str {
    let (en, fr) = SEMAINE[(((t + d) / JOUR).floor() as i64 + 4).rem_euclid(7) as usize];
    tr(en, fr)
}

fn quand(t: f64, depuis: f64, d: f64) -> &'static str {
    match ((t + d) / JOUR).floor() as i64 - ((depuis + d) / JOUR).floor() as i64 {
        0 => tr("today", "aujourd'hui"),
        1 => tr("tomorrow", "demain"),
        _ => jour_semaine(t, d),
    }
}

fn direction(azimut: f64) -> &'static str {
    let (en, fr) = [
        ("north", "nord"),
        ("northeast", "nord-est"),
        ("east", "est"),
        ("southeast", "sud-est"),
        ("south", "sud"),
        ("southwest", "sud-ouest"),
        ("west", "ouest"),
        ("northwest", "nord-ouest"),
    ][((azimut + 22.5).rem_euclid(360.0) / 45.0) as usize];
    tr(en, fr)
}

/// Les noms des planètes et des constellations sont écrits en français dans les tables.
const EN: [(&str, &str); 30] = [
    ("Mercure", "Mercury"), ("Vénus", "Venus"), ("Mars", "Mars"), ("Jupiter", "Jupiter"), ("Saturne", "Saturn"),
    ("Grande Ourse", "Ursa Major"), ("Petite Ourse", "Ursa Minor"), ("Cassiopée", "Cassiopeia"), ("Céphée", "Cepheus"),
    ("Cygne", "Cygnus"), ("Lyre", "Lyra"), ("Aigle", "Aquila"), ("Hercule", "Hercules"), ("Couronne boréale", "Corona Borealis"),
    ("Bouvier", "Boötes"), ("Lion", "Leo"), ("Vierge", "Virgo"), ("Gémeaux", "Gemini"), ("Cocher", "Auriga"), ("Taureau", "Taurus"),
    ("Orion", "Orion"), ("Grand Chien", "Canis Major"), ("Petit Chien", "Canis Minor"), ("Persée", "Perseus"), ("Andromède", "Andromeda"), ("Pégase", "Pegasus"), ("Scorpion", "Scorpius"), ("Sagittaire", "Sagittarius"),
    ("Bélier", "Aries"), ("Poisson austral", "Piscis Austrinus"),
];

fn nom_astre(fr: &'static str) -> &'static str {
    tr(EN.iter().find(|n| n.0 == fr).map_or(fr, |n| n.1), fr)
}

fn phase(l: &astro::Lune) -> &'static str {
    let e = l.eclairee;
    match () {
        _ if e < 0.03 => tr("New moon", "Nouvelle lune"),
        _ if e > 0.97 => tr("Full moon", "Pleine lune"),
        _ if (0.45..=0.55).contains(&e) && l.croissante => tr("First quarter", "Premier quartier"),
        _ if (0.45..=0.55).contains(&e) => tr("Last quarter", "Dernier quartier"),
        _ if e < 0.5 && l.croissante => tr("Waxing crescent", "Premier croissant"),
        _ if e < 0.5 => tr("Waning crescent", "Dernier croissant"),
        _ if l.croissante => tr("Waxing gibbous", "Gibbeuse croissante"),
        _ => tr("Waning gibbous", "Gibbeuse décroissante"),
    }
}

fn eclairee(e: f64) -> String {
    if anglais() { format!("{:.0}% lit", e * 100.0) } else { format!("Éclairée à {:.0} %", e * 100.0) }
}

fn date(t: f64, d: f64) -> String {
    const MOIS: [(&str, &str); 12] = [
        ("January", "janvier"), ("February", "février"), ("March", "mars"), ("April", "avril"), ("May", "mai"), ("June", "juin"),
        ("July", "juillet"), ("August", "août"), ("September", "septembre"), ("October", "octobre"), ("November", "novembre"), ("December", "décembre"),
    ];
    let loc = crate::heure_locale();
    let (en, fr) = MOIS[usize::from(loc.month.clamp(1, 12)) - 1];
    if anglais() {
        let jour = if crate::unites::jour_avant_mois() { format!("{} {en}", loc.day) } else { format!("{en} {}", loc.day) };
        format!("{}, {jour}, {}", jour_semaine(t, d), heure(t - 30.0, d))
    } else {
        format!("{} {} {fr}, {}", jour_semaine(t, d), loc.day, heure(t - 30.0, d))
    }
}

// ---------------------------------------------------------------- ce qui ne change qu'à la minute

/// Voûte vue d'en dessous : zénith au centre, nord en haut, est à gauche.
fn projeter(p: Position) -> (f32, f32) {
    let r = R * ((90.0 - p.hauteur) / 90.0) as f32;
    let a = p.azimut.to_radians() as f32;
    (CX - r * a.sin(), CY - r * a.cos())
}

struct Vue {
    minute: u64,
    version: u32,
    anglais: bool,
    soleil: Position,
    course: Vec<(f32, f32)>,
    heures: Vec<((f32, f32), u32)>,
    etoiles: Vec<Option<(f32, f32)>>,
    planetes: Vec<(&'static str, Position)>,
    lune: astro::Lune,
    lever: String,
    coucher: String,
    /// Prochain ciel étoilé, s'il fait encore clair.
    nuit: Option<String>,
    planetes_titre: String,
    planetes_liste: Vec<String>,
    date: String,
}

/// Premier instant après `t` où le Soleil passe sous la hauteur donnée (pas de 5 minutes, sur un jour).
fn sous(t: f64, hauteur: f64, l: Lieu) -> Option<f64> {
    (0..=288).map(|i| t + 300.0 * f64::from(i)).find(|&x| astro::soleil(x, l).hauteur < hauteur)
}

fn calculer(t: f64, l: Lieu) -> Vue {
    let d = decalage(t);
    let soleil = astro::soleil(t, l);
    let minuit = ((t + d) / JOUR).floor() * JOUR - d;

    // Course du Soleil du jour, lever et coucher (bord supérieur et réfraction : -0,83°).
    let (mut course, mut heures) = (Vec::new(), Vec::new());
    let (mut lever, mut coucher) = (None, None);
    let mut avant = astro::soleil(minuit, l).hauteur;
    for i in 1..=288 {
        let x = minuit + 300.0 * f64::from(i);
        let p = astro::soleil(x, l);
        let franchit = |a: f64, b: f64| x - 300.0 + 300.0 * ((-0.833 - a) / (b - a));
        if avant < -0.833 && p.hauteur >= -0.833 {
            lever = Some(franchit(avant, p.hauteur));
        }
        if avant >= -0.833 && p.hauteur < -0.833 {
            coucher = Some(franchit(avant, p.hauteur));
        }
        avant = p.hauteur;
        if p.hauteur > 0.0 {
            course.push(projeter(p));
            if i % 24 == 0 {
                heures.push((projeter(p), (i / 12) % 24));
            }
        }
    }

    let etoiles = ETOILES
        .iter()
        .map(|&(a, dec, _)| {
            let (a, dec) = astro::precession(f64::from(a), f64::from(dec), t);
            let p = astro::horizontales(a, dec, t, l);
            (p.hauteur > 0.5).then(|| projeter(p))
        })
        .collect();

    let planetes: Vec<(&str, Position)> = astro::PLANETES.iter().map(|&(n, k)| (n, astro::planete(k, t, l))).collect();
    // En plein jour, on annonce celles du soir.
    let soir = if soleil.hauteur < -6.0 { t } else { sous(t, -8.0, l).unwrap_or(t) };
    let planetes_liste = astro::PLANETES
        .iter()
        .filter_map(|&(n, k)| {
            let p = astro::planete(k, soir, l);
            (p.hauteur > 5.0).then(|| {
                let (n, d, h) = (nom_astre(n), direction(p.azimut), p.hauteur);
                if anglais() { format!("{n}: {d}, {h:.0}° up") } else { format!("{n} : {d}, à {h:.0}°") }
            })
        })
        .collect();
    let planetes_titre = if soir == t {
        tr("Visible planets", "Planètes visibles").into()
    } else {
        format!("{} {}", tr("Planets around", "Planètes vers"), heure(soir, d))
    };

    let h = |x: Option<f64>| x.map(|x| heure(x, d)).unwrap_or_else(|| "—".into());
    let nuit = (soleil.hauteur > -12.0).then(|| sous(t, -12.0, l).map(|x| heure(x, d))).flatten();
    let date = date(t, d);

    Vue {
        minute: (t / 60.0) as u64,
        version: crate::lieu::version(),
        anglais: anglais(),
        soleil,
        course,
        heures,
        etoiles,
        planetes,
        lune: astro::lune(t, l),
        lever: h(lever),
        coucher: h(coucher),
        nuit,
        planetes_titre,
        planetes_liste,
        date,
    }
}

// ---------------------------------------------------------------- dessin

/// Options, nuages, météo lue, minute, version du lieu, anglais, place de la barre des tâches, nuages du fond.
type Montre = (u8, f32, bool, u64, u32, bool, [f32; 4], crate::effets::Fond);

pub struct Cible {
    rt: ID2D1RenderTarget,
    fond: Option<ID2D1Bitmap>,
    solide: ID2D1SolidColorBrush,
    vue: Option<Vue>,
    garde: commun::Garde<Montre>,
}

impl Cible {
    pub unsafe fn creer(factory: &ID2D1Factory, hwnd: HWND, w: u32, h: u32) -> Result<Cible> {
        let rtp = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_UNKNOWN, alphaMode: D2D1_ALPHA_MODE_IGNORE },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U { width: w, height: h },
            presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY,
        };
        let rt = commun::cible_rendu_avec(factory, &rtp, &hp)?;
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        Ok(Cible { fond: commun::image_theme(&rt, "ciel"), solide: rt.CreateSolidColorBrush(&col(0xffffff, 1.0), None)?, rt, vue: None, garde: commun::Garde::VIDE })
    }

    unsafe fn couleur(&self, c: u32, a: f32) -> &ID2D1SolidColorBrush {
        self.solide.SetColor(&col(c, a));
        &self.solide
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn t(&self, s: &str, fam: usize, gras: i32, taille: f32, x: f32, y: f32, larg: f32, c: u32, al: Aligne) {
        texte(&self.rt, self.couleur(0x000000, 0.75), s, fam, gras, taille, x + 2.0, y + 2.0, larg, al, false);
        texte(&self.rt, self.couleur(c, 1.0), s, fam, gras, taille, x, y, larg, al, false);
    }

    unsafe fn disque(&self, x: f32, y: f32, r: f32, c: u32, a: f32) {
        self.rt.FillEllipse(&ellipse(x, y, r, r), self.couleur(c, a));
    }

    unsafe fn cercle(&self, x: f32, y: f32, r: f32, c: u32, a: f32, ep: f32) {
        self.rt.DrawEllipse(&ellipse(x, y, r, r), self.couleur(c, a), ep, None);
    }

    unsafe fn ligne(&self, a: (f32, f32), b: (f32, f32), c: u32, al: f32, ep: f32) {
        self.rt.DrawLine(pt(a.0, a.1), pt(b.0, b.1), self.couleur(c, al), ep, None);
    }

    /// La Lune avec sa phase : bande par bande, de la frontière d'ombre au bord éclairé.
    unsafe fn lune(&self, x: f32, y: f32, r: f32, eclairee: f64, croissante: bool) {
        self.disque(x, y, r, 0x2a3247, 1.0);
        let terminateur = 1.0 - 2.0 * eclairee as f32;
        let n = (r * 1.4) as i32;
        let pas = 2.0 * r / n as f32;
        // Sans lissage, les bandes se raccordent sans rayures ; le cercle final adoucit le bord.
        self.rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
        for i in 0..n {
            let dy = -r + (i as f32 + 0.5) * pas;
            let w = (r * r - dy * dy).max(0.0).sqrt();
            let (g, d) = if croissante { (w * terminateur, w) } else { (-w, -w * terminateur) };
            self.rt.FillRectangle(&rect(x + g, y + dy - pas * 0.5, x + d, y + dy + pas * 0.5), self.couleur(0xece7d8, 1.0));
        }
        self.rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        self.cercle(x, y, r, LAITON, 0.8, 2.0);
    }

    /// `k` : échelle de la voûte sur la planche (le décor du thème la réduit).
    unsafe fn voute(&self, v: &Vue, options: u8, nuages: f32, k: f32) {
        let h = v.soleil.hauteur as f32;
        let fond = if h > 0.0 { 0x2f5c93 } else if h > -8.0 { 0x1a2d55 } else { 0x060d22 };
        self.disque(CX, CY, R, fond, 0.93);
        // Avec un décor, son cadre remplace la couronne dessinée et les points cardinaux passent à l'intérieur.
        let cadre = self.fond.is_some();
        for (r, a) in [(R + 6.0, 0.9f32), (R + 22.0, if cadre { 0.0 } else { 0.45 }), (R * 2.0 / 3.0, 0.14), (R / 3.0, 0.14)] {
            self.cercle(CX, CY, r, LAITON, a, if r > R { 3.0 } else { 1.0 });
        }
        for i in 0..if cadre { 0 } else { 72 } {
            let a = i as f32 * PI / 36.0;
            let l = if i % 9 == 0 { 22.0 } else { 9.0 };
            let p = |r: f32| (CX + r * a.sin(), CY - r * a.cos());
            self.ligne(p(R + 6.0), p(R + 6.0 + l), LAITON, 0.7, 2.0);
        }
        // Les textes placés d'abord gardent leur place : les suivants qui les toucheraient sont omis.
        let (nom_t, astre_t) = (NOM / k, ASTRE / k);
        let mut prises: Vec<[f32; 4]> = Vec::new();
        // Points cardinaux (ciel vu d'en dessous : l'est est à gauche).
        for (nom, dx, dy) in [("N", 0.0, -1.0), ("E", -1.0, 0.0), ("S", 0.0, 1.0f32), (tr("W", "O"), 1.0, 0.0)] {
            let d = if cadre { R - 34.0 } else { R + 54.0 };
            self.t(nom, SERIF, 700, 34.0, CX + dx * d, CY + dy * d - 22.0, 60.0, OR, Aligne::Centre);
            prises.push(boite(nom, 34.0, CX + dx * d, CY + dy * d - 22.0));
        }

        // La Lune, le Soleil, les planètes puis les heures réservent leur place avant les constellations.
        let visible = |p: Position, r: f32| {
            let (x, y) = projeter(p);
            [x - r, y - r, x + r, y + r]
        };
        if v.lune.position.hauteur > 0.0 {
            prises.push(visible(v.lune.position, 26.0));
        }
        if v.soleil.hauteur > 0.0 {
            prises.push(visible(v.soleil, 40.0));
        }
        let mut astres = Vec::new();
        if h < 0.0 {
            for &(nom, p) in &v.planetes {
                if p.hauteur > 0.5 {
                    let (x, y) = projeter(p);
                    let n = nom_astre(nom);
                    let l = boite(n, astre_t, 0.0, 0.0)[2] * 2.0;
                    // Près du bord droit, le nom passe à gauche de la planète.
                    let droite = x + 18.0 + l < CX + R - 20.0;
                    let g = if droite { x + 18.0 } else { x - 18.0 - l };
                    let dy = [-0.6f32, 0.4, -1.6].into_iter().find(|d| libre(&prises, [g, y + d * astre_t, g + l, y + (d + 1.3) * astre_t]));
                    prises.push(visible(p, 12.0));
                    if let Some(d) = dy {
                        prises.push([g, y + d * astre_t, g + l, y + (d + 1.3) * astre_t]);
                    }
                    astres.push((nom, p, dy.map(|d| (if droite { x + 18.0 } else { x - 18.0 }, y + d * astre_t, droite))));
                }
            }
        }
        let mut heures = Vec::new();
        if h > -1.0 {
            for &((x, y), heure) in &v.heures {
                let s = if anglais() { format!("{heure}h") } else { format!("{heure} h") };
                let b = boite(&s, nom_t, x, y + 8.0);
                if libre(&prises, b) {
                    prises.push(b);
                    heures.push((s, x, y + 8.0));
                }
            }
        }

        // Étoiles : elles apparaissent au crépuscule et pâlissent sous les nuages.
        // Un nom de constellation ne se pose pas sur une étoile.
        let etoiles_vues: Vec<[f32; 4]> = v.etoiles.iter().flatten().map(|&(x, y)| [x - 3.0, y - 3.0, x + 3.0, y + 3.0]).collect();
        let nuit = ((-3.0 - h) / 9.0).clamp(0.0, 1.0);
        let clarte = nuit * (1.0 - 0.6 * nuages);
        if clarte > 0.01 {
            let mut noms = Vec::new();
            for (nom, etoiles, traits) in CONSTELLATIONS {
                let lieu = |i: u8| v.etoiles[usize::from(i)];
                if options & TRAITS != 0 {
                    for &(a, b) in *traits {
                        if let (Some(a), Some(b)) = (lieu(a), lieu(b)) {
                            self.ligne(a, b, 0x8fa9d8, 0.38 * clarte, 1.6);
                        }
                    }
                }
                // Nom au milieu, seulement si l'essentiel de la constellation est levé.
                let vues: Vec<(f32, f32)> = etoiles.iter().filter_map(|&i| lieu(i)).collect();
                if options & NOMS != 0 && vues.len() * 3 >= etoiles.len() * 2 && vues.len() > 1 {
                    let (x, y) = vues.iter().fold((0.0, 0.0), |s, p| (s.0 + p.0, s.1 + p.1));
                    let n = vues.len() as f32;
                    let (texte, x, milieu) = (nom_astre(nom), x / n, y / n + 6.0);
                    // Au milieu, sinon un peu plus haut ou plus bas.
                    let place = [0.0f32, 1.1, -1.1, 2.0, -2.0].into_iter().map(|d| milieu + d * nom_t).find(|&y| {
                        let b = boite(texte, nom_t, x, y);
                        let coins = [(b[0], b[1]), (b[2], b[1]), (b[0], b[3]), (b[2], b[3])];
                        coins.iter().all(|c| (c.0 - CX).hypot(c.1 - CY) < R - 16.0) && libre(&prises, b) && libre(&etoiles_vues, b)
                    });
                    if let Some(y) = place {
                        prises.push(boite(texte, nom_t, x, y));
                        noms.push((texte, x, y));
                    }
                }
            }
            for (p, &(_, _, mag)) in v.etoiles.iter().zip(ETOILES.iter()) {
                let Some((x, y)) = *p else { continue };
                let r = (6.2 - 1.15 * mag).clamp(1.6, 7.0);
                if mag < 1.3 {
                    self.disque(x, y, r * 2.4, 0xbcd0ff, 0.10 * clarte);
                }
                self.disque(x, y, r, 0xf4f7ff, clarte);
            }
            for (s, x, y) in noms {
                self.t(s, SERIF, 400, nom_t, x, y, 400.0, 0x93a8cc, Aligne::Centre);
            }
        }

        // Planètes.
        for (nom, p, etiquette) in astres {
            let (x, y) = projeter(p);
            let c = match nom {
                "Mars" => 0xff9a6b,
                "Vénus" => 0xfff3c4,
                "Jupiter" => 0xf5d9a8,
                "Saturne" => 0xe6cf8a,
                _ => 0xcfd6e2,
            };
            let a = (1.0 - 0.6 * nuages) * ((-h) / 6.0).clamp(0.3, 1.0);
            self.disque(x, y, 7.0, c, a);
            self.cercle(x, y, 12.0, c, a * 0.5, 1.5);
            if let Some((x, y, droite)) = etiquette {
                self.t(nom_astre(nom), SANS, 600, astre_t, x, y, 240.0, c, if droite { Aligne::Gauche } else { Aligne::Droite });
            }
        }

        // Le jour : la course du Soleil et ses heures.
        if h > -1.0 {
            for p in v.course.windows(2) {
                self.ligne(p[0], p[1], 0xffd27a, 0.55, 2.5);
            }
            for &((x, y), _) in &v.heures {
                self.disque(x, y, 4.0, 0xffd27a, 0.9);
            }
            for (s, x, y) in heures {
                self.t(&s, SANS, 400, nom_t, x, y, 120.0, 0xffe2a8, Aligne::Centre);
            }
        }
        if v.soleil.hauteur > 0.0 {
            let (x, y) = projeter(v.soleil);
            let a = 1.0 - 0.5 * nuages;
            for (r, al) in [(60.0f32, 0.08f32), (38.0, 0.16)] {
                self.disque(x, y, r, 0xffc24d, al * a);
            }
            self.disque(x, y, 22.0, 0xffd873, a);
        }
        if v.lune.position.hauteur > 0.0 {
            let (x, y) = projeter(v.lune.position);
            self.lune(x, y, 24.0, v.lune.eclairee, v.lune.croissante);
        }

        // Voile et nuages, à l'intérieur du cercle.
        if nuages > 0.05 {
            self.disque(CX, CY, R, 0x6d7a8c, 0.12 * nuages);
            let t = (maintenant() % 100_000.0) as f32;
            let Some(flou) = crate::effets::flou(&self.rt, &self.solide, 0xb6c0d0) else { return };
            for i in 0..14u32 {
                let g = |s: u32| ((i.wrapping_mul(2654435761).wrapping_add(s * 40503) >> 7) % 1000) as f32 / 1000.0;
                let a = g(1) * 2.0 * PI + t * 0.0015;
                let l = 70.0 + 110.0 * g(2);
                // Bords fondus compris, un nuage reste dans le cercle.
                let d = g(3).sqrt() * (R - l * (0.45 + 0.55 * ETALE));
                let (x, y) = (CX + d * a.cos(), CY + d * a.sin());
                for k in 0..3 {
                    let centre = (x + (k as f32 - 1.0) * l * 0.45, y + if k == 1 { -l * 0.1 } else { 0.0 });
                    crate::effets::tache(&self.rt, &flou, centre, (l * 0.55 * ETALE, l * 0.24 * ETALE), 0.058 * nuages);
                }
            }
        }
    }

    unsafe fn carte(&self, [g, h, d, b]: [f32; 4]) {
        crate::controle::cadre(&self.rt, [g, h, d, b]);
        self.rt.FillRoundedRectangle(&rond(g, h, d, b, 18.0), self.couleur(0x070c18, 0.78));
        self.rt.DrawRoundedRectangle(&rond(g, h, d, b, 18.0), self.couleur(LAITON, 0.7), 2.0, None);
    }

    /// Quatre cartes empilées au milieu du cadre `[gauche, haut, droite, bas]` de la planche.
    unsafe fn panneau(&self, v: &Vue, options: u8, nuages: f32, [g, haut, d, bas]: [f32; 4]) {
        let (g, haut, d, bas) = (g + 12.0, haut + 12.0, d - 12.0, bas - 12.0);
        let (x, l) = (g + 16.0, d - g - 32.0);
        let lieu = crate::lieu::actuel().lieu;
        let titre = match () {
            _ if lieu.is_empty() => tr("Sky", "Ciel").into(),
            _ if anglais() => format!("Sky over {lieu}"),
            _ => format!("Ciel de {lieu}"),
        };
        let etoile = match &v.nuit {
            Some(h) => format!("{} {h}", tr("Next starry sky at", "Prochain ciel étoilé à")),
            None if v.soleil.hauteur < -12.0 => tr("Night has fallen", "La nuit est tombée").into(),
            None => tr("No dark night these days", "Pas de nuit noire ces jours-ci").into(),
        };
        let mut lignes = vec![(v.date.clone(), CREME), (format!("{} {} – {}", tr("Sun", "Soleil"), v.lever, v.coucher), CREME), (etoile, DOUX)];
        // Sans météo (hors connexion), rien n'est affirmé sur le ciel.
        if nuages >= 0.05 {
            let p = nuages * 100.0;
            lignes.push((if anglais() { format!("Clouds: {p:.0}% of the sky") } else { format!("Nuages : {p:.0} % du ciel") }, DOUX));
        } else if meteo::actuel().is_some() {
            lignes.push((tr("Clear sky", "Ciel dégagé").into(), DOUX));
        }

        const PAS: f32 = 34.0;
        const TETE: f32 = 72.0; // marges et titre d'une carte
        const ECART: f32 = 14.0;
        let station = options & STATION != 0;
        // Un panneau étroit : la ligne passe à la suivante au lieu d'être coupée.
        let hauteur = |s: &str, l: f32| (commun::mesure(s, SANS, 400, TEXTE, l, true).1 / PAS).round().max(1.0) * PAS;
        let h1 = TETE + lignes.iter().map(|(s, _)| hauteur(s, l)).sum::<f32>();
        let lune = &v.lune;
        let ou = if lune.position.hauteur > 0.0 {
            let (d, h) = (direction(lune.position.azimut), lune.position.hauteur);
            if anglais() { format!("In the {d}, {h:.0}° up") } else { format!("Au {d}, à {h:.0}°") }
        } else {
            tr("Below the horizon", "Sous l'horizon").into()
        };
        let part = eclairee(lune.eclairee);
        let (h_part, h_ou) = (hauteur(&part, l - 72.0), hauteur(&ou, l - 72.0));
        let h2 = TETE + h_part + h_ou;

        // La station : son passage, sinon une phrase.
        let (p, connue) = PASSAGE.lock().map(|p| *p).unwrap_or((None, false));
        let t = maintenant();
        let dec = decalage(t);
        let passage: Vec<String> = match p {
            Some(p) => {
                let quand = if p.debut <= t {
                    tr("Right now", "En ce moment").to_string()
                } else {
                    let mut j = quand(p.debut, t, dec).to_string();
                    if let Some(i) = j.get_mut(..1) {
                        i.make_ascii_uppercase();
                    }
                    format!("{j} {} {}", tr("at", "à"), heure(p.debut, dec))
                };
                let minutes = ((p.fin - p.debut) / 60.0).round().max(1.0);
                let (de, vers, h) = (direction(p.depart), direction(p.arrivee), p.hauteur);
                let trajet = if anglais() { format!("From {de} to {vers}") } else { format!("Du {de} vers le {vers}") };
                let visible = if anglais() { format!("{minutes:.0} min, up to {h:.0}° high") } else { format!("{minutes:.0} min, jusqu'à {h:.0}°") };
                vec![quand, trajet, visible]
            }
            None if connue => vec![tr("No visible pass in the next 5 days", "Aucun passage visible en 5 jours").into()],
            None => vec![tr("Waiting for orbital data…", "Données orbitales en attente…").into()],
        };
        let h4 = if station { TETE + passage.iter().map(|s| hauteur(s, l)).sum::<f32>() + ECART } else { 0.0 };
        // Les planètes qui ne tiendraient pas sont omises.
        let mut reste = bas - haut - h1 - h2 - h4 - 2.0 * ECART - TETE;
        let planetes: Vec<&String> = v.planetes_liste.iter().take_while(|s| {
            reste -= hauteur(s, l);
            reste >= 0.0
        }).collect();
        let aucune = tr("None above the horizon", "Aucune au-dessus de l'horizon");
        let h3 = TETE + if planetes.is_empty() { hauteur(aucune, l) } else { planetes.iter().map(|s| hauteur(s, l)).sum::<f32>() };
        // La station passe après le reste : sans place, elle n'est pas montrée.
        let station = station && h1 + h2 + h3 + h4 + 2.0 * ECART <= bas - haut;
        let h4 = if station { h4 } else { 0.0 };
        let mut y = haut + ((bas - haut - h1 - h2 - h3 - h4 - 2.0 * ECART) * 0.5).max(0.0);

        let ligne = |s: &str, x: f32, y: f32, l: f32, c: u32| {
            self.solide.SetColor(&col(0x000000, 0.75));
            texte(&self.rt, &self.solide, s, SANS, 400, TEXTE, x + 2.0, y + 2.0, l, Aligne::Gauche, true);
            self.solide.SetColor(&col(c, 1.0));
            texte(&self.rt, &self.solide, s, SANS, 400, TEXTE, x, y, l, Aligne::Gauche, true);
        };
        let tete = |s: &str, y: f32, c: u32| {
            let taille = commun::ajuste(s, SERIF, 700, TITRE, l);
            self.t(s, SERIF, 700, taille, x, y + 14.0, l, c, Aligne::Gauche);
        };

        self.carte([g, y, d, y + h1]);
        tete(&titre, y, OR);
        let mut yl = y + 58.0;
        for (s, c) in &lignes {
            ligne(s, x, yl, l, *c);
            yl += hauteur(s, l);
        }
        y += h1 + ECART;

        self.carte([g, y, d, y + h2]);
        tete(phase(lune), y, CREME);
        self.lune(x + 28.0, y + 55.0 + PAS, 28.0, lune.eclairee, lune.croissante);
        ligne(&part, x + 72.0, y + 58.0, l - 72.0, CREME);
        ligne(&ou, x + 72.0, y + 58.0 + h_part, l - 72.0, DOUX);
        y += h2 + ECART;

        self.carte([g, y, d, y + h3]);
        tete(&v.planetes_titre, y, OR);
        if planetes.is_empty() {
            ligne(aucune, x, y + 58.0, l, CREME);
        }
        let mut yl = y + 58.0;
        for s in planetes {
            ligne(s, x, yl, l, CREME);
            yl += hauteur(s, l);
        }
        y += h3 + ECART;

        if !station {
            return;
        }
        self.carte([g, y, d, y + h4 - ECART]);
        tete(tr("Space station", "Station spatiale"), y, OR);
        let mut yl = y + 58.0;
        for s in &passage {
            ligne(s, x, yl, l, CREME);
            yl += hauteur(s, l);
        }
    }

    /// Sans ville : la Lune du jour (sa phase ne dépend pas du lieu) et une invitation, dans la voûte et le panneau.
    unsafe fn sans_ville(&self, base: Matrix3x2) {
        let lune = astro::lune(maintenant(), Lieu { latitude: 0.0, longitude: 0.0 });
        let cales = self.fond.as_ref().and_then(|_| commun::courant().ciel);
        let (x, y) = cales.map_or((CX, CY), |((x, y, _), _)| (x * 2576.0, y * 1449.0));
        self.rt.SetTransform(&base);
        if let Some(((_, _, r), _)) = cales {
            crate::controle::cadre_rond(&self.rt, x, y, r * 2576.0);
        }
        self.lune(x, y - 90.0, 210.0, lune.eclairee, lune.croissante);
        self.t(phase(&lune), SERIF, 700, 44.0, x, y + 160.0, 800.0, CREME, Aligne::Centre);
        self.t(&eclairee(lune.eclairee), SANS, 400, 30.0, x, y + 222.0, 800.0, DOUX, Aligne::Centre);
        let p = cales.map_or([0.69, 0.26, 0.9, 0.84], |c| c.1);
        let (g, h, d, b) = (p[0] * 2576.0, p[1] * 1449.0, p[2] * 2576.0, p[3] * 1449.0);
        let (cx, l, milieu) = ((g + d) * 0.5, d - g - 40.0, (h + b) * 0.5);
        crate::controle::cadre(&self.rt, [g, h, d, b]);
        self.carte([g + 12.0, h + 12.0, d - 12.0, b - 12.0]);
        self.t(tr("Sky", "Ciel"), SERIF, 700, 56.0, cx, milieu - 130.0, l, OR, Aligne::Centre);
        self.t(tr("Choose your city", "Choisissez votre ville"), SANS, 400, 34.0, cx, milieu - 20.0, l, CREME, Aligne::Centre);
        self.t(tr("to see the sky", "pour voir le ciel"), SANS, 400, 34.0, cx, milieu + 30.0, l, CREME, Aligne::Centre);
    }

    /// La page sans effets, luminosité ni fondu.
    unsafe fn page(&self, options: u8, nuages: f32) {
        let s = self.rt.GetSize();
        self.rt.SetTransform(&Matrix3x2::identity());
        self.rt.Clear(Some(&col(0x0b1020, 1.0)));
        if let Some(f) = &self.fond {
            commun::decor_cadre(&self.rt, f);
        }
        crate::effets::fond(&self.rt, &self.solide, s.width, s.height, 2.0);
        let (k, dx, dy) = commun::cadrage(s.width, s.height);
        let base = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: dx, M32: dy };
        self.rt.SetTransform(&base);
        let cales = self.fond.as_ref().and_then(|_| commun::courant().ciel);
        match &self.vue {
            Some(v) => {
                let mut echelle = 1.0;
                if let Some(((x, y, r), _)) = cales {
                    let m = commun::caler([CX - R, CY - R, CX + R, CY + R], commun::autour(x, y, r), false);
                    echelle = m.M11;
                    self.rt.SetTransform(&(m * base));
                }
                crate::controle::cadre_rond(&self.rt, CX, CY, R);
                self.voute(v, options, nuages, echelle);
                self.rt.SetTransform(&base);
                let cadre = cales.map_or(PANNEAU, |(_, c)| [c[0] * 2576.0, c[1] * 1449.0, c[2] * 2576.0, c[3] * 1449.0]);
                if cales.is_some() {
                    crate::controle::cadre(&self.rt, cadre);
                }
                self.panneau(v, options, nuages, cadre);
            }
            None => self.sans_ville(base),
        }
    }

    /// La page en image, refaite si ce qu'elle montre a changé ou à son rythme ordinaire.
    unsafe fn composer(&mut self, montre: &Montre) -> Option<ID2D1Bitmap> {
        if let Some(i) = self.garde.image(montre) {
            return Some(i);
        }
        let c = self.garde.cible(&self.rt)?;
        let ecran = std::mem::replace(&mut self.rt, (*c).clone());
        self.rt.BeginDraw();
        self.page(montre.0, montre.1);
        let fini = self.rt.EndDraw(None, None);
        self.rt = ecran;
        fini.ok()?;
        let image = c.GetBitmap().ok();
        self.garde.garder(c, *montre);
        image
    }

    /// Une image. Retourne vrai si la surface est à recréer.
    pub unsafe fn dessiner(&mut self, options: u8, luminosite: f32) -> bool {
        let t = maintenant();
        let l = lieu();
        if let Some(l) = l {
            if self.vue.as_ref().is_none_or(|v| v.minute != (t / 60.0) as u64 || v.version != crate::lieu::version() || v.anglais != anglais()) {
                self.vue = Some(calculer(t, l));
            }
        } else {
            self.vue = None;
        }
        // Les nuages de l'essai en cours, sinon ceux de la météo lue.
        let essai = crate::effets::courants();
        let nuages = essai.nuages.max(essai.brume).max(essai.pluie).max(essai.neige);
        let nuages = if nuages > 0.0 { nuages } else { meteo::actuel().map(|t| t.nuages).unwrap_or(0.0) };

        let s = self.rt.GetSize();
        let montre = (options, nuages, meteo::actuel().is_some(), (t / 60.0) as u64, crate::lieu::version(), anglais(), commun::marges(), crate::effets::cle());
        let image = if crate::effets::animes() {
            self.composer(&montre)
        } else {
            self.garde = commun::Garde::VIDE;
            None
        };
        self.rt.BeginDraw();
        match &image {
            Some(i) => {
                self.rt.SetTransform(&Matrix3x2::identity());
                self.rt.DrawBitmap(i, None, 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None);
            }
            None => self.page(options, nuages),
        }
        self.rt.SetTransform(&Matrix3x2::identity());
        crate::effets::dessiner(&self.rt, &self.solide, s.width, s.height);
        if luminosite < 0.999 {
            self.rt.FillRectangle(&rect(0.0, 0.0, s.width, s.height), self.couleur(0x000000, 1.0 - luminosite));
        }
        crate::fondu::poser(&self.rt);
        match self.rt.EndDraw(None, None) {
            Ok(()) => false,
            Err(e) => {
                crate::dbg(&format!("dessin : {e}"));
                e.code() == HRESULT(0x8899000Cu32 as i32)
            }
        }
    }
}

/// Pour `--apercu` : éléments de la station « reçus », aucun passage annoncé.
pub fn donnees_fictives() {
    if let Ok(mut p) = PASSAGE.lock() {
        *p = (None, true);
    }
}

#[cfg(test)]
mod tests_noms {
    #[test]
    fn chaque_astre_a_son_nom_anglais() {
        let noms = crate::etoiles::CONSTELLATIONS.iter().map(|c| c.0).chain(crate::astro::PLANETES.iter().map(|p| p.0));
        for n in noms {
            assert!(super::EN.iter().any(|e| e.0 == n), "{n}");
        }
    }

    /// Les tailles écrites en dur sur Ciel, Performances et Horloge (famille, graisse, taille).
    #[test]
    fn aucune_taille_de_texte_sous_le_minimum() {
        for source in [include_str!("ciel.rs"), include_str!("perfs.rs"), include_str!("horloge.rs")] {
            for famille in ["SANS, ", "SERIF, "] {
                for suite in source.split(famille).skip(1) {
                    let mut champs = suite.split([',', ')']).map(str::trim);
                    if let (Some(Ok(_)), Some(Ok(t))) = (champs.next().map(str::parse::<u32>), champs.next().map(str::parse::<f32>)) {
                        assert!(t >= super::MINI, "{famille}{t}");
                    }
                }
            }
        }
    }
}
