// Page « Musique » : ce que Windows sait du lecteur en cours (titre, artiste, pochette, avancement), pour
// Spotify comme pour les autres, sans compte ni clé. Un gramophone dont le disque tourne pendant la lecture.
// Un fil à part interroge Windows ; rien n'est lu dans le fil d'affichage. Planche de 2576 x 1449.
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::core::{Result, RuntimeType, HRESULT};
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Seance, GlobalSystemMediaTransportControlsSessionManager as Gestion,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Statut,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_UNKNOWN};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows_numerics::{Matrix3x2, Vector2};

use crate::commun::{self, col, ellipse, pt, rect, rond, Aligne, SANS, SERIF};
use crate::langue::{anglais, tr};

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
        let _ = FIL.set(crate::commun::fil("musique", boucle).thread().clone());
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

/// Sans annonce de Windows, la séance et le morceau sont quand même relus à ce rythme : tous les lecteurs n'annoncent pas.
const RELECTURE: Duration = Duration::from_secs(5);

/// Ce que Windows annonce depuis le dernier passage ; ses fils à lui ne font que lever un drapeau.
static ANNONCES: AtomicU8 = AtomicU8::new(0);
const SEANCES: u8 = 1;
const MORCEAU: u8 = 2;

fn annonce<S: RuntimeType, A: RuntimeType>(drapeau: u8) -> TypedEventHandler<S, A> {
    TypedEventHandler::new(move |_, _| {
        ANNONCES.fetch_or(drapeau, Ordering::SeqCst);
        Ok(())
    })
}

/// La séance montrée, et ses annonces, rendues quand on la quitte.
struct Suivie {
    s: Seance,
    lecture: Option<i64>,
    morceau: Option<i64>,
}

impl Suivie {
    fn nouvelle(s: Seance) -> Suivie {
        let lecture = s.PlaybackInfoChanged(&annonce(SEANCES)).ok();
        let morceau = s.MediaPropertiesChanged(&annonce(MORCEAU)).ok();
        Suivie { s, lecture, morceau }
    }
}

impl Drop for Suivie {
    fn drop(&mut self) {
        let _ = self.lecture.map(|j| self.s.RemovePlaybackInfoChanged(j));
        let _ = self.morceau.map(|j| self.s.RemoveMediaPropertiesChanged(j));
    }
}

fn perime(lu: Option<Instant>) -> bool {
    lu.is_none_or(|q| q.elapsed() >= RELECTURE)
}

/// Un autre morceau, d'après la seule position : la durée change, ou la position n'est pas celle qu'on attendait.
fn saute(avant: (f64, f64), apres: (f64, f64), ecoule: f64) -> bool {
    (apres.1 - avant.1).abs() > 1.0 || (apres.0 - avant.0 - ecoule).abs() > 2.0
}

fn boucle() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut gestion: Option<Gestion> = None;
    let mut signale = false; // contrôles multimédia absents (Windows N) : un seul mot au journal
    let mut suivie: Option<Suivie> = None;
    let mut lecture = false;
    let (mut seance_lue, mut morceau_lu): (Option<Instant>, Option<Instant>) = (None, None);
    let mut avance: Option<(f64, f64, Instant)> = None; // dernière position lue
    let (mut titre, mut artiste) = (String::new(), String::new());
    let mut morceau = String::new(); // dont la pochette a été lue
    let mut essais = 0; // la pochette arrive parfois après le titre
    loop {
        let mode = MODE.load(Ordering::SeqCst);
        if mode == ARRET {
            suivie = None;
            (seance_lue, morceau_lu, avance) = (None, None, None);
            std::thread::park();
            continue;
        }
        if gestion.is_none() {
            gestion = Gestion::RequestAsync().and_then(|o| o.join()).map_err(|e| if !std::mem::replace(&mut signale, true) { crate::dbg(&format!("musique : {e}")) }).ok();
            if let Some(g) = &gestion {
                let _ = g.SessionsChanged(&annonce(SEANCES));
                let _ = g.CurrentSessionChanged(&annonce(SEANCES));
            }
        }
        // Avant de lire : une annonce qui arrive pendant la lecture compte pour le passage suivant.
        let annonces = ANNONCES.swap(0, Ordering::SeqCst);
        // Quand rien ne joue, un autre lecteur peut démarrer sans annonce : on regarde à chaque passage.
        if annonces & SEANCES != 0 || !lecture || perime(seance_lue) {
            let s = gestion.as_ref().and_then(seance);
            seance_lue = Some(Instant::now());
            lecture = s.as_ref().is_some_and(|s| s.1);
            if s.as_ref().map(|s| &s.0) != suivie.as_ref().map(|s| &s.s) {
                suivie = s.map(|(s, _)| Suivie::nouvelle(s));
                (morceau_lu, avance) = (None, None);
            }
        }
        {
            let mut e = etat();
            e.lecture = lecture;
            if lecture {
                e.derniere_lecture = Some(Instant::now());
            }
        }
        if mode == COMPLET {
            let s = suivie.as_ref().map(|s| &s.s);
            let lu = s.and_then(|s| avancement(s, lecture).ok());
            let quand = Instant::now();
            if lu.is_none() {
                seance_lue = None; // séance fermée ?
            }
            let (position, duree) = lu.unwrap_or_default();
            let saut = avance.is_some_and(|(p, d, q)| saute((p, d), (position, duree), if lecture { (quand - q).as_secs_f64() } else { 0.0 }));
            avance = Some((position, duree, quand));
            let annonce = annonces & MORCEAU != 0;
            let manque = etat().pochette.is_empty();
            if annonce && manque {
                essais = 0;
            }
            if annonce || saut || perime(morceau_lu) || (manque && essais < 4) {
                let infos = s.and_then(|s| s.TryGetMediaPropertiesAsync().and_then(|o| o.join()).ok());
                // Illisible : on réessaie au passage suivant. Après un saut, Windows peut donner encore l'ancien titre.
                morceau_lu = infos.as_ref().filter(|_| !saut).map(|_| Instant::now());
                titre = infos.as_ref().and_then(|i| i.Title().ok()).map(|t| t.to_string()).unwrap_or_default();
                artiste = infos.as_ref().and_then(|i| i.Artist().ok()).map(|t| t.to_string()).unwrap_or_default();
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
            }
            // Ensemble : jamais la durée d'un morceau sous le titre d'un autre.
            let mut e = etat();
            (e.titre, e.artiste, e.position, e.duree, e.lu) = (titre.clone(), artiste.clone(), position, duree, Some(quand));
        } else {
            // Au retour de la page, tout est relu.
            (morceau_lu, avance) = (None, None);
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
pub const CX: f32 = 900.0;
pub const CY: f32 = 750.0;
pub const R: f32 = 470.0;
/// Le panneau d'un thème sans `[zones]` : gauche, haut, droite, bas sur la planche.
pub const PANNEAU: [f32; 4] = [1640.0, 420.0, 2430.0, 1080.0];

/// Ce que montre la planche gardée ; elle est recomposée quand l'un d'eux change.
#[derive(PartialEq)]
struct Cle {
    options: u8,
    titre: String,
    artiste: String,
    lecture: bool,
    seconde: u64,
    duree: f64,
    anglais: bool,
    heure: String,
    date: String,
    nuages: crate::effets::Fond,
}

/// Le trait qui avance : gauche, haut et longueur.
type Barre = [f32; 3];

/// Cadre d'un reflet autour du centre du disque, sur l'axe horizontal : gauche, demi-hauteur, droite.
const REFLET: [f32; 3] = [250.0, 150.0, 432.0];
/// Celui du rond central sans pochette ; le cercle de laiton couvre son bord.
const NOTE: [f32; 3] = [-213.0, 213.0, 213.0];

/// La partie tournante du disque, placé par `place` sur la planche, atteint le panneau (un thème peut les superposer).
fn touche(place: &Matrix3x2, [g, h, d, b]: [f32; 4]) -> bool {
    let (x, y, r) = (CX * place.M11 + place.M31, CY * place.M22 + place.M32, (R * 0.9 + 5.0) * place.M11);
    // La carte est centrée dans son cadre et peut le dépasser : jusqu'à 400 unités de haut.
    let milieu = (h + b) * 0.5;
    let (h, b) = (h.min(milieu - 200.0), b.max(milieu + 200.0));
    (x - x.clamp(g, d)).hypot(y - y.clamp(h, b)) < r
}

pub struct Cible {
    rt: ID2D1RenderTarget,
    /// Planche composée : décor, disque sans sa partie tournante, carte et textes.
    cache: Option<(ID2D1BitmapRenderTarget, Cle, Option<Barre>)>,
    reflet: Option<ID2D1Bitmap>,
    /// Le rond central sans pochette.
    note: Option<ID2D1Bitmap>,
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
            cache: None,
            reflet: None,
            note: None,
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
        commun::texte_ombre(&self.rt, &self.solide, col(0x000000, 0.75), col(c, 1.0), s, fam, gras, taille, x, y, larg, al);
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

    /// Un des deux reflets qui montrent la rotation, sur l'axe horizontal à droite du centre.
    unsafe fn tracer_reflet(&self) {
        for (r, da) in [(R * 0.9, 0.34f32), (R * 0.72, 0.26), (R * 0.56, 0.18)] {
            let p = |a: f32| (CX + r * a.cos(), CY + r * a.sin());
            for i in 0..10 {
                let g = |i: i32| 2.0 * da * i as f32 / 10.0 - da;
                self.ligne(p(g(i)), p(g(i + 1)), 0xcfd8ee, 0.16 * (1.0 - (i as f32 - 4.5).abs() / 6.0), 9.0);
            }
        }
    }

    /// Le rond central sans pochette.
    unsafe fn tracer_note(&self) {
        self.rt.FillEllipse(&ellipse(CX, CY, R * 0.45, R * 0.45), self.couleur(0x7a2f22, 1.0));
        self.cercle(CX, CY, R * 0.34, OR, 0.8, 3.0);
        self.t("♪", SERIF, 700, 120.0, CX, CY - 190.0, 200.0, OR, Aligne::Centre);
    }

    /// Ce qui tourne, en image deux fois plus fine que l'écran pour rester net une fois tourné ; `k` : l'échelle du disque,
    /// `[g, h, d]` : gauche, demi-hauteur et droite, depuis le centre du disque.
    unsafe fn preparer_image(&mut self, k: f32, [g, h, d]: [f32; 3], tracer: unsafe fn(&Self)) -> Option<ID2D1Bitmap> {
        let e = k * 2.0;
        let (l, m) = (((d - g) * e).ceil(), (2.0 * h * e).ceil());
        let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
        let (dips, pixels) = (D2D_SIZE_F { width: l, height: m }, D2D_SIZE_U { width: l as u32, height: m as u32 });
        let c = self.rt.CreateCompatibleRenderTarget(Some(&dips), Some(&pixels), Some(&format), D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE).ok()?;
        c.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let ecran = std::mem::replace(&mut self.rt, (*c).clone());
        self.rt.BeginDraw();
        self.rt.Clear(Some(&col(0x000000, 0.0)));
        self.rt.SetTransform(&Matrix3x2 { M11: e, M12: 0.0, M21: 0.0, M22: e, M31: -(CX + g) * e, M32: -(CY - h) * e });
        tracer(self);
        let fini = self.rt.EndDraw(None, None);
        self.rt = ecran;
        fini.ok()?;
        c.GetBitmap().ok()
    }

    /// Une image de `preparer_image`, remise à sa place.
    unsafe fn poser_image(&self, i: &ID2D1Bitmap, k: f32, [g, h, _]: [f32; 3]) {
        let (s, e) = (i.GetSize(), k * 2.0);
        let dest = rect(CX + g, CY - h, CX + g + s.width / e, CY - h + s.height / e);
        self.rt.DrawBitmap(i, Some(&dest), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
    }

    /// Le disque sans sa partie tournante.
    unsafe fn plateau(&self) {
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
    }

    /// Reflets et pochette, tournés de `self.angle`, puis l'axe.
    unsafe fn tourner(&self, base: Matrix3x2) {
        let tour = |a: f32| Matrix3x2::rotation_around(a, Vector2 { X: CX, Y: CY }) * base;
        for a in [0.6f32.to_degrees(), 0.6f32.to_degrees() + 180.0] {
            self.rt.SetTransform(&tour(self.angle + a));
            match &self.reflet {
                Some(i) => self.poser_image(i, base.M11, REFLET),
                None => self.tracer_reflet(),
            }
        }
        self.rt.SetTransform(&tour(self.angle));
        match (&self.pochette, &self.note) {
            (Some(p), _) => self.rt.FillEllipse(&ellipse(CX, CY, R * 0.45, R * 0.45), p),
            (None, Some(i)) => self.poser_image(i, base.M11, NOTE),
            (None, None) => self.tracer_note(),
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

    /// La carte du morceau, à mi-hauteur du cadre `[gauche, haut, droite, bas]`. Rend la place du trait qui avance.
    unsafe fn panneau(&self, [g, h, d, b]: [f32; 4], c: &Cle) -> Option<Barre> {
        let (titre, artiste, lecture, duree) = (c.titre.as_str(), c.artiste.as_str(), c.lecture, c.duree);
        let (g, d) = (g + 12.0, d - 12.0);
        let (x, l, cx) = (g + 18.0, d - g - 36.0, (g + d) * 0.5);
        let entete = match () {
            _ if lecture => tr("Now playing", "Lecture en cours"),
            _ if titre.is_empty() => tr("Nothing playing", "Silence"),
            _ => tr("Paused", "En pause"),
        };
        // Titre sur deux lignes au plus.
        let h_titre = commun::mesure(titre, SERIF, 700, 44.0, l, true).1.min(120.0);
        let barre = c.options & AVANCEMENT != 0 && duree > 0.0 && !titre.is_empty();
        // Rien en lecture : l'heure et la date, le disque à l'arrêt.
        let taille = commun::ajuste(&c.heure, SERIF, 400, 150.0, l - 8.0);
        let h_date = commun::mesure(&c.date, SANS, 400, 34.0, l, true).1;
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
            self.t(&c.heure, SERIF, 400, taille, cx, y, l, OR, Aligne::Centre);
            commun::texte(&self.rt, self.couleur(CREME, 1.0), &c.date, SANS, 400, 34.0, cx, y + taille * 1.3 + 8.0, l, Aligne::Centre, true);
            return None;
        }
        commun::texte_borne(&self.rt, self.couleur(OR, 1.0), titre, SERIF, 700, 44.0, x, y, l, h_titre, Aligne::Gauche, true);
        let y = y + h_titre + 4.0;
        self.t(artiste, SANS, 400, 30.0, x, y, l, CREME, Aligne::Gauche);
        barre.then(|| {
            let y = y + 58.0;
            self.rt.FillRoundedRectangle(&rond(x, y, x + l, y + 14.0, 7.0), self.couleur(0x39404f, 1.0));
            let mmss = |v: u64| format!("{}:{:02}", v / 60, v % 60);
            self.t(&mmss(c.seconde), SANS, 400, 30.0, x, y + 24.0, 160.0, CREME, Aligne::Gauche);
            self.t(&mmss(duree as u64), SANS, 400, 30.0, x + l, y + 24.0, 160.0, CREME, Aligne::Droite);
            [x, y, l]
        })
    }

    /// Le trait qui avance, d'une fraction de pixel à chaque image.
    unsafe fn avancer(&self, [x, y, l]: Barre, part: f64) {
        let avance = x + l * part as f32;
        self.rt.FillRoundedRectangle(&rond(x, y, avance, y + 14.0, 7.0), self.couleur(LAITON, 1.0));
        self.disque(avance.clamp(x, x + l), y + 7.0, 12.0, OR, 1.0);
    }

    /// Décor, disque et carte (sauf si le disque passe dessous) : gardés en image, refaits au plus une fois par seconde.
    unsafe fn composer(&mut self, cle: Cle, base: &Matrix3x2, disque: &Matrix3x2, cadre: [f32; 4], carte: bool) -> Option<ID2D1Bitmap> {
        if let Some((c, k, _)) = &self.cache {
            if *k == cle {
                return c.GetBitmap().ok();
            }
        }
        let c = match self.cache.take() {
            Some((c, ..)) => c,
            None => {
                let c = self.rt.CreateCompatibleRenderTarget(None, None, None, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE).ok()?;
                c.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                c
            }
        };
        let ecran = std::mem::replace(&mut self.rt, (*c).clone());
        self.rt.BeginDraw();
        self.rt.SetTransform(&Matrix3x2::identity());
        self.rt.Clear(Some(&col(0x0b1020, 1.0)));
        if let Some(f) = &self.fond {
            commun::decor_cadre(&self.rt, f);
        }
        let s = self.rt.GetSize();
        // Rien ne la refait à heure fixe : immobiles, les nuages ne sautent pas.
        crate::effets::fond(&self.rt, &self.solide, s.width, s.height, f32::INFINITY);
        self.rt.SetTransform(disque);
        self.plateau();
        self.rt.SetTransform(base);
        let barre = if carte { self.panneau(cadre, &cle) } else { None };
        let fini = self.rt.EndDraw(None, None);
        self.rt = ecran;
        fini.ok()?;
        let image = c.GetBitmap().ok();
        self.cache = Some((c, cle, barre));
        image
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

        // Rien en lecture : l'heure et la date.
        let (heure, date) = if titre.is_empty() {
            let t = crate::heure_locale();
            (crate::horloge::heure(&t), crate::horloge::date_longue(&t))
        } else {
            Default::default()
        };
        let seconde = if options & AVANCEMENT != 0 { position as u64 } else { 0 };
        let cle = Cle { options, titre, artiste, lecture, seconde, duree, anglais: anglais(), heure, date, nuages: crate::effets::cle() };

        let s = self.rt.GetSize();
        let (k, dx, dy) = commun::cadrage(s.width, s.height);
        let base = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: dx, M32: dy };
        let cales = self.fond.as_ref().and_then(|_| commun::courant().musique);
        let place = match cales {
            Some(((x, y, r), _)) => commun::caler([CX - R, CY - R, CX + R, CY + R], commun::autour(x, y, r), false),
            None => Matrix3x2::identity(),
        };
        let disque = place * base;
        // Le panneau est dessiné dans le cadre du décor, à taille réelle : les textes ne rétrécissent pas.
        let cadre = cales.map_or(PANNEAU, |(_, c)| [c[0] * 2576.0, c[1] * 1449.0, c[2] * 2576.0, c[3] * 1449.0]);
        let dessus = touche(&place, cadre);
        if self.reflet.is_none() {
            self.reflet = self.preparer_image(disque.M11, REFLET, Self::tracer_reflet);
        }
        // Un texte qui tourne est recalculé par Windows à chaque angle. Le contrôle du cadrage, lui, relève le tracé.
        if self.note.is_none() && self.pochette.is_none() && !crate::controle::actif() {
            self.note = self.preparer_image(disque.M11, NOTE, Self::tracer_note);
        }
        let image = self.composer(cle, &base, &disque, cadre, !dessus);

        self.rt.BeginDraw();
        self.rt.SetTransform(&Matrix3x2::identity());
        match &image {
            Some(i) => self.rt.DrawBitmap(i, None, 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None),
            None => self.rt.Clear(Some(&col(0x0b1020, 1.0))),
        }
        self.rt.SetTransform(&disque);
        self.tourner(disque);
        // Le décor a déjà son bras de lecture.
        if cales.is_none() {
            self.bras(lecture);
        }
        self.rt.SetTransform(&base);
        if cales.is_some() {
            crate::controle::cadre(&self.rt, cadre);
        }
        if let Some((_, cle, barre)) = &self.cache {
            let barre = if dessus { self.panneau(cadre, cle) } else { *barre };
            if let Some(b) = barre {
                self.avancer(b, position / duree);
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

    #[test]
    fn changement_de_morceau_vu_a_la_position() {
        assert!(!saute((10.0, 200.0), (11.1, 200.0), 1.0));
        assert!(!saute((10.0, 200.0), (10.0, 200.0), 1.0)); // position annoncée de loin en loin
        assert!(saute((199.0, 200.0), (0.2, 200.0), 1.0)); // même durée, retour au début
        assert!(saute((10.0, 200.0), (11.0, 240.0), 1.0));
        assert!(saute((10.0, 200.0), (90.0, 200.0), 1.0));
    }

    #[test]
    fn la_carte_hors_du_disque_est_gardee_en_image() {
        assert!(!touche(&Matrix3x2::identity(), PANNEAU));
        for (_, t) in crate::themes::liste() {
            let Some(((x, y, r), c)) = t.musique else { continue };
            let place = commun::caler([CX - R, CY - R, CX + R, CY + R], commun::autour(x, y, r), false);
            assert!(!touche(&place, [c[0] * 2576.0, c[1] * 1449.0, c[2] * 2576.0, c[3] * 1449.0]), "{}", t.id);
        }
        // Un thème qui pose la carte sur le disque, ou juste au-dessus.
        assert!(touche(&Matrix3x2::identity(), [800.0, 600.0, 1600.0, 900.0]));
        assert!(touche(&Matrix3x2::identity(), [800.0, 100.0, 1000.0, 200.0]));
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

/// Une pochette d'exemple, pour mesurer le dessin.
#[cfg(test)]
pub fn pochette_fictive(octets: Vec<u8>) {
    let mut e = etat();
    e.pochette = Arc::new(octets);
    e.numero += 1;
}

/// Une seconde de lecture en plus, sans attendre.
#[cfg(test)]
pub fn avancer_fictif() {
    etat().position += 1.0;
}
