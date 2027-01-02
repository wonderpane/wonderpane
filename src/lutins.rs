// Les formes du Cerveau, la pluie et la neige en « lutins » : une seule planche d'images, calculée à la création de la cible, puis des
// centaines de copies teintées, tournées et mises à l'échelle, envoyées en un appel (ID2D1SpriteBatch).
// Direct2D n'a plus à découper chaque forme en triangles à chaque image : c'était l'essentiel du processeur.
use std::cell::RefCell;
use std::f32::consts::PI;

use windows::core::{Interface, Result};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows_numerics::{Matrix3x2, Vector2};

use crate::commun::{pt, rect};

/// Une étape de dégradé : position, couleur, opacité.
pub type Etape = (f32, [f32; 3], f32);

const LARGEUR: usize = 1024;
/// Rayon des halos sur la planche : ils sont flous, l'agrandissement ne se voit pas.
const RAYON: f32 = 64.0;
/// Disques et rouages : un exemplaire par demi-octave (1 à 128 pixels), pour garder un bord net d'un pixel.
const TAILLES: usize = 15;
const ROUAGE_MIN: usize = 4;
/// Traits : une épaisseur tous les huitièmes de pixel, quatre points par pixel en travers.
const EPAISSEURS: usize = 64;
const FIN: f32 = 4.0;
/// Taille maximale de la planche ; un anneau qui n'y tient plus est tracé corde à corde.
const OCTETS: usize = 8 << 20;
/// Deux ellipses dont les rapports d'axes diffèrent de moins de 5 % partagent la même image.
const RAPPORTS: f32 = 1.05;

#[cfg(test)]
thread_local! {
    /// Lutins envoyés, et anneaux tracés faute d'image, depuis la dernière remise à zéro.
    pub static COMPTE: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

/// Une image de la planche et le rectangle qu'elle couvre avant transformation (forme de rayon 1, trait de longueur 1).
#[derive(Clone, Copy, Default)]
pub struct Image {
    src: D2D_RECT_U,
    dest: D2D_RECT_F,
}

/// Un cercle ou une ellipse au repos : grand rayon et épaisseur en pixels, rapport du petit rayon au grand,
/// motif des tirets (vide : plein), symétrique autour du milieu de son premier tiret.
pub type Cercle = (f32, f32, f32, &'static [f32]);

/// L'image d'un cercle, au palier de rayon le plus proche ; au-delà de 64 pixels, un quart posé quatre fois en miroir.
struct Anneau {
    image: Image,
    quarts: usize,
    palier: i32,
    epaisseur: f32,
    rapport: f32,
    motif: &'static [f32],
}

/// Bout d'un trait : collé à la suite (ou caché), coupé net, arrondi.
#[derive(Clone, Copy, PartialEq)]
pub enum Bout {
    Colle,
    Franc,
    Rond,
}

#[repr(C)]
struct Lutin {
    dest: D2D_RECT_F,
    src: D2D_RECT_U,
    col: D2D1_COLOR_F,
    tr: Matrix3x2,
}

// ---------------------------------------------------------------- la planche, calculée en mémoire

/// Part d'un pixel, à la distance `d` de l'axe, couverte par un trait d'épaisseur `w`.
fn couverture(d: f32, w: f32) -> f32 {
    ((d + 0.5).min(w * 0.5) - (d - 0.5).max(-w * 0.5)).clamp(0.0, 1.0)
}

/// Distance du point `x` du motif au tiret le plus proche, le premier du motif suivant compris ; `k` : un pas du motif.
fn tiret(x: f32, motif: &[f32], k: f32) -> f32 {
    let (mut dx, mut de) = (motif.iter().sum::<f32>() * k - x, 0.0);
    for t in motif.chunks_exact(2) {
        dx = dx.min((de - x).max(x - de - t[0] * k).max(0.0));
        de += (t[0] + t[1]) * k;
    }
    dx
}

fn etape(etapes: &[Etape], u: f32) -> [f32; 4] {
    let (mut a, mut b) = (etapes[0], etapes[etapes.len() - 1]);
    for p in etapes.windows(2) {
        if (p[0].0..=p[1].0).contains(&u) {
            (a, b) = (p[0], p[1]);
        }
    }
    let k = ((u - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
    let m = |x: f32, y: f32| x + (y - x) * k;
    [m(a.1[0], b.1[0]), m(a.1[1], b.1[1]), m(a.1[2], b.1[2]), m(a.2, b.2)]
}

/// Part couverte d'un rouage de rayon `r` à 12 dents (le tracé de commun::gear), au point (x, y) en pixels.
fn dent(x: f32, y: f32, r: f32) -> f32 {
    let pas = PI / 6.0;
    let (rho, ang) = (x.hypot(y) / r, y.atan2(x).rem_euclid(pas));
    let q = (rho * ang.cos(), rho * ang.sin());
    let p = |r: f32, k: f32| (r * (k * pas).cos(), r * (k * pas).sin());
    let (mut d, mut dedans) = (f32::MAX, true);
    for j in -1..=1 {
        let j = j as f32;
        let s = [(0.80, j), (1.0, j + 0.12), (1.0, j + 0.42), (0.80, j + 0.54), (0.80, j + 1.0)];
        for c in s.windows(2) {
            let (a, b) = (p(c[0].0, c[0].1), p(c[1].0, c[1].1));
            let (vx, vy, wx, wy) = (b.0 - a.0, b.1 - a.1, q.0 - a.0, q.1 - a.1);
            let k = ((wx * vx + wy * vy) / (vx * vx + vy * vy)).clamp(0.0, 1.0);
            d = d.min((wx - k * vx).hypot(wy - k * vy));
            if (c[0].1 * pas..=c[1].1 * pas).contains(&ang) {
                dedans = vx * wy - vy * wx >= 0.0;
            }
        }
    }
    let bord = if dedans { d } else { -d };
    (bord.min(rho - 0.34) * r + 0.5).clamp(0.0, 1.0)
}

#[derive(Default)]
struct Planche {
    /// Largeur en points.
    large: usize,
    px: Vec<u8>,
    x: usize,
    y: usize,
    rangee: usize,
}

impl Planche {
    fn de(large: usize) -> Planche {
        Planche { large, ..Default::default() }
    }

    /// Range une image de `l` × `h` points ; `f` donne couleur et opacité au centre de chacun.
    fn image(&mut self, l: usize, h: usize, dest: D2D_RECT_F, f: impl Fn(f32, f32) -> [f32; 4]) -> Image {
        if self.x + l > self.large {
            (self.x, self.y, self.rangee) = (0, self.y + self.rangee, 0);
        }
        let (x0, y0) = (self.x, self.y);
        self.x += l + 1;
        self.rangee = self.rangee.max(h + 1);
        self.px.resize((self.y + self.rangee) * self.large * 4, 0);
        for y in 0..h {
            for x in 0..l {
                let c = f(x as f32 + 0.5, y as f32 + 0.5);
                let o = ((y0 + y) * self.large + x0 + x) * 4;
                for (k, v) in [c[2], c[1], c[0], 1.0].into_iter().enumerate() {
                    self.px[o + k] = (v * c[3] * 255.0 + 0.5) as u8;
                }
            }
        }
        Image { src: D2D_RECT_U { left: x0 as u32, top: y0 as u32, right: (x0 + l) as u32, bottom: (y0 + h) as u32 }, dest }
    }

    /// Une forme ronde de rayon `r` points, avec un point de marge ; `f` reçoit la position depuis le centre.
    fn ronde(&mut self, r: f32, f: impl Fn(f32, f32) -> [f32; 4]) -> Image {
        let c = r.ceil() + 1.0;
        let m = c / r;
        self.image(c as usize * 2, c as usize * 2, rect(-m, -m, m, m), |x, y| f(x - c, y - c))
    }

    fn halo(&mut self, etapes: &[Etape]) -> Image {
        self.ronde(RAYON, |x, y| match x.hypot(y) / RAYON {
            d if d < 1.0 => etape(etapes, d),
            _ => [0.0; 4],
        })
    }

    /// Les images des cercles, sans doublon ; les premiers lots servent d'abord. Rien pour ceux qui n'ont plus de place.
    fn anneaux(&mut self, lots: &[Vec<Cercle>]) -> Vec<Anneau> {
        let mut voulus: Vec<(i32, f32, f32, &'static [f32])> = Vec::new();
        for lot in lots {
            let debut = voulus.len();
            for &(r, w, q, motif) in lot {
                let k = palier(r);
                if !voulus.iter().any(|v| v.0 == k && v.3 == motif && ecart(v.1, w) < 1.1 && ecart(v.2, q) < RAPPORTS) {
                    voulus.push((k, w, q, motif));
                }
            }
            // Du plus petit au plus grand : des rangées bien remplies, et les petits, les plus partagés, ont toujours leur place.
            voulus[debut..].sort_by_key(|v| v.0);
        }
        let mut anneaux = Vec::with_capacity(voulus.len());
        for (palier, epaisseur, rapport, motif) in voulus {
            if let Some((image, quarts)) = self.anneau(rayon(palier), epaisseur, rapport, motif) {
                anneaux.push(Anneau { image, quarts, palier, epaisseur, rapport, motif });
            }
        }
        anneaux
    }

    /// Une ellipse de rayons `r` et `r * q`, entière ou en quart ; rien si la planche est pleine.
    /// Épaisseur `w` au bout du grand axe et, comme dans `tracer`, proportionnelle au rayon ailleurs ; bord d'un pixel partout.
    fn anneau(&mut self, r: f32, w: f32, q: f32, motif: &[f32]) -> Option<(Image, usize)> {
        let quarts = if r > 64.0 { 4 } else { 1 };
        // Deux points par pixel ; moins au-delà de 128 pixels, où les traits sont plus épais.
        let fin = (256.0 / r).clamp(1.0, 2.0);
        let demi = |r: f32| ((r + w * 0.5 + 0.5) * fin).ceil() + 1.0;
        let (mx, my) = (demi(r), demi(r * q));
        let (cx, cy) = if quarts == 4 { (0.0, 0.0) } else { (mx, my) };
        let (l, h) = ((cx + mx) as usize, (cy + my) as usize);
        let bas = if self.x + l > LARGEUR { self.y + self.rangee + h + 1 } else { self.y + self.rangee.max(h + 1) };
        if l > LARGEUR || bas * LARGEUR * 4 > OCTETS {
            return None;
        }
        // Un nombre entier de motifs, le même dans chaque quart.
        let (somme, n) = (motif.iter().sum::<f32>(), quarts as f32);
        let tour = 2.0 * PI * r / ((2.0 * PI * r / (somme * w) / n).round().max(1.0) * n);
        // Points de la planche pour un rayon.
        let (ex, ey) = (fin * r, fin * r * q);
        let image = self.image(l, h, rect(-cx / ex, -cy / ey, mx / ex, my / ey), |x, y| {
            // Sur le cercle de rayon 1, avant étirement.
            let (x, y) = ((x - cx) / ex, (y - cy) / ey);
            let rho = x.hypot(y);
            // Distance au contour, épaisseur et longueur d'arc, en pixels de l'ellipse.
            let d = (rho - 1.0) * rho * r / x.hypot(y / q);
            let ep = w * x.hypot(y * q) / rho;
            if d.abs() > ep * 0.5 + 0.5 {
                return [0.0; 4];
            }
            // Un milieu de tiret sur chaque axe : les quarts en miroir se raccordent.
            let dx = if motif.is_empty() {
                0.0
            } else {
                let pas = tour / somme;
                tiret((y.atan2(x).rem_euclid(2.0 * PI) * r + motif[0] * 0.5 * pas) % tour, motif, pas) * y.hypot(x * q) / rho
            };
            [1.0, 1.0, 1.0, couverture(dx.hypot(d), ep)]
        });
        Some((image, quarts))
    }

    /// Un trait d'épaisseur `w` dont la couleur suit un dégradé dans la longueur.
    fn barre(&mut self, w: f32, etapes: &[Etape]) -> Image {
        let n = ((w * 0.5 + 0.5) * FIN).ceil() + 1.0;
        self.image(128, n as usize * 2, rect(0.0, -n / FIN, 1.0, n / FIN), |x, y| {
            let mut c = etape(etapes, x / 128.0);
            c[3] *= couverture((y - n) / FIN, w);
            c
        })
    }

    /// Un trait uni d'épaisseur `w` et de longueur `long`, aux bouts francs. Quatre points par pixel dans les deux sens.
    fn goutte(&mut self, w: f32, long: f32) -> Image {
        let fin = FIN.min((self.large as f32 - 2.0) / (long + 1.0));
        let points = |l: f32, fin: f32| (((l + 1.0) * fin * 0.5).ceil() + 1.0) * 2.0;
        let (l, h) = (points(long, fin).min(self.large as f32), points(w, FIN));
        let m = l / fin / long * 0.5;
        self.image(l as usize, h as usize, rect(0.5 - m, -h * 0.5 / FIN, 0.5 + m, h * 0.5 / FIN), |x, y| {
            [1.0, 1.0, 1.0, couverture((x - l * 0.5) / fin, long) * couverture((y - h * 0.5) / FIN, w)]
        })
    }

    /// Un disque net de rayon `r` pixels, quatre points par pixel.
    fn flocon(&mut self, r: f32) -> Image {
        let c = ((r + 0.5) * FIN).ceil() + 1.0;
        let m = c / FIN / r;
        self.image(c as usize * 2, c as usize * 2, rect(-m, -m, m, m), |x, y| [1.0, 1.0, 1.0, (r + 0.5 - (x - c).hypot(y - c) / FIN).clamp(0.0, 1.0)])
    }

    unsafe fn bitmap(&self, rt: &ID2D1RenderTarget) -> Result<ID2D1Bitmap> {
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let taille = D2D_SIZE_U { width: self.large as u32, height: (self.px.len() / 4 / self.large) as u32 };
        rt.CreateBitmap(taille, Some(self.px.as_ptr().cast()), self.large as u32 * 4, &props)
    }
}

fn taille(k: usize) -> f32 {
    2f32.powf(k as f32 * 0.5)
}

/// Le plus petit exemplaire au moins aussi grand que la forme à dessiner.
fn rang(r: f32) -> usize {
    ((r.max(1.0).log2() * 2.0).ceil() as usize).min(TAILLES - 1)
}

/// Palier d'un rayon d'anneau : un quart d'octave.
fn palier(r: f32) -> i32 {
    (r.max(1.0).log2() * 4.0).round() as i32
}

fn rayon(palier: i32) -> f32 {
    2f32.powf(palier as f32 * 0.25)
}

/// Écart entre deux épaisseurs, dans un sens ou dans l'autre (1 : égales).
fn ecart(a: f32, b: f32) -> f32 {
    (a / b).max(b / a)
}

// ---------------------------------------------------------------- le dessin

pub struct Lutins {
    dc: ID2D1DeviceContext3,
    planche: ID2D1Bitmap,
    disques: [Image; TAILLES],
    rouages: [Image; TAILLES],
    traits: Image,
    /// Bandes de tirets : image, épaisseur et longueur en pixels.
    tirets: Vec<(Image, f32, f32)>,
    anneaux: Vec<Anneau>,
    pub halos: Vec<Image>,
    /// Avec l'épaisseur de création : l'échelle de l'écran peut changer ensuite (panorama).
    barres: Vec<(Image, f32)>,
    file: RefCell<Vec<Lutin>>,
    /// Lots gardés d'une image à l'autre, et nombre de lots déjà pris dans l'image en cours.
    lots: RefCell<(Vec<ID2D1SpriteBatch>, usize)>,
}

impl Lutins {
    /// `halos` : des dégradés ronds (vide : inutilisé). `barres` : des dégradés en longueur, avec leur épaisseur.
    /// `tirets` : l'épaisseur des lignes en tirets et leur motif (plein, vide…) en multiples d'elle.
    /// `cercles` : ce que `anneau` dessinera, le plus fréquent d'abord. `avec_rouages` : faux si aucun ne sera dessiné.
    pub unsafe fn creer(
        rt: &ID2D1RenderTarget,
        halos: &[Vec<Etape>],
        barres: &[(f32, Vec<Etape>)],
        tirets: &[(f32, &[f32])],
        cercles: &[Vec<Cercle>],
        avec_rouages: bool,
    ) -> Result<Lutins> {
        // D'abord : sans lui (Windows 10 d'avant 1607), inutile de calculer la planche.
        let dc = rt.cast()?;
        let blanc = |a: f32| [1.0, 1.0, 1.0, a];
        let mut p = Planche::de(LARGEUR);
        let halos = halos.iter().map(|e| if e.is_empty() { Image::default() } else { p.halo(e) }).collect();
        let barres = barres.iter().map(|(w, e)| (p.barre(*w, e), *w)).collect();
        let mut disques = [Image::default(); TAILLES];
        let mut rouages = [Image::default(); TAILLES];
        for k in 0..TAILLES {
            let r = taille(k);
            disques[k] = p.ronde(r, |x, y| blanc((r + 0.5 - x.hypot(y)).clamp(0.0, 1.0)));
            if avec_rouages && k >= ROUAGE_MIN {
                rouages[k] = p.ronde(r, |x, y| blanc(dent(x, y, r)));
            }
        }
        // Six points par épaisseur : trois pour le corps, trois pour un bout fondu sur un pixel.
        let demi = (EPAISSEURS as f32 / 16.0 + 0.5) * FIN + 1.0;
        let traits = p.image(EPAISSEURS * 6, demi as usize * 2, D2D_RECT_F::default(), |x, y| {
            let bout = [1.0, 1.0, 1.0, 0.75, 0.25, 0.0][x as usize % 6];
            blanc(bout * couverture((y - demi) / FIN, (x as usize / 6 + 1) as f32 / 8.0))
        });
        // Les bandes de tirets : un nombre entier de motifs, deux points par pixel ; un point y couvre `dest.right` pixels.
        let mut bandes = Vec::with_capacity(tirets.len());
        for &(w, motif) in tirets {
            let tour = motif.iter().sum::<f32>() * w;
            let long = (500.0 / tour).floor().max(1.0) * tour;
            let points = ((long * 2.0) as usize).clamp(1, LARGEUR);
            let m = ((w * 0.5 + 0.5) * 2.0).ceil() + 1.0;
            let image = p.image(points, m as usize * 2, rect(0.0, -m * 0.5, long / points as f32, m * 0.5), |x, y| {
                let dx = tiret((x * long / points as f32) % tour, motif, w);
                blanc(couverture(dx.hypot((y - m) * 0.5), w))
            });
            bandes.push((image, w, long));
        }
        let anneaux = p.anneaux(cercles);
        Ok(Lutins {
            dc,
            planche: p.bitmap(rt)?,
            disques,
            rouages,
            traits,
            tirets: bandes,
            anneaux,
            halos,
            barres,
            file: Default::default(),
            lots: Default::default(),
        })
    }

    /// Pluie et neige seulement, sur une planche de quelques dizaines de Ko : une `barre` unie d'épaisseur `w` par
    /// longueur, un disque dans `halos` par rayon.
    pub unsafe fn averse(rt: &ID2D1RenderTarget, w: f32, longueurs: &[f32], rayons: &[f32]) -> Result<Lutins> {
        let dc = rt.cast()?;
        let long = longueurs.iter().fold(1.0, |a: f32, b| a.max(*b));
        let mut p = Planche::de((((long + 1.0) * FIN).ceil() as usize + 4).min(LARGEUR));
        let barres = longueurs.iter().map(|l| (p.goutte(w, *l), w)).collect();
        let halos = rayons.iter().map(|r| p.flocon(*r)).collect();
        Ok(Lutins {
            dc,
            planche: p.bitmap(rt)?,
            disques: Default::default(),
            rouages: Default::default(),
            traits: Image::default(),
            tirets: Vec::new(),
            anneaux: Vec::new(),
            halos,
            barres,
            file: Default::default(),
            lots: Default::default(),
        })
    }

    /// Met une image en file ; sa couleur est multipliée par `col` (non prémultipliée).
    pub fn poser(&self, i: &Image, tr: Matrix3x2, col: D2D1_COLOR_F) {
        self.file.borrow_mut().push(Lutin { dest: i.dest, src: i.src, col: D2D1_COLOR_F { a: col.a.min(1.0), ..col }, tr });
    }

    pub fn disque(&self, p: Vector2, r: f32, col: D2D1_COLOR_F) {
        self.ellipse(p, r, r, col);
    }

    pub fn ellipse(&self, p: Vector2, rx: f32, ry: f32, col: D2D1_COLOR_F) {
        // Plus petit, un point tomberait entre deux pixels et clignoterait : élargi, et pâli d'autant.
        let (gx, gy) = (rx.max(0.7), ry.max(0.7));
        let col = D2D1_COLOR_F { a: col.a * (rx * ry) / (gx * gy), ..col };
        let (rx, ry) = (gx, gy);
        self.poser(&self.disques[rang(rx.max(ry))], Matrix3x2 { M11: rx, M12: 0.0, M21: 0.0, M22: ry, M31: p.X, M32: p.Y }, col);
    }

    /// `tr` porte la rotation, la position et le rayon `r`.
    pub fn rouage(&self, r: f32, tr: Matrix3x2, col: D2D1_COLOR_F) {
        self.poser(&self.rouages[rang(r).max(ROUAGE_MIN)], tr, col);
    }

    /// Trait en dégradé : la barre `n` donnée à la création, à l'épaisseur `w`.
    pub fn barre(&self, n: usize, a: Vector2, b: Vector2, w: f32, col: D2D1_COLOR_F) {
        let (i, creee) = &self.barres[n];
        let (dx, dy) = (b.X - a.X, b.Y - a.Y);
        let k = w / creee / dx.hypot(dy).max(1e-3);
        self.poser(i, Matrix3x2 { M11: dx, M12: dy, M21: -dy * k, M22: dx * k, M31: a.X, M32: a.Y }, col);
    }

    pub fn trait_(&self, a: Vector2, b: Vector2, w: f32, col: D2D1_COLOR_F, bouts: [Bout; 2]) {
        let (dx, dy) = (b.X - a.X, b.Y - a.Y);
        let long = dx.hypot(dy);
        if long < 1e-3 {
            return;
        }
        let (ux, uy) = (dx / long, dy / long);
        // L'épaisseur est arrondie au huitième de pixel ; l'opacité compense.
        let cran = ((w * 8.0).round() as usize).clamp(1, EPAISSEURS);
        let choisie = cran as f32 / 8.0;
        let ky = (w / choisie).max(1.0);
        let col = D2D1_COLOR_F { a: col.a * (w / choisie).min(1.0), ..col };
        let n = ((choisie * 0.5 + 0.5) * FIN).ceil() as u32 + 1;
        let (x, axe) = (self.traits.src.left + (cran as u32 - 1) * 6, (self.traits.src.top + self.traits.src.bottom) / 2);
        let bande = |x0: u32, x1: u32| Image {
            src: D2D_RECT_U { left: x + x0, top: axe - n, right: x + x1, bottom: axe + n },
            dest: rect(0.0, -(n as f32) / FIN, 1.0, n as f32 / FIN),
        };
        // De `de` à `vers`, en pixels le long du trait.
        let poser = |i: &Image, de: f32, vers: f32| {
            let (l, s) = (vers - de, (vers - de).signum() * ky);
            self.poser(i, Matrix3x2 { M11: ux * l, M12: uy * l, M21: -uy * s, M22: ux * s, M31: a.X + ux * de, M32: a.Y + uy * de }, col);
        };
        let mut lim = [0.0, long];
        for (k, bout) in bouts.into_iter().enumerate() {
            let sens = if k == 0 { -1.0 } else { 1.0 };
            if bout == Bout::Colle {
                continue;
            }
            if bout == Bout::Rond && w >= 2.0 {
                let mut d = self.disques[rang(w * 0.5)];
                d.src.left = (d.src.left + d.src.right) / 2;
                d.dest.left = 0.0;
                let r = w * 0.5 * sens;
                self.poser(&d, Matrix3x2 { M11: ux * r, M12: uy * r, M21: -uy * r, M22: ux * r, M31: a.X + ux * lim[k], M32: a.Y + uy * lim[k] }, col);
                continue;
            }
            // Trait fin : un demi-disque ne se distingue pas d'un bout droit de même surface.
            if bout == Bout::Rond {
                lim[k] += sens * w * PI / 8.0;
            }
            let fondu = (long * 0.5).min(0.5);
            poser(&bande(3, 5), lim[k] - sens * fondu, lim[k] + sens * fondu);
            lim[k] -= sens * fondu;
        }
        poser(&bande(1, 2), lim[0], lim[1]);
    }

    /// Ligne en tirets : la bande `n` donnée à la création.
    pub fn tirets(&self, n: usize, a: Vector2, b: Vector2, w: f32, col: D2D1_COLOR_F) {
        let (dx, dy) = (b.X - a.X, b.Y - a.Y);
        let long = dx.hypot(dy).max(1e-3);
        let (image, epaisseur, bande) = self.tirets[n];
        let k = w / epaisseur;
        let (ux, uy) = (dx / long * k, dy / long * k);
        let (long, mut fait) = (long / k, 0.0);
        while fait < long {
            let mut i = image;
            let pas = i.dest.right;
            let points = (((long - fait) / pas).ceil() as u32).min(i.src.right - i.src.left);
            i.src.right = i.src.left + points;
            i.dest.right = points as f32 * pas;
            self.poser(&i, Matrix3x2 { M11: ux, M12: uy, M21: -uy, M22: ux, M31: a.X + ux * fait, M32: a.Y + uy * fait }, col);
            fait += bande;
        }
    }

    /// Contour du cercle de rayon 1 transformé par `tr` ; épaisseur et motif (plein, vide…) comme Direct2D, avant transformation.
    /// `repos` : son grand rayon sans les effets passagers, pour qu'un cercle qui respire garde la même image.
    pub fn anneau(&self, mut tr: Matrix3x2, repos: f32, w: f32, col: D2D1_COLOR_F, motif: &[f32]) {
        let (k, large, q) = (palier(repos), w * repos, tr.M21.hypot(tr.M22) / tr.M11.hypot(tr.M12));
        let choix = self.anneaux.iter().filter(|a| a.palier == k && a.motif == motif && ecart(a.rapport, q) < RAPPORTS * 1.001);
        let Some(a) = choix.min_by(|a, b| ecart(a.epaisseur, large).total_cmp(&ecart(b.epaisseur, large))).filter(|a| ecart(a.epaisseur, large) < 1.35) else {
            return self.tracer(tr, w, col, motif);
        };
        // L'épaisseur est celle du palier, à peu de chose près ; l'opacité compense.
        let col = D2D1_COLOR_F { a: col.a * w * rayon(k) / a.epaisseur, ..col };
        for k in 0..a.quarts {
            self.poser(&a.image, tr, col);
            // Le quart voisin, en miroir sur un axe puis sur l'autre : les bords communs tombent exactement au même endroit.
            tr = if k % 2 == 0 { Matrix3x2 { M11: -tr.M11, M12: -tr.M12, ..tr } } else { Matrix3x2 { M21: -tr.M21, M22: -tr.M22, ..tr } };
        }
    }

    /// Le même contour, corde à corde : pour un cercle sans image sur la planche.
    fn tracer(&self, tr: Matrix3x2, w: f32, col: D2D1_COLOR_F, motif: &[f32]) {
        #[cfg(test)]
        COMPTE.set((COMPTE.get().0, COMPTE.get().1 + 1));
        let r = tr.M11.hypot(tr.M12).max(tr.M21.hypot(tr.M22));
        // Des cordes à moins d'un cinquième de pixel de l'arc.
        let pas = 2.0 * PI / (PI * (r / 0.4).sqrt()).ceil().clamp(12.0, 160.0);
        let point = |t: f32| {
            let (s, c) = t.sin_cos();
            // Épaisseur en travers du trait, donc le long du rayon.
            let ep = w * (tr.M11 * c + tr.M21 * s).hypot(tr.M12 * c + tr.M22 * s);
            (pt(tr.M11 * c + tr.M21 * s + tr.M31, tr.M12 * c + tr.M22 * s + tr.M32), ep)
        };
        let arc = |de: f32, vers: f32, bout: Bout| {
            let n = ((vers - de) / pas - 0.01).ceil().max(1.0) as usize;
            let mut a = point(de);
            for k in 1..=n {
                let b = point(de + (vers - de) * k as f32 / n as f32);
                let bouts = [if k == 1 { bout } else { Bout::Colle }, if k == n { bout } else { Bout::Colle }];
                self.trait_(a.0, b.0, a.1, col, bouts);
                a = b;
            }
        };
        if motif.is_empty() {
            return arc(0.0, 2.0 * PI, Bout::Colle);
        }
        let mut t = 0.0;
        for m in motif.chunks_exact(2).cycle() {
            if t >= 2.0 * PI {
                break;
            }
            arc(t, (t + m[0] * w).min(2.0 * PI), Bout::Rond);
            t += (m[0] + m[1]) * w;
        }
    }

    /// À appeler au début de chaque image : les lots de la précédente, terminée par EndDraw, resservent.
    pub fn debuter(&self) {
        self.lots.borrow_mut().1 = 0;
    }

    /// Dessine la file, dans l'ordre. À appeler avant toute forme dessinée directement par-dessus.
    pub unsafe fn vider(&self) {
        let mut file = self.file.borrow_mut();
        if file.is_empty() {
            return;
        }
        let l = file.as_ptr();
        let (lots, pris) = &mut *self.lots.borrow_mut();
        // Jamais deux fois le même lot dans une image : il sert encore tant qu'elle n'est pas terminée.
        if *pris == lots.len() {
            lots.extend(self.dc.CreateSpriteBatch());
        }
        if let Some(lot) = lots.get(*pris) {
            *pris += 1;
            lot.Clear();
            let (n, pas) = (file.len() as u32, size_of::<Lutin>() as u32);
            #[cfg(test)]
            COMPTE.set((COMPTE.get().0 + file.len(), COMPTE.get().1));
            if lot.AddSprites(n, &raw const (*l).dest, Some(&raw const (*l).src), Some(&raw const (*l).col), Some(&raw const (*l).tr), pas, pas, pas, pas).is_ok() {
                // Exigé par DrawSpriteBatch ; les bords des images sont déjà adoucis.
                self.dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                self.dc.DrawSpriteBatch(lot, 0, n, &self.planche, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_SPRITE_OPTIONS_CLAMP_TO_SOURCE_RECTANGLE);
                self.dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }
        }
        file.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Une image de la planche lue en adouci comme à l'écran, `x` et `y` avant transformation.
    fn lire(p: &Planche, i: &Image, x: f32, y: f32) -> f32 {
        let (l, h) = ((i.src.right - i.src.left) as usize, (i.src.bottom - i.src.top) as usize);
        let u = (x - i.dest.left) / (i.dest.right - i.dest.left) * l as f32;
        let v = (y - i.dest.top) / (i.dest.bottom - i.dest.top) * h as f32;
        if !(0.0..l as f32).contains(&u) || !(0.0..h as f32).contains(&v) {
            return 0.0;
        }
        let (u, v) = ((u - 0.5).max(0.0), (v - 0.5).max(0.0));
        let point = |dx: usize, dy: usize| {
            let (x, y) = (i.src.left as usize + (u as usize + dx).min(l - 1), i.src.top as usize + (v as usize + dy).min(h - 1));
            f32::from(p.px[(y * p.large + x) * 4 + 3]) / 255.0
        };
        let (ku, kv) = (u.fract(), v.fract());
        (point(0, 0) * (1.0 - ku) + point(1, 0) * ku) * (1.0 - kv) + (point(0, 1) * (1.0 - ku) + point(1, 1) * ku) * kv
    }

    /// Écart le plus grand, sur un pixel, entre une image posée et la part du pixel que la forme couvre vraiment.
    fn ecart_max(cote: i32, image: impl Fn(f32, f32) -> f32, dedans: impl Fn(f32, f32) -> bool) -> f32 {
        let mut pire = 0f32;
        for (x, y) in (-cote..cote).flat_map(|x| (-cote..cote).map(move |y| (x as f32, y as f32))) {
            let n = (0..256).filter(|k| dedans(x + ((k % 16) as f32 + 0.5) / 16.0, y + ((k / 16) as f32 + 0.5) / 16.0)).count();
            pire = pire.max((image(x + 0.5, y + 0.5) - n as f32 / 256.0).abs());
        }
        pire
    }

    /// Une goutte (épaisseur et pente de la pluie en 1080p) et un flocon, à l'échelle près de leur image, bougés d'une part de pixel.
    #[test]
    fn goutte_et_flocon_comme_traces() {
        let (w, l0, r0) = (1.7f32, 35.0f32, 3.0f32);
        let mut p = Planche::de(((l0 + 1.0) * FIN) as usize + 4);
        let (goutte, flocon) = (p.goutte(w, l0), p.flocon(r0));
        assert!(p.px.len() < 40_000);
        for (o, k) in [(0.0f32, 1.0f32), (0.3, 1.1), (0.5, 0.92), (0.8, 1.05)] {
            let (long, r) = (l0 * k, r0 * k);
            let n = 0.14f32.hypot(1.0);
            let (ux, uy) = (-0.14 / n, 1.0 / n);
            let le_long = |x: f32, y: f32| ((x - o) * ux + (y - o) * uy, (y - o) * ux - (x - o) * uy);
            let e = ecart_max(44, |x, y| { let (a, b) = le_long(x, y); lire(&p, &goutte, a / long, b) }, |x, y| { let (a, b) = le_long(x, y); (0.0..=long).contains(&a) && b.abs() <= w * 0.5 });
            assert!(e < 0.12, "goutte {o} {k} : {e}");
            let e = ecart_max(6, |x, y| lire(&p, &flocon, (x - o) / r, (y - o) / r), |x, y| (x - o).hypot(y - o) <= r);
            assert!(e < 0.12, "flocon {o} {k} : {e}");
        }
    }

    /// Un trait fin garde la même quantité de lumière partout, où que tombent les pixels de l'écran.
    #[test]
    fn ellipse_fine_reguliere() {
        for (r, w, q) in [(45.0f32, 0.5f32, 0.79f32), (100.0, 0.5, 0.72), (100.0, 0.5, 1.0), (190.0, 0.9, 0.72)] {
            let mut p = Planche::de(LARGEUR);
            let (i, _) = p.anneau(r, w, q, &[]).unwrap();
            let (l, h) = ((i.src.right - i.src.left) as usize, (i.src.bottom - i.src.top) as usize);
            // Points de la planche pour un rayon, puis lecture adoucie comme à l'écran, au point (x, y) en pixels.
            let ex = l as f32 / (i.dest.right - i.dest.left);
            let ey = h as f32 / (i.dest.bottom - i.dest.top);
            let lire = |x: f32, y: f32| {
                let (x, y) = (((x / r - i.dest.left) * ex - 0.5).max(0.0), ((y / (r * q) - i.dest.top) * ey - 0.5).max(0.0));
                let point = |dx: usize, dy: usize| p.px[((y as usize + dy).min(h - 1) * LARGEUR + (x as usize + dx).min(l - 1)) * 4 + 3] as f32 / 255.0;
                let (kx, ky) = (x.fract(), y.fract());
                (point(0, 0) * (1.0 - kx) + point(1, 0) * kx) * (1.0 - ky) + (point(0, 1) * (1.0 - kx) + point(1, 1) * kx) * ky
            };
            for angle in 0..=6 {
                let (s, c) = (angle as f32 * PI / 12.0).sin_cos();
                // En travers du trait, un pixel après l'autre, pour huit positions du trait entre deux pixels.
                let (nx, ny) = (c * q / (c * q).hypot(s), s / (c * q).hypot(s));
                let attendu = w * c.hypot(s * q);
                for o in 0..8 {
                    let somme: f32 = (-3..=3).map(|k| k as f32 + o as f32 / 8.0).map(|d| lire(r * c + nx * d, r * q * s + ny * d)).sum();
                    assert!((somme / attendu - 1.0).abs() < 0.22, "r {r} q {q} angle {angle} décalage {o} : {somme} pour {attendu}");
                }
            }
        }
    }
}
