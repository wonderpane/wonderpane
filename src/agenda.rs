// Les prochains rendez-vous, depuis un lien iCal (facultatif, voir lieu.rs). Une lecture toutes les
// 15 minutes dans un fil séparé, seulement quand la page Horloge est vue. Le lien n'est jamais journalisé.
// ponytail: une heure avec TZID est prise comme l'heure du PC, et les règles de répétition rares
// (BYSETPOS, plusieurs BYMONTHDAY...) sont ignorées. Une bibliothèque de fuseaux si cela gêne.
use std::sync::atomic::{AtomicBool, Ordering};
use std::collections::{BTreeSet, HashMap};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const PERIODE: Duration = Duration::from_secs(900);
const HORIZON: i64 = 60; // jours
// Plafonds : un agenda piégé ne coûte ni mémoire ni processeur sans fin.
const TAILLE_MAX: usize = 8 << 20;
/// Octets d'une ligne, morceaux repliés réunis ; le reste est sauté (longues descriptions, pièces jointes).
const LIGNE_MAX: usize = 64 << 10;
/// Évènements gardés : ceux qui se répètent, sont déplacés ou tombent dans la période utile.
const EVENEMENTS_MAX: usize = 10_000;
/// Une règle plus longue est ignorée : l'évènement n'a lieu qu'une fois.
const REGLE_MAX: usize = 512;
const TITRE_MAX: usize = 300;
/// Jours essayés, toutes les répétitions réunies ; une règle longue compte plusieurs fois.
const JOURS_MAX: u32 = 2_000_000;
/// Un évènement plus long est ramené à cette durée, en jours.
const DUREE_MAX: i64 = 366;
const RENDUS: usize = 20;

/// Une heure locale : jour (depuis 1970) et minute du jour (None : toute la journée).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Instantane {
    pub jour: i64,
    pub minute: Option<u16>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct RendezVous {
    pub quand: Instantane,
    fin: Instantane,
    pub titre: String,
}

/// Nombre de jours depuis le 1er janvier 1970 (algorithme de H. Hinnant).
pub fn jours(a: i64, m: i64, j: i64) -> i64 {
    let a = if m <= 2 { a - 1 } else { a };
    let ere = a.div_euclid(400);
    let ae = a - ere * 400;
    let ja = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + j - 1;
    ere * 146_097 + ae * 365 + ae / 4 - ae / 100 + ja - 719_468
}

pub fn date(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let ere = z.div_euclid(146_097);
    let je = z - ere * 146_097;
    let ae = (je - je / 1460 + je / 36524 - je / 146_096) / 365;
    let ja = je - (365 * ae + ae / 4 - ae / 100);
    let mp = (5 * ja + 2) / 153;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (ae + ere * 400 + i64::from(m <= 2), m, ja - (153 * mp + 2) / 5 + 1)
}

/// Lundi = 0.
pub fn semaine(z: i64) -> i64 {
    (z + 3).rem_euclid(7)
}

#[link(name = "kernel32")]
extern "system" {
    fn SystemTimeToTzSpecificLocalTime(zone: *const core::ffi::c_void, utc: *const crate::SysTime, local: *mut crate::SysTime) -> i32;
}

fn locale(jour: i64, minute: u16) -> Instantane {
    let (a, m, j) = date(jour);
    let utc = crate::SysTime { year: a as u16, month: m as u16, day: j as u16, hour: minute / 60, minute: minute % 60, ..Default::default() };
    let mut l = crate::SysTime::default();
    if unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut l) } == 0 {
        return Instantane { jour, minute: Some(minute) };
    }
    Instantane { jour: jours(l.year.into(), l.month.into(), l.day.into()), minute: Some(l.hour * 60 + l.minute) }
}

/// `20261230`, `20261230T140000` ou `20261230T130000Z`.
fn instant(v: &str) -> Option<Instantane> {
    let n = |de: usize, a: usize| v.get(de..a)?.parse::<i64>().ok();
    let jour = jours(n(0, 4)?, n(4, 6)?, n(6, 8)?);
    if v.len() < 13 {
        return Some(Instantane { jour, minute: None });
    }
    let minute = (n(9, 11)? * 60 + n(11, 13)?).clamp(0, 1439) as u16;
    Some(if v.ends_with('Z') { locale(jour, minute) } else { Instantane { jour, minute: Some(minute) } })
}

#[derive(Default)]
struct Evenement {
    uid: String,
    titre: String,
    debut: Option<Instantane>,
    fin: Option<Instantane>,
    regle: String,
    sauf: BTreeSet<i64>,
    remplace: Option<i64>,
    annule: bool,
}

const JOURS: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];

/// Vrai si la règle tombe le jour `z` (le premier étant `d`).
fn tombe(regle: &[(&str, &str)], d: i64, z: i64) -> bool {
    let v = |k: &str| regle.iter().find(|p| p.0 == k).map(|p| p.1);
    let pas: i64 = v("INTERVAL").and_then(|x| x.parse().ok()).filter(|&x| x > 0).unwrap_or(1);
    let ((a0, m0, j0), (a, m, j)) = (date(d), date(z));
    // Jour du mois voulu : BYMONTHDAY, ou le n-ième (dernier si négatif) jour de semaine de BYDAY.
    let dans_le_mois = || match v("BYDAY") {
        Some(x) => x.split(',').any(|x| {
            // Un lien mal formé ne doit jamais faire tomber le programme.
            let i = x.len().saturating_sub(2);
            let (Some(n), Some(nom)) = (x.get(..i), x.get(i..)) else { return false };
            let n: i64 = n.parse().unwrap_or(0);
            let longueur = jours(a + m / 12, m % 12 + 1, 1) - jours(a, m, 1);
            JOURS.get(semaine(z) as usize) == Some(&nom) && (n == 0 || (n > 0 && (j - 1) / 7 + 1 == n) || (n < 0 && (longueur - j) / 7 + 1 == -n))
        }),
        None => match v("BYMONTHDAY").and_then(|x| x.parse::<i64>().ok()) {
            Some(n) if n < 0 => j == jours(a + m / 12, m % 12 + 1, 1) - jours(a, m, 1) + n + 1,
            Some(n) => j == n,
            None => j == j0,
        },
    };
    let jour_voulu = |defaut: bool| v("BYDAY").map_or(defaut, |x| x.split(',').any(|x| JOURS.get(semaine(z) as usize) == Some(&x)));
    match v("FREQ") {
        Some("DAILY") => (z - d) % pas == 0 && jour_voulu(true),
        Some("WEEKLY") => ((z - semaine(z)) - (d - semaine(d))) / 7 % pas == 0 && jour_voulu(semaine(z) == semaine(d)),
        Some("MONTHLY") => ((a - a0) * 12 + m - m0) % pas == 0 && dans_le_mois(),
        Some("YEARLY") => (a - a0) % pas == 0 && m == v("BYMONTH").and_then(|x| x.parse().ok()).unwrap_or(m0) && dans_le_mois(),
        _ => z == d,
    }
}

/// Les jours où l'évènement a lieu, entre `de` et `a` compris. `essais` : jours encore permis.
fn occurrences(e: &Evenement, debut: Instantane, de: i64, a: i64, essais: &mut u32) -> Vec<i64> {
    let d = debut.jour;
    if e.regle.is_empty() {
        return if d >= de && d <= a { vec![d] } else { Vec::new() };
    }
    let regle: Vec<(&str, &str)> = e.regle.split(';').filter_map(|p| p.split_once('=')).collect();
    let v = |k: &str| regle.iter().find(|p| p.0 == k).map(|p| p.1);
    let jusque = v("UNTIL").and_then(instant).map_or(a, |u| u.jour.min(a));
    let mut reste: u32 = v("COUNT").and_then(|x| x.parse().ok()).unwrap_or(u32::MAX);
    // Sans COUNT, inutile de compter depuis l'origine.
    let premier = if reste == u32::MAX { d.max(de) } else { d };
    let cout = 1 + e.regle.len() as u32 / 32;
    let mut r = Vec::new();
    for z in premier..=jusque.min(premier + 20_000) {
        if reste == 0 || *essais == 0 {
            break;
        }
        *essais = essais.saturating_sub(cout);
        if tombe(&regle, d, z) {
            reste = reste.saturating_sub(1);
            if z >= de && !e.sauf.contains(&z) {
                r.push(z);
            }
        }
    }
    r
}

fn texte(v: &str) -> String {
    v.replace("\\n", " ").replace("\\N", " ").replace("\\,", ",").replace("\\;", ";").replace("\\\\", "\\").chars().take(TITRE_MAX).collect()
}

/// Donne chaque ligne à `f`. Une ligne qui commence par un blanc prolonge la précédente.
fn lignes(ics: &[u8], mut f: impl FnMut(&str)) {
    let mut l: Vec<u8> = Vec::new();
    for brute in ics.split(|&c| c == b'\n') {
        let brute = brute.strip_suffix(b"\r").unwrap_or(brute);
        let morceau = match brute {
            [b' ' | b'\t', suite @ ..] => suite,
            _ => {
                f(&String::from_utf8_lossy(&l));
                l.clear();
                brute
            }
        };
        l.extend_from_slice(&morceau[..morceau.len().min(LIGNE_MAX - l.len())]);
    }
    f(&String::from_utf8_lossy(&l));
}

/// En ordre, les premiers seulement.
fn garder_les_premiers(r: &mut Vec<RendezVous>) {
    r.sort_by_key(|x| (x.quand, x.fin));
    r.truncate(RENDUS);
}

/// Les rendez-vous des 60 jours à partir de `maintenant`, en ordre, ceux qui sont finis retirés.
pub fn analyser(ics: &[u8], maintenant: Instantane) -> Vec<RendezVous> {
    // Hors de ces jours, rien ne peut être montré : ni évènement simple, ni exception d'une série.
    let utiles = maintenant.jour - DUREE_MAX..=maintenant.jour + HORIZON;
    let utile = |i: Option<i64>| i.is_some_and(|j| utiles.contains(&j));
    let mut partiel = false;
    let (mut evenements, mut e, mut autre) = (Vec::new(), None::<Evenement>, 0u32);
    lignes(ics, |ligne| {
        let Some((nom, valeur)) = ligne.split_once(':') else { return };
        // Une propriété peut porter des paramètres, dont des valeurs entre guillemets avec « : ».
        let (nom, valeur) = if nom.matches('"').count() % 2 == 1 {
            let Some((_, v)) = valeur.split_once("\":") else { return };
            (nom, v)
        } else {
            (nom, valeur)
        };
        let nom = nom.split(';').next().unwrap_or_default();
        match (nom, valeur) {
            ("BEGIN", "VEVENT") => e = Some(Evenement::default()),
            ("END", "VEVENT") => {
                let e = e.take().filter(|e| !e.regle.is_empty() || utile(e.remplace) || utile(e.debut.map(|d| d.jour)));
                if evenements.len() < EVENEMENTS_MAX {
                    evenements.extend(e);
                } else {
                    partiel |= e.is_some();
                }
            }
            // Les alarmes, à l'intérieur d'un évènement, ont leurs propres champs.
            ("BEGIN", _) if e.is_some() => autre += 1,
            ("END", _) if e.is_some() => autre = autre.saturating_sub(1),
            _ => {
                let Some(e) = e.as_mut().filter(|_| autre == 0) else { return };
                match nom {
                    "UID" => e.uid = valeur.into(),
                    "SUMMARY" => e.titre = texte(valeur),
                    "DTSTART" => e.debut = instant(valeur),
                    "DTEND" => e.fin = instant(valeur),
                    "RRULE" if valeur.len() <= REGLE_MAX => e.regle = valeur.into(),
                    "EXDATE" => e.sauf.extend(valeur.split(',').filter_map(instant).map(|i| i.jour).filter(|&j| utile(Some(j)))),
                    "RECURRENCE-ID" => e.remplace = instant(valeur).map(|i| i.jour),
                    "STATUS" => e.annule = valeur == "CANCELLED",
                    _ => {}
                }
            }
        }
    });
    // Une occurrence déplacée ou annulée retire celle de la série.
    let mut deplacees: HashMap<&str, BTreeSet<i64>> = HashMap::new();
    for e in &evenements {
        if let Some(j) = e.remplace {
            deplacees.entry(&e.uid).or_default().insert(j);
        }
    }
    let mut essais = JOURS_MAX;
    let mut r = Vec::new();
    for e in evenements.iter().filter(|e| !e.annule) {
        let Some(debut) = e.debut else { continue };
        // Durée en jours et heure de fin, reportées sur chaque occurrence.
        let fin = e.fin.unwrap_or(Instantane { jour: debut.jour + i64::from(debut.minute.is_none()), minute: debut.minute });
        let duree = (fin.jour - debut.jour).clamp(0, DUREE_MAX);
        for z in occurrences(e, debut, maintenant.jour - duree, maintenant.jour + HORIZON, &mut essais) {
            if e.remplace.is_none() && deplacees.get(e.uid.as_str()).is_some_and(|d| d.contains(&z)) {
                continue;
            }
            let quand = Instantane { jour: z, minute: debut.minute };
            let fin = Instantane { jour: z + duree, minute: fin.minute };
            // La fin d'une journée entière est exclue.
            let fini = match fin.minute {
                None => fin.jour <= maintenant.jour,
                Some(_) => fin <= maintenant,
            };
            if !fini {
                r.push(RendezVous { quand, fin, titre: e.titre.clone() });
            }
        }
        if r.len() > 1000 {
            garder_les_premiers(&mut r);
        }
    }
    if partiel || essais == 0 {
        crate::dbg("agenda : trop d'évènements, lecture partielle");
    }
    garder_les_premiers(&mut r);
    r
}

pub fn maintenant() -> Instantane {
    let t = crate::heure_locale();
    Instantane { jour: jours(t.year.into(), t.month.into(), t.day.into()), minute: Some(t.hour * 60 + t.minute) }
}

// ---------------------------------------------------------------- lecture

static ETAT: Mutex<Vec<RendezVous>> = Mutex::new(Vec::new());
static ACTIF: AtomicBool = AtomicBool::new(false);
static RELIRE: AtomicBool = AtomicBool::new(false);
static FIL: OnceLock<std::thread::Thread> = OnceLock::new();

/// Les trois prochains, ceux qui viennent de finir retirés.
pub fn prochains() -> Vec<RendezVous> {
    let n = maintenant();
    let garde = |r: &&RendezVous| match r.fin.minute {
        None => r.fin.jour > n.jour,
        Some(_) => r.fin > n,
    };
    ETAT.lock().map(|e| e.iter().filter(garde).take(3).cloned().collect()).unwrap_or_default()
}

/// (hôte, chemin) d'un lien `https://` ou `webcal://`. Rien d'autre : le lien est un secret.
fn adresse(lien: &str) -> Option<(&str, String)> {
    let lien = lien.trim();
    let reste = lien.strip_prefix("https://").or_else(|| lien.strip_prefix("webcal://"))?;
    let (hote, chemin) = reste.split_once('/').unwrap_or((reste, ""));
    let hote = hote.strip_suffix(":443").unwrap_or(hote);
    (!hote.is_empty() && !hote.contains(['@', ':'])).then(|| (hote, format!("/{chemin}")))
}

fn lire(http: &mut crate::http::Http) -> Option<Vec<RendezVous>> {
    let l = crate::lieu::actuel();
    let (hote, chemin) = adresse(&l.agenda)?;
    let r = http.get(hote, &chemin).ok()?;
    if r.status != 200 {
        return None;
    }
    Some(analyser(&r.body, maintenant()))
}

/// Le lien a changé : oublier et relire tout de suite.
pub fn relire() {
    if let Ok(mut e) = ETAT.lock() {
        e.clear();
    }
    RELIRE.store(true, Ordering::SeqCst);
    if let Some(f) = FIL.get() {
        f.unpark();
    }
}

/// Démarre ou endort la lecture. Sans lien, rien n'est demandé.
pub fn activer(oui: bool) {
    let oui = oui && !crate::lieu::actuel().agenda.is_empty();
    if ACTIF.swap(oui, Ordering::SeqCst) == oui {
        return;
    }
    if let Some(f) = FIL.get() {
        f.unpark();
    } else if oui {
        let h = crate::commun::fil("agenda", || {
            let Ok(mut http) = crate::http::Http::new() else { return };
            http.max = TAILLE_MAX;
            let mut prochaine = Instant::now();
            loop {
                if !ACTIF.load(Ordering::SeqCst) {
                    std::thread::park();
                    continue;
                }
                if RELIRE.swap(false, Ordering::SeqCst) {
                    prochaine = Instant::now();
                }
                if let Some(a) = prochaine.checked_duration_since(Instant::now()).filter(|a| !a.is_zero()) {
                    std::thread::park_timeout(a);
                    continue;
                }
                match lire(&mut http) {
                    Some(r) => {
                        crate::dbg(&format!("agenda lu : {} rendez-vous à venir", r.len()));
                        if let Ok(mut e) = ETAT.lock() {
                            *e = r;
                        }
                        prochaine = Instant::now() + if crate::http::limitee() { PERIODE * 4 } else { PERIODE };
                    }
                    None => {
                        crate::dbg("agenda : lecture impossible");
                        prochaine = Instant::now() + Duration::from_secs(300);
                    }
                }
            }
        });
        let _ = FIL.set(h.thread().clone());
    }
}

/// Rendez-vous d'exemple pour `--apercu`.
pub fn donnees_fictives() {
    let j = maintenant().jour;
    let rv = |d: i64, m: Option<u16>, titre: &str| RendezVous {
        quand: Instantane { jour: j + d, minute: m },
        fin: Instantane { jour: j + d + 1, minute: m },
        titre: titre.into(),
    };
    if let Ok(mut e) = ETAT.lock() {
        *e = vec![
            rv(0, Some(23 * 60 + 30), crate::langue::tr("Call with Alex", "Appel avec Alex")),
            rv(1, Some(9 * 60), crate::langue::tr("Dentist", "Dentiste")),
            rv(2, None, crate::langue::tr("Bank holiday", "Jour férié")),
        ];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(jours(1970, 1, 1), 0);
        assert_eq!(date(jours(2028, 2, 29)), (2028, 2, 29));
        assert_eq!(semaine(jours(2026, 12, 30)), 2); // mercredi
    }

    #[test]
    fn simples_et_repetes() {
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Sport\\, salle\r\nDTSTART;TZID=Europe/Paris:20260107T180000\r\n\
            DTEND;TZID=Europe/Paris:20260107T190000\r\nRRULE:FREQ=WEEKLY;BYDAY=WE\r\nEXDATE:20270106T180000\r\nBEGIN:VALARM\r\nSUMMARY:x\r\nEND:VALARM\r\nEND:VEVENT\r\n\
            BEGIN:VEVENT\r\nUID:a\r\nRECURRENCE-ID:20270113T180000\r\nSUMMARY:Sport dépla\r\n cé\r\nDTSTART:20270114T120000\r\nEND:VEVENT\r\n\
            BEGIN:VEVENT\r\nUID:b\r\nSUMMARY:Congé\r\nDTSTART;VALUE=DATE:20261229\r\nDTEND;VALUE=DATE:20261231\r\nEND:VEVENT\r\n\
            BEGIN:VEVENT\r\nUID:c\r\nSUMMARY:Passé\r\nDTSTART:20261201T100000\r\nRRULE:FREQ=DAILY;COUNT=3\r\nEND:VEVENT\r\n\
            BEGIN:VEVENT\r\nUID:d\r\nSUMMARY:Loyer\r\nDTSTART:20260105T080000\r\nRRULE:FREQ=MONTHLY;BYDAY=1TU\r\nEND:VEVENT\r\nEND:VCALENDAR";
        let r = analyser(ics.as_bytes(), Instantane { jour: jours(2026, 12, 30), minute: Some(18 * 60 + 30) });
        let vus: Vec<(i64, &str)> = r.iter().map(|x| (x.quand.jour, x.titre.as_str())).collect();
        assert_eq!(vus[0], (jours(2026, 12, 29), "Congé"));
        assert_eq!(vus[1], (jours(2026, 12, 30), "Sport, salle"));
        assert_eq!(vus[2], (jours(2027, 1, 5), "Loyer"));
        assert_eq!(vus[3], (jours(2027, 1, 14), "Sport déplacé"));
        assert_eq!(vus[4], (jours(2027, 1, 20), "Sport, salle"));
        // Un flux abîmé est ignoré sans planter.
        analyser("BEGIN:VEVENT\nDTSTART:2026é230T1é00\nRRULE:FREQ=MONTHLY;BYDAY=é€;INTERVAL=0\nEND:VEVENT".as_bytes(), maintenant());
        analyser("BEGIN:VEVENT\nDTSTART:20260101\nRRULE:FREQ=MONTHLY;BYDAY=é€\nEND:VEVENT".as_bytes(), maintenant());
        assert!(!vus.iter().any(|v| v.1 == "Passé" || v.0 == jours(2027, 1, 6) || v.0 == jours(2027, 1, 13)));
    }

    const LE_JOUR: Instantane = Instantane { jour: 20_817, minute: Some(600) }; // 30 décembre 2026

    #[test]
    fn lignes_geantes_et_repliees() {
        // Une description repliée de plusieurs Mo, puis un titre replié au milieu d'un caractère, puis un titre énorme.
        let mut ics = b"BEGIN:VEVENT\r\nDTSTART:20261231\r\nDESCRIPTION:x".to_vec();
        ics.extend(b"\r\n yyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyy".repeat(50_000));
        ics.extend(b"\r\nSUMMARY:Caf\xc3\r\n \xa9\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nDTSTART:20270101\r\nSUMMARY:");
        ics.extend(vec![b'z'; 3 << 20]);
        ics.extend(b"\r\nEND:VEVENT\r\n");
        let mut plus_longue = 0;
        lignes(&ics, |l| plus_longue = plus_longue.max(l.len()));
        assert_eq!(plus_longue, LIGNE_MAX);
        let r = analyser(&ics, LE_JOUR);
        assert_eq!((r.len(), r[0].titre.as_str(), r[1].titre.len()), (2, "Café", TITRE_MAX));
    }

    #[test]
    fn un_agenda_piege_reste_borne() {
        let remplir = |motif: &str| motif.repeat(TAILLE_MAX / motif.len());
        // Le pire pour le processeur : des répétitions comptées depuis longtemps, qui ne tombent jamais.
        let liste = "9XX,".repeat(110);
        let compte = format!("BEGIN:VEVENT\nDTSTART:19750101\nRRULE:FREQ=MONTHLY;COUNT=9;BYDAY={liste}\nEND:VEVENT\n");
        let court = "BEGIN:VEVENT\nDTSTART:19750101\nRRULE:FREQ=MONTHLY;COUNT=9;BYDAY=9X\nEND:VEVENT\n".to_string();
        // Des titres énormes, chaque jour ; des milliers d'évènements vides ; des exceptions par milliers.
        let titres = format!("BEGIN:VEVENT\nDTSTART:20260101\nDTEND:20270101\nRRULE:FREQ=DAILY\nSUMMARY:{}\nEND:VEVENT\n", "t".repeat(60_000));
        let petits = "BEGIN:VEVENT\nDTSTART:20261231\nEND:VEVENT\n".to_string();
        let series = "BEGIN:VEVENT\nDTSTART:20260101\nRRULE:FREQ=DAILY\nEND:VEVENT\nBEGIN:VEVENT\nDTSTART:20261231\nRECURRENCE-ID:20261231\nEND:VEVENT\n".to_string();
        let sauf = format!("BEGIN:VEVENT\nDTSTART:20260101\nRRULE:FREQ=DAILY\nEXDATE:{}\nEND:VEVENT\n", "20261231,".repeat(7000));
        for (nom, motif) in [("compte", compte), ("court", court), ("titres", titres), ("petits", petits), ("séries", series), ("sauf", sauf)] {
            let ics = remplir(&motif);
            let t = Instant::now();
            let r = analyser(ics.as_bytes(), LE_JOUR);
            let duree = t.elapsed();
            println!("{nom} : {duree:?}, {} rendez-vous", r.len());
            assert!(r.len() <= RENDUS && r.iter().all(|x| x.titre.len() <= TITRE_MAX), "{nom}");
            assert!(duree < Duration::from_secs(20), "{nom} : {duree:?}");
        }
        // Le compte des jours essayés s'arrête vraiment.
        let e = Evenement { regle: "FREQ=DAILY;COUNT=99999".into(), ..Default::default() };
        let mut essais = 100;
        occurrences(&e, Instantane { jour: 0, minute: None }, 0, 90_000, &mut essais);
        assert_eq!(essais, 0);
    }

    #[test]
    fn un_gros_agenda_ordinaire_garde_ses_rendez_vous() {
        // Vingt ans d'évènements passés ne prennent pas la place des prochains.
        let mut ics = "BEGIN:VEVENT\nDTSTART:20100101T100000\nSUMMARY:vieux\nEND:VEVENT\n".repeat(EVENEMENTS_MAX * 2);
        ics += "BEGIN:VEVENT\nDTSTART:20261231T100000\nSUMMARY:demain\nEND:VEVENT\n";
        let r = analyser(ics.as_bytes(), LE_JOUR);
        assert_eq!(r.iter().map(|x| x.titre.as_str()).collect::<Vec<_>>(), ["demain"]);
    }

    #[test]
    fn liens() {
        assert_eq!(adresse("webcal://a.b/c?d=1"), Some(("a.b", "/c?d=1".into())));
        assert_eq!(adresse("http://a.b/c"), None);
        assert_eq!(adresse("https://u@a.b/c"), None);
    }
}
