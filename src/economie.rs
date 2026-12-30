// Sur batterie, en économie d'énergie, ou avec le réglage Windows « Effets d'animation » éteint :
// ou à travers le bureau à distance (chaque image y passe par le réseau) : les animations sont figées (une image toutes les 2 s, pour l'heure et les mesures).
use std::sync::atomic::{AtomicBool, Ordering};

use windows::core::BOOL;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SystemParametersInfoW, SM_REMOTESESSION, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};

pub static CALME: AtomicBool = AtomicBool::new(false);

/// SYSTEM_POWER_STATUS.
#[repr(C)]
#[derive(Default)]
struct Alimentation {
    secteur: u8,
    batterie: u8,
    charge: u8,
    economie: u8,
    reste: u32,
    pleine: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetSystemPowerStatus(a: *mut Alimentation) -> i32;
}

/// `secteur` vaut 0 sur batterie (255 : inconnu, comme sur certains PC fixes).
fn calme(secteur: u8, economie: u8, animations: bool) -> bool {
    secteur == 0 || economie == 1 || !animations
}

/// Charge de la batterie en % et branchement sur le secteur ; None sur un PC sans batterie.
pub unsafe fn batterie() -> Option<(u8, bool)> {
    let mut a = Alimentation::default();
    // Drapeau 128 : pas de batterie ; 255 : inconnu.
    (GetSystemPowerStatus(&mut a) != 0 && a.batterie & 128 == 0 && a.charge <= 100).then_some((a.charge, a.secteur == 1))
}

pub fn en_calme() -> bool {
    CALME.load(Ordering::Relaxed)
}

/// Relit l'état de Windows ; vrai s'il a changé.
pub unsafe fn verifier() -> bool {
    let mut a = Alimentation::default();
    if GetSystemPowerStatus(&mut a) == 0 {
        a.secteur = 255;
    }
    let mut anime = BOOL(1);
    let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut anime as *mut BOOL as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    let c = calme(a.secteur, a.economie, anime.as_bool()) || GetSystemMetrics(SM_REMOTESESSION) != 0;
    CALME.swap(c, Ordering::Relaxed) != c
}

#[cfg(test)]
mod tests {
    use super::calme;

    #[test]
    fn batterie_economie_ou_animations_eteintes() {
        assert!(!calme(1, 0, true));
        assert!(!calme(255, 0, true));
        assert!(calme(0, 0, true));
        assert!(calme(1, 1, true));
        assert!(calme(1, 0, false));
    }
}
