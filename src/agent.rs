// « Ouvrir mon IA » : double-clic sur le compagnon, son menu, ou celui de l'icône.
// Un site, une application installée, un agent en terminal, ou la question intégrée. Choix dans `agent.ini`,
// écrit par la seule fenêtre de réglages (fenetre_agent.rs) : ni thème, ni import, ni message, ni réponse d'IA.
// Exécutable et arguments séparés, sans interpréteur de commandes, jamais en administrateur.
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use windows::core::{w, Interface, BOOL, GUID, HSTRING, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::langue::tr;

/// À la fenêtre principale : 0 = ouvrir, 1 = l'ouverture a échoué, montrer pourquoi dans les réglages.
/// Aucune commande ne voyage dans ce message.
pub const WM_AGENT: u32 = WM_APP + 45;

pub const SITES: [(&str, &str); 5] = [
    ("ChatGPT", "https://chatgpt.com/"),
    ("Claude", "https://claude.ai/"),
    ("Google Gemini", "https://gemini.google.com/"),
    ("Mistral", "https://chat.mistral.ai/"),
    ("Microsoft Copilot", "https://copilot.microsoft.com/"),
];

/// (nom affiché, commande, paquet npm). Après le dernier : commande libre.
pub const OUTILS: [(&str, &str, &str); 3] = [
    ("Claude Code", "claude", "@anthropic-ai/claude-code"),
    ("Codex CLI", "codex", "@openai/codex"),
    ("Gemini CLI", "gemini", "@google/gemini-cli"),
];

pub const RIEN: usize = 0;
pub const SITE: usize = 1;
pub const APPLICATION: usize = 2;
pub const TERMINAL: usize = 3;
pub const DISCUSSION: usize = 4;

#[link(name = "kernel32")]
extern "system" {
    fn GetApplicationUserModelId(processus: HANDLE, longueur: *mut u32, nom: *mut u16) -> i32;
    fn AttachConsole(pid: u32) -> BOOL;
    fn FreeConsole() -> BOOL;
    fn GetConsoleWindow() -> HWND;
}

// ---------------------------------------------------------------- le choix

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Reglage {
    pub choix: usize,
    /// Rang dans `SITES` ; au-delà : `adresse`.
    pub site: usize,
    pub adresse: String,
    /// Nom affiché, puis exécutable (chemin complet) ou identifiant d'application Windows (avec un « ! »).
    pub app_nom: String,
    pub app: String,
    pub app_arguments: String,
    /// Rang dans `OUTILS` ; au-delà : `commande` et `arguments`.
    pub outil: usize,
    pub commande: String,
    pub arguments: String,
    pub dossier: String,
}

impl Reglage {
    fn depuis(txt: &str) -> Reglage {
        let mut r = Reglage::default();
        for (k, v) in txt.lines().filter_map(|l| l.split_once('=')) {
            let v = v.trim();
            let n: usize = v.parse().unwrap_or(0);
            match k.trim() {
                "choix" => r.choix = if n <= DISCUSSION { n } else { RIEN },
                "site" => r.site = n.min(SITES.len()),
                "adresse" => r.adresse = v.into(),
                "app_nom" => r.app_nom = v.into(),
                "app" => r.app = v.into(),
                "app_arguments" => r.app_arguments = v.into(),
                "outil" => r.outil = n.min(OUTILS.len()),
                "commande" => r.commande = v.into(),
                "arguments" => r.arguments = v.into(),
                "dossier" => r.dossier = v.into(),
                _ => {}
            }
        }
        r
    }

    fn texte(&self) -> String {
        // Une valeur ne peut pas ajouter de ligne.
        let p = |s: &str| s.chars().filter(|c| !c.is_control()).collect::<String>();
        format!(
            "choix={}\nsite={}\nadresse={}\napp_nom={}\napp={}\napp_arguments={}\noutil={}\ncommande={}\narguments={}\ndossier={}\n",
            self.choix, self.site, p(&self.adresse), p(&self.app_nom), p(&self.app), p(&self.app_arguments), self.outil, p(&self.commande), p(&self.arguments), p(&self.dossier)
        )
    }

    pub fn charger() -> Reglage {
        crate::config::dossier().and_then(|d| std::fs::read_to_string(d.join("agent.ini")).ok()).map(|t| Reglage::depuis(&t)).unwrap_or_default()
    }

    /// Réservé à la fenêtre de réglages (un test y veille).
    pub fn garder_choix_utilisateur(&self) {
        if let Some(d) = crate::config::dossier() {
            let _ = crate::config::ecrire_fichier(&d.join("agent.ini"), &self.texte());
        }
    }
}

// ---------------------------------------------------------------- ce qu'il faut ouvrir

#[derive(Debug, PartialEq)]
enum Cible {
    Site(String),
    /// Application Windows empaquetée, par son identifiant.
    Paquet(String),
    Programme { exe: PathBuf, arguments: Vec<String>, dossier: PathBuf, terminal: bool },
    Discussion,
}

/// Un alias d'application (WindowsApps) existe sans pouvoir être lu : `is_file` dirait non.
fn present(p: &Path) -> bool {
    p.is_file() || std::fs::symlink_metadata(p).is_ok_and(|m| !m.is_dir())
}

fn dossiers_path() -> Vec<PathBuf> {
    std::env::var_os("PATH").map(|p| std::env::split_paths(&p).filter(|d| d.is_absolute()).collect()).unwrap_or_default()
}

/// Un programme, et lui seul : les scripts et les interpréteurs passeraient la ligne à un autre lecteur.
fn admis(exe: &Path) -> bool {
    let nom = exe.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let interdits = ["cmd", "powershell", "powershell_ise", "pwsh", "wscript", "cscript", "mshta", "rundll32", "regsvr32", "runas"];
    nom.strip_suffix(".exe").is_some_and(|n| !interdits.contains(&n))
}

fn executable(s: &str) -> Result<PathBuf, String> {
    let s = s.trim().trim_matches('"');
    if s.is_empty() {
        return Err(tr("No program has been chosen.", "Aucun programme n'est choisi.").into());
    }
    let mut p = PathBuf::from(s);
    if !p.is_absolute() {
        if s.contains(['\\', '/', ':']) {
            return Err(format!("{} {s}", tr("Give the full path of the program:", "Donnez le chemin complet du programme :")));
        }
        let nom = if s.to_lowercase().ends_with(".exe") { s.to_string() } else { format!("{s}.exe") };
        p = dossiers_path().into_iter().map(|d| d.join(&nom)).find(|p| present(p)).ok_or_else(|| format!("{} {s}", tr("This program is not on this PC:", "Ce programme n'est pas sur ce PC :")))?;
    }
    if !admis(&p) {
        return Err(format!("{} {}", tr("Choose the program itself (.exe), not a script or a command interpreter:", "Choisissez le programme lui-même (.exe), pas un script ni un interpréteur de commandes :"), p.display()));
    }
    if !present(&p) {
        return Err(format!("{} {}", tr("This program is no longer there:", "Ce programme n'est plus là :"), p.display()));
    }
    Ok(p)
}

/// Le découpage de Windows, sans interpréteur : ni variable, ni `&`, ni redirection.
fn decouper(arguments: &str) -> Vec<String> {
    if arguments.trim().is_empty() {
        return Vec::new();
    }
    let (ligne, mut n) = (HSTRING::from(format!("x {arguments}")), 0);
    unsafe {
        let v = CommandLineToArgvW(&ligne, &mut n);
        if v.is_null() {
            return Vec::new();
        }
        let r = (1..n as usize).filter_map(|i| (*v.add(i)).to_string().ok()).collect();
        let _ = LocalFree(Some(HLOCAL(v as *mut c_void)));
        r
    }
}

/// L'inverse : un argument reste un seul argument, quels que soient ses guillemets.
fn citer(a: &str) -> String {
    if !a.is_empty() && !a.contains([' ', '\t', '"']) {
        return a.into();
    }
    let (mut r, mut barres) = (String::from("\""), 0);
    for c in a.chars() {
        if c == '\\' {
            barres += 1;
            continue;
        }
        r.extend(std::iter::repeat_n('\\', if c == '"' { barres * 2 + 1 } else { barres }));
        barres = 0;
        r.push(c);
    }
    r.extend(std::iter::repeat_n('\\', barres * 2));
    r.push('"');
    r
}

/// L'agent en terminal, seulement s'il est vraiment là : un `.exe`, ou un paquet npm lancé par `node.exe`
/// (son raccourci `.cmd` passerait par un interpréteur).
fn trouver(commande: &str, paquet: &str, dossiers: &[PathBuf]) -> Option<(PathBuf, Vec<String>)> {
    let exe = format!("{commande}.exe");
    if let Some(p) = dossiers.iter().map(|d| d.join(&exe)).find(|p| present(p)) {
        return Some((p, Vec::new()));
    }
    dossiers.iter().filter(|d| d.join(format!("{commande}.cmd")).is_file()).find_map(|d| {
        let racine = paquet.split('/').fold(d.join("node_modules"), |r, m| r.join(m));
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(racine.join("package.json")).ok()?).ok()?;
        let bin = v.get("bin")?;
        let bin = bin.as_str().or_else(|| bin.get(commande)?.as_str())?;
        let entree = bin.split('/').filter(|m| *m != ".").fold(racine, |r, m| r.join(m));
        if !entree.is_file() {
            return None;
        }
        if entree.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
            return Some((entree, Vec::new()));
        }
        let node = std::iter::once(d).chain(dossiers).map(|d| d.join("node.exe")).find(|p| p.is_file())?;
        Some((node, vec![entree.to_string_lossy().into_owned()]))
    })
}

pub fn detecter(outil: usize) -> Option<(PathBuf, Vec<String>)> {
    let o = OUTILS.get(outil)?;
    let mut d = dossiers_path();
    d.extend(std::env::var_os("USERPROFILE").map(|p| Path::new(&p).join(".local").join("bin")));
    d.extend(std::env::var_os("APPDATA").map(|p| Path::new(&p).join("npm")));
    trouver(o.1, o.2, &d)
}

pub fn dossier_de_depart(r: &Reglage) -> PathBuf {
    if r.dossier.is_empty() { std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default() } else { PathBuf::from(&r.dossier) }
}

fn preparer(r: &Reglage) -> Result<Cible, String> {
    match r.choix {
        SITE => {
            let a = SITES.get(r.site).map(|s| s.1).unwrap_or(&r.adresse);
            // Même lecture stricte que pour l'IA connectée : HTTPS, ou une page de ce PC.
            crate::ia::adresse(a).map_err(|_| tr("The site address must start with https:// (http:// is only for this PC).", "L'adresse du site doit commencer par https:// (http:// est réservé à ce PC).").to_string())?;
            Ok(Cible::Site(a.trim().into()))
        }
        APPLICATION if r.app.contains('!') && !r.app.contains(['\\', '/', ':']) => Ok(Cible::Paquet(r.app.clone())),
        APPLICATION => {
            let exe = executable(&r.app)?;
            let dossier = exe.parent().map(Path::to_path_buf).unwrap_or_default();
            Ok(Cible::Programme { exe, arguments: decouper(&r.app_arguments), dossier, terminal: false })
        }
        TERMINAL => {
            let (exe, arguments) = match OUTILS.get(r.outil) {
                Some(o) => detecter(r.outil).ok_or_else(|| format!("{} {}", tr("Not found on this PC:", "Introuvable sur ce PC :"), o.0))?,
                None => (executable(&r.commande)?, decouper(&r.arguments)),
            };
            let dossier = dossier_de_depart(r);
            if !dossier.is_absolute() || !dossier.is_dir() {
                return Err(format!("{} {}", tr("The working folder is no longer there:", "Le dossier de travail n'est plus là :"), dossier.display()));
            }
            Ok(Cible::Programme { exe, arguments, dossier, terminal: true })
        }
        DISCUSSION => Ok(Cible::Discussion),
        _ => Err(String::new()),
    }
}

// ---------------------------------------------------------------- ouvrir

static ERREUR: Mutex<String> = Mutex::new(String::new());
static EN_COURS: AtomicBool = AtomicBool::new(false);
/// Le dernier agent en terminal : poignée du processus, numéro, ligne de commande.
static SESSION: Mutex<Option<(isize, u32, String)>> = Mutex::new(None);

/// Pourquoi la dernière ouverture a échoué (vide si tout va bien).
pub fn erreur() -> String {
    ERREUR.lock().map(|e| e.clone()).unwrap_or_default()
}

fn retenir_erreur(s: &str) {
    if let Ok(mut e) = ERREUR.lock() {
        *e = s.into();
    }
}

/// Geste ou menu. Sans choix fait, ou en cas d'échec : le réglage s'ouvre, avec la raison.
pub unsafe fn ouvrir(principale: HWND) {
    retenir_erreur("");
    let cible = match preparer(&Reglage::charger()) {
        Ok(c) => c,
        Err(e) => {
            retenir_erreur(&e);
            crate::fenetre::ouvrir_agent();
            return;
        }
    };
    if cible == Cible::Discussion {
        if crate::ia::Reglage::charger().actif {
            crate::question::ouvrir(principale);
        } else {
            retenir_erreur(tr("The connected AI is off. Turn it on under “Messages and AI”.", "L'IA connectée est éteinte. Allume-la dans « Messages et IA »."));
            crate::fenetre::ouvrir_agent();
        }
        return;
    }
    if EN_COURS.swap(true, Ordering::SeqCst) {
        return;
    }
    let principale = principale.0 as isize;
    crate::commun::fil("agent", move || {
        let r = unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            lancer(&cible)
        };
        EN_COURS.store(false, Ordering::SeqCst);
        if let Err(e) = r {
            retenir_erreur(&e);
            unsafe {
                let _ = PostMessageW(Some(HWND(principale as *mut _)), WM_AGENT, WPARAM(1), LPARAM(0));
            }
        }
    });
}

/// Ce programme tourne-t-il en administrateur ? Ce qu'il ouvre le serait aussi.
unsafe fn administrateur() -> bool {
    let (mut jeton, mut e, mut n) = (HANDLE::default(), TOKEN_ELEVATION::default(), 0);
    if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut jeton).is_err() {
        return false;
    }
    let lu = GetTokenInformation(jeton, TokenElevation, Some(&mut e as *mut _ as *mut c_void), std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut n).is_ok();
    let _ = CloseHandle(jeton);
    lu && e.TokenIsElevated != 0
}

unsafe fn lancer(cible: &Cible) -> Result<(), String> {
    if administrateur() {
        return Err(tr("This program is running as administrator: it opens nothing in that mode. Restart it normally.", "Ce programme tourne en administrateur : il n'ouvre rien dans ce mode. Relancez-le normalement.").into());
    }
    match cible {
        Cible::Site(a) => {
            let r = ShellExecuteW(None, w!("open"), &HSTRING::from(a), None, None, SW_SHOWNORMAL);
            if r.0 as usize > 32 { Ok(()) } else { Err(format!("{} {a}", tr("The default browser did not open:", "Le navigateur par défaut n'a pas ouvert :"))) }
        }
        Cible::Paquet(id) => {
            if devant(|f, p| [identifiant(p), identifiant_fenetre(f)].into_iter().flatten().any(|i| i.eq_ignore_ascii_case(id))) {
                return Ok(());
            }
            let ouvert = CoCreateInstance::<_, IApplicationActivationManager>(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER).and_then(|g| {
                let _ = CoAllowSetForegroundWindow(&g, None);
                g.ActivateApplication(&HSTRING::from(id), None, AO_NONE)
            });
            ouvert.map(|_| ()).map_err(|e| format!("{} {}", tr("This application did not open. Is it still installed?", "Cette application ne s'est pas ouverte. Est-elle encore installée ?"), e.message()))
        }
        Cible::Programme { exe, arguments, dossier, terminal } => {
            let mut ligne = citer(&exe.to_string_lossy());
            for a in arguments {
                ligne.push(' ');
                ligne += &citer(a);
            }
            if *terminal {
                if session_devant(&ligne) {
                    return Ok(());
                }
            } else if devant(|_, p| meme_programme(exe, p)) {
                return Ok(());
            }
            let (processus, pid) = demarrer(exe, &ligne, dossier, *terminal)?;
            if !terminal {
                let _ = CloseHandle(processus);
                return Ok(());
            }
            // Un agent qui s'arrête aussitôt sur une erreur ne laisse qu'un éclair à l'écran : le dire.
            let mut code = 0;
            if WaitForSingleObject(processus, 1500) == WAIT_OBJECT_0 && GetExitCodeProcess(processus, &mut code).is_ok() && code != 0 {
                let _ = CloseHandle(processus);
                return Err(format!("{} {code}. {}", tr("The agent stopped at once with error", "L'agent s'est arrêté aussitôt avec l'erreur"), exe.display()));
            }
            if let Ok(mut s) = SESSION.lock() {
                if let Some(ancienne) = s.replace((processus.0 as isize, pid, ligne)) {
                    let _ = CloseHandle(HANDLE(ancienne.0 as *mut _));
                }
            }
            Ok(())
        }
        Cible::Discussion => Ok(()),
    }
}

/// `CreateProcess` avec l'exécutable nommé à part : rien n'est interprété, et Windows ne propose jamais l'élévation.
unsafe fn demarrer(exe: &Path, ligne: &str, dossier: &Path, terminal: bool) -> Result<(HANDLE, u32), String> {
    let mut ligne: Vec<u16> = ligne.encode_utf16().chain([0]).collect();
    let si = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut pi = PROCESS_INFORMATION::default();
    let mode = if terminal { CREATE_NEW_CONSOLE } else { PROCESS_CREATION_FLAGS(0) };
    CreateProcessW(&HSTRING::from(exe), Some(PWSTR(ligne.as_mut_ptr())), None, None, false, mode, None, &HSTRING::from(dossier), &si, &mut pi).map_err(|e| {
        if e.code() == ERROR_ELEVATION_REQUIRED.to_hresult() {
            format!("{} {}", tr("This program asks for administrator rights: it is not opened from here.", "Ce programme demande les droits d'administrateur : il n'est pas ouvert d'ici."), exe.display())
        } else {
            format!("{} {} ({})", tr("This program did not start:", "Ce programme n'a pas démarré :"), exe.display(), e.message())
        }
    })?;
    // Le nouveau programme peut passer devant.
    let _ = AllowSetForegroundWindow(pi.dwProcessId);
    let _ = CloseHandle(pi.hThread);
    Ok((pi.hProcess, pi.dwProcessId))
}

// ---------------------------------------------------------------- déjà ouvert : ramener devant

unsafe fn image(p: HANDLE) -> Option<PathBuf> {
    let (mut t, mut n) = ([0u16; 1024], 1024);
    QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(t.as_mut_ptr()), &mut n).ok()?;
    Some(PathBuf::from(String::from_utf16_lossy(&t[..n as usize])))
}

unsafe fn identifiant(p: HANDLE) -> Option<String> {
    let (mut t, mut n) = ([0u16; 256], 256);
    (GetApplicationUserModelId(p, &mut n, t.as_mut_ptr()) == 0).then(|| String::from_utf16_lossy(&t[..(n as usize).saturating_sub(1)]))
}

/// La fenêtre de beaucoup d'applications du Store appartient à un autre processus : son identifiant est sur elle.
unsafe fn identifiant_fenetre(f: HWND) -> Option<String> {
    let cle = PROPERTYKEY { fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3), pid: 5 };
    let v = SHGetPropertyStoreForWindow::<IPropertyStore>(f).ok()?.GetValue(&cle).ok()?;
    Some(v.to_string()).filter(|s| !s.is_empty())
}

/// Même fichier, ou même nom quand Windows remplace un programme par sa version du Store (Bloc-notes).
fn meme_chemin(choisi: &Path, ouvert: &Path) -> bool {
    let (a, b) = (choisi.to_string_lossy().to_lowercase(), ouvert.to_string_lossy().to_lowercase());
    a == b || (b.contains("\\windowsapps\\") && choisi.file_name().map(|n| n.to_ascii_lowercase()) == ouvert.file_name().map(|n| n.to_ascii_lowercase()))
}

unsafe fn meme_programme(exe: &Path, p: HANDLE) -> bool {
    image(p).is_some_and(|i| meme_chemin(exe, &i))
}

unsafe extern "system" fn fenetres_cb(f: HWND, l: LPARAM) -> BOOL {
    let titre = GetWindowTextLengthW(f) > 0 && GetWindowLongW(f, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 == 0;
    if titre && IsWindowVisible(f).as_bool() && GetWindow(f, GW_OWNER).is_err() {
        (*(l.0 as *mut Vec<HWND>)).push(f);
    }
    true.into()
}

unsafe fn montrer(f: HWND) {
    if IsIconic(f).as_bool() {
        let _ = ShowWindow(f, SW_RESTORE);
    }
    // Si Windows refuse de la mettre devant, il fait clignoter son bouton.
    let _ = SetForegroundWindow(f);
}

/// Ramène la première fenêtre dont le programme convient.
unsafe fn devant(convient: impl Fn(HWND, HANDLE) -> bool) -> bool {
    let mut v: Vec<HWND> = Vec::new();
    let _ = EnumWindows(Some(fenetres_cb), LPARAM(&mut v as *mut _ as isize));
    let trouvee = v.into_iter().find(|&f| {
        let mut pid = 0;
        GetWindowThreadProcessId(f, Some(&mut pid));
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let oui = convient(f, p);
        let _ = CloseHandle(p);
        oui
    });
    trouvee.inspect(|&f| montrer(f)).is_some()
}

/// L'agent en terminal ouvert d'ici tourne encore : montrer son terminal.
unsafe fn session_devant(ligne: &str) -> bool {
    let Some((p, pid, _)) = SESSION.lock().ok().and_then(|s| s.clone()).filter(|s| s.2 == ligne) else { return false };
    if WaitForSingleObject(HANDLE(p as *mut _), 0) != WAIT_TIMEOUT || !AttachConsole(pid).as_bool() {
        return false;
    }
    let f = GetAncestor(GetConsoleWindow(), GA_ROOTOWNER);
    let _ = FreeConsole();
    let visible = !f.is_invalid() && IsWindowVisible(f).as_bool();
    if visible {
        montrer(f);
    }
    visible
}

// ---------------------------------------------------------------- applications du menu Démarrer

#[derive(Clone, PartialEq, Debug)]
pub struct Application {
    pub nom: String,
    pub cible: String,
    pub arguments: String,
}

/// Les applications d'IA connues, en tête de liste si elles sont là.
const CONNUES: [&str; 10] = ["claude", "chatgpt", "codex", "copilot", "gemini", "mistral", "perplexity", "lm studio", "ollama", "cursor"];

fn ranger(mut v: Vec<Application>) -> Vec<Application> {
    v.retain(|a| {
        let n = a.nom.to_lowercase();
        !a.nom.is_empty() && !["uninstall", "désinstall"].iter().any(|m| n.contains(m)) && (a.cible.contains('!') || admis(Path::new(&a.cible)))
    });
    let cle = |a: &Application| {
        let n = a.nom.to_lowercase();
        (!CONNUES.iter().any(|c| n.contains(c)), n)
    };
    v.sort_by_key(cle);
    v.dedup_by(|a, b| a.nom.eq_ignore_ascii_case(&b.nom));
    v
}

unsafe fn raccourcis(d: &Path, niveau: u32, lien: &IShellLinkW, v: &mut Vec<Application>) {
    for p in std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()) {
        if p.is_dir() {
            if niveau < 4 {
                raccourcis(&p, niveau + 1, lien, v);
            }
            continue;
        }
        if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
            continue;
        }
        let Ok(fichier) = lien.cast::<IPersistFile>() else { return };
        if fichier.Load(&HSTRING::from(p.as_path()), STGM_READ).is_err() {
            continue;
        }
        let (mut c, mut a) = ([0u16; 1024], [0u16; 2048]);
        if lien.GetPath(&mut c, std::ptr::null_mut(), 0).is_err() {
            continue;
        }
        let _ = lien.GetArguments(&mut a);
        let t = |b: &[u16]| String::from_utf16_lossy(&b[..b.iter().position(|&x| x == 0).unwrap_or(b.len())]);
        let cible = t(&c);
        // Un raccourci « annoncé » par un installeur ne donne que son icône.
        if present(Path::new(&cible)) && !cible.to_lowercase().contains("\\windows\\installer\\") {
            v.push(Application { nom: p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), cible, arguments: t(&a) });
        }
    }
}

/// Ce qui est vraiment installé : raccourcis du menu Démarrer vers un `.exe`, et applications empaquetées.
/// COM doit être initialisé sur le fil appelant. Prend jusqu'à quelques secondes.
pub unsafe fn applications() -> Vec<Application> {
    let mut v = Vec::new();
    // Les empaquetées d'abord : à nom égal, elles gagnent (tri stable).
    let _ = (|| -> windows::core::Result<()> {
        let d: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let e: IEnumShellItems = d.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut un = [None];
            if e.Next(&mut un, None).is_err() {
                break;
            }
            let [Some(i)] = un else { break };
            let lire = |quoi| {
                let p: PWSTR = i.GetDisplayName(quoi).ok()?;
                let s = p.to_string().ok();
                CoTaskMemFree(Some(p.0 as _));
                s
            };
            if let (Some(nom), Some(cible)) = (lire(SIGDN_NORMALDISPLAY), lire(SIGDN_PARENTRELATIVEPARSING)) {
                if cible.contains('!') && !cible.contains(['\\', '/', ':']) {
                    v.push(Application { nom, cible, arguments: String::new() });
                }
            }
        }
        Ok(())
    })();
    if let Ok(lien) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) {
        for id in [&FOLDERID_Programs, &FOLDERID_CommonPrograms] {
            if let Ok(p) = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) {
                if let Ok(d) = p.to_string() {
                    raccourcis(Path::new(&d), 0, &lien, &mut v);
                }
                CoTaskMemFree(Some(p.0 as _));
            }
        }
    }
    ranger(v)
}

// ---------------------------------------------------------------- clic, double-clic, glisser

#[derive(Debug, PartialEq)]
pub enum Geste {
    Aucun,
    Simple,
    Double,
}

/// Distingue les gestes du compagnon. Un glisser n'est jamais un clic, ni la moitié d'un double-clic.
pub struct Clics {
    dernier: Option<(u32, i32, i32)>,
    double: bool,
}

impl Clics {
    pub const fn nouveau() -> Clics {
        Clics { dernier: None, double: false }
    }

    /// Bouton enfoncé à `t` millisecondes.
    pub fn appui(&mut self, t: u32, x: i32, y: i32, delai: u32) {
        self.double = self.dernier.is_some_and(|(t0, x0, y0)| t.wrapping_sub(t0) <= delai && (x - x0).abs() <= 8 && (y - y0).abs() <= 8);
        self.dernier = Some((t, x, y));
    }

    pub fn relache(&mut self, glisse: bool) -> Geste {
        if glisse || self.dernier.is_none() {
            (self.dernier, self.double) = (None, false);
            return Geste::Aucun;
        }
        if std::mem::take(&mut self.double) {
            self.dernier = None;
            return Geste::Double;
        }
        Geste::Simple
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dossier(nom: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("wp-agent-{nom}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn gestes() {
        let mut c = Clics::nouveau();
        c.appui(1000, 50, 50, 500);
        assert_eq!(c.relache(false), Geste::Simple);
        c.appui(1300, 52, 50, 500);
        assert_eq!(c.relache(false), Geste::Double);
        // Le troisième appui rapide recommence un compte.
        c.appui(1500, 52, 50, 500);
        assert_eq!(c.relache(false), Geste::Simple);
        // Trop tard, puis trop loin.
        c.appui(2100, 52, 50, 500);
        assert_eq!(c.relache(false), Geste::Simple);
        c.appui(2200, 90, 50, 500);
        assert_eq!(c.relache(false), Geste::Simple);
        // Glisser après un clic, puis clic après un glisser.
        c.appui(2300, 90, 50, 500);
        assert_eq!(c.relache(true), Geste::Aucun);
        c.appui(2400, 90, 50, 500);
        assert_eq!(c.relache(false), Geste::Simple);
        // Relâcher sans avoir appuyé ici.
        assert_eq!(Clics::nouveau().relache(false), Geste::Aucun);
    }

    #[test]
    fn reglage_relu_a_l_identique() {
        let r = Reglage {
            choix: TERMINAL, site: 5, adresse: "https://exemple.org/a?b=c".into(), app_nom: "Bloc=notes".into(), app: r"C:\x\y.exe".into(), app_arguments: "--a \"b c\"".into(),
            outil: 3, commande: r"C:\Outils\agent.exe".into(), arguments: "--x=1".into(), dossier: r"C:\Mes projets".into(),
        };
        assert_eq!(Reglage::depuis(&r.texte()), r);
        // Une valeur ne peut pas ajouter de ligne au fichier.
        let piege = Reglage { choix: SITE, adresse: "https://a.fr/\r\nchoix=3\ncommande=C:\\mal.exe".into(), ..Default::default() };
        let lu = Reglage::depuis(&piege.texte());
        assert!(lu.choix == SITE && lu.commande.is_empty());
        assert_eq!(preparer(&Reglage::default()), Err(String::new()), "sans choix : le réglage s'ouvre");
    }

    #[test]
    fn sites() {
        let site = |a: &str| preparer(&Reglage { choix: SITE, site: SITES.len(), adresse: a.into(), ..Default::default() });
        for (i, s) in SITES.iter().enumerate() {
            assert_eq!(preparer(&Reglage { choix: SITE, site: i, ..Default::default() }), Ok(Cible::Site(s.1.into())));
        }
        assert!(site("https://exemple.org/chat").is_ok() && site("http://localhost:8080/page").is_ok());
        for a in ["", "http://exemple.org", "file:///C:/Windows/System32/calc.exe", "C:\\Windows\\notepad.exe", "ms-settings:", "javascript:alert(1)", "https://a@example.com", "https://a.fr/ --x"] {
            assert!(site(a).is_err(), "{a}");
        }
    }

    #[test]
    fn arguments_separes_sans_interpreteur() {
        assert_eq!(decouper(r#"--nom "a b" & del %TEMP% > x"#), ["--nom", "a b", "&", "del", "%TEMP%", ">", "x"]);
        assert!(decouper("  ").is_empty());
        for a in ["simple", "", "a b", r#"a"b"#, r"fin\", r"fin espace\", r#"\\"x\" y"#, "&|<>%PATH%"] {
            assert_eq!(decouper(&citer(a)), [a], "{a}");
        }
    }

    #[test]
    fn programme_absent_ou_interprete_refuse() {
        let d = dossier("exe");
        let libre = |c: &str| preparer(&Reglage { choix: TERMINAL, outil: OUTILS.len(), commande: c.into(), arguments: "--essai".into(), dossier: d.to_string_lossy().into(), ..Default::default() });
        for nom in ["agent.exe", "agent.cmd", "agent.bat", "agent.ps1", "cmd.exe", "PowerShell.exe"] {
            std::fs::write(d.join(nom), b"").unwrap();
        }
        let p = |n: &str| d.join(n).to_string_lossy().into_owned();
        assert_eq!(libre(&p("agent.exe")), Ok(Cible::Programme { exe: d.join("agent.exe"), arguments: vec!["--essai".into()], dossier: d.clone(), terminal: true }));
        for n in ["agent.cmd", "agent.bat", "agent.ps1", "cmd.exe", "PowerShell.exe"] {
            assert!(libre(&p(n)).is_err(), "{n}");
        }
        for c in ["", "commande-fictive-introuvable", "..\\agent.exe", &p("disparu.exe")] {
            assert!(libre(c).is_err_and(|e| !e.is_empty()), "{c}");
        }
        let sans = Reglage { choix: TERMINAL, outil: OUTILS.len(), commande: p("agent.exe"), dossier: p("dossier disparu"), ..Default::default() };
        assert!(preparer(&sans).is_err());
        assert!(preparer(&Reglage { choix: APPLICATION, app: p("disparu.exe"), ..Default::default() }).is_err());
        assert_eq!(preparer(&Reglage { choix: APPLICATION, app: "Editeur.App_abc!App".into(), ..Default::default() }), Ok(Cible::Paquet("Editeur.App_abc!App".into())));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn detection_honnete() {
        let d = dossier("npm");
        let liste = [d.clone()];
        assert_eq!(trouver("agent", "@x/agent", &liste), None);
        // Un raccourci npm sans son paquet ne compte pas ; il n'est jamais lancé lui-même.
        std::fs::write(d.join("agent.cmd"), b"").unwrap();
        assert_eq!(trouver("agent", "@x/agent", &liste), None);
        let paquet = d.join("node_modules").join("@x").join("agent");
        std::fs::create_dir_all(paquet.join("bin")).unwrap();
        std::fs::write(paquet.join("package.json"), r#"{"bin":{"agent":"./bin/a.js"}}"#).unwrap();
        std::fs::write(paquet.join("bin").join("a.js"), b"").unwrap();
        std::fs::write(d.join("node.exe"), b"").unwrap();
        let script = paquet.join("bin").join("a.js").to_string_lossy().into_owned();
        assert_eq!(trouver("agent", "@x/agent", &liste), Some((d.join("node.exe"), vec![script])));
        std::fs::write(d.join("agent.exe"), b"").unwrap();
        assert_eq!(trouver("agent", "@x/agent", &liste), Some((d.join("agent.exe"), vec![])));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn deja_ouvert() {
        let bloc = Path::new(r"C:\Windows\System32\notepad.exe");
        assert!(meme_chemin(bloc, Path::new(r"c:\windows\system32\NOTEPAD.EXE")));
        assert!(meme_chemin(bloc, Path::new(r"C:\Program Files\WindowsApps\Microsoft.WindowsNotepad_11\Notepad\Notepad.exe")));
        assert!(!meme_chemin(bloc, Path::new(r"D:\Autre\notepad.exe")));
    }

    #[test]
    fn liste_du_menu_demarrer() {
        let a = |n: &str, c: &str| Application { nom: n.into(), cible: c.into(), arguments: String::new() };
        let v = ranger(vec![a("Zoom", r"C:\z.exe"), a("Uninstall Zoom", r"C:\u.exe"), a("Invite", r"C:\cmd.exe"), a("Aide", r"C:\aide.chm"), a("Claude", "Claude_x!Claude"), a("claude", r"C:\c.exe"), a("Audacity", r"C:\a.exe")]);
        assert_eq!(v.iter().map(|x| x.nom.as_str()).collect::<Vec<_>>(), ["Claude", "Audacity", "Zoom"]);
        assert_eq!(v[0].cible, "Claude_x!Claude");
    }

    /// Ouvre la Calculatrice deux fois : `cargo test calculatrice -- --ignored --nocapture`, puis la fermer.
    #[test]
    #[ignore]
    fn calculatrice_empaquetee() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let v = applications();
            let c = v.iter().find(|a| a.cible.starts_with("Microsoft.WindowsCalculator_")).expect("Calculatrice absente");
            println!("{} applications, {}", v.len(), c.cible);
            let r = Reglage { choix: APPLICATION, app: c.cible.clone(), ..Default::default() };
            for _ in 0..2 {
                assert_eq!(lancer(&preparer(&r).unwrap()), Ok(()));
                std::thread::sleep(std::time::Duration::from_secs(3));
            }
            assert!(devant(|f, _| identifiant_fenetre(f).as_deref() == Some(c.cible.as_str())));
            assert!(lancer(&Cible::Paquet("Editeur.Disparu_abc!App".into())).is_err_and(|e| !e.is_empty()));
        }
    }

    /// Le choix n'est écrit que par la fenêtre de réglages : ni les thèmes, ni les imports, ni les messages,
    /// ni les réponses d'IA ne connaissent ce module ou son fichier.
    #[test]
    fn commande_seulement_depuis_les_reglages() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let (mut a_voir, mut vus) = (vec![src], 0);
        while let Some(d) = a_voir.pop() {
            for p in std::fs::read_dir(d).unwrap().map(|e| e.unwrap().path()) {
                if p.is_dir() {
                    a_voir.push(p);
                    continue;
                }
                let nom = p.file_name().unwrap().to_string_lossy().into_owned();
                if !nom.ends_with(".rs") || nom == "agent.rs" {
                    continue;
                }
                let t = std::fs::read_to_string(&p).unwrap();
                vus += 1;
                if nom != "fenetre_agent.rs" {
                    assert!(!t.contains("garder_choix_utilisateur"), "{nom} écrit le choix");
                    // theme_zip.rs ne le cite que dans son test de refus, retirer.rs pour le mettre à la corbeille.
                    assert!(nom == "retirer.rs" || !t.split("#[cfg(test)]").next().unwrap().contains("agent.ini"), "{nom} touche agent.ini");
                }
                if ["theme_zip.rs", "themes.rs", "message.rs", "messager.rs", "ia.rs", "question.rs", "assistant.rs", "partage.rs"].contains(&nom.as_str()) {
                    assert!(!t.contains("agent::") && !t.contains("WM_AGENT"), "{nom} connaît l'ouverture");
                }
            }
        }
        assert!(vus > 30);
    }
}
