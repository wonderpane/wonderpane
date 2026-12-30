// Embarque le manifeste (DPI Per-Monitor V2 + Common Controls v6) et l'icône, sans dépendance supplémentaire.
use std::path::Path;

/// Fichier .res (ressources déjà compilées, que l'éditeur de liens accepte) : les images de l'icône et leur groupe.
fn ressources(ico: &[u8]) -> Option<Vec<u8>> {
    let mot = |o: usize| ico.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let long = |o: usize| ico.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    fn bloc(res: &mut Vec<u8>, genre: u16, nom: u16, donnees: &[u8]) {
        res.extend_from_slice(&(donnees.len() as u32).to_le_bytes());
        res.extend_from_slice(&32u32.to_le_bytes());
        for v in [0xFFFF, genre, 0xFFFF, nom] {
            res.extend_from_slice(&v.to_le_bytes());
        }
        // version des données, drapeaux, langue, version, caractéristiques
        res.extend_from_slice(&0u32.to_le_bytes());
        res.extend_from_slice(&0x1030u16.to_le_bytes());
        res.extend_from_slice(&[0; 10]);
        res.extend_from_slice(donnees);
        while res.len() % 4 != 0 {
            res.push(0);
        }
    }
    // En-tête vide obligatoire.
    let mut res = vec![0u8; 32];
    res[4] = 32;
    res[8..10].copy_from_slice(&[0xFF, 0xFF]);
    res[12..14].copy_from_slice(&[0xFF, 0xFF]);
    let n = mot(4)?;
    let mut groupe = [0u16, 1, n].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    for i in 0..n {
        let e = 6 + 16 * usize::from(i);
        let (taille, debut) = (long(e + 8)? as usize, long(e + 12)? as usize);
        bloc(&mut res, 3, i + 1, ico.get(debut..debut + taille)?); // RT_ICON
        groupe.extend_from_slice(ico.get(e..e + 12)?);
        groupe.extend_from_slice(&(i + 1).to_le_bytes());
    }
    bloc(&mut res, 14, 1, &groupe); // RT_GROUP_ICON, identifiant 1
    Some(res)
}

/// « AAAA-MM-JJ » à partir du nombre de jours depuis 1970.
fn date(mut jours: u64) -> String {
    let bissextile = |a: u64| a % 4 == 0 && (a % 100 != 0 || a % 400 == 0);
    let mut an = 1970;
    while jours >= 365 + u64::from(bissextile(an)) {
        jours -= 365 + u64::from(bissextile(an));
        an += 1;
    }
    let mut mois = 1;
    for n in [31, 28 + u64::from(bissextile(an)), 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if jours < n {
            break;
        }
        jours -= n;
        mois += 1;
    }
    format!("{an}-{mois:02}-{:02}", jours + 1)
}

fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    // La date de compilation (UTC), montrée par la version perso. SOURCE_DATE_EPOCH la fige.
    let secondes = std::env::var("SOURCE_DATE_EPOCH").ok().and_then(|s| s.parse::<u64>().ok());
    let secondes = secondes.unwrap_or_else(|| std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs()));
    println!("cargo:rustc-env=COMPILE_LE={}", date(secondes / 86400));
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    println!("cargo:rerun-if-changed=src");
    // La version perso garde son icône ; la publique a la sienne (outils/dessiner_icones.py).
    let icone = if std::env::var_os("CARGO_FEATURE_PERSO").is_some() { "images/logo/hublot.ico" } else { "images/logo/wonderpane.ico" };
    // Les DLL de Windows viennent de System32, jamais du dossier du programme (il peut être dans Téléchargements).
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{dir}/app.manifest");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed={icone}");
    if let Some(res) = std::fs::read(Path::new(&dir).join(icone)).ok().and_then(|b| ressources(&b)) {
        let sortie = Path::new(&std::env::var("OUT_DIR").unwrap()).join("icone.res");
        std::fs::write(&sortie, res).unwrap();
        println!("cargo:rustc-link-arg-bins={}", sortie.display());
    }
}
