// Chaque écran est reconnu par son nom matériel (modèle et prise), pas par son rang : un écran débranché puis
// rebranché, ou une station d'accueil, retrouve ses pages. Les réglages restent rangés de gauche à droite
// (`ecran1`, `ecran2`… de reglages.ini) ; `moniteurs.ini` retient en plus ceux de chaque écran déjà vu.
use std::sync::Mutex;

use windows::core::PCWSTR;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::EDD_GET_DEVICE_INTERFACE_NAME;

use crate::config::{self, Config, AUCUNE, CIEL, HORLOGE, MAX_ECRANS, MUSIQUE, PERFS};

const FICHIER: &str = "moniteurs.ini";
/// Écrans retenus au plus.
const RETENUS: usize = 32;

/// Les écrans en service, de gauche à droite (vide : noms inconnus, on s'en tient au rang).
static ORDRE: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// `\\?\DISPLAY#DEL40F3#5&2a3b&0&UID4353#{…}` devient `DEL40F3#5&2a3b&0&UID4353`.
fn extraire(interface: &str) -> String {
    let mut p = interface.split('#').skip(1);
    match (p.next(), p.next()) {
        (Some(modele), Some(prise)) if !modele.is_empty() => format!("{modele}#{prise}"),
        _ => String::new(),
    }
}

fn modele(id: &str) -> &str {
    id.split('#').next().unwrap_or("")
}

pub unsafe fn nom_materiel(m: HMONITOR) -> String {
    let mut mi = MONITORINFOEXW::default();
    mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    let mut d = DISPLAY_DEVICEW { cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    if !GetMonitorInfoW(m, (&mut mi as *mut MONITORINFOEXW).cast()).as_bool()
        || !EnumDisplayDevicesW(PCWSTR(mi.szDevice.as_ptr()), 0, &mut d, EDD_GET_DEVICE_INTERFACE_NAME).as_bool()
    {
        return String::new();
    }
    let n = d.DeviceID.iter().position(|&c| c == 0).unwrap_or(d.DeviceID.len());
    extraire(&String::from_utf16_lossy(&d.DeviceID[..n]))
}

/// Ce que la barre des tâches (ou une autre barre fixe) couvre : gauche, haut, droite, bas, en pixels.
/// Une barre masquée automatiquement ne réserve rien.
pub unsafe fn marges(m: HMONITOR) -> [f32; 4] {
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if GetMonitorInfoW(m, &mut mi).as_bool() { ecart(mi.rcMonitor, mi.rcWork) } else { [0.0; 4] }
}

fn ecart(tout: RECT, utile: RECT) -> [f32; 4] {
    [utile.left - tout.left, utile.top - tout.top, tout.right - utile.right, tout.bottom - utile.bottom].map(|v| v.max(0) as f32)
}

/// Pour chaque écran de `neufs`, son rang dans `connus` : même nom d'abord, sinon même modèle sur une autre
/// prise (une station d'accueil change parfois le nom de la prise), en prenant les derniers retenus.
fn associer(connus: &[String], neufs: &[String]) -> Vec<Option<usize>> {
    let mut r: Vec<Option<usize>> = neufs.iter().map(|n| connus.iter().position(|c| c == n)).collect();
    for i in 0..neufs.len() {
        if r[i].is_none() {
            let reste = (i..neufs.len()).filter(|&k| r[k].is_none() && modele(&neufs[k]) == modele(&neufs[i])).count();
            let libres: Vec<usize> = (0..connus.len()).filter(|&j| modele(&connus[j]) == modele(&neufs[i]) && !r.contains(&Some(j))).collect();
            r[i] = libres.get(libres.len().saturating_sub(reste)).copied();
        }
    }
    r
}

/// Le contenu de `moniteurs.ini`.
#[derive(Default, Clone, PartialEq, Debug)]
struct Memoire {
    ordre: Vec<String>,
    /// Nom de l'écran et ses réglages, écrits comme ceux du premier écran de `reglages.ini`.
    ecrans: Vec<(String, String)>,
}

impl Memoire {
    fn lire(t: &str) -> Memoire {
        let mut m = Memoire::default();
        for l in t.lines() {
            if let Some(id) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                m.ecrans.push((id.into(), String::new()));
            } else if let Some((_, bloc)) = m.ecrans.last_mut() {
                bloc.push_str(l);
                bloc.push('\n');
            } else if let Some(o) = l.strip_prefix("ordre=") {
                m.ordre = o.split('|').filter(|s| !s.is_empty()).map(String::from).collect();
            }
        }
        m
    }

    fn texte(&self) -> String {
        let mut s = format!("ordre={}\n", self.ordre.join("|"));
        for (id, bloc) in &self.ecrans {
            s += &format!("[{id}]\n{bloc}");
        }
        s
    }

    fn enregistrer(&self, d: &std::path::Path) -> std::io::Result<()> {
        config::ecrire_fichier(&d.join(FICHIER), &self.texte())
    }

    fn retenir(&mut self, c: &Config, ids: &[String]) {
        for (i, id) in ids.iter().enumerate().take(MAX_ECRANS) {
            self.ecrans.retain(|e| e.0 != *id);
            self.ecrans.push((id.clone(), bloc(c, i)));
        }
        let trop = self.ecrans.len().saturating_sub(RETENUS);
        self.ecrans.drain(..trop);
        self.ordre = ids.to_vec();
    }
}

/// Copie tout ce qui concerne l'écran `i` de `de` à la place `j` de `vers`, scènes comprises.
fn copier(de: &Config, i: usize, vers: &mut Config, j: usize) {
    vers.ecrans[j] = de.ecrans[i];
    for (a, b) in de.scenes.iter().zip(vers.scenes.iter_mut()) {
        (b.pages[j], b.alternance[j], b.durees[j]) = (a.pages[i], a.alternance[i], a.durees[i]);
    }
}

fn bloc(c: &Config, i: usize) -> String {
    let mut seul = Config::DEFAULT;
    copier(c, i, &mut seul, 0);
    config::ecrire(&seul).lines().filter(|l| l.starts_with("ecran1.") || l.starts_with("scene") && l.contains('.')).map(|l| format!("{l}\n")).collect()
}

/// Remet les réglages en face des écrans. Vrai si quelque chose a changé.
fn accorder(c: &mut Config, ids: &[String], mem: &Memoire) -> bool {
    if mem.ordre.is_empty() || mem.ordre == ids {
        return false;
    }
    let avant = *c;
    let n = ids.len().min(MAX_ECRANS);
    let de = associer(&mem.ordre, ids);
    let absents: Vec<&(String, String)> = mem.ecrans.iter().filter(|e| !mem.ordre.contains(&e.0)).collect();
    let retenus = associer(&absents.iter().map(|e| e.0.clone()).collect::<Vec<_>>(), ids);
    let mut nouveaux = Vec::new();
    for i in 0..n {
        if let Some(j) = de[i].filter(|&j| j < MAX_ECRANS) {
            copier(&avant, j, c, i);
        } else if let Some(j) = retenus[i] {
            copier(&config::lire(&format!("version=2\n{}", absents[j].1)), 0, c, i);
        } else if ids.len() == mem.ordre.len() && !de.contains(&Some(i)) {
            // Un écran remplacé par un autre à la même place : il garde la page.
            copier(&avant, i, c, i);
        } else {
            nouveaux.push(i);
        }
    }
    // Un écran jamais vu : une page que les autres ne montrent pas encore.
    for &i in &nouveaux {
        let prises: Vec<u8> = (0..n).filter(|k| !nouveaux.contains(k) || *k < i).map(|k| c.ecrans[k].page).collect();
        let page = [HORLOGE, CIEL, PERFS, MUSIQUE].into_iter().find(|p| !prises.contains(p)).unwrap_or(HORLOGE);
        c.ecrans[i] = config::Ecran { page, ..config::Ecran::DEFAULT };
        for s in c.scenes.iter_mut() {
            (s.pages[i], s.alternance[i], s.durees[i]) = (page, 0, 1);
        }
    }
    // Les réglages qui désignent un écran par son rang le suivent.
    let suivre = |rang: usize| de.iter().position(|&d| d == Some(rang)).unwrap_or(rang);
    c.panne_ecran = suivre(c.panne_ecran);
    c.musique_ecran = suivre(c.musique_ecran);
    if c.chat_ecran > 0 {
        c.chat_ecran = suivre(c.chat_ecran - 1) + 1;
    }
    // Tout éteint après un débranchement : le programme semblerait en panne.
    if c.ecrans[..n].iter().all(|e| e.page == AUCUNE) && avant.ecrans[..mem.ordre.len().min(MAX_ECRANS)].iter().any(|e| e.page != AUCUNE) {
        c.ecrans[0].page = HORLOGE;
    }
    *c != avant
}

fn relire() -> Memoire {
    config::dossier().and_then(|d| std::fs::read_to_string(d.join(FICHIER)).ok()).map(|t| Memoire::lire(&t)).unwrap_or_default()
}

/// À appeler au démarrage et quand la disposition change, avec les écrans de gauche à droite.
/// `connu` : des réglages existaient déjà.
pub unsafe fn retrouver(c: &mut Config, ecrans: &[HMONITOR], connu: bool) -> bool {
    let ids: Vec<String> = ecrans.iter().map(|&m| nom_materiel(m)).collect();
    // Un nom manquant ou en double : on ne sait plus qui est qui.
    let sur = ids.iter().enumerate().all(|(i, id)| !id.is_empty() && !ids[..i].contains(id));
    let change = sur && connu && accorder(c, &ids, &relire());
    if let Ok(mut o) = ORDRE.lock() {
        *o = if sur { ids } else { Vec::new() };
    }
    change
}

/// Retient les réglages des écrans en service (appelé à chaque enregistrement des réglages).
pub fn memoriser(c: &Config) {
    let Ok(ids) = ORDRE.lock().map(|o| o.clone()) else { return };
    let (false, Some(d)) = (ids.is_empty(), config::dossier()) else { return };
    let ancienne = relire();
    let mut m = ancienne.clone();
    m.retenir(c, &ids);
    if m != ancienne {
        let _ = m.enregistrer(&d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    /// Réglages avec une page par écran, et leur mémoire.
    fn depart(noms: &[&str], pages: &[u8]) -> (Config, Memoire) {
        let mut c = Config::DEFAULT;
        for (e, &p) in c.ecrans.iter_mut().zip(pages) {
            e.page = p;
        }
        crate::scenes::initialiser(&mut c);
        let mut m = Memoire::default();
        m.retenir(&c, &ids(noms));
        (c, m)
    }

    /// Ce que fait un redémarrage du programme avec d'autres écrans.
    fn brancher(c: &mut Config, m: &mut Memoire, noms: &[&str]) -> Vec<u8> {
        let i = ids(noms);
        accorder(c, &i, &Memoire::lire(&m.texte()));
        m.retenir(c, &i);
        c.ecrans[..noms.len()].iter().map(|e| e.page).collect()
    }

    #[test]
    fn moniteurs_ecrit_sans_risque_de_coupure() {
        let d = std::env::temp_dir().join(format!("wp-moniteurs-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (_, avant) = depart(&["A#1", "B#1"], &[CIEL, PERFS]);
        let (_, apres) = depart(&["C#1"], &[MUSIQUE]);
        let lu = || Memoire::lire(&std::fs::read_to_string(d.join(FICHIER)).unwrap());
        avant.enregistrer(&d).unwrap();
        assert!(lu() == avant && !d.join("moniteurs.tmp").exists());
        // Une écriture qui échoue en route laisse le fichier d'avant entier.
        std::fs::create_dir(d.join("moniteurs.tmp")).unwrap();
        assert!(apres.enregistrer(&d).is_err());
        assert_eq!(lu(), avant);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn nom_tire_de_l_interface() {
        assert_eq!(extraire(r"\\?\DISPLAY#DEL40F3#5&2a3b&0&UID4353#{e6f07b5f}"), "DEL40F3#5&2a3b&0&UID4353");
        assert_eq!(extraire("Moniteur"), "");
    }

    #[test]
    fn ecran_debranche_puis_rebranche() {
        let (mut c, mut m) = depart(&["A#1", "B#1", "C#1"], &[CIEL, HORLOGE, PERFS]);
        c.musique_ecran = 2;
        // Le plus à gauche s'en va : les autres gardent leur page au lieu de décaler.
        assert_eq!(brancher(&mut c, &mut m, &["B#1", "C#1"]), [HORLOGE, PERFS]);
        assert_eq!((c.scenes[0].pages[0], c.musique_ecran), (HORLOGE, 1));
        assert_eq!(brancher(&mut c, &mut m, &["A#1", "B#1", "C#1"]), [CIEL, HORLOGE, PERFS]);
        assert_eq!((c.scenes[2].pages[0], c.musique_ecran), (CIEL, 2));
    }

    #[test]
    fn portable_et_station_d_accueil() {
        let (mut c, mut m) = depart(&["LAP#1"], &[HORLOGE]);
        assert_eq!(brancher(&mut c, &mut m, &["DEL#1", "LG#1", "LAP#1"]), [CIEL, PERFS, HORLOGE]);
        c.ecrans[0].page = MUSIQUE;
        m.retenir(&c, &ids(&["DEL#1", "LG#1", "LAP#1"]));
        assert_eq!(brancher(&mut c, &mut m, &["LAP#1"]), [HORLOGE]);
        // Une autre prise de la station : reconnus par leur modèle.
        assert_eq!(brancher(&mut c, &mut m, &["DEL#7", "LG#8", "LAP#1"]), [MUSIQUE, PERFS, HORLOGE]);
        assert_eq!(brancher(&mut c, &mut m, &["LAP#1"]), [HORLOGE]);
        assert_eq!(brancher(&mut c, &mut m, &["DEL#9", "LG#10", "LAP#1"]), [MUSIQUE, PERFS, HORLOGE]);
    }

    #[test]
    fn places_echangees_ecran_remplace_et_jumeaux() {
        let (mut c, mut m) = depart(&["A#1", "B#1"], &[CIEL, PERFS]);
        assert_eq!(brancher(&mut c, &mut m, &["B#1", "A#1"]), [PERFS, CIEL]);
        assert_eq!(brancher(&mut c, &mut m, &["B#1", "NEUF#1"]), [PERFS, CIEL]);
        // Deux écrans du même modèle se distinguent par leur prise.
        let (mut c, mut m) = depart(&["J#1", "J#2"], &[CIEL, PERFS]);
        assert_eq!(brancher(&mut c, &mut m, &["J#2"]), [PERFS]);
        assert_eq!(brancher(&mut c, &mut m, &["J#1", "J#2"]), [CIEL, PERFS]);
        assert_eq!(brancher(&mut c, &mut m, &["J#3", "J#4"]), [CIEL, PERFS]);
    }

    #[test]
    fn huit_ecrans_et_jamais_tout_eteint() {
        let noms = ["A#1", "B#1", "C#1", "D#1", "E#1", "F#1", "G#1", "H#1"];
        let pages = [CIEL, PERFS, MUSIQUE, HORLOGE, CIEL, PERFS, MUSIQUE, AUCUNE];
        let (mut c, mut m) = depart(&noms, &pages);
        assert_eq!(brancher(&mut c, &mut m, &["H#1"]), [HORLOGE]);
        assert_eq!(brancher(&mut c, &mut m, &noms)[..7], pages[..7]);
    }

    #[test]
    fn barre_des_taches() {
        let r = |l, t, d, b| RECT { left: l, top: t, right: d, bottom: b };
        let e = r(1920, 0, 3840, 1080);
        assert_eq!(ecart(e, r(1920, 0, 3840, 1032)), [0.0, 0.0, 0.0, 48.0]);
        assert_eq!(ecart(e, r(1982, 0, 3840, 1080)), [62.0, 0.0, 0.0, 0.0]);
        assert_eq!(ecart(e, e), [0.0; 4]);
    }
}
