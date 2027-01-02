// Un thème = un dossier : `theme.toml` (nom, auteur, licence, couleurs, images, zones) et ses images.
// `format`, `id`, `version` et `version_min` : voir `entete`.
// Livrés : `images\themes\<dossier>\`. Déposés ou importés : `<données>\themes\<dossier>\`. Voir docs\Créer un thème.md.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, RwLock};

use serde::Deserialize;

use crate::commun::{self, THEMES};
use crate::langue::tr;
use crate::nouveaute;

/// Couleurs écrites dans le code des pages (titre, texte, texte doux, bordure, carte), que `[couleurs]` remplace.
pub const COULEURS: [u32; 5] = [0xecd7a4, 0xf1e6cc, 0xc9b68f, 0xb8965c, 0x070c18];
static PALETTE: [AtomicU32; 5] = [
    AtomicU32::new(COULEURS[0]),
    AtomicU32::new(COULEURS[1]),
    AtomicU32::new(COULEURS[2]),
    AtomicU32::new(COULEURS[3]),
    AtomicU32::new(COULEURS[4]),
];
/// Le nom de fichier du décor de chaque page, par son numéro (`config::PAGES`).
pub const CLES: [&str; 9] = ["", "cerveau", "suivi", "perfs", "actions", "ciel", "musique", "atelier", "horloge"];
pub const EXTENSIONS: [&str; 4] = ["jpeg", "jpg", "png", "webp"];
pub const MAX_TOML: u64 = 64 * 1024;
/// Version du format `theme.toml` lue par ce programme.
const FORMAT: i64 = 1;

/// Zone ronde (centre x, centre y, rayon) et panneau (gauche, haut, droite, bas), en fractions de l'image.
pub type Zone = Option<((f32, f32, f32), [f32; 4])>;

pub struct Theme {
    /// Nom du dossier, unique sur ce PC.
    pub id: String,
    /// `auteur.nom`, le même partout, et la version du thème.
    pub identite: String,
    pub version: String,
    phrase: String,
    phrase_fr: String,
    nom: String,
    nom_fr: String,
    pub auteur: String,
    pub licence: String,
    pub dossier: PathBuf,
    /// Fourni avec le programme.
    pub livre: bool,
    /// Supprimé depuis le démarrage : gardé, car un rang ne change jamais, mais plus proposé.
    retire: AtomicBool,
    /// L'image de Performances n'a pas de cadrans : le programme les dessine par-dessus.
    pub cadrans_dessines: bool,
    /// Style du Cerveau (0 à 5).
    pub style: usize,
    /// Ni livré, ni style écrit : le Cerveau prend une forme neutre aux couleurs du thème.
    pub neutre: bool,
    /// Dossier de thème dont le costume du chat est repris.
    pub chat: String,
    pub couleurs: [u32; 5],
    images: HashMap<String, String>,
    pub ciel: Zone,
    pub musique: Zone,
    /// Établi et panneau.
    pub atelier: Option<([f32; 4], [f32; 4])>,
}

impl Theme {
    pub fn nom(&self) -> &str {
        if self.nom_fr.is_empty() { &self.nom } else { tr(&self.nom, &self.nom_fr) }
    }

    /// Une phrase de présentation, sinon l'auteur.
    pub fn phrase(&self) -> &str {
        match (self.phrase.as_str(), self.phrase_fr.as_str()) {
            ("", _) => &self.auteur,
            (p, "") => p,
            (p, fr) => tr(p, fr),
        }
    }

    /// Le décor d'une page : le fichier annoncé, sinon `<page>.jpeg|jpg|png|webp`.
    pub fn image(&self, page: &str) -> Option<PathBuf> {
        let annonce = self.images.get(page).map(|f| self.dossier.join(f));
        let autres = EXTENSIONS.iter().map(|e| self.dossier.join(format!("{page}.{e}")));
        annonce.into_iter().chain(autres).find(|p| p.is_file())
    }

    fn retire(&self) -> bool {
        self.retire.load(Ordering::Relaxed)
    }

    /// Son dossier n'est plus là : il n'est plus proposé.
    pub fn retirer(&self) {
        self.retire.store(true, Ordering::Relaxed);
    }

    pub fn images_annoncees(&self) -> impl Iterator<Item = &String> {
        self.images.values()
    }
}

// ---------------------------------------------------------------- lecture de theme.toml

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Fichier {
    format: i64,
    id: String,
    version: String,
    #[allow(dead_code)] // lue par `entete`
    version_min: String,
    nom: String,
    nom_fr: String,
    phrase: String,
    phrase_fr: String,
    auteur: String,
    licence: String,
    style: Option<usize>,
    chat: String,
    cadrans_dessines: bool,
    couleurs: Couleurs,
    images: HashMap<String, String>,
    zones: Zones,
}

/// Lu d'abord et seul : un format plus récent peut avoir des champs inconnus ici.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Entete {
    format: Option<i64>,
    version_min: String,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Couleurs {
    titre: Option<String>,
    texte: Option<String>,
    texte_doux: Option<String>,
    bordure: Option<String>,
    carte: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Zones {
    ciel: Option<Rond>,
    musique: Option<Rond>,
    atelier: Option<Etabli>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rond {
    centre: [f32; 2],
    rayon: f32,
    panneau: [f32; 4],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Etabli {
    etabli: [f32; 4],
    panneau: [f32; 4],
}

/// Un nom de fichier ou de dossier sans chemin ni surprise Windows.
pub fn nom_sur(n: &str) -> bool {
    // Windows ignore les espaces avant le point, et lit « COM¹ » comme « COM1 ».
    let tige = n.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let reserve = ["CON", "PRN", "AUX", "NUL"].contains(&tige.as_str())
        || (tige.chars().count() == 4 && (tige.starts_with("COM") || tige.starts_with("LPT")) && tige.ends_with(|c: char| c.is_ascii_digit() || "¹²³".contains(c)));
    !n.is_empty()
        && n.len() <= 80
        && !n.starts_with('.')
        && !n.ends_with(['.', ' '])
        && !reserve
        && n.chars().all(|c| c.is_alphanumeric() || " -_.()".contains(c))
}

pub fn est_image(n: &str) -> bool {
    Path::new(n).extension().and_then(|e| e.to_str()).is_some_and(|e| EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

fn cadre(c: [f32; 4]) -> bool {
    c.iter().all(|v| (0.0..=1.0).contains(v)) && c[2] - c[0] >= 0.05 && c[3] - c[1] >= 0.05
}

fn rond(r: Option<Rond>) -> Result<Zone, String> {
    let Some(r) = r else { return Ok(None) };
    let ok = r.centre.iter().all(|v| (0.0..=1.0).contains(v)) && (0.03..=0.5).contains(&r.rayon) && cadre(r.panneau);
    ok.then_some(Some(((r.centre[0], r.centre[1], r.rayon), r.panneau))).ok_or_else(|| format!("zones : {}", tr("values between 0 and 1", "valeurs entre 0 et 1")))
}

/// Refuse ce que cette version du programme ne sait pas lire, en disant quoi faire.
/// `ce` : « Ce thème », « Ce compagnon ».
pub fn entete(texte: &str, ce: &str) -> Result<(), String> {
    let e: Entete = toml::from_str(texte).map_err(|e| e.message().to_string())?;
    let a_jour = |quoi: String| format!("{quoi} {} {}.", tr("Update", "Mettez à jour"), crate::nom::NOM);
    match e.format {
        None => return Err(tr("the line format = 1 is missing", "la ligne format = 1 manque").into()),
        Some(f) if f > FORMAT => {
            return Err(a_jour(format!("{ce} {} (format {f}).", tr("was made for a newer version", "est fait pour une version plus récente"))))
        }
        Some(f) if f < 1 => return Err(format!("format = {f} : {}", tr("unknown format", "format inconnu"))),
        _ => {}
    }
    if e.version_min.is_empty() {
        return Ok(());
    }
    let min = nouveaute::nombres(&e.version_min).ok_or_else(|| format!("version_min « {} » : {}", e.version_min, tr("expected 1.2.3", "attendu 1.2.3")))?;
    if nouveaute::nombres(nouveaute::VERSION).is_some_and(|v| v < min) {
        return Err(a_jour(format!("{ce} {} {}.", tr("needs at least version", "demande au moins la version"), e.version_min)));
    }
    Ok(())
}

/// `auteur.nom`, en minuscules sans accent, chiffres et tirets.
pub fn identite_valable(id: &str) -> bool {
    let p: Vec<&str> = id.split('.').collect();
    id.len() <= 60 && p.len() == 2 && p.iter().all(|m| !m.is_empty() && m.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
}

/// Lit le texte d'un `theme.toml`. `base` : le thème livré du même dossier, pour ce qui n'est pas précisé.
pub fn lire(texte: &str, id: &str, dossier: &Path, base: Option<usize>) -> Result<Theme, String> {
    entete(texte, tr("This theme", "Ce thème"))?;
    let f: Fichier = toml::from_str(texte).map_err(|e| e.message().to_string())?;
    if f.nom.trim().is_empty() {
        return Err(tr("the name (nom) is missing", "nom manquant").into());
    }
    if !identite_valable(&f.id) {
        return Err(format!("id « {} » : {}", f.id, tr("expected author.name (lowercase letters, digits, hyphens)", "attendu auteur.nom (minuscules, chiffres, tirets)")));
    }
    let version = if f.version.is_empty() { "1.0.0".into() } else { f.version };
    if nouveaute::nombres(&version).is_none() {
        return Err(format!("version « {version} » : {}", tr("expected 1.2.3", "attendu 1.2.3")));
    }
    let _ = f.format;
    let court = |s: String| s.trim().chars().take(60).collect::<String>();
    let style = f.style.or(base).unwrap_or(5).min(5);
    let mut couleurs = COULEURS;
    let c = f.couleurs;
    for (i, v) in [c.titre, c.texte, c.texte_doux, c.bordure, c.carte].into_iter().enumerate() {
        if let Some(v) = v {
            couleurs[i] = v
                .strip_prefix('#')
                .filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .ok_or_else(|| format!("{} « {v} » : {}", tr("color", "couleur"), tr("expected #rrggbb", "attendu #rrggbb")))?;
        }
    }
    if let Some(v) = f.images.values().find(|v| !nom_sur(v) || !est_image(v)) {
        return Err(format!("image « {v} » : {}", tr("a plain .jpeg, .png or .webp file name", "un simple nom de fichier .jpeg, .png ou .webp")));
    }
    let atelier = match f.zones.atelier {
        Some(a) if !(cadre(a.etabli) && cadre(a.panneau)) => return Err(format!("zones.atelier : {}", tr("values between 0 and 1", "valeurs entre 0 et 1"))),
        a => a.map(|a| (a.etabli, a.panneau)),
    };
    Ok(Theme {
        id: id.into(),
        identite: f.id,
        version,
        phrase: court(f.phrase),
        phrase_fr: court(f.phrase_fr),
        nom: court(f.nom),
        nom_fr: court(f.nom_fr),
        auteur: court(f.auteur),
        licence: court(f.licence),
        dossier: dossier.into(),
        livre: base.is_some(),
        retire: AtomicBool::new(false),
        cadrans_dessines: f.cadrans_dessines,
        style,
        neutre: f.style.or(base).is_none(),
        chat: THEMES.iter().find(|t| t.0 == f.chat).map_or(THEMES[style].0, |t| t.0).into(),
        couleurs,
        images: f.images,
        ciel: rond(f.zones.ciel)?,
        musique: rond(f.zones.musique)?,
        atelier,
    })
}

fn lire_dossier(dossier: &Path, id: &str, base: Option<usize>) -> Option<Theme> {
    let f = dossier.join("theme.toml");
    if f.metadata().ok()?.len() > MAX_TOML {
        return None;
    }
    match lire(&std::fs::read_to_string(&f).ok()?, id, dossier, base) {
        Ok(t) => Some(t),
        Err(e) => {
            crate::dbg(&format!("thème {id} ignoré : {e}"));
            if let Ok(mut i) = IGNORES.lock() {
                i.push((id.into(), e));
            }
            None
        }
    }
}

// ---------------------------------------------------------------- liste

/// Dossiers refusés à la dernière lecture, avec la raison : montrés dans les réglages.
static IGNORES: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

pub fn ignores() -> Vec<(String, String)> {
    IGNORES.lock().map(|i| i.clone()).unwrap_or_default()
}

/// Les six livrés d'abord (leur rang est aussi leur style), puis les autres. Un rang ne change jamais.
static TOUS: RwLock<Vec<&'static Theme>> = RwLock::new(Vec::new());

/// Où déposer ou importer un thème : `--themes <dossier>`, sinon `themes` à côté des réglages.
pub fn dossier_perso() -> Option<PathBuf> {
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    match args.iter().position(|a| a == "--themes").and_then(|i| args.get(i + 1)) {
        Some(d) => Some(d.into()),
        None => Some(crate::config::dossier()?.join("themes")),
    }
}

fn livre(rang: usize, racine: &Path) -> Theme {
    let (id, nom) = THEMES[rang];
    let d = racine.join(id);
    lire_dossier(&d, id, Some(rang)).unwrap_or_else(|| Theme {
        id: id.into(),
        identite: format!("wonderpane.{id}"),
        version: nouveaute::VERSION.into(),
        phrase: String::new(),
        phrase_fr: String::new(),
        nom: nom.into(),
        nom_fr: String::new(),
        auteur: String::new(),
        licence: String::new(),
        dossier: d,
        livre: true,
        retire: AtomicBool::new(false),
        cadrans_dessines: false,
        style: rang,
        neutre: false,
        chat: id.into(),
        couleurs: COULEURS,
        images: HashMap::new(),
        ciel: None,
        musique: None,
        atelier: None,
    })
}

/// Ajoute à la liste les dossiers de `racine` qui ont un `theme.toml` et un nom encore libre.
fn ajouter(liste: &mut Vec<&'static Theme>, racine: &Path) {
    let Ok(entrees) = std::fs::read_dir(racine) else { return };
    let mut noms: Vec<String> = entrees
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    noms.sort();
    for id in noms {
        if liste.iter().any(|t| !t.retire() && t.id.eq_ignore_ascii_case(&id)) {
            continue;
        }
        if let Some(t) = lire_dossier(&racine.join(&id), &id, None) {
            liste.push(Box::leak(Box::new(t)));
        }
    }
}

/// Relit les dossiers : un thème déposé apparaît sans redémarrer.
pub fn rescanner() {
    let racine = commun::racine().join("images").join("themes");
    let Ok(mut l) = TOUS.write() else { return };
    if let Ok(mut i) = IGNORES.lock() {
        i.clear();
    }
    if l.is_empty() {
        for rang in 0..THEMES.len() {
            l.push(Box::leak(Box::new(livre(rang, &racine))));
        }
    }
    ajouter(&mut l, &racine);
    if let Some(d) = dossier_perso() {
        ajouter(&mut l, &d);
    }
}

fn tous() -> Vec<&'static Theme> {
    if TOUS.read().map(|l| l.is_empty()).unwrap_or(false) {
        rescanner();
    }
    TOUS.read().map(|l| l.clone()).unwrap_or_default()
}

/// Vrai pour un thème créé ou importé, dans un vrai dossier posé directement dans `racine` : le seul qu'on peut
/// supprimer. Chemin complet exigé : sans lui, Windows effacerait au lieu de mettre à la corbeille.
pub fn supprimable(t: &Theme, racine: &Path) -> bool {
    let d = &t.dossier;
    !t.livre
        && racine.is_absolute()
        && d.parent() == Some(racine)
        && d.file_name() == Some(std::ffi::OsStr::new(&t.id))
        // Un lien mènerait ailleurs.
        && d.symlink_metadata().is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
}

/// Les thèmes proposés, avec leur rang.
pub fn liste() -> Vec<(usize, &'static Theme)> {
    tous().into_iter().enumerate().filter(|(_, t)| !t.retire()).collect()
}

pub fn theme(rang: usize) -> &'static Theme {
    let l = tous();
    l[rang.min(l.len() - 1)]
}

/// Le rang d'un thème proposé, par son dossier.
pub fn rang(id: &str) -> Option<usize> {
    liste().into_iter().find(|(_, t)| t.id.eq_ignore_ascii_case(id)).map(|(i, _)| i)
}

/// Un rang utilisable : un thème inconnu ou supprimé rend le steampunk.
pub fn valide(rang: usize) -> usize {
    if tous().get(rang).is_some_and(|t| !t.retire()) { rang } else { 5 }
}

/// Les couleurs du thème courant prennent la place de celles écrites dans les pages.
pub fn appliquer_palette(rang: usize) {
    for (p, c) in PALETTE.iter().zip(theme(rang).couleurs) {
        p.store(c, Ordering::Relaxed);
    }
}

pub fn teinte(c: u32) -> u32 {
    COULEURS.iter().position(|&x| x == c).map_or(c, |i| PALETTE[i].load(Ordering::Relaxed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_themes_livres_se_lisent() {
        let racine = Path::new(env!("CARGO_MANIFEST_DIR")).join("images").join("themes");
        for (rang, (id, _)) in THEMES.iter().enumerate() {
            let t = lire_dossier(&racine.join(id), id, Some(rang)).unwrap_or_else(|| panic!("{id}"));
            assert!(t.ciel.is_some() && t.musique.is_some() && t.atelier.is_some(), "{id}");
            assert!(t.images_annoncees().all(|f| t.dossier.join(f).is_file()), "{id}");
            assert_eq!(t.style, rang, "{id}");
        }
    }

    #[test]
    fn le_modele_se_lit_et_les_erreurs_sont_refusees() {
        let modele = include_str!("../docs/modele-theme/theme.toml");
        assert!(lire(modele, "modele", Path::new("x"), None).is_ok());
        for mauvais in ["nom=\"a\"\n[images]\nciel=\"../x.png\"", "nom=\"a\"\n[couleurs]\ntitre=\"red\"", "nom=\"a\"\ncode=\"x\"", "auteur=\"a\""] {
            let mauvais = format!("format=1\nid=\"a.b\"\n{mauvais}");
            assert!(lire(&mauvais, "a", Path::new("x"), None).is_err(), "{mauvais}");
        }
    }

    #[test]
    fn seul_un_dossier_de_theme_de_la_personne_se_supprime() {
        let racine = std::env::temp_dir().join(format!("wp-supprimer-{}", std::process::id()));
        std::fs::create_dir_all(racine.join("a").join("b")).unwrap();
        let theme = |id: &str, dossier: &Path, base| lire("format=1\nid=\"moi.a\"\nnom=\"a\"", id, dossier, base).unwrap();
        let a = racine.join("a");
        assert!(supprimable(&theme("a", &a, None), &racine));
        assert!(!supprimable(&theme("a", &a, Some(0)), &racine), "livré");
        for (id, d) in [("b", a.join("b")), ("absent", racine.join("absent")), ("..", racine.join("..")), ("", racine.clone()), ("autre", a.clone())] {
            assert!(!supprimable(&theme(id, &d, None), &racine), "{id}");
        }
        assert!(!supprimable(&theme("a", Path::new("themes\\a"), None), Path::new("themes")), "chemin relatif");
        std::fs::remove_dir_all(&racine).unwrap();
    }

    #[test]
    fn un_theme_supprime_n_est_plus_propose_et_peut_revenir() {
        let t = |id: &str| -> &'static Theme { Box::leak(Box::new(lire("format=1\nid=\"moi.a\"\nnom=\"a\"", id, Path::new("x"), None).unwrap())) };
        let racine = std::env::temp_dir().join(format!("wp-revenir-{}", std::process::id()));
        std::fs::create_dir_all(racine.join("a")).unwrap();
        std::fs::write(racine.join("a").join("theme.toml"), "format=1\nid=\"moi.a\"\nnom=\"a\"").unwrap();
        let mut l = vec![t("a")];
        ajouter(&mut l, &racine);
        assert_eq!(l.len(), 1);
        l[0].retirer();
        ajouter(&mut l, &racine);
        assert_eq!((l.len(), l[0].retire(), l[1].retire()), (2, true, false));
        std::fs::remove_dir_all(&racine).unwrap();
    }

    #[test]
    fn cadrans_et_style_facultatifs() {
        let lu = |t: &str, base| lire(&format!("format=1\nid=\"moi.a\"\nnom=\"a\"\n{t}"), "a", Path::new("x"), base).map(|t| (t.cadrans_dessines, t.neutre, t.style));
        assert_eq!(lu("", None), Ok((false, true, 5)));
        assert_eq!(lu("style=5\ncadrans_dessines=true", None), Ok((true, false, 5)));
        assert_eq!(lu("", Some(2)), Ok((false, false, 2)));
        assert!(lu("cadrans_dessines=1", None).is_err());
    }

    #[test]
    fn noms_reserves_de_windows() {
        assert!(["ciel.png", "Mon thème (2)", "comète.png", "com.png"].iter().all(|n| nom_sur(n)));
        assert!(["CON.png", "nul", "con .png", "COM1.png", "com¹.png", "LPT³", ".x", "a.", "a/b", "a:b", ""].iter().all(|n| !nom_sur(n)));
    }

    #[test]
    fn format_identite_et_versions() {
        let essai = |t: &str| lire(&format!("{t}\nnom=\"a\""), "a", Path::new("x"), None).map(|t| (t.identite.clone(), t.version.clone()));
        assert_eq!(essai("format=1\nid=\"moi.lagon-2\"\nversion=\"1.4.0\"\nversion_min=\"0.6.0\""), Ok(("moi.lagon-2".into(), "1.4.0".into())));
        // Un format plus récent est refusé pour cette raison, même avec des champs inconnus.
        let e = essai("format=2\nnouveau=true\nid=\"moi.a\"").unwrap_err();
        assert!(e.contains("format 2") && e.contains(crate::nom::NOM), "{e}");
        let e = essai("format=1\nid=\"moi.a\"\nversion_min=\"99.0.0\"").unwrap_err();
        assert!(e.contains("99.0.0") && e.contains(crate::nom::NOM), "{e}");
        for mauvais in ["id=\"moi.a\"", "format=0\nid=\"moi.a\"", "format=1", "format=1\nid=\"a\"", "format=1\nid=\"Moi.a\"", "format=1\nid=\"a.b.c\"", "format=1\nid=\"a.b\"\nversion=\"un\"", "format=1\nid=\"a.b\"\nversion_min=\"x\""] {
            assert!(essai(mauvais).is_err(), "{mauvais}");
        }
    }
}
