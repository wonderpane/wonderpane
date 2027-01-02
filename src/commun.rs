// Outils de dessin partagés par les pages : images (WIC), polices et texte (DirectWrite), formes.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::f32::consts::PI;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use windows::core::{Error, Interface, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{E_FAIL, GENERIC_READ, HWND};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows_numerics::Vector2;

pub fn col(c: u32, a: f32) -> D2D1_COLOR_F {
    let c = crate::themes::teinte(c);
    D2D1_COLOR_F { r: ((c >> 16) & 255) as f32 / 255.0, g: ((c >> 8) & 255) as f32 / 255.0, b: (c & 255) as f32 / 255.0, a }
}

pub fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: l, top: t, right: r, bottom: b }
}

pub fn pt(x: f32, y: f32) -> Vector2 {
    Vector2::new(x, y)
}

pub fn ellipse(x: f32, y: f32, rx: f32, ry: f32) -> D2D1_ELLIPSE {
    D2D1_ELLIPSE { point: pt(x, y), radiusX: rx, radiusY: ry }
}

pub fn rond(l: f32, t: f32, r: f32, b: f32, rayon: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT { rect: rect(l, t, r, b), radiusX: rayon, radiusY: rayon }
}

// ---------------------------------------------------------------- cible de rendu

thread_local! {
    /// Cible hors écran de `--apercu` : quand elle est là, les pages dessinent dedans.
    static HORS_ECRAN: RefCell<Option<ID2D1RenderTarget>> = const { RefCell::new(None) };
}

pub fn hors_ecran(rt: ID2D1RenderTarget) {
    HORS_ECRAN.with(|c| *c.borrow_mut() = Some(rt));
}

/// La cible d'une page : sa fenêtre, ou l'image de l'aperçu.
pub unsafe fn cible_rendu_avec(factory: &ID2D1Factory, rtp: &D2D1_RENDER_TARGET_PROPERTIES, hp: &D2D1_HWND_RENDER_TARGET_PROPERTIES) -> Result<ID2D1RenderTarget> {
    if let Some(rt) = HORS_ECRAN.with(|c| c.borrow().clone()) {
        return Ok(rt);
    }
    factory.CreateHwndRenderTarget(rtp, hp)?.cast()
}

/// La même, avec les propriétés ordinaires.
pub unsafe fn cible_rendu(factory: &ID2D1Factory, hwnd: HWND, w: u32, h: u32) -> Result<ID2D1RenderTarget> {
    let rtp = D2D1_RENDER_TARGET_PROPERTIES { dpiX: 96.0, dpiY: 96.0, ..Default::default() };
    let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd, pixelSize: D2D_SIZE_U { width: w, height: h }, presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY };
    cible_rendu_avec(factory, &rtp, &hp)
}

/// Une page lente gardée en image pendant que la pluie ou la neige tombe dessus. `T` : ce qu'elle montre.
/// Vide quand rien ne tombe : la page est alors dessinée directement, sans mémoire en plus.
pub struct Garde<T>(Option<(ID2D1BitmapRenderTarget, T, Instant)>);

/// Le rythme ordinaire de ces pages (`periode` dans main.rs), moins la marge de la minuterie.
fn a_refaire(meme: bool, age: Duration) -> bool {
    !meme || age >= Duration::from_millis(1950)
}

impl<T: PartialEq> Garde<T> {
    pub const VIDE: Garde<T> = Garde(None);

    pub fn image(&self, montre: &T) -> Option<ID2D1Bitmap> {
        let (c, vu, quand) = self.0.as_ref()?;
        if a_refaire(vu == montre, quand.elapsed()) { None } else { unsafe { c.GetBitmap() }.ok() }
    }

    /// Où redessiner la page : la même cible, ou une nouvelle, au format et au lissage de l'écran.
    pub unsafe fn cible(&mut self, rt: &ID2D1RenderTarget) -> Option<ID2D1BitmapRenderTarget> {
        if let Some((c, ..)) = self.0.take() {
            return Some(c);
        }
        let mut f = rt.GetPixelFormat();
        // Un écran est opaque ; non précisé, le format par défaut serait transparent et le texte lissé autrement.
        if f.alphaMode == D2D1_ALPHA_MODE_UNKNOWN {
            f.alphaMode = D2D1_ALPHA_MODE_IGNORE;
        }
        let c = rt.CreateCompatibleRenderTarget(None, None, Some(&f), D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE).ok()?;
        c.SetTextAntialiasMode(rt.GetTextAntialiasMode());
        Some(c)
    }

    pub fn garder(&mut self, c: ID2D1BitmapRenderTarget, montre: T) {
        self.0 = Some((c, montre, Instant::now()));
    }
}

/// Masquer les montants et les noms (Ctrl+Alt+M).
pub static MASQUE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// ---------------------------------------------------------------- formes

/// Rouage de rayon 1 centré en (0,0), percé en son milieu.
pub unsafe fn gear(factory: &ID2D1Factory, dents: usize) -> Result<ID2D1PathGeometry> {
    let geo = factory.CreatePathGeometry()?;
    let sink = geo.Open()?;
    let pas = 2.0 * PI / dents as f32;
    let p = |r: f32, a: f32| pt(r * a.cos(), r * a.sin());
    sink.BeginFigure(p(0.80, 0.0), D2D1_FIGURE_BEGIN_FILLED);
    for k in 0..dents {
        let a = k as f32 * pas;
        sink.AddLines(&[p(1.0, a + pas * 0.12), p(1.0, a + pas * 0.42), p(0.80, a + pas * 0.54), p(0.80, a + pas)]);
    }
    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
    let n = 24;
    sink.BeginFigure(p(0.34, 0.0), D2D1_FIGURE_BEGIN_FILLED);
    for k in 1..n {
        sink.AddLines(&[p(0.34, k as f32 / n as f32 * 2.0 * PI)]);
    }
    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
    sink.Close()?;
    Ok(geo)
}

/// Géométrie à partir d'un tracé SVG (commandes M L H V C Q A Z, absolues ou relatives).
pub unsafe fn svg(factory: &ID2D1Factory, d: &str) -> Result<ID2D1PathGeometry> {
    let geo = factory.CreatePathGeometry()?;
    let sink = geo.Open()?;
    let b = d.as_bytes();
    let mut i = 0;
    let mut cmd = b'M';
    let (mut x, mut y, mut sx, mut sy) = (0f32, 0f32, 0f32, 0f32);
    let mut ouvert = false;
    let saute = |i: &mut usize| {
        while *i < b.len() && (b[*i] == b' ' || b[*i] == b',') {
            *i += 1;
        }
    };
    let nombre = |i: &mut usize| -> f32 {
        saute(i);
        let de = *i;
        if *i < b.len() && (b[*i] == b'-' || b[*i] == b'+') {
            *i += 1;
        }
        let mut point = false;
        while *i < b.len() && (b[*i].is_ascii_digit() || (b[*i] == b'.' && !point)) {
            point |= b[*i] == b'.';
            *i += 1;
        }
        d[de..*i].parse().unwrap_or(0.0)
    };
    loop {
        saute(&mut i);
        if i >= b.len() {
            break;
        }
        if b[i].is_ascii_alphabetic() {
            cmd = b[i];
            i += 1;
        }
        let rel = cmd.is_ascii_lowercase();
        let (bx, by) = if rel { (x, y) } else { (0.0, 0.0) };
        match cmd.to_ascii_uppercase() {
            b'Z' => {
                if ouvert {
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    ouvert = false;
                }
                x = sx;
                y = sy;
                cmd = b'M';
                continue;
            }
            b'M' => {
                x = bx + nombre(&mut i);
                y = by + nombre(&mut i);
                if ouvert {
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                }
                sx = x;
                sy = y;
                sink.BeginFigure(pt(x, y), D2D1_FIGURE_BEGIN_FILLED);
                ouvert = true;
                cmd = if rel { b'l' } else { b'L' };
                continue;
            }
            _ => {}
        }
        if !ouvert {
            sink.BeginFigure(pt(x, y), D2D1_FIGURE_BEGIN_FILLED);
            (sx, sy, ouvert) = (x, y, true);
        }
        match cmd.to_ascii_uppercase() {
            b'L' => {
                x = bx + nombre(&mut i);
                y = by + nombre(&mut i);
                sink.AddLine(pt(x, y));
            }
            b'H' => {
                x = bx + nombre(&mut i);
                sink.AddLine(pt(x, y));
            }
            b'V' => {
                y = by + nombre(&mut i);
                sink.AddLine(pt(x, y));
            }
            b'C' => {
                let mut v = [0f32; 6];
                for k in 0..6 {
                    v[k] = nombre(&mut i) + if k % 2 == 0 { bx } else { by };
                }
                sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: pt(v[0], v[1]), point2: pt(v[2], v[3]), point3: pt(v[4], v[5]) });
                (x, y) = (v[4], v[5]);
            }
            b'Q' => {
                let mut v = [0f32; 4];
                for k in 0..4 {
                    v[k] = nombre(&mut i) + if k % 2 == 0 { bx } else { by };
                }
                sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: pt(v[0], v[1]), point2: pt(v[2], v[3]) });
                (x, y) = (v[2], v[3]);
            }
            b'A' => {
                let (rx, ry, rot) = (nombre(&mut i), nombre(&mut i), nombre(&mut i));
                let (grand, sens) = (nombre(&mut i) != 0.0, nombre(&mut i) != 0.0);
                x = bx + nombre(&mut i);
                y = by + nombre(&mut i);
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: pt(x, y),
                    size: D2D_SIZE_F { width: rx, height: ry },
                    rotationAngle: rot,
                    sweepDirection: if sens { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                    arcSize: if grand { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                });
            }
            _ => break,
        }
    }
    if ouvert {
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
    }
    sink.Close()?;
    Ok(geo)
}

// ---------------------------------------------------------------- images

thread_local! {
    static WIC: OnceCell<Option<IWICImagingFactory>> = const { OnceCell::new() };
}

/// Transformation qui loge le bloc `de` (planche 2576 × 1449, x0 y0 x1 y1) dans le cadre `vers`, donné en
/// fractions de la planche : même échelle dans les deux sens, centré, ou posé sur le bas du cadre.
pub fn caler(de: [f32; 4], vers: [f32; 4], pose: bool) -> windows_numerics::Matrix3x2 {
    let v = [vers[0] * 2576.0, vers[1] * 1449.0, vers[2] * 2576.0, vers[3] * 1449.0];
    let k = ((v[2] - v[0]) / (de[2] - de[0])).min((v[3] - v[1]) / (de[3] - de[1]));
    let x = (v[0] + v[2] - (de[0] + de[2]) * k) * 0.5;
    let y = if pose { v[3] - de[3] * k } else { (v[1] + v[3] - (de[1] + de[3]) * k) * 0.5 };
    windows_numerics::Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: x, M32: y }
}

/// Le cadre carré (en fractions) d'un rond : centre et rayon, le rayon compté sur la largeur.
pub fn autour(x: f32, y: f32, r: f32) -> [f32; 4] {
    let ry = r * 2576.0 / 1449.0;
    [x - r, y - ry, x + r, y + ry]
}

pub fn wic() -> Option<IWICImagingFactory> {
    WIC.with(|w| w.get_or_init(|| unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok() }).clone())
}

/// Une image décodée pèse quatre octets par pixel : 160 Mo au plus.
const MAX_PIXELS: u64 = 40_000_000;
const MAX_COTE: u32 = 8192;

/// La première image d'un fichier, refusée avant tout décodage si elle est vide ou trop grande.
pub unsafe fn trame(dec: &IWICBitmapDecoder) -> Result<IWICBitmapFrameDecode> {
    let trame = dec.GetFrame(0)?;
    let (mut l, mut h) = (0, 0);
    trame.GetSize(&mut l, &mut h)?;
    let saine = (1..=MAX_COTE).contains(&l) && (1..=MAX_COTE).contains(&h) && u64::from(l) * u64::from(h) <= MAX_PIXELS;
    if saine { Ok(trame) } else { Err(Error::from_hresult(E_FAIL)) }
}

unsafe fn charger(rt: &ID2D1RenderTarget, f: &IWICImagingFactory, dec: IWICBitmapDecoder) -> Result<ID2D1Bitmap> {
    let trame = trame(&dec)?;
    let conv = f.CreateFormatConverter()?;
    conv.Initialize(&trame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
    rt.CreateBitmapFromWicBitmap(&conv, None)
}

// ---- décors décodés hors du fil d'affichage (jusqu'à 0,4 s de blocage sinon)

type Pixels = (u32, u32, Vec<u8>);
/// Par nom d'image : None, décodage en cours ; Some, terminé (None si l'image manque ou est illisible).
static DECODAGES: std::sync::Mutex<Vec<(String, Option<Option<Pixels>>)>> = std::sync::Mutex::new(Vec::new());

unsafe fn decoder(p: &std::path::Path) -> Option<Pixels> {
    let f = wic()?;
    let dec = f.CreateDecoderFromFilename(&HSTRING::from(p.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
    let trame = trame(&dec).ok()?;
    let conv = f.CreateFormatConverter().ok()?;
    conv.Initialize(&trame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
    let (mut w, mut h) = (0, 0);
    conv.GetSize(&mut w, &mut h).ok()?;
    let mut pixels = vec![0u8; w as usize * h as usize * 4];
    conv.CopyPixels(std::ptr::null(), w * 4, &mut pixels).ok()?;
    Some((w, h, pixels))
}

/// Un fil avec un nom court, que Windows garde : `outils/essai.ps1` dit ainsi lequel consomme.
pub fn fil<T: Send + 'static>(nom: &str, f: impl FnOnce() -> T + Send + 'static) -> std::thread::JoinHandle<T> {
    std::thread::Builder::new().name(nom.into()).spawn(f).expect("fil")
}

/// Vrai quand le décor d'une page est prêt à poser ; sinon lance son décodage.
pub fn preparer_decor(page: &str) -> bool {
    let Some(chemin) = courant().image(page) else { return true };
    let nom = chemin.to_string_lossy().into_owned();
    let Ok(mut d) = DECODAGES.lock() else { return true };
    if let Some((_, etat)) = d.iter().find(|(n, _)| *n == nom) {
        return etat.is_some();
    }
    d.push((nom.clone(), None));
    fil("décor", move || {
        let pixels = unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            decoder(&chemin)
        };
        if let Ok(mut d) = DECODAGES.lock() {
            if let Some(e) = d.iter_mut().find(|(n, _)| *n == nom) {
                e.1 = Some(pixels);
            }
        }
    });
    false
}

/// Le décor décodé d'avance, retiré de l'attente.
fn decode_pret(nom: &str) -> Option<Option<Pixels>> {
    let mut d = DECODAGES.lock().ok()?;
    let i = d.iter().position(|(n, e)| n == nom && e.is_some())?;
    d.swap_remove(i).1
}

/// Image déjà en mémoire (pochette d'album).
pub unsafe fn image_memoire(rt: &ID2D1RenderTarget, octets: &[u8]) -> Option<ID2D1Bitmap> {
    if octets.is_empty() {
        return None;
    }
    let f = wic()?;
    let flux = f.CreateStream().ok()?;
    flux.InitializeFromMemory(octets).ok()?;
    let dec = f.CreateDecoderFromStream(&flux, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
    charger(rt, &f, dec).ok()
}

pub unsafe fn image_chemin(rt: &ID2D1RenderTarget, p: &std::path::Path) -> Option<ID2D1Bitmap> {
    let f = wic()?;
    let dec = f
        .CreateDecoderFromFilename(&HSTRING::from(p.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
        .ok()?;
    charger(rt, &f, dec).ok()
}

/// Dossier du projet (celui qui contient `images`) : à côté de l'exe, ou deux niveaux au-dessus.
pub fn racine() -> PathBuf {
    #[cfg(test)]
    return PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    #[allow(unreachable_code)]
    let exe = std::env::current_exe().unwrap_or_default();
    let d = exe.parent().map(PathBuf::from).unwrap_or_default();
    for c in d.ancestors().take(3) {
        if c.join("images").is_dir() {
            return c.to_path_buf();
        }
    }
    d
}

#[allow(dead_code)]
/// Image fournie par l'utilisateur dans `images\<nom>.png|jpg|webp`, si elle existe.
pub unsafe fn image_fichier(rt: &ID2D1RenderTarget, nom: &str) -> Option<ID2D1Bitmap> {
    let d = racine().join("images");
    ["png", "jpg", "jpeg", "webp"].iter().find_map(|e| image_chemin(rt, &d.join(format!("{nom}.{e}"))))
}

/// Les thèmes : dossier de `images\themes\` (une image par page) et nom affiché.
/// Le rang d'un thème est aussi celui du style Cerveau qui va avec.
pub const THEMES: [(&str, &str); 6] = [
    ("astrolabe", "Astrolabe céleste"),
    ("cortex", "Cortex & synapses"),
    ("bokeh", "Bokeh & rosée"),
    ("topographie", "Topographie nocturne"),
    ("encre", "Encre & feuille d'or"),
    ("steampunk", "Steampunk"),
];
static THEME: AtomicUsize = AtomicUsize::new(5);

pub fn choisir_theme(i: usize) {
    let i = crate::themes::valide(i);
    if let Ok(mut d) = DECODAGES.lock() {
        d.clear();
    }
    THEME.store(i, Ordering::Relaxed);
    crate::themes::appliquer_palette(i);
}

/// Dossier du thème courant.
pub fn theme() -> &'static str {
    &courant().id
}

/// Le thème courant (livré ou déposé, voir themes.rs).
pub fn courant() -> &'static crate::themes::Theme {
    crate::themes::theme(THEME.load(Ordering::Relaxed))
}

/// Décor d'une page dans le thème courant.
pub unsafe fn image_theme(rt: &ID2D1RenderTarget, page: &str) -> Option<ID2D1Bitmap> {
    let chemin = courant().image(page)?;
    match decode_pret(&chemin.to_string_lossy()) {
        Some(p) => {
            let (w, h, pixels) = p?;
            let pr = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT { format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            rt.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(pixels.as_ptr().cast()), w * 4, &pr).ok()
        }
        None => image_chemin(rt, &chemin),
    }
}

/// Près du 16:9, la planche 2576 × 1449 couvre l'écran (rognage léger) ; en 21:9, 32:9, 16:10 ou vertical,
/// elle tient tout entière pour qu'aucun panneau ne soit coupé.
fn couvre(w: f32, h: f32) -> bool {
    (1.70..=1.85).contains(&(w / h))
}

thread_local! {
    /// Ce que la barre des tâches couvre sur l'écran qu'on dessine : gauche, haut, droite, bas (pixels).
    static MARGES: std::cell::Cell<[f32; 4]> = const { std::cell::Cell::new([0.0; 4]) };
}

pub fn regler_marges(m: [f32; 4]) {
    MARGES.set(m);
}

pub fn marges() -> [f32; 4] {
    MARGES.get()
}

/// Échelle et décalage de la planche sur un écran : (k, dx, dy). Elle est calée dans la partie que la barre
/// des tâches laisse libre.
pub fn cadrage(w: f32, h: f32) -> (f32, f32, f32) {
    let [g, t, d, b] = marges();
    let (w, h) = (w - g - d, h - t - b);
    let (kx, ky) = (w / 2576.0, h / 1449.0);
    // Barre ordinaire sur un écran 16:9 (rapport 1,86) : couvrir encore, le rognage reste léger.
    let k = if couvre(w, h) || (g + t + d + b > 0.0 && (1.68..=1.87).contains(&(w / h))) { kx.max(ky) } else { kx.min(ky) };
    (k, g + (w - 2576.0 * k) * 0.5, t + (h - 1449.0 * k) * 0.5)
}

/// Le décor d'une page, aligné sur `cadrage` ; les bords restants reçoivent le même décor assombri.
pub unsafe fn decor_cadre(rt: &ID2D1RenderTarget, img: &ID2D1Bitmap) {
    let s = rt.GetSize();
    let tout = rect(0.0, 0.0, s.width, s.height);
    if couvre(s.width, s.height) && marges() == [0.0; 4] {
        return couvrir(rt, img, tout, 1.0);
    }
    couvrir(rt, img, tout, 0.18);
    let (k, dx, dy) = cadrage(s.width, s.height);
    rt.DrawBitmap(img, Some(&rect(dx, dy, dx + 2576.0 * k, dy + 1449.0 * k)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
}

/// Dessine une image en couvrant le rectangle sans la déformer (rognage centré).
pub unsafe fn couvrir(rt: &ID2D1RenderTarget, img: &ID2D1Bitmap, dest: D2D_RECT_F, opacite: f32) {
    let s = img.GetSize();
    let (w, h) = (dest.right - dest.left, dest.bottom - dest.top);
    let k = (w / s.width).max(h / s.height);
    let (sw, sh) = (w / k, h / k);
    let src = rect((s.width - sw) * 0.5, (s.height - sh) * 0.5, (s.width + sw) * 0.5, (s.height + sh) * 0.5);
    rt.DrawBitmap(img, Some(&dest), opacite, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, Some(&src));
}

// ---------------------------------------------------------------- polices et texte

pub const SANS: usize = 0;
pub const SERIF: usize = 1;

struct Polices {
    f: IDWriteFactory5,
    collection: Option<IDWriteFontCollection1>,
    familles: [String; 2],
    /// Lissage sans calage sur la grille : les planches sont mises à l'échelle, le calage hachait les empattements.
    rendu: Option<IDWriteRenderingParams>,
    _chargeur: Option<IDWriteInMemoryFontFileLoader>,
}

thread_local! {
    static POLICES: OnceCell<Option<Polices>> = const { OnceCell::new() };
    static FORMATS: RefCell<HashMap<(usize, i32, i32), IDWriteTextFormat>> = RefCell::new(HashMap::new());
    static MISES: RefCell<HashMap<CleMise, IDWriteTextLayout>> = RefCell::new(HashMap::new());
}

/// Texte, famille, graisse, taille (en quarts), largeur, hauteur, plusieurs lignes : tout ce qui fixe une mise en page.
type CleMise = (String, usize, i32, i32, u32, u32, bool);
/// Mises en page gardées : d'une image à l'autre, presque tous les textes d'une page sont les mêmes.
const MISES_MAX: usize = 300;

/// Sans empattements : Source Sans (celle de la page web) si son fichier est là, sinon Segoe UI.
/// Avec empattements : Cambria. La variante web de Source Serif sortait avec des lettres de graisses inégales.
unsafe fn polices() -> Result<Polices> {
    let f: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
    let mut p = Polices { f, collection: None, familles: ["Segoe UI".into(), "Cambria".into()], rendu: None, _chargeur: None };
    p.rendu = p
        .f
        .CreateCustomRenderingParams(1.8, 0.5, 0.5, 0.0, DWRITE_PIXEL_GEOMETRY_FLAT, DWRITE_RENDERING_MODE1_NATURAL_SYMMETRIC, DWRITE_GRID_FIT_MODE_DISABLED)
        .ok()
        .and_then(|r| r.cast().ok());
    let dossier = racine();
    let ressources = std::path::PathBuf::from(&crate::perso::get().ressources);
    let woff = [dossier.join("polices"), ressources]
        .iter()
        .find_map(|d| std::fs::read(d.join("source-sans-3.woff2")).ok());
    let Some(woff) = woff else { return Ok(p) };
    let _ = (|| -> Result<()> {
        let chargeur = p.f.CreateInMemoryFontFileLoader()?;
        p.f.RegisterFontFileLoader(&chargeur)?;
        let jeu = p.f.CreateFontSetBuilder()?;
        let jeu1: IDWriteFontSetBuilder1 = jeu.cast()?;
        let flux = p.f.UnpackFontFile(DWRITE_CONTAINER_TYPE_WOFF2, woff.as_ptr() as _, woff.len() as u32)?;
        let taille = flux.GetFileSize()?;
        let mut debut = std::ptr::null_mut();
        let mut contexte = std::ptr::null_mut();
        flux.ReadFileFragment(&mut debut, 0, taille, &mut contexte)?;
        let fichier = chargeur.CreateInMemoryFontFileReference(&p.f, debut, taille as u32, None);
        flux.ReleaseFileFragment(contexte);
        jeu1.AddFontFile(&fichier?)?;
        let collection = p.f.CreateFontCollectionFromFontSet(&jeu.CreateFontSet()?)?;
        let noms = collection.GetFontFamily(0)?.GetFamilyNames()?;
        let mut tampon = [0u16; 128];
        noms.GetString(0, &mut tampon)?;
        p.familles[SANS] = String::from_utf16_lossy(&tampon[..noms.GetStringLength(0)? as usize]);
        p.collection = Some(collection);
        p._chargeur = Some(chargeur);
        Ok(())
    })();
    Ok(p)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Aligne {
    Gauche,
    Centre,
    Droite,
}

/// Texte sur une ligne (avec points de suspension) ou sur plusieurs si `lignes`.
/// `y` est le haut de la boîte ; `x` le bord gauche, le centre ou le bord droit selon `aligne`.
#[allow(clippy::too_many_arguments)]
pub unsafe fn texte(
    rt: &ID2D1RenderTarget,
    brosse: &ID2D1SolidColorBrush,
    s: &str,
    famille: usize,
    graisse: i32,
    taille: f32,
    x: f32,
    y: f32,
    largeur: f32,
    aligne: Aligne,
    lignes: bool,
) -> f32 {
    texte_borne(rt, brosse, s, famille, graisse, taille, x, y, largeur, 1000.0, aligne, lignes)
}

/// Comme `texte`, dans une boîte de `hauteur` : sur plusieurs lignes, la dernière qui tient finit par des points de suspension.
#[allow(clippy::too_many_arguments)]
pub unsafe fn texte_borne(
    rt: &ID2D1RenderTarget,
    brosse: &ID2D1SolidColorBrush,
    s: &str,
    famille: usize,
    graisse: i32,
    taille: f32,
    x: f32,
    y: f32,
    largeur: f32,
    hauteur: f32,
    aligne: Aligne,
    lignes: bool,
) -> f32 {
    poser_texte(rt, brosse, None, s, famille, graisse, taille, x, y, largeur, hauteur, aligne, lignes)
}

/// Un texte sur une ligne et son ombre, deux unités plus bas à droite : une seule mise en page pour les deux.
#[allow(clippy::too_many_arguments)]
pub unsafe fn texte_ombre(
    rt: &ID2D1RenderTarget,
    brosse: &ID2D1SolidColorBrush,
    ombre: D2D1_COLOR_F,
    couleur: D2D1_COLOR_F,
    s: &str,
    famille: usize,
    graisse: i32,
    taille: f32,
    x: f32,
    y: f32,
    largeur: f32,
    aligne: Aligne,
) {
    poser_texte(rt, brosse, Some((ombre, couleur)), s, famille, graisse, taille, x, y, largeur, 1000.0, aligne, false);
}

#[allow(clippy::too_many_arguments)]
unsafe fn poser_texte(
    rt: &ID2D1RenderTarget,
    brosse: &ID2D1SolidColorBrush,
    ombre: Option<(D2D1_COLOR_F, D2D1_COLOR_F)>,
    s: &str,
    famille: usize,
    graisse: i32,
    taille: f32,
    x: f32,
    y: f32,
    largeur: f32,
    hauteur: f32,
    aligne: Aligne,
    lignes: bool,
) -> f32 {
    let Some(mise) = mise(s, famille, graisse, taille, largeur, hauteur, lignes) else { return 0.0 };
    let _ = mise.SetTextAlignment(match aligne {
        Aligne::Gauche => DWRITE_TEXT_ALIGNMENT_LEADING,
        Aligne::Centre => DWRITE_TEXT_ALIGNMENT_CENTER,
        Aligne::Droite => DWRITE_TEXT_ALIGNMENT_TRAILING,
    });
    let gauche = match aligne {
        Aligne::Gauche => x,
        Aligne::Centre => x - largeur * 0.5,
        Aligne::Droite => x - largeur,
    };
    POLICES.with(|c| {
        if let Some(r) = c.get().and_then(|p| p.as_ref()).and_then(|p| p.rendu.as_ref()) {
            rt.SetTextRenderingParams(r);
        }
    });
    if let Some((ombre, couleur)) = ombre {
        brosse.SetColor(&ombre);
        rt.DrawTextLayout(pt(gauche + 2.0, y + 2.0), &mise, brosse, D2D1_DRAW_TEXT_OPTIONS_CLIP);
        brosse.SetColor(&couleur);
    }
    rt.DrawTextLayout(pt(gauche, y), &mise, brosse, D2D1_DRAW_TEXT_OPTIONS_CLIP);
    let mut m = DWRITE_TEXT_METRICS::default();
    let _ = mise.GetMetrics(&mut m);
    if crate::controle::actif() {
        // L'encre réelle : la boîte de mise en page, corrigée de ce qui en dépasse (négatif : en retrait).
        if let Ok(o) = mise.GetOverhangMetrics() {
            let boite = [gauche - o.left, y - o.top, gauche + largeur.max(1.0) + o.right, y + hauteur + o.bottom];
            let (l, h) = mesure(s, famille, graisse, taille, if lignes { largeur } else { 100_000.0 }, lignes);
            let tronque = if lignes { h > hauteur + 0.5 } else { l > largeur + 0.5 };
            crate::controle::texte(rt, s, taille, boite, tronque);
        }
    }
    m.widthIncludingTrailingWhitespace
}

/// La mise en page d'un texte, gardée. L'alignement n'en fait pas partie : `poser_texte` le fixe à chaque dessin.
unsafe fn mise(s: &str, famille: usize, graisse: i32, taille: f32, largeur: f32, hauteur: f32, lignes: bool) -> Option<IDWriteTextLayout> {
    let cle = (s.to_string(), famille, graisse, (taille * 4.0).round() as i32, largeur.to_bits(), hauteur.to_bits(), lignes);
    if let Some(m) = MISES.with(|m| m.borrow().get(&cle).cloned()) {
        return Some(m);
    }
    let neuve = nouvelle_mise(s, famille, graisse, taille, largeur, hauteur, lignes)?;
    MISES.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() >= MISES_MAX {
            m.clear();
        }
        m.insert(cle, neuve.clone());
    });
    Some(neuve)
}

unsafe fn nouvelle_mise(s: &str, famille: usize, graisse: i32, taille: f32, largeur: f32, hauteur: f32, lignes: bool) -> Option<IDWriteTextLayout> {
    POLICES.with(|cell| {
        let p = cell.get_or_init(|| polices().ok()).as_ref()?;
        let cle = (famille, graisse, (taille * 4.0).round() as i32);
        let fmt = FORMATS.with(|f| {
            if let Some(v) = f.borrow().get(&cle) {
                return Some(v.clone());
            }
            let v = p
                .f
                .CreateTextFormat(
                    &HSTRING::from(&p.familles[famille]),
                    p.collection.as_ref().filter(|_| famille == SANS).and_then(|c| c.cast::<IDWriteFontCollection>().ok()).as_ref(),
                    DWRITE_FONT_WEIGHT(graisse),
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    cle.2 as f32 / 4.0,
                    PCWSTR(windows::core::w!("fr-FR").as_ptr()),
                )
                .ok()?;
            f.borrow_mut().insert(cle, v.clone());
            Some(v)
        })?;
        let u: Vec<u16> = s.encode_utf16().collect();
        let mise = p.f.CreateTextLayout(&u, &fmt, largeur.max(1.0), hauteur).ok()?;
        let _ = mise.SetWordWrapping(if lignes { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
        if !lignes || hauteur < 1000.0 {
            let coupe = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
            if let Ok(signe) = p.f.CreateEllipsisTrimmingSign(&fmt) {
                let _ = mise.SetTrimming(&coupe, &signe);
            }
        }
        Some(mise)
    })
}

/// Largeur et hauteur qu'un texte occupe, sans le dessiner.
pub unsafe fn mesure(s: &str, famille: usize, graisse: i32, taille: f32, largeur: f32, lignes: bool) -> (f32, f32) {
    let Some(mise) = mise(s, famille, graisse, taille, largeur, 1000.0, lignes) else { return (0.0, 0.0) };
    let mut m = DWRITE_TEXT_METRICS::default();
    let _ = mise.GetMetrics(&mut m);
    (m.widthIncludingTrailingWhitespace, m.height)
}

/// La taille voulue, réduite s'il le faut pour tenir sur une ligne, jamais sous le minimum.
pub unsafe fn ajuste(s: &str, famille: usize, graisse: i32, taille: f32, largeur: f32) -> f32 {
    let l = mesure(s, famille, graisse, taille, 100_000.0, false).0;
    if l <= largeur { taille } else { (taille * largeur / l - 0.5).max(crate::controle::MINI) }
}

#[cfg(test)]
mod tests {
    use super::{a_refaire, cadrage, mise, Duration, MISES, MISES_MAX, SANS};

    #[test]
    fn mise_en_page_gardee_sans_s_accumuler() {
        let m = |s: &str, largeur: f32| unsafe { mise(s, SANS, 400, 30.0, largeur, 1000.0, false).unwrap() };
        assert!(m("12 %", 190.0) == m("12 %", 190.0));
        assert!(m("12 %", 190.0) != m("13 %", 190.0) && m("12 %", 190.0) != m("12 %", 191.0));
        (0..2 * MISES_MAX).for_each(|i| drop(m(&i.to_string(), 190.0)));
        assert!(MISES.with(|v| v.borrow().len()) <= MISES_MAX);
    }

    #[test]
    fn page_gardee_deux_secondes() {
        assert!(!a_refaire(true, Duration::ZERO) && !a_refaire(true, Duration::from_millis(1900)));
        assert!(a_refaire(true, Duration::from_secs(2)));
        assert!(a_refaire(false, Duration::ZERO));
    }

    #[test]
    fn la_planche_n_est_jamais_coupee_hors_16_9() {
        for (w, h) in [(3440.0, 1440.0), (5120.0, 1440.0), (1080.0, 1920.0), (1920.0, 1200.0)] {
            let (k, dx, dy) = cadrage(w, h);
            assert!(dx >= -0.01 && dy >= -0.01 && 2576.0 * k <= w + 0.01 && 1449.0 * k <= h + 0.01, "{w}x{h}");
        }
        assert!(cadrage(1920.0, 1080.0).1.abs() < 1.0);
    }
}
