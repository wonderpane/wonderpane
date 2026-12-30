// Températures en °C ou °F (réglage, sinon selon le pays choisi dans Windows) et heures à la façon de Windows.
use std::sync::atomic::{AtomicBool, Ordering};

use windows::core::PCWSTR;
use windows::Win32::Globalization::{GetLocaleInfoEx, GetUserDefaultGeoName, LOCALE_IDATE};

static FAHRENHEIT: AtomicBool = AtomicBool::new(false);

/// Pays et territoires où la météo se dit en °F.
fn pays_fahrenheit(code: &str) -> bool {
    ["US", "PR", "GU", "VI", "AS", "MP", "UM", "BS", "BZ", "KY", "PW", "FM", "MH", "LR"].contains(&code)
}

fn pays() -> String {
    let mut b = [0u16; 16];
    let n = unsafe { GetUserDefaultGeoName(&mut b) }.clamp(0, 16) as usize;
    String::from_utf16_lossy(&b[..n.saturating_sub(1)])
}

/// `reglage` : 0 = selon le pays, 1 = °C, 2 = °F.
pub fn regler(reglage: u8) {
    let f = match reglage {
        1 => false,
        2 => true,
        _ => pays_fahrenheit(&pays()),
    };
    FAHRENHEIT.store(f, Ordering::Relaxed);
}

pub fn fahrenheit() -> bool {
    FAHRENHEIT.load(Ordering::Relaxed)
}

fn convertir(c: f32, f: bool) -> String {
    let v = if f { c * 1.8 + 32.0 } else { c }.round();
    // Pas de « -0 ».
    format!("{}°", if v == 0.0 { 0.0 } else { v })
}

/// « 21° » : la température donnée en °C, dans l'unité choisie.
pub fn degres(c: f32) -> String {
    convertir(c, fahrenheit())
}

/// « 30 December » plutôt que « December 30 », selon le format de date de Windows.
pub fn jour_avant_mois() -> bool {
    let mut b = [0u16; 4];
    // 0 : mois-jour-année, 1 : jour-mois-année, 2 : année-mois-jour.
    unsafe { !AMERICAIN.load(Ordering::Relaxed) && GetLocaleInfoEx(PCWSTR::null(), LOCALE_IDATE, Some(&mut b)) > 0 && b[0] == u16::from(b'1') }
}

/// `--apercu … --12h` : voir une page comme sur un PC américain.
pub static AMERICAIN: AtomicBool = AtomicBool::new(false);

/// L'heure en 12 ou 24 h, selon Windows.
pub fn heure(h: u16, m: u16) -> String {
    crate::horloge::heure(&crate::SysTime { hour: h, minute: m, year: 2000, month: 1, day: 1, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn celsius_et_fahrenheit() {
        assert_eq!((convertir(21.4, false), convertir(-0.3, false)), ("21°".into(), "0°".into()));
        assert_eq!((convertir(0.0, true), convertir(-40.0, true)), ("32°".into(), "-40°".into()));
        assert!(pays_fahrenheit("US") && !pays_fahrenheit("FR") && !pays_fahrenheit("GB") && !pays_fahrenheit(""));
    }
}
