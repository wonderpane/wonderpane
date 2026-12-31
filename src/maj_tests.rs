// Essais de maj.rs : un faux GitHub sur ce PC, des dossiers temporaires, et de petits programmes de Windows à la place
// du nôtre. L'essai complet, avec le vrai programme, est dans outils\essai-maj.ps1.
use super::*;
use std::collections::HashMap;
use std::io::Write;
use std::net::TcpListener;
use zip::write::SimpleFileOptions;

/// Un autre essai (cadrage des textes) change la langue pendant que ceux-ci tournent.
pub(super) trait Dit {
    fn dit(&self, en: &str, fr: &str) -> bool;
}
impl Dit for String {
    fn dit(&self, en: &str, fr: &str) -> bool {
        self.contains(en) || self.contains(fr)
    }
}

pub(super) struct Dossier(PathBuf);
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

pub(super) fn dossier() -> Dossier {
    static N: AtomicU32 = AtomicU32::new(0);
    let t = std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("wp-maj-{t}-{}", N.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    Dossier(d)
}

/// Un zip dont tous les noms sont dans `Wonderpane/`.
pub(super) fn fabriquer(entrees: &[(&str, &[u8])]) -> Vec<u8> {
    fabriquer_dans(RACINE_ZIP, entrees)
}

fn fabriquer_dans(racine: &str, entrees: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
    for (nom, octets) in entrees {
        z.start_file(format!("{racine}{nom}"), SimpleFileOptions::default()).unwrap();
        z.write_all(octets).unwrap();
    }
    z.finish().unwrap().into_inner()
}

pub(super) const SAIN: [(&str, &[u8]); 4] = [("Wonderpane.exe", b"MZ neuf"), ("version.txt", b"2.0.0\r\n"), ("README.md", b"neuf"), ("images/themes/a/ciel.jpeg", b"neuf")];

pub(super) fn sain() -> Vec<u8> {
    fabriquer(&SAIN)
}

fn signer(zip: &[u8]) -> Vec<u8> {
    let k = ed25519_compact::KeyPair::from_seed(ed25519_compact::Seed::new(*GRAINE_ESSAI));
    k.sk.sign(zip, None).iter().map(|b| format!("{b:02x}")).collect::<String>().into_bytes()
}

// ---------------------------------------------------------------- faux GitHub

/// Une réponse : statut, corps, et combien d'octets partent vraiment avant de couper.
type Reponse = (u32, Vec<u8>, usize);

fn serveur(pages: Vec<(String, Reponse)>) -> Source {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let h = format!("127.0.0.1:{}", l.local_addr().unwrap().port());
    let pages: HashMap<_, _> = pages.into_iter().collect();
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            let mut c = c;
            let mut o = Vec::new();
            let mut b = [0; 1024];
            while !o.windows(4).any(|w| w == b"\r\n\r\n") {
                match c.read(&mut b) {
                    Ok(n) if n > 0 => o.extend_from_slice(&b[..n]),
                    _ => break,
                }
            }
            let t = String::from_utf8_lossy(&o).into_owned();
            let (statut, corps, envoyes) = pages.get(t.split(' ').nth(1).unwrap_or("")).cloned().unwrap_or((404, Vec::new(), 0));
            let _ = write!(c, "HTTP/1.1 {statut} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", corps.len());
            let _ = c.write_all(&corps[..envoyes]);
        }
    });
    Source { api: h.clone(), fichiers: h }
}

fn entier(corps: Vec<u8>) -> Reponse {
    (200, corps.clone(), corps.len())
}

fn release(etiquette: &str, essai: bool, taille: usize) -> serde_json::Value {
    let zip = format!("Wonderpane-{}-windows-x64.zip", etiquette.trim_start_matches('v'));
    serde_json::json!({"tag_name": etiquette, "draft": false, "prerelease": essai, "body": "- Une chose\r\n- Une autre",
        "assets": [{"name": zip, "size": taille}, {"name": format!("{zip}.sig"), "size": 128}]})
}

fn liste(r: &[serde_json::Value]) -> (String, Reponse) {
    (format!("/repos/{DEPOT}/releases?per_page=30"), entier(serde_json::to_vec(r).unwrap()))
}

fn fichiers(zip: Reponse, signature: Option<Reponse>) -> Vec<(String, Reponse)> {
    let a = format!("/{DEPOT}/releases/download/v2.0.0/Wonderpane-2.0.0-windows-x64.zip");
    [(a.clone(), zip)].into_iter().chain(signature.map(|s| (format!("{a}.sig"), s))).collect()
}

fn offre(taille: usize) -> Offre {
    Offre { version: "2.0.0".into(), notes: String::new(), taille: taille as u64, essai: false, etiquette: "v2.0.0".into() }
}

// ---------------------------------------------------------------- recherche

#[test]
fn numeros_dans_l_ordre() {
    let ordre = ["0.9.9", "0.10.0-alpha", "0.10.0-beta", "0.10.0-beta.2", "0.10.0-beta.10", "0.10.0-rc.1", "0.10.0", "0.10.1", "1.0.0"];
    for (i, a) in ordre.iter().enumerate() {
        for (j, b) in ordre.iter().enumerate() {
            assert_eq!(plus_recente(a, b), i > j, "{a} et {b}");
        }
    }
    for v in ["", "1.2", "1.2.3.4", "v1.2.3", "1.2.3-", "1.2.3-a..b", "1.2.3/../x", "1.2.3 ", "+1.2.3", "1.2.3-é", "1.2.3-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"] {
        assert!(Numero::lire(v).is_none(), "{v}");
    }
}

#[test]
fn a_jour_nouvelle_version_et_version_d_essai() {
    let s = serveur(vec![liste(&[release("v3.0.0-beta.1", true, 10), release("v1.9.0", false, 10), release("v2.0.0", false, 20), release("v2.5.0", true, 10)])]);
    assert_eq!(chercher(&s, false, "2.0.0"), Ok(None));
    let o = chercher(&s, false, "1.0.0").unwrap().unwrap();
    assert_eq!((o.version.as_str(), o.taille, o.essai, o.notes.as_str()), ("2.0.0", 20, false, "- Une chose\n- Une autre"));
    let o = chercher(&s, true, "2.0.0").unwrap().unwrap();
    assert_eq!((o.version.as_str(), o.essai), ("3.0.0-beta.1", true));
    // La version finale remplace sa version d'essai.
    let s = serveur(vec![liste(&[release("3.0.0", false, 10)])]);
    assert_eq!(chercher(&s, false, "3.0.0-beta.1").unwrap().unwrap().version, "3.0.0");
}

#[test]
fn brouillon_envoi_en_cours_et_liste_abimee() {
    let mut brouillon = release("v2.0.0", false, 10);
    brouillon["draft"] = true.into();
    let mut sans_zip = release("v2.1.0", false, 10);
    sans_zip["assets"] = serde_json::json!([]);
    let pieges = [brouillon, sans_zip, release("v9.0.0/../..", false, 10), serde_json::json!({}), serde_json::json!(3)];
    assert_eq!(choisir(&serde_json::to_vec(&pieges).unwrap(), true, "1.0.0"), Some(None));
    assert!([&b"{}"[..], b"", b"<html>"].iter().all(|c| choisir(c, true, "1.0.0").is_none()));
}

#[test]
fn hors_ligne_ou_depot_absent_un_simple_message() {
    // Un port fermé, un dépôt absent, un refus de GitHub.
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let ferme = Source { api: format!("127.0.0.1:{port}"), fichiers: String::new() };
    assert!(chercher(&ferme, false, "1.0.0").unwrap_err().dit("cannot be reached", "injoignable"));
    assert!(chercher(&serveur(vec![]), false, "1.0.0").unwrap_err().dit("No version has", "Aucune version"));
    let (page, _) = liste(&[]);
    assert!(chercher(&serveur(vec![(page, (403, vec![], 0))]), false, "1.0.0").unwrap_err().dit("asks to wait", "attendre"));
}

#[test]
fn une_fois_par_jour_plus_tard_et_ignorer() {
    let mut e = Etat { lu: true, m: Memoire::default(), travail: None, message: String::new(), a_la_main: false, signalee: String::new() };
    assert!(e.due(true, 100) && !e.due(false, 100));
    e.m.jour = 100;
    assert!(!e.due(true, 100) && e.due(true, 101));
    e.m.offre = Some(offre(3 << 20));
    let v = e.vue(100);
    assert!(v.proposer && !v.occupe && v.message.contains("2.0.0") && v.message.dit("3 MB", "3 Mo"), "{v:?}");
    e.m.plus_tard = 100;
    assert!(!e.vue(100).proposer && e.vue(100).offre.is_some() && e.vue(101).proposer);
    e.m.ignoree = "2.0.0".into();
    assert_eq!(e.vue(101).offre, None);
    e.a_la_main = true;
    assert!(e.vue(101).proposer);
    e.travail = Some(Travail::Telechargement);
    assert!(e.vue(101).occupe && !e.vue(101).proposer && !e.due(true, 101));
    // Ce qui est relu de maj.json repasse les mêmes contrôles.
    let m: Memoire = serde_json::from_str(&serde_json::to_string(&e.m).unwrap()).unwrap();
    assert_eq!(m.offre, e.m.offre);
    assert!(offre(1).valable("1.0.0") && !offre(1).valable("2.0.0") && !Offre { etiquette: "../x".into(), ..offre(1) }.valable("1.0.0"));
}

#[test]
fn une_notification_par_jour_et_par_version() {
    let neuf = |m| Etat { lu: true, m, travail: None, message: String::new(), a_la_main: false, signalee: String::new() };
    // Un redémarrage : maj.json est relu, rien d'autre ne reste.
    let relance = |e: &Etat| neuf(serde_json::from_str(&serde_json::to_string(&e.m).unwrap()).unwrap());
    let mut e = neuf(Memoire::default());
    assert_eq!(e.a_signaler(100), None);
    e.m.offre = Some(offre(1));
    assert_eq!(e.a_signaler(100).as_deref(), Some("2.0.0"));
    // Une fois par lancement, même le lendemain.
    assert!(e.a_signaler(100).is_none() && e.a_signaler(101).is_none());
    // Même version, même jour, après un redémarrage ; puis le lendemain.
    assert_eq!(relance(&e).a_signaler(100), None);
    assert_eq!(relance(&e).a_signaler(101).as_deref(), Some("2.0.0"));
    // Une autre version, le même jour.
    e.m.offre = Some(Offre { version: "2.1.0".into(), etiquette: "v2.1.0".into(), ..offre(1) });
    assert_eq!(e.a_signaler(100).as_deref(), Some("2.1.0"));
    // « Plus tard », puis « Ignorer », même remontrée par une recherche à la main.
    let mut e = relance(&e);
    e.m.plus_tard = 102;
    assert_eq!(e.a_signaler(102), None);
    e.m.ignoree = "2.1.0".into();
    assert_eq!(e.a_signaler(103), None);
    e.a_la_main = true;
    assert_eq!(e.a_signaler(103), None);
}

#[test]
fn un_ancien_maj_json_se_relit() {
    let m: Memoire = serde_json::from_str(r#"{"jour":100,"plus_tard":99,"ignoree":"1.5.0","offre":null}"#).unwrap();
    assert_eq!((m.jour, m.plus_tard, m.ignoree.as_str(), m.bulle, m.bulle_version.as_str()), (100, 99, "1.5.0", 0, ""));
}

/// Tant que la vraie clé n'est pas là, un programme normal n'installe rien, et n'accepte que GitHub.
#[test]
#[cfg(not(feature = "essai-maj"))]
fn la_cle_de_test_n_installe_rien() {
    assert_eq!(installable(), !CLE_PUBLIQUE.eq_ignore_ascii_case(CLE_ESSAI));
    assert_eq!(source().map(|s| (s.api, s.fichiers)), Some(("api.github.com".into(), "github.com".into())));
}

#[test]
fn la_cle_de_test_est_reconnue_meme_en_majuscules() {
    for c in [CLE_ESSAI, &CLE_ESSAI.to_uppercase(), &format!(" {CLE_ESSAI}\n"), "", "CLE"] {
        assert!(!vraie_cle(c), "{c}");
    }
    assert!(vraie_cle(&"7a".repeat(32)));
}

// ---------------------------------------------------------------- téléchargement et signature

#[test]
fn seule_une_signature_juste_passe() {
    let zip = sain();
    let bonne = signer(&zip);
    let essai = |z: Reponse, s: Option<Reponse>| telecharger(&serveur(fichiers(z, s)), &offre(zip.len()), CLE_ESSAI);
    assert_eq!(essai(entier(zip.clone()), Some(entier(bonne.clone()))), Ok(zip.clone()));
    assert_eq!(essai(entier(zip.clone()), Some(entier([&bonne[..], b"\r\n"].concat()))), Ok(zip.clone()));

    assert!(essai(entier(zip.clone()), None).unwrap_err().dit("not signed", "pas signée"));
    assert!(essai(entier(zip.clone()), Some(entier(b"\n".to_vec()))).unwrap_err().dit("not signed", "pas signée"));
    let mut autre = zip.clone();
    autre[40] ^= 1;
    for (z, s) in [(autre.clone(), bonne.clone()), (zip.clone(), signer(&autre)), (zip.clone(), b"00".repeat(64)), (zip.clone(), bonne[..126].to_vec()), (zip.clone(), b"n'importe quoi".to_vec())] {
        assert!(essai(entier(z), Some(entier(s))).unwrap_err().dit("is wrong", "fausse"));
    }
    // Une autre clé, ou une clé mal recopiée.
    let k = ed25519_compact::KeyPair::from_seed(ed25519_compact::Seed::new([7; 32]));
    let autre_cle: String = k.pk.iter().map(|b| format!("{b:02x}")).collect();
    assert!(!signature_juste(&zip, &bonne, &autre_cle) && !signature_juste(&zip, &bonne, &CLE_ESSAI[1..]) && !signature_juste(&zip, &bonne, ""));
    // La clé de test est bien celle de la graine publiée.
    let k = ed25519_compact::KeyPair::from_seed(ed25519_compact::Seed::new(*GRAINE_ESSAI));
    assert_eq!(k.pk.iter().map(|b| format!("{b:02x}")).collect::<String>(), CLE_ESSAI);
}

#[test]
fn coupure_fichier_incomplet_ou_trop_long() {
    let zip = sain();
    let n = zip.len();
    let essai = |z: Reponse, taille: usize| telecharger(&serveur(fichiers(z, Some(entier(signer(&zip))))), &offre(taille), CLE_ESSAI).unwrap_err();
    assert!(essai((200, zip.clone(), n / 2), n).dit("incomplete", "incomplet"), "coupé en route");
    assert!(essai(entier(zip[..n / 2].to_vec()), n).dit("incomplete", "incomplet"), "plus court qu'annoncé");
    assert!(essai(entier([&zip[..], b"suite"].concat()), n).dit("incomplete", "incomplet"), "plus long qu'annoncé");
    assert!(essai((500, vec![], 0), n).dit("incomplete", "incomplet"));
    assert!(essai(entier(zip.clone()), MAX_ZIP as usize + 1).dit("too large", "trop gros"));
}

// ---------------------------------------------------------------- archive

fn installation(d: &Path) {
    for (n, t) in [("Mon exe.exe", "MZ vieux"), ("README.md", "vieux"), ("note.txt", "à moi"), ("images/themes/a/ciel.jpeg", "vieux"), ("images/themes/le mien/theme.toml", "à moi")] {
        std::fs::create_dir_all(d.join(n).parent().unwrap()).unwrap();
        std::fs::write(d.join(n), t).unwrap();
    }
}

pub(super) fn lu(p: PathBuf) -> String {
    std::fs::read_to_string(&p).unwrap_or_else(|e| format!("{} : {e}", p.display()))
}

/// Tout ce que l'utilisateur avait est là, avec la version `quoi` du programme.
fn verifier(d: &Path, exe: &str, quoi: &str) {
    assert_eq!(lu(d.join(exe)), format!("MZ {quoi}"));
    verifier_reste(d, quoi);
}

fn verifier_reste(d: &Path, quoi: &str) {
    assert_eq!(lu(d.join("README.md")), quoi);
    assert_eq!(lu(d.join("images/themes/a/ciel.jpeg")), quoi);
    assert_eq!(lu(d.join("images/themes/le mien/theme.toml")), "à moi");
    assert_eq!(lu(d.join("note.txt")), "à moi");
}

fn preparer_ici(d: &Path, zip: &[u8]) -> Result<(), String> {
    preparer(d, OsStr::new("Mon exe.exe"), zip, "2.0.0", "1.0.0", u64::MAX, &mut ecrire_neuf)
}

#[test]
fn une_archive_piegee_ou_incomplete_ne_touche_a_rien() {
    let d = dossier();
    installation(&d);
    let refuse = |quoi: &str, zip: &[u8]| {
        let r = preparer_ici(&d, zip);
        assert!(r.as_ref().is_err_and(|m| m.dit("refused", "refusée")), "{quoi} : {r:?}");
        assert!(!d.join("wonderpane-maj/nouveau").exists() && !d.join("evade.md").exists() && !d.parent().unwrap().join("evade.md").exists(), "{quoi}");
        verifier(&d, "Mon exe.exe", "vieux");
    };
    let longs = (0..MAX_NIVEAUX).map(|_| "images/").collect::<String>() + "a.png";
    for nom in [
        "../evade.md", "..\\evade.md", "/evade.md", "C:/evade.md", "C:evade.md", "images/../../evade.md", "images/..\\..\\evade.md", "\\\\serveur\\x\\evade.md",
        "images/CON", "images/nul.png", "COM1.md", "images/a.png:flux", "README.md ", "readme.MD", "autre.exe", "version.dll", "wonderpane-maj/etat.txt", "src/a.md", "a.md/b", "images//a", ".md", &longs,
    ] {
        refuse(nom, &fabriquer(&[&SAIN[..], &[(nom, b"x")]].concat()));
    }
    for racine in ["", "Autre/", "Wonderpane/Wonderpane/"] {
        refuse(racine, &fabriquer_dans(racine, &SAIN));
    }
    let mut z = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
    for (n, o) in SAIN {
        z.start_file(format!("{RACINE_ZIP}{n}"), SimpleFileOptions::default()).unwrap();
        z.write_all(o).unwrap();
    }
    z.add_symlink("Wonderpane/images/lien", "C:/Windows/win.ini", SimpleFileOptions::default()).unwrap();
    refuse("lien", &z.finish().unwrap().into_inner());

    for i in [0, 1, 3] {
        let mut e = SAIN.to_vec();
        e.remove(i);
        refuse(SAIN[i].0, &fabriquer(&e));
    }
    let zip = sain();
    refuse("coupée", &zip[..zip.len() - 30]);
    refuse("vide", b"");
    refuse("pas un programme", &fabriquer(&[("Wonderpane.exe", b"#!/bin/sh"), SAIN[1], SAIN[3]]));
    // Un octet changé dans un fichier : la somme de contrôle du zip ne va plus.
    let mut abime = fabriquer(&[SAIN[0], SAIN[1], ("images/a.bin", &[7; 5000])]);
    let i = abime.windows(12).position(|w| w == b"images/a.bin").unwrap() + 14;
    abime[i] ^= 0xff;
    refuse("abîmée", &abime);

    let trop: Vec<String> = (0..MAX_ENTREES).map(|i| format!("images/{i}.png")).collect();
    let trop: Vec<(&str, &[u8])> = SAIN.into_iter().chain(trop.iter().map(|n| (n.as_str(), &b"x"[..]))).collect();
    refuse("trop de fichiers", &fabriquer(&trop));
}

#[test]
fn une_bombe_est_arretee_a_la_taille_reelle() {
    let d = dossier();
    installation(&d);
    let zeros = vec![0u8; MAX_FICHIER as usize + 1];
    let mut zip = fabriquer(&[&SAIN[..], &[("images/bombe", &zeros)]].concat());
    assert!(zip.len() < 1 << 20);
    assert!(preparer_ici(&d, &zip).unwrap_err().dit("too large", "trop gros"));
    // La même, qui annonce 10 octets.
    let central = zip.windows(4).rposition(|s| s == b"PK\x01\x02").unwrap();
    zip[central + 24..central + 28].copy_from_slice(&10u32.to_le_bytes());
    assert!(preparer_ici(&d, &zip).is_err());
    // Chaque fichier passe, pas leur somme.
    let gros = &zeros[..90 << 20];
    assert!(preparer_ici(&d, &fabriquer(&[&SAIN[..], &[("images/1", gros), ("images/2", gros), ("images/3", gros)]].concat())).unwrap_err().dit("too large", "trop gros"));
    assert!(!d.join("wonderpane-maj/nouveau").exists());
    verifier(&d, "Mon exe.exe", "vieux");
}

#[test]
fn une_ancienne_release_ne_repasse_pas() {
    let d = dossier();
    installation(&d);
    let essai = |dedans: &[u8], annoncee: &str, ici: &str| {
        let zip = fabriquer(&[SAIN[0], ("version.txt", dedans), SAIN[3]]);
        preparer(&d, OsStr::new("Mon exe.exe"), &zip, annoncee, ici, u64::MAX, &mut ecrire_neuf)
    };
    // Signée en son temps, republiée sous un numéro plus grand.
    assert!(essai(b"0.9.0", "2.0.0", "1.0.0").unwrap_err().dit("not newer", "pas plus récente"));
    assert!(essai(b"0.9.0", "0.9.0", "1.0.0").unwrap_err().dit("not newer", "pas plus récente"));
    assert!(essai(b"2.0.0", "2.0.0", "2.0.0").is_err() && essai(b"", "2.0.0", "1.0.0").is_err() && essai(&[b'2'; 200], "2.0.0", "1.0.0").is_err());
    assert!(essai(b"2.0.0", "2.0.0", "2.0.0-beta.1").is_ok());
}

#[test]
fn disque_plein() {
    let d = dossier();
    installation(&d);
    let zip = sain();
    // Vu d'avance.
    let r = preparer(&d, OsStr::new("Mon exe.exe"), &zip, "2.0.0", "1.0.0", 10, &mut ecrire_neuf);
    assert!(r.unwrap_err().dit("Not enough free", "Pas assez de place"));
    // En pleine écriture : ERROR_DISK_FULL au troisième fichier.
    let mut n = 0;
    let r = preparer(&d, OsStr::new("Mon exe.exe"), &zip, "2.0.0", "1.0.0", u64::MAX, &mut |p, o| {
        n += 1;
        if n == 3 { Err(io::Error::from_raw_os_error(112)) } else { ecrire_neuf(p, o) }
    });
    assert!(r.unwrap_err().dit("Not enough free", "Pas assez de place") && n == 3);
    assert!(!d.join("wonderpane-maj/nouveau").exists());
    verifier(&d, "Mon exe.exe", "vieux");
    assert!(place_libre(&d).unwrap() > 0);
}

#[test]
fn dossier_non_modifiable_explique_quoi_faire() {
    let d = dossier();
    installation(&d);
    assert!(modifiable(&d, OsStr::new("Mon exe.exe")).is_ok());
    // Un fichier à la place du dossier `wonderpane-maj` : rien ne peut y être créé.
    std::fs::remove_dir_all(d.join(DOSSIER)).unwrap();
    std::fs::write(d.join(DOSSIER), "x").unwrap();
    let m = ecriture(&modifiable(&d, OsStr::new("Mon exe.exe")).unwrap_err(), &d);
    assert!(m.dit("cannot be changed", "n'est pas modifiable") && m.contains("Documents") && m.contains("https://"));
}

// ---------------------------------------------------------------- échange et retour en arrière

pub(super) const VITE: Duration = Duration::from_millis(600);

#[test]
fn echange_puis_retour() {
    let d = dossier();
    installation(&d);
    let exe = OsStr::new("Mon exe.exe");
    preparer_ici(&d, &sain()).unwrap();
    verifier(&d, "Mon exe.exe", "vieux");
    echanger(&d, exe, VITE).unwrap();
    verifier(&d, "Mon exe.exe", "neuf");
    assert_eq!(lu(d.join("wonderpane-maj/ancien/Mon exe.exe")), "MZ vieux");
    assert_eq!(lu(d.join("wonderpane-maj/ancien/images/themes/a/ciel.jpeg")), "vieux");
    assert!(!d.join("Wonderpane.exe").exists());
    // Refaire le retour ne casse rien.
    for _ in 0..2 {
        retablir(&d, Some(exe), VITE).unwrap();
        verifier(&d, "Mon exe.exe", "vieux");
    }
}

#[test]
fn une_coupure_au_milieu_de_l_echange_se_repare() {
    // Le courant part après chaque étape possible.
    let exe = OsStr::new("Mon exe.exe");
    for etapes in 0..6 {
        let d = dossier();
        installation(&d);
        preparer_ici(&d, &fabriquer(&[&SAIN[..], &[("images/neuf/a.png", b"neuf")]].concat())).unwrap();
        let (neuf, ancien) = (d.join("wonderpane-maj/nouveau"), d.join("wonderpane-maj/ancien"));
        let (image, ajout) = ("images/themes/a/ciel.jpeg", "images/neuf/a.png");
        let faire = [(&*d, &*ancien, image), (&neuf, &d, image), (&d, &ancien, "README.md"), (&neuf, &d, "README.md"), (&neuf, &d, ajout), (&neuf, &d, "version.txt")];
        for (de, vers, n) in &faire[..=etapes] {
            deplacer(&de.join(n), &vers.join(n), VITE).unwrap();
        }
        // L'exe n'a pas encore été remplacé ; refaire le retour ne casse rien.
        for exe in [None, Some(exe)] {
            retablir(&d, exe, VITE).unwrap();
            verifier(&d, "Mon exe.exe", "vieux");
            assert!(!d.join("images/neuf").exists() && !d.join("version.txt").exists());
        }
    }
}

#[test]
fn un_fichier_utilise_annule_tout() {
    use std::os::windows::fs::OpenOptionsExt;
    let d = dossier();
    installation(&d);
    preparer_ici(&d, &sain()).unwrap();
    // Lecture seule partagée (1), comme un décodeur d'images : ni le fichier ni son dossier ne se renomment.
    let tenu = std::fs::OpenOptions::new().read(true).share_mode(1).open(d.join("README.md")).unwrap();
    relayer(&d, OsStr::new("Mon exe.exe"), "2.0.0", &[], None, VITE, VITE).unwrap();
    drop(tenu);
    verifier(&d, "Mon exe.exe", "vieux");
    assert_eq!(lire_etat(&d), Some(("occupe".into(), "2.0.0".into())));
}

/// Une installation dont le programme est cmd.exe, et une nouvelle version avec ce programme-ci.
fn avec_programmes(d: &Path, nouveau: &[u8]) -> Vec<u8> {
    installation(d);
    let cmd = std::fs::read(r"C:\Windows\System32\cmd.exe").unwrap();
    std::fs::write(d.join("Mon exe.exe"), &cmd).unwrap();
    preparer_ici(d, &fabriquer(&[("Wonderpane.exe", nouveau), SAIN[1], SAIN[2], ("images/themes/a/ciel.jpeg", b"neuf"), ("images/neuf", b"x")])).unwrap();
    cmd
}

/// Le vrai relais, avec un programme qui n'écrit « ok » que s'il est lancé avec les nouvelles images.
fn relayer_cmd(d: &Path, suite: &str) {
    let commande = format!("if exist {} {suite}", d.join("images").join("neuf").display());
    relayer(d, OsStr::new("Mon exe.exe"), "2.0.0", &["/c".into(), commande.into()], Some(d), VITE, Duration::from_secs(4)).unwrap();
}

#[test]
fn une_version_qui_demarre_reste() {
    let d = dossier();
    // Le même cmd.exe, avec un octet de plus pour le reconnaître.
    let mut neuf = std::fs::read(r"C:\Windows\System32\cmd.exe").unwrap();
    neuf.push(0);
    let vieux = avec_programmes(&d, &neuf);
    relayer_cmd(&d, &format!("echo ok 2.0.0>{}", d.join(DOSSIER).join("etat.txt").display()));
    assert_eq!(lire_etat(&d), Some(("ok".into(), "2.0.0".into())));
    assert!(std::fs::read(d.join("Mon exe.exe")).unwrap() == neuf);
    assert!(std::fs::read(d.join("wonderpane-maj/ancien/Mon exe.exe")).unwrap() == vieux, "l'ancienne version est gardée");
    verifier_reste(&d, "neuf");
}

#[test]
fn une_version_qui_ne_demarre_pas_est_retiree() {
    let mut fige = std::fs::read(r"C:\Windows\System32\cmd.exe").unwrap();
    fige.push(0);
    let arret = std::fs::read(r"C:\Windows\System32\where.exe").unwrap();
    // Un fichier que Windows refuse de lancer ; un programme qui s'arrête en erreur ; un qui tourne sans jamais dire « ok ».
    for (quoi, nouveau) in [("illisible", b"MZ".to_vec()), ("en erreur", arret), ("figé", fige)] {
        let d = dossier();
        let vieux = avec_programmes(&d, &nouveau);
        relayer_cmd(&d, "ping -n 7 127.0.0.1 >nul");
        assert_eq!(lire_etat(&d), Some(("echec".into(), "2.0.0".into())), "{quoi}");
        // L'ancienne copie relancée peut tenir son exe un instant : la lecture reste permise.
        assert!(std::fs::read(d.join("Mon exe.exe")).unwrap() == vieux, "{quoi}");
        assert!(!d.join("images/neuf").exists(), "{quoi}");
        verifier_reste(&d, "vieux");
    }
}

// ---------------------------------------------------------------- ce qui appartient à la personne

#[test]
fn les_fichiers_de_la_personne_restent_ou_se_retrouvent() {
    let d = dossier();
    installation(&d);
    let siens = ["images/photo.png", "images/themes/a/notes.txt", "maj/nouveau/a moi.txt", "maj/etat.txt", "maj/relais.exe"];
    for n in siens {
        std::fs::create_dir_all(d.join(n).parent().unwrap()).unwrap();
        std::fs::write(d.join(n), "à moi").unwrap();
    }
    // Un README à la personne, du même nom que le nôtre.
    std::fs::write(d.join("README.md"), "modifié").unwrap();
    let exe = OsStr::new("Mon exe.exe");
    let verifier_siens = || siens.iter().for_each(|n| assert_eq!(lu(d.join(n)), "à moi"));
    preparer_ici(&d, &sain()).unwrap();
    echanger(&d, exe, VITE).unwrap();
    verifier_siens();
    verifier(&d, "Mon exe.exe", "neuf");
    assert_eq!(lu(d.join("wonderpane-maj/ancien/README.md")), "modifié");
    noter(&d, "ok", "2.0.0").unwrap();
    nettoyer(&d, None);
    verifier_siens();
    // La mise à jour suivante range l'ancienne version sans l'effacer.
    preparer_ici(&d, &sain()).unwrap();
    let ranges: Vec<_> = std::fs::read_dir(d.join(DOSSIER)).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("ancien-")).collect();
    assert_eq!(ranges.len(), 1);
    assert_eq!(lu(ranges[0].path().join("README.md")), "modifié");
}

#[test]
fn le_menage_ne_retire_que_nos_fichiers() {
    let (d, reglages) = (dossier(), dossier());
    installation(&d);
    std::fs::write(reglages.join("reglages.ini"), "à moi").unwrap();
    sauver_reglages(&reglages).unwrap();
    preparer_ici(&d, &sain()).unwrap();
    noter(&d, "ok", "2.0.0").unwrap();
    nettoyer(&d, Some(&reglages));
    let reste = |d: &Path| std::fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect::<Vec<_>>();
    assert_eq!(reste(&d.join(DOSSIER)), ["ancien"]);
    assert_eq!(reste(&reglages), ["reglages.ini"]);
    verifier(&d, "Mon exe.exe", "vieux");
}

// ---------------------------------------------------------------- programme tenu, relais perdu, réglages

/// Ouvert en lecture seule partagée, comme par un antivirus : ni remplacé, ni renommé.
pub(super) fn tenir(p: PathBuf) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().read(true).share_mode(1).open(p).unwrap()
}

#[test]
fn exe_tenu_rien_ne_bouge() {
    let d = dossier();
    installation(&d);
    preparer_ici(&d, &sain()).unwrap();
    let tenu = tenir(d.join("Mon exe.exe"));
    relayer(&d, OsStr::new("Mon exe.exe"), "2.0.0", &[], None, VITE, VITE).unwrap();
    drop(tenu);
    verifier(&d, "Mon exe.exe", "vieux");
    assert_eq!(lire_etat(&d), Some(("occupe".into(), "2.0.0".into())));
}

#[test]
fn exe_tenu_au_retour_les_autres_fichiers_reviennent() {
    let d = dossier();
    installation(&d);
    let exe = OsStr::new("Mon exe.exe");
    preparer_ici(&d, &sain()).unwrap();
    echanger(&d, exe, VITE).unwrap();
    let tenu = tenir(d.join(exe));
    assert!(retablir(&d, Some(exe), VITE).is_err());
    assert_eq!(lu(d.join(exe)), "MZ neuf");
    verifier_reste(&d, "vieux");
    drop(tenu);
    retablir(&d, Some(exe), VITE).unwrap();
    verifier(&d, "Mon exe.exe", "vieux");
}

#[test]
fn exe_en_lecture_seule() {
    let d = dossier();
    installation(&d);
    let exe = d.join("Mon exe.exe");
    let mut droits = std::fs::metadata(&exe).unwrap().permissions();
    droits.set_readonly(true);
    std::fs::set_permissions(&exe, droits).unwrap();
    // Deux fois : les copies de la première ne bloquent pas la seconde.
    for _ in 0..2 {
        preparer_ici(&d, &sain()).unwrap();
        assert!(!relais_tourne(&d));
    }
    echanger(&d, OsStr::new("Mon exe.exe"), VITE).unwrap();
    verifier(&d, "Mon exe.exe", "neuf");
}

/// Relais tué : la nouvelle version, si elle ne démarre pas, doit le dire au lieu de s'arrêter en silence.
#[test]
fn sans_relais_personne_n_attend() {
    let d = dossier();
    std::fs::create_dir_all(d.join(DOSSIER)).unwrap();
    noter(&d, "attente", "2.0.0").unwrap();
    assert!(!attendue(&d, "2.0.0"), "relais absent");
    let relais = d.join(DOSSIER).join(RELAIS);
    std::fs::copy(r"C:\Windows\System32\PING.EXE", &relais).unwrap();
    assert!(!attendue(&d, "2.0.0"), "relais arrêté");
    let mut p = std::process::Command::new(&relais).args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
    let (tourne, autre) = (attendue(&d, "2.0.0"), attendue(&d, "3.0.0"));
    p.kill().unwrap();
    p.wait().unwrap();
    assert!(tourne && !autre);
    let _ = insister(VITE, || if relais_tourne(&d) { Err(io::Error::from_raw_os_error(32)) } else { Ok(()) });
    assert!(!attendue(&d, "2.0.0"), "relais tué");
    assert!(ou_est_l_ancienne(&d).contains(&d.join(DOSSIER).join("ancien").display().to_string()));
}

#[test]
fn les_reglages_reecrits_par_une_version_ratee_reviennent() {
    let mut neuf = std::fs::read(r"C:\Windows\System32\cmd.exe").unwrap();
    neuf.push(0);
    let d = dossier();
    avec_programmes(&d, &neuf);
    std::fs::write(d.join("reglages.ini"), "à moi").unwrap();
    // Une copie d'une fois précédente, sans fichier en face, ne resert pas.
    std::fs::write(copie_reglages(&d, "moniteurs.ini"), "périmé").unwrap();
    sauver_reglages(&d).unwrap();
    relayer_cmd(&d, &format!("(echo autre>{} & exit 1)", d.join("reglages.ini").display()));
    assert_eq!(lire_etat(&d), Some(("echec".into(), "2.0.0".into())));
    assert_eq!(lu(d.join("reglages.ini")), "à moi");
    assert!(!d.join("moniteurs.ini").exists() && !copie_reglages(&d, "reglages.ini").exists());
}
