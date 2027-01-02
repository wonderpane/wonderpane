// L'IA au choix, éteinte par défaut. Rien n'est envoyé sans une question de l'utilisateur ; la réponse
// n'est que du texte affiché. Réglages dans `ia.ini`, clé dans le Gestionnaire d'identification de Windows.
// Deux formats : « Chat Completions » (compatible OpenAI) et l'API Messages de Claude.
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Security::Credentials::{CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::langue::{anglais, tr};

/// La réponse est arrivée.
pub const WM_REPONSE: u32 = WM_APP + 44;
const DELAI_MS: i32 = 60_000;
const CORPS_MAX: usize = 256 * 1024;
const REPONSE_MAX: usize = 500;
pub const QUESTION_MAX: usize = 300;

/// (nom, adresse, modèle proposé). Adresses reprises des documentations officielles (décembre 2026).
pub const SERVICES: [(&str, &str, &str); 8] = [
    ("OpenAI", "https://api.openai.com/v1/chat/completions", ""),
    ("Google Gemini", "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions", ""),
    ("Mistral", "https://api.mistral.ai/v1/chat/completions", ""),
    ("OpenRouter", "https://openrouter.ai/api/v1/chat/completions", ""),
    ("Ollama (this PC)", "http://localhost:11434/v1/chat/completions", ""),
    ("LM Studio (this PC)", "http://localhost:1234/v1/chat/completions", ""),
    ("Claude (Anthropic)", "https://api.anthropic.com/v1/messages", "claude-haiku-5-5"),
    ("Other / Autre", "", ""),
];
const OPENAI: usize = 0;
pub const CLAUDE: usize = 6;
pub const PLAFONDS: [u32; 5] = [5, 10, 20, 50, 100];

#[derive(Clone, PartialEq, Debug)]
pub struct Reglage {
    pub actif: bool,
    pub service: usize,
    pub adresse: String,
    pub modele: String,
    pub plafond: u32,
    pub heure: bool,
    pub meteo: bool,
    pub pc: bool,
    /// Jour des questions comptées (aaaammjj) et leur nombre.
    pub jour: u32,
    pub compte: u32,
}

impl Default for Reglage {
    fn default() -> Self {
        let s = SERVICES[4];
        Reglage { actif: false, service: 4, adresse: s.1.into(), modele: s.2.into(), plafond: 20, heure: false, meteo: false, pc: false, jour: 0, compte: 0 }
    }
}

impl Reglage {
    fn depuis(txt: &str) -> Reglage {
        let mut r = Reglage::default();
        for (k, v) in txt.lines().filter_map(|l| l.split_once('=')) {
            let (k, v) = (k.trim(), v.trim());
            let n: u32 = v.parse().unwrap_or(0);
            match k {
                "actif" => r.actif = n != 0,
                "service" => r.service = (n as usize).min(SERVICES.len() - 1),
                "adresse" => r.adresse = v.into(),
                "modele" => r.modele = v.into(),
                "plafond" => r.plafond = n.min(1000),
                "heure" => r.heure = n != 0,
                "meteo" => r.meteo = n != 0,
                "pc" => r.pc = n != 0,
                "jour" => r.jour = n,
                "compte" => r.compte = n,
                _ => {}
            }
        }
        r
    }

    fn texte(&self) -> String {
        let b = u8::from;
        format!(
            "actif={}\nservice={}\nadresse={}\nmodele={}\nplafond={}\nheure={}\nmeteo={}\npc={}\njour={}\ncompte={}\n",
            b(self.actif), self.service, self.adresse, self.modele, self.plafond, b(self.heure), b(self.meteo), b(self.pc), self.jour, self.compte
        )
    }

    pub fn charger() -> Reglage {
        crate::config::dossier().and_then(|d| std::fs::read_to_string(d.join("ia.ini")).ok()).map(|t| Reglage::depuis(&t)).unwrap_or_default()
    }

    pub fn enregistrer(&self) {
        if let Some(d) = crate::config::dossier() {
            let _ = crate::config::ecrire_fichier(&d.join("ia.ini"), &self.texte());
        }
    }

    /// Compte une question, dans la limite du plafond du jour.
    fn reserver(&mut self, jour: u32) -> bool {
        if self.jour != jour {
            (self.jour, self.compte) = (jour, 0);
        }
        let ok = self.compte < self.plafond;
        self.compte += u32::from(ok);
        ok
    }
}

#[derive(Debug, PartialEq)]
pub enum Erreur {
    Adresse,
    SansHttps,
    Cle,
    Statut(u32),
    Reseau,
    Reponse,
}

impl Erreur {
    pub fn texte(&self) -> String {
        match self {
            Erreur::Adresse => tr("The AI address is not valid.", "L'adresse de l'IA n'est pas valable.").into(),
            Erreur::SansHttps => tr("The address must start with https:// (http:// is only for this PC).", "L'adresse doit commencer par https:// (http:// est réservé à ce PC).").into(),
            Erreur::Cle => tr("The AI refused the key.", "L'IA a refusé la clé.").into(),
            Erreur::Statut(n) => format!("{} {n}. {}", tr("The AI answered with error", "L'IA a répondu par l'erreur"), tr("Check the model name.", "Vérifiez le nom du modèle.")),
            Erreur::Reseau => tr("The AI did not answer.", "L'IA n'a pas répondu.").into(),
            Erreur::Reponse => tr("The AI sent nothing readable.", "L'IA n'a rien renvoyé de lisible.").into(),
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Adresse {
    pub https: bool,
    pub hote: String,
    pub port: u16,
    pub chemin: String,
}

impl Adresse {
    pub fn locale(&self) -> bool {
        self.hote == "localhost" || self.hote == "[::1]" || self.hote.parse::<std::net::Ipv4Addr>().is_ok_and(|a| a.is_loopback())
    }
}

/// Lecture stricte : pas d'identifiant dans l'adresse, et `http://` seulement vers ce PC.
pub fn adresse(s: &str) -> Result<Adresse, Erreur> {
    let s = s.trim();
    if s.chars().any(|c| !c.is_ascii_graphic() || matches!(c, '@' | '\\' | '#')) {
        return Err(Erreur::Adresse);
    }
    let (https, reste) = match (s.strip_prefix("https://"), s.strip_prefix("http://")) {
        (Some(r), _) => (true, r),
        (_, Some(r)) => (false, r),
        _ => return Err(Erreur::Adresse),
    };
    let (autorite, chemin) = reste.find('/').map(|i| reste.split_at(i)).unwrap_or((reste, "/"));
    let coupe = match autorite.strip_prefix('[') {
        Some(_) => autorite.find(']').map(|i| i + 1).ok_or(Erreur::Adresse)?,
        None => autorite.find(':').unwrap_or(autorite.len()),
    };
    let (hote, port) = autorite.split_at(coupe);
    let port = match port.strip_prefix(':') {
        Some(p) => p.parse().map_err(|_| Erreur::Adresse)?,
        None if port.is_empty() => if https { 443 } else { 80 },
        None => return Err(Erreur::Adresse),
    };
    let hote = hote.to_ascii_lowercase();
    if hote.is_empty() || (!hote.starts_with('[') && hote.chars().any(|c| !(c.is_ascii_alphanumeric() || c == '.' || c == '-'))) {
        return Err(Erreur::Adresse);
    }
    let a = Adresse { https, hote, port, chemin: chemin.into() };
    if !a.https && !a.locale() {
        return Err(Erreur::SansHttps);
    }
    Ok(a)
}

// ---------------------------------------------------------------- la clé

/// Une clé par serveur : changer d'adresse n'envoie jamais la clé d'un service à un autre.
/// Un profil d'essai a ses propres entrées.
fn cible(a: &Adresse) -> HSTRING {
    let mut c = format!("{}.AI:{}:{}", crate::nom::NOM, a.hote, a.port);
    if let Some(p) = crate::config::profil() {
        c += &format!(":{}", p.to_string_lossy());
    }
    HSTRING::from(c)
}

fn ecrire_cle(nom: &HSTRING, cle: &str) -> bool {
    let mut utilisateur: Vec<u16> = "api-key\0".encode_utf16().collect();
    let c = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(nom.as_ptr() as *mut u16),
        UserName: PWSTR(utilisateur.as_mut_ptr()),
        CredentialBlobSize: cle.len() as u32,
        CredentialBlob: cle.as_ptr() as *mut u8,
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    unsafe { CredWriteW(&c, 0).is_ok() }
}

fn lire_cle(nom: &HSTRING) -> Option<String> {
    unsafe {
        let mut p: *mut CREDENTIALW = std::ptr::null_mut();
        CredReadW(nom, CRED_TYPE_GENERIC, None, &mut p).ok()?;
        let c = &*p;
        let v = (!c.CredentialBlob.is_null()).then(|| String::from_utf8_lossy(std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize)).into_owned());
        CredFree(p as *const c_void);
        v
    }
}

/// Une clé ne contient que des caractères visibles : rien qui puisse ajouter une ligne à la requête.
pub fn garder_cle(a: &Adresse, cle: &str) -> bool {
    let cle = cle.trim();
    !cle.is_empty() && cle.len() <= 2000 && cle.chars().all(|c| c.is_ascii_graphic()) && ecrire_cle(&cible(a), cle)
}

pub fn oublier_cle(a: &Adresse) {
    unsafe {
        let _ = CredDeleteW(&cible(a), CRED_TYPE_GENERIC, None);
    }
}

pub fn a_une_cle(a: &Adresse) -> bool {
    lire_cle(&cible(a)).is_some()
}

// ---------------------------------------------------------------- ce qui est envoyé

/// La consigne, plus les seules informations cochées.
pub fn consigne(contexte: &str) -> String {
    let langue = if anglais() { "English" } else { "French" };
    let mut s = format!("You are a small companion living on a desktop wallpaper. Answer in {langue}, in plain text, in at most two short sentences.");
    if !contexte.is_empty() {
        s += "\n";
        s += contexte;
    }
    s
}

pub fn corps(r: &Reglage, question: &str, contexte: &str) -> String {
    let (consigne, modele) = (consigne(contexte), r.modele.trim());
    let v = if r.service == CLAUDE {
        serde_json::json!({ "model": modele, "max_tokens": 2000, "system": consigne, "messages": [{ "role": "user", "content": question }] })
    } else {
        let mut v = serde_json::json!({ "model": modele, "messages": [{ "role": "system", "content": consigne }, { "role": "user", "content": question }] });
        // OpenAI a remplacé `max_tokens`, que les autres attendent encore.
        v[if r.service == OPENAI { "max_completion_tokens" } else { "max_tokens" }] = 2000.into();
        v
    };
    v.to_string()
}

/// Ce que les cases cochées ajoutent. Mesure le processeur pendant 200 ms : à appeler hors du fil d'affichage.
pub fn contexte(r: &Reglage) -> String {
    let mut v = Vec::new();
    if r.heure {
        let t = crate::heure_locale();
        v.push(format!("Local date and time: {:04}-{:02}-{:02} {:02}:{:02}.", t.year, t.month, t.day, t.hour, t.minute));
    }
    if let Some(t) = crate::meteo::actuel().filter(|_| r.meteo) {
        v.push(format!("Weather: WMO code {}, cloud cover {:.0} %, {}.", t.code, t.nuages * 100.0, if t.jour { "day" } else { "night" }));
    }
    if r.pc {
        v.push(etat_pc());
    }
    v.join("\n")
}

fn temps_processeur() -> (u64, u64) {
    let (mut inactif, mut noyau, mut util) = Default::default();
    let _ = unsafe { GetSystemTimes(Some(&mut inactif), Some(&mut noyau), Some(&mut util)) };
    let n = |f: windows::Win32::Foundation::FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    (n(inactif), n(noyau) + n(util))
}

fn etat_pc() -> String {
    let avant = temps_processeur();
    std::thread::sleep(std::time::Duration::from_millis(200));
    let apres = temps_processeur();
    let total = apres.1.saturating_sub(avant.1).max(1);
    let cpu = 100 - (100 * apres.0.saturating_sub(avant.0) / total).min(100);
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let _ = unsafe { GlobalMemoryStatusEx(&mut m) };
    let mut libre = 0u64;
    let _ = unsafe { GetDiskFreeSpaceExW(w!("C:\\"), None, None, Some(&mut libre)) };
    format!("This PC: processor {cpu} % busy, memory {} % used, {} GB free on drive C.", m.dwMemoryLoad, libre >> 30)
}

// ---------------------------------------------------------------- l'échange

/// POST sans redirection (la clé ne part qu'au serveur choisi).
fn poster(a: &Adresse, entetes: &str, corps: &str, delai_ms: i32) -> Result<(u32, Vec<u8>), Erreur> {
    struct Poignee(*mut c_void);
    impl Drop for Poignee {
        fn drop(&mut self) {
            if !self.0.is_null() {
                let _ = unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }
    let ok = |p: *mut c_void| if p.is_null() { Err(Erreur::Reseau) } else { Ok(Poignee(p)) };
    unsafe {
        let acces = if a.locale() { WINHTTP_ACCESS_TYPE_NO_PROXY } else { WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY };
        let ua = HSTRING::from(crate::nom::NOM);
        let session = ok(WinHttpOpen(&ua, acces, PCWSTR::null(), PCWSTR::null(), 0))?;
        let _ = WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, delai_ms);
        let connexion = ok(WinHttpConnect(session.0, &HSTRING::from(a.hote.as_str()), a.port, 0))?;
        let drapeaux = if a.https { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let req = ok(WinHttpOpenRequest(connexion.0, w!("POST"), &HSTRING::from(a.chemin.as_str()), PCWSTR::null(), PCWSTR::null(), std::ptr::null_mut(), drapeaux))?;
        WinHttpSetOption(Some(req.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&(WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_COOKIES).to_le_bytes())).map_err(|_| Erreur::Reseau)?;
        // L'attente des en-têtes a son propre délai (90 s par défaut).
        WinHttpSetOption(Some(req.0), WINHTTP_OPTION_RECEIVE_RESPONSE_TIMEOUT, Some(&delai_ms.to_le_bytes())).map_err(|_| Erreur::Reseau)?;
        let entetes: Vec<u16> = entetes.encode_utf16().collect();
        WinHttpSendRequest(req.0, Some(&entetes), Some(corps.as_ptr() as *const c_void), corps.len() as u32, corps.len() as u32, 0).map_err(|_| Erreur::Reseau)?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut()).map_err(|_| Erreur::Reseau)?;
        let (mut statut, mut l) = (0u32, 4u32);
        WinHttpQueryHeaders(req.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut statut as *mut u32 as *mut c_void), &mut l, std::ptr::null_mut())
            .map_err(|_| Erreur::Reseau)?;
        let mut recu = Vec::new();
        let mut bloc = [0u8; 8192];
        loop {
            let mut lu = 0u32;
            WinHttpReadData(req.0, bloc.as_mut_ptr() as *mut c_void, bloc.len() as u32, &mut lu).map_err(|_| Erreur::Reseau)?;
            if lu == 0 {
                return Ok((statut, recu));
            }
            if recu.len() + lu as usize > CORPS_MAX {
                return Err(Erreur::Reponse);
            }
            recu.extend_from_slice(&bloc[..lu as usize]);
        }
    }
}

/// Le texte de la réponse, et rien d'autre.
fn extraire(claude: bool, octets: &[u8]) -> Option<String> {
    let v: serde_json::Value = serde_json::from_slice(octets).ok()?;
    let texte = if claude {
        v.get("content")?.as_array()?.iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join(" ")
    } else {
        v.get("choices")?.get(0)?.get("message")?.get("content")?.as_str()?.to_string()
    };
    // Certains modèles locaux mettent leur réflexion dans la réponse.
    let texte = texte.rsplit("</think>").next().unwrap_or_default();
    crate::message::nettoyer(texte, REPONSE_MAX)
}

pub fn demander(r: &Reglage, cle: Option<&str>, question: &str, contexte: &str, delai_ms: i32) -> Result<String, Erreur> {
    let a = adresse(&r.adresse)?;
    let claude = r.service == CLAUDE;
    let mut entetes = String::from("Content-Type: application/json");
    match cle {
        Some(k) if claude => entetes += &format!("\r\nx-api-key: {k}"),
        Some(k) => entetes += &format!("\r\nAuthorization: Bearer {k}"),
        None => {}
    }
    if claude {
        entetes += "\r\nanthropic-version: 2023-06-01";
    }
    let (statut, recu) = poster(&a, &entetes, &corps(r, question, contexte), delai_ms)?;
    match statut {
        200 => extraire(claude, &recu).ok_or(Erreur::Reponse),
        401 | 403 => Err(Erreur::Cle),
        n => Err(Erreur::Statut(n)),
    }
}

static EN_COURS: AtomicBool = AtomicBool::new(false);
static REPONSE: Mutex<Option<String>> = Mutex::new(None);

pub fn en_cours() -> bool {
    EN_COURS.load(Ordering::SeqCst)
}

pub fn reponse() -> Option<String> {
    REPONSE.lock().ok().and_then(|mut r| r.take())
}

/// Une question de l'utilisateur. Rend le texte à montrer tout de suite ; la réponse suit par `WM_REPONSE`.
pub fn lancer(question: String, principale: HWND) -> String {
    let mut r = Reglage::charger();
    let t = crate::heure_locale();
    if let Err(e) = adresse(&r.adresse) {
        return e.texte();
    }
    if r.modele.trim().is_empty() {
        return tr("Choose a model in the settings first.", "Choisissez d'abord un modèle dans les réglages.").into();
    }
    if EN_COURS.swap(true, Ordering::SeqCst) {
        return tr("One question at a time.", "Une question à la fois.").into();
    }
    if !r.reserver(u32::from(t.year) * 10000 + u32::from(t.month) * 100 + u32::from(t.day)) {
        EN_COURS.store(false, Ordering::SeqCst);
        return tr("That's enough questions for today.", "Assez de questions pour aujourd'hui.").into();
    }
    r.enregistrer();
    let principale = principale.0 as isize;
    crate::commun::fil("ia", move || {
        let cle = adresse(&r.adresse).ok().and_then(|a| lire_cle(&cible(&a)));
        let texte = demander(&r, cle.as_deref(), &question, &contexte(&r), DELAI_MS).unwrap_or_else(|e| e.texte());
        if let Ok(mut x) = REPONSE.lock() {
            *x = Some(texte);
        }
        EN_COURS.store(false, Ordering::SeqCst);
        let _ = unsafe { PostMessageW(Some(HWND(principale as *mut c_void)), WM_REPONSE, WPARAM(0), LPARAM(0)) };
    });
    tr("Let me think…", "Je réfléchis…").into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::time::Duration;

    /// Faux serveur local : une requête, une réponse. Rend son adresse et ce qu'il a reçu.
    fn serveur(statut: &'static str, corps: &'static str, attente_ms: u64) -> (String, mpsc::Receiver<String>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}/v1/chat/completions", l.local_addr().unwrap().port());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let (mut recu, mut bloc) = (Vec::new(), [0u8; 4096]);
            loop {
                let n = s.read(&mut bloc).unwrap_or(0);
                recu.extend_from_slice(&bloc[..n]);
                let t = String::from_utf8_lossy(&recu);
                let complet = t.split_once("\r\n\r\n").is_some_and(|(e, c)| {
                    let taille = e.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok()));
                    c.len() >= taille.unwrap_or(0)
                });
                if complet || n == 0 {
                    break;
                }
            }
            let _ = tx.send(String::from_utf8_lossy(&recu).into_owned());
            std::thread::sleep(Duration::from_millis(attente_ms));
            let _ = write!(s, "HTTP/1.1 {statut}\r\nContent-Type: application/json\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{corps}", corps.len());
        });
        (url, rx)
    }

    fn reglage(adresse: String, service: usize) -> Reglage {
        Reglage { adresse, service, modele: "essai".into(), ..Default::default() }
    }

    const OK: &str = r#"{"choices":[{"message":{"content":"<think>hm</think>Bonjour\n<b>toi</b>"}}]}"#;

    #[test]
    fn reponse_normale() {
        let (url, rx) = serveur("200 OK", OK, 0);
        let r = demander(&reglage(url, 7), Some("fausse-cle"), "Ça va ?", "", 5000);
        assert_eq!(r, Ok("Bonjour <b>toi</b>".into()));
        let recu = rx.recv().unwrap();
        assert!(recu.starts_with("POST /v1/chat/completions "));
        assert!(recu.contains("Authorization: Bearer fausse-cle") && recu.contains("Ça va ?") && recu.contains("\"max_tokens\""));
    }

    #[test]
    fn format_claude() {
        let (url, rx) = serveur("200 OK", r#"{"content":[{"type":"thinking","thinking":""},{"type":"text","text":"Salut."}]}"#, 0);
        assert_eq!(demander(&reglage(url, CLAUDE), Some("fausse-cle"), "?", "", 5000), Ok("Salut.".into()));
        let recu = rx.recv().unwrap();
        assert!(recu.contains("x-api-key: fausse-cle") && recu.contains("anthropic-version: 2023-06-01") && !recu.contains("Authorization"));
    }

    #[test]
    fn lente_erreur_cle_refusee_redirection_illisible() {
        let essai = |statut, corps, attente, delai| demander(&reglage(serveur(statut, corps, attente).0, 7), None, "?", "", delai);
        assert_eq!(essai("200 OK", OK, 200, 5000), Ok("Bonjour <b>toi</b>".into()));
        // Les délais de WinHTTP sont grossiers (quelques secondes) : marge large.
        assert_eq!(essai("200 OK", OK, 12_000, 1000), Err(Erreur::Reseau));
        assert_eq!(essai("500 Internal Server Error", "{}", 0, 5000), Err(Erreur::Statut(500)));
        assert_eq!(essai("401 Unauthorized", "{}", 0, 5000), Err(Erreur::Cle));
        assert_eq!(essai("307 Temporary Redirect", "", 0, 5000), Err(Erreur::Statut(307)));
        assert_eq!(essai("200 OK", "pas du json", 0, 5000), Err(Erreur::Reponse));
    }

    #[test]
    fn https_sauf_ce_pc() {
        assert!(adresse("https://api.openai.com/v1/chat/completions").is_ok_and(|a| a.port == 443 && !a.locale()));
        for ok in ["http://localhost:11434/v1", "http://127.0.0.1:1234", "http://[::1]:80/x"] {
            assert!(adresse(ok).is_ok_and(|a| a.locale()), "{ok}");
        }
        for non in ["http://example.com/v1", "http://10.0.0.2/v1", "http://localhost.example.com/", "http://127.0.0.1.example.com/"] {
            assert_eq!(adresse(non), Err(Erreur::SansHttps), "{non}");
        }
        for non in ["http://localhost@example.com/", "ftp://x", "https://", "https://a b/", "https://x:99999/"] {
            assert_eq!(adresse(non), Err(Erreur::Adresse), "{non}");
        }
        for s in SERVICES.iter().filter(|s| !s.1.is_empty()) {
            assert!(adresse(s.1).is_ok(), "{}", s.0);
        }
    }

    #[test]
    fn eteinte_par_defaut_plafond_et_aller_retour() {
        let mut r = Reglage::default();
        assert!(!r.actif && !r.heure && !r.meteo && !r.pc);
        r.plafond = 2;
        assert!(r.reserver(1) && r.reserver(1) && !r.reserver(1));
        assert!(r.reserver(2));
        assert_eq!(Reglage::depuis(&r.texte()), r);
    }

    /// Une fausse clé, sous un nom d'essai, retirée aussitôt.
    #[test]
    #[ignore]
    fn gestionnaire_d_identification() {
        let nom = HSTRING::from(format!("Essai.AI:{}", std::process::id()));
        assert!(ecrire_cle(&nom, "fausse-cle-d-essai"));
        assert_eq!(lire_cle(&nom).as_deref(), Some("fausse-cle-d-essai"));
        unsafe { CredDeleteW(&nom, CRED_TYPE_GENERIC, None).unwrap() };
        assert_eq!(lire_cle(&nom), None);
    }
}
