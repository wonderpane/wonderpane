// Messages d'autres programmes : `--message "texte"` ou un petit JSON dans le dossier `messages\`.
// Le compagnon les apporte ; s'il est masqué, une notification Windows prend le relais.
// Texte brut, 200 caractères au plus, fréquence limitée. Aucun port réseau, rien n'est exécuté.
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{Shell_NotifyIconW, NIF_INFO, NIIF_INFO, NIIF_RESPECT_QUIET_TIME, NIIF_USER, NIM_MODIFY, NOTIFYICONDATAW};
use windows::Win32::UI::WindowsAndMessaging::HICON;

use crate::langue::{anglais, tr};
use crate::messager;

pub const MAX: usize = 200;
const TAILLE_MAX: u64 = 4096;
const ECART: Duration = Duration::from_secs(20);
const PAR_HEURE: usize = 30;
const EN_ATTENTE: usize = 5;
/// Un message plus vieux que ça (programme fermé entre-temps) n'intéresse plus.
const PERIME: Duration = Duration::from_secs(3600);

/// Une seule ligne de texte brut : ni caractères de contrôle, ni marques qui inversent le sens de lecture.
pub fn nettoyer(s: &str, max: usize) -> Option<String> {
    let propre: String = s
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|&c| !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}'))
        .collect();
    let mut t = propre.split(' ').filter(|m| !m.is_empty()).collect::<Vec<_>>().join(" ");
    if t.chars().count() > max {
        t = t.chars().take(max - 1).collect();
        t.push('…');
    }
    (!t.is_empty()).then_some(t)
}

/// `{"text": "…"}` (ou `"texte"`).
fn lire_json(octets: &[u8]) -> Option<String> {
    let octets = octets.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(octets);
    let v: serde_json::Value = serde_json::from_slice(octets).ok()?;
    nettoyer(v.get("text").or_else(|| v.get("texte"))?.as_str()?, MAX)
}

pub fn dossier() -> Option<PathBuf> {
    let d = crate::config::dossier()?.join("messages");
    let _ = std::fs::create_dir_all(&d);
    Some(d)
}

/// `--message` : déposer le texte pour la copie qui tourne. Écrit à côté puis renommé : jamais lu à moitié.
pub fn deposer(texte: &str) -> std::io::Result<()> {
    let (Some(d), Some(t)) = (dossier(), nettoyer(texte, MAX)) else { return Ok(()) };
    let nom = format!("{}-{}", SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis(), std::process::id());
    let tmp = d.join(format!("{nom}.tmp"));
    std::fs::write(&tmp, serde_json::json!({ "text": t }).to_string())?;
    std::fs::rename(tmp, d.join(format!("{nom}.json")))
}

/// Lit et retire les messages déposés. Un fichier illisible est mis de côté (`.refused`), pas effacé.
fn ramasser(d: &Path, file: &mut Attente) {
    let Ok(entrees) = std::fs::read_dir(d) else { return };
    // Les autres fichiers ne comptent pas : cinquante `.refused` ne doivent pas cacher un message.
    let messages = entrees.flatten().filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("json")) && e.file_type().is_ok_and(|t| t.is_file()));
    for e in messages.take(50) {
        let p = e.path();
        let Ok(m) = e.metadata() else { continue };
        let age = m.modified().ok().and_then(|t| t.elapsed().ok()).unwrap_or_default();
        let texte = (m.len() <= TAILLE_MAX).then(|| std::fs::read(&p).ok().and_then(|o| lire_json(&o))).flatten();
        match texte {
            Some(t) => {
                // Impossible à retirer : on ne le répète pas en boucle.
                if std::fs::remove_file(&p).is_ok() && age < PERIME {
                    file.ajouter(t);
                }
            }
            // Peut-être en cours d'écriture : on lui laisse deux secondes.
            None if age > Duration::from_secs(2) => {
                let _ = std::fs::rename(&p, p.with_extension("refused"));
            }
            None => {}
        }
    }
}

#[derive(Default)]
struct Attente {
    textes: VecDeque<String>,
    envois: VecDeque<Instant>,
}

impl Attente {
    /// Au-delà de cinq en attente, ou déjà demandé : ignoré.
    fn ajouter(&mut self, t: String) {
        if self.textes.len() < EN_ATTENTE && !self.textes.contains(&t) {
            self.textes.push_back(t);
        }
    }

    fn suivant(&mut self, maintenant: Instant) -> Option<String> {
        while self.envois.front().is_some_and(|t| maintenant.duration_since(*t) >= Duration::from_secs(3600)) {
            self.envois.pop_front();
        }
        if self.envois.len() >= PAR_HEURE || self.envois.back().is_some_and(|t| maintenant.duration_since(*t) < ECART) {
            return None;
        }
        let t = self.textes.pop_front()?;
        self.envois.push_back(maintenant);
        Some(t)
    }
}

static FILE: Mutex<Option<Attente>> = Mutex::new(None);

/// Bulle du compagnon, sinon notification Windows.
pub unsafe fn apporter(principale: HWND, texte: &str) {
    let a = messager::Alerte { cle: "message".into(), texte: texte.into(), panne: false, page: crate::config::AUCUNE };
    if messager::montrer(principale, &a) {
        crate::chat::sursaut();
    } else {
        notifier(principale, texte);
    }
}

/// Ce qu'un clic sur la notification à l'écran ouvre ; un message n'ouvre rien.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Clic {
    Rien,
    Maj,
    Notes,
}

/// La dernière notification partie de l'icône, tant qu'elle n'est ni cliquée ni passée.
static BULLE: Mutex<Option<(Clic, Instant)>> = Mutex::new(None);
/// Windows ne dit pas toujours qu'une notification est passée (heures calmes) : après ce temps, la place est libre.
const DUREE: Duration = Duration::from_secs(30);

fn recente(bulle: Option<(Clic, Instant)>, maintenant: Instant) -> Option<Clic> {
    bulle.filter(|b| maintenant.duration_since(b.1) < DUREE).map(|b| b.0)
}

fn a_l_ecran() -> Option<Clic> {
    recente(BULLE.lock().ok().and_then(|b| *b), Instant::now())
}

/// La notification affichée est cliquée ou passée : on l'oublie. Rend ce qu'un clic doit ouvrir.
pub fn bulle_finie() -> Clic {
    BULLE.lock().ok().and_then(|mut b| b.take()).map_or(Clic::Rien, |b| b.0)
}

/// La version qui vient d'être installée. L'appelant écarte les jeux, les pleins écrans et les fenêtres ouvertes.
pub unsafe fn annoncer_nouveautes(principale: HWND) {
    // Une annonce ne chasse pas une notification qu'on vient de montrer.
    if a_l_ecran().is_some() {
        return;
    }
    let (nom, v) = (crate::nom::NOM, crate::nouveaute::VERSION);
    let titre = if anglais() { format!("{nom} is now {v}") } else { format!("{nom} est passé en {v}") };
    bulle(principale, &titre, tr("Click to see what's new.", "Cliquez pour voir les nouveautés."), crate::make_icon().ok(), Clic::Notes);
    crate::nouveaute::dites();
}

/// Une nouvelle version, s'il faut l'annoncer. Mêmes précautions de l'appelant.
pub unsafe fn annoncer_maj(principale: HWND) {
    // Avant `a_signaler`, qui la note comme annoncée.
    if a_l_ecran().is_some() {
        return;
    }
    let Some(v) = crate::maj::a_signaler() else { return };
    let nom = crate::nom::NOM;
    let titre = if anglais() { format!("{nom} {v} is available") } else { format!("{nom} {v} est disponible") };
    bulle(principale, &titre, tr("Click to see what's new and update.", "Cliquez pour voir les nouveautés et mettre à jour."), crate::make_icon().ok(), Clic::Maj);
}

unsafe fn notifier(principale: HWND, texte: &str) {
    bulle(principale, crate::nom::NOM, texte, None, Clic::Rien);
}

/// Une notification Windows partant de l'icône ; `icone` remplace le « i » d'information.
unsafe fn bulle(principale: HWND, entete: &str, texte: &str, icone: Option<HICON>, clic: Clic) {
    if let Ok(mut b) = BULLE.lock() {
        *b = Some((clic, Instant::now()));
    }
    fn copier(vers: &mut [u16], s: &str) {
        let n = vers.len() - 1;
        for (d, c) in vers.iter_mut().zip(s.encode_utf16().take(n)) {
            *d = c;
        }
    }
    let mut nid = NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: principale, uID: 1, uFlags: NIF_INFO, ..Default::default() };
    let (mut titre, mut info) = ([0u16; 64], [0u16; 256]);
    copier(&mut titre, entete);
    copier(&mut info, texte);
    nid.szInfoTitle = titre;
    nid.szInfo = info;
    nid.dwInfoFlags = NIIF_INFO | NIIF_RESPECT_QUIET_TIME;
    if let Some(ic) = icone {
        nid.hBalloonIcon = ic;
        nid.dwInfoFlags = NIIF_USER | NIIF_RESPECT_QUIET_TIME;
    }
    let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
}

/// Toutes les deux secondes, sur la fenêtre principale.
pub unsafe fn relever(principale: HWND) {
    let Some(d) = dossier() else { return };
    let texte = FILE.lock().ok().and_then(|mut f| {
        let f = f.get_or_insert_with(Attente::default);
        ramasser(&d, f);
        // Une bulle à la fois ; une annonce à l'écran n'est pas remplacée.
        let annonce = a_l_ecran().is_some_and(|c| c != Clic::Rien);
        (!messager::affiche() && !crate::ia::en_cours() && !annonce).then(|| f.suivant(Instant::now())).flatten()
    });
    if let Some(t) = texte {
        apporter(principale, &t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texte_brut_et_court() {
        assert_eq!(nettoyer("  a\r\n\tb\u{202e}\u{7}  c ", MAX).as_deref(), Some("a b c"));
        assert_eq!(nettoyer(&"é".repeat(500), MAX).unwrap().chars().count(), MAX);
        assert_eq!(nettoyer(" \n ", MAX), None);
        assert_eq!(lire_json(b"\xEF\xBB\xBF{\"texte\":\"fini\"}").as_deref(), Some("fini"));
        assert_eq!(lire_json(b"{\"text\":12}"), None);
    }

    /// Un message n'est qu'un texte à afficher : une commande jointe est perdue, un message sans texte est refusé.
    #[test]
    fn une_commande_recue_est_refusee() {
        let c = br#"{"commande":"C:\\Windows\\System32\\calc.exe","command":"calc","choix":3,"agent":{"commande":"calc"}}"#;
        assert_eq!(lire_json(c), None);
        let c = br#"{"text":"fini","commande":"C:\\Windows\\System32\\calc.exe","choix":3}"#;
        assert_eq!(lire_json(c).as_deref(), Some("fini"));
        assert_eq!(lire_json(br#"{"text":"ok\nchoix=3\ncommande=calc.exe"}"#).as_deref(), Some("ok choix=3 commande=calc.exe"));
    }

    #[test]
    fn une_notification_n_occupe_pas_la_place_pour_toujours() {
        let t = Instant::now();
        assert_eq!(recente(Some((Clic::Notes, t)), t + Duration::from_secs(5)), Some(Clic::Notes));
        assert_eq!(recente(Some((Clic::Maj, t)), t + DUREE), None);
        assert_eq!(recente(None, t), None);
    }

    #[test]
    fn frequence_limitee() {
        let (mut f, t) = (Attente::default(), Instant::now());
        for i in 0..20 {
            f.ajouter(format!("{i}"));
        }
        assert_eq!(f.textes.len(), EN_ATTENTE);
        assert_eq!(f.suivant(t).as_deref(), Some("0"));
        assert!(f.suivant(t + Duration::from_secs(5)).is_none());
        assert_eq!(f.suivant(t + ECART).as_deref(), Some("1"));
    }

    #[test]
    fn dossier_des_messages() {
        let d = std::env::temp_dir().join(format!("messages-essai-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for i in 0..60 {
            std::fs::write(d.join(format!("0{i}.refused")), "x").unwrap();
        }
        std::fs::write(d.join("a.json"), "{\"text\":\"bonjour\"}").unwrap();
        std::fs::write(d.join("gros.json"), "x".repeat(9000)).unwrap();
        std::fs::write(d.join("autre.txt"), "intact").unwrap();
        let mut f = Attente::default();
        ramasser(&d, &mut f);
        assert_eq!(f.textes, ["bonjour"]);
        assert!(!d.join("a.json").exists() && d.join("autre.txt").exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
