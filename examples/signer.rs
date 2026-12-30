// Clé et signature des mises à jour (voir src\maj.rs). La clé privée n'est jamais affichée ni placée dans un projet.
//   cargo run --release --example signer -- creer [dossier hors projet]   (défaut : %USERPROFILE%\.wonderpane)
//   cargo run --release --example signer -- publique <signature.cle>
//   cargo run --release --example signer -- signer <zip> <signature.cle>  (écrit <zip>.sig)
use std::io::Write;
use std::path::{Path, PathBuf};

use ed25519_compact::{KeyPair, PublicKey, Seed, Signature};

const AIDE: &str = "signer creer [dossier hors projet] | publique <signature.cle> | signer <zip> <signature.cle>";

#[link(name = "bcrypt")]
extern "system" {
    fn BCryptGenRandom(algorithme: *mut core::ffi::c_void, tampon: *mut u8, taille: u32, options: u32) -> i32;
}

fn hexa(o: &[u8]) -> String {
    o.iter().map(|b| format!("{b:02x}")).collect()
}

/// Le chemin réel du plus proche dossier existant, liens et jonctions résolus.
fn reel(p: &Path) -> Result<PathBuf, String> {
    let p = std::path::absolute(p).map_err(|e| e.to_string())?;
    let a = p.ancestors().find(|a| a.exists()).ok_or("chemin introuvable")?;
    let r = a.canonicalize().map_err(|e| e.to_string())?;
    Ok(r.join(p.strip_prefix(a).map_err(|e| e.to_string())?))
}

/// Un chemin résolu commence par « \\?\ », gênant à recopier.
fn lisible(p: &Path) -> String {
    p.display().to_string().trim_start_matches(r"\\?\").into()
}

fn creer(ou: &Path) -> Result<(), String> {
    let ou = reel(ou)?;
    // Un dossier, ou directement le fichier en « .cle ».
    let fichier = if ou.extension().is_some_and(|e| e == "cle") { ou } else { ou.join("signature.cle") };
    if let Some(p) = fichier.ancestors().skip(1).find(|a| a.join(".git").exists() || a.join("Cargo.toml").exists()) {
        return Err(format!("refusé : {} est un projet. La clé privée doit rester en dehors.", lisible(p)));
    }
    std::fs::create_dir_all(fichier.parent().ok_or("dossier absent")?).map_err(|e| e.to_string())?;
    let mut graine = [0u8; 32];
    // 2 : le générateur aléatoire de Windows.
    if unsafe { BCryptGenRandom(std::ptr::null_mut(), graine.as_mut_ptr(), 32, 2) } != 0 {
        return Err("générateur aléatoire indisponible".into());
    }
    // create_new : une clé existante n'est jamais écrasée.
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&fichier).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => format!("refusé : {} existe déjà, rien n'a changé.", lisible(&fichier)),
        _ => e.to_string(),
    })?;
    f.write_all(hexa(&graine).as_bytes()).and_then(|_| f.sync_all()).map_err(|e| e.to_string())?;
    println!("Clé privée créée : {}\nNe la montrez à personne et sauvegardez-la hors de ce PC.", lisible(&fichier));
    println!("Clé publique, à mettre dans CLE_PUBLIQUE (src\\maj.rs) :\n{}", hexa(&*KeyPair::from_seed(Seed::new(graine)).pk));
    Ok(())
}

fn lire(cle: &Path) -> Result<KeyPair, String> {
    let t = std::fs::read_to_string(cle).map_err(|e| format!("clé illisible : {e}"))?;
    let t = t.trim();
    if t.len() != 64 || !t.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("ce fichier n'est pas une clé privée créée par cet outil".into());
    }
    let mut graine = [0u8; 32];
    for (i, o) in graine.iter_mut().enumerate() {
        *o = u8::from_str_radix(&t[2 * i..2 * i + 2], 16).map_err(|_| "clé abîmée")?;
    }
    Ok(KeyPair::from_seed(Seed::new(graine)))
}

fn signer(zip: &Path, cle: &Path) -> Result<(), String> {
    let k = lire(cle)?;
    let o = std::fs::read(zip).map_err(|e| format!("zip illisible : {e}"))?;
    let s = k.sk.sign(&o, None);
    let sortie = PathBuf::from(format!("{}.sig", zip.display()));
    std::fs::write(&sortie, hexa(s.as_ref())).map_err(|e| e.to_string())?;
    PublicKey::new(*k.pk).verify(&o, &Signature::new(*s)).map_err(|e| format!("signature non vérifiée : {e}"))?;
    println!("Signé : {}\nAvec la clé publique {}", sortie.display(), hexa(&*k.pk));
    Ok(())
}

fn main() {
    let a: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let r = match (a.first().and_then(|c| c.to_str()), &a[a.len().min(1)..]) {
        (Some("creer"), []) => std::env::var_os("USERPROFILE").ok_or("USERPROFILE absent".into()).and_then(|d| creer(&Path::new(&d).join(".wonderpane"))),
        (Some("creer"), [d]) => creer(d),
        (Some("publique"), [cle]) => lire(cle).map(|k| println!("{}", hexa(&*k.pk))),
        (Some("signer"), [zip, cle]) => signer(zip, cle),
        _ => Err(AIDE.into()),
    };
    if let Err(e) = r {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
