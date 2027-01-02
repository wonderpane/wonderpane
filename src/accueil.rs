// Premier lancement : le bureau est déjà en place ; cette petite fenêtre propose trois choix (ville, thème,
// page de chaque écran). Chaque choix s'applique aussitôt. Contrôles Windows natifs, détruits à la fermeture.
use std::cell::RefCell;
use std::sync::Mutex;

use windows::core::{w, Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::commun;
use crate::config::{self, Config, CIEL, HORLOGE, MUSIQUE, PERFS};
use crate::langue::tr;
use crate::lieu::{self, Trouve};

const C_EST_PARTI: usize = 1; // Entrée
const PLUS_TARD: usize = 2; // Échap
const VILLE: usize = 10;
const CHERCHER: usize = 11;
const LISTE: usize = 12;
const THEME: usize = 100; // + rang dans commun::THEMES
const PAGE: usize = 200; // + rang de l'écran
const TROUVE: u32 = WM_APP + 1;
/// Vignettes : largeur, hauteur, pas (unités à 96 ppp).
const VIGNETTE: (i32, i32, i32) = (184, 104, 196);
const HAUT_THEMES: i32 = 232;
const LARGEUR: i32 = 624;

/// Première installation : une page par écran (l'écran principal d'abord), le compagnon visible et pas de
/// scènes horaires, qui déferaient un choix fait à la main. La version `perso` garde les siens.
pub fn defauts(c: &mut Config, principal: &[bool]) {
    if cfg!(feature = "perso") {
        return;
    }
    let premier = principal.iter().position(|&p| p).unwrap_or(0);
    let ordre = std::iter::once(premier).chain((0..config::MAX_ECRANS).filter(|&i| i != premier));
    for (rang, i) in ordre.enumerate() {
        c.ecrans[i].page = if i < principal.len() { *[HORLOGE, CIEL, PERFS, MUSIQUE].get(rang).unwrap_or(&HORLOGE) } else { HORLOGE };
    }
    c.scenes_actives = false;
    c.chat = true;
    crate::scenes::initialiser(c);
}

/// Les thèmes livrés dans l'ordre des vignettes, le steampunk d'abord.
fn themes() -> &'static [usize] {
    &[5, 2, 0, 1, 3, 4]
}

fn nom_theme(i: usize) -> &'static str {
    let (dossier, nom) = commun::THEMES[i];
    let en = match dossier {
        "astrolabe" => "Celestial astrolabe",
        "cortex" => "Cortex & synapses",
        "bokeh" => "Bokeh & dew",
        "topographie" => "Night topography",
        "encre" => "Ink & gold leaf",
        _ => "Steampunk",
    };
    tr(en, nom)
}

/// Les réglages en cours, ou ceux d'un premier lancement sur trois écrans pour `--apercu`.
pub fn reglages() -> Config {
    let mut c = crate::config();
    if crate::ecrans().is_empty() {
        defauts(&mut c, &[false, true, false]);
    }
    c
}

pub fn nom_page(p: u8) -> &'static str {
    let en = ["None", "Brain", "Monitoring", "Performance", "Stocks", "Sky", "Music", "Workshop", "Clock"];
    tr(en[usize::from(p)], config::PAGES[usize::from(p)])
}

struct Vignette {
    theme: usize,
    w: i32,
    h: i32,
    pixels: Vec<u8>,
}

#[derive(Default)]
struct Etat {
    hwnd: isize,
    police: isize,
    titre: isize,
    vignettes: Vec<Vignette>,
    trouves: Vec<Trouve>,
    /// La ville saisie a été cherchée.
    cherchee: String,
    fermer_apres: bool,
    /// Points par pouce utilisés : réduits si la fenêtre ne tient pas sur l'écran.
    dpi: i32,
}

thread_local! {
    static ETAT: RefCell<Etat> = RefCell::new(Etat::default());
}

/// Réponse du fil de recherche.
static REPONSE: Mutex<Option<Option<Vec<Trouve>>>> = Mutex::new(None);

fn lire<T>(f: impl FnOnce(&mut Etat) -> T) -> T {
    ETAT.with(|e| f(&mut e.borrow_mut()))
}

pub fn poignee() -> Option<HWND> {
    let v = ETAT.with(|e| e.try_borrow().map(|e| e.hwnd).unwrap_or(0));
    (v != 0).then_some(HWND(v as *mut _))
}

/// Les écrans, ou trois écrans d'exemple pour `--apercu`.
pub fn ecrans() -> Vec<RECT> {
    let e = crate::ecrans();
    if !e.is_empty() {
        return e;
    }
    (0..3).map(|i| RECT { left: 1920 * i, top: 0, right: 1920 * (i + 1), bottom: 1080 }).collect()
}

unsafe fn vignette(theme: usize, w: i32, h: i32) -> Option<Vignette> {
    let chemin = commun::racine().join("images").join("themes").join(commun::THEMES[theme].0).join("ciel.jpeg");
    Some(Vignette { theme, w, h, pixels: reduire(&chemin, w, h)? })
}

/// Une image réduite à `w` × `h`, en BGRA. COM doit être initialisé sur le fil appelant.
pub unsafe fn reduire(chemin: &std::path::Path, w: i32, h: i32) -> Option<Vec<u8>> {
    let f = commun::wic()?;
    let dec = f.CreateDecoderFromFilename(&HSTRING::from(chemin.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
    let reduit = f.CreateBitmapScaler().ok()?;
    reduit.Initialize(&commun::trame(&dec).ok()?, w as u32, h as u32, WICBitmapInterpolationModeFant).ok()?;
    let conv = f.CreateFormatConverter().ok()?;
    let source: IWICBitmapSource = reduit.cast().ok()?;
    conv.Initialize(&source, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    conv.CopyPixels(std::ptr::null(), w as u32 * 4, &mut pixels).ok()?;
    Some(pixels)
}

pub fn entete(w: i32, h: i32) -> BITMAPINFO {
    let mut b = BITMAPINFO::default();
    b.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
    b
}

pub fn ouvrir() {
    unsafe {
        if let Some(f) = poignee() {
            let _ = SetForegroundWindow(f);
            return;
        }
        if let Some(f) = creer(false) {
            let _ = ShowWindow(f, SW_SHOW);
            let _ = SetForegroundWindow(f);
        }
    }
}

/// Lignes de la partie « pages » : deux écrans par ligne.
fn hauteurs(n: usize) -> (i32, i32, i32) {
    let rangs = themes().len().div_ceil(3) as i32;
    let pages = HAUT_THEMES + rangs * 134 + 4;
    let listes = pages + 110;
    (pages, listes, listes + (n as i32 + 1) / 2 * 32 + 8)
}

unsafe fn creer(capture: bool) -> Option<HWND> {
    let hinst: HINSTANCE = GetModuleHandleW(None).ok()?.into();
    let classe = w!("AccueilFond");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(procedure),
        hInstance: hinst,
        lpszClassName: classe,
        hbrBackground: HBRUSH((COLOR_WINDOW.0 + 1) as *mut _),
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        hIcon: crate::make_icon().unwrap_or_default(),
        ..Default::default()
    };
    RegisterClassW(&wc);
    let titre = HSTRING::from(format!("{} {}", tr("Welcome to", "Bienvenue dans"), crate::nom::NOM));
    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
    let ex = if capture { WS_EX_TOOLWINDOW } else { WS_EX_CONTROLPARENT };
    let place = if capture { -32000 } else { CW_USEDEFAULT };
    let f = CreateWindowExW(ex, classe, &titre, style, place, place, 400, 300, None, None, Some(hinst), None).ok()?;
    let ecrans = ecrans();
    let n = ecrans.len().min(config::MAX_ECRANS);
    let (haut_pages, haut_listes, haut_boutons) = hauteurs(n);
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromWindow(HWND::default(), MONITOR_DEFAULTTOPRIMARY), &mut mi);
    let z = mi.rcWork;
    // Sur un petit écran agrandi (1366×768 à 125 %), tout est réduit pour rester entier.
    let dpi = (GetDpiForWindow(f) as i32).min((z.bottom - z.top) * 96 / (haut_boutons + 90));
    let k = dpi as f32 / 96.0;
    let px = |v: i32| (v as f32 * k) as i32;
    let police = |pt: i32, gras: i32| CreateFontW(-(pt * dpi / 72), 0, 0, 0, gras, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
    let (normale, grasse) = (police(10, 400), police(12, 700));
    lire(|e| {
        *e = Etat { dpi, hwnd: f.0 as isize, police: normale.0 as isize, titre: grasse.0 as isize, ..Default::default() };
        e.vignettes = themes().iter().filter_map(|&t| vignette(t, px(VIGNETTE.0), px(VIGNETTE.1))).collect();
    });

    let enfant = |classe: PCWSTR, texte: &str, style: u32, x: i32, y: i32, l: i32, h: i32, id: usize, fonte: HFONT| {
        let c = CreateWindowExW(WINDOW_EX_STYLE(0), classe, &HSTRING::from(texte), WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style), px(x), px(y), px(l), px(h), Some(f), Some(HMENU(id as *mut _)), None, None).unwrap_or_default();
        SendMessageW(c, WM_SETFONT, Some(WPARAM(fonte.0 as usize)), Some(LPARAM(1)));
        c
    };
    let texte = |s: &str, y: i32, fonte: HFONT| {
        enfant(w!("STATIC"), s, 0, 18, y, LARGEUR - 36, 24, 0, fonte);
    };
    let tab = WS_TABSTOP.0;
    let intro = if crate::autostart_get() {
        tr("Three choices and you are set. It starts with Windows; everything can be changed later.", "Trois choix et c'est prêt. Démarre avec Windows ; tout se change plus tard.")
    } else {
        tr("Three choices and you are set. Everything can be changed later.", "Trois choix et c'est prêt. Tout se change plus tard.")
    };
    texte(intro, 14, normale);
    texte(tr("1. My city", "1. Ma ville"), 44, grasse);
    let saisie = enfant(w!("EDIT"), &lieu::actuel().lieu, tab | WS_BORDER.0 | ES_AUTOHSCROLL as u32, 18, 72, 450, 26, VILLE, normale);
    enfant(w!("BUTTON"), tr("Search", "Chercher"), tab, 478, 71, 128, 28, CHERCHER, normale);
    enfant(w!("LISTBOX"), "", tab | WS_BORDER.0 | WS_VSCROLL.0 | LBS_NOTIFY as u32, 18, 104, 588, 68, LISTE, normale);
    texte(tr("Weather and sky stay hidden without a city. No automatic location.", "Sans ville, météo et ciel restent masqués. Aucune localisation automatique."), 174, normale);
    texte(tr("2. My theme", "2. Mon thème"), HAUT_THEMES - 28, grasse);
    let choisi = crate::config().theme;
    for (i, &t) in themes().iter().enumerate() {
        let (col, rang) = (i as i32 % 3, i as i32 / 3);
        let groupe = if i == 0 { WS_GROUP.0 | tab } else { 0 };
        let b = enfant(w!("BUTTON"), &nom_theme(t).replace('&', "&&"), BS_AUTORADIOBUTTON as u32 | groupe, 18 + col * VIGNETTE.2, HAUT_THEMES + rang * 134 + VIGNETTE.1 + 6, VIGNETTE.0, 20, THEME + t, normale);
        if t == choisi {
            SendMessageW(b, BM_SETCHECK, Some(WPARAM(1)), None);
        }
    }
    texte(tr("3. My page on each screen", "3. Ma page par écran"), haut_pages, grasse);
    let c = reglages();
    let pages = config::choix_pages();
    for i in 0..n {
        let (x, y) = (18 + (i as i32 % 2) * 300, haut_listes + i as i32 / 2 * 32);
        enfant(w!("STATIC"), &format!("{} {}", tr("Screen", "Écran"), i + 1), WS_GROUP.0, x, y + 4, 70, 20, 0, normale);
        let liste = enfant(w!("COMBOBOX"), "", tab | CBS_DROPDOWNLIST as u32 | WS_VSCROLL.0, x + 76, y, 196, 260, PAGE + i, normale);
        for &p in &pages {
            let s = HSTRING::from(nom_page(p));
            SendMessageW(liste, CB_ADDSTRING, None, Some(LPARAM(s.as_ptr() as isize)));
        }
        let sel = pages.iter().position(|&p| p == c.ecrans[i].page).unwrap_or(0);
        SendMessageW(liste, CB_SETCURSEL, Some(WPARAM(sel)), None);
    }
    enfant(w!("BUTTON"), tr("Later", "Plus tard"), tab | WS_GROUP.0, LARGEUR - 288, haut_boutons, 130, 30, PLUS_TARD, normale);
    enfant(w!("BUTTON"), tr("Let's go", "C'est parti"), tab | BS_DEFPUSHBUTTON as u32, LARGEUR - 148, haut_boutons, 130, 30, C_EST_PARTI, normale);

    let mut r = RECT { left: 0, top: 0, right: px(LARGEUR), bottom: px(haut_boutons + 44) };
    let _ = AdjustWindowRectEx(&mut r, style, false, ex);
    let (l, h) = (r.right - r.left, r.bottom - r.top);
    let (x, y) = if capture { (-32000, -32000) } else { ((z.left + z.right - l) / 2, ((z.top + z.bottom - h) / 2).max(z.top)) };
    let _ = SetWindowPos(f, None, x, y, l, h, SWP_NOZORDER | SWP_NOACTIVATE);
    let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(saisie));
    Some(f)
}

unsafe fn saisie(f: HWND) -> String {
    let mut t = [0u16; 128];
    let n = GetDlgItemTextW(f, VILLE as i32, &mut t) as usize;
    String::from_utf16_lossy(&t[..n]).trim().to_string()
}

unsafe fn chercher(f: HWND) {
    let q = saisie(f);
    if q.chars().count() < 2 {
        return;
    }
    lire(|e| e.cherchee = q.clone());
    remplir(f, &[tr("Searching…", "Recherche…")]);
    let fenetre = f.0 as isize;
    crate::commun::fil("ville", move || {
        let r = lieu::chercher(&q);
        if let Ok(mut x) = REPONSE.lock() {
            *x = Some(r);
        }
        let _ = PostMessageW(Some(HWND(fenetre as *mut _)), TROUVE, WPARAM(0), LPARAM(0));
    });
}

unsafe fn remplir(f: HWND, lignes: &[&str]) {
    let Ok(liste) = GetDlgItem(Some(f), LISTE as i32) else { return };
    SendMessageW(liste, LB_RESETCONTENT, None, None);
    for l in lignes {
        let s = HSTRING::from(*l);
        SendMessageW(liste, LB_ADDSTRING, None, Some(LPARAM(s.as_ptr() as isize)));
    }
}

/// Enregistre la ville : météo et ciel apparaissent aussitôt.
fn retenir(t: &Trouve) {
    lieu::regler(lieu::Lieu { lieu: t.nom.clone(), latitude: t.latitude, longitude: t.longitude, agenda: lieu::actuel().agenda });
    crate::appliquer(crate::config());
}

unsafe fn recevoir(f: HWND) {
    let Some(r) = REPONSE.lock().ok().and_then(|mut x| x.take()) else { return };
    let trouves = r.clone().unwrap_or_default();
    match &r {
        None => remplir(f, &[tr("No answer. Check your connection and try again.", "Pas de réponse. Vérifiez la connexion et réessayez.")]),
        Some(t) if t.is_empty() => remplir(f, &[tr("No city found.", "Aucune ville trouvée.")]),
        Some(t) => {
            remplir(f, &t.iter().map(|t| t.libelle.as_str()).collect::<Vec<_>>());
            if let Ok(liste) = GetDlgItem(Some(f), LISTE as i32) {
                SendMessageW(liste, LB_SETCURSEL, Some(WPARAM(0)), None);
            }
            retenir(&t[0]);
        }
    }
    let fermer = lire(|e| {
        e.trouves = trouves;
        std::mem::take(&mut e.fermer_apres) && !e.trouves.is_empty()
    });
    if fermer {
        let _ = DestroyWindow(f);
    }
}

/// Coin haut gauche de la vignette de rang `i`, en pixels.
fn coin(i: usize, k: f32) -> (i32, i32) {
    (((18 + (i as i32 % 3) * VIGNETTE.2) as f32 * k) as i32, ((HAUT_THEMES + i as i32 / 3 * 134) as f32 * k) as i32)
}

unsafe fn peindre(f: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(f, &mut ps);
    let k = lire(|e| e.dpi) as f32 / 96.0;
    let c = reglages();
    lire(|e| {
        for (i, v) in e.vignettes.iter().enumerate() {
            let (x, y) = coin(i, k);
            let fond = CreateSolidBrush(COLORREF(if v.theme == c.theme { 0x00_5c_96_b8 } else { 0x00_ff_ff_ff }));
            let m = (3.0 * k) as i32;
            FillRect(dc, &RECT { left: x - m, top: y - m, right: x + v.w + m, bottom: y + v.h + m }, fond);
            let _ = DeleteObject(fond.into());
            StretchDIBits(dc, x, y, v.w, v.h, 0, 0, v.w, v.h, Some(v.pixels.as_ptr() as *const _), &entete(v.w, v.h), DIB_RGB_COLORS, SRCCOPY);
        }
        // Plan des écrans, à leur disposition réelle.
        let ecrans = ecrans();
        let (Some(x0), Some(y0)) = (ecrans.iter().map(|r| r.left).min(), ecrans.iter().map(|r| r.top).min()) else { return };
        let large = ecrans.iter().map(|r| r.right).max().unwrap_or(1) - x0;
        let haut = ecrans.iter().map(|r| r.bottom).max().unwrap_or(1) - y0;
        let (zl, zh) = ((LARGEUR - 36) as f32 * k, 76.0 * k);
        let e_k = (zl / large as f32).min(zh / haut as f32);
        let dx = 18.0 * k + (zl - large as f32 * e_k) * 0.5;
        let dy = (hauteurs(ecrans.len()).0 + 28) as f32 * k;
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0x00_cc_e6_f1));
        let avant = SelectObject(dc, HGDIOBJ(e.police as *mut _));
        let fond = CreateSolidBrush(COLORREF(0x00_38_24_14));
        for (i, r) in ecrans.iter().enumerate().take(config::MAX_ECRANS) {
            let mut b = RECT {
                left: (dx + (r.left - x0) as f32 * e_k) as i32 + 2,
                top: (dy + (r.top - y0) as f32 * e_k) as i32 + 2,
                right: (dx + (r.right - x0) as f32 * e_k) as i32 - 2,
                bottom: (dy + (r.bottom - y0) as f32 * e_k) as i32 - 2,
            };
            FillRect(dc, &b, fond);
            let mut t: Vec<u16> = format!("{} · {}", i + 1, nom_page(c.ecrans[i].page)).encode_utf16().collect();
            DrawTextW(dc, &mut t, &mut b, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        }
        let _ = DeleteObject(fond.into());
        SelectObject(dc, avant);
    });
    let _ = EndPaint(f, &ps);
}

fn changer_theme(t: usize) {
    let mut c = crate::config();
    c.theme = t;
    crate::appliquer(c);
}

unsafe fn commande(f: HWND, id: usize, code: u32, enfant: HWND) {
    match id {
        C_EST_PARTI => {
            // Entrée dans la zone de saisie : chercher, sans fermer.
            if GetDlgItem(Some(f), VILLE as i32).is_ok_and(|v| v == GetFocus()) && saisie(f) != lire(|e| e.cherchee.clone()) {
                chercher(f);
                return;
            }
            let q = saisie(f);
            if q.chars().count() >= 2 && q != lire(|e| e.cherchee.clone()) && q != lieu::actuel().lieu {
                // Ville saisie mais pas cherchée : la chercher puis fermer.
                lire(|e| e.fermer_apres = true);
                chercher(f);
            } else {
                let _ = DestroyWindow(f);
            }
        }
        PLUS_TARD => {
            let _ = DestroyWindow(f);
        }
        CHERCHER => chercher(f),
        LISTE if code == LBN_SELCHANGE => {
            let i = SendMessageW(enfant, LB_GETCURSEL, None, None).0;
            if let Some(t) = lire(|e| usize::try_from(i).ok().and_then(|i| e.trouves.get(i).cloned())) {
                retenir(&t);
            }
        }
        _ if (THEME..THEME + commun::THEMES.len()).contains(&id) && code == BN_CLICKED => {
            changer_theme(id - THEME);
            let _ = InvalidateRect(Some(f), None, false);
        }
        _ if (PAGE..PAGE + config::MAX_ECRANS).contains(&id) && code == CBN_SELCHANGE => {
            let v = SendMessageW(enfant, CB_GETCURSEL, None, None).0.max(0) as usize;
            if let Some(&p) = config::choix_pages().get(v) {
                let mut c = crate::config();
                (c.ecrans[id - PAGE].page, c.ecrans[id - PAGE].alternance) = (p, 0);
                // Les scènes horaires reprennent ce choix, sinon elles le déferaient. Leurs heures et leur luminosité restent.
                for s in &mut c.scenes {
                    (s.pages[id - PAGE], s.alternance[id - PAGE]) = (p, 0);
                }
                c.scene_appliquee = 3;
                crate::appliquer(c);
                let _ = InvalidateRect(Some(f), None, true);
            }
        }
        _ => {}
    }
}

unsafe extern "system" fn procedure(f: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            commande(f, wp.0 & 0xFFFF, (wp.0 >> 16) as u32, HWND(lp.0 as *mut _));
            LRESULT(0)
        }
        WM_PAINT => {
            peindre(f);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
            let k = lire(|e| e.dpi) as f32 / 96.0;
            let touche = lire(|e| {
                e.vignettes.iter().enumerate().find(|(i, v)| {
                    let (gx, gy) = coin(*i, k);
                    x >= gx && x < gx + v.w && y >= gy && y < gy + v.h
                })
                .map(|(_, v)| v.theme)
            });
            if let Some(t) = touche {
                for &autre in themes() {
                    if let Ok(b) = GetDlgItem(Some(f), (THEME + autre) as i32) {
                        SendMessageW(b, BM_SETCHECK, Some(WPARAM(usize::from(autre == t))), None);
                    }
                }
                changer_theme(t);
                let _ = InvalidateRect(Some(f), None, false);
            }
            LRESULT(0)
        }
        WM_CTLCOLORSTATIC => {
            SetBkMode(HDC(wp.0 as *mut _), TRANSPARENT);
            LRESULT(GetSysColorBrush(COLOR_WINDOW).0 as isize)
        }
        TROUVE => {
            recevoir(f);
            LRESULT(0)
        }
        WM_DESTROY => {
            let (a, b) = lire(|e| {
                e.hwnd = 0;
                e.vignettes = Vec::new();
                (std::mem::take(&mut e.police), std::mem::take(&mut e.titre))
            });
            for p in [a, b] {
                let _ = DeleteObject(HGDIOBJ(p as *mut _));
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(f, msg, wp, lp),
    }
}

/// Pour `--apercu accueil` : la fenêtre, hors de l'écran, dans un PNG à sa taille.
pub unsafe fn capturer(fichier: &std::path::Path) -> Option<()> {
    let r = photographier(creer(true)?, fichier);
    if let Some(f) = poignee() {
        let _ = DestroyWindow(f);
    }
    r
}

/// Une fenêtre du programme, même hors de l'écran, dans un PNG.
pub unsafe fn photographier(f: HWND, fichier: &std::path::Path) -> Option<()> {
    let _ = ShowWindow(f, SW_SHOWNOACTIVATE);
    // Plusieurs passages : Windows compose l'image un peu après le dessin.
    let mut msg = MSG::default();
    for _ in 0..6 {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
        std::thread::sleep(std::time::Duration::from_millis(80));
    }
    let mut r = RECT::default();
    let _ = GetWindowRect(f, &mut r);
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let ecran = GetDC(None);
    let dc = CreateCompatibleDC(Some(ecran));
    let image = CreateCompatibleBitmap(ecran, w, h);
    let avant = SelectObject(dc, image.into());
    // Sans PW_RENDERFULLCONTENT : chaque contrôle se dessine aussitôt, sans attendre la composition de Windows.
    let ok = PrintWindow(f, dc, PRINT_WINDOW_FLAGS(0)).as_bool();
    SelectObject(dc, avant);
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    let lues = GetDIBits(dc, image, 0, h as u32, Some(pixels.as_mut_ptr() as *mut _), &mut entete(w, h), DIB_RGB_COLORS);
    let _ = DeleteObject(image.into());
    let _ = DeleteDC(dc);
    ReleaseDC(None, ecran);
    if !ok || lues == 0 {
        return None;
    }
    let bgr: Vec<u8> = pixels.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    crate::assistant::png(fichier, w as usize, h as usize, &bgr).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_selon_les_ecrans() {
        let mut c = Config::DEFAULT;
        defauts(&mut c, &[false, true, false]);
        let p: Vec<u8> = c.ecrans[..3].iter().map(|e| e.page).collect();
        if cfg!(feature = "perso") {
            assert_eq!(p, [Config::DEFAULT.ecrans[0].page; 3]);
        } else {
            assert_eq!(p, [CIEL, HORLOGE, PERFS]);
            assert!(c.chat && !c.scenes_actives);
        }
        let mut c = Config::DEFAULT;
        defauts(&mut c, &[true]);
        assert!(cfg!(feature = "perso") || c.ecrans[0].page == HORLOGE);
    }
}
