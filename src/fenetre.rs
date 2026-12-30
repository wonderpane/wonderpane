// Fenêtre de réglages en contrôles Windows natifs. Créée à l'ouverture, entièrement détruite à la fermeture.
// Cinq rubriques. Le contenu défile si la fenêtre est trop petite ; tout se fait aussi au clavier.
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
use windows::Win32::UI::Controls::{
    InitCommonControlsEx, SetScrollInfo, SetScrollPos, BST_CHECKED, BST_UNCHECKED, DRAWITEMSTRUCT, ICC_BAR_CLASSES, INITCOMMONCONTROLSEX, ODS_FOCUS,
    TBM_SETPOS, TBM_SETRANGE, TBS_AUTOTICKS,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetFocus, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::accueil::nom_page;
use crate::cerveau::{self, Cfg};
#[cfg(feature = "perso")]
use crate::config::{ACTIONS, SUIVI};
use crate::config::{Config, Ecran, ATELIER, AUCUNE, CERVEAU, CIEL, HORLOGE, MUSIQUE, PERFS};
use crate::langue::{anglais, tr};

#[path = "fenetre_compagnon.rs"]
mod compagnon;
#[path = "fenetre_donnees.rs"]
mod donnees;

const TBM_GETPOS: u32 = WM_USER;
const SS_NOPREFIX: u32 = 0x80;
const RECONSTRUIRE: u32 = WM_APP + 5;
const CHOISIR: u32 = WM_APP + 6;
const MINUTERIE: usize = 7;
/// Hauteur d'une vignette (unités à 96 ppp).
const VIGNETTE: i32 = 72;
/// Points par pouce forcés pour `--apercu reglagesN … --ppp 144` (0 : ceux de l'écran).
static PPP: AtomicU32 = AtomicU32::new(0);

fn ppp(f: HWND) -> u32 {
    match PPP.load(Ordering::Relaxed) {
        0 => unsafe { GetDpiForWindow(f) },
        p => p,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Champ {
    Onglet(u8),
    Devant,
    EcranChoisi,
    Page(u8),
    Partout,
    Alterne(u8),
    AlterneDuree,
    Masque,
    Chat,
    Style,
    Theme(usize),
    ThemeImporter,
    Partager,
    CielOption(u8),
    MusiqueOption(u8),
    AtelierOption(u8),
    MusiqueAuto,
    AssistantPhoto,
    AssistantTheme,
    AssistantPreparer,
    AssistantDossier,
    AssistantPrompts,
    AssistantDecors,
    AssistantDecouper,
    AssistantInstaller,
    AssistantRetirer,
    MusiqueEcran,
    ThemeHasard,
    Effets,
    EffetsIntensite,
    EffetsEssai,
    Messages,
    CalmeDebut,
    CalmeFin,
    MessageEssai,
    Scenes,
    PanneSuivi,
    PanneEcran,
    SceneDebut0,
    SceneDebut1,
    SceneDebut2,
    SceneLum0,
    SceneLum1,
    SceneLum2,
    SceneCapture0,
    SceneCapture1,
    SceneCapture2,
    Fluidite,
    Vitesse,
    Amplitude,
    Panorama,
    JourNuit,
    Curseur,
    Fins,
    Auto,
    Noeuds,
    Liens,
    Impulsions,
    Teinte,
    Taille,
    Element(u32),
    SuiviAnim,
    SuiviFrise,
    PerfPeriode,
    PerfProgrammes,
    PerfSombre,
    Annuler,
    Reinitialiser,
    Demarrage,
    PauseAuto,
    Transitions,
    ActionsTri,
    ActionsCompte,
    ActionsEuros,
    Portefeuille(u8),
    Luminosite,
    FluiditeMax,
    Pause,
    Redemarrer,
    Compagnon(u8),
    Donnees(u8),
    Langue,
    Temperature,
    Leger,
    Diagnostic,
    Avis,
    ToutRetirer,
    Accueil,
    AvisVersion,
    VersionsEssai,
    VerifierVersion,
    Notes,
    MettreAJour,
    PlusTard,
    Ignorer,
}

#[derive(Default)]
struct Etat {
    hwnd: isize,
    onglet: u8,
    assistant_theme: Option<usize>,
    assistant: isize, // ligne d'état de l'assistant
    ecran: usize,
    fins: bool,
    auto: bool,
    defile: i32, // pixels
    police: isize,
    titre: isize,
    champs: Vec<(Champ, isize)>,
    valeurs: Vec<(Champ, isize)>, // étiquettes à côté des curseurs
    conso: isize,
    /// Mise à jour : sa phrase, ce qui est montré, et le haut de sa section (pixels).
    maj_texte: isize,
    maj_vue: Option<crate::maj::Vue>,
    maj_haut: i32,
    annulations: Vec<Config>,
    dernier: Option<(Champ, Instant)>,
    largeur: i32,
    hauteur_min: i32,
    mesure: Option<(Instant, u64)>,
}

thread_local! {
    static ETAT: RefCell<Etat> = RefCell::new(Etat::default());
}

fn h(v: isize) -> HWND {
    HWND(v as *mut core::ffi::c_void)
}

pub fn poignee() -> Option<HWND> {
    let v = ETAT.with(|e| e.try_borrow().map(|e| e.hwnd).unwrap_or(0));
    (v != 0).then(|| h(v))
}

fn lire<T>(f: impl FnOnce(&mut Etat) -> T) -> T {
    ETAT.with(|e| f(&mut e.borrow_mut()))
}

pub fn ouvrir() {
    unsafe {
        if let Some(f) = poignee() {
            let _ = ShowWindow(f, SW_RESTORE);
            let _ = SetForegroundWindow(f);
            return;
        }
        let Some(f) = preparer_fenetre() else { return };
        let _ = ShowWindow(f, SW_SHOW);
        let _ = SetForegroundWindow(f);
    }
}

unsafe fn preparer_fenetre() -> Option<HWND> {
    let f = creer(None)?;
    ajuster_hauteur(f);
    placer_devant(f, crate::config().devant);
    SetTimer(Some(f), MINUTERIE, 1000, None);
    Some(f)
}

/// Une nouvelle version trouvée par la recherche quotidienne : les réglages s'ouvrent sur elle, une fois par
/// lancement, sans prendre le clavier (seul le bouton de la barre des tâches clignote). L'appelant écarte les
/// jeux et les pleins écrans.
pub fn proposer_maj() {
    static FAIT: AtomicBool = AtomicBool::new(false);
    if poignee().is_some() || FAIT.load(Ordering::Relaxed) || !crate::maj::etat().proposer {
        return;
    }
    FAIT.store(true, Ordering::Relaxed);
    lire(|e| (e.onglet, e.defile) = (4, 0));
    unsafe {
        let Some(f) = preparer_fenetre() else { return };
        defiler(f, lire(|e| e.maj_haut));
        let _ = ShowWindow(f, SW_SHOWNOACTIVATE);
        let _ = FlashWindowEx(&FLASHWINFO { cbSize: std::mem::size_of::<FLASHWINFO>() as u32, hwnd: f, dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG, uCount: 3, dwTimeout: 0 });
    }
}

/// « Mon compagnon », sur le choix de l'IA à ouvrir.
pub fn ouvrir_agent() {
    compagnon::voir_agent();
    lire(|e| (e.onglet, e.defile) = (2, 0));
    if let Some(f) = poignee() {
        unsafe {
            let _ = PostMessageW(Some(f), RECONSTRUIRE, WPARAM(0), LPARAM(0));
        }
    }
    ouvrir();
}

unsafe fn creer(capture: Option<(i32, i32)>) -> Option<HWND> {
    {
        let _ = InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES,
        });
        let hinst: HINSTANCE = GetModuleHandleW(None).ok()?.into();
        let fond = HBRUSH((COLOR_WINDOW.0 + 1) as *mut core::ffi::c_void);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: hinst,
            lpszClassName: crate::nom::REGLAGES,
            hbrBackground: fond,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: crate::make_icon().unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let plan = WNDCLASSW {
            lpfnWndProc: Some(procedure_plan),
            hInstance: hinst,
            lpszClassName: crate::nom::PLAN,
            hbrBackground: fond,
            hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&plan);

        let c = crate::config();
        let [x, y, l, ht] = c.fenetre;
        let zone = RECT { left: x, top: y, right: x + l, bottom: y + ht };
        let visible = capture.is_none() && l > 0 && !MonitorFromRect(&zone, MONITOR_DEFAULTTONULL).is_invalid();
        let titre = HSTRING::from(format!("{} · {}", crate::nom::NOM, tr("settings", "réglages")));
        let f = CreateWindowExW(
            if capture.is_some() { WS_EX_TOOLWINDOW } else { WINDOW_EX_STYLE(0) },
            crate::nom::REGLAGES,
            &titre,
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN | WS_VSCROLL,
            if capture.is_some() { -32000 } else if visible { x } else { CW_USEDEFAULT },
            if capture.is_some() { -32000 } else if visible { y } else { CW_USEDEFAULT },
            if visible { l } else { 800 },
            if visible { ht } else { 600 },
            None,
            None,
            Some(hinst),
            None,
        )
        .ok()?;
        lire(|e| {
            e.hwnd = f.0 as isize;
            e.largeur = 0;
            e.mesure = None;
            e.defile = 0;
            e.ecran = e.ecran.min(crate::accueil::ecrans().len().saturating_sub(1));
        });
        let k = ppp(f) as f32 / 96.0;
        if let Some((l, ht)) = capture {
            let _ = SetWindowPos(f, None, 0, 0, l, ht, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        } else if !visible {
            let _ = SetWindowPos(f, None, 0, 0, (780.0 * k) as i32, (720.0 * k) as i32, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        polices(f);
        construire();
        Some(f)
    }
}

/// Pour `--apercu reglages0` à `reglages4` : une rubrique, hors de l'écran, dans un PNG.
pub unsafe fn capturer(onglet: u8, l: i32, ht: i32, points: u32, defile: i32, fichier: &std::path::Path) -> Option<()> {
    PPP.store(points, Ordering::Relaxed);
    lire(|e| (e.onglet, e.auto, e.fins) = (onglet, true, true));
    let f = creer(Some((l, ht)))?;
    let _ = ShowWindow(f, SW_SHOWNOACTIVATE);
    // Les vignettes arrivent d'un autre fil.
    for _ in 0..100 {
        if MINIS.lock().is_ok_and(|m| m.as_ref().is_none_or(|m| m.values().all(|v| v.is_some()))) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    defiler(f, defile);
    crate::accueil::photographier(f, fichier)
}

unsafe fn placer_devant(f: HWND, devant: bool) {
    let _ = SetWindowPos(f, Some(if devant { HWND_TOPMOST } else { HWND_NOTOPMOST }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
}

unsafe fn polices(f: HWND) {
    let dpi = ppp(f) as i32;
    let creer = |pt: i32, gras: i32| {
        CreateFontW(-(pt * dpi / 72), 0, 0, 0, gras, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"))
    };
    lire(|e| {
        for p in [e.police, e.titre] {
            if p != 0 {
                let _ = DeleteObject(HGDIOBJ(p as *mut _));
            }
        }
        e.police = creer(10, 400).0 as isize;
        e.titre = creer(10, 700).0 as isize;
    });
}

/// Agrandit la fenêtre si son contenu ne tient pas, sans dépasser l'écran : au-delà, il défile.
unsafe fn ajuster_hauteur(f: HWND) {
    let (mut client, mut tout) = (RECT::default(), RECT::default());
    let _ = GetClientRect(f, &mut client);
    let _ = GetWindowRect(f, &mut tout);
    let voulu = lire(|e| e.hauteur_min);
    if client.bottom < voulu {
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(f, MONITOR_DEFAULTTONEAREST), &mut mi);
        let ht = (tout.bottom - tout.top + voulu - client.bottom).min(mi.rcWork.bottom - mi.rcWork.top);
        let y = tout.top.min(mi.rcWork.bottom - ht).max(mi.rcWork.top);
        let _ = SetWindowPos(f, None, tout.left, y, tout.right - tout.left, ht, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

// ---------------------------------------------------------------- défilement

/// Accorde la barre de défilement avec la hauteur du contenu.
unsafe fn regler_barre(f: HWND) {
    let mut r = RECT::default();
    let _ = GetClientRect(f, &mut r);
    let (haut, pos) = lire(|e| (e.hauteur_min, e.defile));
    let si = SCROLLINFO {
        cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
        // Toujours présente, sinon sa venue changerait la largeur du contenu.
        fMask: SIF_ALL | SIF_DISABLENOSCROLL,
        nMin: 0,
        nMax: (haut - 1).max(0),
        nPage: r.bottom.max(0) as u32,
        nPos: pos,
        nTrackPos: 0,
    };
    SetScrollInfo(f, SB_VERT, &si, true);
    defiler(f, pos);
}

/// Amène le contenu à cette position, en pixels.
unsafe fn defiler(f: HWND, vers: i32) {
    let mut r = RECT::default();
    let _ = GetClientRect(f, &mut r);
    let (avant, apres) = lire(|e| {
        let apres = vers.min(e.hauteur_min - r.bottom).max(0);
        (std::mem::replace(&mut e.defile, apres), apres)
    });
    if avant != apres {
        ScrollWindowEx(f, 0, avant - apres, None, None, None, None, SW_SCROLLCHILDREN | SW_INVALIDATE | SW_ERASE);
        SetScrollPos(f, SB_VERT, apres, true);
    }
}

/// Après une touche : le champ qui a le clavier reste visible.
pub fn suivre_focus() {
    let Some(f) = poignee() else { return };
    unsafe {
        let (mut r, mut client) = (RECT::default(), RECT::default());
        let c = GetFocus();
        if !IsChild(f, c).as_bool() || GetWindowRect(c, &mut r).is_err() || GetClientRect(f, &mut client).is_err() {
            return;
        }
        let mut haut = POINT { x: r.left, y: r.top };
        let _ = ScreenToClient(f, &mut haut);
        let (haut, bas) = (haut.y - 8, haut.y + r.bottom - r.top + 8);
        let pos = lire(|e| e.defile);
        if haut < 0 {
            defiler(f, pos + haut);
        } else if bas > client.bottom {
            defiler(f, pos + bas - client.bottom);
        }
    }
}

// ---------------------------------------------------------------- vignettes

type Mini = (PathBuf, i32, i32);

/// Images réduites (None : en préparation dans un fil, vide : illisible).
static MINIS: Mutex<Option<HashMap<Mini, Option<Vec<u8>>>>> = Mutex::new(None);

/// L'image d'une page dans un thème.
fn decor(theme: usize, page: u8) -> Option<PathBuf> {
    let t = crate::themes::theme(theme);
    let nom = ["", "cerveau", "suivi", "perfs", "actions", "ciel", "musique", "atelier", "horloge"][usize::from(page)];
    if page == AUCUNE { None } else { t.image(nom).or_else(|| t.image("ciel")) }
}

fn taille_mini(k: f32) -> (i32, i32) {
    ((115.0 * k) as i32, (64.0 * k) as i32)
}

/// Prépare dans un fil les images qui manquent, puis fait redessiner la fenêtre.
fn preparer(f: HWND, chemins: Vec<PathBuf>, k: f32) {
    let (w, h) = taille_mini(k);
    let mut manque = Vec::new();
    if let Ok(mut m) = MINIS.lock() {
        let m = m.get_or_insert_with(HashMap::new);
        for c in chemins {
            let cle = (c, w, h);
            if !m.contains_key(&cle) {
                m.insert(cle.clone(), None);
                manque.push(cle);
            }
        }
    }
    if manque.is_empty() {
        return;
    }
    let fenetre = f.0 as isize;
    std::thread::spawn(move || unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        for cle in manque {
            let px = crate::accueil::reduire(&cle.0, w, h).unwrap_or_default();
            if let Some(m) = MINIS.lock().ok().as_mut().and_then(|m| m.as_mut()) {
                m.insert(cle, Some(px));
            }
            let _ = RedrawWindow(Some(HWND(fenetre as *mut _)), None, None, RDW_INVALIDATE | RDW_ALLCHILDREN);
        }
    });
}

fn phrase_page(p: u8) -> &'static str {
    match p {
        AUCUNE => tr("Keep the Windows wallpaper here", "Garder ici le fond d'écran de Windows"),
        CERVEAU => tr("Your notes as a living graph", "Vos notes en graphe vivant"),
        PERFS => tr("Processor, memory and disks", "Processeur, mémoire et disques"),
        CIEL => tr("Stars, Moon and planets right now", "Étoiles, Lune et planètes du moment"),
        MUSIQUE => tr("What is playing, on a turntable", "Ce qui joue, sur une platine"),
        ATELIER => tr("Your projects on a workbench", "Vos projets sur un établi"),
        HORLOGE => tr("Time, date and today's weather", "Heure, date et météo du jour"),
        crate::config::SUIVI => tr("Home servers and their tasks", "Serveurs de la maison et leurs tâches"),
        _ => tr("Portfolio and prices", "Portefeuille et cours"),
    }
}

/// Nom, phrase, image et choix d'une vignette.
fn contenu(ch: Champ) -> Option<(String, String, Option<PathBuf>, bool)> {
    let c = crate::accueil::reglages();
    match ch {
        Champ::Page(p) => Some((nom_page(p).into(), phrase_page(p).into(), decor(c.theme, p), c.ecrans[lire(|e| e.ecran)].page == p)),
        Champ::Theme(t) => {
            let th = crate::themes::theme(t);
            Some((th.nom().into(), th.phrase().into(), th.image("ciel"), c.theme == t))
        }
        _ => None,
    }
}

unsafe fn dessiner_vignette(d: &DRAWITEMSTRUCT) {
    let cible = d.hwndItem.0 as isize;
    let Some(ch) = lire(|e| e.champs.iter().find(|x| x.1 == cible).map(|x| x.0)) else { return };
    let Some((nom, phrase, image, choisi)) = contenu(ch) else { return };
    let (police, titre) = lire(|e| (e.police, e.titre));
    let k = ppp(GetParent(d.hwndItem).unwrap_or_default()) as f32 / 96.0;
    let px = |v: f32| (v * k) as i32;
    let (dc, r) = (d.hDC, d.rcItem);
    FillRect(dc, &r, GetSysColorBrush(COLOR_WINDOW));
    let fond = CreateSolidBrush(COLORREF(if choisi { 0x00_dc_ee_f8 } else { 0x00_f6_f5_f4 }));
    let bord = CreatePen(PS_SOLID, if choisi { px(3.0) } else { 1 }, COLORREF(if choisi { 0x00_30_6a_94 } else { 0x00_c0_b8_b0 }));
    let (av_f, av_b) = (SelectObject(dc, fond.into()), SelectObject(dc, bord.into()));
    let _ = RoundRect(dc, r.left + 1, r.top + 1, r.right - 1, r.bottom - 1, px(8.0), px(8.0));
    SelectObject(dc, av_f);
    SelectObject(dc, av_b);
    let _ = DeleteObject(fond.into());
    let _ = DeleteObject(bord.into());
    let (w, h) = taille_mini(k);
    let (x, y) = (r.left + px(4.0), r.top + (r.bottom - r.top - h) / 2);
    let mut faite = false;
    if let (Some(p), Ok(m)) = (image, MINIS.lock()) {
        if let Some(px) = m.as_ref().and_then(|m| m.get(&(p, w, h))).and_then(|v| v.as_ref()).filter(|v| !v.is_empty()) {
            StretchDIBits(dc, x, y, w, h, 0, 0, w, h, Some(px.as_ptr() as *const _), &crate::accueil::entete(w, h), DIB_RGB_COLORS, SRCCOPY);
            faite = true;
        }
    }
    if !faite {
        FillRect(dc, &RECT { left: x, top: y, right: x + w, bottom: y + h }, GetSysColorBrush(COLOR_BTNSHADOW));
    }
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, COLORREF(0x00_20_20_20));
    let mut boite = RECT { left: x + w + px(8.0), top: r.top + px(6.0), right: r.right - px(6.0), bottom: r.bottom - px(3.0) };
    let ecrire = |s: &str, p: isize, boite: &mut RECT, genre: DRAW_TEXT_FORMAT| {
        let avant = SelectObject(dc, HGDIOBJ(p as *mut _));
        DrawTextW(dc, &mut s.encode_utf16().collect::<Vec<u16>>(), boite, genre | DT_NOPREFIX);
        SelectObject(dc, avant);
    };
    ecrire(&nom, titre, &mut boite, DT_SINGLELINE | DT_END_ELLIPSIS);
    boite.top += px(19.0);
    ecrire(&phrase, police, &mut boite, DT_WORDBREAK | DT_END_ELLIPSIS | DT_EDITCONTROL);
    if d.itemState.0 & ODS_FOCUS.0 != 0 {
        let m = px(3.0);
        let _ = DrawFocusRect(dc, &RECT { left: r.left + m, top: r.top + m, right: r.right - m, bottom: r.bottom - m });
    }
}

// ---------------------------------------------------------------- construction

struct Mise {
    f: HWND,
    k: f32,
    defile: i32,
    police: isize,
    titre: isize,
}

impl Mise {
    fn px(&self, v: i32) -> i32 {
        (v as f32 * self.k) as i32
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn creer(&self, classe: PCWSTR, texte: &str, style: u32, x: i32, y: i32, l: i32, ht: i32, id: usize) -> HWND {
        let t = HSTRING::from(texte);
        let c = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            classe,
            &t,
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
            self.px(x),
            self.px(y) - self.defile,
            self.px(l),
            self.px(ht),
            Some(self.f),
            Some(HMENU(id as *mut _)),
            None,
            None,
        )
        .unwrap_or_default();
        SendMessageW(c, WM_SETFONT, Some(WPARAM(self.police as usize)), Some(LPARAM(1)));
        c
    }

    unsafe fn champ(&self, ch: Champ, classe: PCWSTR, texte: &str, style: u32, x: i32, y: i32, l: i32, ht: i32) -> HWND {
        let id = lire(|e| 100 + e.champs.len());
        let c = self.creer(classe, texte, style | WS_TABSTOP.0, x, y, l, ht, id);
        lire(|e| e.champs.push((ch, c.0 as isize)));
        c
    }

    unsafe fn etiquette(&self, texte: &str, x: i32, y: i32, l: i32) -> HWND {
        self.creer(w!("STATIC"), texte, 0, x, y, l, 20, 0)
    }

    unsafe fn intertitre(&self, texte: &str, x: i32, y: i32, l: i32) {
        let c = self.etiquette(texte, x, y, l);
        SendMessageW(c, WM_SETFONT, Some(WPARAM(self.titre as usize)), Some(LPARAM(1)));
    }

    /// Texte sur autant de lignes qu'il faut ; rend le `y` qui suit.
    unsafe fn paragraphe(&self, texte: &str, x: i32, y: i32, l: i32) -> i32 {
        let dc = GetDC(Some(self.f));
        let avant = SelectObject(dc, HGDIOBJ(self.police as *mut _));
        let mut r = RECT { left: 0, top: 0, right: self.px(l), bottom: 0 };
        DrawTextW(dc, &mut texte.encode_utf16().collect::<Vec<u16>>(), &mut r, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);
        SelectObject(dc, avant);
        ReleaseDC(Some(self.f), dc);
        let ht = (r.bottom as f32 / self.k).ceil() as i32 + 2;
        self.creer(w!("STATIC"), texte, SS_NOPREFIX, x, y, l, ht, 0);
        y + ht + 6
    }

    /// Vignettes sur deux colonnes ; rend le `y` qui suit.
    unsafe fn vignettes(&self, champs: &[Champ], x: i32, y: i32, l: i32) -> i32 {
        let large = (l - 8) / 2;
        let mut images = Vec::new();
        for (i, &ch) in champs.iter().enumerate() {
            let Some((nom, phrase, image, choisi)) = contenu(ch) else { continue };
            images.extend(image);
            // Le texte n'est pas dessiné par Windows, mais les lecteurs d'écran le disent.
            let dit = format!("{nom}. {phrase}{}", if choisi { tr(" (selected)", " (choisi)") } else { "" });
            let i = i as i32;
            self.champ(ch, w!("BUTTON"), &dit, BS_OWNERDRAW as u32, x + (i % 2) * (large + 8), y + i / 2 * (VIGNETTE + 6), large, VIGNETTE);
        }
        preparer(self.f, images, self.k);
        y + (champs.len() as i32 + 1) / 2 * (VIGNETTE + 6) + 6
    }

    /// « Annuler le dernier changement ».
    unsafe fn annuler(&self, x: i32, y: i32) {
        let b = self.bouton(Champ::Annuler, tr("Undo the last change", "Annuler le dernier changement"), x, y, 230);
        let _ = EnableWindow(b, lire(|e| !e.annulations.is_empty()));
    }

    unsafe fn bouton(&self, ch: Champ, texte: &str, x: i32, y: i32, l: i32) -> HWND {
        self.champ(ch, w!("BUTTON"), texte, BS_PUSHBUTTON as u32, x, y, l, 28)
    }

    unsafe fn case(&self, ch: Champ, texte: &str, oui: bool, x: i32, y: i32, l: i32) -> HWND {
        let c = self.champ(ch, w!("BUTTON"), texte, BS_AUTOCHECKBOX as u32, x, y, l, 22);
        let etat = if oui { BST_CHECKED } else { BST_UNCHECKED };
        SendMessageW(c, BM_SETCHECK, Some(WPARAM(etat.0 as usize)), None);
        c
    }

    unsafe fn liste(&self, ch: Champ, choix: &[&str], sel: usize, x: i32, y: i32, l: i32) {
        let c = self.champ(ch, w!("COMBOBOX"), "", CBS_DROPDOWNLIST as u32 | WS_VSCROLL.0, x, y - 3, l, 260);
        for t in choix {
            let t = HSTRING::from(*t);
            SendMessageW(c, CB_ADDSTRING, None, Some(LPARAM(t.as_ptr() as isize)));
        }
        SendMessageW(c, CB_SETCURSEL, Some(WPARAM(sel)), None);
    }

    unsafe fn curseur(&self, ch: Champ, noms: &[&str], sel: usize, x: i32, y: i32, l: i32) {
        let c = self.champ(ch, w!("msctls_trackbar32"), "", TBS_AUTOTICKS, x, y - 4, l - 90, 30);
        SendMessageW(c, TBM_SETRANGE, Some(WPARAM(1)), Some(LPARAM(((noms.len() - 1) << 16) as isize)));
        SendMessageW(c, TBM_SETPOS, Some(WPARAM(1)), Some(LPARAM(sel as isize)));
        let v = self.etiquette(noms[sel.min(noms.len() - 1)], x + l - 84, y, 84);
        lire(|e| e.valeurs.push((ch, v.0 as isize)));
    }
}

/// Une liste de textes dans la langue courante.
fn choix<const N: usize>(en: [&'static str; N], fr: [&'static str; N]) -> [&'static str; N] {
    if anglais() { en } else { fr }
}

fn vitesses() -> [&'static str; 4] {
    choix(["very slow", "slow", "normal", "fast"], ["très lente", "lente", "normale", "rapide"])
}

fn amplitudes() -> [&'static str; 4] {
    choix(["still", "slight", "normal", "wide"], ["immobile", "légère", "normale", "ample"])
}

fn luminosites() -> [&'static str; 5] {
    choix(["100%", "80%", "60%", "40%", "25% (night)"], ["100 %", "80 %", "60 %", "40 %", "25 % (nuit)"])
}

fn fluidites() -> [&'static str; 4] {
    choix(["10 frames/s", "16 frames/s", "24 frames/s", "30 frames/s"], ["10 images/s", "16 images/s", "24 images/s", "30 images/s"])
}

/// Le mélangeur de styles du Cerveau et ses dix éléments : version `perso`. Ailleurs, le thème décide.
#[cfg(feature = "perso")]
unsafe fn construire_melangeur(m: &Mise, v: &Cfg, fins: bool, x: i32, mut y: i32, l: i32) -> i32 {
    let moitie = l / 2;
    m.etiquette("Style", x, y, 90);
    let styles = choix(
        ["Celestial astrolabe (meridians)", "Cortex & synapses (dendrites)", "Bokeh & dew (soft lights)", "Topographic (night contours)", "Ink & gold leaf (minimalist)", "Clockwork (steampunk)"],
        cerveau::STYLES,
    );
    m.liste(Champ::Style, &styles, v.style, x + 100, y, moitie - 116);
    m.etiquette(tr("Smoothness", "Fluidité"), x + moitie, y, 90);
    m.liste(Champ::Fluidite, &fluidites(), v.fps, x + moitie + 100, y, moitie - 100);
    y += 38;
    m.etiquette(tr("Range", "Amplitude"), x, y, 90);
    m.curseur(Champ::Amplitude, &amplitudes(), v.amp, x + 100, y, moitie - 116);
    y += 40;
    let tiers = l / 3;
    m.case(Champ::Panorama, tr("Continuous panorama", "Panorama continu"), v.panorama, x, y, tiers - 8);
    m.case(Champ::JourNuit, tr("Day / night cycle", "Cycle jour / nuit"), v.auto_daynight, x + tiers, y, tiers - 8);
    m.case(Champ::Curseur, tr("React to the pointer", "Réaction au curseur"), v.cursor_react, x + 2 * tiers, y, tiers);
    y += 36;
    m.bouton(Champ::Fins, &format!("{} {}", if fins { "▾" } else { "▸" }, tr("Fine tuning", "Réglages fins")), x, y, 150);
    y += 40;
    if !fins {
        return y;
    }
    let melange = choix(
        ["Automatic (follows the style)", "Celestial astrolabe", "Cortex & synapses", "Bokeh & dew", "Topographic", "Ink & gold leaf", "Clockwork"],
        cerveau::MIX_LABELS,
    );
    let teintes = choix(["None", "Night blue", "Amber", "Pink", "Green"], ["Aucune", "Bleu nuit", "Ambre", "Rose", "Vert"]);
    let tailles = choix(["Small", "Normal", "Large"], ["Petits", "Normaux", "Grands"]);
    let gauche: [(Champ, &str, usize); 3] = [
        (Champ::Noeuds, tr("Nodes", "Nœuds"), v.mix_nodes),
        (Champ::Liens, tr("Links", "Liens"), v.mix_links),
        (Champ::Impulsions, tr("Pulses", "Impulsions"), v.mix_pulses),
    ];
    for (i, (ch, nom, val)) in gauche.into_iter().enumerate() {
        m.etiquette(nom, x, y, 90);
        m.liste(ch, &melange, val, x + 100, y, moitie - 116);
        match i {
            0 => {
                m.etiquette(tr("Tint", "Teinte"), x + moitie, y, 90);
                m.liste(Champ::Teinte, &teintes, v.tint, x + moitie + 100, y, moitie - 100);
            }
            1 => {
                m.etiquette(tr("Size", "Taille"), x + moitie, y, 90);
                m.liste(Champ::Taille, &tailles, v.size, x + moitie + 100, y, moitie - 100);
            }
            _ => {}
        }
        y += 34;
    }
    y += 8;
    m.intertitre(tr("Displayed elements", "Éléments affichés"), x, y, l);
    y += 24;
    let elements = choix(
        [
            "Gas backdrop (nebula)", "Links (constellations / axons / threads)", "Pulses (comets / impulses / fireflies)",
            "Background dust (stars / spores / gold)", "Mist and bokeh particles", "Shooting stars", "Details (plumes / dendrites / glints)",
            "Depth (blurred background)", "Hub ornaments (astrolabes / contours)", "Vignetting",
        ],
        cerveau::ELEMS,
    );
    for (i, nom) in elements.iter().enumerate() {
        let col = (i % 2) as i32;
        m.case(Champ::Element(i as u32), nom, v.elems & (1 << i) != 0, x + col * moitie, y + (i as i32 / 2) * 24, moitie - 8);
    }
    y + 5 * 24 + 8
}

/// Les options propres à la page de l'écran choisi.
unsafe fn construire_page(m: &Mise, c: &Config, e: &Ecran, fins: bool, x: i32, mut y: i32, l: i32) -> i32 {
    match e.page {
        AUCUNE => {}
        CERVEAU => {
            m.etiquette(tr("Speed", "Vitesse"), x, y, 90);
            m.curseur(Champ::Vitesse, &vitesses(), e.cerveau.speed, x + 100, y, l / 2 - 116);
            y += 40;
            #[cfg(feature = "perso")]
            {
                y = construire_melangeur(m, &e.cerveau, fins, x, y, l);
            }
            let _ = (fins, c);
        }
        #[cfg(feature = "perso")]
        SUIVI => {
            m.etiquette("Animations", x, y, 110);
            let rythmes = choix(["None (still picture)", "Discreet (10 frames/s)", "Smooth (20 frames/s)"], ["Aucune (image fixe)", "Discrètes (10 images/s)", "Fluides (20 images/s)"]);
            m.liste(Champ::SuiviAnim, &rythmes, e.suivi_anim, x + 120, y, 220);
            y += 36;
            m.case(Champ::SuiviFrise, tr("Timeline of the day", "Frise du jour"), e.suivi_frise, x, y, 200);
            y += 30;
            y = m.paragraphe(tr("Data read from the NAS once a minute.", "Données relues sur le NAS une fois par minute."), x, y, l);
        }
        #[cfg(feature = "perso")]
        ACTIONS => {
            m.case(Champ::Masque, tr("Hide amounts (Ctrl+Alt+M)", "Masquer les montants (Ctrl+Alt+M)"), c.masque, x, y, l);
            y += 30;
            m.intertitre(tr("Portfolio", "Portefeuille"), x, y, l);
            y += 28;
            m.etiquette(tr("Sort", "Tri"), x, y, 40);
            m.liste(Champ::ActionsTri, &choix(["File order", "Weight", "Gain or loss %", "Change today"], crate::actions::TRIS), c.actions_tri, x + 44, y, 190);
            // Les noms des comptes viennent du dernier relevé : aucune lecture de fichier ici.
            let mut comptes: Vec<String> = vec![tr("All accounts", "Tous les comptes").into()];
            if let Some(r) = crate::bourse::etat().0 {
                comptes.extend(r.cfg.accounts.iter().map(|a| a.name.clone()));
            }
            let noms: Vec<&str> = comptes.iter().map(String::as_str).collect();
            m.liste(Champ::ActionsCompte, &noms, c.actions_compte.min(noms.len() - 1), x + 250, y, 190);
            y += 32;
            m.case(Champ::ActionsEuros, tr("Indicative total in euros (converted at today's rate)", "Total en euros indicatif (devises converties au taux du jour)"), c.actions_euros, x, y, l);
            y += 30;
            for (i, nom) in crate::bourse::portefeuille::ACTIONS.iter().enumerate() {
                m.bouton(Champ::Portefeuille(i as u8), nom, x + (i % 2) as i32 * (l / 2), y + (i / 2) as i32 * 32, l / 2 - 8);
            }
            y += 32 * 4 + 8;
        }
        CIEL => {
            let options = [
                (crate::ciel::TRAITS, tr("Constellation lines", "Traits des constellations")),
                (crate::ciel::NOMS, tr("Constellation names", "Noms des constellations")),
                (crate::ciel::STATION, tr("Next pass of the space station", "Prochain passage de la station spatiale")),
            ];
            for (bit, nom) in options {
                m.case(Champ::CielOption(bit), nom, e.ciel & bit != 0, x, y, l);
                y += 26;
            }
            y += 4;
            y = m.paragraphe(tr("The city is chosen in “My data”. Everything is computed on this PC.", "La ville se choisit dans « Mes données ». Tout est calculé sur ce PC."), x, y, l);
        }
        MUSIQUE => {
            let options = [
                (crate::musique::TOURNE, tr("The record spins while playing", "Disque qui tourne pendant la lecture")),
                (crate::musique::AVANCEMENT, tr("Track progress", "Avancement du morceau")),
            ];
            for (bit, nom) in options {
                m.case(Champ::MusiqueOption(bit), nom, e.musique & bit != 0, x, y, l);
                y += 26;
            }
            y += 6;
        }
        ATELIER => {
            let options = [
                (crate::atelier::TACHES, tr("The next 3 tasks", "Les 3 prochaines tâches")),
                (crate::atelier::DORMANTS, tr("Projects idle for 30 days", "Les projets sans activité depuis 30 jours")),
            ];
            for (bit, nom) in options {
                m.case(Champ::AtelierOption(bit), nom, e.atelier & bit != 0, x, y, l);
                y += 26;
            }
            y += 4;
            y = m.paragraphe(tr("Folders are chosen in “My data”. They are only read.", "Les dossiers se choisissent dans « Mes données ». Ils sont seulement lus."), x, y, l);
        }
        HORLOGE => {
            y = m.paragraphe(tr("City and calendar are chosen in “My data”.", "La ville et l'agenda se choisissent dans « Mes données »."), x, y, l);
        }
        _ => {
            m.etiquette(tr("Refresh", "Mise à jour"), x, y, 110);
            let rythmes = choix(
                ["Every second", "Every 2 seconds", "Every 3 seconds", "Every 5 seconds"],
                ["Chaque seconde", "Toutes les 2 secondes", "Toutes les 3 secondes", "Toutes les 5 secondes"],
            );
            m.liste(Champ::PerfPeriode, &rythmes, e.perf_periode, x + 120, y, 220);
            y += 36;
            m.case(Champ::PerfProgrammes, tr("Most demanding programs", "Programmes les plus gourmands"), e.perf_programmes, x, y, 300);
            y += 28;
            m.case(Champ::PerfSombre, tr("Dark dials", "Cadrans sombres"), e.perf_sombre, x, y, 300);
            y += 32;
            y = m.paragraphe(
                tr(
                    "Processor temperature: needs HWiNFO running, with the sensor ticked “Report value in Gadget”.",
                    "Température du processeur : HWiNFO ouvert, capteur coché « Report value in Gadget ».",
                ),
                x, y, l,
            );
        }
    }
    y
}

/// Ce qui change les pages tout seul : musique, heure, et pannes dans la version `perso`.
unsafe fn construire_automatismes(m: &Mise, c: &Config, nombre: usize, x: i32, mut y: i32, l: i32) -> i32 {
    let numeros: Vec<String> = (1..=nombre).map(|i| i.to_string()).collect();
    let numeros: Vec<&str> = numeros.iter().map(String::as_str).collect();
    m.case(Champ::MusiqueAuto, tr("When music plays, show the Music page on screen", "Quand ça joue, montrer la page Musique sur l'écran"), c.musique_auto, x, y, 370);
    m.liste(Champ::MusiqueEcran, &numeros, c.musique_ecran, x + 380, y, 60);
    y += 32;
    #[cfg(feature = "perso")]
    {
        m.case(Champ::PanneSuivi, tr("On a failure, show Monitoring on screen", "En cas de panne, montrer Suivi sur l'écran"), c.panne_suivi, x, y, 370);
        m.liste(Champ::PanneEcran, &numeros, c.panne_ecran, x + 380, y, 60);
        y += 32;
    }
    m.case(
        Champ::Scenes,
        tr("Scenes by time of day (a manual change lasts until the next scene)", "Scènes selon l'heure (un choix fait à la main tient jusqu'à la suivante)"),
        c.scenes_actives, x, y, l,
    );
    y += 30;
    let heures = heures();
    let heures: Vec<&str> = heures.iter().map(String::as_str).collect();
    for (i, (debut, lum, capture)) in [
        (Champ::SceneDebut0, Champ::SceneLum0, Champ::SceneCapture0),
        (Champ::SceneDebut1, Champ::SceneLum1, Champ::SceneCapture1),
        (Champ::SceneDebut2, Champ::SceneLum2, Champ::SceneCapture2),
    ]
    .into_iter()
    .enumerate()
    {
        m.etiquette(choix(["Morning", "Day", "Evening"], crate::scenes::NOMS)[i], x + 20, y, 70);
        m.liste(debut, &heures, usize::from(c.scenes[i].debut), x + 92, y, 80);
        m.liste(lum, &luminosites(), c.scenes[i].luminosite, x + 180, y, 120);
        m.bouton(capture, tr("Save the current display here", "Y enregistrer l'affichage"), x + 310, y - 4, 210);
        y += 34;
    }
    y
}

fn heures() -> Vec<String> {
    (0..24).map(|h| crate::unites::heure(h, 0)).collect()
}

unsafe fn construire() {
    let Some(f) = poignee() else { return };
    let c = crate::accueil::reglages();
    let ecrans = crate::accueil::ecrans();
    // Le clavier revient au même champ après la reconstruction ; quitter un champ de saisie l'enregistre.
    let focus = GetFocus().0 as isize;
    let focus = lire(|e| e.champs.iter().find(|x| x.1 == focus).map(|x| x.0));
    if focus.is_some() {
        let _ = SetFocus(Some(f));
    }
    let (onglet, sel, fins, auto, defile, police, titre) = lire(|e| {
        e.ecran = e.ecran.min(ecrans.len().min(crate::config::MAX_ECRANS).saturating_sub(1));
        e.champs.clear();
        e.valeurs.clear();
        e.conso = 0;
        e.assistant = 0;
        (e.maj_texte, e.maj_vue) = (0, None);
        (e.onglet, e.ecran, e.fins, e.auto, e.defile, e.police, e.titre)
    });
    SendMessageW(f, WM_SETREDRAW, Some(WPARAM(0)), None);
    while let Ok(enfant) = GetWindow(f, GW_CHILD) {
        if DestroyWindow(enfant).is_err() {
            break;
        }
    }
    let mut r = RECT::default();
    let _ = GetClientRect(f, &mut r);
    let k = ppp(f) as f32 / 96.0;
    let m = Mise { f, k, defile, police, titre };
    let large = ((r.right as f32 / k) as i32).max(600);
    let (x, l) = (18, large - 36);

    let noms = choix(["My screens", "Appearance", "My companion", "My data", "System"], ["Mes écrans", "Apparence", "Mon compagnon", "Mes données", "Système"]);
    for (i, nom) in noms.into_iter().enumerate() {
        let b = m.champ(Champ::Onglet(i as u8), w!("BUTTON"), nom, (BS_AUTOCHECKBOX | BS_PUSHLIKE) as u32, x + (l + 4) / 5 * i as i32, 12, (l + 4) / 5 - 4, 30);
        SendMessageW(b, BM_SETCHECK, Some(WPARAM(usize::from(onglet == i as u8))), None);
    }
    let mut y = 56;

    if onglet == 0 {
        m.creer(crate::nom::PLAN, "", 0, x, y, l, 130, 1);
        y += 142;
        let e = &c.ecrans[sel];
        let numeros: Vec<String> = ecrans.iter().take(crate::config::MAX_ECRANS).enumerate().map(|(i, _)| format!("{} · {}", i + 1, nom_page(c.ecrans[i].page))).collect();
        let numeros: Vec<&str> = numeros.iter().map(String::as_str).collect();
        m.etiquette(tr("Screen", "Écran"), x, y, 60);
        m.liste(Champ::EcranChoisi, &numeros, sel, x + 66, y, 190);
        m.bouton(Champ::Partout, tr("Same page on every screen", "Appliquer à tous les écrans"), x + l - 210, y - 4, 210);
        y += 36;
        let pages = crate::config::choix_pages();
        let vignettes: Vec<Champ> = pages.iter().map(|&p| Champ::Page(p)).collect();
        y = m.vignettes(&vignettes, x, y, l);
        if e.page != AUCUNE {
            m.etiquette(tr("Alternate with", "Alterner avec"), x, y + 2, 110);
            let mut cx = x + 120;
            for p in pages.iter().copied().filter(|&p| p != AUCUNE && p != e.page) {
                // À la ligne avant la liste des durées.
                if cx + 112 > x + l - 96 {
                    (cx, y) = (x + 120, y + 28);
                }
                m.case(Champ::Alterne(p), nom_page(p), e.alternance & (1 << p) != 0, cx, y, 112);
                cx += 116;
            }
            if e.alternance & !(1 << e.page) != 0 {
                m.liste(Champ::AlterneDuree, &["30 s", "1 min", "5 min", "15 min"], e.alternance_duree, x + l - 90, y, 90);
            }
            y += 36;
        }
        y = construire_page(&m, &c, e, fins, x, y, l);
        y += 6;
        let fleche = if auto { "▾" } else { "▸" };
        m.bouton(Champ::Auto, &format!("{fleche} {}", tr("Change pages automatically", "Changer de page automatiquement")), x, y, 270);
        y += 40;
        if auto {
            y = construire_automatismes(&m, &c, ecrans.len(), x, y, l) + 8;
        }
        m.annuler(x, y);
        m.bouton(Champ::Reinitialiser, tr("Reset this page", "Réinitialiser cette page"), x + l - 200, y, 200);
        y += 40;
    } else if onglet == 1 {
        crate::themes::rescanner();
        let vignettes: Vec<Champ> = crate::themes::liste().iter().map(|t| Champ::Theme(t.0)).collect();
        y = m.vignettes(&vignettes, x, y, l);
        for (dossier, raison) in crate::themes::ignores() {
            y = m.paragraphe(&format!("{} {dossier}. {raison}", tr("Theme not shown:", "Thème écarté :")), x, y, l);
        }
        m.bouton(Champ::ThemeImporter, tr("Import a theme (.zip)…", "Importer un thème (.zip)…"), x, y, 200);
        m.bouton(Champ::Partager, tr("Share my desktop", "Partager mon bureau"), x + 210, y, 170);
        y += 38;
        m.case(Champ::ThemeHasard, tr("A random theme at each start", "Un thème au hasard à chaque démarrage"), c.theme_hasard, x, y, l);
        y += 38;
        m.etiquette(tr("Brightness", "Luminosité"), x, y, 130);
        m.liste(Champ::Luminosite, &luminosites(), c.luminosite, x + 140, y, 180);
        y += 34;
        m.etiquette(tr("Maximum smoothness", "Fluidité maximale"), x, y, 138);
        m.liste(Champ::FluiditeMax, &fluidites(), c.fluidite_max, x + 140, y, 180);
        y += 34;
        m.case(Champ::Transitions, tr("Soft transitions between pages", "Transitions douces entre les pages"), c.transitions, x, y, l);
        y += 38;
        m.intertitre(tr("Weather on the scenery", "Météo sur le décor"), x, y, l);
        y += 26;
        let ville = crate::lieu::actuel();
        let ou = if ville.connu() { ville.lieu } else { tr("choose a city in “My data”", "choisir une ville dans « Mes données »").into() };
        m.case(Champ::Effets, &format!("{} ({ou})", tr("Live", "Temps réel")), c.effets, x, y, l);
        y += 32;
        m.etiquette(tr("Intensity", "Intensité"), x, y, 70);
        m.liste(Champ::EffetsIntensite, &choix(["Discreet", "Normal", "Strong"], crate::effets::INTENSITES), c.effets_intensite, x + 76, y, 130);
        m.etiquette(tr("Try", "Essayer"), x + 224, y, 60);
        m.liste(Champ::EffetsEssai, &choix(["Real weather", "Sun", "Clouds", "Mist", "Rain", "Snow", "Storm"], crate::meteo::ESSAIS), c.effets_essai, x + 290, y, 150);
        y += 42;
        m.annuler(x, y);
        y += 40;
    } else if onglet == 2 {
        let (bas, animal) = compagnon::construire(&m, &c, x, y, l);
        y = bas;
        if animal {
            y = construire_animal(&m, &c, x, y, l);
        }
        #[cfg(feature = "perso")]
        if !animal && !compagnon::agent_visible() {
            let heures = heures();
            let heures: Vec<&str> = heures.iter().map(String::as_str).collect();
            m.intertitre(tr("Failure messages", "Messages de panne"), x, y, l);
            y += 26;
            m.case(Champ::Messages, tr("The cat reports problems (when it is shown)", "Le chat signale les problèmes (s'il est affiché)"), c.messages, x, y, l);
            y += 32;
            m.etiquette(tr("Quiet from", "Calme de"), x, y, 74);
            m.liste(Champ::CalmeDebut, &heures, usize::from(c.calme_debut), x + 76, y, 80);
            m.etiquette(tr("to", "à"), x + 166, y, 20);
            m.liste(Champ::CalmeFin, &heures, usize::from(c.calme_fin), x + 190, y, 80);
            m.bouton(Champ::MessageEssai, tr("Try a message", "Essayer un message"), x + 290, y - 4, 170);
            y += 40;
        }
    } else if onglet == 3 {
        y = donnees::construire(&m, &c, x, y, l);
    } else {
        y = construire_systeme(&m, &c, x, y, l);
    }
    lire(|e| {
        e.hauteur_min = m.px(y + 8);
        e.largeur = r.right;
    });
    if let Some(c) = focus.and_then(|ch| lire(|e| e.champs.iter().find(|x| x.0 == ch).map(|x| x.1))) {
        let _ = SetFocus(Some(h(c)));
    }
    SendMessageW(f, WM_SETREDRAW, Some(WPARAM(1)), None);
    regler_barre(f);
    let _ = RedrawWindow(Some(f), None, None, RDW_ERASE | RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_FRAME);
}

/// Les thèmes livrés que cette version propose (l'assistant de l'animal n'a de costume que pour eux).
fn themes_animal() -> Vec<usize> {
    crate::themes::liste().into_iter().map(|t| t.0).filter(|&i| i < crate::commun::THEMES.len()).collect()
}

unsafe fn construire_animal(m: &Mise, c: &Config, x: i32, mut y: i32, l: i32) -> i32 {
    m.intertitre(tr("My pet as the companion", "Mon animal comme compagnon"), x, y, l);
    y += 26;
    y = m.paragraphe(
        tr(
            "The companion can become your pet, in the theme's costume. The program sends nothing: you give the sheets and the photo to the image AI of your choice yourself.",
            "Le compagnon peut devenir votre animal, dans le costume du thème. Rien n'est envoyé par le programme : vous donnez vous-même les planches et la photo à l'IA d'images de votre choix.",
        ),
        x, y, l,
    );
    y += 6;
    let theme = lire(|e| e.assistant_theme).unwrap_or(crate::themes::theme(c.theme).style);
    m.etiquette(tr("Theme", "Thème"), x, y, 60);
    let rangs = themes_animal();
    let noms: Vec<&str> = rangs.iter().map(|&i| crate::themes::theme(i).nom()).collect();
    m.liste(Champ::AssistantTheme, &noms, rangs.iter().position(|&i| i == theme).unwrap_or(0), x + 66, y, 200);
    y += 38;
    m.bouton(Champ::AssistantPhoto, tr("Choose the photo…", "Choisir la photo…"), x, y, 170);
    let photo = crate::assistant::photo().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
    m.etiquette(photo.as_deref().unwrap_or(tr("no photo (optional)", "aucune photo (facultative)")), x + 182, y + 5, l - 182);
    y += 40;
    m.bouton(Champ::AssistantPreparer, tr("1. Prepare the folder", "1. Préparer le dossier"), x, y, 200);
    m.bouton(Champ::AssistantPrompts, tr("Prompts to copy", "Prompts à copier"), x + 212, y, 150);
    m.bouton(Champ::AssistantDossier, tr("Open the folder", "Ouvrir le dossier"), x + 374, y, 150);
    y += 36;
    m.bouton(Champ::AssistantDecouper, tr("2. Cut out the 8 pictures", "2. Découper les 8 images"), x, y, 200);
    m.bouton(Champ::AssistantInstaller, tr("3. Install", "3. Installer"), x + 212, y, 150);
    m.bouton(Champ::AssistantRetirer, tr("Remove my pet", "Retirer mon animal"), x + 374, y, 150);
    y += 40;
    let t = m.etiquette(&crate::assistant::message(), x, y, l);
    lire(|e| e.assistant = t.0 as isize);
    y += 32;
    m.intertitre(tr("Page scenery", "Décors des pages"), x, y, l);
    y += 28;
    m.bouton(Champ::AssistantDecors, tr("Scenery prompts", "Prompts des décors"), x, y, 200);
    m.etiquette(tr("after “Prepare the folder”", "après « Préparer le dossier »"), x + 212, y + 5, l - 212);
    y + 42
}

unsafe fn construire_systeme(m: &Mise, c: &Config, x: i32, mut y: i32, l: i32) -> i32 {
    m.etiquette(tr("Language", "Langue"), x, y, 130);
    m.liste(Champ::Langue, &[tr("Same as Windows", "Celle de Windows"), "English", "Français"], usize::from(c.langue), x + 140, y, 180);
    y += 32;
    m.etiquette(tr("Temperatures", "Températures"), x, y, 130);
    m.liste(Champ::Temperature, &[tr("As in my country", "Comme dans mon pays"), "°C", "°F"], usize::from(c.temperature), x + 140, y, 180);
    y += 36;
    m.case(Champ::Demarrage, tr("Start with Windows", "Démarrer avec Windows"), crate::autostart_get(), x, y, l);
    y += 28;
    m.case(Champ::PauseAuto, tr("Automatic pause (maximized window, full-screen game or video)", "Pause automatique (fenêtre maximisée, jeu ou vidéo en plein écran)"), c.pause_auto, x, y, l);
    y += 26;
    y = m.paragraphe(tr("A locked session always pauses everything.", "La session verrouillée met toujours tout en pause."), x + 20, y, l - 20);
    m.case(Champ::Leger, tr("Light mode (10 frames per second at most, no weather effects or transitions)", "Mode léger (10 images par seconde au plus, sans effets météo ni fondus)"), crate::materiel::est_leger(c), x, y, l);
    y += 28;
    m.case(Champ::Devant, tr("Keep this window on top", "Garder cette fenêtre au premier plan"), c.devant, x, y, l);
    y += 36;
    m.bouton(Champ::Accueil, tr("Open the welcome window again", "Rouvrir la fenêtre d'accueil"), x, y, 220);
    m.bouton(Champ::Pause, if crate::en_pause() { tr("Resume", "Reprendre") } else { tr("Pause", "Mettre en pause") }, x + 230, y, 140);
    m.bouton(Champ::Redemarrer, tr("Restart", "Redémarrer"), x + 380, y, 130);
    y += 44;
    m.intertitre(tr("Current usage of the program", "Consommation actuelle du programme"), x, y, l);
    y += 24;
    let t = m.etiquette(tr("measuring…", "mesure en cours…"), x, y, l);
    lire(|e| {
        e.conso = t.0 as isize;
        e.mesure = None;
    });
    rafraichir_conso();
    y += 34;
    lire(|e| e.maj_haut = m.px(y - 8));
    m.intertitre(&format!("{} {}", crate::nom::NOM, crate::nouveaute::VERSION), x, y, l);
    y += 24;
    if cfg!(feature = "perso") {
        y = m.paragraphe(&compile_le(), x, y, l) + 8;
    } else if crate::maj::active() {
        y = construire_maj(m, c, x, y, l);
    }
    m.intertitre(tr("Help and removal", "Aide et retrait"), x, y, l);
    y += 24;
    m.bouton(Champ::Diagnostic, tr("Copy the diagnostic", "Copier le diagnostic"), x, y, 200);
    m.bouton(Champ::ToutRetirer, tr("Remove everything…", "Tout retirer…"), x + 210, y, 160);
    y += 34;
    y = m.paragraphe(tr("Diagnostic: Windows version, screens, graphics card and pages. No name, folder, city or key.", "Diagnostic : version de Windows, écrans, carte graphique et pages. Ni nom, ni dossier, ni ville, ni clé."), x, y, l) + 8;
    if !cfg!(feature = "perso") {
        m.bouton(Champ::Avis, tr("Give feedback", "Donner mon avis"), x, y, 200);
        y += 34;
        y = m.paragraphe(
            tr(
                "A problem or an idea: this opens a GitHub page in your browser (sending needs a GitHub account). Nothing is attached: paste the diagnostic there if you wish (“Copy the diagnostic”).",
                "Un problème ou une idée : ouvre une page GitHub dans votre navigateur (l'envoi demande un compte GitHub). Rien n'est joint : collez-y le diagnostic si vous le souhaitez (« Copier le diagnostic »).",
            ),
            x, y, l,
        ) + 8;
    }
    m.intertitre(tr("Credits", "Mentions"), x, y, l);
    y += 24;
    for ligne in [
        tr("Weather: Open-Meteo.com, CC BY 4.0. City search: Open-Meteo, from GeoNames data, CC BY 4.0.", "Météo : Open-Meteo.com, CC BY 4.0. Recherche de ville : Open-Meteo, données GeoNames, CC BY 4.0."),
        tr("Space station orbit: CelesTrak.", "Orbite de la station spatiale : CelesTrak."),
        tr("Stars: Bright Star Catalogue (NASA HEASARC).", "Étoiles : Bright Star Catalogue (NASA HEASARC)."),
        tr("Fonts: Source Sans (Adobe, SIL Open Font License 1.1), Cambria and Segoe UI (supplied with Windows).", "Polices : Source Sans (Adobe, SIL Open Font License 1.1), Cambria et Segoe UI (fournies avec Windows)."),
    ] {
        y = m.paragraphe(ligne, x, y, l);
    }
    y += 6;
    m.annuler(x, y);
    y + 40
}

/// « Compilé le 30/12/2026 » : la date vient de build.rs.
fn compile_le() -> String {
    let d = env!("COMPILE_LE");
    if anglais() {
        format!("Built on {d}")
    } else {
        format!("Compilé le {}", d.split('-').rev().collect::<Vec<_>>().join("/"))
    }
}

/// Version publique : recherche des mises à jour et, s'il y en a une, ce qu'elle apporte et les trois choix.
unsafe fn construire_maj(m: &Mise, c: &Config, x: i32, mut y: i32, l: i32) -> i32 {
    let v = crate::maj::etat();
    m.case(Champ::AvisVersion, tr("Check for new versions once a day", "Vérifier les nouvelles versions une fois par jour"), c.avis_version, x, y, l);
    y += 26;
    m.case(Champ::VersionsEssai, tr("Receive test versions", "Recevoir les versions d'essai"), c.versions_essai, x, y, l);
    y += 30;
    let b = m.bouton(Champ::VerifierVersion, tr("Check now", "Vérifier maintenant"), x, y, 200);
    let _ = EnableWindow(b, !v.occupe);
    y += 36;
    // Hauteur fixe (trois lignes) : la phrase change sans que la fenêtre soit reconstruite.
    let t = m.creer(w!("STATIC"), &v.message, SS_NOPREFIX, x, y, l, 54, 0);
    lire(|e| e.maj_texte = t.0 as isize);
    y += 58;
    if let Some(o) = &v.offre {
        let mo = (o.taille as f64 / 1048576.0).ceil();
        let essai = if o.essai { tr(" · test version", " · version d'essai") } else { "" };
        m.intertitre(&format!("Version {} · {mo} {}{essai}", o.version, tr("MB", "Mo")), x, y, l);
        y += 24;
        // ES_MULTILINE, ES_AUTOVSCROLL, ES_READONLY.
        m.champ(Champ::Notes, w!("EDIT"), &lisible(&o.notes), 0x4 | 0x40 | 0x800 | WS_BORDER.0 | WS_VSCROLL.0, x, y, l, 130);
        y += 138;
        for (ch, texte, dx, large, actif) in [
            (Champ::MettreAJour, tr("Update", "Mettre à jour"), 0, 160, !v.occupe),
            (Champ::PlusTard, tr("Later", "Plus tard"), 170, 130, v.proposer),
            (Champ::Ignorer, tr("Skip this version", "Ignorer cette version"), 310, 180, !v.occupe),
        ] {
            let b = m.bouton(ch, texte, x + dx, y, large);
            let _ = EnableWindow(b, actif);
        }
        y += 38;
    }
    lire(|e| e.maj_vue = Some(v));
    y + 4
}

/// Les notes d'une version (Markdown) en texte simple, pour une zone de texte de Windows.
fn lisible(notes: &str) -> String {
    let lignes: Vec<String> = notes
        .trim()
        .lines()
        .map(|ligne| {
            let fin = ligne.trim_start();
            let retrait = &ligne[..ligne.len() - fin.len()];
            let texte = if fin.starts_with('#') {
                fin.trim_start_matches('#').trim_start().to_string()
            } else if let Some(puce) = fin.strip_prefix("- ").or_else(|| fin.strip_prefix("* ")) {
                format!("{retrait}• {puce}")
            } else {
                ligne.to_string()
            };
            texte.replace("**", "").replace('`', "").trim_end().to_string()
        })
        .collect();
    if lignes.is_empty() {
        tr("No notes for this version.", "Pas de notes pour cette version.").into()
    } else {
        lignes.join("\r\n")
    }
}

/// Une fois par seconde : la phrase, et toute la section quand l'offre ou les boutons changent.
unsafe fn rafraichir_maj(f: HWND) {
    let (cible, avant) = lire(|e| (e.maj_texte, e.maj_vue.clone()));
    let Some(avant) = avant.filter(|_| cible != 0) else { return };
    let v = crate::maj::etat();
    if (&avant.offre, avant.occupe, avant.proposer) != (&v.offre, v.occupe, v.proposer) {
        construire();
        ajuster_hauteur(f);
    } else if avant.message != v.message {
        let _ = SetWindowTextW(h(cible), &HSTRING::from(v.message.as_str()));
        lire(|e| e.maj_vue = Some(v));
    }
}

unsafe fn rafraichir_assistant() {
    let cible = lire(|e| e.assistant);
    if cible != 0 {
        let _ = SetWindowTextW(h(cible), &HSTRING::from(crate::assistant::message()));
    }
}

// ---------------------------------------------------------------- consommation

unsafe fn rafraichir_conso() {
    let cible = lire(|e| e.conso);
    if cible == 0 {
        return;
    }
    let p = GetCurrentProcess();
    let (mut a, mut b, mut noyau, mut util) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    let _ = GetProcessTimes(p, &mut a, &mut b, &mut noyau, &mut util);
    let n = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    let total = n(noyau) + n(util);
    let maintenant = Instant::now();
    let avant = lire(|e| e.mesure.replace((maintenant, total)));
    let mut mem = PROCESS_MEMORY_COUNTERS_EX::default();
    let taille = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let _ = GetProcessMemoryInfo(p, (&mut mem as *mut PROCESS_MEMORY_COUNTERS_EX).cast::<PROCESS_MEMORY_COUNTERS>(), taille);
    let cpu = match avant {
        Some((t, v)) => {
            let p = (total - v) as f64 / 1e5 / maintenant.duration_since(t).as_secs_f64().max(0.1);
            format!("{p:.1} % {}", tr("of one core", "d'un cœur"))
        }
        None => tr("processor: measuring…", "processeur : mesure…").into(),
    };
    let (vue, privee) = (mem.WorkingSetSize as f64 / 1048576.0, mem.PrivateUsage as f64 / 1048576.0);
    let s = if anglais() {
        format!("{cpu} · memory {vue:.0} MB (private {privee:.0} MB), this window included")
    } else {
        format!("{cpu} · mémoire {vue:.0} Mo (privée {privee:.0} Mo), fenêtre comprise").replace('.', ",")
    };
    let _ = SetWindowTextW(h(cible), &HSTRING::from(s));
}

// ---------------------------------------------------------------- changements

/// Applique une modification, en gardant de quoi l'annuler.
fn changer(ch: Champ, f: impl FnOnce(&mut Config)) {
    let avant = crate::config();
    let mut c = avant;
    f(&mut c);
    if c == avant {
        return;
    }
    lire(|e| {
        let meme = e.dernier.map(|(d, t)| d == ch && matches!(ch, Champ::Vitesse | Champ::Amplitude) && t.elapsed().as_millis() < 1500);
        if meme != Some(true) {
            e.annulations.push(avant);
            if e.annulations.len() > 50 {
                e.annulations.remove(0);
            }
        }
        e.dernier = Some((ch, Instant::now()));
    });
    crate::appliquer(c);
}

/// Réglage Cerveau d'un écran ; en panorama, les écrans qui le partagent suivent.
fn changer_cerveau(ch: Champ, ecran: usize, f: impl FnOnce(&mut Cfg)) {
    changer(ch, |c| {
        let avant = c.ecrans[ecran].cerveau;
        f(&mut c.ecrans[ecran].cerveau);
        let apres = c.ecrans[ecran].cerveau;
        if avant.panorama || apres.panorama {
            for e in c.ecrans.iter_mut() {
                if e.page == CERVEAU {
                    e.cerveau = apres;
                }
            }
        }
    });
}

unsafe fn action(ch: Champ, valeur: usize) {
    let Some(f) = poignee() else { return };
    let (sel, onglet) = lire(|e| (e.ecran, e.onglet));
    let coche = valeur != 0;
    let mut reconstruire = false;
    match ch {
        Champ::Onglet(n) => {
            lire(|e| (e.onglet, e.defile) = (n, 0));
            reconstruire = true;
        }
        Champ::Devant => {
            changer(ch, |c| c.devant = coche);
            placer_devant(f, coche);
        }
        Champ::EcranChoisi => {
            lire(|e| e.ecran = valeur);
            reconstruire = true;
        }
        Champ::Page(p) => {
            changer(ch, |c| {
                c.ecrans[sel].page = p;
                // Un écran qui rejoint un panorama en prend les réglages.
                let pano = c.ecrans.iter().enumerate().find(|(i, e)| *i != sel && e.page == CERVEAU && e.cerveau.panorama).map(|(_, e)| e.cerveau);
                if let (true, Some(p)) = (p == CERVEAU, pano) {
                    c.ecrans[sel].cerveau = p;
                }
            });
            reconstruire = true;
        }
        Champ::Partout => {
            changer(ch, |c| c.ecrans = [c.ecrans[sel]; crate::config::MAX_ECRANS]);
            reconstruire = true;
        }
        Champ::Alterne(p) => {
            changer(ch, |c| {
                let a = &mut c.ecrans[sel].alternance;
                *a = if coche { *a | 1 << p } else { *a & !(1 << p) };
            });
            reconstruire = true;
        }
        Champ::AlterneDuree => changer(ch, |c| c.ecrans[sel].alternance_duree = valeur.min(3)),
        Champ::Masque => changer(ch, |c| c.masque = coche),
        Champ::CielOption(b) => changer(ch, |c| {
            let o = &mut c.ecrans[sel].ciel;
            *o = if coche { *o | b } else { *o & !b };
        }),
        Champ::MusiqueOption(b) => changer(ch, |c| {
            let o = &mut c.ecrans[sel].musique;
            *o = if coche { *o | b } else { *o & !b };
        }),
        Champ::MusiqueAuto => changer(ch, |c| c.musique_auto = coche),
        Champ::AssistantTheme => lire(|e| e.assistant_theme = themes_animal().get(valeur).copied()),
        Champ::AssistantPhoto => {
            crate::assistant::choisir_photo(f);
            reconstruire = true;
        }
        Champ::AssistantPreparer | Champ::AssistantDossier | Champ::AssistantPrompts | Champ::AssistantDecors | Champ::AssistantDecouper | Champ::AssistantInstaller | Champ::AssistantRetirer => {
            use crate::assistant as a;
            let t = lire(|e| e.assistant_theme).unwrap_or(crate::themes::theme(crate::config().theme).style);
            match ch {
                Champ::AssistantPreparer => a::preparer(t),
                Champ::AssistantDossier => a::ouvrir_dossier(t, ""),
                Champ::AssistantPrompts => a::ouvrir_dossier(t, "prompts.txt"),
                Champ::AssistantDecors => a::ouvrir_dossier(t, "decors.txt"),
                Champ::AssistantDecouper => a::lancer_decoupe(t),
                Champ::AssistantInstaller => a::installer(t),
                _ => a::retirer(t),
            }
            rafraichir_assistant();
        }
        Champ::AtelierOption(b) => changer(ch, |c| {
            let o = &mut c.ecrans[sel].atelier;
            *o = if coche { *o | b } else { *o & !b };
        }),
        Champ::MusiqueEcran => changer(ch, |c| c.musique_ecran = valeur),
        Champ::Chat => changer(ch, |c| c.chat = coche),
        Champ::Effets => changer(ch, |c| c.effets = coche),
        Champ::EffetsIntensite => changer(ch, |c| c.effets_intensite = valeur.min(2)),
        Champ::EffetsEssai => changer(ch, |c| c.effets_essai = valeur.min(6)),
        Champ::Messages => changer(ch, |c| c.messages = coche),
        Champ::CalmeDebut => changer(ch, |c| c.calme_debut = valeur.min(23) as u8),
        Champ::CalmeFin => changer(ch, |c| c.calme_fin = valeur.min(23) as u8),
        Champ::MessageEssai => {
            crate::essayer_message();
        }
        // Réactiver les scènes applique tout de suite celle de l'heure.
        Champ::Scenes => changer(ch, |c| (c.scenes_actives, c.scene_appliquee) = (coche, 3)),
        Champ::PanneSuivi => changer(ch, |c| c.panne_suivi = coche),
        Champ::PanneEcran => changer(ch, |c| c.panne_ecran = valeur),
        Champ::SceneDebut0 => changer(ch, |c| c.scenes[0].debut = valeur.min(23) as u8),
        Champ::SceneDebut1 => changer(ch, |c| c.scenes[1].debut = valeur.min(23) as u8),
        Champ::SceneDebut2 => changer(ch, |c| c.scenes[2].debut = valeur.min(23) as u8),
        Champ::SceneLum0 => changer(ch, |c| c.scenes[0].luminosite = valeur.min(4)),
        Champ::SceneLum1 => changer(ch, |c| c.scenes[1].luminosite = valeur.min(4)),
        Champ::SceneLum2 => changer(ch, |c| c.scenes[2].luminosite = valeur.min(4)),
        Champ::SceneCapture0 => changer(ch, |c| crate::scenes::photographier(c, 0)),
        Champ::SceneCapture1 => changer(ch, |c| crate::scenes::photographier(c, 1)),
        Champ::SceneCapture2 => changer(ch, |c| crate::scenes::photographier(c, 2)),
        Champ::Theme(t) => {
            changer(ch, |c| c.theme = t);
            reconstruire = true;
        }
        Champ::ThemeImporter => reconstruire = crate::partage::importer_theme(f),
        Champ::Partager => crate::partage::partager(),
        Champ::ThemeHasard => changer(ch, |c| c.theme_hasard = coche),
        Champ::Style => {
            changer_cerveau(ch, sel, |v| cerveau::apply_style_preset(v, valeur));
            reconstruire = true;
        }
        Champ::Fluidite => changer_cerveau(ch, sel, |v| v.fps = valeur.min(3)),
        Champ::Vitesse => changer_cerveau(ch, sel, |v| v.speed = valeur.min(3)),
        Champ::Amplitude => changer_cerveau(ch, sel, |v| v.amp = valeur.min(3)),
        Champ::Panorama => changer_cerveau(ch, sel, |v| v.panorama = coche),
        Champ::JourNuit => changer_cerveau(ch, sel, |v| v.auto_daynight = coche),
        Champ::Curseur => changer_cerveau(ch, sel, |v| v.cursor_react = coche),
        Champ::Noeuds => changer_cerveau(ch, sel, |v| v.mix_nodes = valeur),
        Champ::Liens => changer_cerveau(ch, sel, |v| v.mix_links = valeur),
        Champ::Impulsions => changer_cerveau(ch, sel, |v| v.mix_pulses = valeur),
        Champ::Teinte => changer_cerveau(ch, sel, |v| v.tint = valeur.min(4)),
        Champ::Taille => changer_cerveau(ch, sel, |v| v.size = valeur.min(2)),
        Champ::Element(i) => changer_cerveau(ch, sel, |v| v.elems = if coche { v.elems | 1 << i } else { v.elems & !(1 << i) }),
        Champ::SuiviAnim => changer(ch, |c| c.ecrans[sel].suivi_anim = valeur.min(2)),
        Champ::SuiviFrise => changer(ch, |c| c.ecrans[sel].suivi_frise = coche),
        Champ::PerfPeriode => changer(ch, |c| c.ecrans[sel].perf_periode = valeur.min(3)),
        Champ::PerfProgrammes => changer(ch, |c| c.ecrans[sel].perf_programmes = coche),
        Champ::PerfSombre => changer(ch, |c| c.ecrans[sel].perf_sombre = coche),
        Champ::Fins => {
            lire(|e| e.fins = !e.fins);
            reconstruire = true;
        }
        Champ::Auto => {
            lire(|e| e.auto = !e.auto);
            reconstruire = true;
        }
        Champ::Langue => {
            changer(ch, |c| c.langue = valeur.min(2) as u8);
            let _ = SetWindowTextW(f, &HSTRING::from(format!("{} · {}", crate::nom::NOM, tr("settings", "réglages"))));
            reconstruire = true;
        }
        Champ::AvisVersion => changer(ch, |c| c.avis_version = coche),
        Champ::VersionsEssai => changer(ch, |c| c.versions_essai = coche),
        Champ::VerifierVersion => {
            crate::maj::verifier_maintenant(crate::config().versions_essai);
            reconstruire = true;
        }
        Champ::MettreAJour => {
            crate::maj::mettre_a_jour();
            reconstruire = true;
        }
        Champ::PlusTard => {
            crate::maj::plus_tard();
            reconstruire = true;
        }
        Champ::Ignorer => {
            crate::maj::ignorer();
            reconstruire = true;
        }
        Champ::Notes => {}
        // L'accueil change les mêmes réglages : cette fenêtre lui laisse la place.
        Champ::Accueil => {
            crate::accueil::ouvrir();
            let _ = PostMessageW(Some(f), WM_CLOSE, WPARAM(0), LPARAM(0));
            return;
        }
        Champ::Annuler => {
            if let Some(mut c) = lire(|e| {
                e.dernier = None;
                e.annulations.pop()
            }) {
                c.fenetre = crate::config().fenetre;
                crate::appliquer(c);
                placer_devant(f, c.devant);
            }
            reconstruire = true;
        }
        Champ::Reinitialiser => {
            if onglet == 0 {
                changer(ch, |c| {
                    let e = &mut c.ecrans[sel];
                    let d = Ecran::DEFAULT;
                    match e.page {
                        CERVEAU => e.cerveau = d.cerveau,
                        #[cfg(feature = "perso")]
                        SUIVI => (e.suivi_anim, e.suivi_frise) = (d.suivi_anim, d.suivi_frise),
                        #[cfg(feature = "perso")]
                        ACTIONS => (e.alternance, e.alternance_duree) = (0, d.alternance_duree),
                        HORLOGE => {}
                        CIEL => e.ciel = d.ciel,
                        MUSIQUE => e.musique = d.musique,
                        ATELIER => e.atelier = d.atelier,
                        _ => (e.perf_periode, e.perf_programmes, e.perf_sombre) = (d.perf_periode, d.perf_programmes, d.perf_sombre),
                    }
                });
            }
            reconstruire = true;
        }
        Champ::Demarrage => crate::autostart_set(coche),
        Champ::Temperature => changer(ch, |c| c.temperature = valeur.min(2) as u8),
        Champ::Leger => changer(ch, |c| {
            crate::materiel::appliquer_leger(c);
            if !coche {
                let d = Config::DEFAULT;
                (c.fluidite_max, c.effets, c.transitions) = (d.fluidite_max, d.effets, d.transitions);
            }
        }),
        Champ::Diagnostic => {
            let fait = crate::diagnostic::copier(f, &crate::diagnostic());
            let t = if fait { tr("Copied", "Copié") } else { tr("Copy failed", "Échec de la copie") };
            if let Some(b) = lire(|e| e.champs.iter().find(|x| x.0 == ch).map(|x| x.1)) {
                let _ = SetWindowTextW(h(b), &HSTRING::from(t));
            }
        }
        Champ::Avis => crate::diagnostic::donner_avis(),
        Champ::ToutRetirer => crate::retirer::tout_retirer(f),
        Champ::PauseAuto => changer(ch, |c| c.pause_auto = coche),
        Champ::Transitions => changer(ch, |c| c.transitions = coche),
        #[cfg(not(feature = "perso"))]
        Champ::ActionsTri | Champ::ActionsCompte | Champ::ActionsEuros | Champ::Portefeuille(_) => {}
        #[cfg(feature = "perso")]
        Champ::ActionsTri => changer(ch, |c| c.actions_tri = valeur.min(3)),
        #[cfg(feature = "perso")]
        Champ::ActionsCompte => changer(ch, |c| c.actions_compte = valeur.min(32)),
        #[cfg(feature = "perso")]
        Champ::ActionsEuros => changer(ch, |c| c.actions_euros = coche),
        #[cfg(feature = "perso")]
        Champ::Portefeuille(i) => crate::bourse::portefeuille::lancer(usize::from(i)),
        Champ::Luminosite => changer(ch, |c| c.luminosite = valeur.min(4)),
        Champ::FluiditeMax => changer(ch, |c| c.fluidite_max = valeur.min(3)),
        Champ::Pause => {
            crate::basculer_pause();
            reconstruire = true;
        }
        Champ::Redemarrer => crate::redemarrer(),
        Champ::Compagnon(id) => reconstruire = compagnon::action(f, id, valeur),
        Champ::Donnees(id) => reconstruire = donnees::action(f, id, valeur),
    }
    // Le bouton « Annuler » devient actif sans reconstruire la fenêtre.
    let annuler = lire(|e| e.champs.iter().find(|x| x.0 == Champ::Annuler).map(|x| (x.1, !e.annulations.is_empty())));
    if let Some((b, actif)) = annuler {
        let _ = EnableWindow(h(b), actif);
    }
    if reconstruire {
        let _ = PostMessageW(Some(f), RECONSTRUIRE, WPARAM(0), LPARAM(0));
    }
}

unsafe fn memoriser_place(f: HWND) {
    let mut r = RECT::default();
    if IsIconic(f).as_bool() || IsZoomed(f).as_bool() || GetWindowRect(f, &mut r).is_err() {
        return;
    }
    let mut c = crate::config();
    let place = [r.left, r.top, r.right - r.left, r.bottom - r.top];
    if c.fenetre != place {
        c.fenetre = place;
        crate::appliquer(c);
    }
}

unsafe extern "system" fn procedure(f: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let (id, code) = (wp.0 & 0xFFFF, (wp.0 >> 16) as u32);
            // Entrée dans la ville : chercher. Échap : fermer.
            if lp.0 == 0 && id == IDOK.0 as usize {
                donnees::entree(f);
                return LRESULT(0);
            }
            if lp.0 == 0 && id == IDCANCEL.0 as usize {
                let _ = PostMessageW(Some(f), WM_CLOSE, WPARAM(0), LPARAM(0));
                return LRESULT(0);
            }
            let enfant = HWND(lp.0 as *mut _);
            let champ = id.checked_sub(100).and_then(|i| lire(|e| e.champs.get(i).map(|x| x.0)));
            let Some(champ) = champ else { return LRESULT(0) };
            let mut classe = [0u16; 16];
            let n = GetClassNameW(enfant, &mut classe).max(0) as usize;
            if String::from_utf16_lossy(&classe[..n.min(16)]).eq_ignore_ascii_case("ComboBox") {
                if code == CBN_SELCHANGE {
                    let v = SendMessageW(enfant, CB_GETCURSEL, None, None).0.max(0) as usize;
                    action(champ, v);
                }
            } else if code == EN_KILLFOCUS {
                if let Champ::Donnees(id) = champ {
                    donnees::quitter(f, id);
                } else if let Champ::Compagnon(id) = champ {
                    compagnon::quitter(id);
                }
            } else if code == BN_CLICKED {
                let v = SendMessageW(enfant, BM_GETCHECK, None, None).0.max(0) as usize;
                action(champ, v);
            }
            LRESULT(0)
        }
        WM_DRAWITEM => {
            dessiner_vignette(&*(lp.0 as *const DRAWITEMSTRUCT));
            LRESULT(1)
        }
        WM_VSCROLL => {
            let mut si = SCROLLINFO { cbSize: std::mem::size_of::<SCROLLINFO>() as u32, fMask: SIF_ALL, ..Default::default() };
            let _ = GetScrollInfo(f, SB_VERT, &mut si);
            let ligne = (40.0 * ppp(f) as f32 / 96.0) as i32;
            let page = si.nPage as i32 - ligne;
            let vers = match SCROLLBAR_COMMAND((wp.0 & 0xFFFF) as i32) {
                SB_LINEUP => si.nPos - ligne,
                SB_LINEDOWN => si.nPos + ligne,
                SB_PAGEUP => si.nPos - page,
                SB_PAGEDOWN => si.nPos + page,
                SB_THUMBTRACK | SB_THUMBPOSITION => si.nTrackPos,
                SB_TOP => 0,
                SB_BOTTOM => si.nMax,
                _ => si.nPos,
            };
            defiler(f, vers);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let crans = ((wp.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            let pos = lire(|e| e.defile);
            defiler(f, pos - (crans * 90.0 * ppp(f) as f32 / 96.0) as i32);
            LRESULT(0)
        }
        WM_HSCROLL => {
            let enfant = lp.0;
            let champ = lire(|e| e.champs.iter().find(|x| x.1 == enfant).map(|x| x.0));
            if let Some(champ) = champ {
                let v = SendMessageW(h(enfant), TBM_GETPOS, None, None).0.max(0) as usize;
                let noms = if champ == Champ::Vitesse { vitesses() } else { amplitudes() };
                if let Some(t) = lire(|e| e.valeurs.iter().find(|x| x.0 == champ).map(|x| x.1)) {
                    let _ = SetWindowTextW(h(t), &HSTRING::from(noms[v.min(3)]));
                }
                action(champ, v);
            }
            LRESULT(0)
        }
        CHOISIR => {
            lire(|e| e.ecran = wp.0);
            construire();
            ajuster_hauteur(f);
            LRESULT(0)
        }
        RECONSTRUIRE => {
            if wp.0 == 1 {
                donnees::recevoir();
            }
            construire();
            ajuster_hauteur(f);
            LRESULT(0)
        }
        // Une zone de texte en lecture seule passe aussi par là ; son fond doit rester plein pour défiler.
        WM_CTLCOLORSTATIC if lire(|e| e.champs.iter().any(|x| x.0 == Champ::Notes && x.1 == lp.0)) => {
            SetBkColor(HDC(wp.0 as *mut _), COLORREF(GetSysColor(COLOR_WINDOW)));
            LRESULT(GetSysColorBrush(COLOR_WINDOW).0 as isize)
        }
        WM_CTLCOLORSTATIC => {
            SetBkMode(HDC(wp.0 as *mut _), TRANSPARENT);
            LRESULT(GetSysColorBrush(COLOR_WINDOW).0 as isize)
        }
        WM_SIZE => {
            let largeur = (lp.0 & 0xFFFF) as i32;
            let change = lire(|e| e.largeur != 0 && e.largeur != largeur);
            if change && wp.0 as u32 != SIZE_MINIMIZED {
                construire();
            } else if wp.0 as u32 != SIZE_MINIMIZED {
                regler_barre(f);
            }
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let k = ppp(f) as f32 / 96.0;
            let mmi = &mut *(lp.0 as *mut MINMAXINFO);
            mmi.ptMinTrackSize = POINT { x: (660.0 * k) as i32, y: (320.0 * k) as i32 };
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let r = &*(lp.0 as *const RECT);
            polices(f);
            let _ = SetWindowPos(f, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            construire();
            LRESULT(0)
        }
        WM_TIMER => {
            rafraichir_assistant();
            rafraichir_conso();
            rafraichir_maj(f);
            LRESULT(0)
        }
        WM_EXITSIZEMOVE => {
            memoriser_place(f);
            LRESULT(0)
        }
        WM_CLOSE => {
            memoriser_place(f);
            // Un champ en cours de saisie est enregistré.
            let _ = SetFocus(Some(f));
            let _ = DestroyWindow(f);
            LRESULT(0)
        }
        WM_DESTROY => {
            let (police, titre) = lire(|e| {
                e.hwnd = 0;
                e.hauteur_min = 0;
                e.champs = Vec::new();
                e.valeurs = Vec::new();
                e.annulations = Vec::new();
                e.conso = 0;
                e.assistant = 0;
                (e.maj_texte, e.maj_vue) = (0, None);
                (std::mem::take(&mut e.police), std::mem::take(&mut e.titre))
            });
            for p in [police, titre] {
                let _ = DeleteObject(HGDIOBJ(p as *mut _));
            }
            if let Ok(mut m) = MINIS.lock() {
                *m = None;
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(f, msg, wp, lp),
    }
}

// ---------------------------------------------------------------- plan des écrans

/// Cases des écrans, à leur disposition réelle, dans une zone de taille donnée.
fn cases(zone: RECT) -> Vec<RECT> {
    let e = crate::accueil::ecrans();
    let (Some(x0), Some(y0)) = (e.iter().map(|r| r.left).min(), e.iter().map(|r| r.top).min()) else { return Vec::new() };
    let x1 = e.iter().map(|r| r.right).max().unwrap_or(1);
    let y1 = e.iter().map(|r| r.bottom).max().unwrap_or(1);
    let k = ((zone.right - 8) as f32 / (x1 - x0) as f32).min((zone.bottom - 8) as f32 / (y1 - y0) as f32);
    let dx = (zone.right as f32 - (x1 - x0) as f32 * k) * 0.5;
    let dy = (zone.bottom as f32 - (y1 - y0) as f32 * k) * 0.5;
    e.iter()
        .map(|r| RECT {
            left: (dx + (r.left - x0) as f32 * k) as i32 + 2,
            top: (dy + (r.top - y0) as f32 * k) as i32 + 2,
            right: (dx + (r.right - x0) as f32 * k) as i32 - 2,
            bottom: (dy + (r.bottom - y0) as f32 * k) as i32 - 2,
        })
        .collect()
}

unsafe extern "system" fn procedure_plan(f: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let mut zone = RECT::default();
    let _ = GetClientRect(f, &mut zone);
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(f, &mut ps);
            let (police, titre, sel) = lire(|e| (e.police, e.titre, e.ecran));
            let c = crate::accueil::reglages();
            let ecrans = crate::accueil::ecrans();
            SetBkMode(dc, TRANSPARENT);
            for (i, r) in cases(zone).into_iter().enumerate() {
                let choisi = i == sel;
                let fond = CreateSolidBrush(COLORREF(if choisi { 0x00_38_24_14 } else { 0x00_f0_ee_ec }));
                let bord = CreatePen(PS_SOLID, if choisi { 3 } else { 1 }, COLORREF(if choisi { 0x00_5c_96_b8 } else { 0x00_90_88_80 }));
                let (ancien_f, ancien_b) = (SelectObject(dc, fond.into()), SelectObject(dc, bord.into()));
                let _ = RoundRect(dc, r.left, r.top, r.right, r.bottom, 8, 8);
                SelectObject(dc, ancien_f);
                SelectObject(dc, ancien_b);
                let _ = DeleteObject(fond.into());
                let _ = DeleteObject(bord.into());
                SetTextColor(dc, COLORREF(if choisi { 0x00_cc_e6_f1 } else { 0x00_20_20_20 }));
                let milieu = (r.top + r.bottom) / 2;
                let ligne = (r.bottom - r.top).min(120) / 5;
                let e = &ecrans[i];
                let textes = [
                    (titre, nom_page(c.ecrans[i].page).to_string(), milieu - ligne - 6),
                    (police, format!("{} {} · {}×{}", tr("Screen", "Écran"), i + 1, e.right - e.left, e.bottom - e.top), milieu + 4),
                ];
                for (p, s, y) in textes {
                    let avant = SelectObject(dc, HGDIOBJ(p as *mut _));
                    let mut u: Vec<u16> = s.encode_utf16().collect();
                    let mut boite = RECT { left: r.left, top: y, right: r.right, bottom: y + 26 };
                    DrawTextW(dc, &mut u, &mut boite, DT_CENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                    SelectObject(dc, avant);
                }
            }
            let _ = EndPaint(f, &ps);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
            if let Some(i) = cases(zone).iter().position(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom) {
                if let Some(p) = poignee() {
                    let _ = PostMessageW(Some(p), CHOISIR, WPARAM(i), LPARAM(0));
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(f, msg, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn notes_lisibles() {
        assert_eq!(super::lisible("## Titre\n\n- **gras** et `code`\n  * sous-point\n"), "Titre\r\n\r\n• gras et code\r\n  • sous-point");
    }
}
