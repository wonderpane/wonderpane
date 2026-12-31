// Installation et désinstallation de la version publique, sans droits d'administrateur. Inerte en `perso` et `store`, comme maj.rs.
//
// Le setup est le programme lui-même, suivi du zip de sa version, puis d'un pied de 24 octets : MARQUE et la longueur du zip
// (u64, petit bout en premier). C'est outils\fabriquer-setup.ps1 qui le colle. Au lancement, le programme lit la fin de son
// fichier : avec un pied, il installe ; sans pied, c'est le programme ordinaire.
//
// Installé dans %LOCALAPPDATA%\Programs\Wonderpane, avec un raccourci et une fiche dans « Applications installées ». Le zip
// est déballé et échangé comme une mise à jour (maj.rs) : une coupure ou un disque plein laisse l'ancienne version entière.
// `installation.txt`, à côté du programme, liste nos fichiers et distingue la copie installée d'une copie portable : la
// désinstallation ne retire qu'eux. Les réglages (%APPDATA%\Wonderpane) sont communs aux deux.
//
// Options : `Wonderpane.exe --desinstaller` (celle de la fiche Windows). `--silencieux`, pour le setup ou à la suite de
// `--desinstaller` : aucune fenêtre, code de sortie 1 en cas d'échec. Le setup n'ajoute pas de raccourci sur le Bureau. La
// désinstallation garde les réglages mais efface les clés d'IA enregistrées. L'ancienne version (`wonderpane-maj\ancien`), qui
// peut contenir des fichiers de la personne, reste sur place : la corbeille pourrait ouvrir une question.
use super::*;
use std::io::Seek;

use windows::core::{w, Interface, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, SHGetKnownFolderPath, ShellLink, KF_FLAG_DEFAULT};
use windows::Win32::UI::WindowsAndMessaging::*;

const MARQUE: &[u8; 16] = b"WONDERPANE-SETUP";
const PIED: usize = MARQUE.len() + 8;
/// Nos fichiers, un par ligne, sauf le programme.
const LISTE: &str = "installation.txt";
const FICHE: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Wonderpane");
const RACCOURCI: &str = "Wonderpane.lnk";

// ---------------------------------------------------------------- le zip collé au programme

/// None : pas de pied, un programme ordinaire. Err : le pied ne correspond pas au fichier.
fn contenu(f: &mut (impl Read + Seek), taille: u64) -> Option<io::Result<Vec<u8>>> {
    let fin = taille.checked_sub(PIED as u64)?;
    let mut pied = [0; PIED];
    f.seek(io::SeekFrom::Start(fin)).ok()?;
    f.read_exact(&mut pied).ok()?;
    let n = u64::from_le_bytes(pied.strip_prefix(MARQUE)?.try_into().ok()?);
    Some((|| {
        // Avant le zip, il y a au moins le programme.
        let debut = fin.checked_sub(n).filter(|&d| d > 0 && n <= MAX_ZIP).ok_or(io::ErrorKind::InvalidData)?;
        f.seek(io::SeekFrom::Start(debut))?;
        let mut zip = vec![0; n as usize];
        f.read_exact(&mut zip)?;
        if zip.starts_with(b"PK\x03\x04") { Ok(zip) } else { Err(io::ErrorKind::InvalidData.into()) }
    })())
}

/// Un setup coupé en route a perdu son pied : sans son nom, il passerait pour le programme, sans ses images.
fn nom_de_setup(exe: &Path) -> bool {
    let n = exe.file_name().map_or(String::new(), |n| n.to_string_lossy().to_lowercase());
    n.starts_with("wonderpane-") && n.contains("-setup")
}

fn setup() -> Option<Result<Vec<u8>, String>> {
    let exe = std::env::current_exe().ok()?;
    let mut f = std::fs::File::open(&exe).ok()?;
    let taille = f.metadata().ok()?.len();
    let c = contenu(&mut f, taille).or_else(|| nom_de_setup(&exe).then(|| Err(io::ErrorKind::InvalidData.into())))?;
    Some(c.map_err(|_| abime()))
}

fn abime() -> String {
    format!("{} {}", tr("This installation file is damaged or incomplete. Nothing has changed. Download it again here:", "Ce fichier d'installation est abîmé ou incomplet. Rien n'a changé. Téléchargez-le de nouveau ici :"), page())
}

// ---------------------------------------------------------------- ce qui est déjà là

#[derive(Debug, PartialEq)]
enum Cas {
    Neuve,
    /// La même version, ou une copie dont la version ne se lit pas.
    Reparer,
    MettreANiveau(String),
    PlusRecente(String),
}

fn cas(presente: bool, version: Option<&str>, nouvelle: &str) -> Cas {
    match version {
        _ if !presente => Cas::Neuve,
        Some(v) if plus_recente(nouvelle, v) => Cas::MettreANiveau(v.into()),
        Some(v) if plus_recente(v, nouvelle) => Cas::PlusRecente(v.into()),
        _ => Cas::Reparer,
    }
}

/// version.txt suit le programme à chaque mise à jour, la fiche de Windows seulement au démarrage suivant.
fn version_de(racine: &Path) -> Option<String> {
    std::fs::read_to_string(racine.join("version.txt")).ok().map(|v| v.trim().to_string())
}

fn local() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).filter(|d| d.is_absolute())
}

fn endroit() -> Option<PathBuf> {
    Some(local()?.join("Programs").join("Wonderpane"))
}

pub fn meme(a: &Path, b: &Path) -> bool {
    let reel = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.into()).to_string_lossy().to_lowercase();
    reel(a) == reel(b)
}

/// Le dossier d'installation, si ce programme est la copie installée.
fn installee() -> Option<PathBuf> {
    let (racine, exe) = (endroit().filter(|_| ACTIVE)?, std::env::current_exe().ok()?);
    (racine.join(LISTE).is_file() && meme(&exe, &racine.join(EXE))).then_some(racine)
}

/// Le programme installé, si celui-ci est une autre copie (portable).
pub fn autre_copie() -> Option<PathBuf> {
    let racine = endroit().filter(|r| ACTIVE && crate::config::profil().is_none() && r.join(LISTE).is_file())?;
    let exe = racine.join(EXE);
    (exe.is_file() && !std::env::current_exe().is_ok_and(|e| meme(&e, &exe))).then_some(exe)
}

// ---------------------------------------------------------------- ce que le reste du programme appelle

/// En tête de `main`. Vrai si ce processus n'était là que pour installer ou désinstaller.
pub fn traiter() -> bool {
    if !ACTIVE {
        return false;
    }
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let silencieux = args.iter().any(|a| a == "--silencieux");
    crate::langue::regler(0);
    let r = match setup() {
        Some(zip) => zip.and_then(|z| unsafe { installer(&z, silencieux) }),
        None if args.first().is_some_and(|a| a == "--desinstaller") => unsafe { desinstaller(silencieux) },
        None => return false,
    };
    if let Err(m) = r {
        if silencieux {
            eprintln!("{m}");
        } else {
            dire(&m, MB_OK | MB_ICONWARNING);
        }
        std::process::exit(1);
    }
    true
}

/// Au démarrage : après une mise à jour intégrée, « Applications installées » montre la nouvelle version.
pub fn suivre() {
    if let Some(racine) = installee() {
        if unsafe { version_inscrite() }.as_deref() != Some(VERSION) {
            let _ = unsafe { inscrire(&racine) };
        }
    }
}

/// Une mise à jour intégrée a réussi : ses fichiers s'ajoutent aux nôtres. Rien à faire pour une copie portable.
pub fn suivre_liste(racine: &Path) {
    if racine.join(LISTE).is_file() {
        let _ = completer(racine);
    }
}

/// « Tout retirer » dans la copie installée : lance la désinstallation. Faux : copie portable ou profil d'essai.
pub fn demander_desinstallation() -> bool {
    crate::config::profil().is_none() && installee().is_some_and(|r| std::process::Command::new(r.join(EXE)).arg("--desinstaller").spawn().is_ok())
}

fn dire(texte: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    unsafe { MessageBoxW(None, &HSTRING::from(texte), crate::nom::TITRE, style | MB_SETFOREGROUND) }
}

// ---------------------------------------------------------------- copies en marche

struct Copie {
    fenetre: HWND,
    pid: u32,
    exe: PathBuf,
}

/// Les copies de la version publique en marche dans cette session, trouvées par leur fenêtre.
unsafe fn en_marche() -> Vec<Copie> {
    let mut v = Vec::new();
    let mut fenetre = HWND::default();
    while let Ok(f) = FindWindowExW(None, Some(fenetre), crate::nom::FENETRE, crate::nom::MENU) {
        fenetre = f;
        let (mut pid, mut t, mut n) = (0, [0u16; 1024], 1024);
        GetWindowThreadProcessId(f, Some(&mut pid));
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { continue };
        if QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(t.as_mut_ptr()), &mut n).is_ok() {
            v.push(Copie { fenetre, pid, exe: String::from_utf16_lossy(&t[..n as usize]).into() });
        }
        let _ = CloseHandle(p);
    }
    v
}

/// Ferme ces copies comme le fait « Quitter ». Jamais d'arrêt forcé : si l'une reste, le demander. Faux : on renonce.
unsafe fn fermer(copies: &[Copie], silencieux: bool) -> bool {
    loop {
        for c in copies {
            let _ = PostMessageW(Some(c.fenetre), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        if copies.iter().all(|c| attendre_fin(c.pid)) {
            return true;
        }
        let m = tr("Wonderpane is still running. Right-click its icon near the clock, choose Quit, then try again.", "Wonderpane tourne encore. Clic droit sur son icône près de l'horloge, Quitter, puis réessayez.");
        if silencieux || dire(m, MB_RETRYCANCEL | MB_ICONWARNING) != IDRETRY {
            return false;
        }
    }
}

fn reste_ouverte() -> String {
    tr("Wonderpane is still running. Nothing has changed.", "Wonderpane tourne encore. Rien n'a changé.").into()
}

fn mise_a_jour_en_cours() -> String {
    tr("Wonderpane is being updated. Try again in a few minutes.", "Une mise à jour de Wonderpane est en cours. Réessayez dans quelques minutes.").into()
}

// ---------------------------------------------------------------- installation

fn question(cas: &Cas, racine: &Path, autre: Option<&Path>) -> String {
    let mut t = match cas {
        Cas::MettreANiveau(v) if anglais() => format!("Update Wonderpane {v} to {VERSION}?\n\nYour settings are kept."),
        Cas::MettreANiveau(v) => format!("Mettre à niveau Wonderpane {v} vers {VERSION} ?\n\nVos réglages sont gardés."),
        Cas::Neuve if anglais() => format!("Install Wonderpane {VERSION}?\n\nNo administrator rights needed. To remove it later: Windows Settings, Installed apps."),
        Cas::Neuve => format!("Installer Wonderpane {VERSION} ?\n\nAucun droit d'administrateur. Pour l'enlever plus tard : Paramètres de Windows, Applications installées."),
        _ if anglais() => format!("Wonderpane is already installed. Repair it with version {VERSION}?\n\nYour settings are kept."),
        _ => format!("Wonderpane est déjà installé. Le réparer avec la version {VERSION} ?\n\nVos réglages sont gardés."),
    };
    t += &format!("\n\n{}\n{}", tr("Folder:", "Dossier :"), racine.display());
    if let Some(d) = autre {
        t += &format!("\n\n{}\n{}", tr("Another copy is running and will be closed. Its folder is left alone, and the settings are shared:", "Une autre copie tourne et va être fermée. Son dossier n'est pas touché et les réglages sont communs :"), d.display());
    }
    t
}

unsafe fn installer(zip: &[u8], silencieux: bool) -> Result<(), String> {
    let sans_dossier = || tr("Windows does not say where to install programs (LOCALAPPDATA).", "Windows ne dit pas où installer les programmes (LOCALAPPDATA).").to_string();
    let (base, racine) = (local().ok_or_else(sans_dossier)?, endroit().ok_or_else(sans_dossier)?);
    let exe = racine.join(EXE);
    let cas = cas(exe.exists(), version_de(&racine).as_deref(), VERSION);
    if let Cas::PlusRecente(v) = &cas {
        return Err(if anglais() {
            format!("Wonderpane {v} is already installed. It is newer than this one ({VERSION}): nothing has changed.")
        } else {
            format!("Wonderpane {v} est déjà installé. Il est plus récent que celui-ci ({VERSION}) : rien n'a changé.")
        });
    }
    if relais_tourne(&racine) {
        return Err(mise_a_jour_en_cours());
    }
    let copies = || en_marche().into_iter().partition::<Vec<_>, _>(|c| meme(&c.exe, &exe));
    let mut bureau = false;
    if !silencieux {
        if dire(&question(&cas, &racine, copies().1.first().and_then(|c| c.exe.parent())), MB_OKCANCEL | MB_ICONQUESTION) != IDOK {
            return Ok(());
        }
        bureau = cas == Cas::Neuve && dire(tr("Also add a shortcut on the Desktop?", "Ajouter aussi un raccourci sur le Bureau ?"), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES;
    }
    // Relevées de nouveau : les questions ont pu rester longtemps à l'écran.
    let (ici, mut autres) = copies();
    if silencieux {
        // Rien ne sera lancé à sa place : une copie portable reste ouverte.
        autres.clear();
    }
    if !fermer(&ici, silencieux) || !fermer(&autres, silencieux) {
        return Err(reste_ouverte());
    }
    let mut r = place_libre(&base).map_err(|e| disque(&e, &racine)).and_then(|libre| poser(&racine, zip, VERSION, libre, silencieux, PATIENCE, &mut ecrire_neuf));
    let pose = r.is_ok();
    if pose {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let liens = [Some(&FOLDERID_Programs), Some(&FOLDERID_Desktop).filter(|_| bureau)];
        let relie = liens.into_iter().flatten().all(|d| dossier_windows(d).is_some_and(|d| relier(&d.join(RACCOURCI), &exe).is_ok()));
        if !inscrire(&racine) || !relie {
            r = Err(format!("{}\n{}", tr("Wonderpane is installed, but Windows refused its shortcut or its entry in Installed apps. The program is here:", "Wonderpane est installé, mais Windows a refusé son raccourci ou son inscription dans Applications installées. Le programme est ici :"), exe.display()));
        }
        // Démarrage avec Windows déjà voulu, par une copie portable ou avant une désinstallation : la copie installée le reprend.
        let temoin = crate::config::dossier().map(|d| d.join(crate::retirer::TEMOIN)).filter(|t| t.is_file());
        if temoin.is_some() || crate::autostart_get() {
            crate::autostart_vers(Some(&exe));
        }
        let _ = temoin.map(std::fs::remove_file);
    }
    // Une copie fermée par nous repart, même si rien n'a pu être changé.
    let suite = if !ici.is_empty() || (pose && !silencieux) { Some(&exe) } else { autres.first().map(|c| &c.exe) };
    if let Some(p) = suite {
        let _ = std::process::Command::new(p).current_dir(p.parent().unwrap_or(&base)).spawn();
    }
    r
}

/// Déballe le zip à côté, puis échange. En cas d'échec, tout ce qui était là est remis.
fn poser(racine: &Path, zip: &[u8], version: &str, libre: u64, muet: bool, patience: Duration, ecrire: Ecrire) -> Result<(), String> {
    let maj = racine.join(DOSSIER);
    let (neuf, ancien, exe) = (maj.join("nouveau"), maj.join("ancien"), racine.join(EXE));
    let en_place = exe.exists();
    // Rien n'est nettoyé : le prochain essai, ou le programme à son démarrage, reprendra le retour.
    let perdue = || format!("{}{}", tr("The previous version could not be put back completely.", "L'ancienne version n'a pas pu être remise en entier."), ou_est_l_ancienne(racine));
    // Un échange coupé en route : le défaire d'abord, `ancien` et `liste.txt` vont être remplacés.
    if maj.join("liste.txt").is_file() && lire_etat(racine).is_some_and(|(quoi, _)| quoi == "echange") {
        retablir(racine, Some(OsStr::new(EXE)), patience).map_err(|_| perdue())?;
    }
    let mut casse = false;
    let r = (|| {
        let _ = std::fs::remove_file(maj.join("liste.txt"));
        vider(&neuf).map_err(|e| disque(&e, racine))?;
        // Le numéro déjà installé a été comparé avant : ici, seule compte la version annoncée.
        let l = deballer(zip, version, "0.0.0", &neuf, libre, ecrire).map_err(|e| match e {
            Refus::Archive(_) => abime(),
            Refus::Disque(e) => disque(&e, racine),
        })?;
        (|| {
            ecrire_neuf(&maj.join("liste.txt"), l.join("\n").as_bytes())?;
            ranger(&ancien, muet)?;
            if en_place {
                std::fs::copy(&exe, ancien.join(EXE))?;
                inscriptible(&ancien.join(EXE))?;
            }
            noter(racine, "echange", version)
        })()
        .map_err(|e| disque(&e, racine))
    })()
    .and_then(|_| {
        let r = if en_place { echanger(racine, OsStr::new(EXE), patience) } else { echanger_liste(racine, patience).and_then(|_| deplacer(&neuf.join(EXE), &exe, patience)) };
        r.or_else(|e| match retablir(racine, en_place.then_some(OsStr::new(EXE)), patience) {
            Ok(()) => Err(disque(&e, racine)),
            Err(_) => {
                casse = true;
                Err(perdue())
            }
        })
    })
    .and_then(|_| completer(racine).map_err(|e| format!("{} ({e})", tr("The installation is not finished: start it again.", "L'installation n'est pas terminée : relancez-la."))));
    if casse {
        return r;
    }
    let l = liste(racine).unwrap_or_default();
    nettoyer(racine, None);
    // Seulement ce qui est vide.
    for d in [&ancien, &maj] {
        let _ = std::fs::remove_dir(d);
    }
    if r.is_err() && !en_place {
        l.iter().for_each(|n| elaguer(racine, &racine.join(n)));
        let _ = std::fs::remove_dir(racine);
    }
    r
}

fn disque(e: &io::Error, racine: &Path) -> String {
    match e.raw_os_error() {
        _ if e.kind() == io::ErrorKind::StorageFull => tr("Not enough free disk space. Nothing has changed; free some space, then try again.", "Pas assez de place sur le disque. Rien n'a changé ; libérez de la place, puis réessayez.").into(),
        Some(39) => disque(&io::ErrorKind::StorageFull.into(), racine),
        _ => format!("{}\n{}\n({e})", tr("Files are in use or protected in this folder. Nothing has changed. Close Wonderpane, then try again.", "Des fichiers sont utilisés ou protégés dans ce dossier. Rien n'a changé. Fermez Wonderpane, puis réessayez."), racine.display()),
    }
}

/// Ajoute à nos fichiers ceux de la version qui vient d'arriver. Ceux d'avant restent dans la liste : ils sont encore là.
fn completer(racine: &Path) -> io::Result<()> {
    let mut v: Vec<String> = std::fs::read_to_string(racine.join(LISTE)).unwrap_or_default().lines().map(String::from).collect();
    for n in liste(racine)? {
        if !v.contains(&n) {
            v.push(n);
        }
    }
    crate::config::ecrire_fichier(&racine.join(LISTE), &v.join("\n"))
}

// ---------------------------------------------------------------- raccourcis

unsafe fn dossier_windows(id: &GUID) -> Option<PathBuf> {
    let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
    let d = p.to_hstring().to_os_string().into();
    CoTaskMemFree(Some(p.0 as *const _));
    Some(d)
}

unsafe fn relier(lien: &Path, exe: &Path) -> windows::core::Result<()> {
    let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
    l.SetPath(&HSTRING::from(exe.as_os_str()))?;
    l.cast::<IPersistFile>()?.Save(&HSTRING::from(lien.as_os_str()), true)
}

/// Un raccourci du même nom peut mener à une copie portable : celui-là reste.
unsafe fn relie_a(lien: &Path, exe: &Path) -> bool {
    let mut t = [0u16; 1024];
    let lu = (|| {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        l.cast::<IPersistFile>()?.Load(&HSTRING::from(lien.as_os_str()), STGM_READ)?;
        l.GetPath(&mut t, std::ptr::null_mut(), 0)
    })();
    let n = t.iter().position(|&c| c == 0).unwrap_or(0);
    lu.is_ok() && meme(Path::new(&String::from_utf16_lossy(&t[..n])), exe)
}

// ---------------------------------------------------------------- « Applications installées »

#[derive(Debug, PartialEq)]
enum Valeur {
    Texte(String),
    Nombre(u32),
}

fn fiche(racine: &Path, version: &str, ko: u32) -> Vec<(&'static str, Valeur)> {
    use Valeur::{Nombre, Texte};
    let exe = racine.join(EXE).display().to_string();
    vec![
        ("DisplayName", Texte("Wonderpane".into())),
        ("DisplayVersion", Texte(version.into())),
        ("Publisher", Texte("Wonderpane".into())),
        ("DisplayIcon", Texte(exe.clone())),
        ("InstallLocation", Texte(racine.display().to_string())),
        ("UninstallString", Texte(format!("\"{exe}\" --desinstaller"))),
        ("QuietUninstallString", Texte(format!("\"{exe}\" --desinstaller --silencieux"))),
        ("URLInfoAbout", Texte(format!("https://github.com/{DEPOT}"))),
        ("EstimatedSize", Nombre(ko)),
        ("NoModify", Nombre(1)),
        ("NoRepair", Nombre(1)),
    ]
}

unsafe fn inscrire(racine: &Path) -> bool {
    let taille = |p: &PathBuf| std::fs::metadata(p).map_or(0, |m| m.len());
    let ko = nos_fichiers(racine).iter().chain([&racine.join(EXE)]).map(taille).sum::<u64>() / 1024;
    let mut k = HKEY::default();
    if RegCreateKeyExW(HKEY_CURRENT_USER, FICHE, None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut k, None).is_err() {
        return false;
    }
    let r = fiche(racine, VERSION, ko as u32).into_iter().all(|(nom, v)| {
        let (genre, octets) = match v {
            Valeur::Texte(t) => (REG_SZ, t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()),
            Valeur::Nombre(n) => (REG_DWORD, n.to_le_bytes().to_vec()),
        };
        RegSetValueExW(k, &HSTRING::from(nom), None, genre, Some(&octets)).is_ok()
    });
    let _ = RegCloseKey(k);
    r
}

unsafe fn version_inscrite() -> Option<String> {
    let (mut t, mut n) = ([0u16; 64], 128);
    RegGetValueW(HKEY_CURRENT_USER, FICHE, w!("DisplayVersion"), RRF_RT_REG_SZ, None, Some(t.as_mut_ptr() as *mut _), Some(&mut n)).ok().ok()?;
    Some(String::from_utf16_lossy(&t[..(n as usize / 2).saturating_sub(1)]))
}

// ---------------------------------------------------------------- désinstallation

/// D'après `installation.txt`. La liste a pu être modifiée : rien hors du dossier.
fn nos_fichiers(racine: &Path) -> Vec<PathBuf> {
    let t = std::fs::read_to_string(racine.join(LISTE)).unwrap_or_default();
    let a_nous = |n: &&str| n.split('/').count() <= MAX_NIVEAUX && n.split('/').all(nom_sur) && *n != EXE;
    t.lines().filter(a_nous).map(|n| racine.join(n)).collect()
}

/// Retire les dossiers laissés vides par ce fichier, sans remonter au-dessus de `racine`.
fn elaguer(racine: &Path, fichier: &Path) {
    for d in fichier.ancestors().skip(1).take_while(|d| *d != racine) {
        if std::fs::remove_dir(d).is_err_and(|e| e.kind() != io::ErrorKind::NotFound) {
            return;
        }
    }
}

/// Tous nos fichiers, sauf le programme. Ce qu'on n'a pas installé reste. `jeter` : la corbeille, pour les versions d'avant, qui
/// peuvent contenir des fichiers de la personne ; ce qu'elle ne prend pas reste. Err : un fichier tenu ; la liste reste, pour réessayer.
fn retirer_fichiers(racine: &Path, patience: Duration, jeter: impl FnOnce(&[PathBuf])) -> io::Result<()> {
    let debut = Instant::now();
    let absent_ou = |r: io::Result<()>| match r {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        r => r,
    };
    let retirer = |p: &Path| {
        let _ = inscriptible(p);
        absent_ou(insister(patience.saturating_sub(debut.elapsed()), || std::fs::remove_file(p)))
    };
    let mut r = Ok(());
    for p in nos_fichiers(racine) {
        r = r.and(retirer(&p));
        elaguer(racine, &p);
    }
    r?;
    let maj = racine.join(DOSSIER);
    let dedans = || std::fs::read_dir(&maj).into_iter().flatten().flatten().map(|e| e.path());
    let (anciens, autres): (Vec<_>, Vec<_>) = dedans().partition(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("ancien")));
    for p in autres {
        absent_ou(if p.is_dir() { std::fs::remove_dir_all(&p) } else { retirer(&p) })?;
    }
    // Vide : rien à garder.
    let anciens: Vec<_> = anciens.into_iter().filter(|p| std::fs::remove_dir(p).is_err()).collect();
    if !anciens.is_empty() {
        jeter(&anciens);
    }
    let _ = std::fs::remove_dir(&maj);
    retirer(&racine.join(LISTE))
}

unsafe fn desinstaller(silencieux: bool) -> Result<(), String> {
    let exe = std::env::current_exe().unwrap_or_default();
    let (Some(local), Some(racine)) = (local(), endroit().filter(|r| meme(&exe, &r.join(EXE)))) else {
        return Err(tr("This copy was not installed: open its settings, System, then Remove everything.", "Cette copie n'a pas été installée : ouvrez ses réglages, Système, puis Tout retirer.").into());
    };
    if relais_tourne(&racine) {
        return Err(mise_a_jour_en_cours());
    }
    crate::langue::regler(crate::config::charger().0.langue);
    let effacer = if silencieux { Some(false) } else { crate::retirer::questionner(None) };
    let Some(effacer) = effacer else { return Ok(()) };
    let copies: Vec<_> = en_marche().into_iter().filter(|c| meme(&c.exe, &exe)).collect();
    if !fermer(&copies, silencieux) {
        return Err(reste_ouverte());
    }
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    let liens: Vec<_> = [&FOLDERID_Programs, &FOLDERID_Desktop].into_iter().filter_map(|d| Some(dossier_windows(d)?.join(RACCOURCI))).filter(|l| relie_a(l, &exe)).collect();
    let demarrage = crate::autostart_vise(&exe);

    // Un programme en marche ne s'efface pas, mais il se déplace : il finit dans le dossier temporaire, que Windows nettoie.
    let temporaire = local.join("Temp");
    let t = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_millis());
    let sorti = temporaire.join(format!("Wonderpane-desinstalle-{}-{t}.exe", std::process::id()));
    let r = std::fs::create_dir_all(&temporaire)
        // Le dossier courant d'un programme ne se retire pas non plus.
        .and_then(|_| std::env::set_current_dir(&temporaire))
        .and_then(|_| {
            retirer_fichiers(&racine, PATIENCE, |anciens| {
                if !silencieux {
                    crate::retirer::corbeille(anciens);
                }
            })
        })
        .and_then(|_| match insister(PATIENCE, || std::fs::rename(&exe, &sorti)) {
            // Dossier temporaire sur un autre disque : tout le reste est parti, le programme est à supprimer à la main.
            Err(e) if e.raw_os_error() == Some(17) => Ok(()),
            r => r,
        });
    if let Err(e) = r {
        return Err(format!("{}\n{}\n({e})", tr("Some files are in use and could not be removed. Restart Windows, then uninstall again. They are here:", "Des fichiers sont utilisés et n'ont pas pu être retirés. Redémarrez Windows, puis désinstallez de nouveau. Ils sont ici :"), racine.display()));
    }
    // Seulement maintenant : après un échec, clés, démarrage et réglages sont encore là.
    let reglages = crate::retirer::oublier(effacer, demarrage);
    for l in liens {
        let _ = std::fs::remove_file(l);
    }
    let _ = RegDeleteKeyW(HKEY_CURRENT_USER, FICHE);
    // Seulement s'il est vide.
    let _ = std::fs::remove_dir(&racine);
    if exe.exists() {
        return Err(format!("{}\n{}", tr("Wonderpane has been removed, except its program, which Windows could not move while it was running. Delete it yourself:", "Wonderpane a été retiré, sauf son programme, que Windows n'a pas pu déplacer pendant qu'il tournait. Supprimez-le vous-même :"), exe.display()));
    }
    if !silencieux {
        let mut m = tr("Wonderpane has been removed.", "Wonderpane a été retiré.").to_string();
        if racine.exists() {
            m += &format!("\n\n{}\n{}", tr("Some files are still here, added by you or kept from a previous version:", "Des fichiers sont encore ici, ajoutés par vous ou gardés d'une version précédente :"), racine.display());
        }
        if let Some(t) = reglages {
            m += &format!("\n\n{t}");
        }
        dire(&m, MB_OK | MB_ICONINFORMATION);
    }
    Ok(())
}

#[cfg(test)]
#[path = "installation_tests.rs"]
mod tests;
