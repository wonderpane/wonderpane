// Créer un thème sans écrire de theme.toml : identifiants, couleurs tirées d'une image, puis un dossier préparé à
// part, relu comme n'importe quel thème et seulement alors renommé. La vue est dans fenetre_createur.rs.
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::commun::THEMES;
use crate::config::{self, AUCUNE, HORLOGE, PERFS};
use crate::langue::tr;
use crate::theme_zip::{self, MAX_FICHIER};
use crate::themes::{self, CLES, COULEURS};

/// Longueur maximale du nom et de l'auteur saisis (celle que `themes::lire` garde).
pub const MAX_SAISIE: usize = 60;
/// Contraste minimal d'un texte sur la carte (WCAG AA).
const CONTRASTE: f32 = 4.5;

pub struct Demande<'a> {
    pub nom: &'a str,
    pub auteur: &'a str,
    /// Page et image choisie, dans l'ordre des choix.
    pub images: &'a [(u8, PathBuf)],
    pub couleurs: [u32; 5],
    /// L'image choisie pour Performances a déjà ses cadrans, aux bonnes places (photo.rs).
    pub cadrans: bool,
}

/// Les pages de cette édition qui ont un décor.
pub fn pages() -> impl Iterator<Item = u8> {
    (AUCUNE + 1..=HORLOGE).filter(|&p| config::existe(p))
}

/// L'image d'une page : la sienne, sinon la première choisie. Celle qui porte des `cadrans`, faite pour eux, n'habille
/// une autre page qu'en dernier recours.
pub fn de_page<T>(images: &[(u8, T)], cadrans: bool, page: u8) -> Option<&(u8, T)> {
    let commune = || images.iter().find(|i| !(cadrans && i.0 == PERFS)).or_else(|| images.first());
    images.iter().find(|i| i.0 == page).or_else(commune)
}

/// La première version qui sait lire un thème aux cadrans dessinés.
const VERSION_CADRANS: &str = "0.9.0";

// ---------------------------------------------------------------- identifiants

/// Minuscules sans accent, chiffres et tirets ; vide s'il n'en reste rien.
fn mot(s: &str) -> String {
    let mut m = String::new();
    for c in s.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => "a",
            'ç' => "c",
            'è' | 'é' | 'ê' | 'ë' => "e",
            'ì' | 'í' | 'î' | 'ï' => "i",
            'ñ' => "n",
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => "o",
            'ù' | 'ú' | 'û' | 'ü' => "u",
            'ý' | 'ÿ' => "y",
            'œ' => "oe",
            'æ' => "ae",
            'ß' => "ss",
            c if c.is_ascii_alphanumeric() => {
                m.push(c);
                continue;
            }
            _ => "-",
        };
        if c != "-" || !(m.is_empty() || m.ends_with('-')) {
            m.push_str(c);
        }
        if m.len() >= 24 {
            break;
        }
    }
    m.truncate(24);
    m.trim_end_matches('-').into()
}

/// Le nom du dossier et l'`id` (`auteur.nom`) d'un nouveau thème, avec le même numéro s'il en faut un.
fn identifiants(nom: &str, auteur: &str, pris: &dyn Fn(&str, &str) -> bool) -> Option<(String, String)> {
    let ou = |m: String, defaut: &str| if m.is_empty() { defaut.to_string() } else { m };
    let (mut n, a) = (ou(mot(nom), "theme"), ou(mot(auteur), "moi"));
    // « con » ou « com1 » : Windows ne veut pas de ce dossier.
    if !themes::nom_sur(&n) {
        n = format!("theme-{n}");
    }
    (1..1000)
        .map(|k| if k == 1 { String::new() } else { format!("-{k}") })
        .map(|k| (format!("{n}{k}"), format!("{a}.{}{k}", mot(&n))))
        .find(|(d, i)| !pris(d, i))
}

// ---------------------------------------------------------------- theme.toml

/// Une chaîne TOML entre guillemets.
fn chaine(s: &str) -> String {
    let mut t = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => t.extend(['\\', c]),
            c if c.is_control() => t.push_str(&format!("\\u{:04X}", u32::from(c))),
            c => t.push(c),
        }
    }
    t.push('"');
    t
}

fn fiche(identite: &str, nom: &str, auteur: &str, couleurs: [u32; 5], images: &[(u8, String)], cadrans_dessines: bool) -> String {
    let mut t = format!("format = 1\nid = {}\nnom = {}\nauteur = {}\n", chaine(identite), chaine(nom), chaine(auteur));
    if cadrans_dessines {
        t.push_str(&format!("version_min = {}\ncadrans_dessines = true\n", chaine(VERSION_CADRANS)));
    }
    t.push_str("\n[couleurs]\n");
    for (cle, c) in ["titre", "texte", "texte_doux", "bordure", "carte"].into_iter().zip(couleurs) {
        t.push_str(&format!("{cle} = \"#{c:06x}\"\n"));
    }
    t.push_str("\n[images]\n");
    for (page, fichier) in images {
        t.push_str(&format!("{} = {}\n", CLES[usize::from(*page)], chaine(fichier)));
    }
    t
}

// ---------------------------------------------------------------- couleurs

fn luminance(c: u32) -> f32 {
    let lin = |v: u32| {
        let v = (v & 255) as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(c >> 16) + 0.7152 * lin(c >> 8) + 0.0722 * lin(c)
}

/// Rapport de contraste de deux couleurs `0xrrggbb`, de 1 à 21.
pub fn contraste(a: u32, b: u32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Vrai si les trois couleurs de texte se lisent sur la carte.
pub fn lisibles(c: [u32; 5]) -> bool {
    c[..3].iter().all(|&t| contraste(t, c[4]) >= CONTRASTE)
}

/// Teinte en tours, saturation et clarté de 0 à 1.
fn tsl(t: f32, s: f32, l: f32) -> u32 {
    let a = s * l.min(1.0 - l);
    let v = |n: f32| {
        let k = (n + t * 12.0).rem_euclid(12.0);
        ((l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0).round() as u32
    };
    v(0.0) << 16 | v(8.0) << 8 | v(4.0)
}

/// Couleurs proposées d'après une image réduite (pixels BGRA) : une carte sombre et des textes clairs de sa teinte
/// dominante. La carte reste sombre : les pages ont aussi des fonds sombres fixes, où le texte doit se lire.
pub fn proposer(pixels: &[u8]) -> [u32; 5] {
    let (mut x, mut y, mut n) = (0.0f32, 0.0f32, 0u32);
    for p in pixels.chunks_exact(4) {
        let [b, g, r] = [p[0], p[1], p[2]].map(|v| f32::from(v) / 255.0);
        // Un vecteur dont la longueur est la vivacité du pixel : les gris ne comptent pas.
        x += r - (g + b) * 0.5;
        y += (g - b) * 0.866;
        n += 1;
    }
    if n == 0 {
        return COULEURS;
    }
    let t = y.atan2(x) / std::f32::consts::TAU;
    let s = (x.hypot(y) / n as f32 * 4.0).min(0.7);
    let carte = tsl(t, s * 0.6, 0.07);
    // Éclaircie jusqu'à se lire : un bleu franc est bien plus sombre qu'un jaune de même clarté.
    let texte = |s: f32, mut l: f32| {
        while l < 1.0 && contraste(tsl(t, s, l), carte) < CONTRASTE {
            l += 0.02;
        }
        tsl(t, s, l.min(1.0))
    };
    [texte(s, 0.76), texte(s * 0.3, 0.92), texte(s * 0.3, 0.74), tsl(t, s * 0.8, 0.55), carte]
}

// ---------------------------------------------------------------- contrôle et création

/// Les octets d'une image acceptée par les mêmes limites que l'import, et son extension.
pub fn lire_image(p: &Path) -> Result<(Vec<u8>, String), String> {
    let nom = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let refus = |pourquoi: &str| format!("{nom}{} {pourquoi}", tr(":", " :"));
    if !themes::est_image(nom) {
        return Err(refus(tr("only .jpeg, .jpg, .png and .webp pictures are accepted.", "seules les images .jpeg, .jpg, .png et .webp sont admises.")));
    }
    let mut octets = Vec::new();
    std::fs::File::open(p)
        .and_then(|f| f.take(MAX_FICHIER + 1).read_to_end(&mut octets))
        .map_err(|e| refus(&format!("{} {e}", tr("unreadable file.", "fichier illisible."))))?;
    if octets.len() as u64 > MAX_FICHIER {
        return Err(refus(tr("the file is over 15 MB.", "le fichier dépasse 15 Mo.")));
    }
    if !theme_zip::image_saine(&octets) {
        return Err(refus(tr("not a usable picture (8192 pixels a side and 40 million pixels at most).", "image inutilisable (8192 pixels de côté et 40 millions de pixels au plus).")));
    }
    let octets = theme_zip::sans_metadonnees(&octets).ok_or_else(|| refus(theme_zip::structure_inattendue()))?;
    Ok((octets, p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()))
}

/// Quelques essais espacés : un antivirus tient parfois un instant les fichiers qu'on vient d'écrire.
fn insister(mut f: impl FnMut() -> std::io::Result<()>) -> std::io::Result<()> {
    for _ in 0..4 {
        if f().is_ok() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
    f()
}

/// Crée le thème dans un nouveau dossier de `racine` et renvoie son nom ; en cas d'échec, rien ne reste.
/// `existants` : dossier et `id` des thèmes déjà là. COM doit être initialisé sur le fil appelant.
pub fn creer(d: &Demande, racine: &Path, existants: &[(String, String)]) -> Result<String, String> {
    let borne = |s: &str| s.trim().chars().take(MAX_SAISIE).collect::<String>().trim_end().to_string();
    let (nom, auteur) = (borne(d.nom), borne(d.auteur));
    if nom.is_empty() {
        return Err(tr("Give your theme a name.", "Donnez un nom à votre thème.").into());
    }
    if d.images.is_empty() {
        return Err(tr("Choose at least one picture.", "Choisissez au moins une image.").into());
    }

    // Tout est lu et vérifié avant la première écriture.
    let mut fichiers = Vec::new();
    for (page, chemin) in d.images {
        let (octets, ext) = lire_image(chemin)?;
        fichiers.push((*page, format!("{}.{ext}", CLES[usize::from(*page)]), octets));
    }
    let noms: Vec<(u8, String)> = fichiers.iter().map(|f| (f.0, f.1.clone())).collect();
    let images: Vec<(u8, String)> = pages().filter_map(|p| Some((p, de_page(&noms, d.cadrans, p)?.1.clone()))).collect();
    // Sauf ceux que porte sa propre image, les cadrans de Performances sont dessinés par le programme.
    let dessines = !(d.cadrans && d.images.iter().any(|i| i.0 == PERFS));
    if fichiers.iter().map(|f| f.2.len() as u64).sum::<u64>() > theme_zip::MAX_TOTAL {
        return Err(tr("These pictures weigh more than 60 MB together.", "Ces images pèsent plus de 60 Mo en tout.").into());
    }

    let pris = |dossier: &str, identite: &str| {
        THEMES.iter().any(|t| t.0 == dossier) || racine.join(dossier).exists() || existants.iter().any(|(d, i)| d.eq_ignore_ascii_case(dossier) || i == identite)
    };
    let (id, identite) = identifiants(&nom, &auteur, &pris).ok_or_else(|| tr("Too many themes with this name.", "Trop de thèmes portent ce nom.").to_string())?;
    let texte = fiche(&identite, &nom, &auteur, d.couleurs, &images, dessines);

    let ecriture = |e: std::io::Error| format!("{}\n{}\n{e}", tr("The themes folder cannot be written to:", "Impossible d'écrire dans le dossier des thèmes :"), racine.display());
    std::fs::create_dir_all(racine).map_err(ecriture)?;
    // À côté du dossier des thèmes, pour qu'un essai interrompu n'y apparaisse jamais.
    let t = std::time::UNIX_EPOCH.elapsed().map_or(0, |t| t.as_nanos());
    let provisoire = racine.with_file_name(format!("theme-en-cours-{}-{t}", std::process::id()));
    std::fs::create_dir(&provisoire).map_err(ecriture)?;
    let resultat = (|| {
        for (_, nom, octets) in &fichiers {
            std::fs::write(provisoire.join(nom), octets).map_err(ecriture)?;
        }
        std::fs::write(provisoire.join("theme.toml"), &texte).map_err(ecriture)?;
        let relu = std::fs::read_to_string(provisoire.join("theme.toml")).map_err(ecriture)?;
        let theme = themes::lire(&relu, &id, &provisoire, None).map_err(|e| format!("theme.toml : {e}"))?;
        if let Some(f) = theme.images_annoncees().find(|f| !provisoire.join(f).is_file()) {
            return Err(format!("{} {f}", tr("Missing image:", "Image absente :")));
        }
        insister(|| std::fs::rename(&provisoire, racine.join(&id))).map_err(ecriture)
    })();
    if let Err(e) = resultat {
        // Créé à l'instant par `create_dir` : rien qui existait avant.
        let _ = insister(|| std::fs::remove_dir_all(&provisoire));
        return Err(e);
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme_zip::PNG_ESSAI as PNG;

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
        let d = std::env::temp_dir().join(format!("wp-creer-{}-{t}-{k}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        Dossier(d)
    }

    fn entrees(d: &Path) -> Vec<String> {
        let mut n: Vec<String> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        n.sort();
        n
    }

    #[test]
    fn identifiants_valables_et_uniques() {
        let libre = |_: &str, _: &str| false;
        let long = "é".repeat(500);
        for (nom, auteur, dossier, identite) in [
            ("Été à l'Œil !", "Zoé Ñ.", "ete-a-l-oeil", "zoe-n.ete-a-l-oeil"),
            ("CON", "", "theme-con", "moi.theme-con"),
            ("com1", "nul", "theme-com1", "nul.theme-com1"),
            ("", "", "theme", "moi.theme"),
            ("💥 ../..", "\n", "theme", "moi.theme"),
            (&long, &long, &"e".repeat(24), &format!("{0}.{0}", "e".repeat(24))),
        ] {
            let (d, i) = identifiants(nom, auteur, &libre).unwrap();
            assert_eq!((d.as_str(), i.as_str()), (dossier, identite), "{nom}");
            assert!(themes::nom_sur(&d) && themes::identite_valable(&i), "{nom}");
        }
        let pris = |d: &str, _: &str| d == "a" || d == "a-2";
        assert_eq!(identifiants("A", "b", &pris), Some(("a-3".into(), "b.a-3".into())));
        assert_eq!(identifiants("A", "b", &|_, _| true), None);
    }

    #[test]
    fn caracteres_speciaux_ecrits_puis_relus() {
        let nom = "Le \"lagon\" \\ C:\\x\n[images]\r\tfin\u{7f}";
        let t = fiche("moi.a", nom, "'''\"\"\"", [1, 2, 3, 4, 0xffffff], &[(crate::config::CIEL, "ciel.png".into())], true);
        let lu = themes::lire(&t, "a", Path::new("x"), None).unwrap();
        assert_eq!((lu.nom(), lu.auteur.as_str()), (nom, "'''\"\"\""));
        assert_eq!(lu.couleurs, [1, 2, 3, 4, 0xffffff]);
        assert!(lu.cadrans_dessines && lu.neutre && t.contains("\nversion_min = \"0."), "{t}");
        assert_eq!(lu.images_annoncees().collect::<Vec<_>>(), ["ciel.png"]);
    }

    #[test]
    fn les_couleurs_proposees_se_lisent() {
        assert_eq!(contraste(0, 0xffffff).round(), 21.0);
        assert!(contraste(0x777777, 0x777777) < 1.01 && !lisibles([0x101010, 0xffffff, 0xffffff, 0, 0]) && lisibles(COULEURS));
        for r in [0u8, 128, 255] {
            for g in [0u8, 128, 255] {
                for b in [0u8, 128, 255] {
                    let c = proposer(&[b, g, r, 255].repeat(16));
                    assert!(lisibles(c), "{r} {g} {b} : {c:x?}");
                }
            }
        }
        assert_eq!(proposer(&[]), COULEURS);
    }

    #[test]
    fn creation_puis_export_puis_import() {
        let d = dossier();
        let source = d.0.join("photo de Zoé.PNG");
        std::fs::write(&source, PNG).unwrap();
        let racine = d.0.join("themes");
        let images = [(PERFS, source.clone()), (crate::config::CIEL, source.clone())];
        let demande = Demande { nom: "Mon \"lagon\"", auteur: "Zoé", images: &images, couleurs: COULEURS, cadrans: true };
        let id = creer(&demande, &racine, &[]).unwrap();
        assert_eq!(id, "mon-lagon");
        assert_eq!(entrees(&racine.join(&id)), ["ciel.png", "perfs.png", "theme.toml"]);
        assert!(source.is_file(), "l'original reste");
        assert_eq!(creer(&demande, &racine, &[]).unwrap(), "mon-lagon-2");

        let lire = |id: &str, racine: &Path| {
            let dossier = racine.join(id);
            themes::lire(&std::fs::read_to_string(dossier.join("theme.toml")).unwrap(), id, &dossier, None).unwrap()
        };
        let t = lire(&id, &racine);
        assert_eq!(t.image("musique"), Some(t.dossier.join("ciel.png")));
        assert_eq!(t.image("perfs"), Some(t.dossier.join("perfs.png")));
        let zip = d.0.join("partage.zip");
        theme_zip::exporter(&t, &zip).unwrap();
        let octets = std::fs::read(&zip).unwrap();
        assert!(!octets.windows(5).any(|s| s == b"photo"), "le nom d'origine ne part pas");
        let importes = d.0.join("importes");
        let n = theme_zip::importer(&zip, &importes).unwrap();
        assert_eq!(lire(&n, &importes).nom(), "Mon \"lagon\"");

        // Son image porte ses cadrans : elle s'affiche seule. Sinon le programme les dessine, aussi sur la première image.
        assert!(!t.cadrans_dessines);
        let sans = lire(&creer(&Demande { cadrans: false, ..demande }, &racine, &[]).unwrap(), &racine);
        assert!(sans.cadrans_dessines && sans.image("musique") == Some(sans.dossier.join("perfs.png")));
        let seule = [(crate::config::CIEL, source.clone())];
        let t = lire(&creer(&Demande { images: &seule, cadrans: false, ..demande }, &racine, &[]).unwrap(), &racine);
        assert!(t.cadrans_dessines && t.image("perfs") == Some(t.dossier.join("ciel.png")));
    }

    #[test]
    fn chaque_page_a_son_image_ou_la_premiere() {
        use crate::config::{CIEL, MUSIQUE};
        let images = [(PERFS, 'p'), (CIEL, 'c')];
        let de = |cadrans, page| de_page(&images, cadrans, page).unwrap().1;
        assert_eq!([de(false, PERFS), de(false, CIEL), de(false, MUSIQUE)], ['p', 'c', 'p']);
        assert_eq!([de(true, PERFS), de(true, CIEL), de(true, MUSIQUE)], ['p', 'c', 'c']);
        assert_eq!(de_page(&images[..1], true, CIEL).unwrap().1, 'p');
        assert!(de_page::<char>(&[], false, CIEL).is_none());
    }

    #[test]
    fn un_echec_ne_laisse_rien() {
        let d = dossier();
        let (bonne, fausse) = (d.0.join("a.png"), d.0.join("b.png"));
        std::fs::write(&bonne, PNG).unwrap();
        std::fs::write(&fausse, b"MZ pas une image").unwrap();
        let racine = d.0.join("themes");
        let images = [(crate::config::CIEL, bonne.clone()), (crate::config::MUSIQUE, fausse)];
        let demande = Demande { nom: "a", auteur: "", images: &images, couleurs: COULEURS, cadrans: false };
        assert!(creer(&demande, &racine, &[]).is_err());
        assert!(creer(&Demande { images: &[], ..demande }, &racine, &[]).is_err());
        assert!(creer(&Demande { nom: "  ", images: &images[..1], ..demande }, &racine, &[]).is_err());
        assert_eq!(entrees(&d.0), ["a.png", "b.png"]);
        // Le dossier des thèmes est un fichier : impossible d'y écrire.
        assert!(creer(&Demande { images: &images[..1], ..demande }, &bonne, &[]).is_err());
        assert_eq!(entrees(&d.0), ["a.png", "b.png"]);
    }
}
