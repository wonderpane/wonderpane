// Page Horloge : heure, date, météo du jour, lever et coucher du soleil, prochains rendez-vous (lien iCal
// facultatif). Lisible à trois mètres. Sans ville, météo et soleil sont absents. Décor : `horloge` du thème
// s'il existe (contenu centré), sinon celui du Ciel : l'heure dans sa voûte, le reste dans son panneau
// (voir docs\Images à créer.md).
use windows::core::Result;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows_numerics::Matrix3x2;

use crate::agenda;
use crate::commun::{self, col, rect, rond, texte, Aligne, SANS, SERIF};
use crate::langue::tr;

const CREME: u32 = 0xf4ecd8;
const DOUX: u32 = 0xcdbb94;
const OR: u32 = 0xecd7a4;

#[link(name = "kernel32")]
extern "system" {
    fn GetTimeFormatEx(langue: *const u16, options: u32, heure: *const crate::SysTime, format: *const u16, sortie: *mut u16, taille: i32) -> i32;
}

/// L'heure comme Windows l'écrit pour l'utilisateur (12 ou 24 h), sans les secondes.
pub(crate) fn heure(t: &crate::SysTime) -> String {
    let mut b = [0u16; 32];
    let langue = if crate::unites::AMERICAIN.load(std::sync::atomic::Ordering::Relaxed) { windows::core::w!("en-US").as_ptr() } else { std::ptr::null() };
    let n = unsafe { GetTimeFormatEx(langue, 2, t, std::ptr::null(), b.as_mut_ptr(), b.len() as i32) };
    if n > 1 {
        String::from_utf16_lossy(&b[..n as usize - 1])
    } else {
        format!("{:02}:{:02}", t.hour, t.minute)
    }
}

fn jour_semaine(z: i64) -> &'static str {
    let i = agenda::semaine(z) as usize;
    tr(
        ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][i],
        ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"][i],
    )
}

pub(crate) fn date_longue(t: &crate::SysTime) -> String {
    let m = usize::from(t.month.clamp(1, 12)) - 1;
    let jour = jour_semaine(agenda::jours(t.year.into(), t.month.into(), t.day.into()));
    if crate::langue::anglais() {
        const MOIS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
        if crate::unites::jour_avant_mois() { format!("{jour}, {} {}", t.day, MOIS[m]) } else { format!("{jour}, {} {}", MOIS[m], t.day) }
    } else {
        const MOIS: [&str; 12] = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];
        let q = if t.day == 1 { "er" } else { "" };
        format!("{jour} {}{q} {}", t.day, MOIS[m])
    }
}

/// Code météo WMO en clair.
fn temps(code: u32) -> &'static str {
    match code {
        0 => tr("Clear", "Dégagé"),
        1 => tr("Mostly clear", "Plutôt dégagé"),
        2 => tr("Partly cloudy", "Nuages épars"),
        3 => tr("Overcast", "Couvert"),
        45 | 48 => tr("Fog", "Brouillard"),
        51..=57 => tr("Drizzle", "Bruine"),
        61..=65 => tr("Rain", "Pluie"),
        66 | 67 => tr("Freezing rain", "Pluie verglaçante"),
        71..=77 => tr("Snow", "Neige"),
        80..=82 => tr("Showers", "Averses"),
        85 | 86 => tr("Snow showers", "Averses de neige"),
        95..=99 => tr("Thunderstorm", "Orage"),
        _ => "",
    }
}

fn quand(r: &agenda::RendezVous, aujourdhui: i64) -> String {
    let z = r.quand.jour;
    let jour = match z - aujourdhui {
        ..=0 => tr("Today", "Aujourd'hui").to_string(),
        1 => tr("Tomorrow", "Demain").to_string(),
        2..=6 => {
            let mut s = jour_semaine(z).to_string();
            s[..1].make_ascii_uppercase();
            s
        }
        _ => format!("{} {}", &jour_semaine(z)[..3], agenda::date(z).2),
    };
    match r.quand.minute {
        Some(m) if z >= aujourdhui => format!("{jour} {}", heure(&crate::SysTime { hour: m / 60, minute: m % 60, year: 2000, month: 1, day: 1, ..Default::default() })),
        _ => jour,
    }
}

/// La météo n'est plus relue (hors connexion) : l'heure de la dernière valeur.
fn relevee() -> Option<String> {
    let age = crate::meteo::age_du_jour().filter(|a| a.as_secs() > 1800)?.as_secs() / 60;
    let t = crate::heure_locale();
    let m = (u64::from(t.hour) * 60 + u64::from(t.minute) + 1440 - age % 1440) % 1440;
    let h = heure(&crate::SysTime { hour: (m / 60) as u16, minute: (m % 60) as u16, ..t });
    Some(format!("{} {h}", tr("As of", "Relevé à")))
}

/// Ce que la page montre, lu une fois par image.
#[derive(Clone, PartialEq)]
struct Contenu {
    lieu: String,
    meteo: Option<crate::meteo::Jour>,
    soleil: Option<(String, String)>,
    rv: Vec<agenda::RendezVous>,
    t: crate::SysTime,
}

impl Contenu {
    fn seul(&self) -> bool {
        self.meteo.is_none() && self.soleil.is_none() && self.rv.is_empty()
    }
}

/// Contenu, anglais, noms masqués, °F, place de la barre des tâches, nuages.
type Montre = (Contenu, bool, bool, bool, [f32; 4], crate::effets::Fond);

pub struct Cible {
    rt: ID2D1RenderTarget,
    fond: Option<ID2D1Bitmap>,
    /// Le décor est celui du Ciel, avec sa voûte et son panneau.
    cales: crate::themes::Zone,
    solide: ID2D1SolidColorBrush,
    /// Lever et coucher, recalculés à la minute : (minute, version du lieu, texte).
    soleil: (u64, u32, Option<(String, String)>),
    garde: commun::Garde<Montre>,
}

impl Cible {
    pub unsafe fn creer(factory: &ID2D1Factory, hwnd: HWND, w: u32, h: u32) -> Result<Cible> {
        let rt = commun::cible_rendu(factory, hwnd, w, h)?;
        let solide = rt.CreateSolidColorBrush(&col(0xffffff, 1.0), None)?;
        let propre = commun::image_theme(&rt, "horloge");
        let cales = if propre.is_none() { commun::courant().ciel } else { None };
        let fond = propre.or_else(|| commun::image_theme(&rt, "ciel"));
        let cales = cales.filter(|_| fond.is_some());
        Ok(Cible { rt, fond, cales, solide, soleil: (u64::MAX, 0, None), garde: commun::Garde::VIDE })
    }

    unsafe fn ligne(&self, s: &str, fam: usize, gras: i32, taille: f32, x: f32, y: f32, larg: f32, c: u32) {
        let ombre = (taille * 0.02).max(1.5);
        self.solide.SetColor(&col(0x000000, 0.7));
        texte(&self.rt, &self.solide, s, fam, gras, taille, x + ombre, y + ombre, larg, Aligne::Centre, false);
        self.solide.SetColor(&col(c, 1.0));
        texte(&self.rt, &self.solide, s, fam, gras, taille, x, y, larg, Aligne::Centre, false);
    }

    unsafe fn carte(&self, l: f32, t: f32, r: f32, b: f32, rayon: f32, a: f32) {
        self.solide.SetColor(&col(0x05070d, a));
        self.rt.FillRoundedRectangle(&rond(l, t, r, b, rayon), &self.solide);
    }

    /// Décor du Ciel, en unités de la planche : l'heure dans la voûte, le reste dans le panneau.
    unsafe fn sur_planche(&self, c: &Contenu, (x, y, r): (f32, f32, f32), p: [f32; 4]) {
        let (x, y, r) = (x * 2576.0, y * 1449.0, r * 2576.0);
        crate::controle::cadre_rond(&self.rt, x, y, r);
        let h = heure(&c.t);
        // « 11:59 PM » est plus long que « 23:59 ».
        let serre = (5.0 / h.chars().count().max(5) as f32).min(1.0);
        if c.seul() {
            let taille = r * 0.72 * serre;
            self.ligne(&h, SERIF, 400, taille, x, y - taille * 0.68, r * 2.0, CREME);
        } else {
            let taille = r * 0.66 * serre;
            self.ligne(&h, SERIF, 400, taille, x, y - taille * 0.85, r * 2.0, CREME);
            self.ligne(&date_longue(&c.t), SANS, 400, 68.0, x, y + r * 0.30, r * 1.8, OR);
        }

        let (g, haut, d, bas) = (p[0] * 2576.0, p[1] * 1449.0, p[2] * 2576.0, p[3] * 1449.0);
        let (cx, l, milieu) = ((g + d) * 0.5, d - g - 40.0, (haut + bas) * 0.5);
        crate::controle::cadre(&self.rt, [g, haut, d, bas]);
        self.carte(g, haut, d, bas, 18.0, 0.78);
        if c.seul() {
            // Sans météo ni agenda, la date prend le panneau : aucun cadre vide.
            let date = date_longue(&c.t);
            let (jour, reste) = date.split_once([',', ' ']).unwrap_or((&date, ""));
            let mut jour = jour.to_string();
            if let Some(i) = jour.get_mut(..1) {
                i.make_ascii_uppercase();
            }
            // « Wednesday » ne tient pas à 72 dans le panneau étroit de l'astrolabe.
            let taille = (l * 1.55 / jour.chars().count().max(1) as f32).min(72.0);
            self.ligne(&jour, SERIF, 600, taille, cx, milieu - 190.0, l, OR);
            self.ligne(reste.trim(), SANS, 400, 56.0, cx, milieu - 80.0, l, CREME);
            if c.lieu.is_empty() {
                self.ligne(tr("Choose your city", "Choisissez votre ville"), SANS, 400, 34.0, cx, milieu + 80.0, l, DOUX);
                self.ligne(tr("to see the weather", "pour voir la météo"), SANS, 400, 34.0, cx, milieu + 126.0, l, DOUX);
            }
            return;
        }
        let vieux = c.meteo.and_then(|_| relevee());
        let meteo_h = match (c.meteo, &vieux) {
            (Some(_), Some(_)) => 320.0,
            (Some(_), None) => 280.0,
            _ => 0.0,
        };
        let soleil_h = if c.soleil.is_some() { 110.0 } else { 0.0 };
        let rv_h = 96.0 * c.rv.len() as f32;
        let sans_meteo = if c.meteo.is_none() && !c.lieu.is_empty() { 60.0 } else { 0.0 };
        let mut yy = milieu - (sans_meteo + meteo_h + soleil_h + rv_h) * 0.5;
        if sans_meteo > 0.0 {
            self.ligne(&c.lieu, SERIF, 600, 40.0, cx, yy, l, OR);
            yy += sans_meteo;
        }
        if let Some(m) = c.meteo {
            self.ligne(&crate::unites::degres(m.temperature), SANS, 600, 100.0, cx, yy - 12.0, l, CREME);
            self.ligne(temps(m.code), SANS, 400, 40.0, cx, yy + 118.0, l, CREME);
            self.ligne(&c.lieu, SERIF, 600, 38.0, cx, yy + 170.0, l, OR);
            let bornes = format!("{} {}  ·  {} {}", tr("Low", "Min."), crate::unites::degres(m.min), tr("High", "Max."), crate::unites::degres(m.max));
            self.ligne(&bornes, SANS, 400, 34.0, cx, yy + 220.0, l, DOUX);
            if let Some(v) = &vieux {
                self.ligne(v, SANS, 400, 30.0, cx, yy + 264.0, l, DOUX);
            }
            yy += meteo_h;
        }
        if let Some((lever, coucher)) = &c.soleil {
            self.ligne(&format!("{} {lever}", tr("Sunrise", "Lever")), SANS, 400, 34.0, cx, yy + 8.0, l, DOUX);
            self.ligne(&format!("{} {coucher}", tr("Sunset", "Coucher")), SANS, 400, 34.0, cx, yy + 54.0, l, DOUX);
            yy += soleil_h;
        }
        let aujourdhui = agenda::maintenant().jour;
        // Ctrl+Alt+M masque aussi les titres.
        let masque = commun::MASQUE.load(std::sync::atomic::Ordering::Relaxed);
        for rv in &c.rv {
            let titre = if masque { "•••" } else { rv.titre.as_str() };
            self.ligne(&quand(rv, aujourdhui), SANS, 400, 32.0, cx, yy + 4.0, l, OR);
            self.ligne(titre, SANS, 600, 34.0, cx, yy + 44.0, l, CREME);
            yy += 96.0;
        }
    }

    /// Décor `horloge` du thème, ou aucun décor : tout au centre de l'écran, sur un voile.
    unsafe fn au_centre(&self, c: &Contenu, largeur: f32, hauteur: f32) {
        // Planche : 1700 unités de large au moins, 1449 de haut.
        // La barre des tâches ne cache rien.
        let [mg, mh, md, mb] = commun::marges();
        let (large, haute) = (largeur - mg - md, hauteur - mh - mb);
        let k = (large / 1700.0).min(haute / 1449.0);
        let (cx, l) = (mg + large * 0.5, 1500.0 * k);
        let meteo_h = if c.meteo.is_some() { 190.0 } else { 0.0 };
        let soleil_h = if c.soleil.is_some() { 80.0 } else { 0.0 };
        let rv_h = if c.rv.is_empty() { 0.0 } else { 40.0 + 84.0 * c.rv.len() as f32 };
        let total = 560.0 + meteo_h + soleil_h + rv_h;
        let haut = mh + (haute - total * k) * 0.5;
        crate::controle::cadre(&self.rt, [cx - l * 0.5, haut - 20.0 * k, cx + l * 0.5, haut + (total + 30.0) * k]);
        self.carte(cx - l * 0.5, haut - 20.0 * k, cx + l * 0.5, haut + (total + 30.0) * k, 48.0 * k, 0.68);

        self.ligne(&heure(&c.t), SERIF, 400, 340.0 * k, cx, haut, l, CREME);
        self.ligne(&date_longue(&c.t), SANS, 400, 96.0 * k, cx, haut + 410.0 * k, l, OR);
        let mut y = haut + 570.0 * k;
        if let Some(m) = c.meteo {
            let actuel = format!("{}  {}", crate::unites::degres(m.temperature), temps(m.code));
            self.ligne(&actuel, SANS, 600, 84.0 * k, cx, y, l, CREME);
            let mut bornes = format!("{}  ·  {} {}  ·  {} {}", c.lieu, tr("Low", "Min."), crate::unites::degres(m.min), tr("High", "Max."), crate::unites::degres(m.max));
            if let Some(v) = relevee() {
                bornes = format!("{bornes}  ·  {v}");
            }
            self.ligne(&bornes, SANS, 400, 50.0 * k, cx, y + 112.0 * k, l, DOUX);
            y += meteo_h * k;
        }
        if let Some((lever, coucher)) = &c.soleil {
            let s = format!("{} {lever}  ·  {} {coucher}", tr("Sunrise", "Lever"), tr("Sunset", "Coucher"));
            self.ligne(&s, SANS, 400, 50.0 * k, cx, y, l, DOUX);
            y += soleil_h * k;
        }
        if !c.rv.is_empty() {
            self.solide.SetColor(&col(OR, 0.4));
            self.rt.FillRectangle(&rect(cx - 300.0 * k, y + 8.0 * k, cx + 300.0 * k, y + 10.0 * k), &self.solide);
            y += 40.0 * k;
            let aujourdhui = agenda::maintenant().jour;
            let masque = commun::MASQUE.load(std::sync::atomic::Ordering::Relaxed);
            for r in &c.rv {
                let titre = if masque { "•••" } else { r.titre.as_str() };
                self.ligne(&format!("{}  ·  {titre}", quand(r, aujourdhui)), SANS, 400, 56.0 * k, cx, y, l - 60.0 * k, CREME);
                y += 84.0 * k;
            }
        }
    }

    /// La page sans effets, luminosité ni fondu.
    unsafe fn page(&self, c: &Contenu) {
        let s = self.rt.GetSize();
        self.rt.SetTransform(&Matrix3x2::identity());
        self.rt.Clear(Some(&col(0x05070d, 1.0) as *const D2D1_COLOR_F));
        if let Some(f) = &self.fond {
            commun::decor_cadre(&self.rt, f);
        }
        crate::effets::fond(&self.rt, &self.solide, s.width, s.height, 2.0);
        match self.cales {
            Some((voute, panneau)) => {
                let (k, dx, dy) = commun::cadrage(s.width, s.height);
                self.rt.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: dx, M32: dy });
                self.sur_planche(c, voute, panneau);
            }
            None => self.au_centre(c, s.width, s.height),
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
        self.page(&montre.0);
        let fini = self.rt.EndDraw(None, None);
        self.rt = ecran;
        fini.ok()?;
        let image = c.GetBitmap().ok();
        self.garde.garder(c, montre.clone());
        image
    }

    /// Renvoie vrai si la cible est perdue et doit être recréée.
    pub unsafe fn dessiner(&mut self, luminosite: f32) -> bool {
        let lieu = crate::lieu::actuel();
        let minute = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() / 60).unwrap_or(0);
        if (self.soleil.0, self.soleil.1) != (minute, crate::lieu::version()) {
            self.soleil = (minute, crate::lieu::version(), crate::ciel::lever_coucher());
        }
        let c = Contenu {
            meteo: lieu.connu().then(crate::meteo::du_jour).flatten(),
            soleil: self.soleil.2.clone(),
            rv: if lieu.agenda.is_empty() { Vec::new() } else { agenda::prochains() },
            // La page ne montre pas les secondes.
            t: crate::SysTime { second: 0, milliseconds: 0, ..crate::heure_locale() },
            lieu: lieu.lieu,
        };

        let s = self.rt.GetSize();
        let masque = commun::MASQUE.load(std::sync::atomic::Ordering::Relaxed);
        let montre = (c, crate::langue::anglais(), masque, crate::unites::fahrenheit(), commun::marges(), crate::effets::cle());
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
            None => self.page(&montre.0),
        }
        self.rt.SetTransform(&Matrix3x2::identity());
        crate::effets::dessiner(&self.rt, &self.solide, s.width, s.height);
        if luminosite < 0.999 {
            self.solide.SetColor(&col(0x000000, 1.0 - luminosite));
            self.rt.FillRectangle(&rect(0.0, 0.0, s.width, s.height), &self.solide);
        }
        crate::fondu::poser(&self.rt);
        self.rt.EndDraw(None, None).is_err()
    }
}
