// Mise à jour intégrée de la version publique. Inerte dans la version `perso` et dans le paquet du Store (feature `store`).
//
// POUR L'INTERFACE (tout s'appelle depuis le fil des fenêtres et rend la main aussitôt) :
//   active()                    faux : ne rien montrer (perso, store).
//   etat() -> Vue               à relire par une minuterie (une fois par seconde suffit) :
//                                 message  une phrase prête à afficher, déjà traduite ;
//                                 occupe   recherche, téléchargement ou redémarrage en cours : griser les boutons ;
//                                 offre    la version proposée : version, notes (Markdown brut, les deux langues : voir
//                                          nouveaute::dans_la_langue), taille en octets, essai ;
//                                 proposer vrai s'il faut la montrer de soi-même (ni « Plus tard » aujourd'hui, ni ignorée).
//   verifier_maintenant(essais) bouton « Vérifier maintenant » ; `essais` = config.versions_essai.
//   mettre_a_jour()             bouton « Mettre à jour » : télécharge, contrôle, puis le programme redémarre de lui-même.
//   plus_tard(), ignorer()      les deux autres boutons. Une recherche à la main remontre une version ignorée.
//   a_signaler()                la version à annoncer par une notification de l'icône, notée du même coup : une fois par
//                                 lancement et par jour au plus. Après « Plus tard », pas avant demain ; ignorée, jamais.
//   page()                      l'adresse des versions, pour un téléchargement à la main.
// Réglages : config.avis_version (recherche quotidienne), config.versions_essai. Le reste est dans maj.json.
//
// DÉROULEMENT. Tout se prépare dans `wonderpane-maj\`, à côté du programme : `nouveau\` (le zip contrôlé), `liste.txt` (ses
// fichiers), `ancien\` (ce qui a été remplacé, gardé jusqu'à la mise à jour suivante, puis mis à la corbeille), `relais.exe`
// (copie du programme en cours) et `etat.txt`. Le programme lance le relais et s'arrête. Le relais échange les fichiers un
// par un, lance la nouvelle version et attend qu'elle écrive « ok » après quelques secondes de marche ; sinon il remet
// l'ancienne et la relance. Le programme peut être dans Téléchargements ou sur le Bureau : un fichier qui n'est pas dans la
// nouvelle version n'est jamais touché. Les réglages, clés et thèmes importés sont ailleurs (%APPDATA% ou profil,
// gestionnaire d'identifiants) : seuls reglages.ini et moniteurs.ini sont copiés avant, et remis en cas d'échec.
#![cfg_attr(any(feature = "perso", feature = "store"), allow(dead_code))]

use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::http::Http;
use crate::langue::{anglais, tr};
use crate::nouveaute::{nombres, DEPOT, VERSION};
use crate::themes::nom_sur;

/// Le setup et la désinstallation : ils se servent du déballage et de l'échange d'ici.
#[path = "installation.rs"]
pub mod installation;

/// Clé publique qui vérifie les mises à jour. À remplacer par la vraie (`examples\signer.rs`) avant la première release.
pub const CLE_PUBLIQUE: &str = "de40f80da15fa07ae66760861c85f81397fa5054fa309c9d483ee49bc2d3f903";
/// Clé de TEST : sa graine est lisible plus bas, n'importe qui peut signer avec. Ne jamais changer cette ligne.
pub const CLE_ESSAI: &str = "20fc65f8a092ca215211f3d7964ca3453332ec203fe4555b0fb94e49bd031548";
/// Graine de la clé de test, 32 octets. Ce n'est PAS un secret.
#[cfg(test)]
const GRAINE_ESSAI: &[u8; 32] = b"Wonderpane : cle de TEST connue!";

const ACTIVE: bool = cfg!(not(any(feature = "perso", feature = "store")));
#[cfg(all(feature = "essai-maj", any(feature = "perso", feature = "store")))]
compile_error!("essai-maj ne sert qu'aux essais de la version publique");

const EXE: &str = "Wonderpane.exe";
const RELAIS: &str = "relais.exe";
const DOSSIER: &str = "wonderpane-maj";
/// Le seul dossier à la racine du zip : décompressé à la main, il ne se mélange pas à Téléchargements.
const RACINE_ZIP: &str = "Wonderpane/";
/// Dans le dossier des réglages : la nouvelle version les réécrit avant d'avoir prouvé qu'elle démarre.
const REGLAGES: [&str; 2] = ["reglages.ini", "moniteurs.ini"];
const MAX_LISTE: usize = 4 << 20;
const MAX_ZIP: u64 = 100 << 20;
const MAX_FICHIER: u64 = 100 << 20;
const MAX_TOTAL: u64 = 250 << 20;
const MAX_ENTREES: usize = 500;
const MAX_NIVEAUX: usize = 6;
/// Fichiers tenus un instant (antivirus, ancienne copie qui se ferme).
const PATIENCE: Duration = Duration::from_secs(30);
/// Le programme peut attendre le bureau (60 s) avant de montrer ses fenêtres.
const DELAI_DEMARRAGE: Duration = Duration::from_secs(180);

// ---------------------------------------------------------------- numéros de version

/// « 1.2.3 » ou « 1.2.3-beta.2 », dans l'ordre de semver : une version d'essai vient avant la version finale.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Numero {
    n: [u32; 3],
    finale: bool,
    suite: Vec<(bool, u64, String)>, // un mot vient après un nombre
}

impl Numero {
    fn lire(v: &str) -> Option<Numero> {
        // Le numéro sert dans une adresse et un nom de fichier : rien d'autre que ces caractères.
        if v.len() > 40 || !v.starts_with(|c: char| c.is_ascii_digit()) || !v.chars().all(|c| c.is_ascii_alphanumeric() || ".-".contains(c)) {
            return None;
        }
        let suite = match v.split_once('-') {
            None => Vec::new(),
            Some((_, s)) if s.split('.').any(str::is_empty) => return None,
            Some((_, s)) => s.split('.').map(|m| m.parse().map_or_else(|_| (true, 0, m.to_string()), |n| (false, n, String::new()))).collect(),
        };
        Some(Numero { n: nombres(v)?, finale: suite.is_empty(), suite })
    }
}

fn plus_recente(v: &str, que: &str) -> bool {
    matches!((Numero::lire(v), Numero::lire(que)), (Some(a), Some(b)) if a > b)
}

// ---------------------------------------------------------------- état

/// Une version publiée, plus récente que celle-ci.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Offre {
    pub version: String,
    pub notes: String,
    /// Du zip à télécharger, en octets.
    pub taille: u64,
    pub essai: bool,
    /// L'étiquette GitHub : la version, avec ou sans « v ».
    etiquette: String,
}

impl Offre {
    /// maj.json peut avoir été abîmé : ce qui en sort est contrôlé comme ce qui vient du réseau.
    fn valable(&self, ici: &str) -> bool {
        self.etiquette.strip_prefix('v').unwrap_or(&self.etiquette) == self.version && plus_recente(&self.version, ici)
    }
    fn zip(&self) -> String {
        format!("Wonderpane-{}-windows-x64.zip", self.version)
    }
}

/// Ce que l'interface affiche.
#[derive(Clone, Debug, PartialEq)]
pub struct Vue {
    pub occupe: bool,
    pub message: String,
    pub offre: Option<Offre>,
    pub proposer: bool,
}

/// maj.json, à côté des réglages.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Memoire {
    /// Jour de la dernière recherche et du dernier « Plus tard » (depuis 1970).
    jour: u64,
    plus_tard: u64,
    ignoree: String,
    offre: Option<Offre>,
    /// Jour et version de la dernière notification.
    bulle: u64,
    bulle_version: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Travail {
    Recherche,
    Telechargement,
    Redemarrage,
}

struct Etat {
    lu: bool,
    m: Memoire,
    travail: Option<Travail>,
    /// Une erreur ou un résultat ; vide : la phrase se déduit du reste.
    message: String,
    /// Recherche faite à la main : une version ignorée se remontre.
    a_la_main: bool,
    /// La version déjà annoncée pendant ce lancement.
    signalee: String,
}

static ETAT: Mutex<Etat> = Mutex::new(Etat { lu: false, m: Memoire { jour: 0, plus_tard: 0, ignoree: String::new(), offre: None, bulle: 0, bulle_version: String::new() }, travail: None, message: String::new(), a_la_main: false, signalee: String::new() });
static RECUS: AtomicU64 = AtomicU64::new(0);

fn fichier() -> Option<PathBuf> {
    Some(crate::config::dossier()?.join("maj.json"))
}

fn acces() -> MutexGuard<'static, Etat> {
    let mut e = ETAT.lock().unwrap_or_else(|e| e.into_inner());
    if !e.lu {
        e.lu = true;
        e.m = fichier().and_then(|f| std::fs::read(f).ok()).and_then(|o| serde_json::from_slice(&o).ok()).unwrap_or_default();
        e.m.offre = e.m.offre.take().filter(|o| o.valable(VERSION));
    }
    e
}

impl Etat {
    fn enregistrer(&self) {
        if let (Some(f), Ok(t)) = (fichier(), serde_json::to_string(&self.m)) {
            let _ = crate::config::ecrire_fichier(&f, &t);
        }
    }

    fn visible(&self) -> Option<&Offre> {
        self.m.offre.as_ref().filter(|o| self.a_la_main || o.version != self.m.ignoree)
    }

    fn vue(&self, jour: u64) -> Vue {
        let offre = self.visible().cloned();
        let mo = |o: u64| (o as f64 / 1048576.0).ceil();
        let message = match (self.travail, &offre) {
            (Some(Travail::Recherche), _) => tr("Checking…", "Recherche en cours…").into(),
            (Some(Travail::Telechargement), o) => {
                let (recu, total) = (mo(RECUS.load(Ordering::Relaxed)), mo(o.as_ref().map_or(0, |o| o.taille)));
                if anglais() { format!("Downloading: {recu} of {total} MB") } else { format!("Téléchargement : {recu} sur {total} Mo") }
            }
            (Some(Travail::Redemarrage), _) => tr("Restarting…", "Redémarrage…").into(),
            (None, _) if !self.message.is_empty() => self.message.clone(),
            (None, Some(o)) if anglais() => format!("Version {} is available ({} MB).", o.version, mo(o.taille)),
            (None, Some(o)) => format!("La version {} est disponible ({} Mo).", o.version, mo(o.taille)),
            (None, None) if self.m.jour == 0 => tr("Not checked yet.", "Pas encore vérifié.").into(),
            (None, None) => tr("No newer version known.", "Aucune version plus récente connue.").into(),
        };
        Vue { occupe: self.travail.is_some(), message, proposer: offre.is_some() && self.travail.is_none() && self.m.plus_tard != jour, offre }
    }

    /// Recherche automatique : si elle est voulue, et une fois par jour au plus.
    fn due(&self, voulue: bool, jour: u64) -> bool {
        voulue && self.travail.is_none() && self.m.jour != jour
    }

    /// La version à annoncer, notée du même coup : une fois par lancement, et une fois par jour même après un
    /// redémarrage. Ni après « Plus tard » aujourd'hui, ni ignorée (même remontrée par une recherche à la main).
    fn a_signaler(&mut self, jour: u64) -> Option<String> {
        let v = self.vue(jour);
        let version = v.offre.filter(|_| v.proposer)?.version;
        let deja = version == self.signalee || (version == self.m.bulle_version && jour == self.m.bulle);
        if deja || version == self.m.ignoree {
            return None;
        }
        self.signalee.clone_from(&version);
        self.m.bulle = jour;
        self.m.bulle_version.clone_from(&version);
        Some(version)
    }
}

fn aujourdhui() -> u64 {
    std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs() / 86400)
}

// ---------------------------------------------------------------- ce que l'interface appelle

pub fn active() -> bool {
    ACTIVE
}

/// Pour `--apercu reglages4 … --offre` : une version fictive, en mémoire seulement.
pub fn exemple() {
    let version = "9.9.9".to_string();
    let notes = "## Example\n- **Fictitious** version, to check this window.\n- Second line.\n- Third line.\n- Fourth line.\n- Fifth line.\n- Sixth line.\n- Seventh line.\n- Eighth line.\n\n## Français\n## Exemple\n- Version **fictive**, pour vérifier cette fenêtre.\n- Données d'exemple : rien n'est téléchargé.\n- Troisième ligne.\n- Quatrième ligne.\n- Cinquième ligne.\n- Sixième ligne.\n- Septième ligne.\n- Huitième ligne.".to_string();
    acces().m.offre = Some(Offre { etiquette: version.clone(), version, notes, taille: 21 << 20, essai: true });
}

pub fn page() -> String {
    format!("https://github.com/{DEPOT}/releases")
}

pub fn etat() -> Vue {
    if !ACTIVE {
        return Vue { occupe: false, message: String::new(), offre: None, proposer: false };
    }
    acces().vue(aujourdhui())
}

pub fn a_signaler() -> Option<String> {
    if !ACTIVE || crate::config::fermee() {
        return None;
    }
    let mut e = acces();
    let v = e.a_signaler(aujourdhui())?;
    e.enregistrer();
    Some(v)
}

pub fn verifier_maintenant(essais: bool) {
    if ACTIVE {
        rechercher(essais, true);
    }
}

pub fn plus_tard() {
    if ACTIVE {
        let mut e = acces();
        e.m.plus_tard = aujourdhui();
        e.enregistrer();
    }
}

pub fn ignorer() {
    if ACTIVE {
        let mut e = acces();
        if let Some(v) = e.m.offre.as_ref().map(|o| o.version.clone()) {
            e.m.ignoree = v;
            (e.a_la_main, e.message) = (false, String::new());
            e.enregistrer();
        }
    }
}

pub fn mettre_a_jour() {
    if !ACTIVE {
        return;
    }
    let mut e = acces();
    let Some(o) = e.visible().cloned().filter(|_| e.travail.is_none()) else { return };
    let Some(s) = source().filter(|_| installable()) else {
        e.message = format!("{} {}", tr("This copy cannot install updates by itself yet. Download the new version here:", "Cette copie ne sait pas encore s'installer seule une mise à jour. Téléchargez la nouvelle version ici :"), page());
        return;
    };
    RECUS.store(0, Ordering::Relaxed);
    (e.travail, e.message) = (Some(Travail::Telechargement), String::new());
    crate::commun::fil("maj", move || {
        let r = obtenir(&s, &o);
        let mut e = acces();
        match r {
            // `tic` prend la suite, dans le fil des fenêtres.
            Ok(()) => e.travail = Some(Travail::Redemarrage),
            Err(m) => (e.travail, e.message) = (None, m),
        }
    });
}

fn rechercher(essais: bool, a_la_main: bool) {
    let Some(s) = source() else { return };
    let mut e = acces();
    if e.travail.is_some() {
        return;
    }
    // Le jour est noté avant de demander : un échec n'est retenté seul que le lendemain.
    e.m.jour = aujourdhui();
    e.travail = Some(Travail::Recherche);
    e.message.clear();
    if a_la_main {
        (e.a_la_main, e.m.plus_tard) = (true, 0);
    }
    e.enregistrer();
    crate::commun::fil("maj", move || {
        let r = chercher(&s, essais, VERSION);
        let mut e = acces();
        e.travail = None;
        match r {
            Ok(o) => e.m.offre = o,
            Err(m) => e.message = m,
        }
        e.enregistrer();
    });
}

// ---------------------------------------------------------------- ce que main.rs appelle

/// Toutes les trois secondes, dans le fil des fenêtres.
pub fn tic(voulue: bool, essais: bool) {
    static TICS: AtomicU32 = AtomicU32::new(0);
    // Après « Tout retirer », plus rien ne démarre.
    if !ACTIVE || crate::config::fermee() {
        return;
    }
    let n = TICS.fetch_add(1, Ordering::Relaxed);
    if let Some((racine, _)) = lieu().filter(|_| n == 1 || n == 5) {
        match lire_etat(&racine) {
            // Six secondes de marche, plusieurs images dessinées : cette version a démarré. Le relais l'attend.
            Some((quoi, v)) if n == 1 && v == VERSION && (quoi == "attente" || quoi == "echange") => {
                installation::suivre_liste(&racine);
                let _ = noter(&racine, "ok", VERSION);
                acces().message = if anglais() { format!("Version {VERSION} is installed. Your settings are unchanged.") } else { format!("La version {VERSION} est installée. Vos réglages sont inchangés.") };
            }
            // Le relais a fini, dans un sens ou dans l'autre. Après une réussite, l'ancienne version reste dans `ancien`.
            Some((quoi, _)) if n == 5 && quoi == "ok" && acces().travail.is_none() => nettoyer(&racine, crate::config::dossier().as_deref()),
            _ => {}
        }
    }
    let mut e = acces();
    if e.travail == Some(Travail::Redemarrage) {
        match e.m.offre.as_ref().map(|o| passer_la_main(&o.version)) {
            Some(Ok(())) => unsafe { crate::arreter() },
            r => (e.travail, e.message) = (None, format!("{} {}", tr("The update could not start.", "La mise à jour n'a pas pu commencer."), r.and_then(Result::err).map_or(String::new(), |x| x.to_string()))),
        }
        return;
    }
    if !essais && e.travail.is_none() {
        e.m.offre = e.m.offre.take().filter(|o| !o.essai);
    }
    let due = e.due(voulue, aujourdhui());
    drop(e);
    if due {
        rechercher(essais, false);
    }
    #[cfg(feature = "essai-maj")]
    if std::env::var_os("WONDERPANE_ESSAI_MAJ_AUTO").is_some() {
        let v = etat();
        if v.proposer {
            mettre_a_jour();
        } else if v.offre.is_none() && !v.occupe && n % 3 == 2 {
            verifier_maintenant(essais);
        }
    }
}

/// Au démarrage, avant de lire les images. Faux : une mise à jour est en train de remplacer les fichiers, s'arrêter.
pub fn demarrer() -> bool {
    let Some((racine, _)) = lieu().filter(|_| ACTIVE) else { return true };
    let Some((quoi, v)) = lire_etat(&racine).filter(|(_, v)| v != VERSION) else { return true };
    let m = match quoi.as_str() {
        "echange" | "attente" => {
            if relais_tourne(&racine) {
                return false;
            }
            // Coupure de courant au milieu de l'échange. L'exe est remplacé en dernier : celui-ci est encore l'ancien.
            if retablir(&racine, None, Duration::from_secs(3)).is_err() {
                return true;
            }
            if let Some(d) = crate::config::dossier() {
                remettre_reglages(&d);
            }
            tr("The update to version {} was interrupted. The previous version was put back.", "La mise à jour vers la version {} a été interrompue. L'ancienne version a été remise.")
        }
        "echec" => tr("Version {} did not start on this PC. The previous version was put back; your settings are unchanged.", "La version {} n'a pas démarré sur ce PC. L'ancienne version a été remise ; vos réglages sont inchangés."),
        "occupe" => tr("Version {} could not be put in place: files were in use. Nothing has changed. Close the other copies of the program, then try again.", "La version {} n'a pas pu être mise en place : des fichiers étaient utilisés. Rien n'a changé. Fermez les autres copies du programme, puis réessayez."),
        _ => return true,
    };
    // Lu : `tic` pourra faire le ménage.
    let _ = noter(&racine, "ok", VERSION);
    let mut e = acces();
    e.message = m.replace("{}", &v);
    e.m.plus_tard = aujourdhui();
    e.enregistrer();
    true
}

/// Vrai quand le relais attend de savoir si cette version démarre.
pub fn en_attente() -> bool {
    ACTIVE && lieu().is_some_and(|(racine, _)| attendue(&racine, VERSION))
}

/// Cette version ne démarre pas et plus aucun relais n'est là pour remettre l'ancienne : dire où elle est. Sinon vide.
pub fn secours() -> String {
    let perdue = |racine: &Path| lire_etat(racine).is_some_and(|(quoi, v)| quoi != "ok" && v == VERSION);
    lieu().filter(|(racine, _)| ACTIVE && perdue(racine)).map_or(String::new(), |(racine, _)| ou_est_l_ancienne(&racine))
}

/// Sans relais en marche, personne ne remettrait l'ancienne version : ne pas s'arrêter en silence.
fn attendue(racine: &Path, version: &str) -> bool {
    lire_etat(racine).is_some_and(|(quoi, v)| quoi == "attente" && v == version) && relais_tourne(racine)
}

fn ou_est_l_ancienne(racine: &Path) -> String {
    format!("\n\n{}\n{}", tr("The files of the previous version are here; copy them over the program's folder:", "Les fichiers de l'ancienne version sont ici ; copiez-les dans le dossier du programme :"), racine.join(DOSSIER).join("ancien").display())
}

/// Un programme en marche ne s'ouvre pas en écriture : erreur de partage (32). Toute autre erreur ne prouve rien.
fn relais_tourne(racine: &Path) -> bool {
    std::fs::OpenOptions::new().write(true).open(racine.join(DOSSIER).join(RELAIS)).is_err_and(|e| e.raw_os_error() == Some(32))
}

/// En tête de `main`. Vrai si ce processus n'était que le relais : `relais.exe --maj-relais <pid> <version> <exe> <options…>`.
pub fn relais() -> bool {
    let mut a = std::env::args_os().skip(1);
    if !ACTIVE || a.next().as_deref() != Some(OsStr::new("--maj-relais")) {
        return false;
    }
    let texte = |a: Option<OsString>| a.and_then(|a| a.into_string().ok());
    let (Some(pid), Some(version), Some(exe)) = (texte(a.next()).and_then(|p| p.parse().ok()), texte(a.next()), a.next()) else { return true };
    let Ok(moi) = std::env::current_exe() else { return true };
    let (Some(maj), true) = (moi.parent(), moi.ends_with(Path::new(DOSSIER).join(RELAIS))) else { return true };
    let Some(racine) = maj.parent().filter(|_| Path::new(&exe).file_name() == Some(&exe)) else { return true };
    // Un programme illisible ne doit pas ouvrir de boîte de dialogue (SEM_FAILCRITICALERRORS, dont hérite la nouvelle version).
    unsafe { SetErrorMode(1) };
    crate::langue::regler(0);
    if !attendre_fin(pid) {
        // L'ancienne copie tourne toujours : elle reste en place.
        let _ = noter(racine, "occupe", &version);
        return true;
    }
    // Le profil éventuel est dans les options, lues comme par le programme.
    let reglages = crate::config::dossier();
    if relayer(racine, &exe, &version, &a.collect::<Vec<_>>(), reglages.as_deref(), PATIENCE, DELAI_DEMARRAGE).is_err() {
        use windows::core::HSTRING;
        use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        let m = format!("{}{}", tr("The previous version could not be put back completely.", "L'ancienne version n'a pas pu être remise en entier."), ou_est_l_ancienne(racine));
        unsafe { MessageBoxW(None, &HSTRING::from(m), crate::nom::TITRE, MB_OK | MB_ICONERROR) };
    }
    true
}

#[link(name = "kernel32")]
extern "system" {
    fn SetErrorMode(mode: u32) -> u32;
}

fn attendre_fin(pid: u32) -> bool {
    use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return true };
        let r = WaitForSingleObject(p, PATIENCE.as_millis() as u32);
        let _ = CloseHandle(p);
        r == WAIT_OBJECT_0
    }
}

// ---------------------------------------------------------------- recherche

/// D'où viennent la liste des versions et les fichiers.
struct Source {
    api: String,
    fichiers: String,
}

#[cfg(not(feature = "essai-maj"))]
fn source() -> Option<Source> {
    Some(Source { api: "api.github.com".into(), fichiers: "github.com".into() })
}

/// Un programme d'essai accepte la clé de test : il ne parle jamais à GitHub, seulement à un serveur de ce PC.
#[cfg(feature = "essai-maj")]
fn source() -> Option<Source> {
    let ici = std::env::var("WONDERPANE_ESSAI_MAJ").ok().filter(|h| h.starts_with("127.0.0.1:"))?;
    Some(Source { api: ici.clone(), fichiers: ici })
}

fn installable() -> bool {
    vraie_cle(CLE_PUBLIQUE) || cfg!(feature = "essai-maj")
}

/// Une clé lisible, et pas celle de test, même écrite autrement (majuscules, espaces).
fn vraie_cle(cle: &str) -> bool {
    hexa::<32>(cle.as_bytes()).is_some_and(|c| Some(c) != hexa(CLE_ESSAI.as_bytes()))
}

fn chercher(s: &Source, essais: bool, ici: &str) -> Result<Option<Offre>, String> {
    let hors_ligne = |_| tr("GitHub cannot be reached. Nothing has changed; try again later.", "GitHub est injoignable. Rien n'a changé ; réessayez plus tard.").to_string();
    let mut h = Http::new().map_err(hors_ligne)?;
    h.max = MAX_LISTE;
    let r = h.get(&s.api, &format!("/repos/{DEPOT}/releases?per_page=30")).map_err(hors_ligne)?;
    match r.status {
        200 => choisir(&r.body, essais, ici).ok_or_else(|| tr("GitHub's answer is unreadable. Try again later.", "La réponse de GitHub est illisible. Réessayez plus tard.").into()),
        404 => Err(tr("No version has been published yet.", "Aucune version n'est encore publiée.").into()),
        403 | 429 => Err(tr("GitHub asks to wait. Try again in an hour.", "GitHub demande d'attendre. Réessayez dans une heure.").into()),
        n => Err(format!("{} ({n})", tr("GitHub does not answer normally. Try again later.", "GitHub ne répond pas normalement. Réessayez plus tard."))),
    }
}

/// La version la plus récente de la liste, si elle dépasse `ici`. None : liste illisible.
fn choisir(corps: &[u8], essais: bool, ici: &str) -> Option<Option<Offre>> {
    let v: serde_json::Value = serde_json::from_slice(corps).ok()?;
    let offres = v.as_array()?.iter().filter_map(|r| {
        let etiquette = r["tag_name"].as_str()?.to_string();
        let version = etiquette.strip_prefix('v').unwrap_or(&etiquette).to_string();
        let essai = r["prerelease"].as_bool()? || !Numero::lire(&version)?.finale;
        if r["draft"].as_bool() != Some(false) || (essai && !essais) {
            return None;
        }
        let notes = r["body"].as_str().unwrap_or("").chars().filter(|c| !c.is_control() || *c == '\n').take(8000).collect();
        let mut o = Offre { version, notes, taille: 0, essai, etiquette };
        // Sans son zip, une version est encore en cours d'envoi.
        o.taille = r["assets"].as_array()?.iter().find(|a| a["name"].as_str() == Some(&o.zip()))?["size"].as_u64()?;
        o.valable(ici).then_some(o)
    });
    Some(offres.max_by_key(|o| Numero::lire(&o.version)))
}

// ---------------------------------------------------------------- téléchargement et signature

fn telecharger(s: &Source, o: &Offre, cle: &str) -> Result<Vec<u8>, String> {
    let coupe = || tr("The download was interrupted or is incomplete. Nothing has changed; try again.", "Le téléchargement a été coupé ou est incomplet. Rien n'a changé ; réessayez.").to_string();
    let sans = || tr("Update refused: it is not signed.", "Mise à jour refusée : elle n'est pas signée.").to_string();
    if o.taille > MAX_ZIP {
        return Err(tr("Update refused: the file is too large.", "Mise à jour refusée : le fichier est trop gros.").into());
    }
    let mut h = Http::new().map_err(|_| coupe())?;
    let adresse = format!("/{DEPOT}/releases/download/{}/{}", o.etiquette, o.zip());
    // La signature d'abord : sans elle, inutile de télécharger le reste.
    h.max = 1024;
    let r = h.get(&s.fichiers, &format!("{adresse}.sig")).map_err(|_| coupe())?;
    let signature = match r.status {
        200 => r.body,
        404 => return Err(sans()),
        _ => return Err(coupe()),
    };
    h.max = o.taille as usize;
    h.recus = Some(&RECUS);
    let r = h.get(&s.fichiers, &adresse).map_err(|_| coupe())?;
    if r.status != 200 || r.body.len() as u64 != o.taille {
        return Err(coupe());
    }
    if signature.trim_ascii().is_empty() {
        return Err(sans());
    }
    if !signature_juste(&r.body, &signature, cle) {
        return Err(tr("Update refused: its signature is wrong. The file does not come from the author.", "Mise à jour refusée : sa signature est fausse. Le fichier ne vient pas de l'auteur.").into());
    }
    Ok(r.body)
}

fn hexa<const N: usize>(t: &[u8]) -> Option<[u8; N]> {
    let t = std::str::from_utf8(t).ok()?.trim();
    if t.len() != 2 * N || !t.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let mut r = [0; N];
    for (i, o) in r.iter_mut().enumerate() {
        *o = u8::from_str_radix(&t[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(r)
}

fn signature_juste(zip: &[u8], signature: &[u8], cle: &str) -> bool {
    let (Some(s), Some(c)) = (hexa::<64>(signature), hexa::<32>(cle.as_bytes())) else { return false };
    ed25519_compact::PublicKey::new(c).verify(zip, &ed25519_compact::Signature::new(s)).is_ok()
}

// ---------------------------------------------------------------- préparation, sans toucher à la version en place

/// Le dossier du programme et le nom de son exe (l'utilisateur a pu le renommer).
fn lieu() -> Option<(PathBuf, OsString)> {
    let exe = std::env::current_exe().ok()?;
    Some((exe.parent()?.into(), exe.file_name()?.into()))
}

fn ecriture(e: &io::Error, racine: &Path) -> String {
    // 39 : ERROR_HANDLE_DISK_FULL.
    if e.kind() == io::ErrorKind::StorageFull || e.raw_os_error() == Some(39) {
        tr("Not enough free disk space for the update. Nothing has changed; free some space, then try again.", "Pas assez de place sur le disque pour la mise à jour. Rien n'a changé ; libérez de la place, puis réessayez.").into()
    } else if anglais() {
        format!("The program's folder cannot be changed: {}\nMove this whole folder somewhere you own, for example your Documents, start the program from there, then try again. Or download the new version here: {}\n({e})", racine.display(), page())
    } else {
        format!("Le dossier du programme n'est pas modifiable : {}\nDéplacez tout ce dossier dans un endroit à vous, par exemple Documents, lancez le programme de là, puis réessayez. Ou téléchargez la nouvelle version ici : {}\n({e})", racine.display(), page())
    }
}

/// Le dossier se laisse-t-il modifier ? À savoir avant de télécharger.
fn modifiable(racine: &Path, exe: &OsStr) -> io::Result<()> {
    let maj = racine.join(DOSSIER);
    std::fs::create_dir_all(&maj)?;
    std::fs::write(maj.join("essai.tmp"), b"essai")?;
    std::fs::rename(maj.join("essai.tmp"), racine.join("wonderpane-maj.tmp"))?;
    std::fs::remove_file(racine.join("wonderpane-maj.tmp"))?;
    std::fs::metadata(racine.join(exe)).map(|_| ())
}

fn place_libre(d: &Path) -> io::Result<u64> {
    let mut n = 0;
    unsafe { windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(&windows::core::HSTRING::from(d.as_os_str()), Some(&mut n), None, None) }.map_err(|_| io::Error::last_os_error())?;
    Ok(n)
}

/// Écrit un fichier neuf, jusqu'au disque : une coupure de courant ne laisse pas un programme à moitié écrit.
fn ecrire_neuf(p: &Path, o: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(p)?;
    f.write_all(o)?;
    f.sync_all()
}

fn vider(d: &Path) -> io::Result<()> {
    match std::fs::remove_dir_all(d) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => std::fs::create_dir_all(d),
    }
}

/// Range la version d'avant à la corbeille : elle peut contenir des fichiers de la personne, remplacés par les nôtres.
/// La corbeille peut poser une question (disque sans corbeille) : `muet` s'en passe.
fn ranger(ancien: &Path, muet: bool) -> io::Result<()> {
    // Les essais n'envoient rien à la vraie corbeille.
    if ancien.exists() && !muet && !cfg!(test) {
        unsafe { crate::retirer::corbeille(&[ancien.into()]) };
    }
    // Pas de corbeille ici : gardée à côté, jamais effacée.
    if ancien.exists() {
        let t = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_millis());
        std::fs::rename(ancien, ancien.with_file_name(format!("ancien-{t}")))?;
    }
    std::fs::create_dir_all(ancien)
}

/// Une copie d'un fichier en lecture seule l'est aussi, et ne se laisse ni remplacer ni retirer.
fn inscriptible(p: &Path) -> io::Result<()> {
    let mut droits = std::fs::metadata(p)?.permissions();
    if droits.readonly() {
        #[allow(clippy::permissions_set_readonly_false)] // Windows seulement : un simple attribut
        droits.set_readonly(false);
        std::fs::set_permissions(p, droits)?;
    }
    Ok(())
}

/// Télécharge, contrôle et range la nouvelle version dans `wonderpane-maj\`.
fn obtenir(s: &Source, o: &Offre) -> Result<(), String> {
    let (racine, exe) = lieu().ok_or("?")?;
    if !racine.join("images").is_dir() {
        return Err(format!("{} {}", tr("The images folder is not next to the program. Download the whole new version here:", "Le dossier images n'est pas à côté du programme. Téléchargez toute la nouvelle version ici :"), page()));
    }
    modifiable(&racine, &exe).map_err(|e| ecriture(&e, &racine))?;
    let zip = telecharger(s, o, if cfg!(feature = "essai-maj") { CLE_ESSAI } else { CLE_PUBLIQUE })?;
    let libre = place_libre(&racine).map_err(|e| ecriture(&e, &racine))?;
    preparer(&racine, &exe, &zip, &o.version, VERSION, libre, &mut ecrire_neuf)
}

type Ecrire<'a> = &'a mut dyn FnMut(&Path, &[u8]) -> io::Result<()>;

fn preparer(racine: &Path, exe: &OsStr, zip: &[u8], version: &str, ici: &str, libre: u64, ecrire: Ecrire) -> Result<(), String> {
    let maj = racine.join(DOSSIER);
    let (neuf, ancien) = (maj.join("nouveau"), maj.join("ancien"));
    let r = (|| {
        // Sans liste, un retour en arrière ne déplace rien : celle d'avant ne va plus avec `nouveau`.
        let _ = std::fs::remove_file(maj.join("liste.txt"));
        vider(&neuf).map_err(|e| ecriture(&e, racine))?;
        let liste = deballer(zip, version, ici, &neuf, libre, ecrire).map_err(|e| match e {
            Refus::Archive(m) => m,
            Refus::Disque(e) => ecriture(&e, racine),
        })?;
        (|| {
            ecrire_neuf(&maj.join("liste.txt"), liste.join("\n").as_bytes())?;
            ranger(&ancien, false)?;
            for copie in [ancien.join(exe), maj.join(RELAIS)] {
                std::fs::copy(racine.join(exe), &copie)?;
                inscriptible(&copie)?;
            }
            Ok(())
        })()
        .map_err(|e| ecriture(&e, racine))
    })();
    if r.is_err() {
        let _ = std::fs::remove_dir_all(&neuf);
    }
    r
}

enum Refus {
    Archive(String),
    Disque(io::Error),
}

/// Déballe un zip déjà vérifié et rend la liste de ses fichiers, sauf le programme. La signature ne dispense de rien : tous les noms et toutes les tailles sont contrôlés.
fn deballer(zip: &[u8], version: &str, ici: &str, dossier: &Path, libre: u64, ecrire: Ecrire) -> Result<Vec<String>, Refus> {
    let refus = |en: &str, fr: &str, quoi: &str| Refus::Archive(format!("{} {} {quoi}", tr("Update refused:", "Mise à jour refusée :"), tr(en, fr)).trim_end().to_string());
    let illisible = || refus("the archive is damaged.", "l'archive est abîmée.", "");
    match crate::theme_zip::entrees_annoncees(&mut io::Cursor::new(zip), zip.len() as u64) {
        Ok(Some(n)) if n > MAX_ENTREES => return Err(refus("too many files.", "trop de fichiers.", "")),
        Ok(Some(_)) => {}
        _ => return Err(illisible()),
    }
    let config = zip::read::Config { archive_offset: zip::read::ArchiveOffset::Known(0) };
    let mut a = zip::ZipArchive::with_config(config, io::Cursor::new(zip)).map_err(|_| illisible())?;

    // Tous les noms avant la première écriture.
    let mut vus = std::collections::HashSet::new();
    let mut annonce = 0u64;
    let mut noms = Vec::new();
    for i in 0..a.len() {
        let e = a.by_index(i).map_err(|_| illisible())?;
        let chemin = e.name().map_err(|_| illisible())?.replace('\\', "/");
        if e.is_symlink() {
            return Err(refus("links are not allowed:", "les liens sont interdits :", &chemin));
        }
        let Some(chemin) = chemin.strip_prefix(RACINE_ZIP) else {
            return Err(refus("unexpected file:", "fichier inattendu :", &chemin));
        };
        let parties: Vec<&str> = chemin.strip_suffix('/').unwrap_or(chemin).split('/').collect();
        let admis = match parties[..] {
            [_, _, ..] => parties[0] == "images",
            _ if chemin.ends_with('/') => parties[0] == "images",
            _ => parties[0] == EXE || [".md", ".txt"].iter().any(|x| parties[0].ends_with(x)),
        };
        if !admis || parties.len() > MAX_NIVEAUX || !parties.iter().all(|p| nom_sur(p)) || !vus.insert(chemin.to_lowercase()) {
            return Err(refus("unexpected file:", "fichier inattendu :", chemin));
        }
        annonce = annonce.saturating_add(e.size());
        noms.push((!chemin.ends_with('/')).then(|| parties.join("/")));
    }
    let position = |n: &str| noms.iter().position(|x| x.as_deref() == Some(n));
    let (Some(_), Some(texte), true) = (position(EXE), position("version.txt"), noms.iter().flatten().any(|n| n.starts_with("images/"))) else {
        return Err(refus("files are missing.", "il manque des fichiers.", ""));
    };
    if annonce > MAX_TOTAL {
        return Err(refus("the content is too large.", "le contenu est trop gros.", ""));
    }

    // La taille annoncée peut mentir : on compte ce qui sort vraiment.
    let mut total = 0;
    let mut lire = |i: usize, max: u64| {
        let max = max.min(MAX_TOTAL - total);
        let mut o = Vec::new();
        a.by_index(i).map_err(|_| illisible())?.take(max + 1).read_to_end(&mut o).map_err(|_| illisible())?;
        total += o.len() as u64;
        if o.len() as u64 > max { Err(refus("the content is too large.", "le contenu est trop gros.", "")) } else { Ok(o) }
    };
    // La version signée avec le reste : une ancienne release renommée ne passe pas.
    let signee = String::from_utf8(lire(texte, 100)?).unwrap_or_default().trim().to_string();
    if signee != version || !plus_recente(&signee, ici) {
        return Err(refus("it is not newer than this version, or not the one announced:", "elle n'est pas plus récente que celle-ci, ou pas celle annoncée :", &signee.chars().filter(|c| !c.is_control()).collect::<String>()));
    }
    // De quoi écrire la nouvelle version et garder l'ancien programme en double.
    if libre < annonce.saturating_mul(2) {
        return Err(Refus::Disque(io::ErrorKind::StorageFull.into()));
    }
    for (i, n) in noms.iter().enumerate() {
        let Some(n) = n else { continue };
        let o = lire(i, MAX_FICHIER)?;
        if n == EXE && !o.starts_with(b"MZ") {
            return Err(refus("the program is damaged.", "le programme est abîmé.", ""));
        }
        let p = dossier.join(n);
        p.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| ecrire(&p, &o)).map_err(Refus::Disque)?;
    }
    Ok(noms.into_iter().flatten().filter(|n| n != EXE).collect())
}

// ---------------------------------------------------------------- échange, par le relais

/// `etat.txt` : « echange », « attente », « ok », « echec » ou « occupe », puis la version visée.
fn noter(racine: &Path, quoi: &str, version: &str) -> io::Result<()> {
    crate::config::ecrire_fichier(&racine.join(DOSSIER).join("etat.txt"), &format!("{quoi} {version}\n"))
}

fn lire_etat(racine: &Path) -> Option<(String, String)> {
    let t = std::fs::read_to_string(racine.join(DOSSIER).join("etat.txt")).ok()?;
    let mut m = t.split_whitespace();
    Some((m.next()?.into(), m.next()?.into()))
}

/// Une fois « ok » écrit. `etat.txt` en dernier : ce qui est encore tenu sera retiré au prochain démarrage.
fn nettoyer(racine: &Path, reglages: Option<&Path>) {
    let maj = racine.join(DOSSIER);
    for n in REGLAGES {
        let _ = reglages.map(|d| std::fs::remove_file(copie_reglages(d, n)));
    }
    let _ = std::fs::remove_file(maj.join("liste.txt"));
    let _ = std::fs::remove_file(maj.join(RELAIS));
    let _ = std::fs::remove_dir_all(maj.join("nouveau"));
    if !maj.join(RELAIS).exists() && !maj.join("nouveau").exists() {
        let _ = std::fs::remove_file(maj.join("etat.txt"));
    }
}

fn copie_reglages(d: &Path, n: &str) -> PathBuf {
    d.join(format!("{n}.avant-maj"))
}

fn sauver_reglages(d: &Path) -> io::Result<()> {
    for n in REGLAGES {
        let copie = copie_reglages(d, n);
        match std::fs::copy(d.join(n), &copie) {
            // Rien à garder : une copie d'une fois précédente ne doit pas resservir.
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let _ = std::fs::remove_file(copie);
            }
            r => _ = r?,
        }
    }
    Ok(())
}

fn remettre_reglages(d: &Path) {
    for n in REGLAGES {
        let copie = copie_reglages(d, n);
        if copie.is_file() {
            let _ = insister(Duration::from_secs(3), || std::fs::rename(&copie, d.join(n)));
        }
    }
}

fn passer_la_main(version: &str) -> io::Result<()> {
    let (racine, exe) = lieu().ok_or(io::ErrorKind::NotFound)?;
    sauver_reglages(&crate::config::dossier().ok_or(io::ErrorKind::NotFound)?)?;
    std::process::Command::new(racine.join(DOSSIER).join(RELAIS))
        .args(["--maj-relais", &std::process::id().to_string(), version])
        .arg(exe)
        .args(crate::options_relance())
        .spawn()
        .map(|_| ())
}

/// Réessaie tant que Windows refuse (fichier tenu), jusqu'à `patience`.
fn insister<T>(patience: Duration, mut f: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let debut = Instant::now();
    loop {
        match f() {
            // 32, 33 : fichier utilisé ou verrouillé.
            Err(e) if (e.kind() == io::ErrorKind::PermissionDenied || matches!(e.raw_os_error(), Some(32 | 33))) && debut.elapsed() < patience => {
                std::thread::sleep(Duration::from_millis(200));
            }
            r => return r,
        }
    }
}

/// Les fichiers de la nouvelle version, sauf le programme.
fn liste(racine: &Path) -> io::Result<Vec<String>> {
    Ok(std::fs::read_to_string(racine.join(DOSSIER).join("liste.txt"))?.lines().map(String::from).collect())
}

fn deplacer(de: &Path, vers: &Path, patience: Duration) -> io::Result<()> {
    vers.parent().map_or(Ok(()), std::fs::create_dir_all)?;
    insister(patience, || std::fs::rename(de, vers))
}

/// Des renommages seulement, sur le même disque : rien à écrire, donc rien qui manque de place. Un par un, d'après la liste :
/// les autres fichiers du dossier ne bougent pas. L'exe en dernier et d'un seul coup, pour que le raccourci et le démarrage
/// de Windows trouvent toujours un programme.
fn echanger(racine: &Path, exe: &OsStr, patience: Duration) -> io::Result<()> {
    let (neuf, ancien) = (racine.join(DOSSIER).join("nouveau"), racine.join(DOSSIER).join("ancien"));
    if !neuf.join(EXE).is_file() || !ancien.join(exe).is_file() {
        return Err(io::ErrorKind::NotFound.into());
    }
    // Tenu (autre copie, antivirus) : à savoir avant de déplacer quoi que ce soit.
    inscriptible(&racine.join(exe))?;
    insister(patience, || std::fs::OpenOptions::new().write(true).open(racine.join(exe)))?;
    echanger_liste(racine, patience)?;
    insister(patience, || std::fs::rename(neuf.join(EXE), racine.join(exe)))
}

/// Tout sauf le programme.
fn echanger_liste(racine: &Path, patience: Duration) -> io::Result<()> {
    let (neuf, ancien) = (racine.join(DOSSIER).join("nouveau"), racine.join(DOSSIER).join("ancien"));
    for n in liste(racine)? {
        if racine.join(&n).try_exists()? {
            deplacer(&racine.join(&n), &ancien.join(&n), patience)?;
        }
        deplacer(&neuf.join(&n), &racine.join(&n), patience)?;
    }
    Ok(())
}

/// Remet l'ancienne version, où que l'échange se soit arrêté. Sans `exe` : le programme en place est déjà l'ancien.
/// Un fichier tenu n'empêche pas de remettre les autres ; la première erreur est rendue à la fin.
fn retablir(racine: &Path, exe: Option<&OsStr>, patience: Duration) -> io::Result<()> {
    let (neuf, ancien) = (racine.join(DOSSIER).join("nouveau"), racine.join(DOSSIER).join("ancien"));
    let debut = Instant::now();
    let reste = || patience.saturating_sub(debut.elapsed());
    // Le nouveau programme encore dans `nouveau` : celui en place n'a pas été remplacé.
    let exe = exe.filter(|e| !neuf.join(EXE).exists() && ancien.join(e).is_file());
    let mut r = exe.map_or(Ok(()), |exe| insister(patience, || std::fs::rename(ancien.join(exe), racine.join(exe))));
    for n in liste(racine)? {
        let (ici, neuf, ancien) = (racine.join(&n), neuf.join(&n), ancien.join(&n));
        let un = (|| {
            // Absent de `nouveau` : celui en place est le nouveau.
            if !neuf.try_exists()? && ici.try_exists()? {
                deplacer(&ici, &neuf, reste())?;
            }
            if ancien.try_exists()? {
                return deplacer(&ancien, &ici, reste());
            }
            // Un dossier venu avec la nouvelle version, s'il est vide.
            let _ = ici.parent().map(std::fs::remove_dir);
            Ok(())
        })();
        r = r.and(un);
    }
    r
}

/// Échange, lance, surveille, et revient en arrière si la nouvelle version ne démarre pas. Err : l'ancienne n'a pas pu être remise.
fn relayer(racine: &Path, exe: &OsStr, version: &str, options: &[OsString], reglages: Option<&Path>, patience: Duration, delai: Duration) -> io::Result<()> {
    let lancer = || std::process::Command::new(racine.join(exe)).args(options).spawn();
    let quoi = match noter(racine, "echange", version).and_then(|_| echanger(racine, exe, patience)) {
        Err(_) => "occupe",
        Ok(()) => {
            let _ = noter(racine, "attente", version);
            if lancer().is_ok_and(|p| a_demarre(p, racine, version, delai)) {
                return Ok(());
            }
            "echec"
        }
    };
    let r = retablir(racine, Some(exe), patience);
    if let Some(d) = reglages {
        remettre_reglages(d);
    }
    let _ = noter(racine, quoi, version);
    let _ = lancer();
    r
}

/// Vrai dès que la nouvelle version a écrit « ok ». Un arrêt sans erreur n'est pas un échec : elle a pu se relancer
/// elle-même (écran branché), ou une copie ouverte à la main est passée devant.
fn a_demarre(mut p: std::process::Child, racine: &Path, version: &str, delai: Duration) -> bool {
    let debut = Instant::now();
    while debut.elapsed() < delai {
        if lire_etat(racine).is_some_and(|(quoi, v)| quoi == "ok" && v == version) {
            return true;
        }
        if matches!(p.try_wait(), Ok(Some(s)) if !s.success()) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let _ = p.kill();
    let _ = p.wait();
    false
}

#[cfg(test)]
#[path = "maj_tests.rs"]
mod tests;
