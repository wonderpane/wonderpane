// Essais de installation.rs, dans des dossiers temporaires. Ni le registre, ni le menu Démarrer, ni le Bureau ne sont touchés :
// l'essai complet, avec un vrai setup, est dans outils\essai-setup.ps1.
use super::super::tests::{dossier, fabriquer, lu, sain, tenir, Dit, SAIN, VITE};
use super::*;

fn coller(programme: &[u8], zip: &[u8], n: u64) -> Vec<u8> {
    [programme, zip, MARQUE, &n.to_le_bytes()].concat()
}

fn lire(o: &[u8]) -> Option<io::Result<Vec<u8>>> {
    contenu(&mut io::Cursor::new(o), o.len() as u64)
}

#[test]
fn un_programme_ordinaire_n_a_pas_de_pied() {
    let zip = sain();
    let marque_au_milieu = [b"MZ".as_slice(), MARQUE, &[0; 100]].concat();
    for o in [&b""[..], b"MZ", &[0; PIED - 1], &[0; 4096], &marque_au_milieu, &zip] {
        assert!(lire(o).is_none());
    }
}

#[test]
fn le_zip_d_un_setup_se_relit() {
    let zip = sain();
    let entier = coller(b"MZ programme", &zip, zip.len() as u64);
    assert_eq!(lire(&entier).unwrap().unwrap(), zip);
    // Coupé n'importe où : le pied n'est plus à la fin.
    for coupe in [1, 8, PIED - 1, PIED, PIED + 1, zip.len()] {
        assert!(lire(&entier[..entier.len() - coupe]).is_none(), "{coupe}");
    }
    for (n, oui) in [("Wonderpane-0.7.0-setup.exe", true), ("wonderpane-0.7.0-Setup (1).exe", true), ("Wonderpane.exe", false), ("mon-setup.exe", false), ("relais.exe", false)] {
        assert_eq!(nom_de_setup(&Path::new("dossier").join(n)), oui, "{n}");
    }
}

#[test]
fn un_pied_mensonger_est_refuse() {
    let zip = sain();
    let n = zip.len() as u64;
    // Trop long, tout le fichier, zéro, démesuré, décalé d'un octet.
    for faux in [n + 13, n + 12, 0, MAX_ZIP + 1, u64::MAX, u64::MAX - 23, n - 1, n + 1] {
        assert!(lire(&coller(b"MZ programme", &zip, faux)).unwrap().is_err(), "{faux}");
    }
    assert!(lire(&coller(b"MZ programme", b"autre chose", 11)).unwrap().is_err());
}

#[test]
fn versions_installees() {
    assert_eq!(cas(false, None, "0.7.0"), Cas::Neuve);
    assert_eq!(cas(false, Some("9.0.0"), "0.7.0"), Cas::Neuve, "un version.txt sans programme ne compte pas");
    assert_eq!(cas(true, Some("0.7.0"), "0.7.0"), Cas::Reparer);
    assert_eq!(cas(true, None, "0.7.0"), Cas::Reparer);
    assert_eq!(cas(true, Some("n'importe quoi"), "0.7.0"), Cas::Reparer);
    assert_eq!(cas(true, Some("0.6.9"), "0.7.0"), Cas::MettreANiveau("0.6.9".into()));
    assert_eq!(cas(true, Some("0.7.0-beta.1"), "0.7.0"), Cas::MettreANiveau("0.7.0-beta.1".into()));
    assert_eq!(cas(true, Some("0.10.0"), "0.7.0"), Cas::PlusRecente("0.10.0".into()));
}

fn poser_ici(racine: &Path, zip: &[u8], libre: u64) -> Result<(), String> {
    poser(racine, zip, "2.0.0", libre, true, VITE, &mut ecrire_neuf)
}

/// À la place de la corbeille.
fn jeter(anciens: &[PathBuf]) {
    anciens.iter().for_each(|d| std::fs::remove_dir_all(d).unwrap());
}

fn noms(d: &Path) -> Vec<String> {
    let mut v: Vec<_> = std::fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
    v.sort();
    v
}

#[test]
fn installation_neuve_puis_retrait() {
    let d = dossier();
    let racine = d.join("Programs").join("Wonderpane");
    poser_ici(&racine, &sain(), u64::MAX).unwrap();
    assert_eq!(noms(&racine), ["README.md", "Wonderpane.exe", "images", "installation.txt", "version.txt"]);
    assert_eq!((lu(racine.join(EXE)), version_de(&racine).as_deref()), ("MZ neuf".into(), Some("2.0.0")));
    // Réparer : un fichier abîmé revient, un fichier ajouté reste.
    std::fs::write(racine.join("README.md"), "abîmé").unwrap();
    std::fs::write(racine.join("images/themes/a/photo.png"), "à moi").unwrap();
    std::fs::write(racine.join("note.txt"), "à moi").unwrap();
    poser_ici(&racine, &sain(), u64::MAX).unwrap();
    assert_eq!(lu(racine.join("README.md")), "neuf");
    // Retirer : seulement nos fichiers, et les dossiers vides. Le programme se retire à part.
    retirer_fichiers(&racine, VITE, jeter).unwrap();
    assert_eq!(noms(&racine), ["Wonderpane.exe", "images", "note.txt"]);
    assert_eq!(noms(&racine.join("images/themes/a")), ["photo.png"]);
    // Recommencer ne casse rien.
    retirer_fichiers(&racine, VITE, jeter).unwrap();
}

#[test]
fn sans_fichier_ajoute_il_ne_reste_que_le_programme() {
    let d = dossier();
    poser_ici(&d, &sain(), u64::MAX).unwrap();
    retirer_fichiers(&d, VITE, jeter).unwrap();
    assert_eq!(noms(&d), ["Wonderpane.exe"]);
}

#[test]
fn les_fichiers_des_versions_suivantes_sont_retires_aussi() {
    let d = dossier();
    poser_ici(&d, &fabriquer(&[&SAIN[..], &[("images/vieux/b.png", b"neuf")]].concat()), u64::MAX).unwrap();
    // Une mise à jour intégrée, réussie, avec un fichier de plus et un de moins.
    preparer(&d, OsStr::new(EXE), &fabriquer(&[&SAIN[..], &[("images/neuf/c.png", b"neuf")]].concat()), "2.0.0", "1.0.0", u64::MAX, &mut ecrire_neuf).unwrap();
    echanger(&d, OsStr::new(EXE), VITE).unwrap();
    suivre_liste(&d);
    nettoyer(&d, None);
    assert!(d.join("images/vieux/b.png").exists() && d.join("images/neuf/c.png").exists());
    retirer_fichiers(&d, VITE, jeter).unwrap();
    assert_eq!(noms(&d), ["Wonderpane.exe"]);
    // Une copie portable ne devient pas une copie installée.
    let portable = dossier();
    suivre_liste(&portable);
    assert!(noms(&portable).is_empty());
}

#[test]
fn un_echec_laisse_tout_comme_avant() {
    let d = dossier();
    let neuve = d.join("neuve");
    let bombe = fabriquer(&[&SAIN[..], &[("../evade.md", b"x")]].concat());
    assert!(poser_ici(&neuve, &bombe, u64::MAX).unwrap_err().dit("damaged", "abîmé"));
    assert!(poser_ici(&neuve, &sain(), 10).unwrap_err().dit("free disk space", "place sur le disque"));
    assert!(poser(&neuve, &sain(), "3.0.0", u64::MAX, true, VITE, &mut ecrire_neuf).is_err(), "une autre version que celle du setup");
    let r = poser(&neuve, &sain(), "2.0.0", u64::MAX, true, VITE, &mut |p, o| if p.ends_with("ciel.jpeg") { Err(io::ErrorKind::StorageFull.into()) } else { ecrire_neuf(p, o) });
    assert!(r.unwrap_err().dit("free disk space", "place sur le disque"));
    assert!(!neuve.exists());

    // Une copie en place, dont un fichier est tenu : l'ancienne version reste entière.
    let vieux = [("Wonderpane.exe", b"MZ vieux" as &[u8]), ("version.txt", b"2.0.0"), ("README.md", b"vieux"), ("images/themes/a/ciel.jpeg", b"vieux")];
    let place = d.join("place");
    poser_ici(&place, &fabriquer(&vieux), u64::MAX).unwrap();
    for n in ["Wonderpane.exe", "images/themes/a/ciel.jpeg"] {
        let tenu = tenir(place.join(n));
        assert!(poser_ici(&place, &sain(), u64::MAX).unwrap_err().dit("in use", "utilisés"), "{n}");
        drop(tenu);
        for (n, o) in &vieux {
            assert_eq!(lu(place.join(n)).as_bytes(), *o, "{n}");
        }
    }
    // Un fichier tenu au retrait : la liste reste, pour recommencer.
    let tenu = tenir(place.join("README.md"));
    assert!(retirer_fichiers(&place, VITE, jeter).is_err() && place.join(LISTE).exists());
    drop(tenu);
    retirer_fichiers(&place, VITE, jeter).unwrap();
    assert_eq!(noms(&place), ["Wonderpane.exe"]);
}

#[test]
fn les_versions_d_avant_restent_si_la_corbeille_ne_les_prend_pas() {
    let d = dossier();
    poser_ici(&d, &sain(), u64::MAX).unwrap();
    std::fs::write(d.join("README.md"), "modifié par la personne").unwrap();
    // Deux réparations : `ancien` et un `ancien-…`.
    for _ in 0..2 {
        poser_ici(&d, &sain(), u64::MAX).unwrap();
    }
    std::fs::write(d.join(DOSSIER).join(RELAIS), "MZ").unwrap();
    let mut recus = 0;
    retirer_fichiers(&d, VITE, |a| recus = a.len()).unwrap();
    assert_eq!(recus, 2);
    assert_eq!(noms(&d), ["Wonderpane.exe", DOSSIER]);
    let restes = noms(&d.join(DOSSIER));
    assert!(restes.len() == 2 && restes.iter().all(|n| n.starts_with("ancien")), "{restes:?}");
    assert!(restes.iter().any(|n| lu(d.join(DOSSIER).join(n).join("README.md")) == "modifié par la personne"));
}

#[test]
fn un_echange_coupe_en_route_est_defait_d_abord() {
    let d = dossier();
    let vieux = [("Wonderpane.exe", b"MZ vieux" as &[u8]), ("version.txt", b"2.0.0"), ("README.md", b"vieux"), ("images/themes/a/ciel.jpeg", b"vieux")];
    poser_ici(&d, &fabriquer(&vieux), u64::MAX).unwrap();
    // Le courant part après le premier fichier.
    preparer(&d, OsStr::new(EXE), &sain(), "2.0.0", "1.0.0", u64::MAX, &mut ecrire_neuf).unwrap();
    noter(&d, "echange", "2.0.0").unwrap();
    let maj = d.join(DOSSIER);
    deplacer(&d.join("README.md"), &maj.join("ancien/README.md"), VITE).unwrap();
    deplacer(&maj.join("nouveau/README.md"), &d.join("README.md"), VITE).unwrap();
    // Un setup refusé ensuite : l'ancienne version est pourtant entière.
    assert!(poser_ici(&d, &sain(), 10).is_err());
    for (n, o) in &vieux {
        assert_eq!(lu(d.join(n)).as_bytes(), *o, "{n}");
    }
    poser_ici(&d, &sain(), u64::MAX).unwrap();
    assert_eq!((lu(d.join(EXE)), lu(d.join("README.md"))), ("MZ neuf".into(), "neuf".into()));
}

#[test]
fn une_liste_modifiee_ne_sort_pas_du_dossier() {
    let d = dossier();
    std::fs::write(d.join(LISTE), "../evade.md\n..\\evade.md\n/evade.md\nC:/evade.md\n\nimages/../../evade.md\nWonderpane.exe\na/b/c/d/e/f/g.md\nREADME.md\nimages/a.png").unwrap();
    assert_eq!(nos_fichiers(&d), [d.join("README.md"), d.join("images/a.png")]);
    let vide = dossier();
    assert!(nos_fichiers(&vide).is_empty());
}

#[test]
fn la_fiche_de_windows() {
    let f = fiche(Path::new(r"D:\é ü\Wonderpane"), "0.7.0", 1234);
    let texte = |n: &str| f.iter().find(|(x, _)| *x == n).map(|(_, v)| v);
    assert_eq!(texte("UninstallString"), Some(&Valeur::Texte(r#""D:\é ü\Wonderpane\Wonderpane.exe" --desinstaller"#.into())));
    assert_eq!(texte("DisplayVersion"), Some(&Valeur::Texte("0.7.0".into())));
    assert_eq!(texte("EstimatedSize"), Some(&Valeur::Nombre(1234)));
}
