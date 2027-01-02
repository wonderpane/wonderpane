// « Partager mon bureau », importer et exporter un thème ou un compagnon.
// Le partage ne copie pas l'écran : chaque page est redessinée par `--apercu` avec des données d'exemple, et noms
// masqués. Aucun nom, titre de note, rendez-vous ni montant réel ne peut donc s'y trouver. Rien n'est envoyé.
use std::path::{Path, PathBuf};

use windows::core::{w, Error, Result, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{E_FAIL, HWND, RECT};
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED};
use windows::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OPENFILENAMEW};
use windows::Win32::UI::Shell::{FOLDERID_Pictures, SHGetKnownFolderPath, KF_FLAG_CREATE};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_YESNO};

use crate::compagnons;
use crate::config::{self, AUCUNE, HORLOGE, PAGES};
use crate::langue::{anglais, tr};
use crate::themes;

/// Suivi et Actions montrent des appareils et des montants : l'Horloge prend leur place.
fn partageable(page: u8) -> u8 {
    #[cfg(feature = "perso")]
    if page == config::SUIVI || page == config::ACTIONS {
        return HORLOGE;
    }
    page.min(HORLOGE)
}

/// Le dossier Images de Windows ; avec `--profil`, un dossier `Images` du profil.
fn dossier_images() -> Option<PathBuf> {
    if let Some(p) = config::profil() {
        let d = p.join("Images");
        return std::fs::create_dir_all(&d).ok().map(|_| d);
    }
    unsafe {
        let p: PWSTR = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_CREATE, None).ok()?;
        let d = p.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(p.0 as _));
        d
    }
}

pub fn chemin_par_defaut() -> Option<PathBuf> {
    let t = crate::heure_locale();
    let nom = format!("{} {}-{:02}-{:02} {:02}{:02}{:02}.png", crate::nom::NOM, t.year, t.month, t.day, t.hour, t.minute, t.second);
    Some(dossier_images()?.join(nom))
}

/// Une image de tous les écrans, placés comme sur le bureau. `vues` : rectangle et page de chaque écran.
/// COM doit être initialisé sur le fil appelant.
pub fn composer(vues: &[(RECT, u8)], theme: usize, sortie: &Path) -> Result<()> {
    let echec = |quoi: &str| Error::new(E_FAIL, quoi);
    let gauche = vues.iter().map(|v| v.0.left).min().ok_or_else(|| echec(tr("no screen", "aucun écran")))?;
    let haut = vues.iter().map(|v| v.0.top).min().unwrap_or(0);
    let l = (vues.iter().map(|v| v.0.right).max().unwrap_or(0) - gauche) as usize;
    let h = (vues.iter().map(|v| v.0.bottom).max().unwrap_or(0) - haut) as usize;
    if l == 0 || h == 0 || l * h > 80_000_000 {
        return Err(echec(tr("screen size rejected", "taille des écrans refusée")));
    }
    let mut image = vec![0u8; l * h * 3];
    let exe = std::env::current_exe().map_err(|e| echec(&e.to_string()))?;
    let id = &themes::theme(theme).id;
    for (i, (rc, page)) in vues.iter().enumerate() {
        if *page == AUCUNE {
            continue;
        }
        let tmp = std::env::temp_dir().join(format!("{}-partage-{}-{i}.png", crate::nom::NOM, std::process::id()));
        let mut c = std::process::Command::new(&exe);
        c.arg("--apercu").arg(PAGES[partageable(*page) as usize]).arg(id);
        c.arg((rc.right - rc.left).to_string()).arg((rc.bottom - rc.top).to_string()).arg(&tmp);
        c.args(["--partage", "--langue", if anglais() { "en" } else { "fr" }]);
        if let Some(d) = themes::dossier_perso() {
            c.arg("--themes").arg(d);
        }
        if !c.status().is_ok_and(|s| s.success()) {
            return Err(echec(tr("drawing a screen failed", "le dessin d'un écran a échoué")));
        }
        let vue = crate::assistant::decoder(&tmp);
        let _ = std::fs::remove_file(&tmp);
        let vue = vue?;
        let (x, y) = ((rc.left - gauche) as usize, (rc.top - haut) as usize);
        for ligne in 0..vue.h.min(h - y) {
            let source = &vue.px[ligne * vue.l * 4..][..vue.l.min(l - x) * 4];
            let cible = &mut image[((y + ligne) * l + x) * 3..];
            for (d, s) in cible.chunks_exact_mut(3).zip(source.chunks_exact(4)) {
                d.copy_from_slice(&s[..3]);
            }
        }
    }
    crate::assistant::png(sortie, l, h, &image)
}

fn message(texte: &str, icone: windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_STYLE) {
    unsafe {
        MessageBoxW(None, &HSTRING::from(texte), crate::nom::TITRE, MB_OK | icone);
    }
}

/// Bouton « Partager mon bureau » : dans un fil à part, pour ne pas figer la fenêtre.
pub fn partager() {
    let vues = crate::vues();
    let theme = crate::config().theme;
    crate::commun::fil("partage", move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let resultat = chemin_par_defaut().ok_or_else(|| Error::from_hresult(E_FAIL)).and_then(|p| composer(&vues, theme, &p).map(|_| p));
        match resultat {
            Ok(p) => message(&format!("{}\n{}", tr("Picture saved (sample data, nothing sent):", "Image enregistrée (données d'exemple, rien n'est envoyé) :"), p.display()), MB_ICONINFORMATION),
            Err(e) => message(&format!("{}\n{}", tr("The picture could not be created.", "L'image n'a pas pu être créée."), e.message()), MB_ICONERROR),
        }
    });
}

/// La fenêtre de Windows qui choisit un .zip : à ouvrir, ou (`enregistrer`) à écrire, avec sa question avant
/// de remplacer un fichier. None : on renonce.
fn choisir_zip(parent: HWND, enregistrer: bool) -> Option<PathBuf> {
    choisir(parent, "Zip (*.zip)\0*.zip\0\0", w!("zip"), enregistrer)
}

/// La même fenêtre pour une image.
pub fn choisir_image(parent: HWND) -> Option<PathBuf> {
    let filtre = format!("{} (*.jpeg, *.jpg, *.png, *.webp)\0*.jpeg;*.jpg;*.png;*.webp\0\0", tr("Pictures", "Images"));
    choisir(parent, &filtre, PCWSTR::null(), false)
}

fn choisir(parent: HWND, filtre: &str, extension: PCWSTR, enregistrer: bool) -> Option<PathBuf> {
    let filtre: Vec<u16> = filtre.encode_utf16().collect();
    let mut chemin = [0u16; 520];
    let mut o = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: parent,
        lpstrFilter: PCWSTR(filtre.as_ptr()),
        lpstrFile: PWSTR(chemin.as_mut_ptr()),
        nMaxFile: chemin.len() as u32,
        lpstrDefExt: extension,
        Flags: OFN_NOCHANGEDIR | if enregistrer { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST },
        ..Default::default()
    };
    if !unsafe { if enregistrer { GetSaveFileNameW(&mut o) } else { GetOpenFileNameW(&mut o) } }.as_bool() {
        return None;
    }
    let n = chemin.iter().position(|&c| c == 0).unwrap_or(0);
    Some(PathBuf::from(String::from_utf16_lossy(&chemin[..n])))
}

pub fn oui(parent: HWND, texte: &str) -> bool {
    unsafe { MessageBoxW(Some(parent), &HSTRING::from(texte), crate::nom::TITRE, MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES }
}

/// Un choix ou un retrait de compagnon qui a échoué se dit.
pub fn signaler(resultat: std::result::Result<(), String>) {
    if let Err(e) = resultat {
        message(&e, MB_ICONERROR);
    }
}

/// Bouton « Importer… » d'un compagnon : vrai s'il a été ajouté. Il ne se montre que si on le demande.
pub fn importer_compagnon(parent: HWND) -> bool {
    let Some(zip) = choisir_zip(parent, false) else { return false };
    let resultat = compagnons::racine().ok_or_else(|| tr("No data folder.", "Aucun dossier de données.").to_string()).and_then(|r| compagnons::importer(&zip, &r));
    match resultat {
        Ok(id) => {
            if oui(parent, tr("Companion added. Show it now?", "Compagnon ajouté. Le montrer maintenant ?")) {
                signaler(compagnons::choisir(Some(&id)));
                crate::chat::recharger();
            }
            true
        }
        Err(e) => {
            message(&format!("{}\n{e}", tr("This companion was not imported.", "Ce compagnon n'a pas été importé.")), MB_ICONERROR);
            false
        }
    }
}

pub fn retirer_compagnon(parent: HWND) -> bool {
    let question = tr("Remove this companion? Its folder is set aside, not deleted.", "Retirer ce compagnon ? Son dossier est mis de côté, pas effacé.");
    if !oui(parent, question) {
        return false;
    }
    signaler(compagnons::retirer_choisi());
    true
}

pub fn exporter_compagnon(parent: HWND) {
    let Some(zip) = choisir_zip(parent, true) else { return };
    match compagnons::exporter(&compagnons::animaux(), &zip) {
        Ok(()) => message(&format!("{}\n{}", tr("Pet saved (nothing sent):", "Animal enregistré (rien n'est envoyé) :"), zip.display()), MB_ICONINFORMATION),
        Err(e) => message(&format!("{}\n{e}", tr("Your pet could not be exported.", "Votre animal n'a pas pu être exporté.")), MB_ICONERROR),
    }
}

/// Bouton « Importer un thème » : vrai si un thème a été ajouté.
pub fn importer_theme(parent: HWND) -> bool {
    let Some(zip) = choisir_zip(parent, false) else { return false };
    let resultat = themes::dossier_perso()
        .ok_or_else(|| tr("No data folder.", "Aucun dossier de données.").to_string())
        .and_then(|racine| crate::theme_zip::importer(&zip, &racine));
    match resultat {
        Ok(id) => {
            themes::rescanner();
            let nom = match themes::rang(&id).map(themes::theme) {
                Some(t) => format!("{} {}\n{} ({}) · {}", t.nom(), t.version, t.auteur, t.identite, t.licence),
                None => id,
            };
            message(&format!("{} {nom}", tr("Theme added:", "Thème ajouté :")), MB_ICONINFORMATION);
            true
        }
        Err(e) => {
            message(&format!("{}\n{e}", tr("This theme was not imported.", "Ce thème n'a pas été importé.")), MB_ICONERROR);
            false
        }
    }
}

/// Bouton « Exporter ce thème (.zip) ». L'écriture se fait dans un fil à part : les images pèsent lourd.
pub fn exporter_theme(parent: HWND, rang: usize) {
    let Some(zip) = choisir_zip(parent, true) else { return };
    crate::commun::fil("partage", move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        match crate::theme_zip::exporter(themes::theme(rang), &zip) {
            Ok(()) => message(&format!("{}\n{}", tr("Theme saved (nothing sent):", "Thème enregistré (rien n'est envoyé) :"), zip.display()), MB_ICONINFORMATION),
            Err(e) => message(&format!("{}\n{e}", tr("This theme could not be exported.", "Ce thème n'a pas pu être exporté.")), MB_ICONERROR),
        }
    });
}
