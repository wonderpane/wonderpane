// Page « Performances » : la salle des machines steampunk. Unités : planche de 2576 x 1449, calée sur l'image
// images\perfs-steampunk. Mesures par les interfaces de Windows et NVML, dans un fil séparé, et seulement
// tant que la page est visible.
use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::core::{w, Result, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_UNKNOWN;
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W,
    PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
use windows::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_numerics::Matrix3x2;

use crate::commun::{self, col, ellipse, pt, rect, texte, Aligne, SANS, SERIF};
use crate::langue::{anglais, tr};

// ---------------------------------------------------------------- mesures

#[derive(Default, Clone)]
struct Disque {
    lettre: String,
    nom: String,
    activite: f32,
    libre: u64,
    total: u64,
}

impl Disque {
    fn pris(&self) -> f32 {
        if self.total > 0 { 1.0 - self.libre as f32 / self.total as f32 } else { 0.0 }
    }
}

#[derive(Default)]
struct Mesure {
    cpu: f32,
    coeurs: Vec<f32>,
    ram: (u64, u64), // utilisée, totale
    gpu: Option<Gpu>,
    disques: Vec<Disque>,
    reseau: Option<(f64, f64)>, // reçu, envoyé en octets/s ; None sans carte réseau branchée
    programmes: Vec<(String, f32, u64)>,
    temp_cpu: Option<String>,
    batterie: Option<(u8, bool)>, // charge en %, sur secteur
    allume: u64,                  // secondes depuis le démarrage
}

#[derive(Clone, Copy)]
struct Gpu {
    charge: f32,
    vram: Option<(u64, u64)>,
    temp: Option<u32>,
    watts: Option<f32>,
}

// ---------------------------------------------------------------- choix des contenus

/// Ce qu'un cadran peut montrer.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Jauge {
    Processeur,
    Carte,
    Memoire,
    TempCarte,
    Disque,
    Reseau,
}

/// Trois cadrans, toujours remplis par trois mesures différentes, chacun par son premier choix disponible.
fn choisir(m: &Mesure) -> [Jauge; 3] {
    let deux = if m.gpu.is_some() { Jauge::Carte } else { Jauge::Memoire };
    let trois = if m.gpu.is_some_and(|g| g.temp.is_some()) {
        Jauge::TempCarte
    } else if deux != Jauge::Memoire && m.ram.1 > 0 {
        Jauge::Memoire
    } else if !m.disques.is_empty() {
        Jauge::Disque
    } else {
        Jauge::Reseau
    };
    [Jauge::Processeur, deux, trois]
}

/// Les courbes de l'enregistreur : les trois cadrans et la mémoire.
fn courbes(c: [Jauge; 3]) -> Vec<Jauge> {
    let mut v = vec![c[0], c[1]];
    if !v.contains(&Jauge::Memoire) {
        v.push(Jauge::Memoire);
    }
    if !v.contains(&c[2]) {
        v.push(c[2]);
    }
    v
}

/// Une mesure absente moins de dix secondes garde sa dernière valeur : le cadre ne change pas pour si peu.
const REPIT: Duration = Duration::from_secs(10);

fn tenir<T: Copy>(neuf: Option<T>, garde: &mut Option<(T, Instant)>, t: Instant) -> Option<T> {
    match neuf {
        Some(v) => *garde = Some((v, t)),
        None if garde.is_some_and(|(_, q)| t.saturating_duration_since(q) > REPIT) => *garde = None,
        None => {}
    }
    garde.map(|g| g.0)
}

/// Charge de chaque carte d'après les compteurs « GPU Engine » : un compteur par programme et par moteur
/// (`pid_4_luid_0x0_0x1_phys_0_eng_3_engtype_3D`). Les programmes s'additionnent, le moteur le plus chargé compte.
fn charges<'a>(compteurs: impl Iterator<Item = (&'a str, f32)>) -> HashMap<String, f32> {
    let mut moteurs: HashMap<(String, String), f32> = HashMap::new();
    for (nom, v) in compteurs {
        let Some((carte, moteur)) = nom.find("luid_").and_then(|i| nom[i..].split_once("_eng_")) else { continue };
        *moteurs.entry((carte.into(), moteur.into())).or_default() += v;
    }
    let mut cartes: HashMap<String, f32> = HashMap::new();
    for ((carte, _), v) in moteurs {
        let c = cartes.entry(carte).or_default();
        *c = c.max(v.min(100.0));
    }
    cartes
}

/// La carte suivie : la plus active. Une autre ne la remplace qu'après dix secondes nettement devant.
#[derive(Default)]
struct Suivie {
    carte: String,
    depuis: Option<Instant>,
}

impl Suivie {
    fn suivre(&mut self, cartes: &HashMap<String, f32>, t: Instant) -> Option<f32> {
        let (nom, max) = cartes.iter().max_by(|a, b| a.1.total_cmp(b.1).then(b.0.cmp(a.0)))?;
        match cartes.get(&self.carte) {
            None => (self.carte, self.depuis) = (nom.clone(), None),
            Some(&v) if *max > v + 10.0 => {
                let depuis = *self.depuis.get_or_insert(t);
                if t.saturating_duration_since(depuis) >= REPIT {
                    (self.carte, self.depuis) = (nom.clone(), None);
                }
            }
            Some(_) => self.depuis = None,
        }
        cartes.get(&self.carte).copied()
    }
}

fn systeme() -> String {
    std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())
}

/// Les disques montrés et le nombre des autres : tous jusqu'à cinq ; au-delà, quatre (système, puis les plus remplis).
fn montres<'a>(d: &'a [Disque], systeme: &str) -> (Vec<&'a Disque>, usize) {
    let mut v: Vec<&Disque> = d.iter().collect();
    if v.len() <= 5 {
        return (v, 0);
    }
    v.sort_by(|a, b| (b.lettre == systeme).cmp(&(a.lettre == systeme)).then(b.pris().total_cmp(&a.pris())));
    v.truncate(4);
    (v, d.len() - 4)
}

#[link(name = "ntdll")]
extern "system" {
    fn NtQuerySystemInformation(classe: u32, tampon: *mut c_void, taille: u32, rendu: *mut u32) -> i32;
}

type NvmlDev = *mut c_void;

struct Nvml {
    dev: NvmlDev,
    charge: unsafe extern "C" fn(NvmlDev, *mut [u32; 2]) -> i32,
    memoire: unsafe extern "C" fn(NvmlDev, *mut [u64; 3]) -> i32,
    temp: unsafe extern "C" fn(NvmlDev, u32, *mut u32) -> i32,
    watts: unsafe extern "C" fn(NvmlDev, *mut u32) -> i32,
}

/// La bibliothèque est installée avec le pilote NVIDIA, dans System32 : jamais cherchée à côté du programme.
unsafe fn nvml() -> Option<Nvml> {
    let h = LoadLibraryExW(w!("nvml.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
    macro_rules! f {
        ($n:literal) => {
            std::mem::transmute(GetProcAddress(h, windows::core::s!($n))?)
        };
    }
    let init: unsafe extern "C" fn() -> i32 = f!("nvmlInit_v2");
    let poignee: unsafe extern "C" fn(u32, *mut NvmlDev) -> i32 = f!("nvmlDeviceGetHandleByIndex_v2");
    let mut dev = std::ptr::null_mut();
    if init() != 0 || poignee(0, &mut dev) != 0 {
        return None;
    }
    Some(Nvml {
        dev,
        charge: f!("nvmlDeviceGetUtilizationRates"),
        memoire: f!("nvmlDeviceGetMemoryInfo"),
        temp: f!("nvmlDeviceGetTemperature"),
        watts: f!("nvmlDeviceGetPowerUsage"),
    })
}

impl Nvml {
    unsafe fn lire(&self) -> Option<Gpu> {
        let (mut u, mut m, mut t, mut p) = ([0u32; 2], [0u64; 3], 0u32, 0u32);
        if (self.charge)(self.dev, &mut u) != 0 || (self.memoire)(self.dev, &mut m) != 0 {
            return None;
        }
        if (self.temp)(self.dev, 0, &mut t) != 0 {
            t = 0;
        }
        let watts = ((self.watts)(self.dev, &mut p) == 0).then(|| p as f32 / 1000.0);
        Some(Gpu { charge: u[0] as f32, vram: Some((m[2], m[0])), temp: (t > 0).then_some(t), watts })
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct TempsProc {
    repos: i64,
    noyau: i64,
    utilisateur: i64,
    dpc: i64,
    interruptions: i64,
    nombre: u32,
}

struct Releveur {
    avant: Option<Instant>,
    coeurs: Vec<TempsProc>,
    procs: HashMap<usize, i64>,
    reseau: (u64, u64),
    pdh: Option<(PDH_HQUERY, PDH_HCOUNTER)>,
    nvml: Option<Nvml>,
    /// Compteurs « GPU Engine » de Windows, pour les cartes sans NVML (AMD, Intel).
    moteurs: Option<PDH_HCOUNTER>,
    suivie: Suivie,
    garde_gpu: Option<(Gpu, Instant)>,
    garde_temp: Option<(u32, Instant)>,
    tampon: Vec<u64>,
}

impl Releveur {
    unsafe fn new() -> Releveur {
        let (mut q, mut c) = (PDH_HQUERY::default(), PDH_HCOUNTER::default());
        let pdh = (PdhOpenQueryW(PCWSTR::null(), 0, &mut q) == 0
            && PdhAddEnglishCounterW(q, w!("\\LogicalDisk(*)\\% Idle Time"), 0, &mut c) == 0)
            .then_some((q, c));
        let nvml = nvml();
        // Des centaines de compteurs : demandés seulement quand NVML ne répond pas.
        let moteurs = pdh.filter(|_| nvml.is_none()).and_then(|(q, _)| {
            let mut c = PDH_HCOUNTER::default();
            (PdhAddEnglishCounterW(q, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut c) == 0).then_some(c)
        });
        Releveur {
            avant: None,
            coeurs: Vec::new(),
            procs: HashMap::new(),
            reseau: (0, 0),
            pdh,
            nvml,
            moteurs,
            suivie: Suivie::default(),
            garde_gpu: None,
            garde_temp: None,
            tampon: vec![0; 1 << 16],
        }
    }

    unsafe fn processeur(&mut self, m: &mut Mesure) {
        let mut v = [TempsProc::default(); 128];
        let mut rendu = 0u32;
        if NtQuerySystemInformation(8, v.as_mut_ptr().cast(), std::mem::size_of_val(&v) as u32, &mut rendu) != 0 {
            return;
        }
        let n = rendu as usize / std::mem::size_of::<TempsProc>();
        if self.coeurs.len() == n {
            let (mut occ, mut tot) = (0i64, 0i64);
            for (a, b) in self.coeurs.iter().zip(&v[..n]) {
                let total = (b.noyau - a.noyau) + (b.utilisateur - a.utilisateur);
                let actif = total - (b.repos - a.repos);
                m.coeurs.push((100.0 * actif as f32 / total.max(1) as f32).clamp(0.0, 100.0));
                occ += actif;
                tot += total;
            }
            m.cpu = (100.0 * occ as f32 / tot.max(1) as f32).clamp(0.0, 100.0);
        }
        self.coeurs = v[..n].to_vec();
    }

    /// Les programmes les plus gourmands (instances de même nom additionnées).
    unsafe fn programmes(&mut self, m: &mut Mesure, dt: f64) -> bool {
        let mut rendu = 0u32;
        for _ in 0..3 {
            let taille = (self.tampon.len() * 8) as u32;
            if NtQuerySystemInformation(5, self.tampon.as_mut_ptr().cast(), taille, &mut rendu) == 0 {
                break;
            }
            self.tampon.resize(rendu as usize / 8 + 4096, 0);
            rendu = 0;
        }
        if rendu == 0 {
            return false;
        }
        let base = self.tampon.as_ptr().cast::<u8>();
        let lire = |o: usize| std::ptr::read_unaligned(base.add(o).cast::<i64>());
        let ncpu = m.coeurs.len().max(1) as f64;
        let mut par_nom: HashMap<String, (f64, u64)> = HashMap::new();
        let mut temps = HashMap::new();
        let mut hwinfo = false;
        let mut o = 0usize;
        loop {
            let suivant = std::ptr::read_unaligned(base.add(o).cast::<u32>()) as usize;
            let prive = lire(o + 8).max(0) as u64;
            let cpu = lire(o + 40) + lire(o + 48);
            let long = std::ptr::read_unaligned(base.add(o + 56).cast::<u16>()) as usize / 2;
            let nom_ptr = std::ptr::read_unaligned(base.add(o + 64).cast::<*const u16>());
            let pid = std::ptr::read_unaligned(base.add(o + 80).cast::<usize>());
            if pid != 0 && !nom_ptr.is_null() {
                let nom = String::from_utf16_lossy(std::slice::from_raw_parts(nom_ptr, long));
                let nom = nom.strip_suffix(".exe").unwrap_or(&nom).to_string();
                hwinfo |= nom.to_ascii_lowercase().starts_with("hwinfo");
                temps.insert(pid, cpu);
                let e = par_nom.entry(nom).or_default();
                if let Some(a) = self.procs.get(&pid) {
                    e.0 += (cpu - a).max(0) as f64 / (dt * 1e7 * ncpu) * 100.0;
                }
                e.1 += prive;
            }
            if suivant == 0 {
                break;
            }
            o += suivant;
        }
        self.procs = temps;
        let mut v: Vec<(String, f32, u64)> = par_nom.into_iter().map(|(n, (c, r))| (n, c as f32, r)).collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1).then(b.2.cmp(&a.2)));
        v.truncate(5);
        m.programmes = v;
        hwinfo
    }

    unsafe fn disques(&mut self, m: &mut Mesure) {
        let mut actif: HashMap<String, f32> = HashMap::new();
        if let Some((_, c)) = self.pdh {
            for (nom, v) in valeurs(c) {
                actif.insert(nom, (100.0 - v).clamp(0.0, 100.0));
            }
        }
        let masque = GetLogicalDrives();
        for i in 0..26u8 {
            if masque & (1 << i) == 0 {
                continue;
            }
            let lettre = format!("{}:", (b'A' + i) as char);
            let racine = HSTRING::from(format!("{lettre}\\"));
            if GetDriveTypeW(&racine) != 3 {
                continue; // disques fixes seulement : un lecteur réseau injoignable ne doit rien bloquer
            }
            let (mut libre, mut total) = (0u64, 0u64);
            if GetDiskFreeSpaceExW(&racine, None, Some(&mut total), Some(&mut libre)).is_err() || total < 4 << 30 {
                continue;
            }
            let activite = actif.get(&lettre).copied().unwrap_or(0.0);
            let mut nom = [0u16; 64];
            let _ = GetVolumeInformationW(&racine, Some(&mut nom), None, None, None, None);
            let nom = String::from_utf16_lossy(&nom[..nom.iter().position(|&c| c == 0).unwrap_or(0)]);
            m.disques.push(Disque { lettre, nom, activite, libre, total });
        }
    }

    unsafe fn reseau(&mut self, m: &mut Mesure, dt: f64) {
        let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut table).0 != 0 || table.is_null() {
            return;
        }
        let lignes = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        let (mut recu, mut envoye, mut branche) = (0u64, 0u64, false);
        for l in lignes {
            // Cartes physiques seulement, pour ne pas compter deux fois le trafic des tunnels et filtres.
            if l.InterfaceAndOperStatusFlags._bitfield & 1 != 0 {
                branche |= l.OperStatus.0 == 1;
                recu += l.InOctets;
                envoye += l.OutOctets;
            }
        }
        FreeMibTable(table.cast());
        if self.avant.is_some() && branche {
            m.reseau = Some((recu.saturating_sub(self.reseau.0) as f64 / dt, envoye.saturating_sub(self.reseau.1) as f64 / dt));
        }
        self.reseau = (recu, envoye);
    }

    unsafe fn relever(&mut self) -> Mesure {
        let mut m = Mesure::default();
        let dt = self.avant.map(|a| a.elapsed().as_secs_f64()).unwrap_or(1.0).max(0.05);
        // Un seul relevé PDH pour les disques et les cartes graphiques.
        if let Some((q, _)) = self.pdh {
            let _ = PdhCollectQueryData(q);
        }
        self.processeur(&mut m);
        let hwinfo = self.programmes(&mut m, dt);
        self.disques(&mut m);
        self.reseau(&mut m, dt);
        let mut mem = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if GlobalMemoryStatusEx(&mut mem).is_ok() {
            m.ram = (mem.ullTotalPhys - mem.ullAvailPhys, mem.ullTotalPhys);
        }
        let t = Instant::now();
        let lu = match (&self.nvml, self.moteurs) {
            (Some(n), _) => n.lire(),
            (None, Some(c)) => {
                let v = valeurs(c);
                let cartes = charges(v.iter().map(|(n, v)| (n.as_str(), *v)));
                self.suivie.suivre(&cartes, t).map(|charge| Gpu { charge, vram: None, temp: None, watts: None })
            }
            _ => None,
        };
        let temp = tenir(lu.and_then(|g| g.temp), &mut self.garde_temp, t);
        m.gpu = tenir(lu, &mut self.garde_gpu, t).map(|g| Gpu { temp, ..g });
        m.batterie = crate::economie::batterie();
        m.allume = GetTickCount64() / 1000;
        m.temp_cpu = if hwinfo { temperature_hwinfo() } else { None };
        self.avant = Some(Instant::now());
        m
    }
}

/// Les valeurs d'un compteur PDH à instances multiples, après `PdhCollectQueryData`.
unsafe fn valeurs(c: PDH_HCOUNTER) -> Vec<(String, f32)> {
    let (mut taille, mut n) = (0u32, 0u32);
    PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut taille, &mut n, None);
    if taille == 0 {
        return Vec::new();
    }
    let mut t = vec![0u64; taille as usize / 8 + 1];
    let p = t.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
    if PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut taille, &mut n, Some(p)) != 0 {
        return Vec::new();
    }
    std::slice::from_raw_parts(p, n as usize)
        .iter()
        .filter(|e| e.FmtValue.CStatus <= 1)
        .map(|e| (e.szName.to_string().unwrap_or_default(), e.FmtValue.Anonymous.doubleValue as f32))
        .collect()
}

unsafe fn valeur_hwinfo(nom: &str) -> Option<String> {
    let mut t = [0u16; 128];
    let mut n = 256u32;
    let r = RegGetValueW(
        HKEY_CURRENT_USER,
        w!("Software\\HWiNFO64\\VSB"),
        &HSTRING::from(nom),
        RRF_RT_REG_SZ,
        None,
        Some(t.as_mut_ptr().cast()),
        Some(&mut n),
    );
    r.is_ok().then(|| String::from_utf16_lossy(&t[..(n as usize / 2).saturating_sub(1)]))
}

/// Température du processeur publiée par HWiNFO (« Report value in Gadget »), sans pilote de notre part.
unsafe fn temperature_hwinfo() -> Option<String> {
    for i in 0..64 {
        let nom = valeur_hwinfo(&format!("Label{i}"))?;
        if nom.contains("CPU") {
            let v = valeur_hwinfo(&format!("Value{i}"))?;
            if v.contains('°') {
                return Some(v);
            }
        }
    }
    None
}

static PERIODE: AtomicU64 = AtomicU64::new(0);
static GENERATION: AtomicU64 = AtomicU64::new(0);
static MESURE: Mutex<Option<Arc<Mesure>>> = Mutex::new(None);

/// Durée couverte par l'enregistreur.
const MEMOIRE_S: f32 = 300.0;

/// Un relevé gardé pour les courbes.
#[derive(Clone, Copy)]
struct Point {
    quand: Instant,
    cpu: f32,
    gpu: Option<f32>,
    temp: Option<f32>,
    ram: f32,
    disque: f32, // activité du disque système
    reseau: (f64, f64),
}

impl Point {
    /// Hauteur sur l'enregistreur, de 0 à 100.
    fn valeur(&self, j: Jauge) -> Option<f32> {
        match j {
            Jauge::Processeur => Some(self.cpu),
            Jauge::Carte => self.gpu,
            Jauge::Memoire => Some(self.ram),
            Jauge::TempCarte => self.temp,
            Jauge::Disque => Some(self.disque),
            Jauge::Reseau => Some(100.0 * decades(self.reseau.0)),
        }
    }
}

static HISTOIRE: Mutex<VecDeque<Point>> = Mutex::new(VecDeque::new());

fn activite_systeme(m: &Mesure) -> f32 {
    let s = systeme();
    m.disques.iter().find(|d| d.lettre == s).or(m.disques.first()).map_or(0.0, |d| d.activite)
}

fn retenir(m: &Mesure) {
    let Ok(mut h) = HISTOIRE.lock() else { return };
    let maintenant = Instant::now();
    h.push_back(Point {
        quand: maintenant,
        cpu: m.cpu,
        gpu: m.gpu.map(|g| g.charge),
        temp: m.gpu.and_then(|g| g.temp).map(|t| t as f32),
        ram: if m.ram.1 > 0 { 100.0 * m.ram.0 as f32 / m.ram.1 as f32 } else { 0.0 },
        disque: activite_systeme(m),
        reseau: m.reseau.unwrap_or_default(),
    });
    while h.front().is_some_and(|p| maintenant.duration_since(p.quand).as_secs_f32() > MEMOIRE_S) {
        h.pop_front();
    }
}
static FIL: OnceLock<std::thread::Thread> = OnceLock::new();

/// Période de mesure en millisecondes ; 0 = aucune mesure.
pub fn regler(ms: u64) {
    if PERIODE.swap(ms, Ordering::SeqCst) == ms {
        return;
    }
    if let Some(f) = FIL.get() {
        f.unpark();
    } else if ms > 0 {
        let h = std::thread::spawn(|| unsafe {
            let mut r = Releveur::new();
            loop {
                let ms = PERIODE.load(Ordering::SeqCst);
                if ms == 0 {
                    r.avant = None;
                    r.coeurs.clear();
                    r.procs.clear();
                    std::thread::park();
                    continue;
                }
                let premiere = r.avant.is_none();
                let m = r.relever();
                if premiere {
                    // Il faut deux relevés pour mesurer une activité.
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                }
                retenir(&m);
                if let Ok(mut g) = MESURE.lock() {
                    *g = Some(Arc::new(m));
                }
                GENERATION.fetch_add(1, Ordering::SeqCst);
                std::thread::park_timeout(Duration::from_millis(ms));
            }
        });
        let _ = FIL.set(h.thread().clone());
    }
}

// ---------------------------------------------------------------- dessin

const CREME: u32 = 0xf1e6cc;
const DOUX: u32 = 0xc9b68f;
const ENCRE: u32 = 0x2b1b0e;
const ROUGE: u32 = 0x8e1f12;
const LAITON: u32 = 0xb8965c;
// Encres de l'enregistreur.
const E_CPU: u32 = 0xa3261a;
const E_GPU: u32 = 0x1f4e8c;
const E_RAM: u32 = 0x2f6b3a;
const E_TEMP: u32 = 0xb06a12;
const E_DISQUE: u32 = 0x6b3a8c;
const E_RESEAU: u32 = 0x0f6f78;

/// L'encre d'une courbe, sur le papier clair ou dans la variante sombre.
fn teinte_courbe(j: Jauge, sombre: bool) -> u32 {
    let (clair, nuit) = match j {
        Jauge::Processeur => (E_CPU, 0xff6a5a),
        Jauge::Carte => (E_GPU, 0x6fb0ff),
        Jauge::Memoire => (E_RAM, 0x7fd08a),
        Jauge::TempCarte => (E_TEMP, 0xffb648),
        Jauge::Disque => (E_DISQUE, 0xc59bff),
        Jauge::Reseau => (E_RESEAU, 0x5fd6de),
    };
    if sombre { nuit } else { clair }
}

pub struct Cible {
    rt: ID2D1RenderTarget,
    /// Planche composée, avec la génération des mesures et les choix d'affichage qu'elle montre.
    cache: Option<(ID2D1BitmapRenderTarget, Cle)>,
    /// Variante sombre des cadrans et de l'enregistreur.
    pub sombre: bool,
    fond: Option<ID2D1Bitmap>,
    solide: ID2D1SolidColorBrush,
    trait_rond: ID2D1StrokeStyle,
    vue: u64,
    aiguilles: [(f32, f32); 3], // position et vitesse, de 0 à 1
    /// Où vont les aiguilles : fixé quand la planche est composée.
    cibles: [f32; 3],
    dernier: Instant,
    depart: Instant,
}

/// Génération des mesures, programmes, variante sombre, anglais, noms masqués.
type Cle = (u64, bool, bool, bool, bool);

fn masque() -> bool {
    commun::MASQUE.load(Ordering::Relaxed)
}

fn go(o: u64) -> f64 {
    o as f64 / (1u64 << 30) as f64
}

/// Un nombre avec la virgule en français.
fn nombre(v: f64, decimales: usize) -> String {
    let s = format!("{v:.decimales$}");
    if anglais() { s } else { s.replace('.', ",") }
}

fn pc(v: f32) -> String {
    if anglais() { format!("{v:.0}%") } else { format!("{v:.0} %") }
}

/// « 410 Go » ou « 1,2 To » (GB, TB en anglais).
fn volume(o: u64) -> String {
    if go(o) >= 1000.0 {
        format!("{} {}", nombre(go(o) / 1024.0, 1), tr("TB", "To"))
    } else {
        format!("{} {}", nombre(go(o), 0), tr("GB", "Go"))
    }
}

fn debit(o: f64) -> String {
    if o >= 1e6 {
        format!("{} {}", nombre(o / 1e6, 1), tr("MB/s", "Mo/s"))
    } else {
        format!("{} {}", nombre(o / 1e3, 0), tr("KB/s", "ko/s"))
    }
}

fn duree(s: u64) -> String {
    let (j, h, min) = (s / 86400, s / 3600 % 24, s / 60 % 60);
    match (j, h) {
        (0, 0) => format!("{min} min"),
        (0, _) => format!("{h} h {min:02}"),
        _ => format!("{j} {} {h} h", tr("d", "j")),
    }
}

/// Un nom trop long, coupé proprement.
fn court(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.into()
    } else {
        format!("{}…", s.chars().take(max - 1).collect::<String>().trim_end())
    }
}

/// Échelle du cadran réseau : quatre décades, de 10 ko/s à 100 Mo/s.
fn decades(o: f64) -> f32 {
    ((o.max(1e4) / 1e4).log10() / 4.0).clamp(0.0, 1.0) as f32
}

struct Cadran {
    titre: String,
    reperes: [String; 5],
    valeur: String,
    aiguille: f32, // de 0 à 1
}

fn cadran_de(j: Jauge, m: &Mesure) -> Cadran {
    let cent = || [0, 25, 50, 75, 100].map(|v: u32| v.to_string());
    let fait = |titre: &str, reperes, valeur, aiguille| Cadran { titre: titre.into(), reperes, valeur, aiguille };
    match j {
        Jauge::Processeur => fait(tr("Processor", "Processeur"), cent(), pc(m.cpu), m.cpu / 100.0),
        Jauge::Carte => {
            let v = m.gpu.map_or(0.0, |g| g.charge);
            fait(tr("Graphics card", "Carte graphique"), cent(), pc(v), v / 100.0)
        }
        Jauge::Memoire => {
            let v = if m.ram.1 > 0 { 100.0 * m.ram.0 as f32 / m.ram.1 as f32 } else { 0.0 };
            fait(tr("Memory", "Mémoire"), cent(), pc(v), v / 100.0)
        }
        Jauge::TempCarte => {
            let t = m.gpu.and_then(|g| g.temp).unwrap_or(20);
            let reperes = [20, 40, 60, 80, 100].map(|v: u32| v.to_string());
            fait(tr("GPU temp.", "Temp. GPU"), reperes, format!("{t} °C"), (t as f32 - 20.0) / 80.0)
        }
        Jauge::Disque => {
            let v = activite_systeme(m);
            let titre = format!("{} {}", tr("Disk", "Disque"), systeme());
            fait(&titre, cent(), pc(v), v / 100.0)
        }
        Jauge::Reseau => {
            let v = m.reseau.map_or(0.0, |r| r.0);
            let reperes = ["10k", "100k", "1M", "10M", "100M"].map(String::from);
            fait(tr("Network", "Réseau"), reperes, debit(v), decades(v))
        }
    }
}

/// Position sur une échelle logarithmique de 1 ko/s à 125 Mo/s (un gigabit).
fn echelle(o: f64) -> f32 {
    ((o.max(1e3) / 1e3).log10() / (125e6f64 / 1e3).log10()).clamp(0.0, 1.0) as f32
}

impl Cible {
    pub unsafe fn creer(factory: &ID2D1Factory, hwnd: HWND, w: u32, h: u32) -> Result<Cible> {
        let rtp = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_UNKNOWN, alphaMode: D2D1_ALPHA_MODE_IGNORE },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U { width: w, height: h },
            presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY,
        };
        let rt = commun::cible_rendu_avec(factory, &rtp, &hp)?;
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let style = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            dashCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            miterLimit: 2.0,
            dashStyle: D2D1_DASH_STYLE_SOLID,
            dashOffset: 0.0,
        };
        Ok(Cible {
            fond: commun::image_theme(&rt, "perfs"),
            solide: rt.CreateSolidColorBrush(&col(0xffffff, 1.0), None)?,
            trait_rond: factory.CreateStrokeStyle(&style, None)?,
            cache: None,
            sombre: false,
            rt,
            vue: 0,
            aiguilles: [(0.0, 0.0); 3],
            cibles: [0.0; 3],
            dernier: Instant::now(),
            depart: Instant::now(),
        })
    }

    /// La prochaine image sera recomposée (contrôle du cadrage).
    pub fn recomposer(&mut self) {
        self.cache = None;
    }

    /// Vrai quand de nouvelles mesures attendent d'être affichées.
    pub fn perime(&self) -> bool {
        self.vue != GENERATION.load(Ordering::SeqCst)
    }

    unsafe fn couleur(&self, c: u32, a: f32) -> &ID2D1SolidColorBrush {
        self.solide.SetColor(&col(c, a));
        &self.solide
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn t(&self, s: &str, fam: usize, gras: i32, taille: f32, x: f32, y: f32, larg: f32, c: u32, al: Aligne) {
        if c == CREME || c == DOUX {
            texte(&self.rt, self.couleur(0x000000, 0.7), s, fam, gras, taille, x + 2.0, y + 2.0, larg, al, false);
        }
        texte(&self.rt, self.couleur(c, 1.0), s, fam, gras, taille, x, y, larg, al, false);
    }

    unsafe fn disque(&self, x: f32, y: f32, r: f32, c: u32, a: f32) {
        self.rt.FillEllipse(&ellipse(x, y, r, r), self.couleur(c, a));
    }

    unsafe fn ligne(&self, a: (f32, f32), b: (f32, f32), c: u32, al: f32, ep: f32) {
        self.rt.DrawLine(pt(a.0, a.1), pt(b.0, b.1), self.couleur(c, al), ep, Some(&self.trait_rond));
    }

    unsafe fn rectangle(&self, l: f32, t: f32, r: f32, b: f32, c: u32, a: f32) {
        self.rt.FillRectangle(&rect(l, t, r, b), self.couleur(c, a));
    }

    /// Avance les aiguilles vers leur cible, comme un ressort amorti.
    fn animer(&mut self, cibles: [f32; 3]) {
        let dt = self.dernier.elapsed().as_secs_f32().min(0.25);
        self.dernier = Instant::now();
        let pas = (dt / 0.01).ceil().max(1.0) as usize;
        let h = dt / pas as f32;
        for (a, but) in self.aiguilles.iter_mut().zip(cibles) {
            for _ in 0..pas {
                a.1 += (55.0 * (but - a.0) - 9.5 * a.1) * h;
                a.0 += a.1 * h;
            }
        }
    }

    /// Grand cadran : graduations sur 240 degrés (elles tombent sur celles du décor), chiffres, titre et valeur dessous.
    unsafe fn cadran(&self, x: f32, y: f32, c: &Cadran) {
        let r = 148.0;
        let encre = if self.sombre { CREME } else { ENCRE };
        if self.fond.is_none() {
            self.disque(x, y, r + 18.0, LAITON, 1.0);
            self.disque(x, y, r, 0xf1e8d0, 1.0);
        }
        if self.sombre {
            self.disque(x, y, r + 4.0, 0x0b1322, 0.96);
        }
        let pos = |v: f32, d: f32| {
            let a = (150.0 + 240.0 * v).to_radians();
            (x + d * a.cos(), y + d * a.sin())
        };
        // Arc rouge au-delà de 85 %.
        for i in 0..24 {
            let a = 0.85 + 0.15 * i as f32 / 24.0;
            self.ligne(pos(a, r * 0.91), pos(a + 0.15 / 24.0, r * 0.91), 0xc0392b, 0.55, r * 0.07);
        }
        for i in 0..=40 {
            let v = i as f32 / 40.0;
            let grand = i % 10 == 0;
            let moyen = i % 5 == 0;
            let dedans = if grand { 0.80 } else if moyen { 0.85 } else { 0.89 };
            self.ligne(pos(v, r * dedans), pos(v, r * 0.95), encre, 0.8, if grand { 3.4 } else { 1.4 });
        }
        for (i, n) in c.reperes.iter().enumerate() {
            // Les repères longs (« 100M ») rentrent un peu, pour ne pas toucher leur trait.
            let (px, py) = pos(i as f32 / 4.0, r * if n.len() > 3 { 0.54 } else { 0.60 });
            self.t(n, SERIF, 600, 24.0, px, py - 16.0, 80.0, encre, Aligne::Centre);
        }
        // Sous la course de l'aiguille : elle ne touche ni le titre ni la valeur.
        self.t(&c.titre, SERIF, 600, 24.0, x, y + 57.0, 220.0, encre, Aligne::Centre);
        let taille = commun::ajuste(&c.valeur, SANS, 700, 34.0, 112.0);
        self.t(&c.valeur, SANS, 700, taille, x, y + 84.0 + (34.0 - taille) * 0.7, 190.0, encre, Aligne::Centre);
        crate::controle::cadre_rond(&self.rt, x, y, r);
    }

    unsafe fn aiguille(&self, x: f32, y: f32, v: Option<f32>) {
        let r = 148.0;
        let pos = |v: f32, d: f32| {
            let a = (150.0 + 240.0 * v).to_radians();
            (x + d * a.cos(), y + d * a.sin())
        };
        if let Some(v) = v {
            let v = v.clamp(0.0, 1.0);
            let bout = pos(v, r * 0.76);
            let queue = pos(v, -r * 0.10);
            crate::controle::aiguille(&self.rt, x, y, r * 0.76, r * 0.10, (150.0, 390.0));
            self.ligne((queue.0 + 5.0, queue.1 + 8.0), (bout.0 + 5.0, bout.1 + 8.0), 0x000000, 0.18, 6.0);
            self.ligne(queue, pos(v, r * 0.34), ROUGE, 1.0, 7.0);
            self.ligne(pos(v, r * 0.30), bout, ROUGE, 1.0, 3.4);
            self.disque(x, y, 13.0, 0x6d5130, 1.0);
            self.disque(x, y, 8.0, 0xd9bd86, 1.0);
            self.disque(x - 2.0, y - 2.0, 2.5, 0xfff4d6, 0.9);
        }
    }

    /// L'enregistreur : les cinq dernières minutes.
    unsafe fn enregistreur(&self, m: &Mesure, h: &[Point], choix: [Jauge; 3]) {
        let (l, r, haut, bas) = (826.0f32, 1780.0f32, 704.0f32, 836.0f32);
        let encre = if self.sombre { CREME } else { ENCRE };
        if self.fond.is_none() {
            self.rectangle(750.0, 636.0, 1825.0, 890.0, 0xf1e8d0, 1.0);
        }
        if self.sombre {
            self.rectangle(750.0, 637.0, 1826.0, 889.0, 0x0b1322, 0.96);
        }
        crate::controle::cadre(&self.rt, [746.0, 634.0, 1830.0, 891.0]);
        for i in 0..=4 {
            let y = bas - (bas - haut) * i as f32 / 4.0;
            self.ligne((l, y), (r, y), encre, 0.14, 1.2);
            // Un repère sur deux : à 24 unités, cinq chiffres se toucheraient.
            if i % 2 == 0 {
                self.t(&(i * 25).to_string(), SANS, 400, 24.0, l - 10.0, y - 16.0, 60.0, encre, Aligne::Droite);
            }
        }
        for i in 0..=5 {
            let x = r - (r - l) * i as f32 / 5.0;
            self.ligne((x, haut), (x, bas), encre, 0.14, 1.2);
            let n = if i == 0 { tr("now", "maintenant").to_string() } else { format!("−{i} min") };
            self.t(&n, SANS, 400, 24.0, x, bas + 14.0, 140.0, encre, if i == 0 { Aligne::Droite } else { Aligne::Centre });
        }
        let series = courbes(choix);
        for (i, &j) in series.iter().enumerate() {
            let x = if series.len() == 4 { [770.0, 1022.0, 1328.0, 1544.0][i] } else { 776.0 + 350.0 * i as f32 };
            let c = cadran_de(j, m);
            self.ligne((x, 668.0), (x + 22.0, 668.0), teinte_courbe(j, self.sombre), 1.0, 5.0);
            self.t(&format!("{} {}", c.titre, c.valeur), SERIF, 600, 24.0, x + 30.0, 652.0, 290.0, encre, Aligne::Gauche);
        }
        let maintenant = Instant::now();
        // Le processeur en dernier, par-dessus les autres.
        for &j in series.iter().rev() {
            let c = teinte_courbe(j, self.sombre);
            let mut avant: Option<(f32, f32, Instant)> = None;
            for p in h {
                let Some(v) = p.valeur(j) else { continue };
                let age = maintenant.duration_since(p.quand).as_secs_f32();
                let x = r - (r - l) * (age / MEMOIRE_S).min(1.0);
                let y = bas - (bas - haut) * (v / 100.0).clamp(0.0, 1.0);
                if let Some((ax, ay, q)) = avant {
                    // Un trou (page masquée, veille) n'est pas relié.
                    if p.quand.duration_since(q).as_secs_f32() < 12.0 {
                        self.ligne((ax, ay), (x, y), c, 0.9, if j == Jauge::Processeur { 2.8 } else { 2.2 });
                    }
                }
                avant = Some((x, y, p.quand));
            }
            if let Some((x, y, _)) = avant {
                self.disque(x, y, 4.5, c, 1.0);
            }
        }
    }

    /// Un disque : sa barre de remplissage, orange s'il est presque plein.
    unsafe fn jauge(&self, x0: f32, x1: f32, y: f32, h: f32, pris: f32) {
        self.rectangle(x0, y, x1, y + h, 0xffffff, 0.12);
        self.rectangle(x0, y, x0 + (x1 - x0) * pris, y + h, if pris > 0.9 { 0xff8a3c } else { 0xd8a34a }, 1.0);
    }

    /// Voyant d'activité.
    unsafe fn voyant(&self, x: f32, y: f32, activite: f32) {
        self.disque(x, y, 6.0, 0xffc861, 0.12 + 0.88 * (activite / 60.0).min(1.0));
    }

    /// Les disques, dans la partie gauche de la vitre, disposés selon leur nombre.
    unsafe fn disques(&self, d: &[Disque]) {
        let (vus, autres) = montres(d, &systeme());
        let couleur = |d: &Disque| if d.pris() > 0.9 { 0xffa040 } else { CREME };
        let libre = |d: &Disque| format!("{} {}", volume(d.libre), tr("free", "libres"));
        let nom = |d: &Disque| if d.nom.is_empty() || masque() { tr("Local disk", "Disque local").into() } else { court(&d.nom, 18) };
        match vus.len() {
            1 => {
                let d = vus[0];
                self.t(&format!("{}  {}", d.lettre, nom(d)), SERIF, 700, 34.0, 794.0, 1014.0, 470.0, CREME, Aligne::Gauche);
                self.jauge(794.0, 1262.0, 1072.0, 34.0, d.pris());
                let s = format!("{} {} {}", libre(d), tr("of", "sur"), volume(d.total));
                self.t(&s, SANS, 400, 30.0, 794.0, 1120.0, 470.0, couleur(d), Aligne::Gauche);
                self.voyant(806.0, 1188.0, d.activite);
                self.t(&format!("{} {}", tr("Activity", "Activité"), pc(d.activite)), SANS, 400, 26.0, 824.0, 1170.0, 300.0, DOUX, Aligne::Gauche);
            }
            2 => {
                for (i, d) in vus.iter().enumerate() {
                    let y = 1012.0 + 102.0 * i as f32;
                    self.t(&format!("{}  {}", d.lettre, court(&nom(d), 12)), SERIF, 700, 30.0, 794.0, y, 250.0, CREME, Aligne::Gauche);
                    self.t(&libre(d), SANS, 400, 30.0, 1264.0, y, 220.0, couleur(d), Aligne::Droite);
                    self.jauge(794.0, 1226.0, y + 52.0, 22.0, d.pris());
                    self.voyant(1252.0, y + 63.0, d.activite);
                }
            }
            3 => {
                for (i, d) in vus.iter().enumerate() {
                    let y = 1020.0 + 66.0 * i as f32;
                    self.t(&d.lettre, SERIF, 700, 34.0, 790.0, y, 60.0, CREME, Aligne::Gauche);
                    self.jauge(850.0, 1040.0, y + 14.0, 18.0, d.pris());
                    self.voyant(1060.0, y + 23.0, d.activite);
                    self.t(&libre(d), SANS, 400, 28.0, 1266.0, y + 4.0, 190.0, couleur(d), Aligne::Droite);
                }
            }
            _ => {
                for (i, d) in vus.iter().enumerate() {
                    let y = 1016.0 + 39.0 * i as f32;
                    self.t(&d.lettre, SERIF, 700, 27.0, 790.0, y - 4.0, 50.0, CREME, Aligne::Gauche);
                    self.jauge(842.0, 1076.0, y + 9.0, 10.0, d.pris());
                    self.voyant(1095.0, y + 14.0, d.activite);
                    self.t(&libre(d), SANS, 400, 24.0, 1268.0, y - 1.0, 162.0, couleur(d), Aligne::Droite);
                }
            }
        }
        if autres > 0 {
            let reste: u64 = d.iter().filter(|d| !vus.iter().any(|v| v.lettre == d.lettre)).map(|d| d.libre).sum();
            let s = format!("+ {autres} {} · {} {}", tr("more disks", "autres disques"), volume(reste), tr("free", "libres"));
            self.t(&s, SANS, 400, 24.0, 790.0, 1172.0, 480.0, DOUX, Aligne::Gauche);
        }
    }

    /// La vitre du bas : disques à gauche, réseau et mémoires à droite.
    unsafe fn vitre(&self, m: &Mesure, h: &[Point], programmes: bool) {
        // Fond des textes : le décor passe derrière et brouillait les lettres.
        self.rectangle(776.0, 1007.0, 1800.0, 1216.0, 0x0b1322, 0.78);
        crate::controle::cadre(&self.rt, [748.0, 995.0, 1828.0, 1229.0]);
        crate::controle::cadre(&self.rt, [776.0, 1007.0, 1800.0, 1216.0]);
        self.disques(&m.disques);
        self.ligne((1293.0, 1022.0), (1293.0, 1203.0), LAITON, 0.6, 1.5);

        let maintenant = Instant::now();
        if let Some(reseau) = m.reseau {
            for (k, nom, v, c) in [(0usize, tr("↓ Down", "↓ Reçu"), reseau.0, 0x6fc3ffu32), (1, tr("↑ Up", "↑ Envoyé"), reseau.1, 0xffc861)] {
                let y = 1012.0 + 48.0 * k as f32;
                self.t(nom, SERIF, 600, 25.0, 1318.0, y + 6.0, 140.0, CREME, Aligne::Gauche);
                self.t(&debit(v), SANS, 700, 27.0, 1590.0, y + 4.0, 170.0, CREME, Aligne::Droite);
                let mut avant: Option<(f32, f32, Instant)> = None;
                for p in h {
                    let age = maintenant.duration_since(p.quand).as_secs_f32();
                    let x = 1786.0 - 178.0 * (age / MEMOIRE_S).min(1.0);
                    let yy = y + 40.0 - 36.0 * echelle(if k == 0 { p.reseau.0 } else { p.reseau.1 });
                    if let Some((ax, ay, q)) = avant {
                        if p.quand.duration_since(q).as_secs_f32() < 12.0 {
                            self.ligne((ax, ay), (x, yy), c, 0.95, 2.0);
                        }
                    }
                    avant = Some((x, yy, p.quand));
                }
            }
        }
        // Sans réseau, les lignes restantes prennent la place.
        let (y, pas, taille) = if m.reseau.is_some() { (1104.0, 33.0, 24.0) } else { (1030.0, 60.0, 32.0) };
        let ram = format!("{} {} / {} {}", tr("Memory", "Mémoire"), nombre(go(m.ram.0), 1), nombre(go(m.ram.1), 0), tr("GB", "Go"));
        let ram = m.temp_cpu.as_ref().map_or(ram.clone(), |t| format!("{ram} · CPU {t}"));
        self.t(&ram, SANS, 400, commun::ajuste(&ram, SANS, 400, taille, 466.0), 1318.0, y, 466.0, CREME, Aligne::Gauche);
        // Mémoire vidéo, sinon batterie, sinon durée depuis le démarrage.
        let ligne = match (m.gpu.and_then(|g| g.vram.map(|v| (v, g.watts))), m.batterie) {
            (Some((v, watts)), _) => {
                let w = watts.map(|w| format!(" · {} {w:.0} W", tr("graphics card", "carte graphique"))).unwrap_or_default();
                format!("{} {} / {} {}{w}", tr("Video", "Vidéo"), nombre(go(v.0), 1), nombre(go(v.1), 0), tr("GB", "Go"))
            }
            (None, Some((charge, secteur))) => {
                let etat = if secteur { tr("plugged in", "sur secteur") } else { tr("on battery", "sur batterie") };
                format!("{} {} · {etat}", tr("Battery", "Batterie"), pc(charge as f32))
            }
            (None, None) => format!("{} {}", tr("Up for", "Allumé depuis"), duree(m.allume)),
        };
        self.t(&ligne, SANS, 400, commun::ajuste(&ligne, SANS, 400, taille, 466.0), 1318.0, y + pas, 466.0, CREME, Aligne::Gauche);
        if programmes && !masque() {
            // Autant de programmes qu'il en tient sur la ligne.
            let mut s = String::new();
            for (n, c, _) in m.programmes.iter().take(3) {
                let un = format!("{} {}", court(n, 14), pc(*c));
                let plus = if s.is_empty() { un } else { format!("{s} · {un}") };
                if commun::mesure(&plus, SANS, 400, 24.0, 100_000.0, false).0 > 466.0 {
                    break;
                }
                s = plus;
            }
            self.t(&s, SANS, 400, 24.0, 1318.0, y + 2.0 * pas, 466.0, DOUX, Aligne::Gauche);
        }
    }

    /// La montre de gousset du décor donne l'heure.
    unsafe fn montre(&self) {
        // Ce décor n'a pas de montre : un carnet est à sa place.
        if commun::theme() == "topographie" {
            return;
        }
        let h = crate::heure_locale();
        let (x, y) = (2352.0f32, 254.0f32);
        let bout = |tour: f32, d: f32| {
            let a = (tour * 360.0 - 90.0).to_radians();
            (x + d * a.cos(), y + d * a.sin())
        };
        let s = h.second as f32 + h.milliseconds as f32 / 1000.0;
        let min = h.minute as f32 + s / 60.0;
        self.ligne((x, y), bout((h.hour % 12) as f32 / 12.0 + min / 720.0, 32.0), ENCRE, 1.0, 5.0);
        self.ligne((x, y), bout(min / 60.0, 50.0), ENCRE, 1.0, 3.0);
        self.ligne(bout(s / 60.0 + 0.5, 12.0), bout(s / 60.0, 55.0), ROUGE, 1.0, 1.6);
        self.disque(x, y, 5.0, 0x6d5130, 1.0);
    }

    /// Les lanternes du décor vacillent doucement.
    unsafe fn lanternes(&self, t: f32) {
        // Les autres décors n'ont pas de lanterne à ces endroits.
        if commun::theme() != "steampunk" {
            return;
        }
        for (i, (x, y)) in [(347.0f32, 728.0f32), (2120.0, 904.0)].into_iter().enumerate() {
            let p = t * 6.3 + i as f32 * 2.1;
            let v = 0.6 + 0.25 * p.sin() + 0.15 * (p * 2.7).sin();
            for (r, a) in [(78.0f32, 0.022f32), (48.0, 0.035), (24.0, 0.07)] {
                self.disque(x, y, r, 0xffb648, a * v);
            }
        }
    }

    /// Les trois cadrans, de gauche à droite.
    const CADRANS: [(f32, f32); 3] = [(888.0, 378.0), (1287.0, 376.0), (1686.0, 378.0)];

    unsafe fn planche(&mut self, m: &Mesure, programmes: bool) {
        let choix = choisir(m);
        for (i, (j, (x, y))) in choix.into_iter().zip(Self::CADRANS).enumerate() {
            let cadran = cadran_de(j, m);
            self.cibles[i] = cadran.aiguille.clamp(0.0, 1.0);
            self.cadran(x, y, &cadran);
        }
        let h: Vec<Point> = HISTOIRE.lock().map(|h| h.iter().copied().collect()).unwrap_or_default();
        self.enregistreur(m, &h, choix);
        self.vitre(m, &h, programmes);
    }

    /// Les trois aiguilles, redessinées à chaque image par-dessus la planche gardée.
    unsafe fn aiguilles(&mut self) {
        self.animer(self.cibles);
        let t = self.depart.elapsed().as_secs_f32();
        for (i, (x, y)) in Self::CADRANS.into_iter().enumerate() {
            // Un moteur en charge tremble un peu.
            let v = self.aiguilles[i].0;
            self.aiguille(x, y, Some(v + 0.004 * (0.3 + v) * (t * 17.0 + i as f32 * 2.0).sin()));
        }
    }

    /// Décor, cadrans, courbes et textes : ils ne changent qu'avec les mesures, on les garde en image.
    unsafe fn composer(&mut self, m: Option<&Mesure>, programmes: bool, pose: &Matrix3x2) -> Option<ID2D1Bitmap> {
        let cle = (self.vue, programmes, self.sombre, anglais(), masque());
        if let Some((c, k)) = &self.cache {
            if *k == cle {
                return c.GetBitmap().ok();
            }
        }
        let c = match self.cache.take() {
            Some((c, _)) => c,
            None => {
                let c = self.rt.CreateCompatibleRenderTarget(None, None, None, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE).ok()?;
                c.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                c
            }
        };
        let ecran = std::mem::replace(&mut self.rt, (*c).clone());
        self.rt.BeginDraw();
        self.rt.SetTransform(&Matrix3x2::identity());
        self.rt.Clear(Some(&col(0x0b1020, 1.0)));
        if let Some(f) = &self.fond {
            commun::decor_cadre(&self.rt, f);
        }
        self.rt.SetTransform(pose);
        match m {
            Some(m) => self.planche(m, programmes),
            None => self.t(tr("Warming up the boilers…", "Mise en chauffe des chaudières…"), SERIF, 600, 40.0, 1287.0, 1090.0, 900.0, CREME, Aligne::Centre),
        }
        let fini = self.rt.EndDraw(None, None);
        self.rt = ecran;
        fini.ok()?;
        let image = c.GetBitmap().ok();
        self.cache = Some((c, cle));
        image
    }

    /// Une image. Retourne vrai si la surface est à recréer.
    pub unsafe fn dessiner(&mut self, programmes: bool, luminosite: f32) -> bool {
        self.vue = GENERATION.load(Ordering::SeqCst);
        let m = MESURE.lock().ok().and_then(|m| m.clone());
        let s = self.rt.GetSize();
        // Même cadrage que l'image.
        let (k, dx, dy) = commun::cadrage(s.width, s.height);
        let pose = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: dx, M32: dy };
        let image = self.composer(m.as_deref(), programmes, &pose);
        self.rt.BeginDraw();
        self.rt.SetTransform(&Matrix3x2::identity());
        match &image {
            Some(i) => self.rt.DrawBitmap(i, None, 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None),
            None => self.rt.Clear(Some(&col(0x0b1020, 1.0))),
        }
        self.rt.SetTransform(&pose);
        self.lanternes(self.depart.elapsed().as_secs_f32());
        self.montre();
        if m.is_some() {
            self.aiguilles();
        }
        self.rt.SetTransform(&Matrix3x2::identity());
        {
            let s = self.rt.GetSize();
            crate::effets::dessiner(&self.rt, &self.solide, s.width, s.height);
        }
        if luminosite < 0.999 {
            self.rt.FillRectangle(&rect(0.0, 0.0, s.width, s.height), self.couleur(0x000000, 1.0 - luminosite));
        }
        crate::fondu::poser(&self.rt);
        match self.rt.EndDraw(None, None) {
            Ok(()) => false,
            Err(e) => {
                crate::dbg(&format!("dessin : {e}"));
                e.code() == HRESULT(0x8899000Cu32 as i32)
            }
        }
    }
}

/// Les profils d'essai de `--apercu ... --cas <nom>`.
pub const CAS: [&str; 5] = ["complet", "portable", "bureau", "station", "minimal"];

fn cas(nom: &str) -> Mesure {
    const GO: u64 = 1 << 30;
    // Lettre, nom, libre et total en Go.
    let disques = |v: &[(&str, &str, u64, u64)]| -> Vec<Disque> {
        v.iter()
            .enumerate()
            .map(|(i, &(l, n, libre, total))| Disque { lettre: l.into(), nom: n.into(), activite: (12 + 17 * i % 60) as f32, libre: libre * GO, total: total * GO })
            .collect()
    };
    let mut m = Mesure {
        cpu: 27.0,
        coeurs: (0..16).map(|i| 12.0 + (i * 37 % 61) as f32).collect(),
        ram: (15 * GO, 32 * GO),
        gpu: Some(Gpu { charge: 41.0, vram: Some((4 * GO, 12 * GO)), temp: Some(56), watts: Some(96.0) }),
        disques: disques(&[("C:", "Windows", 410, 1000), ("D:", "Projets", 1200, 2000), ("E:", "Jeux", 90, 2000), ("F:", "Photos", 2900, 4000), ("G:", "Archives", 610, 1000)]),
        reseau: Some((2.4e6, 3.1e5)),
        programmes: [(tr("Browser", "Navigateur"), 9.0, 2), (tr("Editor", "Editeur"), 5.0, 1), (tr("Player", "Lecteur"), 2.0, 1), (tr("Explorer", "Explorateur"), 1.0, 1)]
            .iter()
            .map(|&(n, c, g)| (n.to_string(), c, g * GO))
            .collect(),
        temp_cpu: Some("52 °C".into()),
        batterie: None,
        allume: 3 * 86400 + 4 * 3600,
    };
    let integree = Gpu { charge: 18.0, vram: None, temp: None, watts: None };
    match nom {
        "portable" => {
            m.ram = (9 * GO, 16 * GO);
            m.gpu = Some(integree);
            m.disques = disques(&[("C:", "Windows", 212, 476)]);
            m.temp_cpu = None;
            m.batterie = Some((76, false));
        }
        "bureau" => {
            m.gpu = Some(Gpu { charge: 33.0, ..integree });
            m.disques = disques(&[("C:", "Système", 380, 931), ("D:", "Données et sauvegardes de la famille", 120, 1863)]);
            m.temp_cpu = None;
        }
        "station" => {
            m.coeurs = (0..64).map(|i| (i * 37 % 97) as f32).collect();
            m.ram = (188 * GO, 256 * GO);
            m.gpu = Some(Gpu { charge: 88.0, vram: Some((39 * GO, 48 * GO)), temp: Some(78), watts: Some(412.0) });
            let lettres = ["C:", "D:", "E:", "F:", "G:", "H:", "I:", "J:", "K:", "L:", "M:", "N:"];
            let v: Vec<(&str, &str, u64, u64)> =
                lettres.iter().enumerate().map(|(i, &l)| (l, "Volume", if i == 7 { 90 } else { 700 + 190 * i as u64 }, 4000)).collect();
            m.disques = disques(&v);
            m.programmes[0] = ("RenduDeTresLongNomDeProgramme".into(), 42.0, GO);
        }
        "minimal" => {
            m.ram = (3 * GO, 8 * GO);
            m.gpu = None;
            m.disques = disques(&[("C:", "", 61, 237)]);
            m.reseau = None;
            m.temp_cpu = None;
            m.allume = 5400;
        }
        _ => {}
    }
    m
}

/// Mesures d'exemple pour `--apercu` : un profil et cinq minutes de courbes.
pub fn donnees_fictives(nom: &str) {
    let m = cas(nom);
    let maintenant = Instant::now();
    if let Ok(mut h) = HISTOIRE.lock() {
        for i in (0..150u64).rev() {
            let t = i as f32 * 0.09;
            h.push_back(Point {
                quand: maintenant.checked_sub(Duration::from_secs(i * 2)).unwrap_or(maintenant),
                cpu: 24.0 + 14.0 * t.sin(),
                gpu: m.gpu.map(|_| 38.0 + 20.0 * (t * 0.7).cos()),
                temp: m.gpu.and_then(|g| g.temp).map(|_| 54.0 + 4.0 * (t * 0.4).sin()),
                ram: 46.0 + 3.0 * (t * 0.2).sin(),
                disque: 18.0 + 14.0 * (t * 1.7).sin(),
                reseau: (2.0e6 + 1.5e6 * f64::from((t * 1.3).sin()), 2.0e5),
            });
        }
    }
    if let Ok(mut g) = MESURE.lock() {
        *g = Some(Arc::new(m));
    }
    GENERATION.fetch_add(1, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaque_profil_remplit_trois_cadrans_differents() {
        use Jauge::*;
        let attendu = [
            ("complet", [Processeur, Carte, TempCarte]),
            ("portable", [Processeur, Carte, Memoire]),
            ("bureau", [Processeur, Carte, Memoire]),
            ("station", [Processeur, Carte, TempCarte]),
            ("minimal", [Processeur, Memoire, Disque]),
        ];
        assert_eq!(attendu.map(|a| a.0), CAS);
        for (nom, choix) in attendu {
            assert_eq!(choisir(&cas(nom)), choix, "{nom}");
        }
        assert_eq!(courbes(choisir(&cas("complet"))), [Processeur, Carte, Memoire, TempCarte]);
        assert_eq!(courbes(choisir(&cas("minimal"))), [Processeur, Memoire, Disque]);
        let mut rien = cas("minimal");
        rien.disques.clear();
        assert_eq!(choisir(&rien)[2], Reseau);
    }

    #[test]
    fn au_dela_de_cinq_disques_le_systeme_et_les_plus_remplis() {
        let m = cas("station");
        let (vus, autres) = montres(&m.disques, "C:");
        assert_eq!((vus.len(), autres), (4, 8));
        assert_eq!(vus[0].lettre, "C:");
        assert_eq!(vus[1].lettre, "J:"); // presque plein
        assert_eq!(montres(&cas("complet").disques, "C:").1, 0);
    }

    #[test]
    fn une_absence_courte_ne_change_rien() {
        let t = Instant::now();
        let mut garde = None;
        assert_eq!(tenir(Some(1), &mut garde, t), Some(1));
        assert_eq!(tenir(None, &mut garde, t + Duration::from_secs(9)), Some(1));
        assert_eq!(tenir(None, &mut garde, t + Duration::from_secs(11)), None);
    }

    #[test]
    fn la_carte_la_plus_active_sans_alterner() {
        let c = charges(
            [("pid_1_luid_0x0_0xA_phys_0_eng_0_engtype_3D", 30.0), ("pid_2_luid_0x0_0xA_phys_0_eng_0_engtype_3D", 25.0), ("pid_1_luid_0x0_0xB_phys_0_eng_1_engtype_Copy", 5.0)]
                .into_iter(),
        );
        assert_eq!(c.len(), 2);
        let (a, b) = ("luid_0x0_0xA_phys_0".to_string(), "luid_0x0_0xB_phys_0".to_string());
        assert_eq!(c[&a], 55.0);
        let (t, mut s) = (Instant::now(), Suivie::default());
        assert_eq!(s.suivre(&c, t), Some(55.0));
        let inverse = HashMap::from([(a, 2.0), (b, 90.0)]);
        assert_eq!(s.suivre(&inverse, t + Duration::from_secs(1)), Some(2.0));
        assert_eq!(s.suivre(&inverse, t + Duration::from_secs(12)), Some(90.0));
    }

    /// Lit les compteurs de Windows pour de vrai : `cargo test compteurs_gpu_reels -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn compteurs_gpu_reels() {
        unsafe {
            let (mut q, mut c) = (PDH_HQUERY::default(), PDH_HCOUNTER::default());
            assert_eq!(PdhOpenQueryW(PCWSTR::null(), 0, &mut q), 0);
            assert_eq!(PdhAddEnglishCounterW(q, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut c), 0);
            PdhCollectQueryData(q);
            std::thread::sleep(Duration::from_secs(1));
            PdhCollectQueryData(q);
            let debut = Instant::now();
            let v = valeurs(c);
            let cartes = charges(v.iter().map(|(n, v)| (n.as_str(), *v)));
            println!("{} compteurs, {:?} : {cartes:?}", v.len(), debut.elapsed());
            assert!(!cartes.is_empty());
        }
    }
}
