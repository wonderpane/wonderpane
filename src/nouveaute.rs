// La version de ce programme, ses notes et l'endroit où il est publié. La recherche et l'installation sont dans maj.rs.
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

/// Un essai de mise à jour compile plusieurs versions fictives du même code.
#[cfg(feature = "essai-maj")]
pub const VERSION: &str = match option_env!("WONDERPANE_VERSION_ESSAI") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};
#[cfg(not(feature = "essai-maj"))]
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Le dépôt GitHub public (« compte/dépôt »). La version privée n'y est pas liée.
pub const DEPOT: &str = if cfg!(feature = "perso") { "" } else { "wonderpane/wonderpane" };

/// « 1.2.3 » ou « v1.2.3 » (une suite en « -beta » est ignorée).
pub fn nombres(v: &str) -> Option<[u32; 3]> {
    let v = v.trim();
    let v = v.strip_prefix('v').unwrap_or(v).split('-').next()?;
    let mut n = v.split('.').map(|x| x.parse::<u32>().ok());
    let r = [n.next()??, n.next()??, n.next()??];
    n.next().is_none().then_some(r)
}

// ---------------------------------------------------------------- notes de version

/// Les notes de toutes les versions, embarquées, la plus récente en tête. preparer-version.ps1 les remplit avant de
/// compiler ; dans l'export public, ces deux fichiers sont à la racine (le chemin est changé par exporter-public.ps1).
const JOURNAL_EN: &str = include_str!("../CHANGELOG.md");
const JOURNAL_FR: &str = include_str!("../NOUVEAUTES.md");

/// Sans le titre du fichier.
pub fn journal(anglais: bool) -> &'static str {
    let t = if anglais { JOURNAL_EN } else { JOURNAL_FR };
    t.find("\n## ").map_or(t, |i| &t[i + 1..])
}

/// Les notes d'une publication : l'anglais, puis après « ## Français » le français. Sans cette section, ou si la partie
/// voulue est vide, tout est montré.
pub fn dans_la_langue(notes: &str, anglais: bool) -> &str {
    let mut debut = 0;
    for ligne in notes.split_inclusive('\n') {
        if ligne.trim() == "## Français" {
            let voulu = if anglais { &notes[..debut] } else { &notes[debut + ligne.len()..] }.trim();
            return if voulu.is_empty() { notes.trim() } else { voulu };
        }
        debut += ligne.len();
    }
    notes.trim()
}

// ---------------------------------------------------------------- après une mise à jour

/// Dans le dossier des réglages : la plus récente version dont les nouveautés ont été annoncées.
pub const VUE: &str = "version-vue.txt";
static A_DIRE: AtomicBool = AtomicBool::new(false);

#[derive(Debug, PartialEq)]
enum Suite {
    Annoncer,
    Noter,
    Rien,
}

/// `vue` : ce que dit la mémoire ; `reglages` : il y en avait déjà au démarrage.
fn suite(vue: Option<&str>, reglages: bool, ici: &str) -> Suite {
    match vue.and_then(nombres) {
        Some(v) if nombres(ici) > Some(v) => Suite::Annoncer,
        // La même, ou un retour en arrière : la mémoire garde la plus récente.
        Some(_) => Suite::Rien,
        // Sans mémoire mais avec des réglages : on vient d'une version d'avant la 0.8. Sinon, première installation.
        None if reglages => Suite::Annoncer,
        None => Suite::Noter,
    }
}

fn fichier() -> Option<PathBuf> {
    Some(crate::config::dossier()?.join(VUE))
}

fn noter() {
    if let Some(f) = fichier() {
        let _ = crate::config::ecrire_fichier(&f, VERSION);
    }
}

/// Au démarrage, quelle que soit la façon dont cette version est arrivée (bouton, setup, zip remplacé à la main).
pub fn demarrer(reglages: bool) {
    let vue = fichier().and_then(|f| std::fs::read_to_string(f).ok());
    match suite(vue.as_deref(), reglages, VERSION) {
        Suite::Annoncer => A_DIRE.store(true, Ordering::Relaxed),
        Suite::Noter => noter(),
        Suite::Rien => {}
    }
}

/// Des nouveautés attendent d'être annoncées.
pub fn a_dire() -> bool {
    A_DIRE.load(Ordering::Relaxed)
}

/// Annoncées, ou déjà sous les yeux : c'est noté. Tant qu'elles attendent (jeu…), même un redémarrage les garde.
pub fn dites() {
    if A_DIRE.swap(false, Ordering::Relaxed) {
        noter();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quand_annoncer() {
        // Toute première installation.
        assert_eq!(suite(None, false, "0.8.0"), Suite::Noter);
        // Venu de la 0.6 ou de la 0.7 : des réglages, pas de mémoire (ou une mémoire illisible).
        assert_eq!(suite(None, true, "0.8.0"), Suite::Annoncer);
        assert_eq!(suite(Some("?"), true, "0.8.0"), Suite::Annoncer);
        // Montée, même sans réglages.ini ; même version ; retour en arrière.
        assert_eq!(suite(Some("0.8.0\n"), true, "0.10.0"), Suite::Annoncer);
        assert_eq!(suite(Some("0.8.0"), false, "0.9.0"), Suite::Annoncer);
        assert_eq!(suite(Some("0.8.0"), true, "0.8.0"), Suite::Rien);
        assert_eq!(suite(Some("0.9.0"), true, "0.8.0"), Suite::Rien);
    }

    #[test]
    fn notes_dans_la_langue() {
        let n = "- One\r\n\r\n## Français\r\n- Une\r\n";
        assert_eq!((dans_la_langue(n, true), dans_la_langue(n, false)), ("- One", "- Une"));
        // Sans section française, ou avec une section vide : tout.
        for n in ["## Example\n- One", "- One\n## Français\n", "- En français dans « ## Français » au milieu d'une ligne"] {
            assert_eq!(dans_la_langue(n, false), n.trim());
        }
    }

    /// Les deux journaux avancent ensemble. Entre deux publications, la version en cours peut ne pas y être encore :
    /// sa présence est contrôlée par preparer-version.ps1, qui l'écrit.
    #[test]
    fn journaux_des_deux_langues() {
        let versions = |anglais| {
            let j = journal(anglais);
            assert!(j.starts_with("## "), "{j}");
            j.lines().filter_map(|l| l.strip_prefix("## ")).map(|l| nombres(l.split(' ').next().unwrap()).expect(l)).collect::<Vec<_>>()
        };
        let en = versions(true);
        assert_eq!(en, versions(false));
        assert!(en.windows(2).all(|v| v[0] > v[1]), "la plus récente en premier, chacune une fois : {en:?}");
        assert!(en.contains(&[0, 7, 0]) && en.contains(&[0, 6, 0]));
        assert!(Some(en[0]) <= nombres(env!("CARGO_PKG_VERSION")), "des notes en avance sur Cargo.toml");
    }

    #[test]
    fn versions_comparees() {
        assert!(nombres("v0.10.0") > nombres("0.9.9"));
        assert_eq!(nombres("v1.2.3-beta"), Some([1, 2, 3]));
        assert!(["", "1.2", "1.2.3.4", "a.b.c"].iter().all(|v| nombres(v).is_none()));
        assert!(nombres(VERSION).is_some());
    }
}
