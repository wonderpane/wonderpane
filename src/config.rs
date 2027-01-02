// Réglages : un jeu par écran + des réglages généraux, dans %APPDATA%\Hublot\reglages.ini.
use std::path::{Path, PathBuf};

use crate::cerveau::Cfg;
use crate::scenes::Scene;

pub const MAX_ECRANS: usize = 8;
pub const AUCUNE: u8 = 0;
pub const CERVEAU: u8 = 1;
pub const SUIVI: u8 = 2;
pub const PERFS: u8 = 3;
pub const ACTIONS: u8 = 4;
pub const CIEL: u8 = 5;
pub const MUSIQUE: u8 = 6;
pub const ATELIER: u8 = 7;
pub const HORLOGE: u8 = 8;
pub const PAGES: [&str; 9] = ["Aucune", "Cerveau", "Suivi", "Performances", "Actions", "Ciel", "Musique", "Atelier", "Horloge"];

/// Suivi et Actions n'existent que dans la version `perso`.
pub fn existe(page: u8) -> bool {
    page <= HORLOGE && (cfg!(feature = "perso") || (page != SUIVI && page != ACTIONS))
}

/// Cerveau et Atelier demandent en plus l'option « J'utilise Obsidian ».
pub fn disponible(page: u8) -> bool {
    proposee(page, crate::perso::obsidian().actif)
}

fn proposee(page: u8, obsidian: bool) -> bool {
    existe(page) && (obsidian || (page != CERVEAU && page != ATELIER))
}

/// Les pages proposées dans les réglages, « Aucune » comprise.
pub fn choix_pages() -> Vec<u8> {
    (AUCUNE..=HORLOGE).filter(|&p| disponible(p)).collect()
}
/// Bits d'alternance possibles (un par page, sauf « Aucune »).
fn masque_pages() -> u16 {
    choix_pages().into_iter().filter(|&p| p != AUCUNE).fold(0, |m, p| m | 1 << p)
}
/// Durées d'alternance entre pages, en secondes.
pub const ALTERNANCES: [u64; 4] = [30, 60, 300, 900];
pub const PERF_PERIODES: [u64; 4] = [1, 2, 3, 5];

#[derive(Clone, Copy, PartialEq)]
pub struct Ecran {
    pub page: u8,
    pub cerveau: Cfg,
    pub suivi_anim: usize, // 0 aucune, 1 discrètes (10 i/s), 2 fluides (20 i/s)
    pub suivi_frise: bool,
    pub perf_periode: usize,
    pub perf_programmes: bool,
    pub perf_sombre: bool,
    pub ciel: u8, // options de la page Ciel (voir ciel.rs)
    pub musique: u8, // options de la page Musique (voir musique.rs)
    pub atelier: u8, // options de la page Atelier (voir atelier.rs)
    pub alternance: u16, // pages en alternance avec la principale (un bit par numéro de page)
    pub alternance_duree: usize,
}

impl Ecran {
    pub const DEFAULT: Ecran = Ecran {
        page: if cfg!(feature = "perso") { CERVEAU } else { HORLOGE },
        cerveau: Cfg::DEFAULT,
        suivi_anim: 1,
        suivi_frise: true,
        perf_periode: 1,
        perf_programmes: true,
        perf_sombre: false,
        ciel: 7,
        musique: 3,
        atelier: 3,
        alternance: 0,
        alternance_duree: 1,
    };
}

#[derive(Clone, Copy, PartialEq)]
pub struct Config {
    pub ecrans: [Ecran; MAX_ECRANS],
    /// Ce que montre la page Performances.
    pub perfs: crate::perfs::Choix,
    pub luminosite: usize,
    pub fluidite_max: usize,
    pub pause_auto: bool,
    pub devant: bool,
    pub theme: usize, // rang dans commun::THEMES
    pub theme_hasard: bool, // un autre thème à chaque démarrage
    pub masque: bool,
    pub chat: bool,
    pub chat_poursuite: bool,
    pub chat_sol: bool,
    pub chat_discret: bool,
    pub chat_collier: bool,
    pub chat_taille: usize,
    pub chat_ecran: usize, // 0 = écran principal, sinon numéro d'écran
    pub chat_materiel: u64, // l'écran choisi, par son matériel (moniteurs::empreinte) ; 0 : on s'en tient au numéro
    pub fenetre: [i32; 4], // x, y, largeur, hauteur (0 = jamais ouverte)
    pub effets: bool,
    pub effets_intensite: usize,
    /// Fondu enchaîné au changement de page.
    pub transitions: bool,
    pub actions_tri: usize,
    pub actions_compte: usize,
    pub actions_euros: bool,
    pub effets_essai: usize, // 0 = météo réelle
    pub messages: bool,
    pub calme_debut: u8,
    pub calme_fin: u8,
    pub scenes_actives: bool,
    pub scenes: [Scene; 3],
    pub scene_appliquee: usize, // 3 = aucune encore
    pub panne_suivi: bool,
    pub panne_ecran: usize, // rang de l'écran, de gauche à droite
    pub musique_auto: bool, // montrer la page Musique quand ça joue
    pub musique_ecran: usize,
    /// Recherche quotidienne d'une nouvelle version (voir maj.rs).
    pub avis_version: bool,
    /// « Recevoir les versions d'essai ».
    pub versions_essai: bool,
    pub langue: u8, // 0 = celle de Windows, 1 = anglais, 2 = français (voir langue.rs)
    pub temperature: u8, // 0 = selon le pays, 1 = °C, 2 = °F (voir unites.rs)
    pub autre_fond_vu: bool, // un autre fond animé tourne aussi, et on a choisi de garder celui-ci (voir materiel.rs)
    /// « Tous les réglages » : la fenêtre montre tout (d'origine), sinon l'essentiel.
    pub avance: bool,
}

impl Config {
    pub const DEFAULT: Config = Config {
        ecrans: [Ecran::DEFAULT; MAX_ECRANS],
        perfs: crate::perfs::Choix::DEFAUT,
        luminosite: 0,
        fluidite_max: 3,
        pause_auto: true,
        devant: false,
        theme: 5,
        theme_hasard: false,
        masque: false,
        chat: false,
        chat_poursuite: false,
        chat_sol: false,
        chat_discret: false,
        chat_collier: true,
        chat_taille: 1,
        chat_ecran: 0,
        chat_materiel: 0,
        fenetre: [0; 4],
        effets: true,
        effets_intensite: 1,
        transitions: true,
        actions_tri: 0,
        actions_compte: 0,
        actions_euros: false,
        effets_essai: 0,
        messages: true,
        calme_debut: 22,
        calme_fin: 8,
        scenes_actives: true,
        scenes: [Scene::VIDE; 3],
        scene_appliquee: 3,
        panne_suivi: true,
        panne_ecran: 0,
        musique_auto: false,
        musique_ecran: 0,
        avis_version: true,
        versions_essai: false,
        langue: 0,
        temperature: 0,
        autre_fond_vu: false,
        avance: true,
    };
}

static PROFIL: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
/// « Tout retirer » : plus rien n'est lu ni écrit jusqu'à l'arrêt.
static FERME: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// `--apercu` sans `--profil` : aucun dossier, rien n'est lu ni écrit.
static SANS_DOSSIER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Le dossier donné par `--profil <dossier>`.
pub fn profil() -> Option<&'static PathBuf> {
    PROFIL
        .get_or_init(|| {
            let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
            let i = args.iter().position(|a| a == "--profil")?;
            args.get(i + 1).map(|d| std::path::absolute(d).unwrap_or_else(|_| d.into()))
        })
        .as_ref()
}

/// Le chemin réel : jonctions, noms courts, `..` et majuscules résolus. Ce qui n'existe pas encore est gardé tel quel.
/// None : un lien dont la cible ne se lit pas.
fn reel(p: &Path) -> Option<PathBuf> {
    let p = std::path::absolute(p).or_else(|_| std::env::current_dir()).ok()?;
    for a in p.ancestors() {
        match a.canonicalize() {
            Ok(r) => return Some(r.join(p.strip_prefix(a).ok()?)),
            Err(_) if a.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) => return None,
            Err(_) => {}
        }
    }
    Some(p)
}

/// Disque et numéro d'un dossier : les mêmes par un lecteur réseau ou `subst`.
fn numero(d: &Path) -> Option<(u32, u32, u32)> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS};
    let f = std::fs::OpenOptions::new().access_mode(0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0).open(d).ok()?;
    let mut i = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(windows::Win32::Foundation::HANDLE(f.as_raw_handle()), &mut i) }.ok()?;
    Some((i.dwVolumeSerialNumber, i.nFileIndexHigh, i.nFileIndexLow))
}

/// Vrai si `d` est `interdit` ou un de ses sous-dossiers, quelle que soit la façon de l'écrire.
fn dedans(d: &Path, interdit: &Path) -> bool {
    let (Some(d), Some(interdit)) = (reel(d), reel(interdit)) else { return true };
    let minuscules = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    let n = numero(&interdit);
    minuscules(&d).starts_with(minuscules(&interdit)) || (n.is_some() && d.ancestors().any(|a| numero(a) == n))
}

/// Version publique : un `--profil` placé dans les réglages de la version privée. À vérifier avant toute lecture.
pub fn profil_interdit() -> bool {
    if cfg!(feature = "perso") {
        return false;
    }
    let (Some(p), Some(a)) = (profil(), std::env::var_os("APPDATA")) else { return false };
    dedans(p, &Path::new(&a).join(crate::nom::DOSSIER_PRIVE))
}

pub fn sans_dossier() {
    SANS_DOSSIER.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub fn fermer() {
    FERME.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub fn fermee() -> bool {
    FERME.load(std::sync::atomic::Ordering::Relaxed)
}

fn copier(de: &std::path::Path, vers: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(vers)?;
    for e in std::fs::read_dir(de)? {
        let e = e?;
        if e.file_type()?.is_dir() {
            copier(&e.path(), &vers.join(e.file_name()))?;
        } else if !vers.join(e.file_name()).exists() {
            std::fs::copy(e.path(), vers.join(e.file_name()))?;
        }
    }
    Ok(())
}

/// Version `perso` seulement : copier les réglages d'avant (rien n'est déplacé ni supprimé).
/// Sans profil : de FondGraphe vers Hublot. Avec `--profil` : de `%APPDATA%\Hublot` vers le profil.
pub fn reprendre_ancien_dossier() {
    if !cfg!(feature = "perso") {
        return;
    }
    let (Some(appdata), Some(neuf)) = (std::env::var_os("APPDATA").map(PathBuf::from), dossier()) else { return };
    let ancien = appdata.join(if profil().is_some() { crate::nom::NOM } else { "FondGraphe" });
    // Tant qu'aucun réglage n'est écrit au nouvel endroit (le dossier peut déjà exister, vide).
    if ancien.is_dir() && !neuf.join("reglages.ini").exists() {
        let _ = copier(&ancien, &neuf);
    }
}

pub fn dossier() -> Option<PathBuf> {
    let d = match profil() {
        _ if fermee() => return None,
        Some(p) => p.clone(),
        None if cfg!(test) || SANS_DOSSIER.load(std::sync::atomic::Ordering::Relaxed) => return None,
        None => PathBuf::from(std::env::var_os("APPDATA")?).join(crate::nom::NOM),
    };
    let _ = std::fs::create_dir_all(&d);
    Some(d)
}

/// Écrit à côté puis renomme : un arrêt en pleine écriture ne laisse jamais un fichier vide ou coupé.
pub fn ecrire_fichier(p: &std::path::Path, texte: &str) -> std::io::Result<()> {
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, texte)?;
    std::fs::rename(&tmp, p)
}

/// Un octet abîmé ou un fichier tenu un instant par un autre programme ne remet pas les réglages à zéro
/// (ils seraient réécrits aussitôt). None : le fichier n'existe pas, ou reste illisible.
fn lire_fichier(p: &std::path::Path) -> Option<String> {
    for _ in 0..20 {
        match std::fs::read(p) {
            Ok(o) => return Some(String::from_utf8_lossy(&o).trim_start_matches('\u{feff}').into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(100)),
        }
    }
    None
}

fn cerveau_cle(c: &mut Cfg, k: &str, n: u64) -> bool {
    let v = n as usize;
    match k {
        "style" => c.style = v.min(5),
        "mix_noeuds" => c.mix_nodes = v.min(6),
        "mix_liens" => c.mix_links = v.min(6),
        "mix_impulsions" => c.mix_pulses = v.min(6),
        "panorama" => c.panorama = n != 0,
        "jour_nuit" => c.auto_daynight = n != 0,
        "curseur" => c.cursor_react = n != 0,
        "vitesse" => c.speed = v.min(3),
        "amplitude" => c.amp = v.min(3),
        "fluidite" => c.fps = v.min(3),
        "teinte" => c.tint = v.min(4),
        "taille" => c.size = v.min(2),
        "elements" => c.elems = (n as u32) & 0x3FF,
        _ => return false,
    }
    true
}

pub fn lire(txt: &str) -> Config {
    let mut c = Config::DEFAULT;
    let paires: Vec<(&str, &str)> = txt.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim(), v.trim())).collect();
    if !paires.iter().any(|&(k, _)| k == "version") {
        // Ancien format (un seul réglage pour tout) : appliqué à tous les écrans.
        let mut cfg = Cfg::DEFAULT;
        let mut masque = u64::MAX;
        for &(k, v) in &paires {
            let n: u64 = v.parse().unwrap_or(0);
            if !cerveau_cle(&mut cfg, k, n) {
                match k {
                    "luminosite" => c.luminosite = (n as usize).min(4),
                    "ecrans" => masque = n,
                    _ => {}
                }
            }
        }
        for (i, e) in c.ecrans.iter_mut().enumerate() {
            e.cerveau = cfg;
            e.page = if (masque >> i) & 1 == 1 { CERVEAU } else { AUCUNE };
        }
        crate::scenes::initialiser(&mut c);
        return c;
    }
    let mut scenes_lues = false;
    let mut theme_perdu = false;
    for &(k, v) in &paires {
        let n: u64 = v.parse().unwrap_or(0);
        if let Some((i, cle)) = k.strip_prefix("scene").and_then(|r| r.split_once('.')) {
            let Some(i) = i.parse::<usize>().ok().filter(|&i| (1..=3).contains(&i)) else { continue };
            let s = &mut c.scenes[i - 1];
            scenes_lues = true;
            fn liste<T: std::str::FromStr + Default + Copy>(d: &mut [T], v: &str) {
                for (d, x) in d.iter_mut().zip(v.split(',')) {
                    *d = x.trim().parse().unwrap_or_default();
                }
            }
            match cle {
                "debut" => s.debut = (n as u8).min(23),
                "luminosite" => s.luminosite = (n as usize).min(4),
                "pages" => liste(&mut s.pages, v),
                "alternance" => liste(&mut s.alternance, v),
                "durees" => liste(&mut s.durees, v),
                _ => {}
            }
            continue;
        }
        if let Some((e, cle)) = k.strip_prefix("ecran").and_then(|r| r.split_once('.')) {
            let Some(e) = e.parse::<usize>().ok().filter(|&e| e >= 1 && e <= MAX_ECRANS) else { continue };
            let e = &mut c.ecrans[e - 1];
            if !cerveau_cle(&mut e.cerveau, cle, n) {
                match cle {
                    "page" => e.page = Some(n as u8).filter(|&p| disponible(p)).unwrap_or(HORLOGE),
                    "ciel" => e.ciel = (n as u8) & 7,
                    "musique" => e.musique = (n as u8) & 3,
                    "atelier" => e.atelier = (n as u8) & 3,
                    "alternance" => e.alternance = (n as u16) & masque_pages(),
                    "alternance_duree" => e.alternance_duree = (n as usize).min(ALTERNANCES.len() - 1),
                    "suivi_anim" => e.suivi_anim = (n as usize).min(2),
                    "suivi_frise" => e.suivi_frise = n != 0,
                    "perf_periode" => e.perf_periode = (n as usize).min(PERF_PERIODES.len() - 1),
                    "perf_programmes" => e.perf_programmes = n != 0,
                    "perf_sombre" => e.perf_sombre = n != 0,
                    _ => {}
                }
            }
            continue;
        }
        match k {
            "luminosite" => c.luminosite = (n as usize).min(4),
            "fluidite_max" => c.fluidite_max = (n as usize).min(3),
            "pause_auto" => c.pause_auto = n != 0,
            "transitions" => c.transitions = n != 0,
            "actions_tri" => c.actions_tri = (n as usize).min(3),
            "actions_compte" => c.actions_compte = (n as usize).min(32),
            "actions_euros" => c.actions_euros = n != 0,
            "devant" => c.devant = n != 0,
            "theme" => c.theme = crate::themes::valide((n as usize).min(5)),
            // Après `theme` : un thème déposé ou importé se retrouve par son dossier.
            "theme_dossier" => match crate::themes::rang(v) {
                Some(t) => c.theme = t,
                // Écarté pour une erreur dans son theme.toml : il reviendra une fois réparé, ses réglages aussi.
                None => theme_perdu = !crate::themes::ignores().iter().any(|i| i.0 == v),
            },
            "theme_hasard" => c.theme_hasard = n != 0,
            "masque" => c.masque = n != 0,
            "effets" => c.effets = n != 0,
            "effets_intensite" => c.effets_intensite = (n as usize).min(2),
            "effets_essai" => c.effets_essai = (n as usize).min(6),
            "messages" => c.messages = n != 0,
            "calme_debut" => c.calme_debut = (n as u8).min(23),
            "calme_fin" => c.calme_fin = (n as u8).min(23),
            "scenes_actives" => c.scenes_actives = n != 0,
            "scene_appliquee" => c.scene_appliquee = (n as usize).min(3),
            "panne_suivi" => c.panne_suivi = n != 0,
            "panne_ecran" => c.panne_ecran = (n as usize).min(MAX_ECRANS - 1),
            "musique_auto" => c.musique_auto = n != 0,
            "avis_version" => c.avis_version = n != 0,
            "versions_essai" => c.versions_essai = n != 0,
            "langue" => c.langue = (n as u8).min(2),
            "temperature" => c.temperature = (n as u8).min(2),
            "autre_fond_vu" => c.autre_fond_vu = n != 0,
            "avance" => c.avance = n != 0,
            "musique_ecran" => c.musique_ecran = (n as usize).min(MAX_ECRANS - 1),
            "chat" => c.chat = n != 0,
            "chat_poursuite" => c.chat_poursuite = n != 0,
            "chat_sol" => c.chat_sol = n != 0,
            "chat_discret" => c.chat_discret = n != 0,
            "chat_collier" => c.chat_collier = n != 0,
            "chat_taille" => c.chat_taille = (n as usize).min(3),
            "chat_ecran" => c.chat_ecran = (n as usize).min(MAX_ECRANS),
            "chat_materiel" => c.chat_materiel = n,
            "fenetre" => {
                for (d, s) in c.fenetre.iter_mut().zip(v.split(',')) {
                    *d = s.trim().parse().unwrap_or(0);
                }
            }
            _ => c.perfs.lire(k, v),
        }
    }
    // Dossier supprimé ou renommé : le thème de repli vient avec son style du Cerveau.
    if theme_perdu {
        let repli = c.theme;
        choisir_theme(&mut c, repli);
    }
    // Des réglages d'avant les scènes : on les crée à partir de l'affichage en cours.
    if !scenes_lues {
        crate::scenes::initialiser(&mut c);
    }
    for s in &mut c.scenes {
        s.pages.iter_mut().filter(|p| !disponible(**p)).for_each(|p| *p = HORLOGE);
        s.alternance.iter_mut().for_each(|a| *a &= masque_pages());
        s.durees.iter_mut().for_each(|d| *d = (*d).min(ALTERNANCES.len() as u8 - 1));
    }
    c
}

pub fn ecrire(c: &Config) -> String {
    let b = u8::from;
    let f = c.fenetre;
    let mut s = format!(
        "version=2\ntheme={}\nluminosite={}\nfluidite_max={}\npause_auto={}\ndevant={}\nmasque={}\nchat={}\nchat_poursuite={}\nchat_sol={}\nchat_discret={}\nchat_collier={}\nchat_taille={}\nchat_ecran={}\nchat_materiel={}\nfenetre={},{},{},{}\n",
        c.theme,
        c.luminosite,
        c.fluidite_max,
        b(c.pause_auto),
        b(c.devant),
        b(c.masque),
        b(c.chat),
        b(c.chat_poursuite),
        b(c.chat_sol),
        b(c.chat_discret),
        b(c.chat_collier),
        c.chat_taille,
        c.chat_ecran,
        c.chat_materiel,
        f[0],
        f[1],
        f[2],
        f[3]
    );
    s.push_str(&format!(
        "theme_hasard={}\neffets={}\neffets_intensite={}\neffets_essai={}\nmessages={}\ncalme_debut={}\ncalme_fin={}\nscenes_actives={}\nscene_appliquee={}\npanne_suivi={}\npanne_ecran={}\nmusique_auto={}\nmusique_ecran={}\ntransitions={}\nactions_tri={}\nactions_compte={}\nactions_euros={}\nlangue={}\navis_version={}\n",
        b(c.theme_hasard), b(c.effets), c.effets_intensite, c.effets_essai, b(c.messages), c.calme_debut, c.calme_fin, b(c.scenes_actives), c.scene_appliquee, b(c.panne_suivi), c.panne_ecran, b(c.musique_auto), c.musique_ecran, b(c.transitions), c.actions_tri, c.actions_compte, b(c.actions_euros), c.langue, b(c.avis_version)
    ));
    s.push_str(&format!("temperature={}\nautre_fond_vu={}\nversions_essai={}\n", c.temperature, b(c.autre_fond_vu), b(c.versions_essai)));
    s.push_str(&format!("theme_dossier={}\n", crate::themes::theme(c.theme).id));
    s.push_str(&format!("avance={}\n", b(c.avance)));
    s.push_str(&c.perfs.ecrire());
    fn liste<T: ToString>(v: &[T]) -> String {
        v.iter().map(T::to_string).collect::<Vec<_>>().join(",")
    }
    for (i, v) in c.scenes.iter().enumerate() {
        s.push_str(&format!(
            "scene{0}.debut={1}\nscene{0}.luminosite={2}\nscene{0}.pages={3}\nscene{0}.alternance={4}\nscene{0}.durees={5}\n",
            i + 1, v.debut, v.luminosite, liste(&v.pages), liste(&v.alternance), liste(&v.durees)
        ));
    }
    for (i, e) in c.ecrans.iter().enumerate() {
        let p = format!("ecran{}.", i + 1);
        let v = &e.cerveau;
        for (k, n) in [
            ("page", e.page as u64),
            ("style", v.style as u64),
            ("mix_noeuds", v.mix_nodes as u64),
            ("mix_liens", v.mix_links as u64),
            ("mix_impulsions", v.mix_pulses as u64),
            ("panorama", v.panorama as u64),
            ("jour_nuit", v.auto_daynight as u64),
            ("curseur", v.cursor_react as u64),
            ("vitesse", v.speed as u64),
            ("amplitude", v.amp as u64),
            ("fluidite", v.fps as u64),
            ("teinte", v.tint as u64),
            ("taille", v.size as u64),
            ("elements", v.elems as u64),
            ("suivi_anim", e.suivi_anim as u64),
            ("suivi_frise", e.suivi_frise as u64),
            ("perf_periode", e.perf_periode as u64),
            ("perf_programmes", e.perf_programmes as u64),
            ("perf_sombre", e.perf_sombre as u64),
            ("ciel", e.ciel as u64),
            ("musique", e.musique as u64),
            ("atelier", e.atelier as u64),
            ("alternance", e.alternance as u64),
            ("alternance_duree", e.alternance_duree as u64),
        ] {
            s.push_str(&format!("{p}{k}={n}\n"));
        }
    }
    s
}

/// Change de thème partout : décors, style du Cerveau et chat.
pub fn choisir_theme(c: &mut Config, theme: usize) {
    c.theme = crate::themes::valide(theme);
    let t = crate::themes::theme(c.theme);
    for e in c.ecrans.iter_mut() {
        crate::cerveau::suivre_theme(&mut e.cerveau, t);
    }
}

/// Charge les réglages ; le booléen dit si un fichier existait.
pub fn charger() -> (Config, bool) {
    let neuf = || {
        let mut c = Config::DEFAULT;
        crate::scenes::initialiser(&mut c);
        (c, false)
    };
    let Some(d) = dossier() else { return neuf() };
    let Some(txt) = lire_fichier(&d.join("reglages.ini")) else { return neuf() };
    if !txt.contains("version=") {
        let _ = std::fs::write(d.join("reglages.ini.v1"), &txt);
    }
    (lire(&txt), true)
}

pub fn enregistrer(c: &Config) {
    if let Some(d) = dossier() {
        let _ = ecrire_fichier(&d.join("reglages.ini"), &ecrire(c));
        crate::moniteurs::memoriser(c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_profil_dans_le_dossier_prive_est_reconnu() {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        let base = std::env::temp_dir().join(format!("wp profil long {}", std::process::id()));
        let prive = base.join("Roaming").join("Hublot");
        std::fs::create_dir_all(prive.join("essai")).unwrap();
        std::fs::create_dir_all(base.join("Roaming").join("Hublot2")).unwrap();
        let texte = |p: &Path| p.to_string_lossy().into_owned();
        let p = texte(&prive);

        // Nom court 8.3, si ce disque en crée.
        let large: Vec<u16> = prive.as_os_str().encode_wide().chain([0]).collect();
        let mut court = [0u16; 520];
        let n = unsafe { windows::Win32::Storage::FileSystem::GetShortPathNameW(windows::core::PCWSTR(large.as_ptr()), Some(&mut court)) } as usize;
        let court = texte(&PathBuf::from(std::ffi::OsString::from_wide(&court[..n])));
        println!("nom court : {court}");

        // Jonctions : vers le dossier privé, vers un sous-dossier, et une dont la cible manque.
        let jonction = |nom: &str, cible: &Path| {
            let j = base.join(nom);
            let r = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&j).arg(cible).output().unwrap();
            assert!(r.status.success(), "{nom}");
            texte(&j)
        };
        let (j1, j2) = (jonction("j1", &prive), jonction("j2", &prive.join("essai")));
        let perdue = base.join("perdue");
        std::fs::create_dir(&perdue).unwrap();
        let j3 = jonction("j3", &perdue);
        std::fs::remove_dir(&perdue).unwrap();

        let refuses = [
            p.clone(),
            format!("{p}\\"),
            format!("{p}."),
            p.to_uppercase(),
            p.replace('\\', "/"),
            format!("{p}/essai\\pas/encore\\la"),
            format!("{p}2\\../hublot"),
            format!(r"\\?\{p}"),
            format!(r"\\.\{p}\neuf"),
            court.clone(),
            format!("{court}\\neuf"),
            format!("{j1}\\neuf"),
            j2,
            j3,
        ];
        for r in &refuses {
            assert!(dedans(Path::new(r), &prive), "accepté : {r}");
        }
        for a in [format!("{p}2"), format!("{p}\\..\\Wonderpane"), format!("{p}\\.."), texte(&base.join("ailleurs").join("Hublot"))] {
            assert!(!dedans(Path::new(&a), &prive), "refusé : {a}");
        }
        // Chemins relatifs, et un dossier privé qui n'existe pas (rien n'est créé).
        let absent = std::env::current_dir().unwrap().join("wp-absent").join("Hublot");
        assert!(dedans(Path::new(r"wp-absent\x/..\HUBLOT\essai"), &absent) && dedans(Path::new(r".\wp-absent\hublot"), &absent));
        assert!(!dedans(Path::new("wp-absent"), &absent) && !dedans(Path::new(""), &absent));
        assert!(!absent.exists());
        // remove_dir retire la jonction, pas sa cible.
        for j in ["j1", "j2", "j3"] {
            std::fs::remove_dir(base.join(j)).unwrap();
        }
        assert!(prive.join("essai").is_dir());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn cerveau_et_atelier_demandent_obsidian() {
        let vues = |o: bool| (AUCUNE..=HORLOGE).filter(|&p| proposee(p, o)).collect::<Vec<u8>>();
        assert!(!vues(false).contains(&CERVEAU) && !vues(false).contains(&ATELIER));
        assert!(vues(true).contains(&CERVEAU) && vues(true).contains(&ATELIER));
        assert_eq!(vues(true).contains(&SUIVI), cfg!(feature = "perso"));
    }

    #[test]
    fn un_fichier_abime_garde_ses_reglages() {
        let d = std::env::temp_dir().join(format!("reglages-essai-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("reglages.ini");
        assert_eq!(lire_fichier(&p), None);
        std::fs::write(&p, b"\xEF\xBB\xBFversion=2\nluminosite=3\ntheme_dossier=\xE9t\xE9\n").unwrap();
        assert_eq!(lire(&lire_fichier(&p).unwrap()).luminosite, 3);
        ecrire_fichier(&p, "version=2\nluminosite=1\n").unwrap();
        assert_eq!(lire(&lire_fichier(&p).unwrap()).luminosite, 1);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn ancien_format_repris_puis_aller_retour() {
        let ancien = "style=1\npanorama=1\nfluidite=2\nluminosite=3\nelements=1005\necrans=5\n";
        let c = lire(ancien);
        assert_eq!(c.luminosite, 3);
        assert!(!c.versions_essai && lire("version=2\nversions_essai=1\n").versions_essai);
        assert_eq!(c.ecrans[0].page, CERVEAU);
        assert_eq!(c.ecrans[1].page, AUCUNE);
        assert_eq!(c.ecrans[2].cerveau.fps, 2);
        assert_eq!(c.ecrans[2].cerveau.elems, 1005);
        assert!(c.ecrans[2].cerveau.panorama);
        assert!(lire(&ecrire(&c)) == c);
    }

    #[test]
    fn un_theme_supprime_retombe_sur_un_theme_fourni() {
        let c = lire("version=2\ntheme=7\ntheme_dossier=supprime\necran1.style=0\necran1.elements=1\n");
        let mut attendu = Config::DEFAULT;
        choisir_theme(&mut attendu, 5);
        assert_eq!((c.theme, c.ecrans[0].cerveau.style), (5, 5));
        assert!(c.ecrans[0].cerveau == attendu.ecrans[0].cerveau);
    }

    #[test]
    fn tous_les_reglages_sauf_si_on_les_decoche() {
        // Les tests n'ont pas de dossier : aucun fichier.
        let (neuf, existait) = charger();
        assert!(!existait && neuf.avance);
        assert!(lire("version=2\nluminosite=1\n").avance && lire("style=1\n").avance);
        for avance in [false, true] {
            let c = Config { avance, ..neuf };
            assert!(lire(&ecrire(&c)) == c);
        }
    }
}
