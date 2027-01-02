// « Tout retirer » : démarrage automatique, clés enregistrées, puis, si on le veut, les réglages (à la corbeille).
// Le fond d'écran d'origine n'a jamais été modifié : il réapparaît dès que le programme s'arrête.
use std::path::{Path, PathBuf};

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Security::Credentials::{CredDeleteW, CredEnumerateW, CredFree, CREDENTIALW, CRED_TYPE_GENERIC};
use windows::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, FO_DELETE, SHFILEOPSTRUCTW};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::config;
use crate::langue::{anglais, tr};
use crate::nom::NOM;

/// Laissé avec les réglages gardés quand le programme démarrait avec Windows : le setup, s'il revient, rétablit ce démarrage.
pub const TEMOIN: &str = "demarrage.txt";

/// Ce que le programme écrit dans son dossier. Le reste (fichiers ajoutés à la main) n'est pas touché.
const FICHIERS: &[&str] = &[
    "reglages.ini", "reglages.ini.v1", "moniteurs.ini", "ia.ini", "agent.ini", "lieu.toml", "obsidian.toml", "nouveaute.txt", crate::nouveaute::VUE, "maj.json", "maj.tmp", "iss.tle", "debug.txt",
    "images.csv", "redemarrage.txt", TEMOIN, "agent-example.txt", "exemple-agent.txt", "messages", "assistant", "chat", "themes", "compagnons",
    "reglages.ini.avant-maj", "moniteurs.ini.avant-maj", "reglages.tmp", "ia.tmp", "agent.tmp", "lieu.tmp", "obsidian.tmp", "moniteurs.tmp", "version-vue.tmp",
];

/// Une clé de ce programme, et de ce profil seulement (voir `ia::cible`).
fn a_nous(nom: &str, profil: Option<&Path>) -> bool {
    let Some(reste) = nom.strip_prefix(&format!("{NOM}.AI:")) else { return false };
    match profil {
        Some(p) => reste.ends_with(&format!(":{}", p.to_string_lossy())),
        // Sans profil, une entrée qui porte un chemin appartient à un profil.
        None => !reste.contains(['\\', '/']),
    }
}

unsafe fn retirer_cles() {
    let (mut n, mut v) = (0u32, std::ptr::null_mut::<*mut CREDENTIALW>());
    if CredEnumerateW(&HSTRING::from(format!("{NOM}.AI:*")), None, &mut n, &mut v).is_err() {
        return; // aucune
    }
    for &c in std::slice::from_raw_parts(v, n as usize) {
        let nom = PCWSTR((*c).TargetName.0);
        if (*c).Type == CRED_TYPE_GENERIC && a_nous(&nom.to_string().unwrap_or_default(), config::profil().map(PathBuf::as_path)) {
            let _ = CredDeleteW(nom, CRED_TYPE_GENERIC, None);
        }
    }
    CredFree(v as *const _);
}

fn a_jeter(dossier: &Path) -> Vec<PathBuf> {
    FICHIERS.iter().map(|f| dossier.join(f)).filter(|p| p.exists()).collect()
}

pub unsafe fn corbeille(fichiers: &[PathBuf]) -> bool {
    use std::os::windows::ffi::OsStrExt;
    if fichiers.is_empty() {
        return true;
    }
    let liste: Vec<u16> = fichiers.iter().flat_map(|p| p.as_os_str().encode_wide().chain([0])).chain([0]).collect();
    let mut o = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(liste.as_ptr()),
        // Sans corbeille sur ce disque, Windows prévient au lieu d'effacer pour de bon en silence.
        fFlags: (FOF_WANTNUKEWARNING | FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0 as u16,
        ..Default::default()
    };
    SHFileOperationW(&mut o) == 0 && !o.fAnyOperationsAborted.as_bool()
}

unsafe fn demander(f: Option<HWND>, texte: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    MessageBoxW(f, &HSTRING::from(texte), &HSTRING::from(tr("Remove everything", "Tout retirer")), style | MB_SETFOREGROUND)
}

/// Demande, retire, puis arrête le programme. Ne revient que si on renonce, ou si la désinstallation prend la suite.
pub unsafe fn tout_retirer(f: HWND) {
    if crate::maj::etat().occupe {
        demander(Some(f), tr("An update check or download is in progress. Wait until it ends, then try again.", "Une recherche ou un téléchargement de mise à jour est en cours. Attendez la fin, puis réessayez."), MB_OK | MB_ICONINFORMATION);
        return;
    }
    // Copie installée par le setup : la même désinstallation que depuis Windows. Elle pose ces questions et ferme ce programme.
    if crate::maj::installation::demander_desinstallation() {
        return;
    }
    let exe = std::env::current_exe().unwrap_or_default();
    let mut fin = String::from(tr("Done. To finish, delete the program's folder.", "C'est fait. Pour finir, supprimez le dossier du programme."));
    if let Some(installee) = crate::maj::installation::autre_copie() {
        // Réglages et clés servent aussi à la copie installée : ils restent.
        let question = tr(
            "Remove this copy of Wonderpane?\n\nWonderpane is also installed on this PC, with the same settings and saved AI keys: they stay. Only this copy closes, and it will no longer start with Windows.\n\nTo remove the installed copy: Windows Settings, Installed apps.",
            "Retirer cette copie de Wonderpane ?\n\nWonderpane est aussi installé sur ce PC, avec les mêmes réglages et les mêmes clés d'IA : ils restent. Seule cette copie se ferme et ne démarrera plus avec Windows.\n\nPour retirer la copie installée : Paramètres de Windows, Applications installées.",
        );
        if demander(Some(f), question, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) != IDYES {
            return;
        }
        // Le démarrage était voulu : la copie installée le reprend.
        if crate::autostart_vise(&exe) {
            crate::autostart_vers(Some(&installee));
        }
    } else {
        let Some(effacer) = questionner(Some(f)) else { return };
        if let Some(m) = oublier(effacer, crate::autostart_vise(&exe)) {
            fin = m;
        }
    }
    demander(Some(f), &fin, MB_OK | MB_ICONINFORMATION);
    crate::arreter();
}

/// None : on renonce. Sinon, vrai s'il faut aussi jeter les réglages.
pub unsafe fn questionner(f: Option<HWND>) -> Option<bool> {
    let question = if anglais() {
        format!("Remove {NOM} from this PC?\n\nIt will no longer start with Windows, its saved AI keys will be deleted, and it will close. Your original wallpaper comes back: it was never changed.\n\nThe next question is about your settings.")
    } else {
        format!("Retirer {NOM} de ce PC ?\n\nIl ne démarrera plus avec Windows, ses clés d'IA enregistrées seront effacées et il se fermera. Votre fond d'écran d'origine revient : il n'a jamais été modifié.\n\nLa question suivante porte sur vos réglages.")
    };
    if demander(f, &question, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) != IDYES {
        return None;
    }
    let reglages = tr(
        "Also move your settings, imported themes and companions to the Recycle Bin?\n\nNo: they stay, in case you come back.",
        "Mettre aussi à la corbeille vos réglages, thèmes importés et compagnons ?\n\nNon : ils restent, au cas où vous reviendriez.",
    );
    match demander(f, reglages, MB_YESNOCANCEL | MB_ICONQUESTION | MB_DEFBUTTON2) {
        IDYES => Some(true),
        IDNO => Some(false),
        _ => None,
    }
}

/// Démarrage avec Windows (s'il visait ce programme : `demarrage`), clés et, si `effacer`, réglages. Rend une phrase si des réglages n'ont pas pu être déplacés.
pub unsafe fn oublier(effacer: bool, demarrage: bool) -> Option<String> {
    let dossier = config::dossier();
    config::fermer();
    if demarrage {
        if let Some(d) = dossier.as_ref().filter(|_| !effacer && crate::maj::active()) {
            let _ = std::fs::write(d.join(TEMOIN), b"");
        }
        crate::autostart_set(false);
    }
    retirer_cles();
    let d = dossier.filter(|_| effacer)?;
    let echec = (!corbeille(&a_jeter(&d))).then(|| format!("{}\n{}", tr("Some settings could not be moved. They are here:", "Des réglages n'ont pas pu être déplacés. Ils sont ici :"), d.display()));
    // Seulement s'il est vide.
    let _ = std::fs::remove_dir(&d);
    echec
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seulement_nos_cles() {
        let profil = Path::new(r"C:\essai");
        let (vraie, essai) = (format!("{NOM}.AI:api.example.com:443"), format!(r"{NOM}.AI:api.example.com:443:C:\essai"));
        assert!(a_nous(&vraie, None) && !a_nous(&essai, None));
        assert!(a_nous(&essai, Some(profil)) && !a_nous(&vraie, Some(profil)));
        for autre in ["git:https://github.com", "Autre.AI:x:443", NOM, ""] {
            assert!(!a_nous(autre, None) && !a_nous(autre, Some(profil)), "{autre}");
        }
    }

    #[test]
    fn seulement_nos_fichiers() {
        let d = std::env::temp_dir().join(format!("retirer-é ü {}", std::process::id()));
        for n in ["themes", "compagnons"] {
            std::fs::create_dir_all(d.join(n)).unwrap();
        }
        for n in ["reglages.ini", "perso.toml", "photo.jpg"] {
            std::fs::write(d.join(n), "x").unwrap();
        }
        let v = a_jeter(&d);
        assert_eq!(v, [d.join("reglages.ini"), d.join("themes"), d.join("compagnons")]);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
