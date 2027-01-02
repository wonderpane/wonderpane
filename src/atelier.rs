// Page « Atelier » : un établi où chaque projet en cours est une machine, plus ou moins assemblée selon les
// cases cochées de sa section « Reste à faire ». Coffre en lecture seule, et seulement les dossiers choisis
// dans les réglages. Mêmes règles de lecture que le tableau de bord (a_faire.py). Planche de 2576 x 1449.
use crate::langue::tr;
use std::f32::consts::PI;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows::core::{Result, HRESULT};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_UNKNOWN;
use windows_numerics::Matrix3x2;

use crate::commun::{self, col, ellipse, pt, rect, rond, texte, Aligne, SANS, SERIF};

/// Cases de la fenêtre de réglages (bits de `Ecran::atelier`).
pub const TACHES: u8 = 1;
pub const DORMANTS: u8 = 2;

/// Sans mise à jour depuis plus longtemps que cela, un projet dort.
const DORMANT_JOURS: i64 = 30;
/// Emplacements de l'établi.
const PLACES: usize = 8;

#[derive(Clone, PartialEq)]
struct Projet {
    nom: String,
    maj: i64, // en jours depuis 1970 (0 = inconnue)
    faites: usize,
    total: usize,
    prochaines: Vec<String>, // sans les tâches reportées
}

// ---------------------------------------------------------------- lecture

/// « AAAA-MM-JJ » en jours depuis 1970.
fn jours(date: &str) -> Option<i64> {
    let mut p = date.trim().get(..10)?.split('-');
    let (a, m, j): (i64, i64, i64) = (p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?.parse().ok()?);
    let a = if m <= 2 { a - 1 } else { a };
    let ere = a.div_euclid(400);
    let an = a - ere * 400;
    let jour = (153 * ((m + 9) % 12) + 2) / 5 + j - 1;
    Some(ere * 146_097 + an * 365 + an / 4 - an / 100 + jour - 719_468)
}

/// Une tâche dont le début dit qu'elle attend.
fn reportee(texte: &str) -> bool {
    let t: String = texte.chars().take(200).collect::<String>().to_lowercase();
    let debut = t.trim_start_matches(|c: char| !c.is_alphanumeric());
    debut.strip_prefix("reporter").is_some_and(|r| r.trim_start().starts_with(':'))
        || debut.starts_with("plus tard")
        || t.contains("en attente")
        || t.contains("mis de côté")
        || t.contains("mise de côté")
        || t.split(|c: char| !c.is_alphanumeric())
            .any(|m| m.strip_prefix("report").is_some_and(|f| matches!(f, "é" | "e" | "ée" | "ee" | "és" | "es" | "ées" | "ees")))
}

/// Retire la mise en forme Markdown d'une ligne.
fn en_clair(s: &str) -> String {
    let mut s = s.replace("**", "").replace('`', "");
    while let Some((a, b)) = s.find("[[").and_then(|a| Some((a, a + s[a..].find("]]")?))) {
        let dedans = &s[a + 2..b];
        let montre = dedans.rsplit('|').next().unwrap_or(dedans).to_string();
        s.replace_range(a..b + 2, &montre);
    }
    while let Some((a, m, b)) = s.find('[').and_then(|a| {
        let m = a + s[a..].find("](")?;
        Some((a, m, m + s[m..].find(')')?))
    }) {
        let montre = s[a + 1..m].to_string();
        s.replace_range(a..=b, &montre);
    }
    s
}

/// Une note : None si elle est finie ou sans case à cocher dans « Reste à faire ».
fn lire_note(nom: &str, contenu: &str) -> Option<Projet> {
    let mut lignes = contenu.trim_start_matches('\u{feff}').lines().peekable();
    let mut p = Projet { nom: nom.to_string(), maj: 0, faites: 0, total: 0, prochaines: Vec::new() };
    if lignes.peek().is_some_and(|l| l.trim() == "---") {
        lignes.next();
        for l in lignes.by_ref() {
            if l.trim() == "---" {
                break;
            }
            match l.split_once(':') {
                Some(("statut", v)) if matches!(v.trim().to_lowercase().as_str(), "terminé" | "abandonné") => return None,
                Some(("maj", v)) => p.maj = jours(v).unwrap_or(0),
                _ => {}
            }
        }
    }
    let (mut niveau, mut code) = (None::<usize>, false); // niveau du titre « Reste à faire » ouvert
    for l in lignes {
        if l.trim_start().starts_with("```") {
            code = !code;
            continue;
        }
        if code {
            continue;
        }
        let n = l.len() - l.trim_start_matches('#').len();
        if (1..=6).contains(&n) && l[n..].starts_with(char::is_whitespace) {
            let titre = l[n..].to_lowercase();
            if niveau.is_none_or(|o| n <= o) {
                niveau = (titre.contains("reste à faire") || titre.contains("reste a faire")).then_some(n);
            }
            continue;
        }
        if niveau.is_none() {
            continue;
        }
        let t = l.trim_start();
        let Some(reste) = ["- [", "* [", "+ ["].iter().find_map(|d| t.strip_prefix(d)) else { continue };
        if let Some(texte) = reste.strip_prefix(" ] ") {
            p.total += 1;
            if !reportee(texte) {
                p.prochaines.push(en_clair(texte.trim()));
            }
        } else if reste.starts_with("x] ") || reste.starts_with("X] ") {
            p.total += 1;
            p.faites += 1;
        }
    }
    (p.total > 0).then_some(p)
}

fn parcourir(dossier: &Path, v: &mut Vec<Projet>) {
    let Ok(entrees) = std::fs::read_dir(dossier) else { return };
    for e in entrees.flatten() {
        let chemin = e.path();
        let nom = e.file_name().to_string_lossy().into_owned();
        if nom.starts_with('.') || nom.contains(".sync-conflict") {
            continue;
        }
        if chemin.is_dir() {
            parcourir(&chemin, v);
        } else if let Some(titre) = nom.strip_suffix(".md") {
            if let Some(p) = std::fs::read_to_string(&chemin).ok().and_then(|t| lire_note(titre, &t)) {
                v.push(p);
            }
        }
    }
}

/// Les projets des dossiers choisis, le plus récemment avancé d'abord.
fn relever() -> Vec<Projet> {
    let perso = crate::perso::obsidian();
    let mut v = Vec::new();
    for d in &perso.dossiers {
        // Un chemin vide ou qui sort du coffre est ignoré : rien d'autre que les dossiers choisis.
        let relatif = Path::new(d);
        if d.trim().is_empty() || !relatif.components().all(|c| matches!(c, std::path::Component::Normal(_))) {
            continue;
        }
        parcourir(&Path::new(&perso.coffre).join(relatif), &mut v);
    }
    v.sort_by(|a, b| b.maj.cmp(&a.maj).then_with(|| a.nom.cmp(&b.nom)));
    v
}

static PROJETS: Mutex<Option<Arc<Vec<Projet>>>> = Mutex::new(None);
static ACTIF: AtomicBool = AtomicBool::new(false);
static FIL: OnceLock<std::thread::Thread> = OnceLock::new();

/// Relit le coffre toutes les 5 minutes tant que la page est à l'écran.
pub fn activer(oui: bool) {
    let p = crate::perso::obsidian();
    let oui = oui && !p.coffre.is_empty() && !p.dossiers.is_empty();
    if ACTIF.swap(oui, Ordering::SeqCst) == oui {
        return;
    }
    if let Some(f) = FIL.get() {
        f.unpark();
    } else if oui {
        let h = crate::commun::fil("atelier", || loop {
            if !ACTIF.load(Ordering::SeqCst) {
                std::thread::park();
                continue;
            }
            let v = Arc::new(relever());
            if let Ok(mut x) = PROJETS.lock() {
                *x = Some(v);
            }
            std::thread::park_timeout(Duration::from_secs(300));
        });
        let _ = FIL.set(h.thread().clone());
    }
}

/// Le coffre ou ses dossiers ont changé : oublier et relire tout de suite.
pub fn relire() {
    if let Ok(mut x) = PROJETS.lock() {
        *x = None;
    }
    if let Some(f) = FIL.get() {
        f.unpark();
    }
}

/// La première lecture est arrivée.
pub fn pret() -> bool {
    PROJETS.lock().is_ok_and(|p| p.is_some())
}

// ---------------------------------------------------------------- dessin

const CREME: u32 = 0xf1e6cc;
const DOUX: u32 = 0xc9b68f;
const OR: u32 = 0xecd7a4;
const LAITON: u32 = 0xb8965c;
const CUIVRE: u32 = 0xa9663f;
const ACIER: u32 = 0x8b95a6;

/// L'établi et le panneau d'un thème sans `[zones]` : gauche, haut, droite, bas sur la planche.
pub const ETABLI: [f32; 4] = [110.0, 70.0, 1720.0, 1350.0];
pub const PANNEAU: [f32; 4] = [1790.0, 70.0, 2466.0, 1350.0];

pub struct Cible {
    rt: ID2D1RenderTarget,
    fond: Option<ID2D1Bitmap>,
    solide: ID2D1SolidColorBrush,
    /// Les données de la première lecture sont dessinées.
    servie: bool,
    /// Pour alterner les pages de projets quand le cadre ne les tient pas tous.
    depart: std::time::Instant,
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
        Ok(Cible { fond: commun::image_theme(&rt, "atelier"), solide: rt.CreateSolidColorBrush(&col(0xffffff, 1.0), None)?, rt, servie: false, depart: std::time::Instant::now() })
    }

    /// Les données sont arrivées depuis la dernière image : redessiner sans attendre.
    pub fn perime(&self) -> bool {
        !self.servie && pret()
    }

    /// Comme si `n` alternances de 12 secondes étaient passées (aperçu et contrôle des pages suivantes).
    pub fn avancer(&mut self, n: u64) {
        self.depart -= std::time::Duration::from_secs(12 * n);
    }

    unsafe fn couleur(&self, c: u32, a: f32) -> &ID2D1SolidColorBrush {
        self.solide.SetColor(&col(c, a));
        &self.solide
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn t(&self, s: &str, fam: usize, gras: i32, taille: f32, x: f32, y: f32, larg: f32, c: u32, al: Aligne) {
        texte(&self.rt, self.couleur(0x000000, 0.7), s, fam, gras, taille, x + 2.0, y + 2.0, larg, al, false);
        texte(&self.rt, self.couleur(c, 1.0), s, fam, gras, taille, x, y, larg, al, false);
    }

    unsafe fn carte(&self, x0: f32, y0: f32, x1: f32, y1: f32) {
        crate::controle::cadre(&self.rt, [x0, y0, x1, y1]);
        self.rt.FillRoundedRectangle(&rond(x0, y0, x1, y1, 18.0), self.couleur(0x070c18, 0.8));
        self.rt.DrawRoundedRectangle(&rond(x0, y0, x1, y1, 18.0), self.couleur(LAITON, 0.7), 2.0, None);
    }

    unsafe fn roue(&self, x: f32, y: f32, r: f32, c: u32, a: f32) {
        self.rt.DrawEllipse(&ellipse(x, y, r, r), self.couleur(c, a), r * 0.2, None);
        for i in 0..10 {
            let t = i as f32 * PI / 5.0;
            let p = |d: f32| pt(x + d * t.cos(), y + d * t.sin());
            self.rt.DrawLine(p(r), p(r * 1.3), self.couleur(c, a), r * 0.24, None);
        }
        self.rt.FillEllipse(&ellipse(x, y, r * 0.24, r * 0.24), self.couleur(c, a));
    }

    /// Une machine de huit pièces dans un cadre de 360 x 280 ; les pièces manquantes restent en esquisse.
    unsafe fn machine(&self, x: f32, y: f32, pieces: usize) {
        for i in 0..8 {
            let posee = i < pieces;
            let a = if posee { 1.0 } else { 0.13 };
            let teinte = |c: u32| if posee { c } else { 0xc9d1e0 };
            let bloc = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32, c: u32| {
                let forme = rond(x + x0, y + y0, x + x1, y + y1, r);
                if posee {
                    self.rt.FillRoundedRectangle(&forme, self.couleur(c, 1.0));
                    self.rt.DrawRoundedRectangle(&forme, self.couleur(0x1a120a, 0.8), 3.0, None);
                } else {
                    self.rt.DrawRoundedRectangle(&forme, self.couleur(teinte(c), a), 2.0, None);
                }
            };
            match i {
                0 => bloc(20.0, 240.0, 340.0, 272.0, 8.0, 0x6b4a2b),          // socle
                1 => bloc(50.0, 130.0, 210.0, 240.0, 16.0, CUIVRE),            // chaudière
                2 => self.roue(x + 268.0, y + 188.0, 40.0, teinte(LAITON), a), // grande roue
                3 => bloc(80.0, 50.0, 118.0, 130.0, 6.0, ACIER),               // cheminée
                4 => self.roue(x + 236.0, y + 112.0, 24.0, teinte(ACIER), a),  // petite roue
                5 => {
                    // tuyau
                    let p = [(150.0, 130.0), (150.0, 82.0), (300.0, 82.0), (300.0, 150.0)];
                    for s in p.windows(2) {
                        self.rt.DrawLine(pt(x + s[0].0, y + s[0].1), pt(x + s[1].0, y + s[1].1), self.couleur(teinte(CUIVRE), a), 14.0, None);
                    }
                }
                6 => {
                    // cadran
                    let (cx, cy) = (x + 130.0, y + 185.0);
                    self.rt.DrawEllipse(&ellipse(cx, cy, 36.0, 36.0), self.couleur(teinte(LAITON), a), 7.0, None);
                    if posee {
                        self.rt.FillEllipse(&ellipse(cx, cy, 32.0, 32.0), self.couleur(CREME, 1.0));
                        self.rt.DrawLine(pt(cx, cy), pt(cx + 18.0, cy - 20.0), self.couleur(0x7a2f22, 1.0), 4.0, None);
                    }
                }
                _ => {
                    // lanterne : la machine est finie
                    let (cx, cy) = (x + 300.0, y + 50.0);
                    if posee {
                        self.rt.FillEllipse(&ellipse(cx, cy, 46.0, 46.0), self.couleur(0xffc24d, 0.18));
                        self.rt.FillEllipse(&ellipse(cx, cy, 22.0, 22.0), self.couleur(0xffd873, 1.0));
                    }
                    self.rt.DrawEllipse(&ellipse(cx, cy, 24.0, 24.0), self.couleur(teinte(LAITON), a), 5.0, None);
                }
            }
        }
    }

    /// Une image. Retourne vrai si la surface est à recréer.
    pub unsafe fn dessiner(&mut self, options: u8, luminosite: f32) -> bool {
        let projets = PROJETS.lock().ok().and_then(|p| p.clone());
        self.servie = projets.is_some();
        let masque = crate::commun::MASQUE.load(Ordering::Relaxed);
        let nom = |i: usize, p: &Projet| if masque { format!("{} {}", tr("Project", "Projet"), i + 1) } else { p.nom.clone() };
        let aujourdhui = (SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) / 86_400) as i64;

        let s = self.rt.GetSize();
        self.rt.BeginDraw();
        self.rt.SetTransform(&Matrix3x2::identity());
        self.rt.Clear(Some(&col(0x0b1020, 1.0)));
        if let Some(f) = &self.fond {
            commun::decor_cadre(&self.rt, f);
        }
        crate::effets::fond(&self.rt, &self.solide, s.width, s.height, 5.0);
        let (k, dx, dy) = commun::cadrage(s.width, s.height);
        let base = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: dx, M32: dy };
        self.rt.SetTransform(&base);
        // Les deux zones du décor, en unités de la planche. Tout y est posé à taille réelle.
        let cales = self.fond.as_ref().and_then(|_| crate::commun::courant().atelier);
        let planche = |c: [f32; 4]| [c[0] * 2576.0, c[1] * 1449.0, c[2] * 2576.0, c[3] * 1449.0];
        let (etabli, cadre) = cales.map_or((ETABLI, PANNEAU), |(e, p)| (planche(e), planche(p)));
        if cales.is_some() {
            crate::controle::cadre(&self.rt, etabli);
            crate::controle::cadre(&self.rt, cadre);
        }

        let v: &[Projet] = projets.as_ref().map_or(&[], |v| v.as_slice());
        let n = v.len().min(PLACES);
        // Autant de cartes par page que le cadre en tient : deux rangées de quatre au plus.
        let (g, haut, d, bas) = (etabli[0] + 12.0, etabli[1] + 12.0, etabli[2] - 12.0, etabli[3] - 12.0);
        let (large, haute) = (d - g, bas - haut - 92.0);
        let colonnes = (((large + 16.0) / 266.0) as usize).clamp(1, 4);
        let rangees = (((haute + 16.0) / 316.0) as usize).clamp(1, 2);
        let pages = n.div_ceil(colonnes * rangees).max(1);
        let page = (self.depart.elapsed().as_secs() / 12) as usize % pages;
        // Réparties également : 6 et 2 deviennent 4 et 4.
        let par_page = n.div_ceil(pages).max(1);
        let debut = page * par_page;
        let ici = n.saturating_sub(debut).min(par_page);

        self.carte(g, haut, d, haut + 76.0);
        self.t(tr("The workshop", "L'atelier"), SERIF, 700, 40.0, g + 20.0, haut + 11.0, 300.0, OR, Aligne::Gauche);
        let (xd, ld) = (d - 20.0, large - 300.0);
        let resume = |s: &str, c: u32| {
            let taille = commun::ajuste(s, SANS, 400, 28.0, ld);
            self.t(s, SANS, 400, taille, xd, haut + 19.0, ld, c, Aligne::Droite);
        };
        match &projets {
            None if crate::perso::obsidian().dossiers.is_empty() => resume(crate::langue::tr("Choose your folders", "Dossiers à choisir"), CREME),
            None => resume(tr("Reading the vault…", "Lecture du coffre…"), DOUX),
            Some(v) if v.is_empty() => resume(crate::langue::tr("No project here", "Aucun projet ici"), CREME),
            Some(v) => {
                let autres = v.len().saturating_sub(PLACES);
                let suite = match () {
                    _ if pages > 1 => format!(" · page {}/{pages}", page + 1),
                    _ if autres > 0 => format!(" (+{autres})"),
                    _ => String::new(),
                };
                let titre = if v.len() == 1 { tr("project", "projet") } else { tr("projects", "projets") };
                resume(&format!("{n} {titre}{suite}"), DOUX);
            }
        }

        if ici > 0 {
            let par_rangee = colonnes.min(ici);
            let lignes = ici.div_ceil(colonnes);
            let lc = ((large - 16.0 * (colonnes - 1) as f32) / colonnes as f32).min(390.0);
            let hc = ((haute - 16.0 * (rangees - 1) as f32) / rangees as f32).min(440.0);
            // Posées sur l'établi : en bas du cadre, chaque rangée centrée.
            let y0 = bas - lignes as f32 * (hc + 16.0) + 16.0;
            for (rang, (i, p)) in v.iter().enumerate().skip(debut).take(ici).enumerate() {
                let ligne = rang / colonnes;
                let dans = if ligne + 1 == lignes { ici - ligne * colonnes } else { par_rangee };
                let x = (g + d - dans as f32 * (lc + 16.0) + 16.0) * 0.5 + (rang % colonnes) as f32 * (lc + 16.0);
                let y = y0 + ligne as f32 * (hc + 16.0);
                let cx = x + lc * 0.5;
                self.carte(x, y, x + lc, y + hc);
                // Huit pièces : le socle est toujours là, la lanterne seulement quand tout est coché.
                let pieces = if p.faites == p.total { 8 } else { 1 + p.faites * 6 / p.total.max(1) };
                let k = ((lc - 24.0) / 360.0).min((hc - 180.0) / 280.0);
                let pose = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: cx - 180.0 * k, M32: y + 12.0 + (hc - 180.0 - 280.0 * k) * 0.5 };
                self.rt.SetTransform(&(pose * base));
                self.machine(0.0, 0.0, pieces);
                self.rt.SetTransform(&base);
                let plaque = rond(x + 12.0, y + hc - 156.0, x + lc - 12.0, y + hc - 96.0, 8.0);
                self.rt.FillRoundedRectangle(&plaque, self.couleur(0x5a4323, 0.95));
                self.rt.DrawRoundedRectangle(&plaque, self.couleur(LAITON, 1.0), 2.0, None);
                crate::controle::cadre(&self.rt, [x + 12.0, y + hc - 156.0, x + lc - 12.0, y + hc - 96.0]);
                self.t(&nom(i, p), SERIF, 700, 27.0, cx, y + hc - 144.0, lc - 48.0, CREME, Aligne::Centre);
                self.t(&format!("{} / {} {}", p.faites, p.total, tr("tasks", "cases")), SANS, 700, 30.0, cx, y + hc - 92.0, lc - 28.0, OR, Aligne::Centre);
                let age = aujourdhui - p.maj;
                let quand = match p.maj {
                    0 => tr("unknown date", "date inconnue").to_string(),
                    _ if age <= 0 => tr("updated today", "avancé aujourd'hui").to_string(),
                    _ if age == 1 => tr("updated yesterday", "avancé hier").to_string(),
                    _ => if crate::langue::anglais() { format!("{age} days ago") } else { format!("il y a {age} jours") },
                };
                let taille = commun::ajuste(&quand, SANS, 400, 26.0, lc - 28.0);
                self.t(&quand, SANS, 400, taille, cx, y + hc - 50.0, lc - 28.0, if age > DORMANT_JOURS { 0x9aa3b5 } else { DOUX }, Aligne::Centre);
            }
        }

        // La colonne : les prochaines tâches en haut, les projets au repos en bas.
        let (g, haut, d, bas) = (cadre[0] + 12.0, cadre[1] + 12.0, cadre[2] - 12.0, cadre[3] - 12.0);
        let (x, l) = (g + 18.0, d - g - 36.0);
        let (taches, dormants) = (options & TACHES != 0, options & DORMANTS != 0);
        let coupe = if taches && dormants { haut + (bas - haut) * 0.66 } else if taches { bas } else { haut - 16.0 };
        let titre = |s: &str, y: f32| {
            let taille = commun::ajuste(s, SERIF, 700, 34.0, l);
            self.t(s, SERIF, 700, taille, x, y, l, OR, Aligne::Gauche);
        };
        if taches {
            self.carte(g, haut, d, coupe);
            titre(tr("Next tasks", "Prochaines tâches"), haut + 14.0);
            let mut y = haut + 74.0;
            if projets.is_none() && crate::perso::obsidian().dossiers.is_empty() {
                let t = tr("Choose the vault and its project folders in Settings, My data.", "Choisir le coffre et ses dossiers de projets dans Réglages, Mes données.");
                commun::texte_borne(&self.rt, self.couleur(CREME, 1.0), t, SANS, 400, 28.0, x, y, l, coupe - y - 14.0, Aligne::Gauche, true);
            }
            // Une par projet, en commençant par les plus récemment avancés : autant qu'il en tient, trois au plus.
            for (i, p, tache) in v.iter().enumerate().filter_map(|(i, p)| Some((i, p, p.prochaines.first()?))).take(3) {
                let tache = if masque { tr("Task hidden (Ctrl+Alt+M)", "Tâche masquée (Ctrl+Alt+M)") } else { tache.as_str() };
                let voulu = commun::mesure(tache, SANS, 400, 28.0, l, true).1;
                let place = coupe - 14.0 - y - 38.0;
                if place < 40.0 {
                    break;
                }
                let h = voulu.min(place).min(115.0);
                self.t(&nom(i, p), SANS, 700, 28.0, x, y, l, LAITON, Aligne::Gauche);
                commun::texte_borne(&self.rt, self.couleur(CREME, 1.0), tache, SANS, 400, 28.0, x, y + 38.0, l, h, Aligne::Gauche, true);
                y += 38.0 + h + 26.0;
            }
        }
        if dormants {
            let dorment: Vec<(usize, &Projet)> = v.iter().enumerate().filter(|(_, p)| p.maj > 0 && aujourdhui - p.maj > DORMANT_JOURS).collect();
            let y0 = coupe + 16.0;
            self.carte(g, y0, d, bas);
            titre(tr("Idle for 30 days", "Au repos depuis 30 jours"), y0 + 14.0);
            if dorment.is_empty() && !v.is_empty() {
                let t = tr("None: everything moved this month.", "Aucun : tout a bougé ce mois-ci.");
                commun::texte_borne(&self.rt, self.couleur(CREME, 1.0), t, SANS, 400, 28.0, x, y0 + 72.0, l, bas - y0 - 86.0, Aligne::Gauche, true);
            }
            let tient = ((bas - y0 - 84.0) / 44.0).max(0.0) as usize;
            for (rang, &(i, p)) in dorment.iter().rev().take(tient.min(6)).enumerate() {
                let y = y0 + 72.0 + rang as f32 * 44.0;
                self.t(&nom(i, p), SANS, 400, 28.0, x, y, l - 120.0, CREME, Aligne::Gauche);
                self.t(&format!("{} {}", aujourdhui - p.maj, tr("d", "j")), SANS, 400, 28.0, x + l, y, 110.0, DOUX, Aligne::Droite);
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regles_du_tableau_de_bord() {
        let note = "---\nstatut: en cours\nmaj: 2026-01-02\n---\n# Titre\n- [ ] hors section\n## Reste à faire\n- [x] fait\n### Détail\n- [ ] **Poser** le [[Note|joint]] du [site](http://x)\n  - [ ] Reporter : plus tard\n- [ ] envoi reporté\n```\n- [ ] dans du code\n```\n- simple puce\n## Journal\n- [ ] après\n";
        let p = lire_note("N", note).expect("un projet");
        assert_eq!((p.faites, p.total, p.maj), (1, 4, jours("2026-01-02").unwrap()));
        assert_eq!(p.prochaines, vec!["Poser le joint du site".to_string()]);
        assert!(lire_note("N", "---\nstatut: terminé\n---\n## Reste à faire\n- [ ] a\n").is_none());
        assert!(lire_note("N", "## Reste à faire\n- rien\n").is_none());
        assert_eq!(jours("1970-01-01"), Some(0));
        assert_eq!(jours("2000-03-01"), Some(11_017));
        assert!(!reportee("Faire le report des comptes") && reportee("En attente du colis"));
    }

    /// Lit le vrai coffre (lecture seule) et n'affiche que des nombres : `cargo test atelier_reel -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn atelier_reel() {
        let v = relever();
        println!("{} projets, {} cases dont {} cochées", v.len(), v.iter().map(|p| p.total).sum::<usize>(), v.iter().map(|p| p.faites).sum::<usize>());
    }
}

/// Projets d'exemple pour `--apercu`.
pub fn donnees_fictives(nombre: usize) {
    let aujourdhui = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| (d.as_secs() / 86400) as i64);
    let projet = |nom: &str, age: i64, faites, total, t: &[&str]| Projet {
        nom: nom.into(),
        maj: aujourdhui - age,
        faites,
        total,
        prochaines: t.iter().map(|s| s.to_string()).collect(),
    };
    if let Ok(mut p) = PROJETS.lock() {
        let mut v = vec![
            projet(tr("Vegetable garden", "Potager"), 1, 7, 12, &[tr("Sow the radishes", "Semer les radis"), tr("Fix the watering", "Réparer l'arrosage"), tr("Order mulch", "Commander du paillis")]),
            projet(tr("Club website", "Site du club"), 3, 4, 9, &[tr("Publish the results", "Publier les résultats"), tr("Sort the photos", "Trier les photos")]),
            projet(tr("Cargo bike", "Vélo cargo"), 8, 2, 8, &[tr("Replace the brake pads", "Changer les patins")]),
            projet(tr("Family album", "Album de famille"), 45, 1, 6, &[tr("Scan the slides", "Numériser les diapositives")]),
        ];
        // `--nombre` : autant de projets, dont le premier avec une tâche très longue.
        if nombre > 0 {
            v = v.iter().cycle().take(nombre).cloned().collect();
            v[0].prochaines = vec![tr("Call the nursery about the delivery of the fruit trees, then check the soil and prepare the holes before the first frost, note the varieties in the garden notebook and order the stakes and ties for next week", "Appeler la pépinière pour la livraison des arbres fruitiers, puis vérifier la terre et préparer les trous avant les premières gelées, noter les variétés dans le carnet du jardin et commander les tuteurs et les liens pour la semaine prochaine").to_string()];
        }
        *p = Some(Arc::new(v));
    }
}
