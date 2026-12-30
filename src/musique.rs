// Page « Musique » : ce que Windows sait du lecteur en cours (titre, artiste, pochette, avancement), pour
// Spotify comme pour les autres, sans compte ni clé. Un gramophone dont le disque tourne pendant la lecture.
// Un fil à part interroge Windows ; rien n'est lu dans le fil d'affichage. Planche de 2576 x 1449.
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::core::{Result, HRESULT};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Seance, GlobalSystemMediaTransportControlsSessionManager as Gestion,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Statut,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_UNKNOWN;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows_numerics::{Matrix3x2, Vector2};

use crate::commun::{self, col, ellipse, pt, rect, rond, texte, Aligne, SANS, SERIF};
use crate::langue::tr;

/// Cases de la fenêtre de réglages (bits de `Ecran::musique`).
pub const TOURNE: u8 = 1;
pub const AVANCEMENT: u8 = 2;

/// Ce que le fil doit faire.
pub const ARRET: u8 = 0;
/// Seulement savoir si ça joue (pour faire venir la page).
pub const GUET: u8 = 1;
/// Tout lire, la page est à l'écran.
pub const COMPLET: u8 = 2;

/// Une coupure plus courte (changement de morceau) ne fait pas repartir la page.
const REPIT: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Etat {
    titre: String,
    artiste: String,
    lecture: bool,
    derniere_lecture: Option<Instant>,
    position: f64, // en secondes, à l'instant `lu`
    duree: f64,
    lu: Option<Instant>,
    pochette: Arc<Vec<u8>>,
    numero: u32, // change avec la pochette
}

impl Etat {
    fn joue(&self, maintenant: Instant) -> bool {
        self.lecture || self.derniere_lecture.is_some_and(|d| maintenant.saturating_duration_since(d) < REPIT)
    }

    fn position(&self, maintenant: Instant) -> f64 {
        let ecoule = match self.lu {
            Some(lu) if self.lecture => maintenant.saturating_duration_since(lu).as_secs_f64(),
            _ => 0.0,
        };
        (self.position + ecoule).clamp(0.0, self.duree.max(0.0))
    }
}

static MODE: AtomicU8 = AtomicU8::new(ARRET);
static FIL: OnceLock<std::thread::Thread> = OnceLock::new();

fn etat() -> std::sync::MutexGuard<'static, Etat> {
    static E: OnceLock<Mutex<Etat>> = OnceLock::new();
    E.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// De la musique joue (avec un court répit entre deux morceaux).
pub fn joue() -> bool {
    etat().joue(Instant::now())
}

/// La lecture est en cours à cet instant (le disque tourne).
pub fn en_lecture() -> bool {
    etat().lecture
}

pub fn activer(mode: u8) {
    let avant = MODE.swap(mode, Ordering::SeqCst);
    if avant == mode {
        return;
    }
    if mode == ARRET {
        // Sans guet, on ne sait plus rien : ne pas garder un « ça joue » périmé.
        let mut e = etat();
        (e.lecture, e.derniere_lecture) = (false, None);
    }
    if let Some(f) = FIL.get() {
        f.unpark();
    } else if mode != ARRET {
        let _ = FIL.set(std::thread::spawn(boucle).thread().clone());
    }
}

/// La séance qui joue, sinon celle que Windows désigne.
fn seance(g: &Gestion) -> Option<(Seance, bool)> {
    let joue = |s: &Seance| s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|p| p == Statut::Playing);
    let courante = g.GetCurrentSession().ok();
    if let Some(s) = courante.as_ref().filter(|s| joue(s)) {
        return Some((s.clone(), true));
    }
    if let Some(s) = g.GetSessions().ok().and_then(|l| l.into_iter().find(|s| joue(s))) {
        return Some((s, true));
    }
    courante.map(|s| (s, false))
}

/// Position et durée, ramenées à maintenant.
fn avancement(s: &Seance, lecture: bool) -> Result<(f64, f64)> {
    let t = s.GetTimelineProperties()?;
    let sec = |d: i64| d as f64 / 1e7;
    let debut = sec(t.StartTime()?.Duration);
    let duree = sec(t.EndTime()?.Duration) - debut;
    let mut position = sec(t.Position()?.Duration) - debut;
    if lecture {
        // La position date de la dernière annonce du lecteur (heure Windows, depuis 1601).
        let maintenant = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0) + 11_644_473_600.0;
        let age = maintenant - sec(t.LastUpdatedTime()?.UniversalTime);
        if age > 0.0 && age < duree {
            position += age;
        }
    }
    Ok((position, duree.max(0.0)))
}

fn pochette(source: &windows::Storage::Streams::IRandomAccessStreamReference) -> Result<Vec<u8>> {
    let flux = source.OpenReadAsync()?.join()?;
    let taille = flux.Size()?.min(8 << 20) as u32;
    let lecteur = DataReader::CreateDataReader(&flux.GetInputStreamAt(0)?)?;
    let lu = lecteur.LoadAsync(taille)?.join()?;
    let mut octets = vec![0; lu as usize];
    lecteur.ReadBytes(&mut octets)?;
    Ok(octets)
}

fn boucle() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut gestion: Option<Gestion> = None;
    let mut signale = false; // contrôles multimédia absents (Windows N) : un seul mot au journal
    let mut morceau = String::new(); // dont la pochette a été lue
    let mut essais = 0; // la pochette arrive parfois après le titre
    loop {
        let mode = MODE.load(Ordering::SeqCst);
        if mode == ARRET {
            std::thread::park();
            continue;
        }
        if gestion.is_none() {
            gestion = Gestion::RequestAsync().and_then(|o| o.join()).map_err(|e| if !std::mem::replace(&mut signale, true) { crate::dbg(&format!("musique : {e}")) }).ok();
        }
        let s = gestion.as_ref().and_then(seance);
        let lecture = s.as_ref().is_some_and(|s| s.1);
        {
            let mut e = etat();
            e.lecture = lecture;
            if lecture {
                e.derniere_lecture = Some(Instant::now());
            }
        }
        if mode == COMPLET {
            let infos = s.as_ref().and_then(|(s, _)| s.TryGetMediaPropertiesAsync().and_then(|o| o.join()).ok());
            let titre = infos.as_ref().and_then(|i| i.Title().ok()).map(|t| t.to_string()).unwrap_or_default();
            let artiste = infos.as_ref().and_then(|i| i.Artist().ok()).map(|t| t.to_string()).unwrap_or_default();
            let cle = format!("{titre}\n{artiste}");
            if cle != morceau {
                (morceau, essais) = (cle, 0);
                let mut e = etat();
                e.pochette = Arc::default();
                e.numero += 1;
            }
            let manque = etat().pochette.is_empty();
            if essais < 4 && manque {
                essais += 1;
                if let Some(o) = infos.as_ref().and_then(|i| i.Thumbnail().ok()).and_then(|t| pochette(&t).ok()) {
                    let mut e = etat();
                    e.pochette = Arc::new(o);
                    e.numero += 1;
                }
            }
            let (position, duree) = s.as_ref().and_then(|(s, l)| avancement(s, *l).ok()).unwrap_or_default();
            let mut e = etat();
            (e.titre, e.artiste, e.position, e.duree, e.lu) = (titre, artiste, position, duree, Some(Instant::now()));
        }
        std::thread::park_timeout(Duration::from_secs(if mode == COMPLET { 1 } else { 2 }));
    }
}

// ---------------------------------------------------------------- dessin

const CREME: u32 = 0xf1e6cc;
const DOUX: u32 = 0xc9b68f;
const OR: u32 = 0xecd7a4;
const LAITON: u32 = 0xb8965c;

/// Centre et rayon du plateau sur la planche.
const CX: f32 = 900.0;
const CY: f32 = 750.0;
const R: f32 = 470.0;

pub struct Cible {
    rt: ID2D1RenderTarget,
    fond: Option<ID2D1Bitmap>,
    solide: ID2D1SolidColorBrush,
    pochette: Option<ID2D1BitmapBrush>,
    numero: u32,
    angle: f32, // en degrés
    dernier: Instant,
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
        Ok(Cible {
            fond: commun::image_theme(&rt, "musique"),
            solide: rt.CreateSolidColorBrush(&col(0xffffff, 1.0), None)?,
            rt,
            pochette: None,
            numero: 0,
            angle: 0.0,
            dernier: Instant::now(),
        })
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

    /// La pochette, en pinceau calé sur le rond central du disque.
    unsafe fn preparer(&mut self, octets: &[u8]) {
        self.pochette = commun::image_memoire(&self.rt, octets).and_then(|img| {
            let s = img.GetSize();
            let k = (R * 0.9) / s.width.min(s.height).max(1.0);
            let pinceau = self.rt.CreateBitmapBrush(&img, None, None).ok()?;
            pinceau.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: CX - s.width * k * 0.5, M32: CY - s.height * k * 0.5 });
            Some(pinceau)
        });
    }

    /// Le disque et sa pochette, tournés de `self.angle`.
    unsafe fn plateau(&self, base: Matrix3x2) {
        // Le décor a son propre plateau : la couronne n'est dessinée que sans lui.
        if self.fond.is_none() || commun::courant().musique.is_none() {
            self.disque(CX, CY, R + 26.0, 0x2a1d10, 0.92);
            self.cercle(CX, CY, R + 26.0, LAITON, 0.9, 5.0);
        }
        self.disque(CX, CY, R, 0x0c0c10, 1.0);
        let mut r = R * 0.95;
        while r > R * 0.5 {
            self.cercle(CX, CY, r, 0xffffff, 0.055, 2.0);
            r -= 17.0;
        }
        crate::controle::cadre_rond(&self.rt, CX, CY, R * 0.45);
        self.rt.SetTransform(&(Matrix3x2::rotation_around(self.angle, Vector2 { X: CX, Y: CY }) * base));
        // Deux reflets qui montrent la rotation.
        for a in [0.6f32, 0.6 + std::f32::consts::PI] {
            for (r, da) in [(R * 0.9, 0.34f32), (R * 0.72, 0.26), (R * 0.56, 0.18)] {
                let p = |a: f32| (CX + r * a.cos(), CY + r * a.sin());
                for i in 0..10 {
                    let g = |i: i32| a - da + 2.0 * da * i as f32 / 10.0;
                    self.ligne(p(g(i)), p(g(i + 1)), 0xcfd8ee, 0.16 * (1.0 - (i as f32 - 4.5).abs() / 6.0), 9.0);
                }
            }
        }
        let rond = ellipse(CX, CY, R * 0.45, R * 0.45);
        match &self.pochette {
            Some(p) => self.rt.FillEllipse(&rond, p),
            None => {
                self.rt.FillEllipse(&rond, self.couleur(0x7a2f22, 1.0));
                self.cercle(CX, CY, R * 0.34, OR, 0.8, 3.0);
                self.t("♪", SERIF, 700, 120.0, CX, CY - 190.0, 200.0, OR, Aligne::Centre);
            }
        }
        self.cercle(CX, CY, R * 0.45, LAITON, 1.0, 6.0);
        self.rt.SetTransform(&base);
        self.disque(CX, CY, 16.0, LAITON, 1.0);
        self.disque(CX, CY, 7.0, 0x2a1d10, 1.0);
    }

    /// Bras de lecture : sur le disque pendant la lecture, rangé sinon.
    unsafe fn bras(&self, lecture: bool) {
        let pivot = (CX + R + 40.0, CY - R + 20.0);
        let tete = if lecture { (CX + R * 0.66, CY - R * 0.2) } else { (CX + R + 75.0, CY + R * 0.1) };
        self.ligne(pivot, tete, 0x1a120a, 0.6, 30.0);
        self.ligne(pivot, tete, LAITON, 1.0, 18.0);
        self.disque(pivot.0, pivot.1, 44.0, 0x2a1d10, 1.0);
        self.cercle(pivot.0, pivot.1, 44.0, LAITON, 1.0, 8.0);
        self.disque(tete.0, tete.1, 30.0, 0x8c6b3a, 1.0);
        self.cercle(tete.0, tete.1, 30.0, OR, 0.9, 3.0);
    }

    unsafe fn carte(&self, x0: f32, y0: f32, x1: f32, y1: f32) {
        crate::controle::cadre(&self.rt, [x0, y0, x1, y1]);
        self.rt.FillRoundedRectangle(&rond(x0, y0, x1, y1, 18.0), self.couleur(0x070c18, 0.78));
        self.rt.DrawRoundedRectangle(&rond(x0, y0, x1, y1, 18.0), self.couleur(LAITON, 0.7), 2.0, None);
    }

    /// La carte du morceau, à mi-hauteur du cadre `[gauche, haut, droite, bas]`.
    #[allow(clippy::too_many_arguments)]
    unsafe fn panneau(&self, [g, h, d, b]: [f32; 4], options: u8, titre: &str, artiste: &str, lecture: bool, position: f64, duree: f64) {
        let (g, d) = (g + 12.0, d - 12.0);
        let (x, l, cx) = (g + 18.0, d - g - 36.0, (g + d) * 0.5);
        let entete = match () {
            _ if lecture => tr("Now playing", "Lecture en cours"),
            _ if titre.is_empty() => tr("Nothing playing", "Silence"),
            _ => tr("Paused", "En pause"),
        };
        // Titre sur deux lignes au plus.
        let h_titre = commun::mesure(titre, SERIF, 700, 44.0, l, true).1.min(120.0);
        let barre = options & AVANCEMENT != 0 && duree > 0.0 && !titre.is_empty();
        // Rien en lecture : l'heure et la date, le disque à l'arrêt.
        let t = crate::heure_locale();
        let (heure, date) = (crate::horloge::heure(&t), crate::horloge::date_longue(&t));
        let taille = commun::ajuste(&heure, SERIF, 400, 150.0, l - 8.0);
        let h_date = commun::mesure(&date, SANS, 400, 34.0, l, true).1;
        let contenu = if titre.is_empty() {
            52.0 + taille * 1.3 + 8.0 + h_date
        } else {
            52.0 + h_titre + 46.0 + if barre { 90.0 } else { 0.0 }
        };
        let haut = (h + b - contenu - 32.0) * 0.5;
        self.carte(g, haut, d, haut + contenu + 32.0);
        let y = haut + 16.0;
        self.t(entete, SANS, 600, 30.0, x, y, l, DOUX, Aligne::Gauche);
        let y = y + 52.0;
        if titre.is_empty() {
            self.t(&heure, SERIF, 400, taille, cx, y, l, OR, Aligne::Centre);
            commun::texte(&self.rt, self.couleur(CREME, 1.0), &date, SANS, 400, 34.0, cx, y + taille * 1.3 + 8.0, l, Aligne::Centre, true);
            return;
        }
        commun::texte_borne(&self.rt, self.couleur(OR, 1.0), titre, SERIF, 700, 44.0, x, y, l, h_titre, Aligne::Gauche, true);
        let y = y + h_titre + 4.0;
        self.t(artiste, SANS, 400, 30.0, x, y, l, CREME, Aligne::Gauche);
        if barre {
            let y = y + 58.0;
            let avance = x + l * (position / duree) as f32;
            self.rt.FillRoundedRectangle(&rond(x, y, x + l, y + 14.0, 7.0), self.couleur(0x39404f, 1.0));
            self.rt.FillRoundedRectangle(&rond(x, y, avance, y + 14.0, 7.0), self.couleur(LAITON, 1.0));
            self.disque(avance.clamp(x, x + l), y + 7.0, 12.0, OR, 1.0);
            let mmss = |v: f64| format!("{}:{:02}", v as u64 / 60, v as u64 % 60);
            self.t(&mmss(position), SANS, 400, 30.0, x, y + 24.0, 160.0, CREME, Aligne::Gauche);
            self.t(&mmss(duree), SANS, 400, 30.0, x + l, y + 24.0, 160.0, CREME, Aligne::Droite);
        }
    }

    /// Une image. Retourne vrai si la surface est à recréer.
    pub unsafe fn dessiner(&mut self, options: u8, luminosite: f32) -> bool {
        let maintenant = Instant::now();
        let (titre, artiste, lecture, position, duree, octets, numero) = {
            let e = etat();
            (e.titre.clone(), e.artiste.clone(), e.lecture, e.position(maintenant), e.duree, e.pochette.clone(), e.numero)
        };
        if numero != self.numero {
            self.numero = numero;
            self.preparer(&octets);
        }
        // 12 tours par minute : lisible, et peu d'écart d'une image à l'autre.
        if lecture && options & TOURNE != 0 {
            self.angle = (self.angle + 72.0 * maintenant.duration_since(self.dernier).as_secs_f32().min(0.25)) % 360.0;
        }
        self.dernier = maintenant;

        let s = self.rt.GetSize();
        self.rt.BeginDraw();
        self.rt.SetTransform(&Matrix3x2::identity());
        self.rt.Clear(Some(&col(0x0b1020, 1.0)));
        if let Some(f) = &self.fond {
            commun::decor_cadre(&self.rt, f);
        }
        let (k, dx, dy) = commun::cadrage(s.width, s.height);
        let base = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: dx, M32: dy };
        let cales = self.fond.as_ref().and_then(|_| commun::courant().musique);
        let disque = match cales {
            Some(((x, y, r), _)) => commun::caler([CX - R, CY - R, CX + R, CY + R], commun::autour(x, y, r), false) * base,
            None => base,
        };
        self.rt.SetTransform(&disque);
        self.plateau(disque);
        // Le décor a déjà son bras de lecture.
        if cales.is_none() {
            self.bras(lecture);
        }
        self.rt.SetTransform(&base);

        // Le panneau est dessiné dans le cadre du décor, à taille réelle : les textes ne rétrécissent pas.
        let cadre = cales.map_or([1640.0, 420.0, 2430.0, 1080.0], |(_, c)| [c[0] * 2576.0, c[1] * 1449.0, c[2] * 2576.0, c[3] * 1449.0]);
        if cales.is_some() {
            crate::controle::cadre(&self.rt, cadre);
        }
        self.panneau(cadre, options, &titre, &artiste, lecture, position, duree);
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
    fn repit_entre_deux_morceaux_et_avancement() {
        let t = Instant::now();
        let mut e = Etat { derniere_lecture: Some(t), position: 10.0, duree: 100.0, lu: Some(t), ..Default::default() };
        assert!(e.joue(t + Duration::from_secs(5)));
        assert!(!e.joue(t + Duration::from_secs(11)));
        assert_eq!(e.position(t + Duration::from_secs(5)), 10.0); // en pause : rien n'avance
        e.lecture = true;
        assert_eq!(e.position(t + Duration::from_secs(5)), 15.0);
        assert_eq!(e.position(t + Duration::from_secs(500)), 100.0);
    }

    /// Interroge Windows pour de vrai, sans rien piloter : `cargo test musique_reelle -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn musique_reelle() {
        activer(COMPLET);
        std::thread::sleep(Duration::from_secs(3));
        let e = etat();
        println!("lecture {} · titre {} car. · artiste {} car. · pochette {} octets · {:.0}/{:.0} s", e.lecture, e.titre.chars().count(), e.artiste.chars().count(), e.pochette.len(), e.position, e.duree);
    }
}

/// Morceau d'exemple pour `--apercu` ; `long` : titre et artiste interminables.
pub fn donnees_fictives(long: bool) {
    let mut e = etat();
    (e.titre, e.artiste, e.lecture) = (crate::langue::tr("Evening light", "Lumière du soir").into(), crate::langue::tr("The Sample Trio", "Trio d'exemple").into(), true);
    (e.position, e.duree, e.lu) = (83.0, 241.0, Some(Instant::now()));
    if long {
        e.titre = "Symphony of the Long Evenings, in D minor: II. Adagio molto e cantabile (remastered)".into();
        e.artiste = "The Sample Philharmonic Orchestra and Chorus, conducted by A. Example".into();
        (e.position, e.duree) = (3599.0, 5999.0);
    }
}
