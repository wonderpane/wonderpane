// Le chat de bureau : une petite fenêtre transparente au-dessus des autres, dans son propre fil.
// Elle se cache devant une application en plein écran et ne consomme rien quand le chat est désactivé.
mod atlas;
mod comportement;
mod tenue;

use crate::langue::tr;
use std::mem::size_of;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering::SeqCst};
use std::time::Instant;

use windows::core::{BOOL, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::*;

use atlas::Atlas;
pub use atlas::{sain as atlas_sain, MAX_ATLAS};
use comportement::{Chat, Entrees, Etat, Ordre};

use crate::agent::{Clics, Geste};
use crate::config::Config;

/// Commandes des menus (celui de l'icône et celui du chat).
pub const CMD_ACTIF: u32 = 100;
const CMD_VENIR: u32 = 101;
const CMD_JOUER: u32 = 102;
const CMD_ETIRER: u32 = 103;
const CMD_DORMIR: u32 = 104;
const CMD_POURSUITE: u32 = 105;
const CMD_SOL: u32 = 106;
const CMD_DISCRET: u32 = 107;
const CMD_COLLIER: u32 = 108;
const CMD_TAILLE: u32 = 110; // 110..113
const CMD_SPECIAL: u32 = 114;
pub const CMD_AGENT: u32 = 115; // « Ouvrir mon IA »
const CMD_ECRAN: u32 = 120; // 120 : écran principal, puis un par écran, de gauche à droite
pub const CMD_FIN: u32 = CMD_ECRAN + crate::config::MAX_ECRANS as u32;
pub const TAILLES: [u32; 4] = [70, 100, 130, 170];
/// Message envoyé à la fenêtre principale quand on choisit une commande sur le chat.
pub const WM_CHAT: u32 = WM_APP + 40;

static ACTIF: AtomicBool = AtomicBool::new(false);
static VIVANT: AtomicBool = AtomicBool::new(false);
static OPTIONS: AtomicU32 = AtomicU32::new(0); // bits : poursuite, sol, discret, collier ; puis taille, écran
static ORDRE: AtomicU32 = AtomicU32::new(0);
static MATERIEL: AtomicU64 = AtomicU64::new(0); // l'écran choisi, voir moniteurs::empreinte
static PRINCIPALE: AtomicIsize = AtomicIsize::new(0);

/// L'image montrée, de la plus personnelle à la livrée.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source {
    Sien,    // son animal, fait pour ce costume
    Base,    // son animal de base, sans costume, valable partout
    Costume, // le costume livré
    Livre,   // le chat d'origine
}

/// Son animal passe avant le chat livré. Sans « Tenue du thème », aucun costume.
fn source(tenue: bool, sien: bool, base: bool, costume: bool) -> Source {
    if tenue && sien {
        Source::Sien
    } else if base {
        Source::Base
    } else if tenue && costume {
        Source::Costume
    } else {
        Source::Livre
    }
}

fn livre(nom: &str) -> PathBuf {
    crate::commun::racine().join("images").join("chat").join(format!("{nom}.atlas"))
}

/// Ce que montre un thème dont le costume est `costume` (un thème importé reprend celui d'un thème livré).
pub fn source_pour(costume: &str, tenue: bool) -> Source {
    use crate::assistant::{animal_installe, BASE};
    source(tenue, animal_installe(costume).is_some(), animal_installe(BASE).is_some(), livre(costume).is_file())
}

/// Le fichier à montrer, et s'il porte le costume du thème.
fn fichier(tenue: bool) -> (PathBuf, bool) {
    let costume = crate::commun::courant().chat.as_str();
    let s = source_pour(costume, tenue);
    let chemin = match s {
        Source::Sien => crate::assistant::animal_installe(costume),
        Source::Base => crate::assistant::animal_installe(crate::assistant::BASE),
        Source::Costume => Some(livre(costume)),
        Source::Livre => None,
    };
    (chemin.unwrap_or_else(|| livre("chat")), matches!(s, Source::Sien | Source::Costume))
}

/// Les images costumées sont à l'écran : le programme peut dessiner ce qui va avec le costume.
static COSTUME: AtomicBool = AtomicBool::new(false);

fn lire_images(tenue: bool) -> Option<Vec<u8>> {
    // Un compagnon importé passe devant ; absent ou abîmé, on revient à celui d'origine.
    if let Some(b) = crate::compagnons::images(&crate::commun::courant().chat, tenue) {
        COSTUME.store(false, SeqCst);
        return Some(b);
    }
    let (chemin, costume) = fichier(tenue);
    let b = std::fs::read(chemin).ok()?;
    COSTUME.store(costume, SeqCst);
    Some(b)
}

static REVISION: AtomicU32 = AtomicU32::new(0);

/// Les images ont changé sur le disque : les relire.
pub fn recharger() {
    REVISION.fetch_xor(1, SeqCst);
    OPTIONS.fetch_xor(16, SeqCst);
}

/// Petit bond pour signaler quelque chose.
pub fn sursaut() {
    ORDRE.store(CMD_JOUER, SeqCst);
}

/// La capacité spéciale (jetpack) n'existe qu'avec le costume qui la porte.
fn capacite() -> bool {
    crate::commun::courant().chat == "steampunk" && COSTUME.load(SeqCst)
}

pub fn disponible() -> bool {
    fichier(false).0.is_file()
}

/// Applique la configuration : démarre, ajuste ou arrête le chat.
pub fn regler(c: &Config, principale: HWND) {
    PRINCIPALE.store(principale.0 as isize, SeqCst);
    let o = u32::from(c.chat_poursuite) | u32::from(c.chat_sol) << 1 | u32::from(c.chat_discret) << 2 | u32::from(c.chat_collier) << 3
        | (c.chat_taille as u32) << 8 | (c.chat_ecran as u32) << 16 | (c.theme as u32) << 24
        | REVISION.load(SeqCst) << 4;
    OPTIONS.store(o, SeqCst);
    MATERIEL.store(c.chat_materiel, SeqCst);
    ACTIF.store(c.chat, SeqCst);
    if c.chat && disponible() && !VIVANT.swap(true, SeqCst) {
        crate::commun::fil("chat", || {
            unsafe { boucle() };
            VIVANT.store(false, SeqCst);
        });
    }
}

/// Commande de menu. Retourne vrai si la configuration a changé.
pub fn commande(id: u32, c: &mut Config) -> bool {
    match id {
        CMD_ACTIF => c.chat = !c.chat,
        CMD_POURSUITE => c.chat_poursuite = !c.chat_poursuite,
        CMD_SOL => c.chat_sol = !c.chat_sol,
        CMD_DISCRET => c.chat_discret = !c.chat_discret,
        CMD_COLLIER => c.chat_collier = !c.chat_collier,
        CMD_ECRAN..=CMD_FIN => choisir_ecran(c, (id - CMD_ECRAN) as usize),
        CMD_VENIR..=CMD_DORMIR | CMD_SPECIAL => {
            ORDRE.store(id, SeqCst);
            return false;
        }
        n if (CMD_TAILLE..CMD_TAILLE + 4).contains(&n) => c.chat_taille = (n - CMD_TAILLE) as usize,
        _ => return false,
    }
    true
}

pub unsafe fn menu(c: &Config) -> Option<HMENU> {
    let m = CreatePopupMenu().ok()?;
    let coche = |v: bool| if v { MF_STRING | MF_CHECKED } else { MF_STRING };
    let _ = AppendMenuW(m, coche(c.chat), CMD_ACTIF as usize, &HSTRING::from(tr("Show the cat", "Afficher le chat")));
    if c.chat {
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        for (id, nom) in [(CMD_VENIR, tr("Come here!", "Viens ici !")), (CMD_JOUER, tr("Play", "Jouer")), (CMD_ETIRER, tr("Stretch", "S'étirer")), (CMD_DORMIR, tr("Take a nap", "Faire la sieste"))] {
            let _ = AppendMenuW(m, MF_STRING, id as usize, &HSTRING::from(nom));
        }
        if c.chat_collier && capacite() {
            let _ = AppendMenuW(m, MF_STRING, CMD_SPECIAL as usize, &HSTRING::from(tr("Jetpack!", tenue::ORDRE_SPECIAL)));
        }
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        for (id, nom, v) in [
            (CMD_POURSUITE, tr("Chase the cursor", "Poursuivre le curseur"), c.chat_poursuite),
            (CMD_SOL, tr("Stay on the taskbar", "Rester sur la barre des tâches"), c.chat_sol),
            (CMD_DISCRET, tr("Discreet mode (click-through)", "Mode discret (clics traversants)"), c.chat_discret),
            (CMD_COLLIER, tr("Theme outfit", "Tenue du thème"), c.chat_collier),
        ] {
            let _ = AppendMenuW(m, coche(v), id as usize, &HSTRING::from(nom));
        }
        for (i, t) in TAILLES.iter().enumerate() {
            let _ = AppendMenuW(m, coche(c.chat_taille == i), CMD_TAILLE as usize + i, &HSTRING::from(format!("{} {t}{}", tr("Size", "Taille"), tr("%", " %"))));
        }
        let n = ecrans().len().min(crate::config::MAX_ECRANS);
        if let (true, Ok(sous)) = (n > 1, CreatePopupMenu()) {
            let ici = ecran_choisi(c);
            let _ = AppendMenuW(sous, coche(c.chat_ecran == 0), CMD_ECRAN as usize, &HSTRING::from(tr("Main screen", "Écran principal")));
            for i in 0..n {
                let _ = AppendMenuW(sous, coche(ici == Some(i)), CMD_ECRAN as usize + 1 + i, &HSTRING::from(format!("{} {}", tr("Screen", "Écran"), i + 1)));
            }
            if c.chat_ecran > 0 && ici.is_none() {
                let _ = AppendMenuW(sous, MF_STRING | MF_CHECKED | MF_GRAYED, 0, &HSTRING::from(tr("Unplugged screen (it will go back to it)", "Écran débranché (il y reviendra)")));
            }
            let _ = AppendMenuW(m, MF_POPUP, sous.0 as usize, &HSTRING::from(tr("Screen", "Écran")));
        }
    }
    Some(m)
}

/// De gauche à droite, comme les numéros des réglages.
fn ecrans() -> Vec<isize> {
    unsafe { crate::list_monitors() }.into_iter().map(|m| m.0 .0 as isize).collect()
}

fn nom(ecran: isize) -> String {
    unsafe { crate::moniteurs::nom_materiel(HMONITOR(ecran as *mut core::ffi::c_void)) }
}

/// Le rang, de gauche à droite, de l'écran demandé s'il est branché ; None : l'écran principal.
fn rang_branche(rang: usize, materiel: u64) -> Option<usize> {
    if rang == 0 {
        return None;
    }
    let ids: Vec<String> = ecrans().into_iter().map(nom).collect();
    crate::moniteurs::ecran_compagnon(&ids, rang, materiel)
}

pub fn ecran_choisi(c: &Config) -> Option<usize> {
    rang_branche(c.chat_ecran, c.chat_materiel)
}

/// `choix` : 0 pour l'écran principal, sinon le rang de l'écran + 1.
pub fn choisir_ecran(c: &mut Config, choix: usize) {
    if choix == 0 {
        (c.chat_ecran, c.chat_materiel) = (0, 0);
    } else if let Some(&e) = ecrans().get(choix - 1) {
        (c.chat_ecran, c.chat_materiel) = (choix, crate::moniteurs::empreinte(&nom(e)));
    }
}

/// Ce que montre l'image : pose, pose d'avant et son poids, effets de la tenue (et leur instant s'ils bougent).
type Rendu = ((usize, i32), (usize, i32), u32, Option<(bool, bool, bool, f32)>);

struct Fenetre {
    hwnd: HWND,
    dc: HDC,
    image: HBITMAP,
    ancienne: HGDIOBJ,
    bits: *mut u32,
    l: i32,
    h: i32,
    atlas: Atlas,
    chat: Chat,
    place: (i32, i32),
    /// La dernière image donnée à Windows ; None : à refaire.
    rendu: Option<Rendu>,
    moniteur: HMONITOR,
    /// Écran demandé (rang, empreinte), écrans branchés, et le rang trouvé : leurs noms ne sont relus que si cela change.
    branches: ((usize, u64), Vec<(HMONITOR, RECT)>, Option<usize>),
    cadre: RECT,
    zone: RECT,
    options: u32,
    // saisie à la souris
    appui: Option<POINT>,
    traine: bool,
    clics: Clics,
}

impl Fenetre {
    unsafe fn nouvelle_image(&mut self) {
        if !self.image.is_invalid() {
            SelectObject(self.dc, self.ancienne);
            let _ = DeleteObject(self.image.into());
        }
        (self.l, self.h) = (self.atlas.largeur(), self.atlas.hauteur());
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: self.l, biHeight: -self.h, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        self.image = CreateDIBSection(Some(self.dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap_or_default();
        self.bits = bits.cast();
        self.ancienne = SelectObject(self.dc, self.image.into());
        self.chat.change = true;
        self.rendu = None;
    }

    unsafe fn lire_moniteur(&mut self) {
        let choix = ((self.options >> 16) & 0xff) as usize; // le thème occupe l'octet suivant
        let demande = (choix, MATERIEL.load(SeqCst));
        let liste = if choix == 0 { Vec::new() } else { crate::list_monitors() };
        // Introuvable (Windows tarde parfois à le nommer) : redemandé à chaque passage.
        if self.branches.2.is_none() || self.branches.0 != demande || self.branches.1 != liste {
            self.branches = (demande, liste, rang_branche(demande.0, demande.1));
        }
        self.moniteur = match self.branches.2.and_then(|i| self.branches.1.get(i)) {
            Some(m) => m.0,
            None => MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY),
        };
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(self.moniteur, &mut mi).as_bool() {
            (self.cadre, self.zone) = (mi.rcMonitor, mi.rcWork);
        }
    }

    unsafe fn echelle(&self) -> f32 {
        let (mut x, mut y) = (96u32, 96u32);
        let _ = GetDpiForMonitor(self.moniteur, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        0.62 * TAILLES[((self.options >> 8) & 0xff).min(3) as usize] as f32 / 100.0 * x as f32 / 96.0
    }

    unsafe fn entrees(&self) -> Entrees {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let mut dernier = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        let inactif = if GetLastInputInfo(&mut dernier).as_bool() { (GetTickCount64() as u32).wrapping_sub(dernier.dwTime) as f32 / 1000.0 } else { 0.0 };
        let (rx, ry) = (p.x - self.place.0, p.y - self.place.1);
        let dessus = self.options & 4 == 0 && !self.bits.is_null() && rx >= 0 && ry >= 0 && rx < self.l && ry < self.h && (*self.bits.add((ry * self.l + rx) as usize) >> 24) > 40;
        let sol = if self.zone.bottom < self.cadre.bottom { self.zone.bottom as f32 + 2.0 } else { self.cadre.bottom as f32 - 1.0 };
        Entrees {
            curseur: (p.x as f32, p.y as f32),
            curseur_ici: PtInRect(&self.cadre, p).as_bool(),
            dessus,
            bouton: GetAsyncKeyState(i32::from(VK_LBUTTON.0)) < 0 || GetAsyncKeyState(i32::from(VK_RBUTTON.0)) < 0,
            inactif,
            zone: (self.zone.left as f32, self.zone.top as f32, self.zone.right as f32, self.zone.bottom as f32),
            sol,
        }
    }

    fn coin(&self) -> (i32, i32) {
        (self.chat.x.round() as i32 - self.atlas.demi, self.chat.y.round() as i32 + self.atlas.haut)
    }

    /// La même image ailleurs : Windows la garde, rien n'est recopié.
    unsafe fn deplacer(&mut self) {
        if self.coin() != self.place {
            self.place = self.coin();
            let _ = SetWindowPos(self.hwnd, None, self.place.0, self.place.1, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSENDCHANGING);
        }
    }

    unsafe fn presenter(&mut self) {
        if self.bits.is_null() {
            return;
        }
        let f = self.chat.fondu;
        let poids = if f > 0.0 { (f * f * (3.0 - 2.0 * f) * 256.0) as u32 } else { 0 };
        let pose = (self.chat.ligne.max(0) as usize * 8 + self.chat.col.max(0) as usize, self.chat.sens);
        let avant = (self.chat.avant.0.max(0) as usize * 8 + self.chat.avant.1.max(0) as usize, self.chat.avant.2);
        let (vol, sommeil) = (self.chat.etat == Etat::Vol, self.chat.etat == Etat::Sommeil);
        let pousse = vol && !self.chat.en_elan();
        let effets = ((vol || sommeil) && self.options & 8 != 0 && capacite())
            .then(|| (vol, pousse, sommeil, if pousse || sommeil { self.chat.horloge } else { 0.0 }));
        let rendu = (pose, if poids > 0 { avant } else { pose }, poids, effets);
        if self.rendu == Some(rendu) {
            return self.deplacer();
        }
        let dst = std::slice::from_raw_parts_mut(self.bits, (self.l * self.h) as usize);
        self.atlas.composer(dst, pose, avant, poids);
        if let Some((vol, pousse, sommeil, t)) = effets {
            let m = tenue::Moment { sens: pose.1, vol, pousse, sommeil, t };
            tenue::dessiner(dst, self.l, self.atlas.demi, -self.atlas.haut, self.atlas.echelle, &m);
        }
        self.place = self.coin();
        let pos = POINT { x: self.place.0, y: self.place.1 };
        let taille = SIZE { cx: self.l, cy: self.h };
        let melange = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let fait = UpdateLayeredWindow(self.hwnd, None, Some(&pos), Some(&taille), Some(self.dc), Some(&POINT::default()), COLORREF(0), Some(&melange), ULW_ALPHA);
        self.rendu = fait.is_ok().then_some(rendu);
    }

    /// Un pas du chat, puis l'image ou la place qui a changé.
    unsafe fn avancer(&mut self, e: &Entrees, dt: f32) {
        self.chat.avancer(e, dt);
        if self.chat.change || self.rendu.is_none() || self.traine {
            self.presenter();
        } else {
            self.deplacer();
        }
    }

    /// Un plein écran sur l'écran du chat, au premier plan ou non (le clavier peut être sur un autre écran).
    unsafe fn plein_ecran(&self) -> bool {
        let mut e = (self.cadre, false);
        let _ = EnumWindows(Some(plein_ecran_cb), LPARAM(&mut e as *mut _ as isize));
        e.1 || self.plein_ecran_devant()
    }

    unsafe fn plein_ecran_devant(&self) -> bool {
        let fg = GetForegroundWindow();
        if fg.is_invalid() || fg == self.hwnd || fg == GetShellWindow() || !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
            return false;
        }
        let mut nom = [0u16; 64];
        let n = GetClassNameW(fg, &mut nom) as usize;
        let classe = String::from_utf16_lossy(&nom[..n]);
        if classe == "Progman" || classe == "WorkerW" || classe.starts_with("Shell_") || MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) != self.moniteur {
            return false;
        }
        let mut r = RECT::default();
        let _ = GetWindowRect(fg, &mut r);
        let couvre = crate::couvre(&r, &self.cadre);
        if couvre && GetWindowLongW(fg, GWL_STYLE) as u32 & WS_CAPTION.0 != WS_CAPTION.0 {
            return true;
        }
        matches!(SHQueryUserNotificationState(), Ok(q) if q == QUNS_RUNNING_D3D_FULL_SCREEN || q == QUNS_PRESENTATION_MODE || (q == QUNS_BUSY && couvre))
    }

    fn style(&self) {
        unsafe {
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let t = WS_EX_TRANSPARENT.0 as isize;
            let voulu = if self.options & 4 != 0 { ex | t } else { ex & !t };
            if voulu != ex {
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, voulu);
            }
        }
    }
}

/// Cherche une fenêtre sans titre qui couvre l'écran : une fenêtre seulement agrandie garde le chat.
unsafe extern "system" fn plein_ecran_cb(f: HWND, l: LPARAM) -> BOOL {
    let e = &mut *(l.0 as *mut (RECT, bool));
    let mut r = RECT::default();
    e.1 = IsWindowVisible(f).as_bool()
        && !IsIconic(f).as_bool()
        && GetWindowRect(f, &mut r).is_ok()
        && crate::couvre(&r, &e.0)
        && GetWindowLongW(f, GWL_STYLE) as u32 & WS_CAPTION.0 != WS_CAPTION.0
        && crate::cache_le_bureau(f);
    (!e.1).into()
}

thread_local! {
    static MOI: std::cell::RefCell<Option<Box<Fenetre>>> = const { std::cell::RefCell::new(None) };
}

fn avec<R>(f: impl FnOnce(&mut Fenetre) -> R) -> Option<R> {
    MOI.with(|m| m.try_borrow_mut().ok().and_then(|mut m| m.as_mut().map(|x| f(x))))
}

/// Minuterie du clic simple, le temps d'un double-clic.
const CLIC_SIMPLE: usize = 1;

/// Un message sans contenu à la fenêtre principale.
unsafe fn prevenir(message: u32) {
    let principale = HWND(PRINCIPALE.load(SeqCst) as *mut core::ffi::c_void);
    let _ = PostMessageW(Some(principale), message, WPARAM(0), LPARAM(0));
}

unsafe extern "system" fn procedure(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            if let Ok(c) = LoadCursorW(None, IDC_HAND) {
                SetCursor(Some(c));
            }
            return LRESULT(1);
        }
        WM_LBUTTONDOWN => {
            SetCapture(h);
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let _ = KillTimer(Some(h), CLIC_SIMPLE);
            avec(|f| {
                (f.appui, f.traine) = (Some(p), false);
                f.clics.appui(GetMessageTime() as u32, p.x, p.y, GetDoubleClickTime());
            });
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            avec(|f| {
                let Some(a) = f.appui else { return };
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                if !f.traine {
                    if (p.x - a.x).abs() + (p.y - a.y).abs() < 6 {
                        return;
                    }
                    f.traine = true;
                    f.chat.saisir(a.x as f32, a.y as f32);
                }
                let e = f.entrees();
                f.chat.trainer(&e, p.x as f32, p.y as f32);
                f.presenter();
            });
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            // État lu avant ReleaseCapture, qui envoie WM_CAPTURECHANGED immédiatement.
            let etat = avec(|f| (f.appui.take().is_some(), std::mem::take(&mut f.traine)));
            let _ = ReleaseCapture();
            avec(|f| {
                let e = f.entrees();
                match etat {
                    Some((_, true)) => {
                        f.clics.relache(true);
                        f.chat.lacher(&e);
                    }
                    Some((true, false)) if f.clics.relache(false) == Geste::Double => prevenir(crate::agent::WM_AGENT),
                    Some((true, false)) => {
                        // Le chat attend de savoir si un second clic arrive : un bond l'enlèverait de sous le curseur.
                        SetTimer(Some(h), CLIC_SIMPLE, GetDoubleClickTime(), None);
                    }
                    _ => {}
                }
            });
            return LRESULT(0);
        }
        WM_TIMER if wp.0 == CLIC_SIMPLE => {
            let _ = KillTimer(Some(h), CLIC_SIMPLE);
            avec(|f| {
                let e = f.entrees();
                f.chat.cliquer(&e);
            });
            // Ouvre la question, si l'IA connectée est allumée.
            prevenir(crate::question::WM_QUESTION);
            return LRESULT(0);
        }
        WM_CAPTURECHANGED => {
            avec(|f| {
                if f.appui.is_some() {
                    f.clics.relache(true);
                }
                if std::mem::take(&mut f.traine) {
                    let e = f.entrees();
                    f.chat.lacher(&e);
                }
                f.appui = None;
            });
            return LRESULT(0);
        }
        WM_RBUTTONUP => {
            let c = avec(|f| f.options).unwrap_or(0);
            let mut cfg = Config::DEFAULT;
            cfg.chat = true;
            (cfg.chat_poursuite, cfg.chat_sol, cfg.chat_discret, cfg.chat_collier) = (c & 1 != 0, c & 2 != 0, c & 4 != 0, c & 8 != 0);
            cfg.chat_taille = ((c >> 8) & 0xff) as usize;
            (cfg.chat_ecran, cfg.chat_materiel) = (((c >> 16) & 0xff) as usize, MATERIEL.load(SeqCst));
            if let Some(m) = menu(&cfg) {
                let _ = InsertMenuW(m, 0, MF_BYPOSITION | MF_STRING, CMD_AGENT as usize, &HSTRING::from(crate::langue::tr("Open my AI", "Ouvrir mon IA")));
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                let _ = SetForegroundWindow(h);
                let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, p.x, p.y, None, h, None).0 as u32;
                let _ = DestroyMenu(m);
                if id != 0 {
                    let principale = HWND(PRINCIPALE.load(SeqCst) as *mut core::ffi::c_void);
                    let _ = PostMessageW(Some(principale), WM_CHAT, WPARAM(id as usize), LPARAM(0));
                }
            }
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(h, msg, wp, lp)
}

unsafe fn boucle() {
    let Some(mut blob) = lire_images(OPTIONS.load(SeqCst) & 8 != 0) else { return };
    let Ok(module) = GetModuleHandleW(None) else { return };
    let inst: HINSTANCE = module.into();
    let wc = WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: inst, lpszClassName: crate::nom::CHAT, ..Default::default() };
    RegisterClassW(&wc);
    let Ok(hwnd) = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, wc.lpszClassName, crate::nom::CHAT_TITRE, WS_POPUP, 0, 0, 1, 1, None, None, Some(inst), None) else { return };

    let options = OPTIONS.load(SeqCst);
    let Some(a) = Atlas::charger(&blob, 0.62) else { return };
    let chat = Chat::nouveau(&a, GetTickCount64() as u32);
    let mut f = Box::new(Fenetre {
        hwnd, dc: CreateCompatibleDC(None), image: HBITMAP::default(), ancienne: HGDIOBJ::default(), bits: std::ptr::null_mut(),
        l: 0, h: 0, atlas: a, chat, place: (0, 0), rendu: None, moniteur: HMONITOR::default(), branches: ((0, 0), Vec::new(), None), cadre: RECT::default(), zone: RECT::default(),
        options: u32::MAX, appui: None, traine: false, clics: Clics::nouveau(),
    });
    f.options = options;
    f.lire_moniteur();
    MOI.with(|m| *m.borrow_mut() = Some(f));

    let minuteur = CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0)
        .or_else(|_| CreateWaitableTimerExW(None, None, 0, TIMER_ALL_ACCESS.0));
    let Ok(minuteur) = minuteur else { return };
    let armer = |ms: u32| {
        let echeance = -i64::from(ms) * 10_000;
        let _ = SetWaitableTimer(minuteur, &echeance, 0, None, None, false);
    };
    armer(1);

    let mut dernier = Instant::now();
    let mut lent = 0u64;
    let mut cache = true;
    let mut echelle = 0.0f32;
    'fil: loop {
        let r = MsgWaitForMultipleObjects(Some(&[minuteur]), false, INFINITE, QS_ALLINPUT);
        if r == WAIT_OBJECT_0 {
            if !ACTIF.load(SeqCst) {
                break;
            }
            let suivant = avec(|f| {
                let ms = GetTickCount64();
                let options = OPTIONS.load(SeqCst);
                let change = options != f.options;
                if change || ms - lent >= 500 {
                    lent = ms;
                    if change && (options & 24 != f.options & 24 || options >> 24 != f.options >> 24) {
                        if let Some(b) = lire_images(options & 8 != 0) {
                            blob = b;
                            echelle = 0.0;
                        }
                    }
                    f.options = options;
                    let cadre_avant = f.cadre;
                    f.lire_moniteur();
                    f.style();
                    f.chat.poursuit_toujours = options & 1 != 0;
                    let sol_nouveau = options & 2 != 0 && !f.chat.au_sol;
                    f.chat.au_sol = options & 2 != 0;
                    f.chat.tenue = options & 8 != 0 && capacite();
                    let s = f.echelle();
                    if (s - echelle).abs() > 0.001 {
                        if let Some(a) = Atlas::charger(&blob, s) {
                            echelle = s;
                            f.atlas = a;
                            f.chat.echelle(&f.atlas);
                            f.nouvelle_image();
                        }
                    }
                    // Un autre écran (choisi, débranché, rebranché ou déplacé) où il n'est pas : il y prend sa place.
                    let pieds = POINT { x: f.chat.x as i32, y: f.chat.y as i32 - 1 };
                    if f.chat.x == 0.0 || (f.cadre != cadre_avant && !PtInRect(&f.cadre, pieds).as_bool()) {
                        let x = (f.zone.right as f32 - 260.0).max(f.zone.left as f32);
                        let y = f.entrees().sol;
                        f.chat.poser_a(x, y);
                    }
                    if sol_nouveau {
                        let e = f.entrees();
                        f.chat.ordonner(Ordre::Descendre, &e);
                    }
                    let plein = f.plein_ecran();
                    if plein != cache {
                        cache = plein;
                        if plein {
                            let _ = ShowWindow(f.hwnd, SW_HIDE);
                        } else {
                            f.rendu = None;
                            f.presenter();
                            let _ = ShowWindow(f.hwnd, SW_SHOWNOACTIVATE);
                        }
                    }
                    if !cache {
                        let _ = SetWindowPos(f.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                    }
                }
                let dt = dernier.elapsed().as_secs_f32();
                dernier = Instant::now();
                if cache {
                    return 500;
                }
                let e = f.entrees();
                match ORDRE.swap(0, SeqCst) {
                    CMD_VENIR => f.chat.ordonner(Ordre::Venir, &e),
                    CMD_JOUER => f.chat.ordonner(Ordre::Jouer, &e),
                    CMD_ETIRER => f.chat.ordonner(Ordre::Etirer, &e),
                    CMD_DORMIR => f.chat.ordonner(Ordre::Dormir, &e),
                    CMD_SPECIAL => f.chat.ordonner(Ordre::Special, &e),
                    _ => {}
                }
                if change {
                    f.rendu = None;
                }
                f.avancer(&e, dt);
                // Animations figées : le chat ne bouge plus qu'une fois par seconde.
                if crate::economie::en_calme() && !f.traine { return 1000 }
                if f.chat.etat == Etat::Porte { 33 } else { f.chat.attente_ms }
            });
            armer(suivant.unwrap_or(50));
        }
        let etat = || avec(|f| f.chat.etat);
        let avant = etat();
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            if msg.message == WM_QUIT {
                break 'fil;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // Un clic le réveille : sans attendre la fin de la pose du dormeur.
        if etat() != avant {
            armer(1);
        }
    }
    if let Some(f) = MOI.with(|m| m.borrow_mut().take()) {
        SelectObject(f.dc, f.ancienne);
        let _ = DeleteObject(f.image.into());
        let _ = DeleteDC(f.dc);
        let _ = DestroyWindow(f.hwnd);
    }
    let _ = CloseHandle(minuteur);
}

#[cfg(test)]
mod tests {
    use super::{source, Source::*};
    use super::*;

    #[test]
    fn son_animal_avant_le_chat_livre() {
        // (tenue, animal du thème, animal de base, costume livré)
        assert_eq!(source(true, true, true, true), Sien);
        assert_eq!(source(true, false, true, true), Base);
        assert_eq!(source(true, false, false, true), Costume);
        assert_eq!(source(true, false, false, false), Livre);
        assert_eq!(source(true, true, false, true), Sien);
    }

    #[test]
    fn sans_tenue_aucun_costume() {
        // L'animal de base reste le sien ; un animal fait pour un thème est costumé, il ne s'affiche pas.
        assert_eq!(source(false, true, true, true), Base);
        assert_eq!(source(false, false, true, false), Base);
        assert_eq!(source(false, true, false, true), Livre);
        assert_eq!(source(false, false, false, true), Livre);
    }

    /// Une heure de la vie du chat, sans attendre, dans une vraie petite fenêtre : durée d'un passage par action.
    /// `cargo test --release cout_du_compagnon -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn cout_du_compagnon() {
        unsafe {
            // Avec le jetpack, l'action la plus lourde.
            crate::commun::choisir_theme(crate::themes::rang("steampunk").unwrap());
            COSTUME.store(true, SeqCst);
            let blob = std::fs::read(crate::commun::racine().join("images/chat/steampunk.atlas")).unwrap();
            let style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
            let hwnd = CreateWindowExW(style, windows::core::w!("STATIC"), None, WS_POPUP, 0, 0, 1, 1, None, None, None, None).unwrap();
            for ancien in [true, false] {
                tenue::tests::ANCIEN.set(ancien);
                let atlas = Atlas::charger(&blob, 0.62).unwrap();
                let chat = Chat::nouveau(&atlas, 1_234_567);
                let mut f = Fenetre {
                    hwnd, dc: CreateCompatibleDC(None), image: HBITMAP::default(), ancienne: HGDIOBJ::default(), bits: std::ptr::null_mut(),
                    l: 0, h: 0, atlas, chat, place: (0, 0), rendu: None, moniteur: HMONITOR::default(), branches: ((0, 0), Vec::new(), None), cadre: RECT::default(), zone: RECT::default(),
                    options: 8, appui: None, traine: false, clics: Clics::nouveau(),
                };
                f.nouvelle_image();
                f.lire_moniteur();
                f.chat.tenue = true;
                let e = f.entrees();
                f.chat.poser_a((f.zone.left + f.zone.right) as f32 / 2.0, e.sol);
                f.presenter();
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                println!("{} : image de {} x {}", if ancien { "Avant (effets tracés à l'ancienne)" } else { "Après" }, f.l, f.h);
                // Par action : passages, images données à Windows, secondes vécues, temps passé.
                let mut actions: Vec<(Etat, u32, u32, f32, f64)> = Vec::new();
                let mut vecu = 0.0;
                while vecu < 3600.0 {
                    let (etat, dt) = (f.chat.etat, (f.chat.attente_ms as f32 + 0.5) / 1000.0);
                    let debut = Instant::now();
                    // Ni l'absence ni le curseur de ce PC ne doivent changer l'histoire ; les lire compte quand même.
                    let e = Entrees { inactif: 10.0, curseur: (0.0, 0.0), curseur_ici: false, dessus: false, bouton: false, ..f.entrees() };
                    if ancien && f.chat.etat == Etat::Vol {
                        f.rendu = None;
                    }
                    let avant = f.rendu;
                    f.avancer(&e, dt);
                    let duree = debut.elapsed().as_secs_f64();
                    vecu += dt;
                    if !actions.iter().any(|a| a.0 == etat) {
                        actions.push((etat, 0, 0, 0.0, 0.0));
                    }
                    let a = actions.iter_mut().find(|a| a.0 == etat).unwrap();
                    (a.1, a.2, a.3, a.4) = (a.1 + 1, a.2 + u32::from(f.rendu != avant || avant.is_none()), a.3 + dt, a.4 + duree);
                }
                for (etat, n, images, s, t) in actions {
                    println!("  {etat:?} : {:.3} ms par passage, {:.0} passages et {:.0} images par seconde, {:.2} % d'un coeur", t * 1000.0 / f64::from(n), n as f32 / s, images as f32 / s, t * 100.0 / f64::from(s));
                }
                let mut mesurer = |nom: &str, geste: &mut dyn FnMut(&mut Fenetre, i32)| {
                    let debut = Instant::now();
                    (0..500).for_each(|i| geste(&mut f, i));
                    println!("  {nom} : {:.3} ms", debut.elapsed().as_secs_f64() * 2.0);
                };
                mesurer("lire curseur et clavier", &mut |f, _| drop(f.entrees()));
                mesurer("déplacer seulement", &mut |f, i| {
                    f.chat.x = 500.0 + (i % 200) as f32;
                    f.deplacer();
                });
                mesurer("même image redonnée", &mut |f, _| {
                    f.rendu = None;
                    f.presenter();
                });
                mesurer("écran et plein écran (deux fois par seconde)", &mut |f, _| {
                    f.lire_moniteur();
                    f.plein_ecran();
                });
                SelectObject(f.dc, f.ancienne);
                let _ = DeleteObject(f.image.into());
                let _ = DeleteDC(f.dc);
            }
            tenue::tests::ANCIEN.set(false);
            let _ = DestroyWindow(hwnd);
        }
    }
}
