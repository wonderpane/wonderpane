// Météo réelle : Open-Meteo (sans clé), à la ville choisie (lieu.rs). Une lecture toutes les 15 minutes,
// dans un fil séparé. Sans réseau, la dernière valeur sert 2 heures, puis plus aucun effet.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const PERIODE: Duration = Duration::from_secs(900);
const VALABLE: Duration = Duration::from_secs(7200);

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Temps {
    /// Code WMO.
    pub code: u32,
    pub nuages: f32, // 0..1
    pub jour: bool,
}

/// Intensité de chaque effet, de 0 à 1.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Effets {
    pub soleil: f32,
    pub nuages: f32,
    pub brume: f32,
    pub pluie: f32,
    pub neige: f32,
    pub orage: f32,
}

impl Effets {
    /// Vrai s'il faut redessiner vite (ce qui tombe ou clignote).
    pub fn anime(&self) -> bool {
        self.pluie > 0.0 || self.neige > 0.0 || self.orage > 0.0
    }
}

/// Les essais proposés dans les réglages (0 = météo réelle).
pub const ESSAIS: [&str; 7] = ["Météo réelle", "Soleil", "Nuages", "Brume", "Pluie", "Neige", "Orage"];

pub fn essai(i: usize) -> Effets {
    let mut e = Effets::default();
    match i {
        1 => e.soleil = 1.0,
        2 => e.nuages = 1.0,
        3 => e.brume = 1.0,
        4 => {
            e.pluie = 0.8;
            e.nuages = 0.6;
        }
        5 => {
            e.neige = 0.8;
            e.nuages = 0.5;
        }
        6 => {
            e.orage = 1.0;
            e.pluie = 1.0;
            e.nuages = 1.0;
        }
        _ => {}
    }
    e
}

pub fn effets(t: &Temps) -> Effets {
    let mut e = Effets { nuages: t.nuages.clamp(0.0, 1.0), ..Default::default() };
    let par = |v: [f32; 3], c: u32, seuils: [u32; 2]| if c < seuils[0] { v[0] } else if c < seuils[1] { v[1] } else { v[2] };
    match t.code {
        45 | 48 => e.brume = 1.0,
        51..=57 => e.pluie = 0.25,
        61..=65 => e.pluie = par([0.4, 0.65, 1.0], t.code, [63, 65]),
        66 | 67 => e.pluie = 0.6,
        71..=77 => e.neige = par([0.4, 0.65, 1.0], t.code, [73, 75]),
        80..=82 => e.pluie = par([0.5, 0.75, 1.0], t.code, [81, 82]),
        85 | 86 => e.neige = if t.code == 85 { 0.6 } else { 0.9 },
        95..=99 => {
            e.orage = 1.0;
            e.pluie = 0.8;
        }
        _ => {}
    }
    if t.jour && t.code <= 2 {
        e.soleil = 1.0 - e.nuages * 0.7;
    }
    e
}

static ETAT: Mutex<Option<(Temps, Instant)>> = Mutex::new(None);
static ACTIF: AtomicBool = AtomicBool::new(false);
static RELIRE: AtomicBool = AtomicBool::new(false);

/// La journée, pour la page Horloge (°C).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Jour {
    pub code: u32,
    pub temperature: f32,
    pub min: f32,
    pub max: f32,
}

static JOUR: Mutex<Option<(Jour, Instant)>> = Mutex::new(None);

pub fn du_jour() -> Option<Jour> {
    JOUR.lock().ok().and_then(|j| *j).filter(|(_, quand)| quand.elapsed() < VALABLE).map(|(j, _)| j)
}

/// Depuis quand la météo du jour n'a pas été relue.
pub fn age_du_jour() -> Option<Duration> {
    JOUR.lock().ok().and_then(|j| *j).map(|(_, quand)| quand.elapsed())
}

fn interpreter_jour(corps: &[u8]) -> Option<Jour> {
    let v: serde_json::Value = serde_json::from_slice(corps).ok()?;
    let premier = |k: &str| v.get("daily")?.get(k)?.get(0)?.as_f64();
    let c = v.get("current")?;
    Some(Jour {
        code: c.get("weather_code")?.as_u64()? as u32,
        temperature: c.get("temperature_2m")?.as_f64()? as f32,
        min: premier("temperature_2m_min")? as f32,
        max: premier("temperature_2m_max")? as f32,
    })
}

/// La ville a changé : oublier et relire tout de suite.
pub fn relire() {
    if let (Ok(mut e), Ok(mut j)) = (ETAT.lock(), JOUR.lock()) {
        (*e, *j) = (None, None);
    }
    RELIRE.store(true, Ordering::SeqCst);
    if let Some(f) = FIL.get() {
        f.unpark();
    }
}
static FIL: OnceLock<std::thread::Thread> = OnceLock::new();

/// Le temps qu'il fait, si la dernière lecture n'est pas trop vieille.
pub fn actuel() -> Option<Temps> {
    ETAT.lock().ok().and_then(|e| *e).filter(|(_, quand)| quand.elapsed() < VALABLE).map(|(t, _)| t)
}

fn interpreter(corps: &[u8]) -> Option<Temps> {
    let v: serde_json::Value = serde_json::from_slice(corps).ok()?;
    let c = v.get("current")?;
    Some(Temps {
        code: c.get("weather_code")?.as_u64()? as u32,
        nuages: c.get("cloud_cover")?.as_f64()? as f32 / 100.0,
        jour: c.get("is_day")?.as_i64()? != 0,
    })
}

fn lire(http: &mut crate::http::Http) -> Option<Temps> {
    let m = crate::lieu::actuel();
    let chemin = format!(
        "/v1/forecast?latitude={:.4}&longitude={:.4}&current=weather_code,cloud_cover,is_day,temperature_2m&daily=temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=1",
        m.latitude, m.longitude
    );
    let r = http.get("api.open-meteo.com", &chemin).ok()?;
    if r.status != 200 {
        return None;
    }
    if let (Some(x), Ok(mut j)) = (interpreter_jour(&r.body), JOUR.lock()) {
        *j = Some((x, Instant::now()));
    }
    interpreter(&r.body)
}

/// Démarre ou endort la lecture. Sans lieu configuré, rien n'est demandé.
pub fn activer(oui: bool) {
    let oui = oui && crate::lieu::actuel().connu();
    if ACTIF.swap(oui, Ordering::SeqCst) == oui {
        return;
    }
    if let Some(f) = FIL.get() {
        f.unpark();
    } else if oui {
        let h = crate::commun::fil("météo", || {
            let Ok(mut http) = crate::http::Http::new() else { return };
            // Échéance de la prochaine lecture (soustraire à l'horloge échoue juste après l'allumage du PC).
            let mut prochaine = Instant::now();
            loop {
                if !ACTIF.load(Ordering::SeqCst) {
                    std::thread::park();
                    continue;
                }
                if RELIRE.swap(false, Ordering::SeqCst) {
                    prochaine = Instant::now();
                }
                if let Some(a) = prochaine.checked_duration_since(Instant::now()).filter(|a| !a.is_zero()) {
                    std::thread::park_timeout(a);
                    continue;
                }
                match lire(&mut http) {
                    Some(t) => {
                        crate::dbg(&format!("météo lue : {t:?}"));
                        if let Ok(mut e) = ETAT.lock() {
                            *e = Some((t, Instant::now()));
                        }
                        prochaine = Instant::now() + if crate::http::limitee() { PERIODE * 4 } else { PERIODE };
                    }
                    // Sans réseau : nouvel essai dans 2 minutes.
                    None => prochaine = Instant::now() + Duration::from_secs(120),
                }
            }
        });
        let _ = FIL.set(h.thread().clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_meteo() {
        let t = |code, nuages, jour| effets(&Temps { code, nuages, jour });
        assert!(t(0, 0.0, true).soleil > 0.9);
        assert_eq!(t(0, 0.0, false).soleil, 0.0);
        assert_eq!(t(63, 1.0, true).pluie, 0.65);
        assert_eq!(t(75, 1.0, true).neige, 1.0);
        assert!(t(95, 1.0, true).orage > 0.0 && t(95, 1.0, true).anime());
        assert!(!t(45, 1.0, true).anime());
        let lu = interpreter(br#"{"current":{"weather_code":61,"cloud_cover":75,"is_day":1}}"#).unwrap();
        assert_eq!(lu, Temps { code: 61, nuages: 0.75, jour: true });
        let j = br#"{"current":{"weather_code":3,"temperature_2m":4.5},"daily":{"temperature_2m_max":[8.0],"temperature_2m_min":[1.0]}}"#;
        assert_eq!(interpreter_jour(j), Some(Jour { code: 3, temperature: 4.5, min: 1.0, max: 8.0 }));
    }
}

/// Un temps choisi, pour mesurer un effet seul.
#[cfg(test)]
pub fn fixer(code: u32, nuages: f32) {
    if let Ok(mut e) = ETAT.lock() {
        *e = Some((Temps { code, nuages, jour: false }, Instant::now()));
    }
}

/// Temps d'exemple pour `--apercu`.
pub fn donnees_fictives() {
    if let Ok(mut e) = ETAT.lock() {
        *e = Some((Temps { code: 2, nuages: 0.4, jour: false }, Instant::now()));
    }
    if let Ok(mut j) = JOUR.lock() {
        *j = Some((Jour { code: 2, temperature: 7.4, min: 3.0, max: 9.0 }, Instant::now()));
    }
}
