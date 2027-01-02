// Compagnons à importer : un .zip avec compagnon.toml et ses atlas (voir docs\Écosystème.md, section 3).
// Mêmes contrôles que les thèmes (theme_zip.rs) ; les atlas sont vérifiés avant d'être écrits, puis à chaque lecture.
// « Mon animal » n'est jamais touché : choisir un compagnon le masque, revenir à celui d'origine le montre.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::chat::{atlas_sain, MAX_ATLAS};
use crate::commun::THEMES;
use crate::langue::{anglais, tr};
use crate::theme_zip;
use crate::themes;

const FICHE: &str = "compagnon.toml";
const CHOIX: &str = "choisi.txt";
const DEFAUT: &str = "defaut";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // tout est lu, pour refuser un champ inconnu ; tout n'est pas encore montré
pub struct Fiche {
    format: i64,
    id: String,
    version: String,
    #[serde(default)]
    version_min: String,
    nom: String,
    #[serde(default)]
    nom_fr: String,
    #[serde(default)]
    auteur: String,
    #[serde(default)]
    licence: String,
    #[serde(default)]
    apercu: String,
    /// Thème (ou « defaut ») -> atlas.
    costumes: BTreeMap<String, String>,
}

impl Fiche {
    pub fn nom(&self) -> &str {
        if anglais() || self.nom_fr.is_empty() { &self.nom } else { &self.nom_fr }
    }
}

fn est_atlas(n: &str) -> bool {
    Path::new(n).extension().is_some_and(|e| e.eq_ignore_ascii_case("atlas"))
}

fn lire_fiche(texte: &str) -> Result<Fiche, String> {
    themes::entete(texte, tr("This companion", "Ce compagnon"))?;
    let f: Fiche = toml::from_str(texte).map_err(|e| e.message().to_string())?;
    let lisible = |n: &str| n.chars().count() <= 60 && !n.chars().any(char::is_control);
    if f.nom.trim().is_empty() || !lisible(&f.nom) || !lisible(&f.nom_fr) {
        return Err(tr("the name (nom) is missing or too long", "nom manquant ou trop long").into());
    }
    if !themes::identite_valable(&f.id) {
        return Err(format!("id « {} » : {}", f.id, tr("expected author.name (lowercase letters, digits, hyphens)", "attendu auteur.nom (minuscules, chiffres, tirets)")));
    }
    if !f.costumes.contains_key(DEFAUT) {
        return Err(tr("the « defaut » costume is missing", "le costume « defaut » manque").into());
    }
    for (cle, atlas) in &f.costumes {
        if cle != DEFAUT && !THEMES.iter().any(|t| t.0 == cle) {
            return Err(format!("{} {cle}", tr("unknown costume:", "costume inconnu :")));
        }
        if !themes::nom_sur(atlas) || !est_atlas(atlas) {
            return Err(format!("{} {atlas}", tr("unusable atlas name:", "nom d'atlas refusé :")));
        }
    }
    Ok(f)
}

pub fn racine() -> Option<PathBuf> {
    Some(crate::config::dossier()?.join("compagnons"))
}

/// Importe `zip` dans un nouveau dossier de `racine` et renvoie son nom. Rien n'est remplacé ni choisi.
/// COM doit être initialisé sur le fil appelant.
pub fn importer(zip: &Path, racine: &Path) -> Result<String, String> {
    let limite = |nom: &str| {
        if nom == FICHE {
            Some(themes::MAX_TOML)
        } else if est_atlas(nom) {
            Some(MAX_ATLAS)
        } else {
            themes::est_image(nom).then_some(theme_zip::MAX_FICHIER)
        }
    };
    let defaut = |nom: &str, o: &[u8]| {
        if nom == FICHE {
            None
        } else if est_atlas(nom) {
            (!atlas_sain(o)).then(|| tr("Damaged or oversized atlas:", "Atlas abîmé ou démesuré :"))
        } else {
            (!theme_zip::image_saine(o)).then(|| tr("Not a usable image:", "Image refusée :"))
        }
    };
    let interdit = tr("Only atlases, images and compagnon.toml are allowed:", "Seuls les atlas, les images et compagnon.toml sont admis :");
    let fichiers = theme_zip::contenu(zip, FICHE, interdit, &limite, &defaut)?;

    let toml = fichiers.iter().find(|(n, _)| n == FICHE).ok_or_else(|| tr("compagnon.toml is missing.", "compagnon.toml est absent.").to_string())?;
    let texte = std::str::from_utf8(&toml.1).map_err(|e| format!("{FICHE} : {e}"))?;
    let fiche = lire_fiche(texte).map_err(|e| format!("{FICHE} : {e}"))?;
    if let Some(a) = fiche.costumes.values().find(|a| !fichiers.iter().any(|(n, _)| n == *a)) {
        return Err(format!("{} {a}", tr("Missing atlas:", "Atlas absent :")));
    }
    oublier_disparu(racine)?;
    let base = theme_zip::identifiant(zip, "compagnon");
    theme_zip::ecrire(fichiers, racine, &base, FICHE, &|_| false)
        .map_err(|e| format!("{} {e}", tr("Failed:", "Échec :")))?
        .ok_or_else(|| tr("Cannot create the companion folder.", "Impossible de créer le dossier du compagnon.").into())
}

/// Lit un fichier sans dépasser `max` octets.
fn lire_borne(p: &Path, max: u64) -> Option<Vec<u8>> {
    let m = std::fs::metadata(p).ok()?;
    (m.is_file() && m.len() <= max).then(|| std::fs::read(p).ok()).flatten()
}

/// Un compagnon installé. Un nom avec un point est un dossier mis de côté.
fn installe(racine: &Path, id: &str) -> Option<Fiche> {
    if !themes::nom_sur(id) || id.contains('.') {
        return None;
    }
    let texte = String::from_utf8(lire_borne(&racine.join(id).join(FICHE), themes::MAX_TOML)?).ok()?;
    lire_fiche(&texte).map_err(|e| crate::dbg(&format!("compagnon {id} ignoré : {e}"))).ok()
}

fn lister(racine: &Path) -> Vec<(String, Fiche)> {
    let mut v: Vec<(String, Fiche)> = std::fs::read_dir(racine)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter_map(|id| installe(racine, &id).map(|f| (id, f)))
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

/// Le nom du dossier choisi ; None : le compagnon d'origine (aussi quand le choisi a disparu).
fn choisi(racine: &Path) -> Option<String> {
    let texte = String::from_utf8(lire_borne(&racine.join(CHOIX), 200)?).ok()?;
    let id = texte.trim();
    installe(racine, id).map(|_| id.to_string())
}

fn choisir_dans(racine: &Path, id: Option<&str>) -> Result<(), String> {
    match std::fs::write(racine.join(CHOIX), id.unwrap_or("")) {
        // Sans dossier « compagnons », il n'y a rien à oublier.
        Err(e) if id.is_some() || e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("{} {e}", tr("The choice of companion could not be saved:", "Le choix du compagnon n'a pas pu être gardé :")))
        }
        _ => Ok(()),
    }
}

pub fn choisir(id: Option<&str>) -> Result<(), String> {
    racine().map_or(Ok(()), |r| choisir_dans(&r, id))
}

/// Les compagnons importés, le rang de celui qui est choisi, et s'il a un atlas abîmé.
pub fn etat() -> (Vec<(String, Fiche)>, Option<usize>, bool) {
    let Some(r) = racine() else { return Default::default() };
    let liste = lister(&r);
    let rang = choisi(&r).and_then(|id| liste.iter().position(|c| c.0 == id));
    let abime = rang.is_some_and(|i| abime(&r.join(&liste[i].0), &liste[i].1));
    (liste, rang, abime)
}

fn atlas_lu(p: &Path) -> Option<Vec<u8>> {
    lire_borne(p, MAX_ATLAS).filter(|b| atlas_sain(b))
}

/// Un des atlas annoncés manque ou ne passe plus les contrôles.
fn abime(dossier: &Path, f: &Fiche) -> bool {
    f.costumes.values().any(|a| atlas_lu(&dossier.join(a)).is_none())
}

/// Un compagnon importé est à l'écran, à la place de celui d'origine.
pub fn actif() -> bool {
    images(&crate::commun::courant().chat, true).is_some()
}

/// Le choix fait dans la liste : 0 pour celui d'origine, sinon le rang + 1.
pub fn montrer(choix: usize) -> Result<(), String> {
    let liste = racine().map(|r| lister(&r)).unwrap_or_default();
    let resultat = choisir(choix.checked_sub(1).and_then(|i| liste.get(i)).map(|c| c.0.as_str()));
    crate::chat::recharger();
    resultat
}

/// L'atlas du compagnon choisi, pour ce costume. None : montrer celui d'origine.
fn images_dans(racine: &Path, costume: &str, tenue: bool) -> Option<Vec<u8>> {
    let id = choisi(racine)?;
    let f = installe(racine, &id)?;
    let nom = f.costumes.get(costume).filter(|_| tenue).or_else(|| f.costumes.get(DEFAUT))?;
    atlas_lu(&racine.join(&id).join(nom))
}

pub fn images(costume: &str, tenue: bool) -> Option<Vec<u8>> {
    images_dans(&racine()?, costume, tenue)
}

/// Met de côté (rien n'est effacé) le compagnon choisi et revient à celui d'origine.
fn retirer_dans(racine: &Path) -> Result<(), String> {
    if !choisi(racine).is_some_and(|id| crate::assistant::mettre_de_cote(&racine.join(id))) {
        return Err(tr("This companion could not be removed.", "Ce compagnon n'a pas pu être retiré.").into());
    }
    choisir_dans(racine, None)
}

pub fn retirer_choisi() -> Result<(), String> {
    let resultat = racine().map_or(Ok(()), |r| retirer_dans(&r));
    crate::chat::recharger();
    resultat
}

/// Un choix resté sur un dossier disparu est oublié : un import du même nom ne se choisit pas tout seul.
fn oublier_disparu(racine: &Path) -> Result<(), String> {
    let texte = lire_borne(&racine.join(CHOIX), 200).and_then(|o| String::from_utf8(o).ok()).unwrap_or_default();
    let id = texte.trim();
    if id.is_empty() || racine.join(id).is_dir() {
        return Ok(());
    }
    choisir_dans(racine, None)
}

/// Les atlas de « Mon animal » : (thème, fichier). L'animal de base d'abord, puis celui du thème affiché.
pub fn animaux() -> Vec<(&'static str, PathBuf)> {
    use crate::assistant::{animal_installe, BASE};
    let affiche = crate::commun::courant().chat.as_str();
    let mut cles: Vec<&'static str> = std::iter::once(BASE).chain(THEMES.iter().map(|t| t.0)).collect();
    cles.sort_by_key(|&c| (c != BASE, c != affiche));
    cles.into_iter().filter_map(|c| animal_installe(c).map(|p| (c, p))).collect()
}

/// Écrit dans `sortie` le .zip que `importer` sait lire. Le premier animal sert de « defaut » ; le nom du fichier
/// devient celui du compagnon. Tout est vérifié avant d'écrire.
pub fn exporter(animaux: &[(&str, PathBuf)], sortie: &Path) -> Result<(), String> {
    let mut atlas = Vec::new();
    for (cle, chemin) in animaux {
        let b = lire_borne(chemin, MAX_ATLAS).filter(|b| atlas_sain(b)).ok_or_else(|| format!("{} {}", tr("Damaged or oversized atlas:", "Atlas abîmé ou démesuré :"), chemin.display()))?;
        atlas.push((*cle, b));
    }
    let Some(premier) = atlas.first().map(|a| a.0) else { return Err(tr("No pet installed here.", "Pas d'animal installé ici.").into()) };
    let tige = sortie.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let nom: String = tige.chars().filter(|&c| !c.is_control() && c != '"' && c != '\\').take(40).collect();
    let nom = if nom.trim().is_empty() { tr("Pet", "Animal") } else { nom.trim() };
    let mut toml = format!(
        "format = 1\nid = \"partage.{}\"\nversion = \"1.0.0\"\nversion_min = \"{}\"\nnom = \"{nom}\"\nauteur = \"\"\nlicence = \"\"\n\n[costumes]\ndefaut = \"{premier}.atlas\"\n",
        theme_zip::identifiant(sortie, "compagnon"),
        crate::nouveaute::VERSION,
    );
    for (cle, _) in atlas.iter().filter(|a| a.0 != crate::assistant::BASE) {
        toml.push_str(&format!("{cle} = \"{cle}.atlas\"\n"));
    }
    let fichiers = std::iter::once((FICHE.to_string(), toml.into_bytes())).chain(atlas.into_iter().map(|(c, b)| (format!("{c}.atlas"), b)));
    theme_zip::zipper(fichiers.collect(), sortie)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const TOML: &str = "format = 1\nid = \"essai.renard\"\nversion = \"1.0.0\"\nnom = \"Fox\"\n[costumes]\ndefaut = \"r.atlas\"\n";

    /// Un dossier temporaire neuf, retiré à la fin de l'essai.
    struct Dossier(PathBuf);
    impl Drop for Dossier {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn dossier() -> Dossier {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let k = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let t = std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos();
        let d = std::env::temp_dir().join(format!("wp-comp-{}-{t}-{k}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Dossier(d)
    }

    /// 64 poses de `l` × `h`, chacune avec ses octets.
    fn atlas(l: u16, h: u16) -> Vec<u8> {
        let taille = usize::from(l) * usize::from(h) * 4;
        let mut b = b"CATA\x40\0\0\0".to_vec();
        for n in 0..64 {
            b.extend(((8 + 64 * 16 + n * taille) as u32).to_le_bytes());
            b.extend([l.to_le_bytes(), h.to_le_bytes()].concat());
            b.extend([1f32.to_le_bytes(), 1f32.to_le_bytes()].concat());
        }
        b.resize(b.len() + 64 * taille, 255);
        b
    }

    fn essai(entrees: &[(&str, &[u8])]) -> (Result<String, String>, Dossier) {
        let d = dossier();
        let zip = d.0.join("Renard.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&zip).unwrap());
        for (nom, octets) in entrees {
            z.start_file(*nom, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(octets).unwrap();
        }
        z.finish().unwrap();
        (importer(&zip, &d.0.join("compagnons")), d)
    }

    #[test]
    fn un_atlas_venu_d_ailleurs_est_borne() {
        let sain = atlas(2, 2);
        assert!(atlas_sain(&sain));
        let change = |de: usize, v: &[u8]| {
            let mut b = sain.clone();
            b[de..de + v.len()].copy_from_slice(v);
            b
        };
        assert!(!atlas_sain(&change(4, &[63])), "nombre de poses");
        assert!(!atlas_sain(&change(12, &[0, 0])), "pose vide");
        assert!(!atlas_sain(&change(12, &[0xff, 0xff])), "pose démesurée");
        assert!(!atlas_sain(&change(8, &[0xff; 4])), "hors du fichier");
        assert!(!atlas_sain(&change(16, &f32::NAN.to_le_bytes())), "ancre");
        assert!(!atlas_sain(&change(20, &1e9f32.to_le_bytes())), "ancre");
        assert!(!atlas_sain(&sain[..sain.len() - 1]), "tronqué");
        // 64 poses sur les mêmes octets réclameraient 64 fois la mémoire.
        let mut partage = atlas(100, 100);
        for n in 0..64 {
            partage[8 + n * 16..12 + n * 16].copy_from_slice(&1032u32.to_le_bytes());
        }
        partage.truncate(1032 + 100 * 100 * 4);
        assert!(!atlas_sain(&partage));
        assert!(!atlas_sain(&vec![0; MAX_ATLAS as usize + 1]));
    }

    #[test]
    fn un_compagnon_sain_est_importe_choisi_puis_retire() {
        let a = atlas(2, 2);
        let (r, d) = essai(&[(FICHE, TOML.as_bytes()), ("r.atlas", &a)]);
        assert_eq!(r.as_deref(), Ok("renard"));
        let racine = d.0.join("compagnons");
        assert!(images_dans(&racine, "bokeh", true).is_none(), "importé n'est pas choisi");
        choisir_dans(&racine, Some("renard")).unwrap();
        assert_eq!(images_dans(&racine, "bokeh", true), Some(a));
        // Atlas abîmé après coup, puis dossier mis de côté : retour au compagnon d'origine.
        std::fs::write(racine.join("renard/r.atlas"), b"CATA").unwrap();
        assert!(images_dans(&racine, "bokeh", true).is_none());
        assert!(abime(&racine.join("renard"), &installe(&racine, "renard").unwrap()));
        assert!(retirer_dans(&racine).is_ok());
        assert!(retirer_dans(&racine).is_err(), "plus rien à retirer");
        assert!(lister(&racine).is_empty() && racine.join("renard.ancien").is_dir());
        choisir_dans(&racine, Some("renard")).unwrap();
        assert!(choisi(&racine).is_none());
        // Ce choix resté sur un dossier disparu ne désigne pas l'import suivant du même nom.
        assert_eq!(importer(&d.0.join("Renard.zip"), &racine).as_deref(), Ok("renard"));
        assert!(choisi(&racine).is_none());
    }

    #[test]
    fn un_compagnon_piege_est_refuse() {
        let a = atlas(2, 2);
        let gros = vec![0u8; MAX_ATLAS as usize + 1];
        let pieges: [(&str, &[u8]); 5] = [("../evade.atlas", &a), ("outil.exe", b"MZ"), ("gros.atlas", &gros), ("abime.atlas", b"CATA"), ("a/b/c.atlas", &a)];
        for piege in pieges {
            let (r, d) = essai(&[(FICHE, TOML.as_bytes()), ("r.atlas", &a), piege]);
            assert!(r.is_err(), "{} accepté", piege.0);
            assert!(!d.0.join("compagnons").exists() && !d.0.join("evade.atlas").exists(), "{}", piege.0);
        }
        for toml in ["", "format = 2\n", &TOML.replace("r.atlas", "../r.atlas"), &TOML.replace("defaut", "bokeh"), &format!("{TOML}lune = \"r.atlas\"\n")] {
            let (r, d) = essai(&[(FICHE, toml.as_bytes()), ("r.atlas", &a)]);
            assert!(r.is_err() && !d.0.join("compagnons").exists(), "{toml}");
        }
        assert!(essai(&[("r.atlas", &a)]).0.is_err(), "sans compagnon.toml");
        assert!(essai(&[(FICHE, TOML.as_bytes())]).0.is_err(), "sans atlas");
    }

    #[test]
    fn un_animal_exporte_se_reimporte() {
        let d = dossier();
        let (base, bokeh) = (d.0.join("base.atlas"), d.0.join("bokeh.atlas"));
        std::fs::write(&base, atlas(2, 2)).unwrap();
        std::fs::write(&bokeh, atlas(3, 3)).unwrap();
        let zip = d.0.join("Mon chien.zip");
        exporter(&[("base", base.clone()), ("bokeh", bokeh)], &zip).unwrap();
        let racine = d.0.join("compagnons");
        let id = importer(&zip, &racine).unwrap();
        choisir_dans(&racine, Some(&id)).unwrap();
        assert_eq!(images_dans(&racine, "encre", true), Some(atlas(2, 2)));
        assert_eq!(images_dans(&racine, "bokeh", true), Some(atlas(3, 3)));
        assert_eq!(images_dans(&racine, "bokeh", false), Some(atlas(2, 2)));
        // Un atlas abîmé n'est pas exporté, et rien n'est écrit.
        std::fs::write(&base, "non").unwrap();
        let refus = d.0.join("refus.zip");
        assert!(exporter(&[("base", base)], &refus).is_err() && !refus.exists());
    }
}
