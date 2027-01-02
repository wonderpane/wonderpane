// Rubrique « Mon compagnon » de la fenêtre de réglages : messages d'autres programmes et IA au choix.
// L'assistant de l'animal (copier-coller) reste construit par fenetre.rs, sous le troisième bouton.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{HWND, WPARAM};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::{h, lire, Champ, Mise};
use crate::accueil::nom_page;
use crate::compagnons;
use crate::config::{Config, MAX_ECRANS};
use crate::ia::{self, Reglage};
use crate::langue::tr;

#[path = "fenetre_agent.rs"]
mod agent;

pub static ANIMAL: AtomicBool = AtomicBool::new(false);
static AGENT: AtomicBool = AtomicBool::new(false);
static ETAT: Mutex<String> = Mutex::new(String::new());

const VUE_IA: u8 = 0;
const VUE_ANIMAL: u8 = 1;
const DOSSIER: u8 = 2;
const EXEMPLE: u8 = 3;
const ACTIVE: u8 = 4;
const SERVICE: u8 = 5;
const ADRESSE: u8 = 6;
const MODELE: u8 = 7;
const CLE: u8 = 8;
const GARDER: u8 = 9;
const OUBLIER: u8 = 10;
const PLAFOND: u8 = 11;
const HEURE: u8 = 12;
const METEO: u8 = 13;
const PC: u8 = 14;
const ENREGISTRER: u8 = 15;
const VOIR: u8 = 16;
const VUE_AGENT: u8 = 17;
const CHOIX: u8 = 18;
const IMPORTER: u8 = 19;
const RETIRER: u8 = 20;
const EXPORTER: u8 = 21;

/// Montrer « Ouvrir mon IA » à la prochaine construction.
pub(super) fn voir_agent() {
    ANIMAL.store(false, Ordering::Relaxed);
    AGENT.store(true, Ordering::Relaxed);
}

pub(super) fn agent_visible() -> bool {
    AGENT.load(Ordering::Relaxed)
}

pub(super) unsafe fn quitter(id: u8) {
    agent::quitter(id);
}

const EM_SETPASSWORDCHAR: u32 = 0xCC;

/// Construit la rubrique à partir de `y` ; rend le bas, et s'il faut enchaîner avec l'assistant de l'animal.
pub(super) unsafe fn construire(m: &Mise, c: &Config, x: i32, mut y: i32, l: i32) -> (i32, bool) {
    if crate::chat::disponible() {
        let ecrans = crate::accueil::ecrans();
        let plusieurs = ecrans.len() > 1;
        m.case(Champ::Chat, tr("Show the companion", "Afficher le compagnon"), c.chat, x, y, if plusieurs { 230 } else { l });
        if plusieurs {
            // Les numéros sont ceux du plan des écrans.
            let mut noms = vec![tr("Main screen", "Écran principal").to_string()];
            for (i, r) in ecrans.iter().take(MAX_ECRANS).enumerate() {
                noms.push(format!("{} · {} · {}×{}", i + 1, nom_page(c.ecrans[i].page), r.right - r.left, r.bottom - r.top));
            }
            let mut sel = crate::chat::ecran_choisi(c).map_or(0, |i| i + 1);
            if sel == 0 && c.chat_ecran > 0 {
                sel = noms.len();
                noms.push(tr("Unplugged screen (it will go back to it)", "Écran débranché (il y reviendra)").into());
            }
            let noms: Vec<&str> = noms.iter().map(String::as_str).collect();
            m.etiquette(tr("Screen", "Écran"), x + 240, y + 2, 56);
            m.liste(Champ::ChatEcran, &noms, sel, x + 300, y + 2, (l - 300).min(280));
        }
        y += 30;
        y = importes(m, x, y, l);
    }
    let animal = ANIMAL.load(Ordering::Relaxed);
    let ouvre = agent_visible();
    let vues = [
        (VUE_IA, tr("Messages and AI", "Messages et IA"), !animal && !ouvre),
        (VUE_AGENT, tr("Open my AI", "Ouvrir mon IA"), ouvre),
        (VUE_ANIMAL, tr("My pet (copy and paste)", "Mon animal (copier-coller)"), animal),
    ];
    let large = ((l + 4) / 3).min(224);
    for (i, (id, nom, choisie)) in vues.into_iter().enumerate() {
        let b = m.champ(Champ::Compagnon(id), w!("BUTTON"), nom, (BS_AUTOCHECKBOX | BS_PUSHLIKE) as u32, x + large * i as i32, y, large - 4, 28);
        SendMessageW(b, BM_SETCHECK, Some(WPARAM(usize::from(choisie))), None);
    }
    y += 40;
    if animal {
        return (y, true);
    }
    if ouvre {
        return (agent::construire(m, x, y, l), false);
    }
    let r = Reglage::charger();

    m.intertitre(tr("Messages from other programs", "Messages d'autres programmes"), x, y, l);
    y += 24;
    y = m.paragraphe(tr("The companion brings the text given by --message \"…\", or by a JSON file in the messages folder. If the companion is hidden, Windows shows a notification.", "Le compagnon apporte le texte donné par --message \"…\", ou par un fichier JSON dans le dossier messages. S'il est masqué, Windows affiche une notification."), x, y, l);
    m.bouton(Champ::Compagnon(DOSSIER), tr("Open the messages folder", "Ouvrir le dossier messages"), x, y, 220);
    m.bouton(Champ::Compagnon(EXEMPLE), tr("Example for a coding agent", "Exemple pour un agent de code"), x + 232, y, 220);
    y += 42;

    m.intertitre(tr("Connected AI (optional)", "IA connectée (facultative)"), x, y, l);
    y += 26;
    m.case(Champ::Compagnon(ACTIVE), tr("On: clicking the companion asks a short question", "Allumée : un clic sur le compagnon ouvre une question courte"), r.actif, x, y, l);
    y += 32;
    let noms: Vec<String> = ia::SERVICES.iter().map(|s| s.0.replace("(this PC)", tr("(this PC)", "(ce PC)")).replace("Other / Autre", tr("Other", "Autre"))).collect();
    let noms: Vec<&str> = noms.iter().map(String::as_str).collect();
    m.etiquette("Service", x, y, 100);
    m.liste(Champ::Compagnon(SERVICE), &noms, r.service, x + 110, y, 240);
    y += 34;
    let saisie = |id: u8, texte: &str, y: i32, l: i32| m.champ(Champ::Compagnon(id), w!("EDIT"), texte, WS_BORDER.0 | ES_AUTOHSCROLL as u32, x + 110, y - 3, l, 24);
    m.etiquette(tr("Address", "Adresse"), x, y, 100);
    saisie(ADRESSE, &r.adresse, y, l - 110);
    y += 30;
    m.etiquette(tr("Model", "Modèle"), x, y, 100);
    saisie(MODELE, &r.modele, y, 240);
    m.bouton(Champ::Compagnon(ENREGISTRER), tr("Save", "Enregistrer"), x + 362, y - 4, 120);
    y += 34;
    m.etiquette(tr("API key", "Clé d'API"), x, y, 100);
    let cle = saisie(CLE, "", y, 240);
    SendMessageW(cle, EM_SETPASSWORDCHAR, Some(WPARAM('●' as usize)), None);
    m.bouton(Champ::Compagnon(GARDER), tr("Save key", "Garder la clé"), x + 362, y - 4, 100);
    m.bouton(Champ::Compagnon(OUBLIER), tr("Forget it", "Oublier"), x + 468, y - 4, 80);
    y += 30;
    let gardee = ia::adresse(&r.adresse).is_ok_and(|a| ia::a_une_cle(&a));
    let etat = std::mem::take(&mut *ETAT.lock().unwrap_or_else(|e| e.into_inner()));
    let etat = if !etat.is_empty() {
        etat
    } else if gardee {
        tr("A key for this server is stored in Windows Credential Manager.", "Une clé pour ce serveur est dans le Gestionnaire d'identification de Windows.").into()
    } else {
        tr("No key stored for this server (not needed for an AI on this PC).", "Aucune clé gardée pour ce serveur (inutile pour une IA sur ce PC).").into()
    };
    m.etiquette(&etat, x + 110, y, l - 110);
    y += 30;
    let plafonds: Vec<String> = ia::PLAFONDS.iter().map(|n| n.to_string()).collect();
    let plafonds: Vec<&str> = plafonds.iter().map(String::as_str).collect();
    m.etiquette(tr("Daily limit", "Par jour"), x, y, 100);
    m.liste(Champ::Compagnon(PLAFOND), &plafonds, ia::PLAFONDS.iter().position(|&n| n >= r.plafond).unwrap_or(2), x + 110, y, 80);
    m.etiquette(tr("questions at most", "questions au plus"), x + 200, y, 200);
    y += 34;
    m.etiquette(tr("It may know:", "Elle peut connaître :"), x, y, 130);
    m.case(Champ::Compagnon(HEURE), tr("the time", "l'heure"), r.heure, x + 140, y, 100);
    m.case(Champ::Compagnon(METEO), tr("the weather", "la météo"), r.meteo, x + 250, y, 110);
    m.case(Champ::Compagnon(PC), tr("the PC's state", "l'état du PC"), r.pc, x + 370, y, 160);
    y += 30;
    y = m.paragraphe(tr("Sent, only when you ask: your question, the model name, a fixed instruction, and the items ticked above. Nothing else. The answer is only displayed: it cannot do anything.", "Envoyé, seulement à votre demande : votre question, le nom du modèle, une consigne fixe et les cases cochées ci-dessus. Rien d'autre. La réponse est seulement affichée : elle ne peut rien faire."), x, y, l);
    m.bouton(Champ::Compagnon(VOIR), tr("Show exactly what is sent", "Voir exactement ce qui part"), x, y, 220);
    (y + 46, false)
}

/// Les compagnons importés : lequel se montre, en ajouter un, le retirer, et partager le sien.
unsafe fn importes(m: &Mise, x: i32, mut y: i32, l: i32) -> i32 {
    let (liste, choisi, abime) = compagnons::etat();
    let libelles: Vec<String> = liste
        .iter()
        .enumerate()
        .map(|(i, c)| if abime && choisi == Some(i) { format!("{} ({})", c.1.nom(), tr("damaged", "abîmé")) } else { c.1.nom().into() })
        .collect();
    let mut noms = vec![tr("Original (the cat, or your pet)", "D'origine (le chat, ou votre animal)")];
    noms.extend(libelles.iter().map(String::as_str));
    let sel = choisi.map_or(0, |i| i + 1);
    m.etiquette(tr("Companion", "Compagnon"), x, y + 2, 100);
    m.liste(Champ::Compagnon(CHOIX), &noms, sel, x + 110, y + 2, 240);
    m.bouton(Champ::Compagnon(IMPORTER), tr("Import…", "Importer…"), x + 362, y - 3, 120);
    if sel > 0 {
        m.bouton(Champ::Compagnon(RETIRER), tr("Remove", "Retirer"), x + 488, y - 3, 90);
    }
    y += 32;
    y = m.paragraphe(tr("Import a companion someone gave you (.zip file): pictures only, never a program.", "Importez un compagnon qu'on vous a donné (fichier .zip) : des images seulement, jamais un programme."), x, y, l);
    if !compagnons::animaux().is_empty() {
        m.bouton(Champ::Compagnon(EXPORTER), tr("Export my pet", "Exporter mon animal"), x, y, 220);
        y += 34;
    }
    y + 8
}

/// Texte d'un champ de saisie de la rubrique.
unsafe fn saisie(id: u8) -> String {
    let Some(c) = lire(|e| e.champs.iter().find(|x| x.0 == Champ::Compagnon(id)).map(|x| x.1)) else { return String::new() };
    let mut t = [0u16; 2048];
    let n = GetWindowTextW(h(c), &mut t).max(0) as usize;
    String::from_utf16_lossy(&t[..n]).trim().to_string()
}

fn dire(s: &str) {
    if let Ok(mut e) = ETAT.lock() {
        *e = s.into();
    }
}

unsafe fn ouvrir(p: &std::path::Path) {
    ShellExecuteW(None, w!("open"), &HSTRING::from(p), None, None, SW_SHOWNORMAL);
}

/// L'exemple à copier, avec le chemin réel du programme. Aucun réglage d'un autre outil n'est modifié.
fn exemple(exe: &str) -> String {
    let exe = exe.replace('\\', "/");
    let intro = tr(
        "Be told when a coding agent has finished. Copy this yourself into the agent's settings; this program does not change them.\r\n\r\nClaude Code (~/.claude/settings.json):",
        "Être prévenu quand un agent de code a terminé. À copier vous-même dans ses réglages ; ce programme ne les modifie pas.\r\n\r\nClaude Code (~/.claude/settings.json) :",
    );
    let fini = tr("The agent has finished.", "L'agent a terminé.");
    let autre = tr("Any other tool: run this command when it is done.", "Tout autre outil : lancer cette commande à la fin.");
    format!(
        "{intro}\r\n\r\n{{\r\n  \"hooks\": {{\r\n    \"Stop\": [\r\n      {{ \"hooks\": [ {{ \"type\": \"command\", \"command\": \"\\\"{exe}\\\" --message \\\"{fini}\\\"\" }} ] }}\r\n    ]\r\n  }}\r\n}}\r\n\r\n{autre}\r\n\r\n\"{exe}\" --message \"{fini}\"\r\n"
    )
}

pub(super) unsafe fn action(f: HWND, id: u8, valeur: usize) -> bool {
    if id >= agent::PREMIER {
        return agent::action(f, id, valeur);
    }
    let mut r = Reglage::charger();
    let avant = r.clone();
    let mut reconstruire = false;
    match id {
        VUE_IA | VUE_ANIMAL | VUE_AGENT => {
            ANIMAL.store(id == VUE_ANIMAL, Ordering::Relaxed);
            AGENT.store(id == VUE_AGENT, Ordering::Relaxed);
            reconstruire = true;
        }
        CHOIX => {
            crate::partage::signaler(compagnons::montrer(valeur));
            reconstruire = true;
        }
        IMPORTER => reconstruire = crate::partage::importer_compagnon(f),
        RETIRER => reconstruire = crate::partage::retirer_compagnon(f),
        EXPORTER => crate::partage::exporter_compagnon(f),
        DOSSIER => {
            if let Some(d) = crate::message::dossier() {
                ouvrir(&d);
            }
        }
        EXEMPLE => {
            if let (Some(d), Ok(exe)) = (crate::config::dossier(), std::env::current_exe()) {
                let p = d.join(tr("agent-example.txt", "exemple-agent.txt"));
                if std::fs::write(&p, format!("\u{feff}{}", exemple(&exe.to_string_lossy()))).is_ok() {
                    ouvrir(&p);
                }
            }
        }
        ACTIVE => r.actif = valeur != 0,
        SERVICE => {
            r.service = valeur.min(ia::SERVICES.len() - 1);
            (r.adresse, r.modele) = (ia::SERVICES[r.service].1.into(), ia::SERVICES[r.service].2.into());
            reconstruire = true;
        }
        PLAFOND => r.plafond = ia::PLAFONDS[valeur.min(ia::PLAFONDS.len() - 1)],
        HEURE => r.heure = valeur != 0,
        METEO => r.meteo = valeur != 0,
        PC => r.pc = valeur != 0,
        ENREGISTRER | GARDER | OUBLIER => {
            (r.adresse, r.modele) = (saisie(ADRESSE), saisie(MODELE));
            match ia::adresse(&r.adresse) {
                Err(e) => dire(&e.texte()),
                Ok(a) if id == GARDER => {
                    if !ia::garder_cle(&a, &saisie(CLE)) {
                        dire(tr("This key could not be stored.", "Cette clé n'a pas pu être gardée."));
                    }
                }
                Ok(a) if id == OUBLIER => ia::oublier_cle(&a),
                Ok(_) => dire(tr("Saved.", "Enregistré.")),
            }
            reconstruire = true;
        }
        VOIR => {
            let contexte = ia::contexte(&r);
            let adresse = r.adresse.clone();
            let texte = format!(
                "POST {adresse}\n\n{}\n\n{}",
                ia::corps(&r, tr("(your question)", "(votre question)"), &contexte),
                tr("The API key, if any, goes in a header. Nothing else is sent.", "La clé d'API, s'il y en a une, part dans un en-tête. Rien d'autre n'est envoyé.")
            );
            MessageBoxW(Some(f), &HSTRING::from(texte), crate::nom::TITRE, MB_OK);
        }
        _ => {}
    }
    if r != avant {
        r.enregistrer();
    }
    reconstruire
}


#[cfg(test)]
mod tests {
    #[test]
    fn exemple_copiable() {
        let e = super::exemple(r"C:\Outils\Wonderpane.exe");
        let json = &e[e.find('{').unwrap()..=e.rfind('}').unwrap()];
        let v: serde_json::Value = serde_json::from_str(json).unwrap();
        let commande = v["hooks"]["Stop"][0]["hooks"][0]["command"].as_str().unwrap();
        assert!(commande.starts_with("\"C:/Outils/Wonderpane.exe\" --message "), "{commande}");
    }
}
