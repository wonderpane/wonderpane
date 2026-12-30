// Import d'un thème en .zip : seulement des images et un theme.toml, à la racine ou dans un seul dossier.
// Tout est vérifié en mémoire avant la première écriture, et un thème ne contient jamais de code.
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use windows::Win32::Graphics::Imaging::WICDecodeMetadataCacheOnDemand;

use crate::commun::{self, THEMES};
use crate::langue::tr;
use crate::themes;

const MAX_ZIP: u64 = 60 << 20;
const MAX_FICHIER: u64 = 15 << 20;
const MAX_TOTAL: u64 = 60 << 20;
const MAX_ENTREES: usize = 40;

fn image_saine(o: &[u8]) -> bool {
    // La signature d'abord : un fichier qui n'est pas une image n'est pas confié à un décodeur.
    let signature = o.starts_with(b"\x89PNG\r\n\x1a\n") || o.starts_with(&[0xff, 0xd8, 0xff]) || (o.starts_with(b"RIFF") && o.get(8..12) == Some(b"WEBP"));
    let Some(f) = commun::wic().filter(|_| signature) else { return false };
    let trame = || unsafe {
        let flux = f.CreateStream()?;
        flux.InitializeFromMemory(o)?;
        commun::trame(&f.CreateDecoderFromStream(&flux, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?)
    };
    trame().is_ok()
}

/// Le nombre d'entrées annoncé à la fin du zip, lu avant d'ouvrir l'archive : la bibliothèque réserve la mémoire
/// et lit tout le répertoire central d'après ce nombre. None : fin absente, multiple, ou zip64 (inutile sous 60 Mo).
pub fn entrees_annoncees(f: &mut (impl Read + Seek), taille: u64) -> std::io::Result<Option<usize>> {
    // La fin fait 22 octets, suivie d'un commentaire de 65 535 octets au plus.
    f.seek(SeekFrom::Start(taille.saturating_sub(66_000)))?;
    let mut o = Vec::new();
    f.take(66_000).read_to_end(&mut o)?;
    let mut fins = o.windows(4).enumerate().filter(|(_, s)| s == b"PK\x05\x06").map(|(i, _)| i);
    let (Some(i), None) = (fins.next(), fins.next()) else { return Ok(None) };
    let Some(fin) = o.get(i..i + 22) else { return Ok(None) };
    let (ici, en_tout) = (u16::from_le_bytes([fin[8], fin[9]]), u16::from_le_bytes([fin[10], fin[11]]));
    let zip64 = en_tout == u16::MAX || fin[12..16] == [0xff; 4] || fin[16..20] == [0xff; 4];
    Ok((ici == en_tout && !zip64).then_some(en_tout.into()))
}

/// Le nom du dossier d'un thème, tiré du nom du zip.
fn identifiant(zip: &Path) -> String {
    let tige = zip.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
    let n: String = tige.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).take(40).collect();
    let n = n.trim_matches('-');
    if themes::nom_sur(n) { n.into() } else { "theme".into() }
}

/// Importe `zip` dans un nouveau dossier de `racine` et renvoie son nom. Rien n'est remplacé.
/// COM doit être initialisé sur le fil appelant.
pub fn importer(zip: &Path, racine: &Path) -> Result<String, String> {
    let refus = |en: &str, fr: &str, quoi: &str| format!("{} {quoi}", tr(en, fr)).trim_end().to_string();
    let erreur = |e: &dyn std::fmt::Display| format!("{} {e}", tr("Unreadable file:", "Fichier illisible :"));
    let mut source = std::fs::File::open(zip).map_err(|e| erreur(&e))?;
    let taille = source.metadata().map_err(|e| erreur(&e))?.len();
    if taille > MAX_ZIP {
        return Err(refus("Archive too large (60 MB at most).", "Archive trop grosse (60 Mo au plus).", ""));
    }
    match entrees_annoncees(&mut source, taille).map_err(|e| erreur(&e))? {
        None => return Err(refus("This file is not a plain .zip archive.", "Ce fichier n'est pas une archive .zip ordinaire.", "")),
        Some(n) if n > MAX_ENTREES => return Err(refus("Too many files.", "Trop de fichiers.", "")),
        _ => {}
    }
    // Position fixe : sinon tout le fichier peut être fouillé à la recherche du répertoire central.
    let config = zip::read::Config { archive_offset: zip::read::ArchiveOffset::Known(0) };
    let mut archive = zip::ZipArchive::with_config(config, source).map_err(|e| erreur(&e))?;

    let mut fichiers: Vec<(String, Vec<u8>)> = Vec::new();
    let mut dossier_commun: Option<String> = None;
    let mut total = 0;
    for i in 0..archive.len() {
        let e = archive.by_index(i).map_err(|e| erreur(&e))?;
        let chemin = e.name().map_err(|e| erreur(&e))?.to_string();
        if e.is_symlink() {
            return Err(refus("Links are not allowed:", "Les liens sont refusés :", &chemin));
        }
        let parties: Vec<&str> = chemin.strip_suffix('/').unwrap_or(&chemin).split('/').collect();
        if !parties.iter().all(|p| themes::nom_sur(p)) {
            return Err(refus("Unsafe path:", "Chemin refusé :", &chemin));
        }
        if e.is_dir() {
            continue;
        }
        let (dossier, nom) = match parties[..] {
            [nom] => ("", nom),
            [dossier, nom] => (dossier, nom),
            _ => return Err(refus("Folders inside folders:", "Dossiers imbriqués :", &chemin)),
        };
        if dossier_commun.get_or_insert_with(|| dossier.into()) != dossier {
            return Err(refus("All files must be in the same folder:", "Tous les fichiers doivent être dans le même dossier :", &chemin));
        }
        let nom = if nom.eq_ignore_ascii_case("theme.toml") { "theme.toml".to_string() } else { nom.to_string() };
        if nom != "theme.toml" && !themes::est_image(&nom) {
            return Err(refus("Only images and theme.toml are allowed:", "Seules les images et theme.toml sont admis :", &chemin));
        }
        if fichiers.iter().any(|(n, _)| n.to_lowercase() == nom.to_lowercase()) {
            return Err(refus("Duplicate file:", "Fichier en double :", &chemin));
        }
        // La taille annoncée dans le zip peut mentir : on compte ce qui sort vraiment.
        let limite = if nom == "theme.toml" { themes::MAX_TOML } else { MAX_FICHIER }.min(MAX_TOTAL - total);
        let mut octets = Vec::new();
        e.take(limite + 1).read_to_end(&mut octets).map_err(|e| erreur(&e))?;
        total += octets.len() as u64;
        if octets.len() as u64 > limite {
            return Err(refus("File too large:", "Fichier trop gros :", &chemin));
        }
        if nom != "theme.toml" && !image_saine(&octets) {
            return Err(refus("Not a usable image:", "Image refusée :", &chemin));
        }
        fichiers.push((nom, octets));
    }

    let manque = || refus("theme.toml is missing.", "theme.toml est absent.", "");
    let toml = fichiers.iter().position(|(n, _)| n == "theme.toml").ok_or_else(manque)?;
    let texte = std::str::from_utf8(&fichiers[toml].1).map_err(|e| erreur(&e))?;
    let theme = themes::lire(texte, "import", racine, None).map_err(|e| format!("theme.toml : {e}"))?;
    if fichiers.len() < 2 {
        return Err(refus("No image in the archive.", "Aucune image dans l'archive.", ""));
    }
    if let Some(f) = theme.images_annoncees().find(|f| !fichiers.iter().any(|(n, _)| &n == f)) {
        return Err(refus("Missing image:", "Image absente :", f));
    }

    std::fs::create_dir_all(racine).map_err(|e| erreur(&e))?;
    let base = identifiant(zip);
    let id = (1..100)
        .map(|k| if k == 1 { base.clone() } else { format!("{base}-{k}") })
        .find(|id| !THEMES.iter().any(|t| t.0 == id) && std::fs::create_dir(racine.join(id)).is_ok())
        .ok_or_else(|| refus("Cannot create the theme folder.", "Impossible de créer le dossier du thème.", ""))?;
    // theme.toml en dernier : un import interrompu laisse un dossier ignoré.
    fichiers.sort_by_key(|(n, _)| n == "theme.toml");
    for (nom, octets) in &fichiers {
        std::fs::write(racine.join(&id).join(nom), octets).map_err(|e| erreur(&e))?;
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::path::PathBuf;
    use zip::write::SimpleFileOptions;

    /// PNG 1×1.
    const PNG: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120,
        156, 99, 248, 207, 192, 240, 31, 0, 5, 0, 1, 255, 137, 153, 61, 29, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    const TOML: &[u8] = b"format = 1\nid = \"essai.lagon\"\nnom = \"Essai\"\n[images]\nciel = \"ciel.png\"\n";

    /// Un dossier temporaire neuf, retiré à la fin de l'essai.
    struct Dossier(PathBuf);
    impl std::ops::Deref for Dossier {
        type Target = Path;
        fn deref(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for Dossier {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn dossier() -> Dossier {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let k = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        // L'heure aussi : Windows redonne vite le même numéro de processus.
        let t = std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos();
        let d = std::env::temp_dir().join(format!("wp-zip-{}-{t}-{k}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Dossier(d)
    }

    fn essai(entrees: &[(&str, &[u8])], lien: Option<&str>) -> (Result<String, String>, Dossier) {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let d = dossier();
        let zip = d.join("Mon thème.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&zip).unwrap());
        for (nom, octets) in entrees {
            z.start_file(*nom, SimpleFileOptions::default()).unwrap();
            z.write_all(octets).unwrap();
        }
        if let Some(nom) = lien {
            z.add_symlink(nom, "C:/Windows/win.ini", SimpleFileOptions::default()).unwrap();
        }
        z.finish().unwrap();
        (importer(&zip, &d.join("themes")), d)
    }

    #[test]
    fn un_theme_sain_est_importe() {
        for prefixe in ["", "dossier/"] {
            let (t, i) = (format!("{prefixe}theme.toml"), format!("{prefixe}ciel.png"));
            let (r, d) = essai(&[(&t, TOML), (&i, PNG)], None);
            assert_eq!(r.as_deref(), Ok("mon-th-me"));
            assert!(d.join("themes/mon-th-me/theme.toml").is_file() && d.join("themes/mon-th-me/ciel.png").is_file());
        }
    }

    /// Un import ne choisit jamais ce que le compagnon ouvre (agent.rs).
    #[test]
    fn une_commande_importee_est_refusee() {
        let choix: &[u8] = b"choix=3\noutil=3\ncommande=C:\\Windows\\System32\\calc.exe\n";
        for nom in ["agent.ini", "../agent.ini", "../../agent.ini", "agent.toml", "outil.lnk"] {
            let (r, d) = essai(&[("theme.toml", TOML), ("ciel.png", PNG), (nom, choix)], None);
            assert!(r.is_err(), "{nom} accepté");
            assert!(!d.join("themes").exists() && !d.join("agent.ini").exists(), "{nom} écrit");
        }
        // Glissée dans theme.toml, elle est refusée ou ignorée : seuls le thème et son image sont écrits.
        let toml = [TOML, b"[agent]\nchoix = 3\ncommande = 'C:\\Windows\\System32\\calc.exe'\n"].concat();
        let (_, d) = essai(&[("theme.toml", &toml), ("ciel.png", PNG)], None);
        let mut ecrits: Vec<_> = std::fs::read_dir(d.join("themes")).into_iter().flatten().flatten().flat_map(|t| std::fs::read_dir(t.path()).unwrap().flatten()).map(|f| f.file_name()).collect();
        ecrits.sort();
        assert!(ecrits.is_empty() || ecrits == ["ciel.png", "theme.toml"], "{ecrits:?}");
        assert!(!d.join("agent.ini").exists());
    }

    #[test]
    fn un_zip_piege_est_refuse() {
        let gros = vec![0u8; MAX_FICHIER as usize + 10];
        let pieges: [(&str, &[u8]); 9] = [
            ("../evade.png", PNG),
            ("..\\evade.png", PNG),
            ("/racine.png", PNG),
            ("C:/evade.png", PNG),
            ("outil.exe", b"MZ"),
            ("faux.png", b"MZ ceci n'est pas une image"),
            ("a/b/c.png", PNG),
            ("CON.png", PNG),
            ("enorme.png", &gros),
        ];
        for piege in pieges {
            let (r, d) = essai(&[("theme.toml", TOML), ("ciel.png", PNG), piege], None);
            assert!(r.is_err(), "{} accepté", piege.0);
            // Rien n'a été écrit, ni dans le dossier des thèmes ni à côté.
            assert!(!d.join("themes").exists() && !d.join("evade.png").exists(), "{}", piege.0);
        }
        assert!(essai(&[("theme.toml", TOML), ("ciel.png", PNG)], Some("lien.png")).0.is_err(), "lien accepté");
        assert!(essai(&[("ciel.png", PNG)], None).0.is_err(), "sans theme.toml");
        assert!(essai(&[("theme.toml", TOML)], None).0.is_err(), "sans image");
    }

    fn crc(o: &[u8]) -> u32 {
        !o.iter().fold(!0u32, |c, &b| (0..8).fold(c ^ u32::from(b), |c, _| (c >> 1) ^ (0xedb8_8320 & (c & 1).wrapping_neg())))
    }

    /// Le PNG 1×1, qui annonce une autre taille (somme de contrôle juste).
    fn png_annonce(l: u32, h: u32) -> Vec<u8> {
        let mut o = PNG.to_vec();
        o[16..20].copy_from_slice(&l.to_be_bytes());
        o[20..24].copy_from_slice(&h.to_be_bytes());
        let c = crc(&o[12..29]);
        o[29..33].copy_from_slice(&c.to_be_bytes());
        o
    }

    #[test]
    fn une_image_enorme_une_fois_decodee_est_refusee() {
        // 36 millions de pixels passent, 64 non, alors que le fichier fait 70 octets.
        for (l, h, ok) in [(1, 1, true), (6000, 6000, true), (8000, 8000, false), (8193, 1, false), (0x7fff_ffff, 0x7fff_ffff, false)] {
            let (r, _) = essai(&[("theme.toml", TOML), ("ciel.png", &png_annonce(l, h))], None);
            assert_eq!(r.is_ok(), ok, "{l} × {h} : {r:?}");
        }
    }

    #[test]
    fn une_bombe_est_arretee_a_la_taille_reelle() {
        // Des images valables gonflées de zéros : chacune passe, mais pas leur somme.
        let gonflee = [PNG, &vec![0u8; 14 << 20]].concat();
        let noms = ["ciel.png", "a.png", "b.png", "c.png", "d.png"];
        let entrees = |n: usize| [("theme.toml", TOML)].into_iter().chain(noms[..n].iter().map(|&n| (n, &gonflee[..]))).collect::<Vec<_>>();
        assert!(essai(&entrees(4), None).0.is_ok());
        let (r, d) = essai(&entrees(5), None);
        assert!(r.is_err() && !d.join("themes").exists());
        // Une taille annoncée fausse ne change rien.
        let d = dossier();
        let zip = d.join("menteur.zip");
        let bombe = [PNG, &vec![0u8; 100 << 20]].concat();
        let mut o = fabriquer(&[("theme.toml", TOML), ("ciel.png", &bombe)]);
        assert!(o.len() < 1 << 20);
        let central = o.windows(4).rposition(|s| s == b"PK\x01\x02").unwrap();
        o[central + 24..central + 28].copy_from_slice(&(PNG.len() as u32).to_le_bytes());
        std::fs::write(&zip, &o).unwrap();
        assert!(importer(&zip, &d.join("themes")).is_err() && !d.join("themes").exists());
    }

    fn fabriquer(entrees: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (nom, octets) in entrees {
            z.start_file(*nom, SimpleFileOptions::default()).unwrap();
            z.write_all(octets).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    #[test]
    fn un_repertoire_central_piege_est_refuse_avant_d_etre_lu() {
        let sain = fabriquer(&[("theme.toml", TOML), ("ciel.png", PNG)]);
        let annonce = |o: &[u8]| entrees_annoncees(&mut std::io::Cursor::new(o), o.len() as u64).unwrap();
        let fin = sain.len() - 22;
        let change = |de: usize, v: &[u8]| {
            let mut o = sain.clone();
            o[fin + de..fin + de + v.len()].copy_from_slice(v);
            o
        };
        assert_eq!(annonce(&sain), Some(2));
        // Un commentaire est permis (GitHub en met un), pas une seconde fin cachée dedans.
        assert_eq!(annonce(&[&change(20, &[3, 0])[..], b"abc"].concat()), Some(2));
        assert_eq!(annonce(&[&change(20, &[22, 0])[..], &sain[fin..]].concat()), None);
        assert_eq!(annonce(&change(8, &[0xff; 4])), None, "zip64 : nombre");
        assert_eq!(annonce(&change(12, &[0xff; 4])), None, "zip64 : taille");
        assert_eq!(annonce(&change(16, &[0xff; 4])), None, "zip64 : position");
        assert_eq!(annonce(b"PK\x05\x06"), None);
        assert_eq!(annonce(b""), None);

        let d = dossier();
        let refuse = |nom: &str, o: &[u8]| {
            let zip = d.join(nom);
            std::fs::write(&zip, o).unwrap();
            assert!(importer(&zip, &d.join("themes")).is_err() && !d.join("themes").exists(), "{nom}");
        };
        // Un million d'entrées vides de 46 octets, et le même répertoire annoncé court.
        let entree = [&b"PK\x01\x02"[..], &[0; 42]].concat();
        let mut gros = entree.repeat(1_000_000);
        let mut f = sain[fin..].to_vec();
        f[8..12].copy_from_slice(&[0xff; 4]);
        f[12..16].copy_from_slice(&46_000_000u32.to_le_bytes());
        f[16..20].fill(0);
        gros.extend(&f);
        refuse("million.zip", &gros);
        let n = gros.len();
        gros[n - 14..n - 10].copy_from_slice(&[40, 0, 40, 0]);
        refuse("court.zip", &gros);
        let trop: Vec<String> = (0..MAX_ENTREES).map(|i| format!("{i}.png")).collect();
        let trop: Vec<(&str, &[u8])> = [("theme.toml", TOML)].into_iter().chain(trop.iter().map(|n| (n.as_str(), PNG))).collect();
        refuse("41.zip", &fabriquer(&trop));
        // Trop gros : refusé sur la taille du fichier, sans le lire.
        let zip = d.join("gros.zip");
        std::fs::File::create(&zip).unwrap().set_len(MAX_ZIP + 1).unwrap();
        assert!(importer(&zip, &d.join("themes")).is_err());
    }
}
