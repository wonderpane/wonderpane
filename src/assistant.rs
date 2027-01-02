// Assistant « mon animal » : à partir d'une photo, préparer les 8 planches de poses et les prompts à donner à
// l'IA d'images de son choix, puis découper ses 8 résultats en un atlas. Aucune clé, aucun réseau : c'est
// la personne qui envoie et rapporte les images. L'atlas va dans %APPDATA%\Wonderpane\chat, à part des costumes livrés.
// Il est fait pour un thème (avec son costume) ou pour tous (`base.atlas`, sans costume) : voir chat::source.
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use windows::core::{Error, Result, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{E_FAIL, GENERIC_READ, GENERIC_WRITE, HWND};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OPENFILENAMEW};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::langue::tr;
use crate::commun::{self, THEMES};

/// Une planche : 4 colonnes sur 2 rangées.
const CASE_L: usize = 600;
const CASE_H: usize = 570;
const AGRANDI: f32 = 3.0;

/// Costume de chaque thème (mêmes descriptions que les costumes livrés).
const COSTUMES: [&str; 6] = [
    "CELESTIAL ASTRONOMER costume: a deep midnight-blue hooded cape embroidered with tiny golden stars, a golden armillary-ring collar with a crescent moon pendant, a small gold star diadem, gold bands on the paws",
    "NEURAL EXPLORER costume: a sleek dark teal bodysuit with thin glowing cyan synapse filaments, a small silver headband with three light nodes, a round translucent cyan monocle, a collar with a glowing turquoise core, dark teal paw bands",
    "NIGHT GARDEN SPRITE costume: a short cape of layered deep-green leaves with dew drops, a crown of tiny warm-white and golden glowing flowers, a collar holding a small amber firefly lantern, small translucent pale-green dragonfly wings, thin vine bands on the paws",
    "CARTOGRAPHER EXPLORER costume: an olive-khaki explorer vest embroidered with thin ivory contour lines, a brass compass on a leather collar, a little leather satchel with a rolled map, a small khaki explorer cap, leather paw bands",
    "INK WANDERER costume: a short indigo-black haori jacket with ivory brush-stroke waves and bamboo leaves, a vermilion red obi cord with a small red seal pendant, a small flat straw hat, black cloth paw bands",
    "STEAMPUNK ENGINEER costume: brown leather harness and waistcoat with brass buckles and small gears, brass goggles on the forehead, a brass pocket-watch collar, a small leather backpack with copper pipes, leather paw bands",
];

const AMBIANCES: [&str; 6] = [
    "CELESTIAL ASTROLABE: thin engraved golden armillary rings, star charts, constellations and moon phases on a deep midnight indigo sky",
    "CORTEX AND SYNAPSES: fine bioluminescent neurons, axons and synaptic sparks in deep teal and cyan on a dark background",
    "NIGHT GARDEN: soft bokeh, dew drops, delicate leaves and fireflies on a deep green-black night",
    "NOCTURNAL TOPOGRAPHY: fine contour lines, survey marks and antique maps in muted teal and ivory on a dark slate background",
    "INK AND GOLD LEAF: sumi-e brush strokes and thin gold leaf on warm black paper",
    "STEAMPUNK: dark brass gears, copper pipes and warm lanterns on a deep navy blue background",
];

/// Décors des pages : (fichier, disposition à respecter). Avec image de référence, on demande un rhabillage.
const DECORS: [(&str, bool, &str); 7] = [
    ("suivi", true, "keep at exactly the same position, size and shape the two tall cabinets, the four vertical glass tubes, the three dark panels on the right and the graduated ruler at the bottom"),
    ("actions", true, "keep every panel, dial and window at exactly the same position, size and shape, and keep them empty"),
    ("perfs", true, "keep the three round dials blank with their tick marks, the chart window blank and light, the dark panel empty, all at the same place"),
    ("cerveau", true, "a calm, dark center (a graph of dots and lines is drawn on top), detail only toward the edges"),
    ("ciel", false, "one very large perfectly circular empty sky window left of center, framed by a thin ring; on the right three empty dark panels stacked"),
    ("musique", false, "a large record player seen exactly from above left of center with a perfectly round empty platter; on the right one wide dark empty panel"),
    ("atelier", false, "a workbench seen from the front with eight empty alcoves (2 rows of 4) with blank name plates; on the right two empty dark panels stacked"),
];

static MESSAGE: Mutex<String> = Mutex::new(String::new());
static OCCUPE: AtomicBool = AtomicBool::new(false);

/// L'animal de base : sans costume, valable dans tous les thèmes.
pub const BASE: &str = "base";
const PHOTOS: [&str; 3] = ["jpg", "jpeg", "png"];
/// Dans « assistant » : « Sans photo » a été choisi.
const SANS_PHOTO: &str = "sans-photo";
/// Dans le dossier d'un choix : sa date est celle du dernier changement de photo.
const PHOTO_CHANGEE: &str = "photo-changee";

pub fn message() -> String {
    MESSAGE.lock().map(|m| m.clone()).unwrap_or_default()
}

fn dire(s: impl Into<String>) {
    if let Ok(mut m) = MESSAGE.lock() {
        *m = s.into();
    }
}

/// Le choix de l'étape 1 : un thème livré (avec son costume), ou None pour tous les thèmes (sans costume).
fn cle(choix: Option<usize>) -> &'static str {
    choix.map_or(BASE, |t| THEMES[t].0)
}

fn dossier(choix: Option<usize>) -> Option<PathBuf> {
    Some(crate::config::dossier()?.join("assistant").join(cle(choix)))
}

/// L'atlas personnel d'un thème, ou de base (préféré au chat livré quand il existe).
pub fn atlas_perso(cle: &str) -> Option<PathBuf> {
    Some(crate::config::dossier()?.join("chat").join(format!("{cle}.atlas")))
}

pub fn animal_installe(cle: &str) -> Option<PathBuf> {
    atlas_perso(cle).filter(|p| p.is_file())
}

fn photo_dans(d: &Path) -> Option<PathBuf> {
    PHOTOS.iter().map(|x| d.join(format!("animal.{x}"))).find(|p| p.is_file())
}

/// La photo à joindre : la dernière choisie ; à défaut, celle d'un dossier préparé par une version d'avant, en
/// commençant par le dossier du choix en cours. None aussi après « Sans photo ».
pub fn photo(choix: Option<usize>) -> Option<PathBuf> {
    photo_de(&crate::config::dossier()?.join("assistant"), cle(choix))
}

fn photo_de(assistant: &Path, cle: &str) -> Option<PathBuf> {
    if assistant.join(SANS_PHOTO).is_file() {
        return None;
    }
    photo_dans(assistant).or_else(|| photo_dans(&assistant.join(cle))).or_else(|| THEMES.iter().find_map(|t| photo_dans(&assistant.join(t.0))))
}

/// La photo choisie depuis la 0.8 (`assistant\animal.*`) : elle seule fait refaire un animal, pas celle qu'une
/// version d'avant a laissée dans un dossier.
fn photo_choisie() -> Option<PathBuf> {
    let d = crate::config::dossier()?.join("assistant");
    photo_dans(&d).filter(|_| !d.join(SANS_PHOTO).is_file())
}

/// Les photos restent sur le disque, mais les textes ne les demandent plus.
pub fn oublier_photo() {
    let Some(d) = crate::config::dossier().map(|d| d.join("assistant")) else { return };
    match std::fs::create_dir_all(&d).and_then(|_| std::fs::write(d.join(SANS_PHOTO), "")) {
        Ok(()) => dire(tr("No photo from now on: “Prepare the folder” again for texts without it.", "Plus de photo : refaites « Préparer le dossier » pour des textes sans elle.")),
        Err(e) => dire(format!("{} {e}", tr("Failed:", "Échec :"))),
    }
}

/// Renomme en « .ancien » (puis « .ancien2 »…) : rien n'est effacé, pas même une ancienne mise de côté.
pub(crate) fn mettre_de_cote(p: &Path) -> bool {
    let libre = (1..100)
        .map(|i| {
            let mut n = p.as_os_str().to_owned();
            n.push(if i == 1 { ".ancien".to_string() } else { format!(".ancien{i}") });
            PathBuf::from(n)
        })
        .find(|n| !n.exists());
    libre.is_some_and(|n| std::fs::rename(p, n).is_ok())
}

/// Copie la photo dans `d` sous le nom `animal.<ext>`. Une autre photo gardée là, même sous ce nom, est d'abord
/// mise de côté.
fn garder_photo(source: &Path, d: &Path) -> std::io::Result<()> {
    let ext = source.extension().and_then(|x| x.to_str()).map(str::to_lowercase).filter(|x| PHOTOS.contains(&x.as_str()));
    let cible = d.join(format!("animal.{}", ext.as_deref().unwrap_or("jpg")));
    let contenu = std::fs::read(source)?;
    for x in PHOTOS {
        let autre = d.join(format!("animal.{x}"));
        // La même photo déjà à sa place reste telle quelle.
        let la_meme = autre == cible && std::fs::read(&autre).is_ok_and(|a| a == contenu);
        if autre.is_file() && !la_meme && !mettre_de_cote(&autre) {
            return Err(std::io::Error::other(tr("the previous photo could not be set aside", "l'ancienne photo n'a pas pu être mise de côté")));
        }
    }
    if !cible.is_file() {
        std::fs::copy(source, &cible)?;
    }
    Ok(())
}

// ---------------------------------------------------------------- où en est-on

/// Où en est l'animal d'un choix, d'après les fichiers.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Avancement {
    pub preparee: bool,
    /// Images dans « resultats ».
    pub images: usize,
    pub atlas: bool,
    pub installe: bool,
    /// La photo choisie n'est pas celle du dossier préparé : l'étape 2 est à refaire.
    pub photo_neuve: bool,
    /// La dernière étape faite : 0 (aucune), 2 (dossier), 3 (images reçues), 4 (découpe) ou 5 (installé).
    pub faites: u8,
}

pub fn avancement(choix: Option<usize>) -> Avancement {
    let Some(d) = dossier(choix) else { return Avancement::default() };
    examiner(&d, animal_installe(cle(choix)).as_deref(), photo_choisie().as_deref())
}

/// Une découpe ou une installation plus vieille que les images reçues est à refaire.
fn faites(preparee: bool, images: usize, recues: Option<SystemTime>, atlas: Option<SystemTime>, installe: Option<SystemTime>) -> u8 {
    let a_jour = |t: SystemTime| recues.is_none_or(|r| t >= r);
    if installe.is_some_and(|i| a_jour(i) && atlas.is_none_or(|a| i >= a)) {
        5
    } else if atlas.is_some_and(a_jour) {
        4
    } else if !preparee {
        0
    } else if images == 8 {
        3
    } else {
        2
    }
}

fn preparee(d: &Path) -> bool {
    d.join("prompts.txt").is_file() && d.join("planches").join("pose_8.png").is_file()
}

fn photo_changee(d: &Path, photo: Option<&Path>) -> bool {
    let taille = |p: &Path| std::fs::metadata(p).map(|m| m.len()).ok();
    preparee(d) && photo.is_some_and(|p| photo_dans(d).and_then(|c| taille(&c)) != taille(p))
}

/// Nouvelle photo : les images reçues et la découpe de l'ancien animal sont mises de côté (« Découper » le referait),
/// et ce qui est installé ne compte plus comme fait.
fn ecarter_ancien_animal(d: &Path) -> bool {
    let (resultats, pret) = (d.join("resultats"), d.join("atlas.pret"));
    (images(&resultats).unwrap_or_default().is_empty() || mettre_de_cote(&resultats))
        && (!pret.is_file() || mettre_de_cote(&pret))
        // Un contenu, pour que la date change à chaque fois.
        && std::fs::write(d.join(PHOTO_CHANGEE), "x").is_ok()
}

fn examiner(d: &Path, installe: Option<&Path>, photo: Option<&Path>) -> Avancement {
    let date = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let images = images(&d.join("resultats")).unwrap_or_default();
    // Une découpe plus vieille que les images, ou que la photo, est à refaire.
    let recues = images.iter().filter_map(|p| date(p)).chain(date(&d.join(PHOTO_CHANGEE))).max();
    let atlas = date(&d.join("atlas.pret"));
    let installe = installe.and_then(date);
    let preparee = preparee(d);
    let photo_neuve = photo_changee(d, photo);
    let faites = if photo_neuve { 0 } else { faites(preparee, images.len(), recues, atlas, installe) };
    Avancement { preparee, images: images.len(), atlas: atlas.is_some(), installe: installe.is_some(), photo_neuve, faites }
}

fn ouvrir(p: &Path) {
    let p = HSTRING::from(p.as_os_str());
    unsafe {
        ShellExecuteW(None, windows::core::w!("open"), &p, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

pub fn choisir_photo(parent: HWND) {
    let filtre: Vec<u16> = "Images (jpg, png)\0*.jpg;*.jpeg;*.png\0\0".encode_utf16().collect();
    let mut chemin = [0u16; 520];
    let mut o = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: parent,
        lpstrFilter: PCWSTR(filtre.as_ptr()),
        lpstrFile: PWSTR(chemin.as_mut_ptr()),
        nMaxFile: chemin.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if unsafe { GetOpenFileNameW(&mut o) }.as_bool() {
        let n = chemin.iter().position(|&c| c == 0).unwrap_or(0);
        let choisie = PathBuf::from(String::from_utf16_lossy(&chemin[..n]));
        let gardee = crate::config::dossier().map(|d| d.join("assistant")).map(|d| std::fs::create_dir_all(&d).and_then(|_| garder_photo(&choisie, &d)));
        match gardee {
            Some(Ok(())) => {
                if let Some(d) = crate::config::dossier() {
                    let _ = std::fs::remove_file(d.join("assistant").join(SANS_PHOTO));
                }
            }
            Some(Err(e)) => dire(format!("{} {e}", tr("Failed:", "Échec :"))),
            None => {}
        }
    }
}

// ---------------------------------------------------------------- images

pub(crate) struct Image {
    pub(crate) l: usize,
    pub(crate) h: usize,
    pub(crate) px: Vec<u8>, // BGRA
}

pub(crate) fn decoder(p: &Path) -> Result<Image> {
    let f = commun::wic().ok_or_else(|| Error::from_hresult(E_FAIL))?;
    unsafe {
        let d = f.CreateDecoderFromFilename(&HSTRING::from(p.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        let conv = f.CreateFormatConverter()?;
        conv.Initialize(&d.GetFrame(0)?, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let (mut l, mut h) = (0, 0);
        conv.GetSize(&mut l, &mut h)?;
        if l == 0 || h == 0 || u64::from(l) * u64::from(h) > 40_000_000 {
            return Err(Error::new(E_FAIL, tr("empty or oversized image", "image vide ou trop grande")));
        }
        let mut px = vec![0; l as usize * h as usize * 4];
        conv.CopyPixels(std::ptr::null(), l * 4, &mut px)?;
        Ok(Image { l: l as usize, h: h as usize, px })
    }
}

/// PNG opaque à partir de pixels BGR.
pub fn png(p: &Path, l: usize, h: usize, bgr: &[u8]) -> Result<()> {
    let f = commun::wic().ok_or_else(|| Error::from_hresult(E_FAIL))?;
    unsafe {
        let flux = f.CreateStream()?;
        flux.InitializeFromFilename(&HSTRING::from(p.as_os_str()), GENERIC_WRITE.0)?;
        let enc = f.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        enc.Initialize(&flux, WICBitmapEncoderNoCache)?;
        let mut trame = None;
        let mut options = None;
        enc.CreateNewFrame(&mut trame, &mut options)?;
        let trame = trame.ok_or_else(|| Error::from_hresult(E_FAIL))?;
        trame.Initialize(None)?;
        trame.SetSize(l as u32, h as u32)?;
        let mut format = GUID_WICPixelFormat24bppBGR;
        trame.SetPixelFormat(&mut format)?;
        trame.WritePixels(h as u32, (l * 3) as u32, bgr)?;
        trame.Commit()?;
        enc.Commit()
    }
}

// ---------------------------------------------------------------- atlas (format CATA)

#[derive(Default, Clone)]
struct Pose {
    l: usize,
    h: usize,
    ax: f32, // position des pattes dans l'image
    ay: f32,
    px: Vec<u8>, // BGRA prémultiplié
}

fn lire_atlas(b: &[u8]) -> Option<Vec<Pose>> {
    if b.get(..4)? != b"CATA" {
        return None;
    }
    (0..64)
        .map(|k| {
            let e = b.get(8 + k * 16..24 + k * 16)?;
            let mot = |i: usize| u32::from_le_bytes([e[i], e[i + 1], e[i + 2], e[i + 3]]);
            let demi = |i: usize| u16::from_le_bytes([e[i], e[i + 1]]) as usize;
            let (o, l, h) = (mot(0) as usize, demi(4), demi(6));
            Some(Pose { l, h, ax: f32::from_bits(mot(8)), ay: f32::from_bits(mot(12)), px: b.get(o..o + l * h * 4)?.to_vec() })
        })
        .collect()
}

fn ecrire_atlas(poses: &[Pose]) -> Vec<u8> {
    let mut tete = Vec::new();
    let mut corps = Vec::new();
    let debut = 8 + poses.len() * 16;
    for p in poses {
        tete.extend_from_slice(&((debut + corps.len()) as u32).to_le_bytes());
        tete.extend_from_slice(&(p.l as u16).to_le_bytes());
        tete.extend_from_slice(&(p.h as u16).to_le_bytes());
        tete.extend_from_slice(&p.ax.to_le_bytes());
        tete.extend_from_slice(&p.ay.to_le_bytes());
        corps.extend_from_slice(&p.px);
    }
    [b"CATA".as_slice(), &(poses.len() as u32).to_le_bytes(), &tete, &corps].concat()
}

/// Boîte des pixels bien opaques, relative aux pattes.
fn boite(p: &Pose) -> (f32, f32, f32, f32) {
    let (mut x0, mut y0, mut x1, mut y1) = (p.l, p.h, 0, 0);
    for y in 0..p.h {
        for x in 0..p.l {
            if p.px[(y * p.l + x) * 4 + 3] > 128 {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
        }
    }
    (x0 as f32 - p.ax, y0 as f32 - p.ay, x1 as f32 - p.ax, y1 as f32 - p.ay)
}

/// Une planche de 8 poses, agrandie, sur fond magenta.
fn planche(poses: &[Pose]) -> Vec<u8> {
    let (l, h) = (CASE_L * 4, CASE_H * 2);
    let mut img = [255u8, 0, 255].repeat(l * h);
    for (c, p) in poses.iter().enumerate().take(8) {
        let b = boite(p);
        // Centré dans sa case, les pattes près du bas.
        let gauche = (c % 4 * CASE_L) as f32 + CASE_L as f32 * 0.5 - (b.0 + b.2) * 0.5 * AGRANDI;
        let bas = (c / 4 * CASE_H) as f32 + CASE_H as f32 - 60.0 - b.3 * AGRANDI;
        let (x0, y0) = (gauche - p.ax * AGRANDI, bas - p.ay * AGRANDI);
        for j in 0..(p.h as f32 * AGRANDI) as usize {
            for i in 0..(p.l as f32 * AGRANDI) as usize {
                let (x, y) = (x0 as isize + i as isize, y0 as isize + j as isize);
                if x < 0 || y < 0 || x as usize >= l || y as usize >= h {
                    continue;
                }
                let source = (((j as f32 / AGRANDI) as usize).min(p.h - 1) * p.l + ((i as f32 / AGRANDI) as usize).min(p.l - 1)) * 4;
                let px = &p.px[source..source + 4];
                let d = (y as usize * l + x as usize) * 3;
                let a = u32::from(px[3]);
                for k in 0..3 {
                    img[d + k] = (u32::from(px[k]) + u32::from(img[d + k]) * (255 - a) / 255).min(255) as u8;
                }
            }
        }
    }
    img
}

// ---------------------------------------------------------------- découpe des résultats

/// Opacité d'un pixel : le magenta du fond devient transparent, avec un bord progressif.
fn opacite(b: u8, g: u8, r: u8) -> u8 {
    let m = i32::from(r.min(b)) - i32::from(g);
    match m {
        ..=60 => 255,
        170.. => 0,
        _ => (255 - (m - 60) * 255 / 110) as u8,
    }
}

/// Découpe une planche rendue par l'IA en 8 poses, à l'échelle et calées comme celles de l'atlas d'origine.
fn decouper(img: &Image, origine: &[Pose]) -> std::result::Result<Vec<Pose>, String> {
    const P: usize = 3; // composantes cherchées sur une grille réduite
    let (lw, lh) = (img.l, img.h);
    let alpha: Vec<u8> = img.px.chunks_exact(4).map(|c| opacite(c[0], c[1], c[2])).collect();
    let (w, h) = (lw / P, lh / P);
    if w < 40 || h < 20 {
        return Err(tr("image too small", "image trop petite").into());
    }
    let plein = |x: usize, y: usize| alpha[(y * P + 1) * lw + x * P + 1] > 128;
    let mut num = vec![0u32; w * h];
    let mut formes: Vec<Vec<(usize, usize)>> = Vec::new();
    for y in 0..h {
        for x in 0..w {
            if !plein(x, y) || num[y * w + x] != 0 {
                continue;
            }
            let n = formes.len() as u32 + 1;
            let mut pile = vec![(x, y)];
            num[y * w + x] = n;
            let mut points = Vec::new();
            while let Some((cx, cy)) = pile.pop() {
                points.push((cx, cy));
                for b in cy.saturating_sub(1)..(cy + 2).min(h) {
                    for a in cx.saturating_sub(1)..(cx + 2).min(w) {
                        if num[b * w + a] == 0 && plein(a, b) {
                            num[b * w + a] = n;
                            pile.push((a, b));
                        }
                    }
                }
            }
            formes.push(points);
        }
    }
    // Chaque forme va à la case où tombe son centre (les miettes sont ignorées).
    let mut cases: [Vec<u32>; 8] = Default::default();
    for (i, points) in formes.iter().enumerate() {
        if points.len() < 12 {
            continue;
        }
        let mx = points.iter().map(|p| p.0).sum::<usize>() / points.len();
        let my = points.iter().map(|p| p.1).sum::<usize>() / points.len();
        cases[(mx * 4 / w).min(3) + 4 * (my * 2 / h).min(1)].push(i as u32 + 1);
    }
    let mut boites = [(0usize, 0usize, 0usize, 0usize); 8];
    for (c, miennes) in cases.iter().enumerate() {
        let points = || miennes.iter().flat_map(|&n| formes[n as usize - 1].iter());
        let (Some(x0), Some(y0)) = (points().map(|p| p.0).min(), points().map(|p| p.1).min()) else {
            return Err(format!("pose {} {}", c + 1, tr("not found (plain magenta background? 4 columns by 2 rows?)", "introuvable (fond magenta uni ? 4 colonnes sur 2 rangées ?)")));
        };
        let x1 = points().map(|p| p.0).max().unwrap_or(x0);
        let y1 = points().map(|p| p.1).max().unwrap_or(y0);
        boites[c] = (x0 * P, y0 * P, (x1 + 1) * P, (y1 + 1) * P);
    }
    let ob: Vec<_> = origine.iter().map(boite).collect();
    let mut rapports: Vec<f32> = ob
        .iter()
        .zip(&boites)
        .flat_map(|(o, b)| [(o.2 - o.0) / (b.2 - b.0) as f32, (o.3 - o.1) / (b.3 - b.1) as f32])
        .collect();
    rapports.sort_by(f32::total_cmp);
    let s = (rapports[7] + rapports[8]) / 2.0;
    if !(0.02..=2.0).contains(&s) {
        return Err(tr("poses at an impossible scale", "poses à une échelle impossible").into());
    }

    let mut sorties = Vec::new();
    for c in 0..8 {
        let b = boites[c];
        // Une marge d'une maille autour de la boîte.
        let (x0, y0, x1, y1) = (b.0.saturating_sub(P), b.1.saturating_sub(P), (b.2 + P).min(lw), (b.3 + P).min(lh));
        let (sw, sh) = (x1 - x0, y1 - y0);
        let miennes = &cases[c];
        let mut src = vec![0f32; sw * sh * 4];
        for y in y0..y1 {
            for x in x0..x1 {
                let a = alpha[y * lw + x];
                if a == 0 {
                    continue;
                }
                // Écarter les bouts des poses voisines qui débordent dans la boîte.
                let (gx, gy) = ((x / P).min(w - 1), (y / P).min(h - 1));
                let (mut moi, mut autre) = (false, false);
                for q in gy.saturating_sub(1)..(gy + 2).min(h) {
                    for p in gx.saturating_sub(1)..(gx + 2).min(w) {
                        match num[q * w + p] {
                            0 => {}
                            n if miennes.contains(&n) => moi = true,
                            _ => autre = true,
                        }
                    }
                }
                if autre && !moi {
                    continue;
                }
                let px = &img.px[(y * lw + x) * 4..];
                let (mut bl, g, mut r) = (i32::from(px[0]), i32::from(px[1]), i32::from(px[2]));
                let m = r.min(bl) - g;
                if m > 12 {
                    r -= m - 12; // retire le reflet magenta des contours
                    bl -= m - 12;
                }
                let f = f32::from(a) / 255.0;
                let i = ((y - y0) * sw + x - x0) * 4;
                src[i..i + 4].copy_from_slice(&[bl as f32 * f, g as f32 * f, r as f32 * f, f32::from(a)]);
            }
        }
        // Pattes : milieu et bas de la boîte, reportés sur ceux de l'origine.
        let ax = (b.0 + b.2) as f32 * 0.5 - x0 as f32 - (ob[c].0 + ob[c].2) * 0.5 / s;
        let ay = (b.3 - y0) as f32 - ob[c].3 / s;
        let (dw, dh) = ((sw as f32 * s).ceil() as usize, (sh as f32 * s).ceil() as usize);
        let inv = 1.0 / s;
        let mut sortie = vec![0u8; dw * dh * 4];
        for j in 0..dh {
            let v0 = j as f32 * inv;
            let v1 = (v0 + inv).min(sh as f32);
            for i in 0..dw {
                let u0 = i as f32 * inv;
                let u1 = (u0 + inv).min(sw as f32);
                // Moyenne de la surface couverte.
                let mut acc = [0f32; 4];
                for yy in v0 as usize..(v1.ceil() as usize).min(sh) {
                    let wy = v1.min(yy as f32 + 1.0) - v0.max(yy as f32);
                    for xx in u0 as usize..(u1.ceil() as usize).min(sw) {
                        let poids = wy * (u1.min(xx as f32 + 1.0) - u0.max(xx as f32));
                        for k in 0..4 {
                            acc[k] += poids * src[(yy * sw + xx) * 4 + k];
                        }
                    }
                }
                let o = acc.map(|v| (v * s * s + 0.5).clamp(0.0, 255.0) as u8);
                sortie[(j * dw + i) * 4..][..4].copy_from_slice(&[o[0].min(o[3]), o[1].min(o[3]), o[2].min(o[3]), o[3]]);
            }
        }
        sorties.push(Pose { l: dw, h: dh, ax: ax * s, ay: ay * s, px: sortie });
    }
    Ok(sorties)
}

/// Tous les atlas : 8 planches de 8 poses, dans l'ordre.
fn assembler(fichiers: &[PathBuf], origine: &[Pose]) -> std::result::Result<Vec<Pose>, String> {
    let mut poses = Vec::new();
    for (i, f) in fichiers.iter().enumerate() {
        let img = decoder(f).map_err(|e| format!("{} {} : {e}", tr("unreadable sheet", "planche illisible"), i + 1))?;
        poses.extend(decouper(&img, &origine[i * 8..i * 8 + 8]).map_err(|e| format!("{} {} : {e}", tr("sheet", "planche"), i + 1))?);
    }
    Ok(poses)
}

fn images(d: &Path) -> std::io::Result<Vec<PathBuf>> {
    Ok(std::fs::read_dir(d)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|x| x.to_str()).is_some_and(|x| ["jpg", "jpeg", "png", "webp"].contains(&x.to_lowercase().as_str())))
        .collect())
}

/// Les 8 résultats : nommés 1 à 8, sinon pris dans l'ordre de leur enregistrement.
fn resultats(d: &Path) -> std::result::Result<Vec<PathBuf>, String> {
    let mut v = images(d).map_err(|e| e.to_string())?;
    if v.len() != 8 {
        return Err(format!("{} ({})", tr("8 pictures are needed in “resultats”; found", "il faut 8 images dans « resultats » ; trouvées"), v.len()));
    }
    let nomme: Vec<PathBuf> = (1..=8).filter_map(|i| v.iter().find(|p| p.file_stem().is_some_and(|s| s.to_string_lossy() == i.to_string())).cloned()).collect();
    if nomme.len() == 8 {
        return Ok(nomme);
    }
    v.sort_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
    Ok(v)
}

/// Les poses dessinées sur gris, 8 par rangée, pour juger à l'œil.
fn apercu(p: &Path, poses: &[Pose]) -> Result<()> {
    const CL: usize = 220;
    const CH: usize = 180;
    let (l, h) = (CL * 8, CH * 8);
    let mut img = vec![120u8; l * h * 3];
    for (k, q) in poses.iter().enumerate() {
        let x0 = (k % 8 * CL) as isize + 110 - q.ax as isize;
        let y0 = (k / 8 * CH) as isize + 170 - q.ay as isize;
        for y in 0..q.h {
            for x in 0..q.l {
                let (gx, gy) = (x0 + x as isize, y0 + y as isize);
                let px = &q.px[(y * q.l + x) * 4..][..4];
                if px[3] == 0 || gx < 0 || gy < 0 || gx as usize >= l || gy as usize >= h {
                    continue;
                }
                let d = (gy as usize * l + gx as usize) * 3;
                for j in 0..3 {
                    img[d + j] = (u32::from(px[j]) + 120 * (255 - u32::from(px[3])) / 255).min(255) as u8;
                }
            }
        }
    }
    png(p, l, h, &img)
}

fn atlas_origine() -> std::result::Result<Vec<Pose>, String> {
    let f = commun::racine().join("images").join("chat").join("chat.atlas");
    std::fs::read(f).ok().and_then(|b| lire_atlas(&b)).ok_or_else(|| tr("images\\chat\\chat.atlas not found", "images\\chat\\chat.atlas introuvable").into())
}

// ---------------------------------------------------------------- les étapes

fn prompts(choix: Option<usize>, photo: bool) -> String {
    let animal = if photo {
        "The second attached picture is a photo of my pet: the animal must be this one (same species, fur colours, markings and eyes). "
    } else if choix.is_some() {
        "Keep the same animal. "
    } else {
        tr(
            "The animal must be this one: [describe your pet: species, breed, fur colours, markings, eyes]. ",
            "The animal must be this one: [décrivez votre animal : espèce, race, couleurs du pelage, marques, yeux]. ",
        )
    };
    let (dessin, suite) = match choix {
        Some(t) => (format!("with a full {}, fully integrated into the body, not stickers", COSTUMES[t]), "same costume"),
        None => ("with my pet in place of the drawn animal, with no costume, no clothes and no accessories".into(), "still no costume"),
    };
    let prompt1 = format!("Create an image: the first attached picture is a sprite sheet (4 columns x 2 rows, 8 poses). {animal}Redraw the sprite sheet {dessin}. Keep the same 8 poses in the same places, same size, same facing direction, same soft painted sprite style. Flat solid magenta background (#FF00FF), no magenta or pink on the animal or costume, no shadows on the ground, no text, animals not touching each other.");
    let prompt2 = format!("Create an image: same animal, {suite}, applied to this next sprite sheet. Keep the 8 poses, positions, size and facing direction, flat magenta background, no text.");
    let crochets = if photo || choix.is_some() { "" } else { tr(" (first replace the text in [brackets])", " (remplacer d'abord le texte entre [crochets])") };
    let p = if photo { tr(" and the photo", " et la photo") } else { "" };
    let pour = match choix {
        Some(t) => format!("{} {}", tr("theme", "thème"), crate::langue::nom(THEMES[t].1)),
        None => tr("all themes, no costume", "tous les thèmes, sans costume").into(),
    };
    if crate::langue::anglais() {
        return format!(
            "MY PET, {pour}\r\n\
            =====================\r\n\
            1. Open an AI that edits pictures (one single chat for the 8 sheets).\r\n\
            2. Attach planches\\pose_1.png{p}, paste PROMPT 1{crochets}, send.\r\n\
            3. For sheets 2 to 8: attach the sheet, paste PROMPT 2, send.\r\n\
            4. Save the 8 results in “resultats”, named 1.png to 8.png (or in the order 1 to 8).\r\n\
            5. In the program, Companion settings, “My pet”: step 4 “Cut out”, check the preview, then step 5 “Install”.\r\n\r\n\
            PROMPT 1\r\n\
            {prompt1}\r\n\r\n\
            PROMPT 2\r\n\
            {prompt2}\r\n"
        );
    }
    format!(
        "MON ANIMAL, {pour}\r\n\
        =====================\r\n\
        1. Ouvrir une IA qui retouche des images (une seule discussion pour les 8 planches).\r\n\
        2. Joindre planches\\pose_1.png{p}, coller le PROMPT 1{crochets}, envoyer.\r\n\
        3. Pour les planches 2 à 8 : joindre la planche, coller le PROMPT 2, envoyer.\r\n\
        4. Enregistrer les 8 résultats dans « resultats », nommés 1.png à 8.png (ou dans l'ordre 1 à 8).\r\n\
        5. Dans le programme, réglages « Mon compagnon », « Mon animal » : étape 4 « Découper », regarder l'aperçu, puis étape 5 « Installer ».\r\n\r\n\
        PROMPT 1\r\n\
        {prompt1}\r\n\r\n\
        PROMPT 2\r\n\
        {prompt2}\r\n"
    )
}

fn prompts_decors(theme: usize) -> String {
    let ambiance = AMBIANCES[theme];
    let nom = crate::langue::nom(THEMES[theme].1);
    let ou = commun::racine().join("images").join("themes").join(THEMES[theme].0);
    let ou = ou.display();
    let mut s = if crate::langue::anglais() {
        format!("BACKGROUNDS of theme {nom}\r\n=====================\r\nPut them in {ou}\\<page>.jpeg (or .png), then restart the program.\r\nRename a picture already there first, to keep it.\r\n\r\n")
    } else {
        format!("DÉCORS du thème {nom}\r\n=====================\r\nÀ déposer dans {ou}\\<page>.jpeg (ou .png), puis redémarrer le programme.\r\nUne image déjà là est à renommer avant, pour la garder.\r\n\r\n")
    };
    for (page, reference, disposition) in decors() {
        let p = if reference {
            format!("({} reference\\{page}.jpeg)\r\nCreate an image: restyle this wallpaper into the theme {ambiance}. STRICT LAYOUT RULE: {disposition}. No text, no letters, no numbers. 16:9, fine detailed illustration.", tr("attach", "joindre"))
        } else {
            format!("Create an image: a 16:9 wallpaper in the theme {ambiance}. Empty layout for live data: {disposition}. No text, no letters, no numbers, fine detail.")
        };
        s.push_str(&format!("--- {page}.jpeg\r\n{p}\r\n\r\n"));
    }
    s
}

/// Suivi et Actions n'existent que dans la version `perso`.
fn decors() -> impl Iterator<Item = (&'static str, bool, &'static str)> {
    DECORS.into_iter().filter(|d| cfg!(feature = "perso") || !["suivi", "actions"].contains(&d.0))
}

/// Étape 2 : le dossier avec les planches, la photo et les prompts. `affiche` : le thème des décors sans choix.
pub fn preparer(choix: Option<usize>, affiche: usize) {
    let mut ecarte = false;
    let mut faire = || -> std::result::Result<PathBuf, String> {
        let d = dossier(choix).ok_or(tr("no settings folder", "pas de dossier de réglages"))?;
        let e = |x: std::io::Error| x.to_string();
        if photo_changee(&d, photo_choisie().as_deref()) {
            if !ecarter_ancien_animal(&d) {
                return Err(tr("close the “resultats” folder, then try again", "fermez le dossier « resultats », puis réessayez").into());
            }
            ecarte = true;
        }
        for s in ["planches", "resultats", "reference"] {
            std::fs::create_dir_all(d.join(s)).map_err(e)?;
        }
        let origine = atlas_origine()?;
        for (i, rang) in origine.chunks(8).enumerate() {
            let f = d.join("planches").join(format!("pose_{}.png", i + 1));
            png(&f, CASE_L * 4, CASE_H * 2, &planche(rang)).map_err(|x| x.to_string())?;
        }
        let photo = photo(choix);
        match &photo {
            Some(p) => garder_photo(p, &d).map_err(e)?,
            // « Sans photo » : ne pas en laisser une à joindre par erreur.
            None => PHOTOS.iter().map(|x| d.join(format!("animal.{x}"))).filter(|p| p.is_file()).for_each(|p| {
                mettre_de_cote(&p);
            }),
        }
        // Les images livrées servent de modèle de disposition.
        for (page, reference, _) in decors() {
            if reference {
                let source = commun::racine().join("images").join("themes").join("steampunk").join(format!("{page}.jpeg"));
                let _ = std::fs::copy(source, d.join("reference").join(format!("{page}.jpeg")));
            }
        }
        std::fs::write(d.join("prompts.txt"), format!("\u{feff}{}", prompts(choix, photo.is_some()))).map_err(e)?;
        std::fs::write(d.join("decors.txt"), format!("\u{feff}{}", prompts_decors(choix.unwrap_or(affiche)))).map_err(e)?;
        Ok(d)
    };
    match faire() {
        Ok(d) => {
            dire(if ecarte {
                tr("New photo: the old pictures are set aside (“.ancien”). Follow prompts.txt, then drop in the 8 new results.", "Nouvelle photo : les anciennes images sont mises de côté (« .ancien »). Suivre prompts.txt, puis déposer les 8 nouveaux résultats.")
            } else {
                tr("Folder ready: follow prompts.txt, then drop in the 8 results.", "Dossier prêt : suivre prompts.txt, puis déposer les 8 résultats.")
            });
            ouvrir(&d);
            ouvrir(&d.join("prompts.txt"));
        }
        Err(e) => dire(format!("{} {e}", tr("Failed:", "Échec :"))),
    }
}

pub fn ouvrir_dossier(choix: Option<usize>, fichier: &str) {
    match dossier(choix).map(|d| d.join(fichier)).filter(|p| p.exists()) {
        Some(p) => ouvrir(&p),
        None => dire(tr("First: “Prepare the folder”.", "D'abord : « Préparer le dossier ».")),
    }
}

/// Les prompts des décors ; sans thème choisi, ceux du thème affiché en ce moment.
pub fn ouvrir_decors(choix: Option<usize>, affiche: usize) {
    if let (None, Some(f)) = (choix, dossier(choix).map(|d| d.join("decors.txt")).filter(|p| p.is_file())) {
        let _ = std::fs::write(f, format!("\u{feff}{}", prompts_decors(affiche)));
    }
    ouvrir_dossier(choix, "decors.txt");
}

/// Étape 4, dans un fil à part : découper et montrer l'aperçu.
pub fn lancer_decoupe(choix: Option<usize>) {
    if OCCUPE.swap(true, Ordering::SeqCst) {
        return;
    }
    dire(tr("Cutting out…", "Découpe en cours…"));
    crate::commun::fil("animal", move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let faire = || -> std::result::Result<PathBuf, String> {
            let d = dossier(choix).ok_or(tr("no settings folder", "pas de dossier de réglages"))?;
            let poses = assembler(&resultats(&d.join("resultats"))?, &atlas_origine()?)?;
            std::fs::write(d.join("atlas.pret"), ecrire_atlas(&poses)).map_err(|e| e.to_string())?;
            let image = d.join("apercu.png");
            apercu(&image, &poses).map_err(|e| e.to_string())?;
            Ok(image)
        };
        match faire() {
            Ok(image) => {
                dire(tr("Preview opened. If it looks right: “Install”.", "Aperçu ouvert. S'il convient : « Installer »."));
                ouvrir(&image);
            }
            Err(e) => dire(format!("{} {e}", tr("Cannot cut out:", "Découpe impossible :"))),
        }
        OCCUPE.store(false, Ordering::SeqCst);
    });
}

/// Étape 5 : l'atlas devient le chat du thème, ou de tous les thèmes.
pub fn installer(choix: Option<usize>) {
    let faire = || -> Option<()> {
        let pret = dossier(choix)?.join("atlas.pret");
        let cible = atlas_perso(cle(choix))?;
        std::fs::create_dir_all(cible.parent()?).ok()?;
        std::fs::copy(pret, cible).ok()?;
        Some(())
    };
    if faire().is_some() {
        // L'animal qu'on vient d'installer se montre, à la place d'un compagnon importé.
        let retour = crate::compagnons::choisir(None);
        crate::chat::recharger();
        if let Err(e) = retour {
            return dire(e);
        }
        dire(match choix {
            Some(_) => tr("Installed: your pet replaces this theme's cat (with “Theme outfit” ticked).", "Installé : votre animal remplace le chat de ce thème (avec « Tenue du thème » cochée)."),
            None => tr("Installed: your pet replaces the cat in every theme.", "Installé : votre animal remplace le chat dans tous les thèmes."),
        });
    } else {
        dire(tr("Nothing to install: cut out the pictures first.", "Rien à installer : faire d'abord la découpe."));
    }
}

fn copier_en_base(source: &Path, base: &Path) -> bool {
    source.is_file() && (!base.is_file() || mettre_de_cote(base)) && std::fs::copy(source, base).is_ok()
}

/// L'animal fait pour un thème devient aussi l'animal de base (avec ce costume).
pub fn utiliser_partout(theme: usize) {
    if atlas_perso(THEMES[theme].0).zip(atlas_perso(BASE)).is_some_and(|(s, b)| copier_en_base(&s, &b)) {
        let retour = crate::compagnons::choisir(None);
        crate::chat::recharger();
        if let Err(e) = retour {
            return dire(e);
        }
        dire(tr("Done: this pet now shows in every theme.", "Fait : cet animal apparaît maintenant dans tous les thèmes."));
    } else {
        dire(tr("This pet could not be copied.", "Cet animal n'a pas pu être copié."));
    }
}

/// Vrai si l'animal de base est déjà celui de ce thème (la copie garde taille et date).
pub fn deja_partout(theme: usize) -> bool {
    let trace = |cle: &str| animal_installe(cle).and_then(|p| std::fs::metadata(p).ok()).map(|m| (m.len(), m.modified().ok()));
    trace(BASE).is_some_and(|b| trace(THEMES[theme].0) == Some(b))
}

/// Retour au chat d'avant pour le choix en cours (le fichier est mis de côté, pas effacé).
pub fn retirer(choix: Option<usize>) {
    if atlas_perso(cle(choix)).is_some_and(|p| mettre_de_cote(&p)) {
        crate::chat::recharger();
        if crate::compagnons::actif() {
            return dire(tr("Removed. An imported companion is shown instead of your pet.", "Retiré. Un compagnon importé est affiché à la place de votre animal."));
        }
        dire(match choix {
            Some(_) if animal_installe(BASE).is_some() => tr("Removed: your base pet is back for this theme.", "Retiré : votre animal de base revient pour ce thème."),
            _ => tr("Removed: the supplied cat is back.", "Retiré : le chat livré revient."),
        });
    } else {
        dire(tr("No pet installed here.", "Pas d'animal installé ici."));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn planche_puis_decoupe_redonne_la_pose() {
        // Huit carrés opaques, agrandis en planche puis redécoupés : même taille et mêmes pattes.
        let carre = Pose { l: 40, h: 30, ax: 20.0, ay: 30.0, px: [10u8, 200, 30, 255].repeat(40 * 30) };
        let origine = vec![carre; 8];
        let bgr = planche(&origine);
        let px = bgr.chunks_exact(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect();
        let poses = decouper(&Image { l: CASE_L * 4, h: CASE_H * 2, px }, &origine).expect("découpe");
        for p in &poses {
            let b = boite(p);
            assert!((b.2 - b.0 - 40.0).abs() <= 2.0 && (b.3 - b.1 - 30.0).abs() <= 2.0, "{b:?}");
            assert!((b.0 + 20.0).abs() <= 2.0 && b.3.abs() <= 2.0, "{b:?}");
        }
        let relu = lire_atlas(&ecrire_atlas(&[vec![poses[0].clone(); 64]].concat())).expect("atlas");
        assert_eq!((relu.len(), relu[63].l), (64, poses[0].l));
    }

    #[test]
    fn etapes_d_apres_les_fichiers() {
        let t = |s| Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s));
        assert_eq!(faites(false, 0, None, None, None), 0);
        assert_eq!(faites(true, 0, None, None, None), 2);
        assert_eq!(faites(true, 7, t(10), None, None), 2);
        assert_eq!(faites(true, 8, t(10), None, None), 3);
        assert_eq!(faites(true, 8, t(10), t(20), None), 4);
        assert_eq!(faites(true, 8, t(10), t(20), t(20)), 5);
        // De nouvelles images : la découpe est à refaire, même avec un animal installé.
        assert_eq!(faites(true, 8, t(30), t(20), t(20)), 3);
        assert_eq!(faites(true, 3, t(30), t(20), t(20)), 2);
        // Une nouvelle découpe reste à installer.
        assert_eq!(faites(true, 8, t(30), t(40), t(20)), 4);
        // Installé par une version d'avant, ou copié pour tous les thèmes, sans dossier.
        assert_eq!(faites(false, 0, None, None, t(20)), 5);
    }

    #[test]
    fn dossier_photo_et_mise_de_cote() {
        let d = std::env::temp_dir().join(format!("wp-assistant-{}", std::process::id()));
        std::fs::create_dir_all(d.join("planches")).unwrap();
        std::fs::create_dir_all(d.join("resultats")).unwrap();
        assert_eq!(examiner(&d, None, None), Avancement::default());
        std::fs::write(d.join("prompts.txt"), "x").unwrap();
        std::fs::write(d.join("planches").join("pose_8.png"), "x").unwrap();
        assert_eq!(examiner(&d, None, None).faites, 2);
        // Une photo choisie après la préparation : étape 2 à refaire, jusqu'à ce qu'elle soit dans le dossier.
        let photo = d.join("Ma photo.PNG");
        std::fs::write(&photo, "photo").unwrap();
        std::fs::write(d.join("animal.jpg"), "ancienne").unwrap();
        assert_eq!(examiner(&d, None, Some(&photo)).faites, 0);
        garder_photo(&photo, &d).unwrap();
        assert_eq!(photo_dans(&d), Some(d.join("animal.png")));
        assert!(d.join("animal.jpg.ancien").is_file() && examiner(&d, None, Some(&photo)).faites == 2);
        for i in 1..=8 {
            std::fs::write(d.join("resultats").join(format!("{i}.png")), "x").unwrap();
        }
        let a = examiner(&d, None, None);
        assert_eq!((a.images, a.faites, a.atlas, a.installe), (8, 3, false, false));
        // La copie pour tous les thèmes ne perd ni l'ancien animal de base ni la mise de côté d'avant.
        let (theme, base) = (d.join("encre.atlas"), d.join("base.atlas"));
        assert!(!copier_en_base(&theme, &base));
        for (i, texte) in ["un", "deux", "trois"].into_iter().enumerate() {
            std::fs::write(&theme, texte).unwrap();
            assert!(copier_en_base(&theme, &base), "{i}");
        }
        let lu = |n: &str| std::fs::read_to_string(d.join(n)).unwrap();
        assert_eq!([lu("base.atlas"), lu("base.atlas.ancien"), lu("base.atlas.ancien2"), lu("encre.atlas")], ["trois", "un", "deux", "trois"]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn nouvelle_photo_apres_coup() {
        let d = std::env::temp_dir().join(format!("wp-photo-{}", std::process::id()));
        for n in ["planches", "resultats", "encre"] {
            std::fs::create_dir_all(d.join(n)).unwrap();
        }
        let ecrire = |n: &str, texte: &str| std::fs::write(d.join(n), texte).unwrap();
        // La photo choisie, sinon celle du dossier du choix, sinon d'un autre thème ; rien après « Sans photo ».
        ecrire("encre/animal.jpg", "d'avant");
        assert_eq!(photo_de(&d, "base"), Some(d.join("encre").join("animal.jpg")));
        std::fs::create_dir_all(d.join("base")).unwrap();
        ecrire("base/animal.png", "base");
        assert_eq!(photo_de(&d, "base"), Some(d.join("base").join("animal.png")));
        ecrire("animal.jpg", "photo");
        assert_eq!(photo_de(&d, "base"), Some(d.join("animal.jpg")));
        ecrire(SANS_PHOTO, "");
        assert_eq!(photo_de(&d, "base"), None);
        // Un animal fait et installé, avec la photo du dossier.
        ecrire("prompts.txt", "x");
        ecrire("planches/pose_8.png", "x");
        garder_photo(&d.join("animal.jpg"), &d.join("encre")).unwrap();
        assert!(d.join("encre").join("animal.jpg.ancien").is_file());
        let dossier = d.join("encre");
        std::fs::create_dir_all(dossier.join("planches")).unwrap();
        std::fs::create_dir_all(dossier.join("resultats")).unwrap();
        ecrire("encre/prompts.txt", "x");
        ecrire("encre/planches/pose_8.png", "x");
        for i in 1..=8 {
            ecrire(&format!("encre/resultats/{i}.png"), "x");
        }
        ecrire("encre/atlas.pret", "a");
        ecrire("installe.atlas", "a");
        let installe = d.join("installe.atlas");
        let a = examiner(&dossier, Some(&installe), Some(&d.join("animal.jpg")));
        assert_eq!((a.faites, a.photo_neuve), (5, false));
        // Une autre photo : signalé, même avec l'animal installé et les 8 images là.
        ecrire("animal.jpg", "un autre animal");
        let a = examiner(&dossier, Some(&installe), Some(&d.join("animal.jpg")));
        assert_eq!((a.faites, a.photo_neuve), (0, true));
        // Sans photo choisie depuis la 0.8, rien n'est signalé.
        assert_eq!(examiner(&dossier, Some(&installe), None).faites, 5);
        // Étape 2 refaite : l'ancien animal est de côté, rien à découper, et l'installé ne compte plus.
        let hier = SystemTime::now() - std::time::Duration::from_secs(86_400);
        std::fs::File::options().write(true).open(&installe).unwrap().set_modified(hier).unwrap();
        assert!(ecarter_ancien_animal(&dossier));
        std::fs::create_dir_all(dossier.join("resultats")).unwrap();
        garder_photo(&d.join("animal.jpg"), &dossier).unwrap();
        assert!(dossier.join("resultats.ancien").join("8.png").is_file() && dossier.join("atlas.pret.ancien").is_file());
        assert_eq!(std::fs::read_to_string(dossier.join("animal.jpg.ancien2")).unwrap(), "photo");
        let a = examiner(&dossier, Some(&installe), Some(&d.join("animal.jpg")));
        assert_eq!((a.faites, a.photo_neuve, a.images, a.atlas), (2, false, 0, false));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn prompts_avec_ou_sans_costume() {
        let base = prompts(None, true);
        assert!(COSTUMES.iter().all(|c| !base.contains(c)) && base.contains("no costume") && !base.contains('['), "{base}");
        assert!(prompts(None, false).contains('['));
        for (t, costume) in COSTUMES.iter().enumerate() {
            assert!(prompts(Some(t), true).contains(costume));
        }
    }

    /// Essai sur de vraies planches (lecture seule) :
    /// `FG_PLANCHES=<dossier avec 0..7.jpeg> FG_SORTIE=<dossier> cargo test planches_reelles -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn planches_reelles() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let (Ok(entree), Ok(sortie)) = (std::env::var("FG_PLANCHES"), std::env::var("FG_SORTIE")) else { return };
        let atlas = std::env::var("FG_ORIGINE").expect("FG_ORIGINE : chat.atlas");
        let origine = lire_atlas(&std::fs::read(atlas).unwrap()).unwrap();
        let fichiers: Vec<PathBuf> = (0..8).map(|i| Path::new(&entree).join(format!("{i}.jpeg"))).collect();
        let debut = std::time::Instant::now();
        let poses = assembler(&fichiers, &origine).expect("découpe");
        println!("{} poses en {} ms", poses.len(), debut.elapsed().as_millis());
        std::fs::write(Path::new(&sortie).join("essai.atlas"), ecrire_atlas(&poses)).unwrap();
        apercu(&Path::new(&sortie).join("essai.png"), &poses).unwrap();
        png(&Path::new(&sortie).join("essai_planche.png"), CASE_L * 4, CASE_H * 2, &planche(&origine[..8])).unwrap();
    }
}
