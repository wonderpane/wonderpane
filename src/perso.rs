// Tout ce qui est propre à une personne (chemins, noms, lieu) vit dans %APPDATA%\Wonderpane\perso.toml,
// jamais dans le code. Sans ce fichier, les pages concernées restent vides ou sobres.
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use serde::Deserialize;

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Perso {
    /// Coffre Obsidian affiché par la page Cerveau.
    pub coffre: String,
    /// Dossier facultatif contenant `logos\` et les polices de la page Suivi.
    pub ressources: String,
    pub suivi: Suivi,
    pub meteo: Meteo,
    pub atelier: Atelier,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Suivi {
    /// Dossier `logs` lu par la page Suivi (lecture seule).
    pub logs: String,
    /// Texte du lien entre les deux machines.
    pub lien: String,
    pub nas1: Machine,
    pub nas2: Machine,
    /// Nom lisible de chaque script du journal.
    pub titres: HashMap<String, String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Machine {
    /// Identifiant du bloc dans `etat_global.json`.
    pub bloc: String,
    pub nom: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Meteo {
    pub lieu: String,
    pub latitude: f64,
    pub longitude: f64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Atelier {
    /// Dossiers du coffre montrés par la page Atelier (chemins relatifs). Rien d'autre n'est lu.
    pub dossiers: Vec<String>,
}

/// L'option « J'utilise Obsidian », choisie dans les réglages : `<dossier>\obsidian.toml`.
/// Sans ce fichier, `coffre` et `[atelier]` de perso.toml servent encore.
#[derive(Clone, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct Obsidian {
    /// Montre les pages Cerveau et Atelier.
    pub actif: bool,
    pub coffre: String,
    /// Dossiers du coffre lus par la page Atelier (chemins relatifs).
    pub dossiers: Vec<String>,
}

static O: Mutex<Option<Obsidian>> = Mutex::new(None);

pub fn obsidian() -> Obsidian {
    let lu = || {
        let f = crate::config::dossier().and_then(|d| std::fs::read_to_string(d.join("obsidian.toml")).ok());
        f.and_then(|t| toml::from_str(&t).ok()).unwrap_or_else(|| Obsidian {
            actif: cfg!(any(feature = "perso", test)),
            coffre: get().coffre.clone(),
            dossiers: get().atelier.dossiers.clone(),
        })
    };
    O.lock().map(|mut o| o.get_or_insert_with(lu).clone()).unwrap_or_default()
}

fn enregistrer(d: &std::path::Path, o: &Obsidian) -> std::io::Result<()> {
    // Une chaîne JSON est aussi une chaîne TOML entre guillemets.
    let s = |t: &str| serde_json::to_string(t).unwrap_or_else(|_| "\"\"".into());
    let dossiers: Vec<String> = o.dossiers.iter().map(|d| s(d)).collect();
    let texte = format!("actif = {}\ncoffre = {}\ndossiers = [{}]\n", o.actif, s(&o.coffre), dossiers.join(", "));
    crate::config::ecrire_fichier(&d.join("obsidian.toml"), &texte)
}

pub fn regler_obsidian(o: Obsidian) {
    if let Some(d) = crate::config::dossier() {
        let _ = enregistrer(&d, &o);
    }
    if let Ok(mut x) = O.lock() {
        *x = Some(o);
    }
}

static P: OnceLock<Perso> = OnceLock::new();

/// Données d'exemple de `--apercu` : aucun fichier n'est lu.
pub fn fictif() {
    let _ = P.set(toml::from_str(
        "[meteo]\nlieu='Paris'\nlatitude=48.85\nlongitude=2.35\n[atelier]\ndossiers=['Projets']\n\
         [suivi]\nlien='VPN'\n[suivi.nas1]\nbloc='nas_a'\nnom='Serveur A'\n[suivi.nas2]\nbloc='nas_b'\nnom='Serveur B'",
    ).unwrap_or_default());
}

pub fn get() -> &'static Perso {
    // Les tests tournent ensemble : le premier arrivé fixerait sinon une configuration vide pour tous.
    if cfg!(test) {
        fictif();
    }
    P.get_or_init(|| {
        let Some(f) = crate::config::dossier().map(|d| d.join("perso.toml")) else { return Perso::default() };
        match std::fs::read_to_string(&f) {
            Ok(t) => toml::from_str(t.trim_start_matches('\u{feff}')).unwrap_or_else(|e| {
                crate::dbg(&format!("perso.toml illisible : {e}"));
                Perso::default()
            }),
            Err(_) => Perso::default(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obsidian_ecrit_sans_risque_de_coupure() {
        let d = std::env::temp_dir().join(format!("wp-obsidian-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let lu = || toml::from_str::<Obsidian>(&std::fs::read_to_string(d.join("obsidian.toml")).unwrap()).unwrap() == exemple("A");
        enregistrer(&d, &exemple("A")).unwrap();
        assert!(lu() && !d.join("obsidian.tmp").exists());
        // Une écriture qui échoue en route laisse le fichier d'avant entier.
        std::fs::create_dir(d.join("obsidian.tmp")).unwrap();
        assert!(enregistrer(&d, &exemple("B")).is_err() && lu());
        std::fs::remove_dir_all(&d).unwrap();
    }

    fn exemple(n: &str) -> Obsidian {
        Obsidian { actif: true, coffre: format!("C:\\coffre \"{n}\""), dossiers: vec!["é".into()] }
    }
}
