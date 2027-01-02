// Import et export d'un thème en .zip : seulement des images et un theme.toml, à la racine ou dans un seul dossier.
// Tout est vérifié en mémoire avant la première écriture, et un thème ne contient jamais de code.
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use windows::Win32::Graphics::Imaging::WICDecodeMetadataCacheOnDemand;

use crate::commun::{self, THEMES};
use crate::langue::tr;
use crate::themes;

const MAX_ZIP: u64 = 60 << 20;
pub const MAX_FICHIER: u64 = 15 << 20;
pub const MAX_TOTAL: u64 = 60 << 20;
const MAX_ENTREES: usize = 40;

pub fn image_saine(o: &[u8]) -> bool {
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

/// Le nom d'un dossier, tiré du nom du zip ; `defaut` s'il n'en reste rien de sûr.
pub fn identifiant(zip: &Path, defaut: &str) -> String {
    let tige = zip.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
    let n: String = tige.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).take(40).collect();
    let n = n.trim_matches('-');
    if themes::nom_sur(n) { n.into() } else { defaut.into() }
}

/// Lit les fichiers d'un zip venu d'ailleurs, à la racine ou dans un seul dossier, sans rien écrire.
/// `fiche` : le fichier de description ; `limite` : la taille admise d'un nom, None s'il est refusé avec la phrase
/// `interdit` ; `defaut` : ce qui cloche dans un fichier lu.
pub fn contenu(
    zip: &Path,
    fiche: &str,
    interdit: &str,
    limite: &dyn Fn(&str) -> Option<u64>,
    defaut: &dyn Fn(&str, &[u8]) -> Option<&'static str>,
) -> Result<Vec<(String, Vec<u8>)>, String> {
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
        let nom = if nom.eq_ignore_ascii_case(fiche) { fiche.to_string() } else { nom.to_string() };
        let Some(admis) = limite(&nom) else {
            return Err(refus(interdit, interdit, &chemin));
        };
        if fichiers.iter().any(|(n, _)| n.to_lowercase() == nom.to_lowercase()) {
            return Err(refus("Duplicate file:", "Fichier en double :", &chemin));
        }
        // La taille annoncée dans le zip peut mentir : on compte ce qui sort vraiment.
        let admis = admis.min(MAX_TOTAL - total);
        let mut octets = Vec::new();
        e.take(admis + 1).read_to_end(&mut octets).map_err(|e| erreur(&e))?;
        total += octets.len() as u64;
        if octets.len() as u64 > admis {
            return Err(refus("File too large:", "Fichier trop gros :", &chemin));
        }
        if let Some(pourquoi) = defaut(&nom, &octets) {
            return Err(refus(pourquoi, pourquoi, &chemin));
        }
        fichiers.push((nom, octets));
    }

    Ok(fichiers)
}

/// Écrit les fichiers vérifiés dans un nouveau dossier de `racine` et renvoie son nom, None s'il n'a pas pu être
/// créé. Rien n'est remplacé.
pub fn ecrire(mut fichiers: Vec<(String, Vec<u8>)>, racine: &Path, base: &str, fiche: &str, reserve: &dyn Fn(&str) -> bool) -> std::io::Result<Option<String>> {
    std::fs::create_dir_all(racine)?;
    let Some(id) = (1..100)
        .map(|k| if k == 1 { base.to_string() } else { format!("{base}-{k}") })
        .find(|id| !reserve(id) && std::fs::create_dir(racine.join(id)).is_ok())
    else {
        return Ok(None);
    };
    // La description en dernier : un import interrompu laisse un dossier ignoré.
    fichiers.sort_by_key(|(n, _)| n == fiche);
    let dossier = racine.join(&id);
    if let Err(e) = fichiers.iter().try_for_each(|(nom, octets)| std::fs::write(dossier.join(nom), octets)) {
        // Créé à l'instant par `create_dir`, donc rien qui existait avant : on ne le laisse pas à moitié écrit.
        let _ = std::fs::remove_dir_all(&dossier);
        return Err(e);
    }
    Ok(Some(id))
}

/// Importe `zip` dans un nouveau dossier de `racine` et renvoie son nom. Rien n'est remplacé.
/// COM doit être initialisé sur le fil appelant.
pub fn importer(zip: &Path, racine: &Path) -> Result<String, String> {
    let refus = |en: &str, fr: &str, quoi: &str| format!("{} {quoi}", tr(en, fr)).trim_end().to_string();
    let erreur = |e: &dyn std::fmt::Display| format!("{} {e}", tr("Unreadable file:", "Fichier illisible :"));
    let limite = |nom: &str| match nom {
        "theme.toml" => Some(themes::MAX_TOML),
        _ => themes::est_image(nom).then_some(MAX_FICHIER),
    };
    let image = |nom: &str, o: &[u8]| (nom != "theme.toml" && !image_saine(o)).then(|| tr("Not a usable image:", "Image refusée :"));
    let interdit = tr("Only images and theme.toml are allowed:", "Seules les images et theme.toml sont admis :");
    let fichiers = contenu(zip, "theme.toml", interdit, &limite, &image)?;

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

    ecrire(fichiers, racine, &identifiant(zip, "theme"), "theme.toml", &|id| THEMES.iter().any(|t| t.0 == id))
        .map_err(|e| erreur(&e))?
        .ok_or_else(|| refus("Cannot create the theme folder.", "Impossible de créer le dossier du thème.", ""))
}

/// L'image sans ses métadonnées (lieu, appareil, dates, commentaires, vignette), sans réencodage : seuls restent
/// les blocs qui servent à l'afficher, et rien de ce qui suit la fin. None : structure inattendue ou tronquée.
/// L'orientation EXIF s'en va avec le reste : le décodage du programme ne l'appliquait pas.
pub fn sans_metadonnees(o: &[u8]) -> Option<Vec<u8>> {
    if o.starts_with(&[0xff, 0xd8]) {
        jpeg(o)
    } else if o.starts_with(b"\x89PNG\r\n\x1a\n") {
        png(o)
    } else if o.starts_with(b"RIFF") && o.get(8..12) == Some(b"WEBP") {
        webp(o)
    } else {
        None
    }
}

fn jpeg(o: &[u8]) -> Option<Vec<u8>> {
    let mut s = o[..2].to_vec();
    let mut i = 2;
    loop {
        if *o.get(i)? != 0xff {
            return None;
        }
        // Des 0xff de remplissage peuvent précéder le marqueur.
        while *o.get(i + 1)? == 0xff {
            i += 1;
        }
        let m = o[i + 1];
        if m == 0xd9 {
            s.extend([0xff, 0xd9]);
            return Some(s);
        }
        // Tables, trames, balayages, commentaires et blocs d'application : tous annoncent leur longueur.
        if !matches!(m, 0xc0..=0xcf | 0xda..=0xef | 0xfe) {
            return None;
        }
        let n = usize::from(u16::from_be_bytes([*o.get(i + 2)?, *o.get(i + 3)?]));
        let fin = i + 2 + n;
        let bloc = o.get(i..fin).filter(|_| n >= 2)?;
        // Des blocs d'application : JFIF, le profil de couleur et Adobe.
        let garde = match m {
            0xe0 | 0xee => true,
            0xe2 => bloc[4..].starts_with(b"ICC_PROFILE\0"),
            0xe1..=0xef | 0xfe => false,
            _ => true,
        };
        if garde {
            s.extend_from_slice(bloc);
        }
        i = fin;
        // Après un balayage, les données compressées : jusqu'au prochain vrai marqueur.
        if m == 0xda {
            let n = o.get(i..)?.windows(2).position(|p| p[0] == 0xff && !matches!(p[1], 0x00 | 0xd0..=0xd7 | 0xff))?;
            s.extend_from_slice(&o[i..i + n]);
            i += n;
        }
    }
}

fn png(o: &[u8]) -> Option<Vec<u8>> {
    const UTILES: [&[u8]; 19] = [
        b"IHDR", b"PLTE", b"IDAT", b"IEND", b"tRNS", b"gAMA", b"cHRM", b"sRGB", b"iCCP", b"sBIT", b"bKGD", b"pHYs", b"sPLT", b"hIST", b"cICP", b"mDCv", b"cLLi", b"acTL", b"fcTL",
    ];
    let mut s = o[..8].to_vec();
    let mut i = 8;
    loop {
        let n = u32::from_be_bytes(o.get(i..i + 4)?.try_into().ok()?) as usize;
        let bloc = o.get(i..i.checked_add(n)?.checked_add(12)?)?;
        let genre = &bloc[4..8];
        if i == 8 && genre != b"IHDR" {
            return None;
        }
        if UTILES.contains(&genre) || genre == b"fdAT" {
            s.extend_from_slice(bloc);
        } else if !genre[0].is_ascii_lowercase() {
            // Un bloc indispensable inconnu : on ne sait pas ce qu'il porte.
            return None;
        }
        if genre == b"IEND" {
            return Some(s);
        }
        i += bloc.len();
    }
}

fn webp(o: &[u8]) -> Option<Vec<u8>> {
    let taille = u32::from_le_bytes(o.get(4..8)?.try_into().ok()?) as usize;
    let corps = o.get(12..taille.checked_add(8)?)?;
    let corps = morceaux(corps)?;
    let mut s = b"RIFF".to_vec();
    s.extend((corps.len() as u32 + 4).to_le_bytes());
    s.extend(b"WEBP");
    s.extend(corps);
    Some(s)
}

/// Les blocs d'un WebP qui servent à l'image ; ceux d'une image animée sont triés de même.
fn morceaux(o: &[u8]) -> Option<Vec<u8>> {
    let mut s = Vec::new();
    let mut i = 0;
    while i < o.len() {
        let genre = o.get(i..i + 4)?;
        let n = u32::from_le_bytes(o.get(i + 4..i + 8)?.try_into().ok()?) as usize;
        let fin = (i + 8).checked_add(n)?;
        let mut donnees = o.get(i + 8..fin)?.to_vec();
        match genre {
            b"VP8 " | b"VP8L" | b"ALPH" | b"ANIM" | b"ICCP" => {}
            // Les drapeaux qui annonçaient les blocs EXIF (8) et XMP (4).
            b"VP8X" => *donnees.first_mut()? &= !0x0c,
            b"ANMF" => {
                let images = morceaux(donnees.get(16..)?)?;
                donnees.truncate(16);
                donnees.extend(images);
            }
            _ => donnees.clear(),
        }
        if !donnees.is_empty() {
            s.extend_from_slice(genre);
            s.extend((donnees.len() as u32).to_le_bytes());
            s.extend(&donnees);
            // Un bloc de taille impaire est suivi d'un octet nul.
            s.resize(s.len() + donnees.len() % 2, 0);
        }
        i = fin + n % 2;
    }
    Some(s)
}

/// Le message quand `sans_metadonnees` ne reconnaît pas une image.
pub fn structure_inattendue() -> &'static str {
    tr("unexpected picture structure: save it again with an image editor.", "structure d'image inattendue : enregistrez-la de nouveau avec un logiciel d'images.")
}

/// Écrit un .zip de ces fichiers, à la racine.
pub fn zipper(fichiers: Vec<(String, Vec<u8>)>, sortie: &Path) -> Result<(), String> {
    let erreur = |e: &dyn std::fmt::Display| format!("{} {e}", tr("Failed:", "Échec :"));
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (nom, octets) in fichiers {
        z.start_file(nom, zip::write::SimpleFileOptions::default()).map_err(|e| erreur(&e))?;
        z.write_all(&octets).map_err(|e| erreur(&e))?;
    }
    let octets = z.finish().map_err(|e| erreur(&e))?.into_inner();
    if octets.len() as u64 > MAX_ZIP {
        return Err(tr("Archive too large (60 MB at most).", "Archive trop grosse (60 Mo au plus).").into());
    }
    std::fs::write(sortie, octets).map_err(|e| erreur(&e))
}

/// Exporte le theme.toml d'un thème et ses images, rien d'autre, dans les limites de l'import.
/// COM doit être initialisé sur le fil appelant.
pub fn exporter(theme: &themes::Theme, sortie: &Path) -> Result<(), String> {
    let dossier = theme.dossier.clone();
    let lire = |nom: &str, max: u64| {
        let mut o = Vec::new();
        std::fs::File::open(dossier.join(nom))
            .and_then(|f| f.take(max + 1).read_to_end(&mut o))
            .map_err(|e| format!("{} {nom}{} {e}", tr("Unreadable file:", "Fichier illisible :"), tr(":", " :")))?;
        if o.len() as u64 > max {
            return Err(format!("{} {nom}", tr("File too large:", "Fichier trop gros :")));
        }
        Ok(o)
    };
    // La fiche telle qu'elle est sur le disque maintenant : ses images sont celles qui partent.
    let fiche = lire("theme.toml", themes::MAX_TOML)?;
    let texte = std::str::from_utf8(&fiche).map_err(|e| format!("theme.toml : {e}"))?;
    let theme = themes::lire(texte, &theme.id, &theme.dossier, None).map_err(|e| format!("theme.toml : {e}"))?;
    // Les noms annoncés d'abord : à la casse près, c'est leur orthographe qui doit rester.
    let annoncees: Vec<&String> = theme.images_annoncees().collect();
    let trouvees = themes::CLES[1..].iter().filter_map(|page| theme.image(page)?.file_name()?.to_str().map(String::from));
    let mut noms: Vec<String> = Vec::new();
    for nom in annoncees.iter().map(|n| n.to_string()).chain(trouvees) {
        if !noms.iter().any(|n| n.to_lowercase() == nom.to_lowercase()) {
            noms.push(nom);
        }
    }
    if let Some(f) = annoncees.iter().find(|f| !noms.contains(f)) {
        return Err(format!("{} {f}", tr("Duplicate file:", "Fichier en double :")));
    }
    if noms.is_empty() || noms.len() >= MAX_ENTREES {
        return Err(tr("This theme has no image, or too many.", "Ce thème n'a aucune image, ou en a trop.").into());
    }
    let mut fichiers = vec![("theme.toml".to_string(), fiche)];
    for nom in noms {
        let octets = lire(&nom, MAX_FICHIER)?;
        if !image_saine(&octets) {
            return Err(format!("{} {nom}", tr("Not a usable image:", "Image refusée :")));
        }
        let octets = sans_metadonnees(&octets).ok_or_else(|| format!("{nom}{} {}", tr(":", " :"), structure_inattendue()))?;
        fichiers.push((nom, octets));
    }
    if fichiers.iter().map(|f| f.1.len() as u64).sum::<u64>() > MAX_TOTAL {
        return Err(tr("This theme weighs more than 60 MB.", "Ce thème pèse plus de 60 Mo.").into());
    }
    zipper(fichiers, sortie)
}

/// PNG 1×1, pour les essais.
#[cfg(test)]
pub const PNG_ESSAI: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120,
    156, 99, 248, 207, 192, 240, 31, 0, 5, 0, 1, 255, 137, 153, 61, 29, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::path::PathBuf;
    use zip::write::SimpleFileOptions;

    use super::PNG_ESSAI as PNG;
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

    fn jpeg(blocs: &[(u8, &[u8])]) -> Vec<u8> {
        let mut o = vec![0xff, 0xd8];
        for (m, d) in blocs {
            o.extend([0xff, *m]);
            o.extend((d.len() as u16 + 2).to_be_bytes());
            o.extend_from_slice(d);
        }
        // Données compressées, avec un 0xff échappé et un marqueur de reprise, puis la fin.
        o.extend([0x12, 0xff, 0x00, 0xff, 0xd0, 0x34, 0xff, 0xd9]);
        o
    }

    fn png(blocs: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
        let mut o = PNG[..33].to_vec();
        for (genre, d) in blocs {
            o.extend((d.len() as u32).to_be_bytes());
            let corps = [&genre[..], d].concat();
            o.extend(&corps);
            o.extend(crc(&corps).to_be_bytes());
        }
        o.extend(&PNG[33..]);
        o
    }

    fn webp(drapeaux: u8, blocs: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
        let mut corps = b"WEBP".to_vec();
        let vp8x = [drapeaux, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        for (genre, d) in [(b"VP8X", &vp8x[..])].iter().chain(blocs) {
            corps.extend(*genre);
            corps.extend((d.len() as u32).to_le_bytes());
            corps.extend_from_slice(d);
            corps.resize(corps.len() + d.len() % 2, 0);
        }
        [&b"RIFF"[..], &(corps.len() as u32).to_le_bytes(), &corps].concat()
    }

    #[test]
    fn les_metadonnees_sont_retirees() {
        const GPS: &[u8] = b"Exif\0\0GPS 48.85 2.35";
        let icc: &[u8] = b"ICC_PROFILE\0profil";
        let propre = jpeg(&[(0xe0, b"JFIF\0"), (0xe2, icc), (0xee, b"Adobe"), (0xdb, b"table"), (0xda, b"balayage")]);
        let sale = jpeg(&[(0xe0, b"JFIF\0"), (0xe1, GPS), (0xe2, icc), (0xe2, b"MPF\0GPS"), (0xed, GPS), (0xee, b"Adobe"), (0xfe, GPS), (0xdb, b"table"), (0xda, b"balayage")]);
        let webp_propre = webp(0x10, &[(b"VP8 ", b"image")]);
        let webp_sale = webp(0x1c, &[(b"VP8 ", b"image"), (b"EXIF", GPS), (b"XMP ", GPS)]);
        let png_sale = png(&[(b"eXIf", GPS), (b"tEXt", GPS), (b"zTXt", GPS), (b"iTXt", GPS), (b"tIME", GPS)]);
        for (sale, propre) in [(sale, propre), (png_sale, PNG.to_vec()), (webp_sale, webp_propre)] {
            assert!(sale.windows(3).any(|s| s == b"GPS"));
            assert_eq!(sans_metadonnees(&sale).as_ref(), Some(&propre));
            // Sans métadonnées, rien ne change ; ce qui suit la fin s'en va.
            assert_eq!(sans_metadonnees(&propre).as_ref(), Some(&propre));
            assert_eq!(sans_metadonnees(&[&propre[..], GPS].concat()).as_ref(), Some(&propre));
            for n in 0..sale.len() {
                assert_eq!(sans_metadonnees(&sale[..n]), None, "tronqué à {n}");
            }
        }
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
