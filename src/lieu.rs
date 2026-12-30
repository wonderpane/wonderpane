// La ville (météo, ciel) et le lien d'agenda, choisis dans le programme : <dossier>\lieu.toml.
// Sans ce fichier, la section [meteo] de perso.toml sert encore. Sans ville, météo et ciel sont masqués.
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use serde::Deserialize;

#[derive(Clone, Default, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct Lieu {
    pub lieu: String,
    pub latitude: f64,
    pub longitude: f64,
    /// Lien iCal (secret : jamais écrit dans un journal).
    pub agenda: String,
}

impl Lieu {
    pub fn connu(&self) -> bool {
        self.latitude != 0.0 || self.longitude != 0.0
    }
}

static L: Mutex<Option<Lieu>> = Mutex::new(None);
/// Change à chaque réglage : les pages refont alors leurs calculs.
static VERSION: AtomicU32 = AtomicU32::new(0);

fn lu() -> Lieu {
    let fichier = crate::config::dossier().and_then(|d| std::fs::read_to_string(d.join("lieu.toml")).ok());
    let mut l: Lieu = fichier.and_then(|t| toml::from_str(t.trim_start_matches('\u{feff}')).ok()).unwrap_or_default();
    if !l.connu() {
        let m = &crate::perso::get().meteo;
        (l.lieu, l.latitude, l.longitude) = (m.lieu.clone(), m.latitude, m.longitude);
    }
    l
}

pub fn actuel() -> Lieu {
    L.lock().map(|mut l| l.get_or_insert_with(lu).clone()).unwrap_or_default()
}

pub fn version() -> u32 {
    VERSION.load(Ordering::Relaxed)
}

fn ecrire(l: &Lieu) -> String {
    // Une chaîne JSON est aussi une chaîne TOML entre guillemets.
    let s = |t: &str| serde_json::to_string(t).unwrap_or_else(|_| "\"\"".into());
    format!("lieu = {}\nlatitude = {:?}\nlongitude = {:?}\nagenda = {}\n", s(&l.lieu), l.latitude, l.longitude, s(&l.agenda))
}

/// Change la ville ou l'agenda, les enregistre et relance les lectures.
pub fn regler(l: Lieu) {
    if let Some(d) = crate::config::dossier() {
        let _ = crate::config::ecrire_fichier(&d.join("lieu.toml"), &ecrire(&l));
    }
    if let Ok(mut e) = L.lock() {
        *e = Some(l);
    }
    VERSION.fetch_add(1, Ordering::Relaxed);
    crate::meteo::relire();
    crate::agenda::relire();
}

/// Un lien d'agenda accepté : `https://` ou `webcal://`, ou rien pour l'enlever.
pub fn lien_valable(l: &str) -> bool {
    l.is_empty() || ((l.starts_with("https://") || l.starts_with("webcal://")) && l.len() > 12 && !l.contains(char::is_whitespace))
}

/// Sans rien enregistrer (pour `--apercu`).
pub fn regler_en_memoire(l: Lieu) {
    if let Ok(mut e) = L.lock() {
        *e = Some(l);
    }
}

/// Pour `--apercu --sans-ville`.
pub fn oublier() {
    regler_en_memoire(Lieu { agenda: actuel().agenda, ..Default::default() });
}

// ---------------------------------------------------------------- recherche d'une ville

#[derive(Clone, Debug, PartialEq)]
pub struct Trouve {
    pub nom: String,
    /// « Ville, région, pays », pour distinguer les homonymes.
    pub libelle: String,
    pub latitude: f64,
    pub longitude: f64,
}

fn encoder(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

fn interpreter(corps: &[u8]) -> Option<Vec<Trouve>> {
    let v: serde_json::Value = serde_json::from_slice(corps).ok()?;
    if !v.is_object() || v.get("error").is_some() {
        return None;
    }
    // Sans résultat, la clé `results` est absente.
    let Some(r) = v.get("results").and_then(|r| r.as_array()) else { return Some(Vec::new()) };
    Some(r
        .iter()
        .filter_map(|x| {
            let s = |k: &str| x.get(k).and_then(|v| v.as_str()).unwrap_or_default();
            let nom = s("name").to_string();
            let libelle = [s("name"), s("admin1"), s("country")].iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join(", ");
            Some(Trouve { libelle, latitude: x.get("latitude")?.as_f64()?, longitude: x.get("longitude")?.as_f64()?, nom })
        })
        .collect())
}

/// Géocodage d'Open-Meteo (sans clé). Bloquant : à appeler dans un fil. None : pas de réponse.
pub fn chercher(nom: &str) -> Option<Vec<Trouve>> {
    let nom = nom.trim();
    if nom.chars().count() < 2 {
        return Some(Vec::new());
    }
    let langue = if crate::langue::anglais() { "en" } else { "fr" };
    let chemin = format!("/v1/search?name={}&count=6&format=json&language={langue}", encoder(nom));
    let r = crate::http::Http::new().ok()?.get("geocoding-api.open-meteo.com", &chemin).ok()?;
    if r.status != 200 {
        return None;
    }
    interpreter(&r.body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore] // réseau
    fn recherche_reelle() {
        assert!(chercher("Lyon").unwrap().iter().any(|t| t.nom == "Lyon"));
        assert!(chercher("zzzzqqqq").unwrap().is_empty());
    }

    #[test]
    fn liens_d_agenda() {
        assert!(["", "https://a.example/b.ics", "webcal://a.example/b.ics"].iter().all(|l| lien_valable(l)));
        assert!(["http://a.example/b.ics", "b.ics", "https://", "https://a.example/b c"].iter().all(|l| !lien_valable(l)));
    }

    #[test]
    fn ville_trouvee_et_fichier_relu() {
        let t = interpreter(br#"{"results":[{"name":"Lyon","latitude":45.75,"longitude":4.85,"country":"France","admin1":"Auvergne-Rhone-Alpes"}]}"#).unwrap();
        assert_eq!(t[0].libelle, "Lyon, Auvergne-Rhone-Alpes, France");
        assert!(interpreter(br#"{"generationtime_ms":0.1}"#).unwrap().is_empty());
        assert!(interpreter(br#"{"error":true,"reason":"x"}"#).is_none());
        assert_eq!(encoder("Saint-Étienne, FR"), "Saint-%C3%89tienne%2C%20FR");
        let l = Lieu { lieu: "L'\"Aigle\"".into(), latitude: -48.0, longitude: 0.5, agenda: "https://a/b?c=1&d=é".into() };
        assert_eq!(toml::from_str::<Lieu>(&ecrire(&l)).unwrap(), l);
    }
}
