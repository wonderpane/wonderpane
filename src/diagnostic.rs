// « Copier le diagnostic » : de quoi comprendre un problème chez quelqu'un d'autre. Seulement des valeurs
// choisies une à une : jamais de nom d'utilisateur ou de PC, de chemin, de ville, d'agenda ni de clé.
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND, RECT};
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{SHAppBarMessage, ShellExecuteW, ABM_GETSTATE, ABS_AUTOHIDE, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_REMOTESESSION, SW_SHOWNORMAL};

use crate::config::{Config, PAGES};
use crate::{economie, langue, materiel, moniteurs, nom, nouveaute, themes};

const WINDOWS: PCWSTR = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");

unsafe fn texte_registre(valeur: PCWSTR) -> String {
    let mut t = [0u16; 64];
    let mut n = std::mem::size_of_val(&t) as u32;
    if RegGetValueW(HKEY_LOCAL_MACHINE, WINDOWS, valeur, RRF_RT_REG_SZ, None, Some(t.as_mut_ptr().cast()), Some(&mut n)).is_err() {
        return String::new();
    }
    String::from_utf16_lossy(&t[..(n as usize / 2).saturating_sub(1)])
}

/// « Windows 11 25H2 (26200.1234) ».
unsafe fn windows_installe() -> String {
    let (mut revision, mut n) = (0u32, 4u32);
    let _ = RegGetValueW(HKEY_LOCAL_MACHINE, WINDOWS, w!("UBR"), RRF_RT_REG_DWORD, None, Some((&mut revision as *mut u32).cast()), Some(&mut n));
    nommer_windows(&texte_registre(w!("CurrentBuild")), &texte_registre(w!("DisplayVersion")), revision)
}

/// Windows 11 se présente encore comme « Windows 10 » : seul le numéro de construction les distingue.
fn nommer_windows(construction: &str, version: &str, revision: u32) -> String {
    let majeur = if construction.parse::<u32>().unwrap_or(0) >= 22000 { 11 } else { 10 };
    format!("Windows {majeur} {version} ({construction}.{revision})")
}

struct Vue {
    rc: RECT,
    ppp: u32,
    marges: [f32; 4],
    page: u8,
}

fn decrire(i: usize, v: &Vue) -> String {
    let (l, h) = (v.rc.right - v.rc.left, v.rc.bottom - v.rc.top);
    let barre = match v.marges.iter().position(|&m| m > 0.0) {
        Some(c) => format!("taskbar {} {} px", ["left", "top", "right", "bottom"][c], v.marges[c]),
        None => "no taskbar space".into(),
    };
    let sens = if h > l { ", portrait" } else { "" };
    let principal = if (v.rc.left, v.rc.top) == (0, 0) { ", main" } else { "" };
    // Le nom des pages dans les fichiers de réglages, le même dans toutes les langues.
    let page = PAGES[usize::from(v.page).min(PAGES.len() - 1)];
    format!("Screen {}: {l}x{h} at ({},{}), {} %{sens}{principal}, {barre}, page {page}", i + 1, v.rc.left, v.rc.top, v.ppp * 100 / 96)
}

/// `ecrans` : écran de Windows, rectangle et page montrée, de gauche à droite.
pub unsafe fn texte(c: &Config, ecrans: &[(HMONITOR, RECT, u8)]) -> String {
    let oui = |b: bool| if b { "yes" } else { "no" };
    let mut l = vec![
        format!("{} {} ({})", nom::NOM, nouveaute::VERSION, std::env::consts::ARCH),
        windows_installe(),
        format!("Processor: {} threads. Memory: {} MB", materiel::coeurs(), materiel::memoire()),
        format!("Graphics: {}. Direct3D 10: {}", materiel::cartes().join(", "), oui(materiel::carte_utilisable())),
        format!("Remote session: {}. Calm mode (battery or animations off): {}", oui(GetSystemMetrics(SM_REMOTESESSION) != 0), oui(economie::en_calme())),
    ];
    let mut a = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, ..Default::default() };
    l.push(format!("Taskbar hidden automatically: {}", oui(SHAppBarMessage(ABM_GETSTATE, &mut a) as u32 & ABS_AUTOHIDE != 0)));
    for (i, &(m, rc, page)) in ecrans.iter().enumerate() {
        let (mut x, mut y) = (96, 96);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        l.push(decrire(i, &Vue { rc, ppp: x, marges: moniteurs::marges(m), page }));
    }
    let t = themes::theme(c.theme);
    // Un thème importé peut porter le nom de quelqu'un.
    let theme = if crate::commun::THEMES.iter().any(|x| x.0 == t.id) { t.id.as_str() } else { "imported" };
    l.push(format!(
        "Theme: {theme}. Language: {}. Light mode: {}. Weather effects: {}. Transitions: {}. Companion: {}. Automatic pause: {}",
        if langue::anglais() { "en" } else { "fr" },
        oui(materiel::est_leger(c)),
        oui(c.effets),
        oui(c.transitions),
        oui(c.chat),
        oui(c.pause_auto)
    ));
    l.push(format!("Other animated wallpaper: {}", materiel::autre_fond().unwrap_or("none")));
    l.join("\r\n")
}

/// Le modèle proposé à qui donne son avis. Rien du PC n'y est mis : le diagnostic se colle à la main.
const MODELE: &str = "## Your problem or idea / Votre problème ou votre idée

## What you expected / Ce que vous attendiez

---
Optional: paste the diagnostic here (Settings, System, \"Copy the diagnostic\").
Facultatif : collez ici le diagnostic (Réglages, Système, « Copier le diagnostic »).
";

/// Ouvre, dans le navigateur, une nouvelle remarque sur le dépôt. Rien ne part sans que la personne l'envoie.
pub unsafe fn donner_avis() {
    ShellExecuteW(None, w!("open"), &HSTRING::from(adresse_avis(nouveaute::DEPOT)), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
}

fn adresse_avis(depot: &str) -> String {
    let corps: String = MODELE
        .bytes()
        .map(|o| match o {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => char::from(o).to_string(),
            _ => format!("%{o:02X}"),
        })
        .collect();
    format!("https://github.com/{depot}/issues/new?body={corps}")
}

/// Met le texte dans le presse-papiers.
pub unsafe fn copier(f: HWND, texte: &str) -> bool {
    let t: Vec<u16> = texte.encode_utf16().chain([0]).collect();
    if OpenClipboard(Some(f)).is_err() {
        return false;
    }
    let mut fait = false;
    if EmptyClipboard().is_ok() {
        if let Ok(m) = GlobalAlloc(GMEM_MOVEABLE, t.len() * 2) {
            let p = GlobalLock(m) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(t.as_ptr(), p, t.len());
                let _ = GlobalUnlock(m);
                // 13 : CF_UNICODETEXT. Windows devient propriétaire de la mémoire.
                fait = SetClipboardData(13, Some(HANDLE(m.0))).is_ok();
            }
            if !fait {
                let _ = GlobalFree(Some(m));
            }
        }
    }
    let _ = CloseClipboard();
    fait
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_lien_d_avis_est_code_et_court() {
        let a = adresse_avis("c/d");
        let corps = a.strip_prefix("https://github.com/c/d/issues/new?body=").unwrap();
        assert!(a.len() < 2000 && corps.bytes().all(|o| o.is_ascii_alphanumeric() || b"-_.%".contains(&o)), "{a}");
    }

    #[test]
    fn version_de_windows() {
        assert_eq!(nommer_windows("19045", "22H2", 5000), "Windows 10 22H2 (19045.5000)");
        assert_eq!(nommer_windows("26200", "25H2", 7), "Windows 11 25H2 (26200.7)");
    }

    #[test]
    fn ecran_decrit() {
        let v = Vue { rc: RECT { left: -1080, top: 0, right: 0, bottom: 1920 }, ppp: 144, marges: [0.0, 0.0, 0.0, 72.0], page: 3 };
        assert_eq!(decrire(1, &v), "Screen 2: 1080x1920 at (-1080,0), 150 %, portrait, taskbar bottom 72 px, page Performances");
    }

    /// Le vrai diagnostic de ce PC ne contient ni utilisateur, ni PC, ni chemin.
    #[test]
    fn rien_de_personnel() {
        let t = unsafe { texte(&Config::DEFAULT, &[(HMONITOR::default(), RECT { left: 0, top: 0, right: 1920, bottom: 1080 }, 8)]) };
        let bas = t.to_lowercase();
        for v in ["USERNAME", "COMPUTERNAME", "USERPROFILE", "USERDOMAIN", "APPDATA"] {
            if let Ok(x) = std::env::var(v) {
                assert!(x.len() < 3 || !bas.contains(&x.to_lowercase()), "{v}");
            }
        }
        assert!(!t.contains('\\') && !bas.contains("http") && t.starts_with(nom::NOM) && t.contains("Screen 1: 1920x1080"), "{t}");
    }
}
