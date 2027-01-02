// Rubrique « Mes données » de la fenêtre de réglages : ville, agenda, coffre Obsidian.
// Un champ de saisie est enregistré quand on le quitte.
use std::sync::Mutex;

use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::{h, lire, Champ, Mise, RECONSTRUIRE, SS_NOPREFIX};
use crate::config::Config;
use crate::langue::tr;
use crate::lieu::{self, Lieu, Trouve};
use crate::perso;

const VILLE: u8 = 0;
const CHERCHER: u8 = 1;
const TROUVES: u8 = 2;
const OUBLIER: u8 = 3;
const AGENDA: u8 = 4;
const OBSIDIAN: u8 = 5;
const COFFRE: u8 = 6;
const DOSSIERS: u8 = 7;
const AJOUTER: u8 = 8;
const RELIRE: u8 = 9;

const EM_SETPASSWORDCHAR: u32 = 0xCC;
const SS_PATHELLIPSIS: u32 = 0x8000;

/// La dernière recherche de ville : texte saisi, villes trouvées, état.
static RECHERCHE: Mutex<(String, Vec<Trouve>, String)> = Mutex::new((String::new(), Vec::new(), String::new()));

fn etat_agenda(l: &str) -> &'static str {
    if l.is_empty() {
        tr("No calendar. Paste the private iCal address (https or webcal).", "Aucun agenda. Coller l'adresse iCal privée (https ou webcal).")
    } else {
        tr("Link stored on this PC only. Empty the field to remove it.", "Lien gardé sur ce PC seulement. Vider le champ pour l'enlever.")
    }
}

pub(super) unsafe fn construire(m: &Mise, c: &Config, avance: bool, x: i32, mut y: i32, l: i32) -> i32 {
    let ici = lieu::actuel();
    let (saisie, trouves, etat) = RECHERCHE.lock().map(|r| r.clone()).unwrap_or_default();
    let champ = |id: u8, texte: &str, y: i32, l: i32| m.champ(Champ::Donnees(id), w!("EDIT"), texte, WS_BORDER.0 | ES_AUTOHSCROLL as u32, x, y, l, 24);

    m.intertitre(tr("My city (weather, Sun, sky)", "Ma ville (météo, Soleil, ciel)"), x, y, l);
    y += 26;
    champ(VILLE, if saisie.is_empty() { &ici.lieu } else { &saisie }, y, 260);
    m.bouton(Champ::Donnees(CHERCHER), tr("Search", "Chercher"), x + 268, y - 2, 110);
    if ici.connu() {
        m.bouton(Champ::Donnees(OUBLIER), tr("No city", "Aucune ville"), x + 386, y - 2, 120);
    }
    y += 34;
    if !trouves.is_empty() {
        let noms: Vec<&str> = trouves.iter().map(|t| t.libelle.as_str()).collect();
        let sel = trouves.iter().position(|t| t.latitude == ici.latitude && t.longitude == ici.longitude).unwrap_or(0);
        m.liste(Champ::Donnees(TROUVES), &noms, sel, x, y + 3, 378);
        y += 34;
    }
    let etat = if !etat.is_empty() {
        etat
    } else if ici.connu() {
        format!("{} {}", tr("Current city:", "Ville actuelle :"), ici.lieu)
    } else {
        tr("Without a city, weather and sky stay hidden. No automatic location.", "Sans ville, météo et ciel restent masqués. Aucune localisation automatique.").into()
    };
    y = m.paragraphe(&etat, x, y, l) + 12;

    m.intertitre(tr("My calendar (Clock page)", "Mon agenda (page Horloge)"), x, y, l);
    y += 26;
    // Le lien donne accès à l'agenda : il n'est pas affiché en clair.
    let lien = champ(AGENDA, &ici.agenda, y, l);
    SendMessageW(lien, EM_SETPASSWORDCHAR, Some(WPARAM('●' as usize)), None);
    y += 30;
    let e = m.etiquette(etat_agenda(&ici.agenda), x, y, l);
    lire(|x| x.valeurs.push((Champ::Donnees(AGENDA), e.0 as isize)));
    y += 34;
    // La case seule en réglages simples : elle se trouve ainsi ; le détail reste avancé.
    let o = perso::obsidian();
    m.intertitre("Obsidian", x, y, l);
    y += 26;
    m.case(Champ::Donnees(OBSIDIAN), tr("I use Obsidian (shows the Brain and Workshop pages)", "J'utilise Obsidian (montre les pages Cerveau et Atelier)"), o.actif, x, y, l);
    y += 32;
    if !avance {
        return y;
    }
    if o.actif {
        m.bouton(Champ::Donnees(COFFRE), tr("Choose the vault…", "Choisir le coffre…"), x, y, 170);
        let ou = if o.coffre.is_empty() { tr("no vault: a sample graph is shown", "aucun coffre : un graphe d'exemple est montré") } else { &o.coffre };
        m.creer(w!("STATIC"), ou, SS_NOPREFIX | SS_PATHELLIPSIS, x + 182, y + 5, l - 182, 20, 0);
        y += 38;
        if !o.coffre.is_empty() {
            m.etiquette(tr("Folders shown by the Workshop page, separated by ;", "Dossiers montrés par la page Atelier, séparés par ;"), x, y, l);
            y += 22;
            champ(DOSSIERS, &o.dossiers.join(" ; "), y, l - 128);
            m.bouton(Champ::Donnees(AJOUTER), tr("Add…", "Ajouter…"), x + l - 120, y - 2, 120);
            y += 34;
            m.bouton(Champ::Donnees(RELIRE), tr("Read the vault again", "Relire le coffre"), x, y, 170);
            let (n, a) = crate::infos_coffre();
            m.etiquette(&format!("{n} notes · {a} {}", tr("links", "liens")), x + 182, y + 5, 200);
            y += 36;
        }
        y = m.paragraphe(tr("Notes are only read, on this PC. Nothing is changed or sent.", "Les notes sont seulement lues, sur ce PC. Rien n'est modifié ni envoyé."), x, y, l);
    }
    y += 10;
    m.intertitre(tr("Privacy", "Discrétion"), x, y, l);
    y += 26;
    let masque = if cfg!(feature = "perso") {
        tr("Hide amounts, names and appointments (Ctrl+Alt+M)", "Masquer montants, noms et rendez-vous (Ctrl+Alt+M)")
    } else {
        tr("Hide names and appointments (Ctrl+Alt+M)", "Masquer les noms et les rendez-vous (Ctrl+Alt+M)")
    };
    m.case(Champ::Masque, masque, c.masque, x, y, l);
    y + 34
}

unsafe fn saisie(id: u8) -> Option<String> {
    let c = lire(|e| e.champs.iter().find(|x| x.0 == Champ::Donnees(id)).map(|x| x.1))?;
    let mut t = vec![0u16; 4096];
    let n = GetWindowTextW(h(c), &mut t).max(0) as usize;
    Some(String::from_utf16_lossy(&t[..n]).trim().to_string())
}

fn retenir(l: Lieu) {
    lieu::regler(l);
    crate::appliquer(crate::config());
}

fn retenir_ville(t: &Trouve) {
    retenir(Lieu { lieu: t.nom.clone(), latitude: t.latitude, longitude: t.longitude, agenda: lieu::actuel().agenda });
}

unsafe fn chercher(f: HWND) {
    let q = saisie(VILLE).unwrap_or_default();
    if q.chars().count() < 2 {
        return;
    }
    if let Ok(mut r) = RECHERCHE.lock() {
        *r = (q.clone(), Vec::new(), tr("Searching…", "Recherche…").into());
    }
    let fenetre = f.0 as isize;
    crate::commun::fil("ville", move || {
        let trouves = lieu::chercher(&q);
        let etat = match &trouves {
            None => tr("No answer. Check your connection and try again.", "Pas de réponse. Vérifiez la connexion et réessayez."),
            Some(t) if t.is_empty() => tr("No city found.", "Aucune ville trouvée."),
            _ => "",
        };
        if let Ok(mut r) = RECHERCHE.lock() {
            *r = (q, trouves.unwrap_or_default(), etat.into());
        }
        let _ = unsafe { PostMessageW(Some(HWND(fenetre as *mut _)), RECONSTRUIRE, WPARAM(1), LPARAM(0)) };
    });
}

/// La recherche a répondu : la première ville est retenue, les autres restent dans la liste.
pub(super) fn recevoir() {
    let Some(t) = RECHERCHE.lock().ok().and_then(|mut r| {
        let t = r.1.first().cloned()?;
        r.0.clear();
        Some(t)
    }) else {
        return;
    };
    retenir_ville(&t);
}

/// Entrée : dans la ville, chercher ; ailleurs, enregistrer le champ.
pub(super) unsafe fn entree(f: HWND) {
    let ici = GetFocus().0 as isize;
    match lire(|e| e.champs.iter().find(|x| x.1 == ici).map(|x| x.0)) {
        Some(Champ::Donnees(VILLE)) => {
            action(f, CHERCHER, 0);
            let _ = PostMessageW(Some(f), RECONSTRUIRE, WPARAM(0), LPARAM(0));
        }
        Some(Champ::Donnees(id)) => quitter(f, id),
        _ => {}
    }
}

/// Le champ de saisie perd le clavier : l'enregistrer s'il a changé.
pub(super) unsafe fn quitter(f: HWND, id: u8) {
    let Some(texte) = saisie(id) else { return };
    match id {
        AGENDA => {
            let ici = lieu::actuel();
            let etat = if !lieu::lien_valable(&texte) {
                tr("Not saved: the address must start with https:// or webcal://.", "Non enregistré : l'adresse doit commencer par https:// ou webcal://.")
            } else {
                if texte != ici.agenda {
                    retenir(Lieu { agenda: texte.clone(), ..ici });
                }
                etat_agenda(&texte)
            };
            if let Some(e) = lire(|e| e.valeurs.iter().find(|x| x.0 == Champ::Donnees(AGENDA)).map(|x| x.1)) {
                let _ = SetWindowTextW(h(e), &HSTRING::from(etat));
            }
        }
        DOSSIERS => {
            let mut o = perso::obsidian();
            let dossiers = decouper(&texte);
            if dossiers != o.dossiers {
                o.dossiers = dossiers;
                regler_dossiers(o);
                let _ = PostMessageW(Some(f), RECONSTRUIRE, WPARAM(0), LPARAM(0));
            }
        }
        _ => {}
    }
}

fn decouper(t: &str) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for d in t.split(';').map(|d| d.trim().trim_matches(['\\', '/'])).filter(|d| !d.is_empty()) {
        if !v.iter().any(|x| x == d) {
            v.push(d.into());
        }
    }
    v
}

fn regler_dossiers(o: perso::Obsidian) {
    perso::regler_obsidian(o);
    crate::atelier::relire();
    crate::appliquer(crate::config());
}

pub(super) unsafe fn choisir_dossier(f: HWND, depart: &str) -> Option<String> {
    let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
    d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
    if !depart.is_empty() {
        if let Ok(i) = windows::Win32::UI::Shell::SHCreateItemFromParsingName(&HSTRING::from(depart), None) {
            let _ = d.SetFolder::<&windows::Win32::UI::Shell::IShellItem>(&i);
        }
    }
    d.Show(Some(f)).ok()?;
    let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
    let s = p.to_string().ok();
    CoTaskMemFree(Some(p.0 as _));
    s
}

/// L'option « J'utilise Obsidian » : le coffre et les dossiers choisis restent.
pub(super) fn activer_obsidian(actif: bool) {
    perso::regler_obsidian(perso::Obsidian { actif, ..perso::obsidian() });
    crate::changer_coffre();
}

/// Rend vrai s'il faut reconstruire la fenêtre.
pub(super) unsafe fn action(f: HWND, id: u8, valeur: usize) -> bool {
    match id {
        CHERCHER => chercher(f),
        TROUVES => {
            let t = RECHERCHE.lock().ok().and_then(|r| r.1.get(valeur).cloned());
            if let Some(t) = t {
                retenir_ville(&t);
            }
        }
        OUBLIER => {
            if let Ok(mut r) = RECHERCHE.lock() {
                *r = Default::default();
            }
            retenir(Lieu { agenda: lieu::actuel().agenda, ..Default::default() });
        }
        OBSIDIAN => {
            activer_obsidian(valeur != 0);
            // Relire les réglages écarte les pages qui ne sont plus proposées.
            crate::appliquer(crate::config::lire(&crate::config::ecrire(&crate::config())));
        }
        COFFRE => {
            let o = perso::obsidian();
            let Some(d) = choisir_dossier(f, &o.coffre) else { return false };
            if d != o.coffre {
                // Les dossiers de l'Atelier sont relatifs à l'ancien coffre.
                perso::regler_obsidian(perso::Obsidian { coffre: d, dossiers: Vec::new(), ..o });
                crate::changer_coffre();
                crate::atelier::relire();
                crate::appliquer(crate::config());
            }
        }
        AJOUTER => {
            let mut o = perso::obsidian();
            let Some(d) = choisir_dossier(f, &o.coffre) else { return false };
            match std::path::Path::new(&d).strip_prefix(&o.coffre) {
                Ok(r) if !r.as_os_str().is_empty() => {
                    o.dossiers = decouper(&format!("{};{}", o.dossiers.join(";"), r.display()));
                    regler_dossiers(o);
                }
                _ => {
                    MessageBoxW(Some(f), &HSTRING::from(tr("Choose a folder inside the vault.", "Choisir un dossier à l'intérieur du coffre.")), crate::nom::TITRE, MB_OK | MB_ICONINFORMATION);
                }
            }
        }
        RELIRE => {
            crate::relire_coffre();
            crate::atelier::relire();
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    #[test]
    fn dossiers_separes() {
        assert_eq!(super::decouper(" Mes projets ; Notes\\ ;; Notes"), ["Mes projets", "Notes"]);
        assert!(super::decouper(" ; ").is_empty());
    }
}
