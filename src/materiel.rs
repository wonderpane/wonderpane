// Le PC : assez puissant ? un autre fond animé tourne-t-il ? Rien n'est changé dans Windows ni chez les autres.
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_IGNORE, D2D1_PIXEL_FORMAT};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW, DISPLAY_DEVICE_ATTACHED_TO_DESKTOP};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::config::Config;
use crate::langue::tr;
use crate::nom::NOM;

pub fn coeurs() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
}

/// Mémoire vive, en Mo.
pub fn memoire() -> u64 {
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    match unsafe { GlobalMemoryStatusEx(&mut m) } {
        Ok(()) => m.ullTotalPhys >> 20,
        Err(_) => 0,
    }
}

/// Direct2D peut-il se servir de la carte graphique (Direct3D 10 au moins) ? Sinon il dessine avec le processeur.
pub unsafe fn carte_utilisable() -> bool {
    let p = D2D1_RENDER_TARGET_PROPERTIES {
        r#type: D2D1_RENDER_TARGET_TYPE_HARDWARE,
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
        minLevel: D2D1_FEATURE_LEVEL_10,
        ..Default::default()
    };
    D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).and_then(|f| f.CreateDCRenderTarget(&p)).is_ok()
}

/// Noms des cartes graphiques qui affichent le bureau.
pub unsafe fn cartes() -> Vec<String> {
    let mut v = Vec::new();
    for i in 0..32 {
        let mut d = DISPLAY_DEVICEW { cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
        if !EnumDisplayDevicesW(PCWSTR::null(), i, &mut d, 0).as_bool() {
            break;
        }
        let n = d.DeviceString.iter().position(|&c| c == 0).unwrap_or(d.DeviceString.len());
        let nom = String::from_utf16_lossy(&d.DeviceString[..n]);
        if d.StateFlags.contains(DISPLAY_DEVICE_ATTACHED_TO_DESKTOP) && !v.contains(&nom) {
            v.push(nom);
        }
    }
    v
}

fn modeste(coeurs: usize, memoire: u64, carte: bool) -> bool {
    // Un PC de 4 Go en annonce un peu moins ; 0 : inconnue.
    coeurs <= 2 || (1..=4096).contains(&memoire) || !carte
}

/// Premier lancement sur un PC modeste : l'ambiance « Calme ». Une autre se choisit dans les réglages.
pub unsafe fn alleger(c: &mut Config) {
    if modeste(coeurs(), memoire(), carte_utilisable()) {
        crate::dbg("PC modeste : ambiance calme");
        crate::ambiance::appliquer(c, crate::ambiance::CALME);
    }
}

/// 10 images par seconde au plus, ni effets météo ni fondus : Calme, ou le mode léger de la 0.7.
pub fn est_leger(c: &Config) -> bool {
    c.fluidite_max == 0 && !c.effets && !c.transitions
}

// ---------------------------------------------------------------- autre fond animé

/// Le fond animé que ce programme (nom de fichier) affiche.
fn fond_anime(exe: &str) -> Option<&'static str> {
    match exe.to_ascii_lowercase().as_str() {
        "wallpaper32.exe" | "wallpaper64.exe" => Some("Wallpaper Engine"),
        "lively.exe" | "livelywpf.exe" => Some("Lively Wallpaper"),
        _ => None,
    }
}

pub unsafe fn autre_fond() -> Option<&'static str> {
    let s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
    let mut p = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut trouve = None;
    let mut suite = Process32FirstW(s, &mut p).is_ok();
    while suite && trouve.is_none() {
        let n = p.szExeFile.iter().position(|&c| c == 0).unwrap_or(p.szExeFile.len());
        trouve = fond_anime(&String::from_utf16_lossy(&p.szExeFile[..n]));
        suite = Process32NextW(s, &mut p).is_ok();
    }
    let _ = CloseHandle(s);
    trouve
}

/// Demande lequel garder. Faux : l'autre, et ce programme ne s'ouvre pas. L'autre n'est ni fermé ni réglé.
pub unsafe fn choisir_fond(autre: &str, parent: Option<HWND>) -> bool {
    let t = if crate::langue::anglais() {
        format!("{autre} is already showing an animated wallpaper. Two at once hide each other and use more power.\n\nUse {NOM} anyway?\n\nYes: {NOM} starts. Close or pause {autre} yourself.\nNo: {NOM} does not start and {autre} stays as it is.")
    } else {
        format!("{autre} affiche déjà un fond d'écran animé. Deux à la fois se cachent l'un l'autre et consomment plus.\n\nUtiliser quand même {NOM} ?\n\nOui : {NOM} démarre. Fermez ou mettez vous-même {autre} en pause.\nNon : {NOM} ne démarre pas et {autre} reste tel quel.")
    };
    MessageBoxW(parent, &HSTRING::from(t), &HSTRING::from(tr("Another animated wallpaper", "Un autre fond d'écran animé")), MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND) == IDYES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pc_modeste() {
        assert!(modeste(2, 16000, true) && modeste(8, 3981, true) && modeste(8, 16000, false));
        assert!(!modeste(4, 8000, true) && !modeste(4, 0, true));
        let mut c = Config::DEFAULT;
        assert!(!est_leger(&c));
        crate::ambiance::appliquer(&mut c, crate::ambiance::CALME);
        assert!(est_leger(&c) && est_leger(&crate::config::lire(&crate::config::ecrire(&c))));
    }

    #[test]
    fn fonds_animes_connus() {
        assert_eq!(fond_anime("Wallpaper64.EXE"), Some("Wallpaper Engine"));
        assert_eq!(fond_anime("Lively.exe"), Some("Lively Wallpaper"));
        assert_eq!(fond_anime("explorer.exe"), None);
        unsafe { autre_fond() }; // la liste des programmes se lit sans erreur
    }
}
