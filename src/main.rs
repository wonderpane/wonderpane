// Hublot : fond d'écran animé en pages (Cerveau, Suivi, Performances), une page par écran.
// Socle : fenêtres du bureau, veille écran par écran, rythme de chaque page, icône.
// Aucune dépendance autre que `windows` (+ `windows-numerics`, déjà tirée par `windows`).
#![windows_subsystem = "windows"]
// Ce que seule la version `perso` utilise reste compilé en public sans bruit.
#![cfg_attr(not(feature = "perso"), allow(dead_code, unused_imports))]

#[cfg(feature = "perso")]
mod actions;
mod accueil;
mod agenda;
mod agent;
mod ambiance;
mod apercu;
#[cfg(feature = "perso")]
mod bourse;
mod cerveau;
mod chat;
mod assistant;
mod astro;
mod atelier;
mod ciel;
mod commun;
mod compagnons;
mod diagnostic;
mod disposition;
mod etoiles;
mod horloge;
mod http;
mod ia;
mod message;
mod question;
mod langue;
mod lieu;
mod lutins;
mod materiel;
mod moniteurs;
mod maj;
mod nouveaute;
mod nom;
mod config;
mod controle;
mod creation;
mod creer_theme;
mod decor;
mod economie;
mod effets;
mod messager;
mod meteo;
mod musique;
mod perso;
mod retirer;
mod scenes;
mod partage;
mod photo;
mod theme_zip;
mod themes;
mod unites;
mod fenetre;
mod fondu;
mod perfs;
#[cfg(feature = "perso")]
mod suivi;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use windows::core::{w, Error, Result, BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{WTSRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ,
};
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, TerminateProcess};
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIN_BALLOONTIMEOUT, NIN_BALLOONUSERCLICK, NOTIFYICONDATAW,
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use cerveau::{Cfg, Sim, View, FPSS};
use langue::tr;
#[cfg(feature = "perso")]
use config::ACTIONS;
use config::{Config, HORLOGE, ATELIER, CIEL, MUSIQUE, ALTERNANCES, AUCUNE, CERVEAU, PERFS, PERF_PERIODES, SUIVI};

pub const DATA: &str = include_str!("graphe.txt");
const WM_WTSSESSION_CHANGE: u32 = 0x02B1;
const TIMER_ID: usize = 1;
const PAUSE_MS: u32 = 1000;
const WM_TRAY: u32 = WM_APP + 1;
static TB_MSG: AtomicU32 = AtomicU32::new(0);
/// Relancé par l'utilisateur alors qu'il tourne déjà : la copie en place ouvre ses réglages.
static MONTRER: AtomicU32 = AtomicU32::new(0);
static SEL: AtomicI32 = AtomicI32::new(0);

// ---------------------------------------------------------------- heure locale (kernel32, sans dépendance)

#[repr(C)]
#[derive(Default, Clone, Copy, PartialEq)]
pub struct SysTime {
    pub year: u16,
    pub month: u16,
    pub day_of_week: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub milliseconds: u16,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetLocalTime(lp_system_time: *mut SysTime);
}

pub fn heure_locale() -> SysTime {
    let mut st = SysTime::default();
    unsafe { GetLocalTime(&mut st) };
    st
}

// ---------------------------------------------------------------- démarrage avec Windows

const RUNKEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

pub unsafe fn autostart_get() -> bool {
    let mut k = HKEY(std::ptr::null_mut());
    if RegOpenKeyExW(HKEY_CURRENT_USER, RUNKEY, None, KEY_QUERY_VALUE, &mut k).is_err() {
        return false;
    }
    let r = RegQueryValueExW(k, nom::TITRE, None, None, None, None);
    let _ = RegCloseKey(k);
    r.is_ok()
}

/// L'entrée de démarrage de l'ancien nom est remplacée par la nouvelle.
#[cfg(feature = "perso")]
unsafe fn reprendre_demarrage() {
    let mut k = HKEY(std::ptr::null_mut());
    if RegOpenKeyExW(HKEY_CURRENT_USER, RUNKEY, None, KEY_QUERY_VALUE | KEY_SET_VALUE, &mut k).is_err() {
        return;
    }
    let ancien = w!("FondGraphe");
    if RegQueryValueExW(k, ancien, None, None, None, None).is_ok() {
        autostart_set(true);
        let _ = RegDeleteValueW(k, ancien);
    }
    let _ = RegCloseKey(k);
}

pub unsafe fn autostart_set(on: bool) {
    // Un profil d'essai ne touche jamais au démarrage de Windows.
    if config::profil().is_some() {
        return;
    }
    // Un choix fait à la main remplace celui gardé par une désinstallation.
    if let Some(d) = config::dossier() {
        let _ = std::fs::remove_file(d.join(retirer::TEMOIN));
    }
    if on {
        if let Ok(exe) = std::env::current_exe() {
            autostart_vers(Some(&exe));
        }
    } else {
        autostart_vers(None);
    }
}

/// L'entrée de démarrage vise-t-elle ce programme, et non une autre copie ? Un chemin qui n'existe plus ne sert à personne.
pub unsafe fn autostart_vise(exe: &std::path::Path) -> bool {
    let (mut t, mut n) = ([0u16; 4096], 8192);
    if config::profil().is_some() || RegGetValueW(HKEY_CURRENT_USER, RUNKEY, nom::TITRE, RRF_RT_REG_SZ, None, Some(t.as_mut_ptr() as *mut _), Some(&mut n)).is_err() {
        return false;
    }
    let commande = String::from_utf16_lossy(&t[..(n as usize / 2).saturating_sub(1)]);
    let cible = std::path::Path::new(programme_de(&commande));
    maj::installation::meme(cible, exe) || !cible.exists()
}

/// `"C:\dossier\programme.exe" --demarrage` : le chemin seul.
fn programme_de(commande: &str) -> &str {
    match commande.strip_prefix('"') {
        Some(c) => c.split('"').next().unwrap_or(c),
        None => commande.strip_suffix("--demarrage").unwrap_or(commande).trim(),
    }
}

/// Le programme que Windows lance à l'ouverture de session. Le setup y met la copie installée à la place d'une copie portable.
pub unsafe fn autostart_vers(exe: Option<&std::path::Path>) {
    let mut k = HKEY(std::ptr::null_mut());
    if RegCreateKeyExW(
        HKEY_CURRENT_USER,
        RUNKEY,
        None,
        PCWSTR::null(),
        REG_OPTION_NON_VOLATILE,
        KEY_SET_VALUE,
        None,
        &mut k,
        None,
    )
    .is_err()
    {
        return;
    }
    if let Some(exe) = exe {
        let cmd = format!("\"{}\" --demarrage", exe.display());
        let mut bytes: Vec<u8> = Vec::new();
        for u in cmd.encode_utf16().chain(std::iter::once(0u16)) {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        let _ = RegSetValueExW(k, nom::TITRE, None, REG_SZ, Some(&bytes));
    } else {
        let _ = RegDeleteValueW(k, nom::TITRE);
    }
    let _ = RegCloseKey(k);
}

// ---------------------------------------------------------------- icône de notification et menu court

pub unsafe fn make_icon() -> Result<HICON> {
    // L'icône embarquée dans l'exécutable (images\logo), à la taille de la zone de notification.
    if let Ok(module) = GetModuleHandleW(None) {
        let (l, h) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        if let Ok(ic) = LoadImageW(Some(module.into()), PCWSTR(1 as *const u16), IMAGE_ICON, l, h, LR_DEFAULTCOLOR) {
            return Ok(HICON(ic.0));
        }
    }
    const S: usize = 32;
    let pts: [(f32, f32, f32, [f32; 3]); 5] = [
        (16.0, 16.0, 5.5, [0.91, 0.94, 1.0]),
        (7.0, 8.0, 3.6, [0.32, 0.88, 0.69]),
        (25.0, 7.5, 3.6, [0.65, 0.54, 0.91]),
        (7.5, 25.0, 3.6, [0.88, 0.69, 0.32]),
        (25.0, 24.5, 3.6, [0.88, 0.32, 0.32]),
    ];
    let mut px = vec![0u32; S * S];
    for y in 0..S {
        for x in 0..S {
            let (mut r, mut g, mut b, mut a) = (0f32, 0f32, 0f32, 0f32);
            for &(cx, cy, rad, c) in &pts {
                let d2 = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)) / (rad * rad);
                let i = (-d2 * 1.1).exp();
                r += c[0] * i;
                g += c[1] * i;
                b += c[2] * i;
                a += i;
            }
            let k = a.max(1.0);
            let al = a.min(1.0);
            let q = |v: f32| ((v / k).min(1.0) * 255.0) as u32;
            px[y * S + x] = (((al * 255.0) as u32) << 24) | (q(r) << 16) | (q(g) << 8) | q(b);
        }
    }
    let color = CreateBitmap(S as i32, S as i32, 1, 32, Some(px.as_ptr() as *const core::ffi::c_void));
    let mask_bits = vec![0u8; S / 8 * S];
    let mask = CreateBitmap(S as i32, S as i32, 1, 1, Some(mask_bits.as_ptr() as *const core::ffi::c_void));
    let ii = ICONINFO { fIcon: BOOL(1), xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
    let ic = CreateIconIndirect(&ii);
    let _ = DeleteObject(color.into());
    let _ = DeleteObject(mask.into());
    ic
}

unsafe fn tray_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW::default();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid
}

unsafe fn tray_add(hwnd: HWND) {
    let mut nid = tray_data(hwnd);
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    if let Ok(ic) = make_icon() {
        nid.hIcon = ic;
    }
    for (i, c) in nom::NOM.encode_utf16().enumerate().take(127) {
        nid.szTip[i] = c;
    }
    let _ = Shell_NotifyIconW(NIM_ADD, &nid);
}

unsafe fn tray_remove(hwnd: HWND) {
    let nid = tray_data(hwnd);
    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
}

/// Le survol de l'icône dit qu'une version attend : utile quand les notifications de Windows sont coupées.
unsafe fn tray_survol(hwnd: HWND) {
    static DIT: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    let nom = nom::NOM;
    let texte = match maj::etat().offre {
        Some(o) if langue::anglais() => format!("{nom}: update to {} available", o.version),
        Some(o) => format!("{nom} : mise à jour {} disponible", o.version),
        None => nom.to_string(),
    };
    let Ok(mut dit) = DIT.lock() else { return };
    if *dit == texte {
        return;
    }
    let mut nid = tray_data(hwnd);
    nid.uFlags = NIF_TIP;
    for (i, c) in texte.encode_utf16().enumerate().take(127) {
        nid.szTip[i] = c;
    }
    if Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool() {
        *dit = texte;
    }
}

/// Premier identifiant des actions du portefeuille dans le menu.
#[cfg(feature = "perso")]
const MENU_PORTEFEUILLE: usize = 900;

unsafe fn show_menu(hwnd: HWND) {
    let Ok(menu) = CreatePopupMenu() else { return };
    let pause = if en_pause() { tr("Resume", "Reprendre") } else { "Pause" };
    if let Some(o) = maj::etat().offre {
        let ligne = if langue::anglais() { format!("Update to {}", o.version) } else { format!("Mettre à jour vers {}", o.version) };
        let _ = AppendMenuW(menu, MF_STRING, 5, &HSTRING::from(ligne));
    }
    let _ = AppendMenuW(menu, MF_STRING, 1, &HSTRING::from(tr("Settings", "Réglages")));
    let _ = AppendMenuW(menu, MF_STRING, chat::CMD_AGENT as usize, &HSTRING::from(tr("Open my AI", "Ouvrir mon IA")));
    let _ = AppendMenuW(menu, MF_STRING, 2, &HSTRING::from(pause));
    let coche = if config().masque { MF_STRING | MF_CHECKED } else { MF_STRING };
    let masquer = if cfg!(feature = "perso") { tr("Hide amounts\tCtrl+Alt+M", "Masquer les montants\tCtrl+Alt+M") } else { tr("Hide names\tCtrl+Alt+M", "Masquer les noms\tCtrl+Alt+M") };
    let _ = AppendMenuW(menu, coche, 4, &HSTRING::from(masquer));
    #[cfg(feature = "perso")]
    if let Ok(sous) = CreatePopupMenu() {
        for (i, nom) in bourse::portefeuille::ACTIONS.iter().enumerate() {
            let _ = AppendMenuW(sous, MF_STRING, MENU_PORTEFEUILLE + i, &windows::core::HSTRING::from(*nom));
        }
        let _ = AppendMenuW(menu, MF_POPUP, sous.0 as usize, w!("Portefeuille"));
    }
    if chat::disponible() {
        if let Some(sous) = chat::menu(&config()) {
            let _ = AppendMenuW(menu, MF_POPUP, sous.0 as usize, w!("Chat"));
        }
    }
    let _ = AppendMenuW(menu, MF_STRING, 3, &HSTRING::from(tr("Quit", "Quitter")));
    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_RIGHTALIGN, pt.x, pt.y, None, hwnd, None).0;
    let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
    let _ = DestroyMenu(menu);
    match cmd {
        1 => fenetre::ouvrir(),
        2 => basculer_pause(),
        3 => PostQuitMessage(0),
        4 => basculer_masque(),
        5 => fenetre::voir_maj(),
        #[cfg(feature = "perso")]
        n if (MENU_PORTEFEUILLE as i32..(MENU_PORTEFEUILLE + bourse::portefeuille::ACTIONS.len()) as i32).contains(&n) => {
            bourse::portefeuille::lancer(n as usize - MENU_PORTEFEUILLE)
        }
        n => commande_chat(n as u32),
    }
}

/// Les options de ce lancement, pour relancer le programme à l'identique.
pub fn options_relance() -> Vec<String> {
    let mut a: Vec<String> = std::env::args().skip(1).filter(|x| x != "--attendre" && x != "--demarrage").collect();
    a.push("--attendre".to_string());
    a
}

pub unsafe fn redemarrer() {
    dbg_redem("ancienne copie : demande de redémarrage reçue");
    if let Ok(exe) = std::env::current_exe() {
        let r = std::process::Command::new(&exe).args(options_relance()).spawn();
        dbg_redem(&format!("ancienne copie : lancement de la nouvelle = {:?}", r.as_ref().map(|c| c.id())));
    }
    let tray = APP.with(|c| c.try_borrow().ok().and_then(|g| g.as_ref().map(|a| a.tray)));
    if let Some(t) = tray {
        tray_remove(t);
    }
    // Arrêt brutal du processus : un arrêt normal peut rester bloqué après une veille (pilote graphique), et garder le verrou.
    let _ = TerminateProcess(GetCurrentProcess(), 0);
    std::process::exit(0);
}

/// Les journaux vont avec les réglages (profil ou `%APPDATA%`), jamais à côté de l'exe.
fn journal(nom: &str, s: &str) {
    use std::io::Write;
    if let Some(d) = config::dossier() {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(d.join(nom)) {
            let _ = writeln!(f, "{s}");
        }
    }
}

fn dbg_redem(s: &str) {
    journal("redemarrage.txt", s);
}

pub fn dbg(s: &str) {
    journal("debug.txt", s);
}

// ---------------------------------------------------------------- état

enum Cible {
    Cerveau(Box<cerveau::Target>),
    #[cfg(feature = "perso")]
    Suivi(Box<suivi::Cible>),
    Perfs(Box<perfs::Cible>),
    #[cfg(feature = "perso")]
    Actions(Box<actions::Cible>),
    Horloge(Box<horloge::Cible>),
    Ciel(Box<ciel::Cible>),
    Musique(Box<musique::Cible>),
    Atelier(Box<atelier::Cible>),
}

impl Drop for Cible {
    /// Avant la cible elle-même : la planche des effets la retiendrait.
    fn drop(&mut self) {
        effets::liberer();
    }
}

impl Cible {
    fn page(&self) -> u8 {
        match self {
            Cible::Cerveau(_) => CERVEAU,
            #[cfg(feature = "perso")]
            Cible::Suivi(_) => SUIVI,
            Cible::Perfs(_) => PERFS,
            #[cfg(feature = "perso")]
            Cible::Actions(_) => ACTIONS,
            Cible::Ciel(_) => CIEL,
            Cible::Musique(_) => MUSIQUE,
            Cible::Atelier(_) => ATELIER,
            Cible::Horloge(_) => HORLOGE,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Regime {
    Arret,
    Eco, // un jeu tourne sur un autre écran : image rare, sans animation
    Normal,
}

struct Screen {
    hwnd: HWND,
    mon: HMONITOR,
    rc: RECT,
    /// Place prise par la barre des tâches (voir moniteurs.rs).
    marges: [f32; 4],
    w: u32,
    h: u32,
    regime: Regime,
    /// Pourquoi ce régime, pour images.csv.
    raison: &'static str,
    sim: usize,
    dernier: Option<Instant>,
    frames: u32,
    /// Valeur de `frames` à la dernière ligne d'images.csv.
    relevees: u32,
    cible: Option<Cible>,
    /// Page et thème de la dernière image montrée (rien après une pause : pas de fondu au retour).
    montree: Option<(u8, usize)>,
    voile: Option<fondu::Voile>,
}

struct Anim {
    sim: Sim,
    dernier: Instant,
}

struct App {
    parent: HWND,
    tray: HWND,
    vault: String,
    cfg: Config,
    screens: Vec<Screen>,
    factory: ID2D1Factory,
    g: Rc<cerveau::Graph>,
    neb: Rc<Vec<u8>>,
    anims: Vec<Anim>,
    last_check: Instant,
    paused: bool,
    locked: bool,
    tick_ms: u32,
    /// Page montrée par chaque écran (elle change quand l'écran alterne).
    affiche: [u8; config::MAX_ECRANS],
    file: messager::File,
    /// Une panne est en cours : Suivi passe devant sur l'écran choisi.
    panne: bool,
    /// De la musique joue : la page Musique passe devant, si l'option est cochée.
    musique: bool,
    /// Un décor se décode dans un autre fil : la minuterie revient vite le chercher.
    attente: bool,
    /// Dernière ligne d'images.csv.
    releve: Instant,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn avec<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

// ---------------------------------------------------------------- interface pour la fenêtre de réglages

pub fn config() -> Config {
    avec(|a| a.cfg).unwrap_or(Config::DEFAULT)
}

pub fn appliquer(c: Config) {
    avec(|a| unsafe {
        let nouveau_theme = c.theme != a.cfg.theme;
        a.cfg = c;
        langue::regler(c.langue);
        unites::regler(c.temperature);
        if nouveau_theme {
            config::choisir_theme(&mut a.cfg, c.theme);
            commun::choisir_theme(c.theme);
            let mut g = (*a.g).clone();
            g.suivre_theme();
            a.g = Rc::new(g);
            for anim in a.anims.iter_mut() {
                anim.sim.g = a.g.clone();
            }
            for s in a.screens.iter_mut() {
                s.cible = None;
            }
        }
        config::enregistrer(&a.cfg);
        chat::regler(&a.cfg, a.tray);
        a.synchroniser(true);
        // Sans attendre la minuterie (jusqu'à 2 s quand un jeu tourne).
        a.dessiner();
    });
}

/// Rectangles des écrans, de gauche à droite.
pub fn ecrans() -> Vec<RECT> {
    avec(|a| a.screens.iter().map(|s| s.rc).collect()).unwrap_or_default()
}

/// Pour chaque écran, de gauche à droite : est-ce l'écran principal ?
pub fn principaux() -> Vec<bool> {
    let principal = unsafe { primary_monitor().0 };
    avec(|a| a.screens.iter().map(|s| s.mon == principal).collect()).unwrap_or_default()
}

/// Rectangle et page montrée de chaque écran.
pub fn vues() -> Vec<(RECT, u8)> {
    avec(|a| a.screens.iter().enumerate().map(|(i, s)| (s.rc, a.page(i))).collect()).unwrap_or_default()
}

/// Le diagnostic à copier.
pub fn diagnostic() -> String {
    avec(|a| unsafe {
        let e: Vec<(HMONITOR, RECT, u8)> = a.screens.iter().enumerate().map(|(i, s)| (s.mon, s.rc, a.page(i))).collect();
        diagnostic::texte(&a.cfg, &e)
    })
    .unwrap_or_default()
}

/// Arrêt immédiat, sans rien enregistrer.
pub unsafe fn arreter() {
    if let Some(t) = avec(|a| a.tray) {
        tray_remove(t);
    }
    let _ = TerminateProcess(GetCurrentProcess(), 0);
}

pub fn en_pause() -> bool {
    avec(|a| a.paused).unwrap_or(false)
}

pub fn basculer_pause() {
    avec(|a| unsafe {
        a.paused = !a.paused;
        a.synchroniser(false);
    });
}

pub fn basculer_masque() {
    let mut c = config();
    c.masque = !c.masque;
    appliquer(c);
}

/// Met une page sur l'écran des pannes (un choix fait à la main, qui tient jusqu'à la scène suivante).
fn ouvrir_page(page: u8) {
    let mut c = config();
    let i = c.panne_ecran.min(ecrans().len().saturating_sub(1));
    (c.ecrans[i].page, c.ecrans[i].alternance) = (Some(page).filter(|&p| config::disponible(p)).unwrap_or(HORLOGE), 0);
    appliquer(c);
}

/// Bouton « Essayer un message ».
pub fn essayer_message() -> bool {
    let tray = avec(|a| a.tray);
    let a = messager::Alerte { cle: "essai".into(), texte: tr("Meow! This is a test message.", "Miaou ! Ceci est un message d'essai.").into(), panne: false, page: SUIVI };
    let montre = tray.map(|t| unsafe { messager::montrer(t, &a) }).unwrap_or(false);
    if montre {
        chat::sursaut();
    }
    montre
}

/// Ouvre l'IA choisie dans « Mon compagnon ».
pub fn ouvrir_agent() {
    if let Some(t) = avec(|a| a.tray) {
        unsafe { agent::ouvrir(t) };
    }
}

fn commande_chat(id: u32) {
    if id == chat::CMD_AGENT {
        ouvrir_agent();
        return;
    }
    if (chat::CMD_ACTIF..=chat::CMD_FIN).contains(&id) {
        let mut c = config();
        if chat::commande(id, &mut c) {
            appliquer(c);
        }
    }
}

pub fn infos_coffre() -> (usize, usize) {
    avec(|a| (a.g.nodes.len(), a.g.edges.len())).unwrap_or((0, 0))
}

/// Le coffre de l'option Obsidian, vide si elle est éteinte.
fn coffre() -> String {
    Some(perso::obsidian()).filter(|o| o.actif).map(|o| o.coffre).unwrap_or_default()
}

/// Le coffre a changé dans les réglages.
pub fn changer_coffre() {
    avec(|a| unsafe {
        a.vault = coffre();
        a.relire();
    });
}

pub fn relire_coffre() {
    avec(|a| unsafe { a.relire() });
}

/// Image de fond d'une page (nom du fichier dans le dossier du thème).
fn decor(page: u8) -> &'static str {
    match page {
        CERVEAU => "cerveau",
        SUIVI => "suivi",
        // L'Horloge a son décor si le thème en donne un, sinon celui du Ciel.
        HORLOGE if commun::courant().image("horloge").is_some() => "horloge",
        CIEL | HORLOGE => "ciel",
        MUSIQUE => "musique",
        ATELIER => "atelier",
        PERFS => "perfs",
        _ => "actions",
    }
}

// ---------------------------------------------------------------- logique

fn mouvement(c: &Cfg) -> Cfg {
    // La fluidité ne change pas l'animation : des écrans qui ne diffèrent que par elle restent synchrones.
    Cfg { fps: 0, ..*c }
}

impl App {
    fn page(&self, i: usize) -> u8 {
        self.affiche[i.min(config::MAX_ECRANS - 1)]
    }

    /// Page à montrer maintenant : la principale, ou à tour de rôle avec celles qui alternent avec elle.
    fn voulue(&self, i: usize) -> u8 {
        if self.panne && self.cfg.panne_suivi && i == self.cfg.panne_ecran.min(self.screens.len().saturating_sub(1)) {
            return SUIVI;
        }
        if self.musique && self.cfg.musique_auto && i == self.cfg.musique_ecran.min(self.screens.len().saturating_sub(1)) {
            return MUSIQUE;
        }
        let e = &self.cfg.ecrans[i];
        if e.page == AUCUNE || e.alternance == 0 {
            return e.page;
        }
        let masque = e.alternance | (1 << e.page);
        let pages: Vec<u8> = (CERVEAU..=HORLOGE).filter(|p| masque & (1 << p) != 0).collect();
        let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let depart = pages.iter().position(|&p| p == e.page).unwrap_or(0);
        pages[(depart + (s / ALTERNANCES[e.alternance_duree]) as usize) % pages.len()]
    }

    /// Réglages Cerveau effectifs d'un écran (luminosité générale comprise).
    fn reglages_cerveau(&self, i: usize) -> Cfg {
        let mut c = self.cfg.ecrans[i.min(config::MAX_ECRANS - 1)].cerveau;
        c.bright = self.cfg.luminosite;
        c
    }

    /// Accorde fenêtres, animations, fils de mesure et minuterie avec les réglages.
    unsafe fn synchroniser(&mut self, redessiner: bool) {
        for i in 0..config::MAX_ECRANS {
            self.affiche[i] = self.voulue(i);
        }
        commun::MASQUE.store(self.cfg.masque, Ordering::Relaxed);
        #[cfg(feature = "perso")]
        {
        actions::TRI.store(self.cfg.actions_tri, Ordering::Relaxed);
        actions::COMPTE.store(self.cfg.actions_compte, Ordering::Relaxed);
        if bourse::EUROS.swap(self.cfg.actions_euros, Ordering::Relaxed) != self.cfg.actions_euros {
            bourse::relire_bientot();
        }
        }
        let mut anciennes: Vec<Option<Anim>> = std::mem::take(&mut self.anims).into_iter().map(Some).collect();
        for i in 0..self.screens.len() {
            let page = self.page(i);
            let _ = ShowWindow(self.screens[i].hwnd, if page == AUCUNE { SW_HIDE } else { SW_SHOWNOACTIVATE });
            let garde = self.screens[i].cible.as_ref().is_some_and(|c| c.page() == page);
            if !garde {
                self.screens[i].cible = None;
            }
            if redessiner {
                self.screens[i].dernier = None;
            }
            if page != CERVEAU {
                continue;
            }
            let c = self.reglages_cerveau(i);
            let voulu = mouvement(&c);
            if let Some(k) = self.anims.iter().position(|a| mouvement(&a.sim.cfg) == voulu) {
                self.screens[i].sim = k;
                continue;
            }
            // Reprendre l'animation que l'écran montrait, pour ne pas sauter.
            let ancienne = anciennes.get_mut(self.screens[i].sim).and_then(Option::take);
            let anim = match ancienne {
                Some(mut a) => {
                    let o = a.sim.cfg;
                    if (o.style, o.mix_nodes, o.mix_links, o.mix_pulses, o.panorama)
                        != (c.style, c.mix_nodes, c.mix_links, c.mix_pulses, c.panorama)
                    {
                        a.sim.fade = 1.0;
                    }
                    a.sim.cfg = c;
                    a
                }
                None => Anim { sim: Sim::new(c, self.g.clone(), self.neb.clone()), dernier: Instant::now() },
            };
            self.screens[i].sim = self.anims.len();
            self.anims.push(anim);
        }
        let messages = self.cfg.messages && self.cfg.chat;
        // Pannes et messages du chat viennent du suivi : version `perso` seulement.
        let veille = cfg!(feature = "perso") && (messages || self.cfg.panne_suivi);
        #[cfg(feature = "perso")]
        suivi::activer(veille || (0..self.screens.len()).any(|i| self.page(i) == SUIVI));
        messager::activer(veille);
        effets::regler(self.cfg.effets, self.cfg.effets_intensite, self.cfg.effets_essai);
        self.regler_musique();
        if !messages {
            messager::ranger();
        }
        self.regler_mesures();
        self.regler_minuterie();
        if let Some(t) = Instant::now().checked_sub(Duration::from_secs(2)) {
            self.last_check = t;
        }
    }

    /// Tout lire quand la page est vue ; sinon guetter seulement si elle doit venir d'elle-même.
    fn regler_musique(&mut self) {
        let vue = (0..self.screens.len()).any(|i| self.page(i) == MUSIQUE && self.periode(i).is_some());
        let guet = self.cfg.musique_auto && !self.paused && !self.locked;
        musique::activer(if vue { musique::COMPLET } else if guet { musique::GUET } else { musique::ARRET });
        if !guet {
            self.musique = false;
        }
    }

    fn regler_mesures(&self) {
        let vus = || {
            (0..self.screens.len())
                .filter(|&i| self.page(i) == PERFS && self.screens[i].regime != Regime::Arret && !self.paused && !self.locked)
                .map(|i| &self.cfg.ecrans[i])
        };
        let periode = vus().map(|e| PERF_PERIODES[e.perf_periode] * 1000).min();
        perfs::regler(periode.unwrap_or(0), vus().any(|e| e.perf_programmes));
        #[cfg(feature = "perso")]
        bourse::activer((0..self.screens.len()).any(|i| self.page(i) == ACTIONS && self.periode(i).is_some()));
        let visible = |i: usize| self.periode(i).is_some();
        let ciel_vu = |i: usize| self.page(i) == CIEL && visible(i);
        let horloge_vue = |i: usize| self.page(i) == HORLOGE && visible(i);
        agenda::activer((0..self.screens.len()).any(horloge_vue));
        atelier::activer((0..self.screens.len()).any(|i| self.page(i) == ATELIER && visible(i)));
        meteo::activer((0..self.screens.len()).any(|i| visible(i) && (self.cfg.effets || ciel_vu(i) || horloge_vue(i))));
        ciel::activer((0..self.screens.len()).any(|i| ciel_vu(i) && self.cfg.ecrans[i].ciel & ciel::STATION != 0));
    }

    /// Temps entre deux images de l'écran `i`, en millisecondes (None : écran arrêté).
    fn periode(&self, i: usize) -> Option<u32> {
        let s = &self.screens[i];
        if self.paused || self.locked || s.regime == Regime::Arret || self.page(i) == AUCUNE {
            return None;
        }
        let e = &self.cfg.ecrans[i];
        if s.regime == Regime::Eco || economie::en_calme() {
            return Some(2000);
        }
        // Ce qui tombe ou clignote demande au moins 15 images par seconde.
        let meteo_vive = if effets::animes() { 66 } else { u32::MAX };
        let plafond = FPSS[self.cfg.fluidite_max];
        let base = match self.page(i) {
            CERVEAU => 1000 / FPSS[e.cerveau.fps].min(plafond),
            SUIVI => match e.suivi_anim {
                0 => 5000,
                1 => 1000 / 10u32.min(plafond),
                _ => 1000 / 15u32.min(plafond),
            },
            #[cfg(feature = "perso")]
            ACTIONS => 1000 / 15u32.min(plafond),
            HORLOGE => 2000,
            CIEL => 2000,
            MUSIQUE if musique::en_lecture() && e.musique & musique::TOURNE != 0 => 1000 / 15u32.min(plafond),
            MUSIQUE => 1000,
            // Des données qui changent rarement.
            ATELIER if atelier::pret() => 5000,
            ATELIER => 500,
            // Seules les aiguilles bougent entre deux mesures.
            _ => 1000 / 15u32.min(plafond),
        };
        let fondu_en_cours = if s.voile.is_some() { 33 } else { u32::MAX };
        Some(base.min(meteo_vive).min(fondu_en_cours))
    }

    /// Scène à l'heure, pannes et messages du chat : deux fois par seconde.
    unsafe fn automatismes(&mut self) {
        if economie::verifier() {
            self.synchroniser(true);
        }
        if self.cfg.scenes_actives {
            let i = scenes::courante(&self.cfg.scenes, heure_locale().hour as u8);
            if i != self.cfg.scene_appliquee {
                scenes::appliquer(&mut self.cfg, i);
                config::enregistrer(&self.cfg);
                self.synchroniser(true);
            }
        }
        self.regler_musique();
        self.musique = self.cfg.musique_auto && musique::joue();
        let vues = messager::vues();
        let panne = vues.iter().any(|a| a.panne);
        if panne != self.panne {
            self.panne = panne;
            self.synchroniser(true);
        }
        self.file.observer(&vues);
        let libre = self.cfg.messages
            && self.cfg.chat
            && !self.paused
            && !self.locked
            && !busy()
            && !messager::heures_calmes(&self.cfg, heure_locale().hour as u8)
            && !messager::affiche()
            && messager::chat_visible();
        if libre {
            if let Some(a) = self.file.suivant(Instant::now()) {
                if messager::montrer(self.tray, &a) {
                    chat::sursaut();
                }
            }
        }
        self.regler_minuterie();
    }

    unsafe fn regler_minuterie(&mut self) {
        let ms = (0..self.screens.len()).filter_map(|i| self.periode(i)).min().unwrap_or(PAUSE_MS).min(PAUSE_MS);
        // Les mesures arrivent d'un autre fil : on les reprend au plus tard 250 ms après.
        let ms = if (0..self.screens.len()).any(|i| self.page(i) == PERFS && self.periode(i).is_some()) { ms.min(500) } else { ms };
        let ms = if self.attente { ms.min(30) } else { ms };
        if ms != self.tick_ms {
            self.tick_ms = ms;
            SetTimer(Some(self.tray), TIMER_ID, ms, None);
        }
    }

    /// Veille écran par écran : écran couvert par une fenêtre, jeu en plein écran.
    unsafe fn surveiller(&mut self) {
        let mut ecrans: Vec<(HMONITOR, RECT, bool)> = self.screens.iter().map(|s| (s.mon, s.rc, false)).collect();
        let (mut max, mut jeu, mut occupe) = (None, None, None);
        if self.cfg.pause_auto {
            let _ = EnumWindows(Some(couvert_cb), LPARAM(&mut ecrans as *mut _ as isize));
            let fg = premier_plan();
            if let Some(f) = fg {
                if IsZoomed(f).as_bool() {
                    max = Some(MonitorFromWindow(f, MONITOR_DEFAULTTONEAREST));
                }
            }
            occupe = occupation();
            if occupe.is_some() {
                let couvert = |m: &HMONITOR| ecrans.iter().any(|e| e.2 && e.0 .0 == m.0);
                let un_couvert = ecrans.iter().any(|e| e.2);
                jeu = fg.map(|f| MonitorFromWindow(f, MONITOR_DEFAULTTONEAREST)).filter(|m| occupant(occupe == Some("jeu"), couvert(m), un_couvert));
            }
        }
        let mut change = false;
        for i in 0..self.screens.len() {
            let mon = self.screens[i].mon;
            let ici = |m: Option<HMONITOR>| m.map(|m| m.0 == mon.0).unwrap_or(false);
            let (r, raison) = regime(ecrans[i].2 || ici(max), occupe, ici(jeu), self.page(i) == CERVEAU);
            self.screens[i].raison = raison;
            if r != self.screens[i].regime {
                self.screens[i].regime = r;
                if r != Regime::Normal {
                    self.screens[i].montree = None;
                    self.screens[i].voile = None;
                }
                self.screens[i].dernier = None;
                change = true;
            }
        }
        if change {
            self.regler_mesures();
            self.regler_minuterie();
        }
    }

    /// Avec `--profil` seulement : toutes les 5 s, une ligne par écran dans images.csv
    /// (heure; durée en ms; écran; page; images dessinées; raison de la pause).
    fn relever_images(&mut self) {
        let ms = self.releve.elapsed().as_millis();
        if ms < 5000 || config::profil().is_none() {
            return;
        }
        self.releve = Instant::now();
        let t = heure_locale();
        let mut lignes = Vec::new();
        for i in 0..self.screens.len() {
            let (page, s) = (self.page(i), &self.screens[i]);
            let raison = match s.regime {
                _ if self.locked => "verrouillé",
                _ if self.paused => "pause",
                _ if page == AUCUNE => "sans page",
                Regime::Normal if economie::en_calme() => "calme",
                _ => s.raison,
            };
            lignes.push(format!(
                "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03};{ms};{};{};{};{raison}",
                t.year, t.month, t.day, t.hour, t.minute, t.second, t.milliseconds,
                i + 1, config::PAGES[page as usize], s.frames.wrapping_sub(s.relevees)
            ));
            self.screens[i].relevees = self.screens[i].frames;
        }
        journal("images.csv", &lignes.join("\n"));
    }

    fn vue(&self, i: usize) -> View {
        let s = &self.screens[i];
        let pano = |k: usize| self.page(k) == CERVEAU && self.cfg.ecrans[k].cerveau.panorama;
        let mut bornes = None;
        if pano(i) {
            // Groupe d'écrans voisins qui affichent Cerveau en panorama.
            let mut a = i;
            while a > 0 && pano(a - 1) {
                a -= 1;
            }
            let mut b = i;
            while b + 1 < self.screens.len() && pano(b + 1) {
                b += 1;
            }
            if b > a {
                let g = &self.screens[a..=b];
                let min_x = g.iter().map(|s| s.rc.left).min().unwrap_or(0) as f32;
                let min_y = g.iter().map(|s| s.rc.top).min().unwrap_or(0) as f32;
                let max_x = g.iter().map(|s| s.rc.right).max().unwrap_or(1) as f32;
                let max_y = g.iter().map(|s| s.rc.bottom).max().unwrap_or(1) as f32;
                bornes = Some((min_x, min_y, (max_x - min_x).max(1.0), (max_y - min_y).max(1.0)));
            }
        }
        View { rc: s.rc, w: s.w, h: s.h, pano: bornes }
    }

    unsafe fn dessiner(&mut self) {
        let maintenant = Instant::now();
        let marge = Duration::from_millis(u64::from(self.tick_ms / 3).min(30));
        let mut dus = Vec::new();
        for i in 0..self.screens.len() {
            let Some(ms) = self.periode(i) else { continue };
            let neuf = self.page(i) == PERFS && matches!(&self.screens[i].cible, Some(Cible::Perfs(c)) if c.perime())
                || matches!(&self.screens[i].cible, Some(Cible::Atelier(c)) if c.perime());
            let attendu = Duration::from_millis(u64::from(ms));
            if neuf || self.screens[i].dernier.map(|d| maintenant.duration_since(d) + marge >= attendu).unwrap_or(true) {
                dus.push(i);
            }
        }
        // Chaque animation avance une seule fois par image, quel que soit le nombre d'écrans qui la montrent.
        let heure = heure_locale();
        for k in 0..self.anims.len() {
            if !dus.iter().any(|&i| self.page(i) == CERVEAU && self.screens[i].sim == k) {
                continue;
            }
            let a = &mut self.anims[k];
            let dt = maintenant.duration_since(a.dernier).as_secs_f32().min(0.2);
            a.dernier = maintenant;
            a.sim.day_hour = heure.hour as f32 + heure.minute as f32 / 60.0;
            a.sim.step(dt);
        }
        let mut attente = false;
        for i in dus {
            let page = self.page(i);
            // La fenêtre garde son image tant que le décor n'est pas décodé.
            if self.screens[i].cible.is_none() && !commun::preparer_decor(decor(page)) {
                self.screens[i].dernier = None;
                attente = true;
                continue;
            }
            self.screens[i].dernier = Some(maintenant);
            commun::regler_marges(self.screens[i].marges);
            let vue = self.vue(i);
            let theme = self.cfg.theme;
            if self.screens[i].cible.is_none() {
                let s = &mut self.screens[i];
                // La fenêtre montre encore l'ancienne page : la garder pour le fondu.
                if self.cfg.transitions && !economie::en_calme() && s.regime == Regime::Normal && s.montree.is_some_and(|m| m != (page, theme)) {
                    s.voile = fondu::capturer(s.hwnd);
                }
                let s = &self.screens[i];
                let debut = Instant::now();
                let cree = match page {
                    CERVEAU => cerveau::create_target(&self.anims[s.sim].sim, &self.factory, s.hwnd, &vue)
                        .map(|t| Cible::Cerveau(Box::new(t))),
                    #[cfg(feature = "perso")]
                    SUIVI => suivi::Cible::creer(&self.factory, s.hwnd, s.w, s.h).map(|t| Cible::Suivi(Box::new(t))),
                    #[cfg(feature = "perso")]
                    ACTIONS => actions::Cible::creer(&self.factory, s.hwnd, s.w, s.h).map(|t| Cible::Actions(Box::new(t))),
                    HORLOGE => horloge::Cible::creer(&self.factory, s.hwnd, s.w, s.h).map(|t| Cible::Horloge(Box::new(t))),
                    CIEL => ciel::Cible::creer(&self.factory, s.hwnd, s.w, s.h).map(|t| Cible::Ciel(Box::new(t))),
                    MUSIQUE => musique::Cible::creer(&self.factory, s.hwnd, s.w, s.h).map(|t| Cible::Musique(Box::new(t))),
                    ATELIER => atelier::Cible::creer(&self.factory, s.hwnd, s.w, s.h).map(|t| Cible::Atelier(Box::new(t))),
                    _ => perfs::Cible::creer(&self.factory, s.hwnd, s.w, s.h).map(|t| Cible::Perfs(Box::new(t))),
                };
                match cree {
                    Ok(c) => {
                        dbg(&format!("écran {i} : cible Direct2D créée (page {}) en {} ms", config::PAGES[page as usize], debut.elapsed().as_millis()));
                        self.screens[i].cible = Some(c);
                        self.screens[i].montree = Some((page, theme));
                    }
                    Err(e) => dbg(&format!("écran {i} : échec cible Direct2D : {e}")),
                }
            }
            let e = self.cfg.ecrans[i];
            let eco = self.screens[i].regime == Regime::Eco || economie::en_calme();
            let lum = cerveau::BRIGHTS[self.cfg.luminosite];
            let sim = self.screens[i].sim;
            fondu::confier(self.screens[i].voile.take());
            let perdu = match self.screens[i].cible.as_mut() {
                Some(Cible::Cerveau(t)) => cerveau::render(&self.anims[sim].sim, t, &vue),
                #[cfg(feature = "perso")]
                Some(Cible::Suivi(t)) => t.dessiner(if eco { 0 } else { e.suivi_anim }, e.suivi_frise, lum),
                Some(Cible::Perfs(t)) => {
                    t.sombre = e.perf_sombre;
                    t.choix = self.cfg.perfs;
                    t.dessiner(e.perf_programmes, lum)
                }
                #[cfg(feature = "perso")]
                Some(Cible::Actions(t)) => t.dessiner(lum),
                Some(Cible::Horloge(t)) => t.dessiner(lum),
                Some(Cible::Ciel(t)) => t.dessiner(e.ciel, lum),
                Some(Cible::Musique(t)) => t.dessiner(if eco { e.musique & !musique::TOURNE } else { e.musique }, lum),
                Some(Cible::Atelier(t)) => t.dessiner(e.atelier, lum),
                None => continue,
            };
            self.screens[i].voile = fondu::reprendre();
            if self.screens[i].frames < 2 {
                dbg(&format!("écran {i} : image {} dessinée", self.screens[i].frames));
            }
            self.screens[i].frames += 1;
            if perdu {
                self.screens[i].cible = None;
            }
        }
        // Les fondus prêts partent ensemble, décalés de gauche à droite ; la minuterie suit leur début et leur fin.
        let mut nouveaux: Vec<usize> = (0..self.screens.len()).filter(|&i| self.screens[i].voile.as_ref().is_some_and(|v| v.debut.is_none())).collect();
        nouveaux.sort_by_key(|&i| self.screens[i].rc.left);
        for (rang, &i) in nouveaux.iter().enumerate() {
            if let Some(v) = &mut self.screens[i].voile {
                v.debut = Some(Instant::now() + fondu::DECALAGE * rang as u32);
            }
        }
        let mut finis = false;
        for i in 0..self.screens.len() {
            if self.screens[i].voile.as_ref().is_some_and(|v| v.fini()) {
                self.screens[i].voile = None;
                // Une dernière image sans voile.
                self.screens[i].dernier = None;
                finis = true;
            }
        }
        let change = std::mem::replace(&mut self.attente, attente) != attente;
        if finis || change || !nouveaux.is_empty() {
            self.regler_minuterie();
        }
    }

    unsafe fn relire(&mut self) {
        let Some(text) = creation::graph_text(std::path::Path::new(&self.vault)) else {
            dbg("rechargement à chaud : coffre illisible, ignoré");
            return;
        };
        self.g = Rc::new(cerveau::parse(&text));
        self.neb = Rc::new(creation::nebula(&text, sel_de_hasard()));
        self.anims.clear();
        for s in self.screens.iter_mut() {
            s.cible = None;
        }
        self.synchroniser(true);
        dbg(&format!("rechargement terminé : {} notes, {} liens", self.g.nodes.len(), self.g.edges.len()));
    }
}

fn sel_de_hasard() -> u32 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u32).unwrap_or(1)
}

// ---------------------------------------------------------------- mise en veille

/// Ce qui occupe Windows : jeu Direct3D exclusif, plein écran ou présentation.
unsafe fn occupation() -> Option<&'static str> {
    match SHQueryUserNotificationState() {
        Ok(s) if s == QUNS_RUNNING_D3D_FULL_SCREEN => Some("jeu"),
        Ok(s) if s == QUNS_BUSY => Some("plein écran"),
        Ok(s) if s == QUNS_PRESENTATION_MODE => Some("présentation"),
        _ => None,
    }
}

unsafe fn busy() -> bool {
    occupation().is_some()
}

/// La fenêtre au premier plan est-elle ce qui occupe Windows ? Pas si le plein écran est sur un autre écran :
/// Windows signale aussi une vidéo en plein écran sur l'écran principal quand le clavier est ailleurs.
fn occupant(jeu: bool, couvert: bool, un_couvert: bool) -> bool {
    jeu || couvert || !un_couvert
}

/// Le régime d'un écran et sa raison. `ici` : ce qui occupe Windows est sur cet écran.
fn regime(couvert: bool, occupe: Option<&'static str>, ici: bool, cerveau: bool) -> (Regime, &'static str) {
    match occupe {
        Some(o) if ici => (Regime::Arret, o),
        _ if couvert => (Regime::Arret, "couvert"),
        Some(_) if cerveau => (Regime::Arret, "occupé ailleurs"),
        Some(_) => (Regime::Eco, "occupé ailleurs"),
        None => (Regime::Normal, ""),
    }
}

/// Le bureau, la barre des tâches, ou nous. `CoreWindow` : menu Démarrer, recherche, clavier tactile, parfois
/// grands comme l'écran et transparents (une vraie application du Store est dans une `ApplicationFrameWindow`).
unsafe fn bureau(f: HWND) -> bool {
    let mut buf = [0u16; 64];
    let n = (GetClassNameW(f, &mut buf).max(0) as usize).min(64);
    let cls = String::from_utf16_lossy(&buf[..n]);
    matches!(cls.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow" | "HublotWindow" | "WonderpaneWindow")
}

/// Fenêtre au premier plan, si ce n'est ni le bureau, ni la barre des tâches, ni nous.
unsafe fn premier_plan() -> Option<HWND> {
    let fg = GetForegroundWindow();
    (!fg.0.is_null() && !bureau(fg)).then_some(fg)
}

#[link(name = "dwmapi")]
extern "system" {
    fn DwmGetWindowAttribute(f: HWND, attribut: u32, valeur: *mut u32, taille: u32) -> i32;
}

fn couvre(f: &RECT, ecran: &RECT) -> bool {
    f.left <= ecran.left && f.top <= ecran.top && f.right >= ecran.right && f.bottom >= ecran.bottom
}

/// Une fenêtre « à calque » mais pleine, comme celles de beaucoup d'applications Electron.
unsafe fn opaque(f: HWND) -> bool {
    let (mut alpha, mut drapeaux) = (0u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
    GetLayeredWindowAttributes(f, None, Some(&mut alpha), Some(&mut drapeaux)).is_ok() && drapeaux == LWA_ALPHA && alpha == 255
}

/// Un calque (surcouche de jeu, outil de capture) laisse voir le bureau ; une fenêtre d'un autre bureau virtuel
/// ou une application suspendue est « visible » pour Windows, mais masquée (DWMWA_CLOAKED = 14).
unsafe fn cache_le_bureau(f: HWND) -> bool {
    let style = GetWindowLongW(f, GWL_EXSTYLE) as u32;
    let calque = style & (WS_EX_TRANSPARENT.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 || style & WS_EX_LAYERED.0 != 0 && !opaque(f);
    let mut masquee = 0u32;
    let _ = DwmGetWindowAttribute(f, 14, &mut masquee, 4);
    !calque && masquee == 0 && !bureau(f)
}

/// Coche les écrans couverts par une fenêtre agrandie ou en plein écran, même quand le clavier est sur un autre écran.
unsafe extern "system" fn couvert_cb(f: HWND, l: LPARAM) -> BOOL {
    let ecrans = &mut *(l.0 as *mut Vec<(HMONITOR, RECT, bool)>);
    let mut r = RECT::default();
    if !IsWindowVisible(f).as_bool() || IsIconic(f).as_bool() || GetWindowRect(f, &mut r).is_err() {
        return true.into();
    }
    let agrandie = IsZoomed(f).as_bool().then(|| MonitorFromWindow(f, MONITOR_DEFAULTTONEAREST));
    let dessous = |e: &(HMONITOR, RECT, bool)| agrandie.is_some_and(|m| m.0 == e.0 .0) || couvre(&r, &e.1);
    if !ecrans.iter().any(dessous) {
        return true.into();
    }
    if cache_le_bureau(f) {
        for e in ecrans.iter_mut() {
            e.2 |= dessous(e);
        }
    }
    true.into()
}

unsafe fn on_timer() {
    avec(|app| {
        if app.last_check.elapsed().as_millis() >= 500 {
            app.last_check = Instant::now();
            app.surveiller();
            app.automatismes();
            if (0..app.screens.len()).any(|i| app.voulue(i) != app.page(i)) {
                app.synchroniser(true);
            }
        }
        app.dessiner();
        app.relever_images();
    });
}

// ---------------------------------------------------------------- fenêtres / bureau

unsafe extern "system" fn mon_cb(hm: HMONITOR, _hdc: HDC, rc: *mut RECT, lp: LPARAM) -> BOOL {
    let v = &mut *(lp.0 as *mut Vec<(HMONITOR, RECT)>);
    v.push((hm, *rc));
    BOOL(1)
}

pub unsafe fn list_monitors() -> Vec<(HMONITOR, RECT)> {
    let mut list: Vec<(HMONITOR, RECT)> = Vec::new();
    let _ = EnumDisplayMonitors(None, None, Some(mon_cb), LPARAM(&mut list as *mut _ as isize));
    list.sort_by_key(|m| (m.1.left, m.1.top));
    list
}

unsafe fn primary_monitor() -> (HMONITOR, RECT) {
    let hm = MonitorFromWindow(HWND(std::ptr::null_mut()), MONITOR_DEFAULTTOPRIMARY);
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(hm, &mut mi);
    (hm, mi.rcMonitor)
}

unsafe fn chosen_monitors(sel: i32) -> Vec<(HMONITOR, RECT)> {
    let mut all = list_monitors();
    all.truncate(config::MAX_ECRANS);
    if sel < 0 {
        return vec![primary_monitor()];
    }
    if sel >= 1 && (sel as usize) <= all.len() {
        return vec![all[sel as usize - 1]];
    }
    if all.is_empty() {
        return vec![primary_monitor()];
    }
    all
}

unsafe extern "system" fn enum_cb(hwnd: HWND, lp: LPARAM) -> BOOL {
    if FindWindowExW(Some(hwnd), None, w!("SHELLDLL_DefView"), PCWSTR::null()).is_ok() {
        if let Ok(ww) = FindWindowExW(None, Some(hwnd), w!("WorkerW"), PCWSTR::null()) {
            *(lp.0 as *mut HWND) = ww;
        }
    }
    BOOL(1)
}

struct Host {
    parent: HWND,
    defview: Option<HWND>,
}

unsafe fn find_host(mode: &str) -> Result<Host> {
    let progman = FindWindowW(w!("Progman"), PCWSTR::null())?;
    let mut res = 0usize;
    SendMessageTimeoutW(progman, 0x052C, WPARAM(0xD), LPARAM(1), SMTO_NORMAL, 1000, Some(&mut res));
    let mut ww = HWND(std::ptr::null_mut());
    let _ = EnumWindows(Some(enum_cb), LPARAM(&mut ww as *mut HWND as isize));
    if !ww.0.is_null() {
        return Ok(Host { parent: ww, defview: None });
    }
    let wk = FindWindowExW(Some(progman), None, w!("WorkerW"), PCWSTR::null()).ok();
    let dv = FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), PCWSTR::null()).ok();
    match mode {
        "b" => match wk {
            Some(wk) => Ok(Host { parent: wk, defview: None }),
            None => Ok(Host { parent: progman, defview: dv }),
        },
        "c" => Ok(Host { parent: progman, defview: None }),
        _ => Ok(Host { parent: progman, defview: dv }),
    }
}

unsafe fn create_screen(host: &Host, hinst: HINSTANCE, class: PCWSTR, mon: HMONITOR, rc: RECT) -> Result<Screen> {
    let (w, h) = ((rc.right - rc.left) as u32, (rc.bottom - rc.top) as u32);
    let mut pt = POINT { x: rc.left, y: rc.top };
    let _ = ScreenToClient(host.parent, &mut pt);
    let hwnd = CreateWindowExW(
        WS_EX_NOACTIVATE | WS_EX_LAYERED,
        class,
        nom::TITRE,
        WS_CHILD | WS_VISIBLE,
        pt.x,
        pt.y,
        w as i32,
        h as i32,
        Some(host.parent),
        None,
        Some(hinst),
        None,
    )?;
    let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
    if let Some(dv) = host.defview {
        let _ = SetWindowPos(hwnd, Some(dv), pt.x, pt.y, w as i32, h as i32, SWP_NOACTIVATE);
    }
    dbg(&format!("écran : {}x{} en ({},{})", w, h, rc.left, rc.top));
    Ok(Screen { hwnd, mon, rc, marges: moniteurs::marges(mon), w, h, regime: Regime::Normal, raison: "", sim: 0, dernier: None, frames: 0, relevees: 0, cible: None, montree: None, voile: None })
}

unsafe fn relayout(sel: i32) {
    avec(|app| {
        let mons = chosen_monitors(sel);
        if mons.len() != app.screens.len() {
            return;
        }
        // Un écran remplacé par un autre, ou des places échangées : chaque écran garde ses pages.
        let poignees: Vec<HMONITOR> = mons.iter().map(|m| m.0).collect();
        let avant = app.cfg;
        let change = sel == 0 && moniteurs::retrouver(&mut app.cfg, &poignees, true);
        if change {
            ambiance::etendre(&avant, &mut app.cfg, poignees.len());
        }
        for (s, (mon, rc)) in app.screens.iter_mut().zip(mons) {
            s.mon = mon;
            s.marges = moniteurs::marges(mon);
            s.rc = rc;
            s.w = (rc.right - rc.left) as u32;
            s.h = (rc.bottom - rc.top) as u32;
            let mut pt = POINT { x: rc.left, y: rc.top };
            let _ = ScreenToClient(app.parent, &mut pt);
            let _ = SetWindowPos(s.hwnd, None, pt.x, pt.y, s.w as i32, s.h as i32, SWP_NOACTIVATE | SWP_NOZORDER);
            s.cible = None;
            s.dernier = None;
        }
        if change {
            config::enregistrer(&app.cfg);
            chat::regler(&app.cfg, app.tray);
            app.synchroniser(true);
        }
    });
}

const MINUTERIE_ECRANS: usize = 91;
const MINUTERIE_MESSAGES: usize = 92;

/// Après une veille des écrans, Windows peut n'en annoncer qu'une partie, ou déplacer nos fenêtres :
/// on compare régulièrement la disposition réelle à la nôtre.
unsafe fn verifier_ecrans(sel: i32) {
    let mons = chosen_monitors(sel);
    if mons.is_empty() {
        return;
    }
    let (nombre, decale, perdu) = avec(|app| {
        let decale = app.screens.iter().zip(&mons).any(|(s, (mon, rc))| {
            let mut r = RECT::default();
            let _ = GetWindowRect(s.hwnd, &mut r);
            // La barre des tâches a pu changer de côté ou de taille.
            r != *rc || s.rc != *rc || s.marges != moniteurs::marges(*mon)
        });
        (app.screens.len(), decale, app.screens.iter().any(|s| !IsWindow(Some(s.hwnd)).as_bool()))
    })
    .unwrap_or((mons.len(), false, false));
    if perdu {
        // L'Explorateur s'est arrêté et a emporté nos fenêtres. Son annonce (TaskbarCreated) relance d'habitude
        // le programme ; si elle ne vient pas, on repart dès que le bureau est revenu.
        if FindWindowW(w!("Progman"), PCWSTR::null()).is_ok() {
            dbg("fenêtres du bureau perdues, redémarrage");
            redemarrer();
        }
        return;
    }
    if nombre != mons.len() {
        dbg(&format!("écrans : {nombre} -> {}, redémarrage", mons.len()));
        redemarrer();
    } else if decale {
        dbg("écrans déplacés : repositionnement");
        relayout(sel);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg != 0 && msg == TB_MSG.load(Ordering::Relaxed) {
        redemarrer();
        return LRESULT(0);
    }
    if msg != 0 && msg == MONTRER.load(Ordering::Relaxed) {
        fenetre::ouvrir();
        return LRESULT(0);
    }
    match msg {
        WM_TIMER if wp.0 == MINUTERIE_ECRANS => {
            verifier_ecrans(SEL.load(Ordering::Relaxed));
            let c = config();
            maj::tic(c.avis_version, c.versions_essai);
            // Une annonce ne se montre ni en jeu, ni en plein écran, ni session verrouillée, ni par-dessus une fenêtre.
            if !busy() && !avec(|a| a.locked).unwrap_or(true) && accueil::poignee().is_none() && fenetre::poignee().is_none() {
                // Ce qui vient d'être installé d'abord ; « version disponible » attendra son tour.
                if nouveaute::a_dire() {
                    // Après une mise à jour intégrée : pas avant que le relais ait vu cette version démarrer.
                    if !maj::en_attente() {
                        message::annoncer_nouveautes(hwnd);
                    }
                } else if c.avis_version {
                    message::annoncer_maj(hwnd);
                }
            }
            tray_survol(hwnd);
            LRESULT(0)
        }
        WM_TIMER if wp.0 == MINUTERIE_MESSAGES => {
            message::relever(hwnd);
            LRESULT(0)
        }
        question::WM_QUESTION => {
            question::ouvrir(hwnd);
            LRESULT(0)
        }
        agent::WM_AGENT => {
            if wp.0 == 1 { fenetre::ouvrir_agent() } else { agent::ouvrir(hwnd) }
            LRESULT(0)
        }
        ia::WM_REPONSE => {
            question::repondre(hwnd);
            LRESULT(0)
        }
        WM_TIMER => {
            on_timer();
            LRESULT(0)
        }
        messager::WM_ESSAI => {
            essayer_message();
            LRESULT(0)
        }
        messager::WM_OUVRIR => {
            ouvrir_page(wp.0 as u8);
            LRESULT(0)
        }
        chat::WM_CHAT => {
            commande_chat(wp.0 as u32);
            LRESULT(0)
        }
        WM_HOTKEY => {
            basculer_masque();
            LRESULT(0)
        }
        WM_TRAY => {
            match (lp.0 as u32) & 0xFFFF {
                WM_LBUTTONUP => fenetre::ouvrir(),
                WM_RBUTTONUP => show_menu(hwnd),
                NIN_BALLOONUSERCLICK => match message::bulle_finie() {
                    message::Clic::Maj => fenetre::voir_maj(),
                    message::Clic::Notes => fenetre::voir_notes(),
                    message::Clic::Rien => {}
                },
                NIN_BALLOONTIMEOUT => {
                    message::bulle_finie();
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let _ = ValidateRect(Some(hwnd), None);
            LRESULT(0)
        }
        WM_WTSSESSION_CHANGE => {
            if wp.0 == 7 || wp.0 == 8 {
                avec(|a| {
                    a.locked = wp.0 == 7;
                    a.regler_musique();
                    a.regler_mesures();
                    a.regler_minuterie();
                });
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            relayout(SEL.load(Ordering::Relaxed));
            LRESULT(0)
        }
        WM_DESTROY => {
            let is_tray = APP.with(|c| match c.try_borrow() {
                Ok(g) => g.as_ref().map(|a| a.tray == hwnd).unwrap_or(false),
                Err(_) => false,
            });
            if is_tray {
                // Tant que la fenêtre existe : après, Windows ne retrouve plus l'icône.
                tray_remove(hwnd);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    langue::regler(0);
    if config::profil_interdit() {
        let texte = tr(
            "This folder belongs to another program (%APPDATA%\\Hublot). Choose another folder after --profil.",
            "Ce dossier appartient à un autre programme (%APPDATA%\\Hublot). Choisissez un autre dossier après --profil.",
        );
        return Err(Error::new(E_INVALIDARG, texte));
    }
    if let Some(i) = args.iter().position(|a| a == "--apercu") {
        apercu::lancer(&args[i + 1..])?;
        // Sortie directe : les objets COM des fils n'ont pas à être défaits.
        let _ = TerminateProcess(GetCurrentProcess(), 0);
    }
    // `--profil <dossier> --partager <fichier.png>` : l'image de partage, sans ouvrir de fenêtre.
    if let Some(sortie) = arg("--partager").filter(|_| config::profil().is_some()) {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let (cfg, _) = config::charger();
        let vues: Vec<(RECT, u8)> = chosen_monitors(0).iter().enumerate().map(|(i, m)| (m.1, cfg.ecrans[i].page)).collect();
        partage::composer(&vues, cfg.theme, std::path::Path::new(&sortie))?;
        let _ = TerminateProcess(GetCurrentProcess(), 0);
    }
    // Déposer le texte et sortir : la copie qui tourne le ramasse.
    if let Some(t) = arg("--message") {
        let _ = message::deposer(&t);
        return Ok(());
    }
    let sel: i32 = if args.iter().any(|a| a == "--principal") {
        -1
    } else {
        arg("--ecran").and_then(|s| s.parse().ok()).unwrap_or(0)
    };
    SEL.store(sel, Ordering::Relaxed);
    let mode = arg("--mode").unwrap_or_else(|| "b".to_string());
    if args.iter().any(|a| a == "--demarrage") {
        std::thread::sleep(Duration::from_millis(5000));
    }
    let relance = args.iter().any(|a| a == "--attendre");
    if relance {
        dbg_redem("nouvelle copie démarrée, attente de 3 s");
        std::thread::sleep(Duration::from_millis(3000));
    }

    // Une seule instance. Après un redémarrage, on réessaie jusqu'à 15 s le temps que l'ancienne copie disparaisse.
    // Un profil d'essai a son propre verrou : il peut tourner à côté du programme en service.
    let verrou = match config::profil() {
        Some(p) => {
            let h = p.to_string_lossy().to_lowercase().bytes().fold(2166136261u32, |h, b| (h ^ u32::from(b)).wrapping_mul(16777619));
            HSTRING::from(format!("{}.Instance.{h:08x}", nom::NOM))
        }
        None => HSTRING::from_wide(nom::MUTEX.as_wide()),
    };
    // Le message porte le nom du verrou : une copie d'un autre profil ne le reconnaît pas.
    MONTRER.store(RegisterWindowMessageW(&verrou), Ordering::Relaxed);
    let mut _mutex = CreateMutexW(None, false, &verrou)?;
    let mut essais = 0;
    while GetLastError() == ERROR_ALREADY_EXISTS {
        let _ = CloseHandle(_mutex);
        if !relance || essais >= 15 {
            if relance {
                dbg_redem("nouvelle copie : l'ancienne tourne encore, abandon");
            } else if !args.iter().any(|a| a == "--demarrage") {
                let mut f = HWND::default();
                while let Ok(s) = FindWindowExW(None, Some(f), nom::FENETRE, nom::MENU) {
                    f = s;
                    let mut pid = 0;
                    GetWindowThreadProcessId(f, Some(&mut pid));
                    let _ = AllowSetForegroundWindow(pid);
                    let _ = PostMessageW(Some(f), MONTRER.load(Ordering::Relaxed), WPARAM(0), LPARAM(0));
                }
            }
            return Ok(());
        }
        essais += 1;
        std::thread::sleep(Duration::from_secs(1));
        _mutex = CreateMutexW(None, false, &verrou)?;
    }
    if relance {
        dbg_redem("nouvelle copie : verrou obtenu, démarrage");
    }
    if !maj::demarrer() {
        return Ok(());
    }
    maj::installation::suivre();
    // Le relais attend de voir cette version tourner : ni question, ni attente qui passerait pour un échec.
    let essai_maj = maj::en_attente();
    for _ in 0..120 {
        if FindWindowW(w!("Progman"), PCWSTR::null()).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    if let Some(d) = config::dossier() {
        let _ = std::fs::remove_file(d.join("debug.txt"));
    }
    dbg(&format!("démarrage {} (pages), mode {mode}, sélection d'écran {sel}", nouveaute::VERSION));
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);

    config::reprendre_ancien_dossier();
    #[cfg(feature = "perso")]
    {
        if config::profil().is_none() {
            reprendre_demarrage();
        }
        bourse::portefeuille::preparer();
        bourse::demarrer();
    }
    let (mut cfg, existed) = config::charger();
    // Un redémarrage interne (--attendre) garde le thème en cours.
    if cfg.theme_hasard && !args.iter().any(|a| a == "--attendre") {
        let autres: Vec<usize> = themes::liste().into_iter().map(|t| t.0).filter(|&i| i != cfg.theme).collect();
        let autre = autres.get(sel_de_hasard() as usize / 100 % autres.len().max(1)).copied().unwrap_or(cfg.theme);
        config::choisir_theme(&mut cfg, autre);
    }
    langue::regler(cfg.langue);
    unites::regler(cfg.temperature);
    // Un autre fond animé : demander une fois lequel garder.
    match materiel::autre_fond() {
        Some(autre) if !cfg.autre_fond_vu && !essai_maj => {
            if !materiel::choisir_fond(autre, None) {
                return Ok(());
            }
            cfg.autre_fond_vu = true;
        }
        // L'autre n'est plus là : la question se reposera s'il revient.
        None => cfg.autre_fond_vu = false,
        _ => {}
    }
    if !existed {
        accueil::defauts(&mut cfg, &chosen_monitors(sel).iter().map(|m| m.0 == primary_monitor().0).collect::<Vec<_>>());
        materiel::alleger(&mut cfg);
    }
    if sel == 0 {
        let (avant, poignees) = (cfg, chosen_monitors(0).iter().map(|m| m.0).collect::<Vec<_>>());
        if moniteurs::retrouver(&mut cfg, &poignees, existed) {
            ambiance::etendre(&avant, &mut cfg, poignees.len());
        }
    }
    commun::choisir_theme(cfg.theme);
    if !existed {
        autostart_set(true);
    }
    config::enregistrer(&cfg);
    nouveaute::demarrer(existed);
    let t_gen = Instant::now();
    let vault = arg("--coffre").unwrap_or_else(coffre);
    if !essai_maj && args.iter().any(|a| a == "--demarrage" || a == "--attendre") {
        for _ in 0..90 {
            if vault.is_empty() || std::path::Path::new(&vault).is_dir() {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    let text = match creation::graph_text(std::path::Path::new(&vault)) {
        Some(t) => {
            dbg("graphe lu dans le coffre");
            t
        }
        None => {
            dbg("coffre illisible : graphe intégré utilisé");
            DATA.to_string()
        }
    };
    let g = Rc::new(cerveau::parse(&text));
    let neb = Rc::new(creation::nebula(&text, sel_de_hasard()));
    dbg(&format!("génération : {} notes, {} liens, {} ms", g.nodes.len(), g.edges.len(), t_gen.elapsed().as_millis()));

    TB_MSG.store(RegisterWindowMessageW(w!("TaskbarCreated")), Ordering::Relaxed);

    let hinst: HINSTANCE = GetModuleHandleW(None)?.into();
    let class = nom::FENETRE;
    let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst, lpszClassName: class, ..Default::default() };
    RegisterClassW(&wc);

    let tray = CreateWindowExW(WS_EX_TOOLWINDOW, class, nom::MENU, WS_POPUP, 0, 0, 0, 0, None, None, Some(hinst), None)?;

    SetTimer(Some(tray), MINUTERIE_ECRANS, 3000, None);
    SetTimer(Some(tray), MINUTERIE_MESSAGES, 2000, None);
    let host = find_host(&mode)?;
    let mut screens = Vec::new();
    for (mon, rc) in chosen_monitors(sel) {
        screens.push(create_screen(&host, hinst, class, mon, rc)?);
    }

    let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
    let app = App {
        parent: host.parent,
        tray,
        vault,
        cfg,
        screens,
        factory,
        g,
        neb,
        anims: Vec::new(),
        last_check: Instant::now(),
        paused: false,
        locked: false,
        tick_ms: 0,
        affiche: [AUCUNE; config::MAX_ECRANS],
        file: Default::default(),
        panne: false,
        musique: false,
        attente: false,
        releve: Instant::now(),
    };
    APP.with(|c| *c.borrow_mut() = Some(app));
    economie::verifier();
    avec(|a| a.synchroniser(true));

    tray_add(tray);
    chat::regler(&config(), tray);
    let _ = RegisterHotKey(Some(tray), 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, u32::from(b'M'));
    let _ = WTSRegisterSessionNotification(tray, NOTIFY_FOR_THIS_SESSION);
    if !existed {
        // Première installation : ville, thème, pages. L'assistant de l'animal reste dans les réglages.
        accueil::ouvrir();
    } else if args.iter().any(|a| a == "--reglages") {
        fenetre::ouvrir();
    }

    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
        if question::filtrer(&msg) {
            continue;
        }
        fenetre::detourner_molette(&mut msg);
        if [fenetre::poignee(), accueil::poignee()].into_iter().flatten().any(|f| IsDialogMessageW(f, &msg).as_bool()) {
            if msg.message == WM_KEYDOWN {
                fenetre::suivre_focus();
            }
            continue;
        }
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    tray_remove(tray);
    // Sortie directe, comme au redémarrage : en sortie normale, la libération de Direct2D levait l'exception 0x87A.
    let _ = TerminateProcess(GetCurrentProcess(), 0);
    Ok(())
}

fn main() {
    if maj::relais() || maj::installation::traiter() {
        return;
    }
    if let Err(e) = unsafe { run() } {
        // Pendant une mise à jour, l'échec est rendu au relais, qui remet l'ancienne version.
        if maj::en_attente() {
            std::process::exit(1);
        }
        // Un aperçu n'ouvre rien à l'écran, même pour dire qu'il a échoué.
        if std::env::args().any(|a| a == "--apercu") {
            eprintln!("--apercu : {e}");
            std::process::exit(1);
        }
        let msg = HSTRING::from(format!("{}\n{e}{}", tr("Unable to start the wallpaper:", "Impossible de démarrer le fond d'écran :"), maj::secours()));
        unsafe {
            MessageBoxW(None, &msg, nom::TITRE, MB_OK | MB_ICONERROR);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_programme_lance_au_demarrage() {
        assert_eq!(programme_de(r#""D:\mes programmes\W.exe" --demarrage"#), r"D:\mes programmes\W.exe");
        assert_eq!(programme_de(r"D:\mes programmes\W.exe --demarrage"), r"D:\mes programmes\W.exe");
        assert_eq!(programme_de(""), "");
    }

    #[test]
    fn pause_ecran_par_ecran() {
        // Rien : on dessine. Fenêtre agrandie ou plein écran, clavier ailleurs : cet écran seul s'arrête.
        assert!(regime(false, None, false, true) == (Regime::Normal, ""));
        assert!(regime(true, None, false, false) == (Regime::Arret, "couvert"));
        // Un jeu : son écran s'arrête, Cerveau aussi, les autres passent à une image rare.
        assert!(regime(false, Some("jeu"), true, false) == (Regime::Arret, "jeu"));
        assert!(regime(false, Some("jeu"), false, true).0 == Regime::Arret);
        assert!(regime(false, Some("jeu"), false, false).0 == Regime::Eco);
        assert!(regime(true, Some("jeu"), false, false).0 == Regime::Arret);
        // Vidéo en plein écran ailleurs, petite fenêtre au premier plan ici : cet écran n'est pas arrêté.
        assert!(!occupant(false, false, true) && occupant(false, true, true) && occupant(false, false, false) && occupant(true, false, true));
    }

    #[test]
    fn fenetre_qui_couvre_un_ecran() {
        let e = RECT { left: -1920, top: 0, right: 0, bottom: 1080 };
        assert!(couvre(&e, &e));
        assert!(couvre(&RECT { left: -1928, top: -8, right: 8, bottom: 1088 }, &e));
        assert!(!couvre(&RECT { bottom: 1040, ..e }, &e));
        assert!(!couvre(&RECT { left: 0, top: 0, right: 1920, bottom: 1080 }, &e));
    }
}
