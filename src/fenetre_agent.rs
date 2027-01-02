// Mon compagnon › « Ouvrir mon IA » : le seul endroit qui écrit ce que le double-clic ouvre (voir agent.rs).
use std::sync::Mutex;

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OPENFILENAMEW};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::super::{donnees, Champ, Mise, RECONSTRUIRE};
use super::saisie;
use crate::agent::{self, Application, Reglage, APPLICATION, DISCUSSION, OUTILS, RIEN, SITE, SITES, TERMINAL};
use crate::langue::tr;

/// Les identifiants de cette vue, à partir de 40.
pub(super) const PREMIER: u8 = 40;
const CHOIX: u8 = 40;
const QUEL_SITE: u8 = 41;
const ADRESSE: u8 = 42;
const APP: u8 = 43;
const APP_PARCOURIR: u8 = 44;
const OUTIL: u8 = 45;
const COMMANDE: u8 = 46;
const COMMANDE_PARCOURIR: u8 = 47;
const ARGUMENTS: u8 = 48;
const DOSSIER: u8 = 49;
const ESSAYER: u8 = 50;

/// Applications du menu Démarrer : pas encore cherchées, en cours, trouvées.
enum Liste {
    Vide,
    EnCours,
    Prete(Vec<Application>),
}
static LISTE: Mutex<Liste> = Mutex::new(Liste::Vide);

/// Dans un fil à part ; la fenêtre se reconstruit à la fin.
fn chercher(f: HWND) {
    let f = f.0 as isize;
    crate::commun::fil("agent", move || {
        let v = unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            agent::applications()
        };
        if let Ok(mut l) = LISTE.lock() {
            *l = Liste::Prete(v);
        }
        unsafe {
            let _ = PostMessageW(Some(HWND(f as *mut _)), RECONSTRUIRE, WPARAM(0), LPARAM(0));
        }
    });
}

pub(super) unsafe fn construire(m: &Mise, x: i32, mut y: i32, l: i32) -> i32 {
    let r = Reglage::charger();
    let id = Champ::Compagnon;
    let texte = |i: u8, t: &str, y: i32, l: i32| {
        m.champ(id(i), w!("EDIT"), t, WS_BORDER.0 | ES_AUTOHSCROLL as u32, x + 130, y - 3, l, 24);
    };

    m.intertitre(tr("Open my AI", "Ouvrir mon IA"), x, y, l);
    y += 24;
    y = m.paragraphe(tr("Double-click the companion, or use “Open my AI” in its menu or in the icon's menu.", "Double-clic sur le compagnon, ou « Ouvrir mon IA » dans son menu ou dans celui de l'icône."), x, y, l);
    let erreur = agent::erreur();
    if !erreur.is_empty() {
        y = m.paragraphe(&format!("⚠ {} {erreur}", tr("Nothing was opened.", "Rien n'a été ouvert.")), x, y, l);
    }
    y += 6;
    m.etiquette(tr("It opens", "Il ouvre"), x, y, 120);
    m.liste(
        id(CHOIX),
        &[
            tr("(not chosen yet)", "(pas encore choisi)"),
            tr("a website", "un site"),
            tr("an installed application", "une application installée"),
            tr("an agent in a terminal", "un agent en terminal"),
            tr("the built-in short question", "la question courte intégrée"),
        ],
        r.choix, x + 130, y, 260,
    );
    y += 38;

    match r.choix {
        SITE => {
            let mut noms: Vec<&str> = SITES.iter().map(|s| s.0).collect();
            noms.push(tr("Other address", "Autre adresse"));
            m.etiquette("Site", x, y, 120);
            m.liste(id(QUEL_SITE), &noms, r.site, x + 130, y, 260);
            y += 34;
            if r.site >= SITES.len() {
                m.etiquette(tr("Address (https)", "Adresse (https)"), x, y, 125);
                texte(ADRESSE, &r.adresse, y, l - 130);
                y += 34;
            }
            y = m.paragraphe(tr("Opened in your default browser.", "Ouvert dans votre navigateur par défaut."), x + 130, y, l - 130);
        }
        APPLICATION => {
            let mut liste = LISTE.lock().unwrap_or_else(|e| e.into_inner());
            if matches!(*liste, Liste::Vide) {
                *liste = Liste::EnCours;
                chercher(m.f);
            }
            let (mut noms, mut sel) = (vec![tr("(choose from the Start menu)", "(choisir dans le menu Démarrer)")], 0);
            match &*liste {
                Liste::Prete(v) => {
                    noms.extend(v.iter().map(|a| a.nom.as_str()));
                    sel = v.iter().position(|a| a.cible == r.app && a.arguments == r.app_arguments).map_or(0, |i| i + 1);
                }
                _ => noms[0] = tr("(looking in the Start menu…)", "(recherche dans le menu Démarrer…)"),
            }
            m.etiquette("Application", x, y, 120);
            m.liste(id(APP), &noms, sel, x + 130, y, 260);
            m.bouton(id(APP_PARCOURIR), tr("Browse…", "Parcourir…"), x + 400, y - 4, 110);
            y += 34;
            let choisie = if r.app.is_empty() { tr("No application chosen.", "Aucune application choisie.").to_string() } else { format!("{} {} ({})", tr("Chosen:", "Choisie :"), r.app_nom, r.app) };
            y = m.paragraphe(&choisie, x + 130, y, l - 130);
            y = m.paragraphe(tr("If it is already open, its window comes to the front.", "Si elle est déjà ouverte, sa fenêtre revient devant."), x + 130, y, l - 130);
        }
        TERMINAL => {
            let mut noms: Vec<String> = OUTILS
                .iter()
                .enumerate()
                .map(|(i, o)| format!("{} ({})", o.0, if agent::detecter(i).is_some() { tr("detected", "détecté") } else { tr("not found on this PC", "introuvable sur ce PC") }))
                .collect();
            noms.push(tr("Other command", "Autre commande").into());
            let noms: Vec<&str> = noms.iter().map(String::as_str).collect();
            m.etiquette("Agent", x, y, 120);
            m.liste(id(OUTIL), &noms, r.outil, x + 130, y, 300);
            y += 34;
            if r.outil >= OUTILS.len() {
                m.etiquette(tr("Program (.exe)", "Programme (.exe)"), x, y, 125);
                texte(COMMANDE, &r.commande, y, l - 250);
                m.bouton(id(COMMANDE_PARCOURIR), tr("Browse…", "Parcourir…"), x + l - 110, y - 4, 110);
                y += 32;
                m.etiquette("Arguments", x, y, 120);
                texte(ARGUMENTS, &r.arguments, y, l - 130);
                y += 34;
            }
            m.etiquette(tr("Working folder", "Dossier de travail"), x, y, 125);
            m.etiquette(&agent::dossier_de_depart(&r).to_string_lossy(), x + 130, y, l - 250);
            m.bouton(id(DOSSIER), tr("Choose…", "Choisir…"), x + l - 110, y - 4, 110);
            y += 36;
        }
        DISCUSSION => {
            let etat = if crate::ia::Reglage::charger().actif {
                tr("The connected AI is on: the question window opens.", "L'IA connectée est allumée : la fenêtre de question s'ouvre.")
            } else {
                tr("The connected AI is off. Turn it on under “Messages and AI”.", "L'IA connectée est éteinte. Allume-la dans « Messages et IA ».")
            };
            y = m.paragraphe(etat, x + 130, y, l - 130);
        }
        _ => {}
    }
    if r.choix != RIEN {
        m.bouton(id(ESSAYER), tr("Try it", "Essayer"), x + 130, y, 120);
        y += 42;
    }
    m.paragraphe(tr("Only this window can change what is opened: never a theme, a message or an AI's answer. The program is started directly, without a command interpreter, and never as administrator.", "Seule cette fenêtre peut changer ce qui s'ouvre : jamais un thème, un message ou une réponse d'IA. Le programme est lancé directement, sans interpréteur de commandes, et jamais en administrateur."), x, y, l) + 10
}

unsafe fn parcourir(f: HWND) -> Option<String> {
    let filtre: Vec<u16> = format!("{} (*.exe)\0*.exe\0\0", tr("Programs", "Programmes")).encode_utf16().collect();
    let mut chemin = [0u16; 1024];
    let mut o = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: f,
        lpstrFilter: PCWSTR(filtre.as_ptr()),
        lpstrFile: PWSTR(chemin.as_mut_ptr()),
        nMaxFile: chemin.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    GetOpenFileNameW(&mut o).as_bool().then(|| String::from_utf16_lossy(&chemin[..chemin.iter().position(|&c| c == 0).unwrap_or(0)]))
}

/// Un champ de saisie quitté est enregistré.
pub(super) unsafe fn quitter(id: u8) {
    let avant = Reglage::charger();
    let mut r = avant.clone();
    match id {
        ADRESSE => r.adresse = saisie(id),
        COMMANDE => r.commande = saisie(id),
        ARGUMENTS => r.arguments = saisie(id),
        _ => return,
    }
    if r != avant {
        r.garder_choix_utilisateur();
    }
}

/// Rend vrai s'il faut reconstruire la fenêtre.
pub(super) unsafe fn action(f: HWND, id: u8, valeur: usize) -> bool {
    let mut r = Reglage::charger();
    match id {
        CHOIX => r.choix = valeur.min(DISCUSSION),
        QUEL_SITE => r.site = valeur.min(SITES.len()),
        APP => {
            let liste = LISTE.lock().unwrap_or_else(|e| e.into_inner());
            let Liste::Prete(v) = &*liste else { return false };
            let Some(a) = valeur.checked_sub(1).and_then(|i| v.get(i)) else { return false };
            (r.app_nom, r.app, r.app_arguments) = (a.nom.clone(), a.cible.clone(), a.arguments.clone());
        }
        APP_PARCOURIR => {
            let Some(p) = parcourir(f) else { return false };
            r.app_nom = std::path::Path::new(&p).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            (r.app, r.app_arguments) = (p, String::new());
        }
        OUTIL => r.outil = valeur.min(OUTILS.len()),
        COMMANDE_PARCOURIR => {
            let Some(p) = parcourir(f) else { return false };
            r.commande = p;
        }
        DOSSIER => {
            let Some(d) = donnees::choisir_dossier(f, &agent::dossier_de_depart(&r).to_string_lossy()) else { return false };
            r.dossier = d;
        }
        ESSAYER => {
            crate::ouvrir_agent();
            return true;
        }
        _ => return false,
    }
    r.garder_choix_utilisateur();
    true
}
