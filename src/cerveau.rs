// Page « Cerveau » : graphe du coffre Obsidian. Code repris de la v4, rendu inchangé (+ style Horlogerie).
use std::f32::consts::PI;
use std::rc::Rc;

use windows::core::{Result, HRESULT};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_UNKNOWN};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
use windows_numerics::{Matrix3x2, Vector2};

use crate::commun;
use crate::creation;
use crate::lutins::{Bout, Cercle, Etape, Lutins};

pub const TRANSITION_DUR: f32 = 1.15;
const IDENTITY: Matrix3x2 = Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 };

pub const STYLES: [&str; 6] = [
    "Astrolabe céleste (méridiens & fuseaux)",
    "Cortex & synapses (dendrites & cascades)",
    "Bokeh & fils de rosée (diaphragmes & brise)",
    "Topographique (courbes de niveau nocturnes)",
    "Encre & feuille d'or (sumi-e minimaliste)",
    "Horlogerie (steampunk)",
];
pub const MIX_LABELS: [&str; 7] = [
    "Automatique (suit le style)",
    "Astrolabe céleste",
    "Cortex & synapses",
    "Bokeh & fils de rosée",
    "Topographique",
    "Encre & feuille d'or",
    "Horlogerie",
];
pub const SPEEDS: [f32; 4] = [0.5, 1.0, 1.7, 2.8];
const AMPS: [f32; 4] = [0.0, 0.5, 1.0, 1.8];
pub const FPSS: [u32; 4] = [10, 16, 24, 30];
pub const BRIGHTS: [f32; 5] = [1.0, 0.8, 0.6, 0.4, 0.25];
pub const SIZES: [f32; 3] = [0.7, 1.0, 1.4];
pub const TINTS: [[f32; 3]; 5] = [
    [0.0, 0.0, 0.0],
    [0.20, 0.35, 0.90],
    [0.95, 0.60, 0.15],
    [0.95, 0.30, 0.60],
    [0.20, 0.85, 0.50],
];
pub const ELEMS: [&str; 10] = [
    "Décor de gaz (nébuleuse)",
    "Liens (constellations / axones / fils)",
    "Impulsions (comètes / influx / lucioles)",
    "Poussière de fond (étoiles / spores / or)",
    "Particules de brume et bokeh",
    "Étoiles filantes",
    "Détails (aigrettes / dendrites / reflets)",
    "Profondeur (arrière-plan flou)",
    "Ornements des hubs (astrolabes / courbes)",
    "Vignettage",
];

#[derive(Clone, Copy, PartialEq)]
pub struct Cfg {
    pub style: usize,
    pub mix_nodes: usize,
    pub mix_links: usize,
    pub mix_pulses: usize,
    pub panorama: bool,
    pub auto_daynight: bool,
    pub cursor_react: bool,
    pub speed: usize,
    pub amp: usize,
    pub fps: usize,
    pub bright: usize,
    pub tint: usize,
    pub size: usize,
    pub elems: u32,
    pub screens: u32,
}

impl Cfg {
    pub const DEFAULT: Cfg = Cfg {
        style: 0,
        mix_nodes: 0,
        mix_links: 0,
        mix_pulses: 0,
        panorama: false,
        auto_daynight: false,
        cursor_react: false,
        speed: 1,
        amp: 1,
        fps: 1,
        bright: 0,
        tint: 0,
        size: 1,
        elems: 0x3FF & !(1 << 4),
        screens: u32::MAX,
    };
    fn on(&self, b: u32) -> bool {
        self.elems & (1 << b) != 0
    }
    fn nodes_style(&self) -> usize {
        if self.mix_nodes == 0 { self.style } else { (self.mix_nodes - 1).min(5) }
    }
    fn links_style(&self) -> usize {
        if self.mix_links == 0 { self.style } else { (self.mix_links - 1).min(5) }
    }
    fn pulses_style(&self) -> usize {
        if self.mix_pulses == 0 { self.style } else { (self.mix_pulses - 1).min(5) }
    }
}

pub fn apply_style_preset(c: &mut Cfg, style: usize) {
    preset(c, style);
    // Avec un décor en image, les fonds dessinés (poussière, bokeh, météores, profondeur) ne servent plus.
    let decor = commun::racine().join("images").join("themes").join(commun::THEMES[c.style].0);
    if ["png", "jpg", "jpeg", "webp"].iter().any(|e| decor.join(format!("cerveau.{e}")).is_file()) {
        c.elems &= !(1 << 3 | 1 << 4 | 1 << 5 | 1 << 7);
    }
}

/// Le style qui va avec un thème, et sans les fonds dessinés si ce thème a son image.
pub fn suivre_theme(c: &mut Cfg, t: &crate::themes::Theme) {
    if t.neutre {
        // Points lumineux et liens fins, sans aigrettes ni anneaux ; les couleurs viennent de `Graph::suivre_theme`.
        preset(c, 0);
        c.speed = 0;
        // Ni nébuleuse : elle garderait les couleurs des groupes de notes.
        c.elems &= !(1 << 0 | 1 << 6 | 1 << 8);
    } else {
        apply_style_preset(c, t.style);
    }
    if t.image("cerveau").is_some() {
        c.elems &= !(1 << 3 | 1 << 4 | 1 << 5 | 1 << 7);
    }
}

fn preset(c: &mut Cfg, style: usize) {
    c.style = style.min(5);
    c.mix_nodes = 0;
    c.mix_links = 0;
    c.mix_pulses = 0;
    match c.style {
        0 => {
            c.speed = 1;
            c.amp = 1;
            c.size = 1;
            c.tint = 0;
            c.elems = 0x3FF & !(1 << 4);
        }
        1 => {
            c.speed = 1;
            c.amp = 2;
            c.size = 1;
            c.tint = 0;
            c.elems = 0x3FF & !(1 << 5);
        }
        2 => {
            c.speed = 0;
            c.amp = 2;
            c.size = 2;
            c.tint = 0;
            c.elems = 0x3FF & !(1 << 5);
        }
        3 => {
            c.speed = 0;
            c.amp = 1;
            c.size = 1;
            c.tint = 0;
            c.elems = 0x3FF & !(1 << 4) & !(1 << 5);
        }
        5 => {
            c.speed = 0;
            c.amp = 1;
            c.size = 1;
            c.tint = 0;
            c.elems = 0x3FF & !(1 << 3) & !(1 << 4) & !(1 << 5) & !(1 << 7);
        }
        _ => {
            c.speed = 0;
            c.amp = 1;
            c.size = 1;
            c.tint = 0;
            c.elems = 0x3FF & !(1 << 4) & !(1 << 5);
        }
    }
}

// ---------------------------------------------------------------- données

#[derive(Clone)]
pub struct Node {
    x: f32,
    y: f32,
    r: f32,
    /// Couleur montrée, et celle du groupe de notes.
    c: [f32; 3],
    groupe: [f32; 3],
    hub: bool,
    ph: f32,
}

#[derive(Clone)]
pub struct Graph {
    w: f32,
    h: f32,
    pub nodes: Vec<Node>,
    pub edges: Vec<(usize, usize)>,
    adj: Vec<Vec<usize>>,
}

pub fn parse(s: &str) -> Graph {
    let tok: Vec<&str> = s.split_ascii_whitespace().collect();
    let mut p = 0usize;
    let mut nx = || {
        let v: f32 = tok[p].parse().unwrap_or(0.0);
        p += 1;
        v
    };
    let w = nx();
    let h = nx();
    let n = nx() as usize;
    let m = nx() as usize;
    let mut nodes = Vec::with_capacity(n);
    for i in 0..n {
        let x = nx();
        let y = nx();
        let r = nx();
        let c = [nx() / 255.0, nx() / 255.0, nx() / 255.0];
        let hub = nx() > 0.5;
        nodes.push(Node { x, y, r: r * 1.5, c, groupe: c, hub, ph: i as f32 * 1.713 });
    }
    let mut edges = Vec::with_capacity(m);
    let mut adj = vec![Vec::new(); n];
    for _ in 0..m {
        let a = nx() as usize;
        let b = nx() as usize;
        edges.push((a, b));
        adj[a].push(b);
        adj[b].push(a);
    }
    let mut g = Graph { w, h, nodes, edges, adj };
    g.suivre_theme();
    g
}

impl Graph {
    /// Un thème créé donne aussi ses couleurs au graphe.
    pub fn suivre_theme(&mut self) {
        let t = commun::courant();
        self.accorder(t.neutre.then_some(t.couleurs));
    }

    /// Aux couleurs d'un thème (titre, texte, texte doux, bordure), une par groupe de notes ; None : celles des groupes.
    fn accorder(&mut self, couleurs: Option<[u32; 5]>) {
        let mut groupes: Vec<[f32; 3]> = Vec::new();
        for n in &mut self.nodes {
            let rang = groupes.iter().position(|&g| g == n.groupe).unwrap_or_else(|| {
                groupes.push(n.groupe);
                groupes.len() - 1
            });
            n.c = couleurs.map_or(n.groupe, |c| [16, 8, 0].map(|d| (c[[0, 3, 2, 1][rang % 4]] >> d & 255) as f32 / 255.0));
        }
    }
}

fn rnd(s: &mut u32) -> u32 {
    let mut x = *s;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *s = x;
    x
}

fn rndf(s: &mut u32) -> f32 {
    (rnd(s) >> 8) as f32 / 16777216.0
}

// ---------------------------------------------------------------- palettes & structures visuelles

const IVORY: [f32; 3] = [1.0, 0.965, 0.925];
const BIO_TINT: [f32; 3] = [0.74, 0.97, 0.94];
const CHAMPAGNE: [f32; 3] = [1.0, 0.915, 0.79];
const ROSE_FRINGE: [f32; 3] = [1.0, 0.68, 0.80];
const OPAL_FRINGE: [f32; 3] = [0.68, 0.92, 1.0];
const GOLD_LEAF: [f32; 3] = [0.91, 0.78, 0.50];
const INK_WARM: [f32; 3] = [0.14, 0.12, 0.11];
const TOPO_LINE: [f32; 3] = [0.66, 0.78, 0.74];
const BRASS: [f32; 3] = [0.72, 0.56, 0.32];
const BRASS_LIGHT: [f32; 3] = [0.95, 0.83, 0.58];
const BRASS_DARK: [f32; 3] = [0.42, 0.30, 0.17];
const EMBER: [f32; 3] = [1.0, 0.66, 0.26];

const BOKEH_ASTRO: [[f32; 3]; 3] = [[0.72, 0.84, 1.00], [0.76, 0.66, 0.98], [0.98, 0.82, 0.64]];
const BOKEH_BIO: [[f32; 3]; 3] = [[0.45, 0.92, 0.84], [0.52, 0.76, 0.96], [0.74, 0.62, 0.96]];
const BOKEH_LENS: [[f32; 3]; 4] = [
    [1.00, 0.86, 0.66],
    [0.98, 0.72, 0.78],
    [0.74, 0.86, 0.98],
    [0.94, 0.80, 0.96],
];

#[derive(Clone, Copy)]
struct Dendrite {
    ang: f32,
    len: f32,
    curve: f32,
    fork: f32,
}

#[derive(Clone, Copy)]
struct Ripple {
    node: usize,
    age: f32,
    dur: f32,
}

#[derive(Clone, Copy)]
struct FallingDrop {
    x: f32,
    y: f32,
    vy: f32,
    age: f32,
    dur: f32,
    c: [f32; 3],
}

#[derive(Clone, Copy)]
struct BurstPulse {
    a: usize,
    b: usize,
    u: f32,
    spd: f32,
}

pub struct Target {
    pub rt: ID2D1RenderTarget,
    gear: ID2D1PathGeometry,
    /// L'image du thème, à charger (None) ou absente (Some(None)). Rendue une fois `fond` composé, sauf si le panorama peut changer.
    decor: std::cell::RefCell<Option<Option<ID2D1Bitmap>>>,
    /// Dégradé et décor en une seule image, avec le cadre et le style qu'elle montre.
    fond: std::cell::RefCell<Option<(ID2D1Bitmap, CleFond)>>,
    bg: [ID2D1RadialGradientBrush; 6],
    vig: ID2D1RadialGradientBrush,
    bokeh_astro: [ID2D1RadialGradientBrush; 3],
    bokeh_bio: [ID2D1RadialGradientBrush; 3],
    bokeh_lens: [ID2D1RadialGradientBrush; 4],
    /// Tout ce qui bouge par centaines (nœuds, liens, impulsions), dessiné par lots.
    formes: std::cell::RefCell<Formes>,
    heptagon: ID2D1PathGeometry,
    solid: ID2D1SolidColorBrush,
    back: Option<ID2D1Bitmap>,
}

/// La planche ne porte que ce que le style dessine : elle est refaite quand sa clé change.
struct Formes {
    lutins: Lutins,
    /// Rang de la couleur de chaque nœud : ses halos se suivent dans `lutins.halos`, à partir de HALOS_COMMUNS.
    teintes: Vec<usize>,
    cle: Cle,
}

/// Cadre du décor (gauche, haut, largeur, hauteur) et style.
type CleFond = ([f32; 4], usize);

/// Styles des nœuds et des impulsions, taille des nœuds, échelle de l'écran.
type Cle = (usize, usize, usize, f32);

fn cle(app: &Sim, rs: f32) -> Cle {
    (app.cfg.nodes_style(), app.cfg.pulses_style(), app.cfg.size, rs)
}

/// Rangs dans `Lutins::halos` : les quatre diaphragmes, les deux franges, puis cinq halos par couleur de nœud.
const FRANGE_CHAUDE: usize = 4;
const FRANGE_FROIDE: usize = 5;
const HALOS_COMMUNS: usize = 6;
const ETOILE: usize = 0;
const SOMA: usize = 1;
const LENTILLE: usize = 2;
const FUSEAU: usize = 3;
const HALO: usize = 4;
const HALOS_PAR_COULEUR: usize = 5;
/// Rangs dans `Lutins::barres`. Un lien fondu : deux moitiés blanches, teintées de la couleur de leur nœud.
const LIEN: usize = 0;
const LIEN_HUB: usize = 1;
const TRAINEE: usize = 2;
const TRAINEE_OR: usize = 3;
/// Rangs des bandes de tirets : liens topographiques, méridiens de l'astrolabe.
const BANDE_TOPO: usize = 0;
const BANDE_ASTRO: usize = 1;
/// Motifs des tirets (plein, vide…), en multiples de l'épaisseur.
const TIRETS_ASTRO: [f32; 4] = [6.5, 4.0, 1.4, 4.0];
const TIRETS_TOPO: [f32; 2] = [10.0, 5.5];

struct Pulse {
    a: usize,
    b: usize,
    u: f32,
}

struct Meteor {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    age: f32,
    dur: f32,
}

/// Ce qu'un écran montre : sa taille et, en panorama, le rectangle du groupe d'écrans voisins.
pub struct View {
    pub rc: RECT,
    pub w: u32,
    pub h: u32,
    pub pano: Option<(f32, f32, f32, f32)>,
}

/// Une animation. Les écrans aux réglages de mouvement identiques partagent la même.
pub struct Sim {
    pub cfg: Cfg,
    pub vt: f32,
    pub fade: f32,
    pub day_hour: f32,
    cursor_desk: Option<Vector2>,
    neb: Rc<Vec<u8>>,
    pub g: Rc<Graph>,
    pulses: Vec<Pulse>,
    burst_pulses: Vec<BurstPulse>,
    ripples: Vec<Ripple>,
    drops: Vec<FallingDrop>,
    next_drop: f32,
    dendrites: Vec<Vec<Dendrite>>,
    meteors: Vec<Meteor>,
    next_meteor: f32,
    energy: Vec<f32>,
    hub_cooldown: Vec<f32>,
    pos: Vec<Vector2>,
    stars: Vec<[f32; 4]>,
    bokeh: Vec<[f32; 5]>,
    rng: u32,
}

impl Sim {
    pub fn new(cfg: Cfg, g: Rc<Graph>, neb: Rc<Vec<u8>>) -> Sim {
        let n = g.nodes.len();
        let mut rng = 0x9E3779B9u32;
        let mut pulses = Vec::new();
        for _ in 0..(if g.edges.is_empty() { 0 } else { 18 }) {
            let (a, b) = g.edges[(rnd(&mut rng) as usize) % g.edges.len()];
            pulses.push(Pulse { a, b, u: rndf(&mut rng) });
        }
        let stars = (0..150).map(|_| [rndf(&mut rng), rndf(&mut rng), rndf(&mut rng), rndf(&mut rng)]).collect();
        let bokeh = (0..36)
            .map(|_| [rndf(&mut rng), rndf(&mut rng), rndf(&mut rng), 0.4 + rndf(&mut rng), rndf(&mut rng)])
            .collect();
        let dendrites = build_dendrites(&g, &mut rng);
        Sim {
            cfg,
            vt: 0.0,
            fade: 0.0,
            day_hour: 12.0,
            cursor_desk: None,
            neb,
            g,
            pulses,
            burst_pulses: Vec::with_capacity(24),
            ripples: Vec::with_capacity(28),
            drops: Vec::with_capacity(16),
            next_drop: 1.5,
            dendrites,
            meteors: Vec::new(),
            next_meteor: 20.0,
            energy: vec![0.0; n],
            hub_cooldown: vec![0.0; n],
            pos: vec![Vector2::new(0.0, 0.0); n],
            stars,
            bokeh,
            rng,
        }
    }

    pub unsafe fn step(&mut self, dt_real: f32) {
        let dt = dt_real * SPEEDS[self.cfg.speed];
        self.vt += dt;
        let t = self.vt;
        update(self, t, dt);
    }
}

fn build_dendrites(g: &Graph, rng: &mut u32) -> Vec<Vec<Dendrite>> {
    let mut out = Vec::with_capacity(g.nodes.len());
    for nd in &g.nodes {
        let cnt = if nd.hub { 8 } else { 5 };
        let mut branches = Vec::with_capacity(cnt);
        let base_a = rndf(rng) * 2.0 * PI;
        for k in 0..cnt {
            let ang = base_a + (k as f32 / cnt as f32) * 2.0 * PI + (rndf(rng) - 0.5) * 0.45;
            let len = (if nd.hub { 2.7 } else { 2.3 }) + rndf(rng) * 1.35;
            let curve = (rndf(rng) - 0.5) * 0.55;
            let fork = 0.34 + rndf(rng) * 0.28;
            branches.push(Dendrite { ang, len, curve, fork });
        }
        out.push(branches);
    }
    out
}
// ---------------------------------------------------------------- Direct2D

fn mix_col(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k]
}

fn col(c: [f32; 3], a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c[0], g: c[1], b: c[2], a }
}

fn el(p: Vector2, r: f32) -> D2D1_ELLIPSE {
    D2D1_ELLIPSE { point: p, radiusX: r, radiusY: r }
}

fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: l, top: t, right: r, bottom: b }
}

fn mat_xform(p: Vector2, ang: f32, sx: f32, sy: f32) -> Matrix3x2 {
    let (s, c) = ang.sin_cos();
    Matrix3x2 { M11: c * sx, M12: s * sx, M21: -s * sy, M22: c * sy, M31: p.X, M32: p.Y }
}

fn bezier(p0: Vector2, c1: Vector2, c2: Vector2, p3: Vector2, u: f32) -> Vector2 {
    let v = 1.0 - u;
    let (v2, u2) = (v * v, u * u);
    let (w0, w1, w2, w3) = (v2 * v, 3.0 * v2 * u, 3.0 * v * u2, u2 * u);
    Vector2::new(
        w0 * p0.X + w1 * c1.X + w2 * c2.X + w3 * p3.X,
        w0 * p0.Y + w1 * c1.Y + w2 * c2.Y + w3 * p3.Y,
    )
}

fn axon_ctrl(pa: Vector2, pb: Vector2, idx: usize, t: f32) -> (Vector2, Vector2, Vector2) {
    let (dx, dy) = (pb.X - pa.X, pb.Y - pa.Y);
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    let (nx, ny) = (-dy / len, dx / len);
    let ph = idx as f32 * 2.399;
    let sign = if idx % 2 == 0 { 1.0 } else { -1.0 };
    let sway = (len * 0.14).min(68.0) * sign;
    let w1 = sway * (0.85 + 0.25 * (t * 0.32 + ph).sin());
    let w2 = -sway * 0.75 * (0.85 + 0.25 * (t * 0.27 + ph * 1.3).cos());
    let c1 = Vector2::new(pa.X + dx * 0.33 + nx * w1, pa.Y + dy * 0.33 + ny * w1);
    let c2 = Vector2::new(pa.X + dx * 0.67 + nx * w2, pa.Y + dy * 0.67 + ny * w2);
    (c1, c2, Vector2::new(nx, ny))
}

fn catenary_pt(pa: Vector2, pb: Vector2, sag: f32, sway_x: f32, u: f32) -> Vector2 {
    let dip = 4.0 * u * (1.0 - u);
    Vector2::new(pa.X + (pb.X - pa.X) * u + sway_x * dip, pa.Y + (pb.Y - pa.Y) * u + sag * dip)
}

// Vague de vent commune pour les fils de rosée
fn wind_at(mid_x: f32, t: f32, rs: f32) -> f32 {
    let wave = (t * 0.42 - mid_x * 0.0014).sin();
    let gust = 0.55 + 0.45 * (t * 0.13).cos();
    (11.0 * wave * gust) * rs
}

unsafe fn degrade(rt: &ID2D1RenderTarget, stops: &[(f32, [f32; 3], f32)]) -> Result<ID2D1GradientStopCollection> {
    let gs: Vec<D2D1_GRADIENT_STOP> =
        stops.iter().map(|&(p, c, a)| D2D1_GRADIENT_STOP { position: p, color: col(c, a) }).collect();
    rt.CreateGradientStopCollection(&gs, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
}

unsafe fn radial(
    rt: &ID2D1RenderTarget,
    center: Vector2,
    rx: f32,
    ry: f32,
    stops: &[(f32, [f32; 3], f32)],
) -> Result<ID2D1RadialGradientBrush> {
    let coll = degrade(rt, stops)?;
    let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
        center,
        gradientOriginOffset: Vector2::new(0.0, 0.0),
        radiusX: rx,
        radiusY: ry,
    };
    rt.CreateRadialGradientBrush(&props, None, &coll)
}

unsafe fn make_soft_heptagon(factory: &ID2D1Factory) -> Result<ID2D1PathGeometry> {
    let geo = factory.CreatePathGeometry()?;
    let sink = geo.Open()?;
    const SIDES: usize = 7;
    let mut pts = [Vector2::new(0.0, 0.0); SIDES];
    for (k, pt) in pts.iter_mut().enumerate() {
        let a = k as f32 * 2.0 * PI / SIDES as f32 - PI * 0.5;
        *pt = Vector2::new(a.cos(), a.sin());
    }
    sink.BeginFigure(pts[0], D2D1_FIGURE_BEGIN_FILLED);
    sink.AddLines(&pts[1..]);
    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
    sink.Close()?;
    Ok(geo)
}

fn lentille(c: [f32; 3]) -> Vec<Etape> {
    vec![(0.0, c, 0.03), (0.74, c, 0.08), (0.92, c, 0.20), (1.0, c, 0.0)]
}

/// Courbe de niveau `lv` d'un nœud de rayon `base` : rayon moyen, étirement en largeur, épaisseur en pixels.
fn courbe(base: f32, lv: usize, rs: f32) -> (f32, f32, f32) {
    let lv = lv as f32;
    (base * (1.7 + lv * 1.45), 1.16 + 0.06 * (lv * 1.3).sin(), if lv == 0.0 { 1.35 } else { 0.85 } * rs)
}

/// Les cercles que `render` dessinera, au repos (ni énergie, ni respiration) : mêmes rayons, mêmes épaisseurs.
/// Un oubli ne se voit pas, le cercle est alors tracé corde à corde, mais il coûte.
/// D'abord ceux de chaque image, puis les ondes, plus rares.
fn cercles(app: &Sim, rs: f32) -> [Vec<Cercle>; 2] {
    let mut v: Vec<Cercle> = Vec::new();
    let (nodes_st, rn) = (app.cfg.nodes_style(), rs * SIZES[app.cfg.size]);
    let (mut petit, mut grand) = (f32::MAX, 0f32);
    for (i, nd) in app.g.nodes.iter().enumerate() {
        let base = nd.r * rn;
        (petit, grand) = (petit.min(base), grand.max(base));
        match nodes_st {
            0 if nd.hub => v.extend([
                (base * 2.25, (0.85 * rs).max(0.6), 1.0, &[] as &[f32]),
                (base * 3.15, (1.15 * rs).max(0.75), 1.0, &TIRETS_ASTRO),
                (base * 4.05, (0.85 * rs).max(0.6), 1.0, &TIRETS_ASTRO),
            ]),
            1 if nd.hub => {
                let r = base * 2.35 * 1.45;
                v.push((r * 1.14, (1.1 * rs / r.max(1.0)).max(0.012) * r * 1.14, 0.90 / 1.14, &[]));
            }
            3 => {
                let niveaux = if nd.hub { 5 } else if i % 3 == 0 { 3 } else { 0 };
                for lv in 0..niveaux {
                    let (r, large, w) = courbe(base, lv, rs);
                    v.push((r * large, (w / r.max(1.0)).max(0.008) * r * large, 0.88 / large, if lv % 2 == 1 { &TIRETS_TOPO } else { &[] }));
                }
                if nd.hub {
                    v.push((base * 0.85 * 2.1, (1.1 * rs).max(0.7), 1.0, &[]));
                }
            }
            4 => {
                let r = base * if nd.hub { 1.55 } else { 1.05 };
                v.push((r * 1.22, (if nd.hub { 1.6 } else { 1.0 } * rs).max(0.7), 1.0, &[]));
                if nd.hub {
                    v.push((r * 2.25, (0.9 * rs / (r * 2.2).max(1.0)).max(0.01) * r * 2.25, 2.15 / 2.25, &TIRETS_ASTRO));
                }
            }
            5 if nd.hub => v.push((base * 2.5 * 1.6, (1.2 * rs).max(0.8), 1.0, &TIRETS_ASTRO)),
            _ => {}
        }
    }
    if app.cfg.pulses_style() == 3 {
        v.push((5.2 * rs, (1.1 * rs).max(0.7), 1.0, &[]));
    }
    // Les ondes grandissent d'un palier à l'autre : tous ceux qu'elles traversent.
    let (mut ondes, mut r) = (Vec::new(), petit * 1.5);
    while r < grand * 6.3 * 1.1 {
        ondes.push((r, (1.1 * rs).max(0.6), 1.0, &[] as &[f32]));
        r *= 2f32.powf(0.25);
    }
    [v, ondes]
}

unsafe fn formes(app: &Sim, rt: &ID2D1RenderTarget, rs: f32) -> Result<Formes> {
    let (nodes_st, pulses_st) = (app.cfg.nodes_style(), app.cfg.pulses_style());
    let frange = |c: [f32; 3]| vec![(0.0, c, 0.05), (0.84, c, 0.24), (0.96, c, 0.10), (1.0, c, 0.0)];
    let mut halos: Vec<Vec<Etape>> = BOKEH_LENS.iter().map(|&c| lentille(c)).collect();
    halos.extend([frange(ROSE_FRINGE), frange(OPAL_FRINGE)]);
    // Les nœuds d'une même couleur partagent leurs halos.
    let mut couleurs: Vec<[f32; 3]> = Vec::new();
    let mut teintes = Vec::with_capacity(app.g.nodes.len());
    for nd in &app.g.nodes {
        if let Some(k) = couleurs.iter().position(|&c| c == nd.c) {
            teintes.push(k);
            continue;
        }
        teintes.push(couleurs.len());
        couleurs.push(nd.c);
        let pastel = mix_col(nd.c, IVORY, 0.40);
        let bio = mix_col(nd.c, BIO_TINT, 0.34);
        let warm = mix_col(nd.c, CHAMPAGNE, 0.42);
        let si = |utile: bool, e: Vec<Etape>| if utile { e } else { Vec::new() };
        halos.extend([
            vec![(0.0, IVORY, 0.96), (0.18, pastel, 0.72), (0.48, nd.c, 0.24), (1.0, nd.c, 0.0)],
            si(nodes_st == 1 || pulses_st == 1, vec![(0.0, IVORY, 0.75), (0.30, bio, 0.42), (0.72, bio, 0.26), (0.90, nd.c, 0.12), (1.0, nd.c, 0.0)]),
            si(nodes_st == 2, vec![(0.0, warm, 0.18), (0.64, warm, 0.26), (0.88, IVORY, 0.62), (0.96, warm, 0.30), (1.0, warm, 0.0)]),
            si(nodes_st == 0, vec![(0.0, IVORY, 0.85), (0.35, pastel, 0.40), (1.0, pastel, 0.0)]),
            vec![(0.0, pastel, 0.28), (0.48, nd.c, 0.09), (1.0, nd.c, 0.0)],
        ]);
    }

    // Les épaisseurs suivent l'échelle de l'écran ; si elle change ensuite, les images sont mises à l'échelle.
    let blanc = [1.0, 1.0, 1.0];
    let barres = [
        ((1.3 * rs).max(0.8), vec![(0.0, blanc, 1.0), (0.56, blanc, 0.045 / 0.23), (1.0, blanc, 0.018 / 0.23)]),
        ((1.3 * rs).max(0.8), vec![(0.0, blanc, 1.0), (0.56, blanc, 0.045 / 0.34), (1.0, blanc, 0.018 / 0.34)]),
        ((2.3 * rs).max(1.1), vec![(0.0, IVORY, 0.0), (0.55, CHAMPAGNE, 0.22), (1.0, IVORY, 0.72)]),
        ((2.2 * rs).max(1.0), vec![(0.0, GOLD_LEAF, 0.0), (0.55, GOLD_LEAF, 0.48), (1.0, IVORY, 0.85)]),
    ];
    let tirets: [(f32, &[f32]); 2] = [((0.95 * rs).max(0.6), &TIRETS_TOPO), ((0.75 * rs).max(0.5), &TIRETS_ASTRO)];
    let lutins = Lutins::creer(rt, &halos, &barres, &tirets, &cercles(app, rs), nodes_st == 5)?;
    Ok(Formes { lutins, teintes, cle: cle(app, rs) })
}

pub unsafe fn create_target(app: &Sim, factory: &ID2D1Factory, hwnd: HWND, scr: &View) -> Result<Target> {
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
        pixelSize: D2D_SIZE_U { width: scr.w, height: scr.h },
        presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY,
    };
    let rt = crate::commun::cible_rendu_avec(factory, &rtp, &hp)?;
    rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

    let (wf, hf) = (scr.w as f32, scr.h as f32);
    let z = Vector2::new(0.0, 0.0);
    let black = [0.0, 0.0, 0.0];
    let ctr = Vector2::new(wf * 0.5, hf * 0.5);

    let bg = [
        // 0 : Astrolabe céleste
        radial(&rt, ctr, wf * 0.78, hf * 0.95, &[(0.0, [0.044, 0.070, 0.138], 1.0), (1.0, [0.010, 0.016, 0.034], 1.0)])?,
        // 1 : Cortex & synapses
        radial(&rt, ctr, wf * 0.80, hf * 0.95, &[(0.0, [0.022, 0.074, 0.096], 1.0), (1.0, [0.007, 0.020, 0.030], 1.0)])?,
        // 2 : Bokeh & rosée
        radial(&rt, ctr, wf * 0.78, hf * 0.95, &[(0.0, [0.076, 0.046, 0.084], 1.0), (1.0, [0.018, 0.012, 0.024], 1.0)])?,
        // 3 : Topographique nocturne (ardoise minérale)
        radial(&rt, ctr, wf * 0.82, hf * 0.95, &[(0.0, [0.036, 0.056, 0.062], 1.0), (1.0, [0.010, 0.016, 0.020], 1.0)])?,
        // 4 : Encre & feuille d'or (sumi-e anthracite chaud)
        radial(&rt, ctr, wf * 0.80, hf * 0.95, &[(0.0, [0.088, 0.074, 0.062], 1.0), (1.0, [0.028, 0.024, 0.021], 1.0)])?,
        // 5 : Horlogerie (bronze sombre)
        radial(&rt, ctr, wf * 0.80, hf * 0.95, &[(0.0, [0.070, 0.060, 0.062], 1.0), (1.0, [0.016, 0.018, 0.028], 1.0)])?,
    ];
    let vig = radial(
        &rt,
        ctr,
        wf * 0.72,
        hf * 0.82,
        &[(0.0, black, 0.0), (0.58, black, 0.0), (0.85, black, 0.34), (1.0, black, 0.74)],
    )?;

    let bokeh_astro = [
        radial(&rt, z, 100.0, 100.0, &[(0.0, BOKEH_ASTRO[0], 0.10), (0.65, BOKEH_ASTRO[0], 0.04), (1.0, BOKEH_ASTRO[0], 0.0)])?,
        radial(&rt, z, 100.0, 100.0, &[(0.0, BOKEH_ASTRO[1], 0.10), (0.65, BOKEH_ASTRO[1], 0.04), (1.0, BOKEH_ASTRO[1], 0.0)])?,
        radial(&rt, z, 100.0, 100.0, &[(0.0, BOKEH_ASTRO[2], 0.10), (0.65, BOKEH_ASTRO[2], 0.04), (1.0, BOKEH_ASTRO[2], 0.0)])?,
    ];
    let bokeh_bio = [
        radial(&rt, z, 100.0, 100.0, &[(0.0, BOKEH_BIO[0], 0.07), (0.72, BOKEH_BIO[0], 0.12), (1.0, BOKEH_BIO[0], 0.0)])?,
        radial(&rt, z, 100.0, 100.0, &[(0.0, BOKEH_BIO[1], 0.07), (0.72, BOKEH_BIO[1], 0.12), (1.0, BOKEH_BIO[1], 0.0)])?,
        radial(&rt, z, 100.0, 100.0, &[(0.0, BOKEH_BIO[2], 0.07), (0.72, BOKEH_BIO[2], 0.12), (1.0, BOKEH_BIO[2], 0.0)])?,
    ];
    let make_lens = |c| radial(&rt, z, 1.0, 1.0, &lentille(c));
    let bokeh_lens = [
        make_lens(BOKEH_LENS[0])?,
        make_lens(BOKEH_LENS[1])?,
        make_lens(BOKEH_LENS[2])?,
        make_lens(BOKEH_LENS[3])?,
    ];

    let formes = formes(app, &rt, screen_mapping(app, scr, wf, hf).4)?;

    let heptagon = make_soft_heptagon(factory)?;

    let solid = rt.CreateSolidColorBrush(&col([1.0, 1.0, 1.0], 1.0), None)?;
    let bprops = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    let back = rt
        .CreateBitmap(
            D2D_SIZE_U { width: creation::NW as u32, height: creation::NH as u32 },
            Some(app.neb.as_ptr() as *const core::ffi::c_void),
            (creation::NW * 4) as u32,
            &bprops,
        )
        .ok();

    let gear = commun::gear(factory, 12)?;
    Ok(Target {
        gear,
        decor: Default::default(),
        fond: Default::default(),
        rt,
        bg,
        vig,
        bokeh_astro,
        bokeh_bio,
        bokeh_lens,
        formes: formes.into(),
        heptagon,
        solid,
        back,
    })
}
/// Ce qui ne bouge jamais derrière le reste : dégradé et décor du thème. Refait seulement si le cadre ou le style change.
/// None sans décor, ou si l'image n'a pas pu être faite : `peindre_fond` dessine alors directement.
unsafe fn composer_fond(app: &Sim, tg: &Target, cle: CleFond) -> Option<ID2D1Bitmap> {
    let mut fond = tg.fond.borrow_mut();
    if let Some((image, _)) = fond.as_ref().filter(|f| f.1 == cle) {
        return Some(image.clone());
    }
    let ancien = fond.as_ref().map(|f| f.0.clone());
    let mut decor = tg.decor.borrow_mut();
    if decor.is_none() {
        // Autre style : l'ancien fond reste le temps de décoder l'image dans un autre fil.
        if ancien.is_some() && !commun::preparer_decor("cerveau") {
            return ancien;
        }
        *decor = Some(commun::image_theme(&tg.rt, "cerveau"));
    }
    let Some(Some(img)) = &*decor else { return ancien };
    let c = tg.rt.CreateCompatibleRenderTarget(None, None, None, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE).ok()?;
    c.BeginDraw();
    peindre_fond(tg, &c, cle, Some(img));
    c.EndDraw(None, None).ok()?;
    let image = c.GetBitmap().ok()?;
    *fond = Some((image.clone(), cle));
    if !app.cfg.panorama {
        *decor = None;
    }
    Some(image)
}

unsafe fn peindre_fond(tg: &Target, rt: &ID2D1RenderTarget, ([l, tp, w, h], style): CleFond, decor: Option<&ID2D1Bitmap>) {
    let s = rt.GetSize();
    rt.Clear(Some(&col([0.008, 0.014, 0.026], 1.0) as *const D2D1_COLOR_F));
    rt.FillRectangle(&rect(0.0, 0.0, s.width, s.height), &tg.bg[style]);
    if let Some(img) = decor {
        commun::couvrir(rt, img, rect(l, tp, l + w, tp + h), 0.92);
    }
}

// ---------------------------------------------------------------- animation

unsafe fn update(app: &mut Sim, t: f32, dt: f32) {
    let style = app.cfg.style;
    let nodes_st = app.cfg.nodes_style();
    let links_st = app.cfg.links_style();
    let pulses_st = app.cfg.pulses_style();

    if app.fade > 0.0 {
        app.fade = (app.fade - dt / TRANSITION_DUR).max(0.0);
    }

    // Lecture légère du curseur pour la réaction discrète
    app.cursor_desk = if app.cfg.cursor_react {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_ok() {
            Some(Vector2::new(pt.x as f32, pt.y as f32))
        } else {
            None
        }
    } else {
        None
    };

    // Très lente rotation globale d'ensemble en mode Astrolabe pur
    let (gcx, gcy) = (app.g.w * 0.5, app.g.h * 0.5);
    let rot_ang = if style == 0 && nodes_st == 0 { 0.018 * (t * 0.055).sin() } else { 0.0 };
    let (rsin, rcos) = rot_ang.sin_cos();

    let amp_mul = AMPS[app.cfg.amp] * match style {
        0 => 0.85,
        1 => 1.05,
        2 => 0.95,
        _ => 0.72,
    };
    for (i, nd) in app.g.nodes.iter().enumerate() {
        let amp = (if nd.hub { 24.0 } else { 52.0 }) * amp_mul;
        let rx0 = nd.x + amp * ((t * 0.11 + nd.ph).sin() + 0.5 * (t * 0.25 + nd.ph * 2.3).sin()) - gcx;
        let ry0 = nd.y + amp * ((t * 0.09 + nd.ph * 1.4).cos() + 0.5 * (t * 0.22 + nd.ph * 1.9).cos()) - gcy;
        app.pos[i] = Vector2::new(gcx + rx0 * rcos - ry0 * rsin, gcy + rx0 * rsin + ry0 * rcos);
    }

    let decay = if pulses_st == 1 { 0.72 } else { 0.55 };
    let k = (-dt * decay).exp();
    for e in app.energy.iter_mut() {
        *e *= k;
    }
    for cd in app.hub_cooldown.iter_mut() {
        *cd = (*cd - dt).max(0.0);
    }

    let speed_px = match pulses_st {
        0 => 82.0,
        1 => 115.0,
        2 => 64.0,
        3 => 74.0,
        5 => 60.0,
        _ => 56.0,
    };
    for p in app.pulses.iter_mut() {
        let (a, b) = (&app.g.nodes[p.a], &app.g.nodes[p.b]);
        let len = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt().max(1.0);
        p.u += speed_px * dt / len;
        while p.u >= 1.0 {
            let target_node = p.b;
            let boost = if pulses_st == 1 { 0.72 } else { 0.48 };
            app.energy[target_node] = (app.energy[target_node] + boost).min(1.0);
            if app.ripples.len() < 28 {
                app.ripples.push(Ripple {
                    node: target_node,
                    age: 0.0,
                    dur: if pulses_st == 1 { 2.2 } else { 3.0 },
                });
            }

            // Cascades synaptiques : un hub excité en mode Cortex envoie une salve douce vers 3 voisins
            if pulses_st == 1
                && app.g.nodes[target_node].hub
                && app.hub_cooldown[target_node] <= 0.0
                && app.burst_pulses.len() < 20
            {
                let nb = &app.g.adj[target_node];
                let mut sent = 0usize;
                for &v in nb.iter() {
                    if v != p.a && sent < 3 && app.burst_pulses.len() < 24 {
                        app.burst_pulses.push(BurstPulse {
                            a: target_node,
                            b: v,
                            u: 0.0,
                            spd: 128.0 + rndf(&mut app.rng) * 35.0,
                        });
                        sent += 1;
                    }
                }
                if sent > 0 {
                    app.hub_cooldown[target_node] = 4.5 + rndf(&mut app.rng) * 3.5;
                }
            }

            let nb = &app.g.adj[target_node];
            if nb.is_empty() {
                p.u = 0.0;
                break;
            }
            let mut pick = nb[(rnd(&mut app.rng) as usize) % nb.len()];
            if pick == p.a && nb.len() > 1 {
                pick = nb[(rnd(&mut app.rng) as usize) % nb.len()];
            }
            p.a = target_node;
            p.b = pick;
            p.u -= 1.0;
        }
    }

    for bp in app.burst_pulses.iter_mut() {
        let (a, b) = (&app.g.nodes[bp.a], &app.g.nodes[bp.b]);
        let len = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt().max(1.0);
        bp.u += bp.spd * dt / len;
        if bp.u >= 1.0 {
            app.energy[bp.b] = (app.energy[bp.b] + 0.55).min(1.0);
            if app.ripples.len() < 28 {
                app.ripples.push(Ripple { node: bp.b, age: 0.0, dur: 2.0 });
            }
        }
    }
    app.burst_pulses.retain(|bp| bp.u < 1.0);

    for rp in app.ripples.iter_mut() {
        rp.age += dt;
    }
    app.ripples.retain(|rp| rp.age < rp.dur);

    // Gouttes de rosée qui tombent doucement du point bas d'un fil en mode Bokeh
    if links_st == 2 && app.cfg.on(1) {
        app.next_drop -= dt;
        if app.next_drop <= 0.0 && app.drops.len() < 16 && !app.g.edges.is_empty() {
            let ei = (rnd(&mut app.rng) as usize) % app.g.edges.len();
            let (a, b) = app.g.edges[ei];
            let (pa, pb) = (app.pos[a], app.pos[b]);
            let dx = pb.X - pa.X;
            let dy = pb.Y - pa.Y;
            let dist = (dx * dx + dy * dy).sqrt();
            let sag = (dist * 0.13).min(210.0);
            let drop_p = catenary_pt(pa, pb, sag, 0.0, 0.5);
            let c = mix_col(mix_col(app.g.nodes[a].c, app.g.nodes[b].c, 0.5), CHAMPAGNE, 0.55);
            app.drops.push(FallingDrop {
                x: drop_p.X,
                y: drop_p.Y,
                vy: 38.0 + rndf(&mut app.rng) * 28.0,
                age: 0.0,
                dur: 3.4 + rndf(&mut app.rng) * 1.8,
                c,
            });
            app.next_drop = 0.85 + rndf(&mut app.rng) * 1.4;
        }
    }
    for d in app.drops.iter_mut() {
        d.age += dt;
        d.vy += 18.0 * dt;
        d.y += d.vy * dt;
    }
    app.drops.retain(|d| d.age < d.dur);

    app.next_meteor -= dt;
    if app.next_meteor <= 0.0 && app.meteors.len() < 2 && app.cfg.on(5) {
        let x = rndf(&mut app.rng) * app.g.w * 0.75;
        let y = rndf(&mut app.rng) * app.g.h * 0.35;
        let vx = 760.0 + rndf(&mut app.rng) * 260.0;
        let vy = 220.0 + rndf(&mut app.rng) * 180.0;
        app.meteors.push(Meteor { x, y, vx, vy, age: 0.0, dur: 2.4 + rndf(&mut app.rng) * 0.8 });
        app.next_meteor = 26.0 + rndf(&mut app.rng) * 34.0;
    }
    for m in app.meteors.iter_mut() {
        m.age += dt;
    }
    app.meteors.retain(|m| m.age < m.dur);
}
// Calcule la transformation (échelles X/Y + décalage + taille uniforme) pour l'écran `i`,
// selon le mode Répliquer ou Panorama continu (sans aucun rognage vertical sur 3 écrans).
fn screen_mapping(app: &Sim, v: &View, wf: f32, hf: f32) -> (f32, f32, f32, f32, f32) {
    if let Some((dx, dy, dw, dh)) = v.pano {
        let sx = dw / app.g.w;
        let sy = dh / app.g.h;
        let scr = v;
        let ox = dx - scr.rc.left as f32;
        let oy = dy - scr.rc.top as f32;
        // Taille uniforme des étoiles/cercles (moyenne géométrique) : elles restent parfaitement rondes.
        let rs = (sx * sy).sqrt().clamp(0.75, 1.35);
        (sx, sy, ox, oy, rs)
    } else {
        let sc = (wf / app.g.w).max(hf / app.g.h);
        let ox = (wf - app.g.w * sc) * 0.5;
        let oy = (hf - app.g.h * sc) * 0.5;
        (sc, sc, ox, oy, sc)
    }
}

// Position curseur dans le repère de l'écran `i`, si le mode réaction curseur est actif.
fn cursor_on_screen(app: &Sim, scr: &View) -> Option<Vector2> {
    let cp = app.cursor_desk?;
    if scr.pano.is_some() {
        Some(Vector2::new(cp.X - scr.rc.left as f32, cp.Y - scr.rc.top as f32))
    } else if cp.X >= scr.rc.left as f32
        && cp.X <= scr.rc.right as f32
        && cp.Y >= scr.rc.top as f32
        && cp.Y <= scr.rc.bottom as f32
    {
        Some(Vector2::new(cp.X - scr.rc.left as f32, cp.Y - scr.rc.top as f32))
    } else {
        None
    }
}

// Position finale à l'écran d'un nœud : les étoiles ne bougent JAMAIS sous le curseur,
// seul un très doux éclat lumineux peut répondre si l'option est activée.
fn node_screen_pos(app: &Sim, idx: usize, sx_sc: f32, sy_sc: f32, ox: f32, oy: f32, cur: Option<Vector2>, rs: f32) -> (Vector2, f32) {
    let p = app.pos[idx];
    let sx = p.X * sx_sc + ox;
    let sy = p.Y * sy_sc + oy;
    let mut hover = 0.0f32;
    if let Some(cp) = cur {
        let dx = sx - cp.X;
        let dy = sy - cp.Y;
        let d2 = dx * dx + dy * dy;
        let rad = 200.0 * rs.max(0.55);
        if d2 < rad * rad {
            let k = 1.0 - d2.sqrt() / rad;
            hover = k * k;
        }
    }
    (Vector2::new(sx, sy), hover)
}

pub unsafe fn render(app: &Sim, tg: &Target, scr: &View) -> bool {
    let t = app.vt;
    let (wf, hf) = (scr.w as f32, scr.h as f32);
    let rt: &ID2D1RenderTarget = &tg.rt;
    let style = app.cfg.style.min(5);
    let nodes_st = app.cfg.nodes_style();
    let links_st = app.cfg.links_style();
    let pulses_st = app.cfg.pulses_style();

    let (sx_sc, sy_sc, ox, oy, rs) = screen_mapping(app, scr, wf, hf);
    let rn = rs * SIZES[app.cfg.size];
    let cur = cursor_on_screen(app, scr);
    if tg.formes.borrow().cle != cle(app, rs) {
        if let Ok(f) = formes(app, rt, rs) {
            tg.formes.replace(f);
        }
    }
    let formes = tg.formes.borrow();
    let lu = &formes.lutins;
    lu.debuter();
    use Bout::{Colle, Franc, Rond};
    // Halo d'un nœud, dans sa couleur.
    let halo = |i: usize, sorte: usize| &lu.halos[HALOS_COMMUNS + formes.teintes[i] * HALOS_PAR_COULEUR + sorte];
    let cercle = |p: Vector2, ang: f32, r: f32, repos: f32, w: f32, c: D2D1_COLOR_F, motif: &[f32]| lu.anneau(mat_xform(p, ang, r, r), repos, w / r, c, motif);
    let clair = |a: f32| col([1.0, 1.0, 1.0], a);

    let map = |p: Vector2| Vector2::new(p.X * sx_sc + ox, p.Y * sy_sc + oy);
    let places: Vec<(Vector2, f32)> = (0..app.g.nodes.len()).map(|i| node_screen_pos(app, i, sx_sc, sy_sc, ox, oy, cur, rs)).collect();
    let mnode = |idx: usize| places[idx];

    // 0 bis. Décor en image du thème (couvre l'écran, ou tout le panorama). Avec lui, les fonds dessinés
    // (poussière, bokeh, météores, profondeur) s'effacent et la nébuleuse s'atténue.
    let (l, tp, w, h) = match scr.pano {
        Some((dx, dy, dw, dh)) => (dx - scr.rc.left as f32, dy - scr.rc.top as f32, dw, dh),
        None => (0.0, 0.0, wf, hf),
    };
    let cle_fond = ([l, tp, w, h], style);
    let fond = composer_fond(app, tg, cle_fond);
    let decor = tg.decor.borrow();
    let decor = decor.as_ref().and_then(Option::as_ref);
    let image = fond.is_some() || decor.is_some();
    rt.BeginDraw();
    match &fond {
        Some(f) => rt.DrawBitmap(f, None, 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None),
        None => peindre_fond(tg, rt, cle_fond, decor),
    }
    // Décor provisoire du steampunk sans son image : deux grands rouages
    if !image && style == 5 && commun::theme() == "steampunk" {
        for &(cx, cy, r, sp) in &[(0.06f32, 0.88f32, 0.46f32, 0.012f32), (0.96, 0.08, 0.36, -0.017)] {
            rt.SetTransform(&mat_xform(Vector2::new(l + cx * w, tp + cy * h), t * sp, r * h, r * h));
            tg.solid.SetColor(&col(BRASS, 0.09));
            rt.FillGeometry(&tg.gear, &tg.solid, None);
            rt.SetTransform(&IDENTITY);
        }
    }
    crate::effets::fond(rt, &tg.solid, wf, hf, 0.0);

    // 1. Nébuleuse issue des notes (alignée sur les nœuds en mode Répliquer ET Panorama)
    if let Some(bmp) = tg.back.as_ref().filter(|_| app.cfg.on(0)) {
        let (gw, gh) = (app.g.w * sx_sc, app.g.h * sy_sc);
        let (cx, cy) = (ox + gw * 0.5, oy + gh * 0.5);
        let base_op = match style {
            0 => 0.96,
            1 => 0.72,
            2 => 0.84,
            3 => 0.58,
            5 => 0.30,
            _ => 0.42,
        };
        let base_op = if image { 0.30 } else { base_op };
        let z = 1.0 + 0.014 * (t * 0.07).sin();
        let dest = rect(cx - gw * 0.5 * z, cy - gh * 0.5 * z, cx + gw * 0.5 * z, cy + gh * 0.5 * z);
        rt.DrawBitmap(bmp, Some(&dest as *const D2D_RECT_F), base_op, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
        let z2 = 1.05 + 0.022 * (t * 0.045).cos();
        let (dx, dy) = (gw * 0.028 * (t * 0.024).sin(), gh * 0.022 * (t * 0.019).cos());
        let d2 = rect(cx + dx - gw * 0.5 * z2, cy + dy - gh * 0.5 * z2, cx + dx + gw * 0.5 * z2, cy + dy + gh * 0.5 * z2);
        // Sur un décor en image, ce second voile ne se voit pas : il coûtait un écran entier à chaque image.
        if !image {
            rt.DrawBitmap(bmp, Some(&d2 as *const D2D_RECT_F), 0.22 * base_op, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
        }
    }

    // 2. Poussière de fond
    if app.cfg.on(3) && !image {
        for s in &app.stars {
            let (sx, sy, tw_spd, base_c) = match style {
                0 => (s[0] * wf, s[1] * hf, 0.20, mix_col([0.78, 0.88, 1.0], IVORY, s[3])),
                1 => {
                    let drift_x = (s[0] + 0.018 * (t * 0.08 + s[2] * 6.28).sin()).rem_euclid(1.0);
                    let drift_y = (s[1] - t * 0.0035 * (0.5 + s[3])).rem_euclid(1.0);
                    (drift_x * wf, drift_y * hf, 0.32, BIO_TINT)
                }
                2 => {
                    let drift_x = (s[0] + t * 0.002 * (0.4 + s[3])).rem_euclid(1.0);
                    (drift_x * wf, s[1] * hf, 0.16, mix_col(CHAMPAGNE, ROSE_FRINGE, s[2] * 0.4))
                }
                3 => (s[0] * wf, s[1] * hf, 0.14, TOPO_LINE),
                _ => {
                    let drift_y = (s[1] + t * 0.0022 * (0.4 + s[3])).rem_euclid(1.0);
                    let drift_x = (s[0] + 0.015 * (t * 0.09 + s[2] * 6.28).sin()).rem_euclid(1.0);
                    (drift_x * wf, drift_y * hf, 0.25, GOLD_LEAF)
                }
            };
            let a = (if style == 4 { 0.09 } else { 0.07 }) + 0.20 * (0.5 + 0.5 * (t * tw_spd + s[2] * 6.28).sin());
            let rad = (0.55 + 1.15 * s[3]) * rs.max(0.6);
            lu.disque(Vector2::new(sx, sy), rad, col(base_c, a));
        }
    }

    // 3. Profondeur (arrière-plan hors-focus en parallaxe lente)
    if app.cfg.on(7) && !image {
        let (gcx, gcy) = (app.g.w * 0.5, app.g.h * 0.5);
        let (gdx, gdy) = (68.0 * (t * 0.038).sin(), 44.0 * (t * 0.031).cos());
        let gz = if nodes_st == 2 { 1.42 } else { 1.32 };
        let gp = |p: Vector2| {
            Vector2::new((gcx + (p.X - gcx) * gz - gdx) * sx_sc + ox, (gcy + (p.Y - gcy) * gz - gdy) * sy_sc + oy)
        };
        if links_st == 0 {
            for &(a, b) in &app.g.edges {
                let c = mix_col(app.g.nodes[a].c, app.g.nodes[b].c, 0.5);
                lu.trait_(gp(app.pos[a]), gp(app.pos[b]), (0.95 * rs).max(0.6), col(c, 0.04), [Colle; 2]);
            }
        }
        for (i2, nd) in app.g.nodes.iter().enumerate() {
            if nodes_st == 2 && !nd.hub && i2 % 2 == 1 {
                continue;
            }
            let p = gp(app.pos[i2]);
            let r = nd.r * rn * gz * if nodes_st == 2 { 4.2 } else { 2.6 };
            if nodes_st == 2 {
                lu.vider();
                let br = &tg.bokeh_lens[i2 % 4];
                rt.SetTransform(&mat_xform(p, t * 0.03 + nd.ph, r, r));
                br.SetOpacity(0.50);
                rt.FillGeometry(&tg.heptagon, br, None);
                rt.SetTransform(&IDENTITY);
            } else if nodes_st == 4 {
                lu.disque(p, r, col(GOLD_LEAF, 0.04));
            } else {
                lu.poser(halo(i2, ETOILE), mat_xform(p, 0.0, r, r), clair(0.14));
            }
        }
    }

    // 4. Brume / bokeh d'arrière-plan (élément 4)
    if app.cfg.on(4) && links_st != 2 && !image {
        lu.vider();
        match style {
            0 => {
                for (k, b) in app.bokeh.iter().take(16).enumerate() {
                    let y = (b[1] - t * b[3] * 0.003).rem_euclid(1.0);
                    let x = b[0] + 0.018 * (t * 0.08 + b[4] * 6.28).sin();
                    let r = (28.0 + 68.0 * b[2]) * rs;
                    let br = &tg.bokeh_astro[k % 3];
                    let p = Vector2::new(x * wf, y * hf);
                    br.SetCenter(p);
                    br.SetRadiusX(r);
                    br.SetRadiusY(r);
                    br.SetOpacity(0.25 + 0.25 * (0.5 + 0.5 * (t * 0.09 + b[4] * 9.0).sin()));
                    rt.FillEllipse(&el(p, r), br);
                }
            }
            1 => {
                for (k, b) in app.bokeh.iter().take(24).enumerate() {
                    let y = (b[1] - t * b[3] * 0.004).rem_euclid(1.0);
                    let x = (b[0] + 0.025 * (t * 0.11 + b[4] * 6.28).sin()).rem_euclid(1.0);
                    let r = (18.0 + 46.0 * b[2]) * rs;
                    let br = &tg.bokeh_bio[k % 3];
                    let p = Vector2::new(x * wf, y * hf);
                    br.SetCenter(p);
                    br.SetRadiusX(r);
                    br.SetRadiusY(r);
                    br.SetOpacity(0.45 + 0.35 * (0.5 + 0.5 * (t * 0.15 + b[4] * 7.0).sin()));
                    rt.FillEllipse(&el(p, r), br);
                }
            }
            _ => {}
        }
    }

    // 5. Grand arcs de méridiens / écliptique entre hubs (Astrolabe)
    if links_st == 0 && app.cfg.on(1) && app.cfg.on(8) {
        let ctr_g = map(Vector2::new(app.g.w * 0.5, app.g.h * 0.5));
        let hubs: Vec<usize> = (0..app.g.nodes.len()).filter(|&k| app.g.nodes[k].hub).collect();
        for hi in 0..hubs.len() {
            let a = hubs[hi];
            let b = hubs[(hi + 1) % hubs.len()];
            let (pa, _) = mnode(a);
            let (pb, _) = mnode(b);
            let mid = Vector2::new((pa.X + pb.X) * 0.5, (pa.Y + pb.Y) * 0.5);
            let ctrl = Vector2::new(mid.X + (ctr_g.X - mid.X) * 0.42, mid.Y + (ctr_g.Y - mid.Y) * 0.42);
            let mut prev = pa;
            for s in 1..=12 {
                let u = s as f32 / 12.0;
                let v = 1.0 - u;
                let cur = Vector2::new(
                    v * v * pa.X + 2.0 * v * u * ctrl.X + u * u * pb.X,
                    v * v * pa.Y + 2.0 * v * u * ctrl.Y + u * u * pb.Y,
                );
                lu.tirets(BANDE_ASTRO, prev, cur, (0.75 * rs).max(0.5), col(IVORY, 0.075));
                prev = cur;
            }
        }
    }

    // 6. Courbes de niveau topographiques (si style ou mix nœuds = 3)
    if nodes_st == 3 && app.cfg.on(8) {
        for (i2, nd) in app.g.nodes.iter().enumerate() {
            if !nd.hub && i2 % 3 != 0 {
                continue;
            }
            let (p, hov) = mnode(i2);
            let e = (app.energy[i2] + hov * 0.4).min(1.0);
            let levels = if nd.hub { 5 } else { 3 };
            let lc = mix_col(nd.c, TOPO_LINE, 0.55);
            for lv in 0..levels {
                let frac = (lv as f32 + 1.0) / levels as f32;
                let wave = 1.0 + 0.04 * (t * 0.45 - frac * 3.0 + nd.ph).sin();
                let (repos, large, w) = courbe(nd.r * rn, lv, rs);
                let rad = repos * wave;
                let a = (0.24 - lv as f32 * 0.038).max(0.05) + 0.14 * e * (1.0 - frac);
                let rot = nd.ph + 0.06 * (t * 0.12 + nd.ph).sin();
                lu.anneau(
                    mat_xform(p, rot, rad * large, rad * 0.88),
                    repos * large,
                    (w / rad.max(1.0)).max(0.008),
                    col(lc, a),
                    if lv % 2 == 1 { &TIRETS_TOPO } else { &[] },
                );
            }
        }
    }

    // 7. Liens (pilotés par mix_links)
    if app.cfg.on(1) {
        match links_st {
            // Astrolabe : liens fondus au centre + repères d'arpentage
            0 => {
                for &(a, b) in &app.g.edges {
                    let (pa, ha) = mnode(a);
                    let (pb, hb) = mnode(b);
                    let e = app.energy[a].max(app.energy[b]).max(ha.max(hb) * 0.6).min(1.0);
                    let mi = Vector2::new((pa.X + pb.X) * 0.5, (pa.Y + pb.Y) * 0.5);
                    let (sorte, hi) = if app.g.nodes[a].hub || app.g.nodes[b].hub { (LIEN_HUB, 0.34) } else { (LIEN, 0.23) };
                    let w = (1.3 * rs).max(0.8) * (1.0 + 0.35 * e);
                    for (n, p) in [(a, pa), (b, pb)] {
                        let c = col(mix_col(app.g.nodes[n].c, IVORY, 0.38), hi * (0.85 + 0.65 * e).min(1.0));
                        lu.barre(sorte, p, mi, w, c);
                    }

                    if app.g.nodes[a].hub || app.g.nodes[b].hub {
                        let (dx, dy) = (pb.X - pa.X, pb.Y - pa.Y);
                        let len = (dx * dx + dy * dy).sqrt().max(1.0);
                        if len > 90.0 * rs {
                            let (nx, ny) = (-dy / len * 3.2 * rs, dx / len * 3.2 * rs);
                            let u = if app.g.nodes[a].hub { 0.16 } else { 0.84 };
                            let tp = Vector2::new(pa.X + dx * u, pa.Y + dy * u);
                            lu.trait_(
                                Vector2::new(tp.X - nx, tp.Y - ny),
                                Vector2::new(tp.X + nx, tp.Y + ny),
                                (0.8 * rs).max(0.5),
                                col(IVORY, 0.16 + 0.18 * e),
                                [Rond; 2],
                            );
                        }
                    }
                }
            }
            // Cortex : axones courbes en S + gaines de myéline segmentées sur les liens hub↔hub
            1 => {
                let base_w = (1.15 * rs).max(0.7);
                for (ei, &(a, b)) in app.g.edges.iter().enumerate() {
                    let (pa, ha) = mnode(a);
                    let (pb, hb) = mnode(b);
                    let (c1, c2, nrm) = axon_ctrl(pa, pb, ei, t);
                    let (na, nb) = (&app.g.nodes[a], &app.g.nodes[b]);
                    let e = app.energy[a].max(app.energy[b]).max(ha.max(hb) * 0.7).min(1.0);
                    let ca = mix_col(na.c, BIO_TINT, 0.30);
                    let cb = mix_col(nb.c, BIO_TINT, 0.30);

                    if na.hub || na.r > 12.0 {
                        let p_join = bezier(pa, c1, c2, pb, 0.14);
                        let off = na.r * rn * 0.55;
                        lu.trait_(Vector2::new(pa.X + nrm.X * off, pa.Y + nrm.Y * off), p_join, base_w * 0.85, col(ca, 0.14 + 0.18 * app.energy[a].min(1.0)), [Colle; 2]);
                        lu.trait_(Vector2::new(pa.X - nrm.X * off, pa.Y - nrm.Y * off), p_join, base_w * 0.85, col(ca, 0.14 + 0.18 * app.energy[a].min(1.0)), [Colle; 2]);
                    }
                    if nb.hub || nb.r > 12.0 {
                        let p_join = bezier(pa, c1, c2, pb, 0.86);
                        let off = nb.r * rn * 0.55;
                        lu.trait_(Vector2::new(pb.X + nrm.X * off, pb.Y + nrm.Y * off), p_join, base_w * 0.85, col(cb, 0.14 + 0.18 * app.energy[b].min(1.0)), [Colle; 2]);
                        lu.trait_(Vector2::new(pb.X - nrm.X * off, pb.Y - nrm.Y * off), p_join, base_w * 0.85, col(cb, 0.14 + 0.18 * app.energy[b].min(1.0)), [Colle; 2]);
                    }

                    let myelin = na.hub || nb.hub;
                    let mut prev = pa;
                    for s in 1..=7 {
                        let u = s as f32 / 7.0;
                        let cur = bezier(pa, c1, c2, pb, u);
                        let um = u - 0.5 / 7.0;
                        let end_k = ((um - 0.5).abs() * 2.0).powi(2);
                        let c = mix_col(ca, cb, um);
                        let alpha = 0.065 + 0.15 * end_k + 0.14 * e;
                        let w = base_w * (0.85 + 1.35 * end_k);
                        lu.trait_(prev, cur, w, col(c, alpha), [Colle; 2]);

                        // Gainage de myéline translucide sur les grandes artères neuronales
                        if myelin && (s == 2 || s == 4 || s == 6) {
                            lu.trait_(prev, cur, base_w * 3.1, col(mix_col(c, IVORY, 0.45), 0.10 + 0.18 * e), [Rond; 2]);
                        }
                        prev = cur;
                    }
                }
            }
            // Bokeh : fils suspendus en chaînette soumis à une vague de brise commune
            2 => {
                let fw = (0.90 * rs).max(0.55);
                for (ei, &(a, b)) in app.g.edges.iter().enumerate() {
                    let (pa, ha) = mnode(a);
                    let (pb, hb) = mnode(b);
                    let (dx, dy) = (pb.X - pa.X, pb.Y - pa.Y);
                    let dist = (dx * dx + dy * dy).sqrt();
                    let mid_x = (pa.X + pb.X) * 0.5;
                    let sag = (dist * 0.13).min(78.0 * rs) * (0.94 + 0.08 * (t * 0.28 + ei as f32).sin());
                    let sway_x = wind_at(mid_x, t, rs) + (ha - hb) * 7.0 * rs;

                    let e = app.energy[a].max(app.energy[b]).max(ha.max(hb) * 0.7).min(1.0);
                    let ca = mix_col(app.g.nodes[a].c, CHAMPAGNE, 0.52);
                    let cb = mix_col(app.g.nodes[b].c, CHAMPAGNE, 0.52);

                    let mut prev = pa;
                    for s in 1..=6 {
                        let u = s as f32 / 6.0;
                        let cur = catenary_pt(pa, pb, sag, sway_x, u);
                        let um = u - 0.5 / 6.0;
                        let end_fade = 0.05 + 0.18 * ((um - 0.5).abs() * 2.0).powi(2) + 0.10 * e;
                        lu.trait_(prev, cur, fw, col(mix_col(ca, cb, um), end_fade), [Colle; 2]);
                        prev = cur;
                    }

                    if dist > 85.0 * rs {
                        // Une perle glisse très lentement vers le point bas du fil
                        let slide_u = 0.22 + 0.28 * (0.5 + 0.5 * (t * 0.14 + ei as f32 * 0.7).sin());
                        for &du in &[slide_u, 0.50, 0.72] {
                            let dp = catenary_pt(pa, pb, sag, sway_x, du);
                            let dc = mix_col(ca, cb, du);
                            let dr = (1.6 + if (du - 0.5).abs() < 0.05 { 0.75 } else { 0.0 }) * rs;
                            lu.disque(dp, dr * 1.8, col(dc, 0.22 + 0.25 * e));
                            lu.disque(Vector2::new(dp.X - dr * 0.25, dp.Y - dr * 0.25), dr * 0.65, col(IVORY, 0.52 + 0.30 * e));
                        }
                    }
                }
            }
            // Topographique : lignes de crête en tirets fins
            3 => {
                let lw = (0.95 * rs).max(0.6);
                for &(a, b) in &app.g.edges {
                    let (pa, ha) = mnode(a);
                    let (pb, hb) = mnode(b);
                    let e = app.energy[a].max(app.energy[b]).max(ha.max(hb) * 0.6).min(1.0);
                    let c = mix_col(mix_col(app.g.nodes[a].c, app.g.nodes[b].c, 0.5), TOPO_LINE, 0.55);
                    lu.tirets(BANDE_TOPO, pa, pb, lw, col(c, 0.14 + 0.24 * e));
                }
            }
            // Horlogerie : tringles de laiton avec rivets
            5 => {
                for &(a, b) in &app.g.edges {
                    let (pa, ha) = mnode(a);
                    let (pb, hb) = mnode(b);
                    let e = app.energy[a].max(app.energy[b]).max(ha.max(hb) * 0.6).min(1.0);
                    lu.trait_(pa, pb, (3.2 * rs).max(1.8), col(BRASS_DARK, 0.30 + 0.20 * e), [Colle; 2]);
                    lu.trait_(pa, pb, (0.9 * rs).max(0.6), col(BRASS_LIGHT, 0.26 + 0.34 * e), [Colle; 2]);
                    lu.disque(Vector2::new((pa.X + pb.X) * 0.5, (pa.Y + pb.Y) * 0.5), 2.2 * rs, col(BRASS_LIGHT, 0.45));
                }
            }
            // Encre & feuille d'or : coups de pinceau courbes effilés
            _ => {
                for (ei, &(a, b)) in app.g.edges.iter().enumerate() {
                    let (pa, ha) = mnode(a);
                    let (pb, hb) = mnode(b);
                    let (c1, c2, _) = axon_ctrl(pa, pb, ei, t * 0.35);
                    let e = app.energy[a].max(app.energy[b]).max(ha.max(hb) * 0.6).min(1.0);
                    let is_hub = app.g.nodes[a].hub || app.g.nodes[b].hub;
                    let col_stroke = if is_hub { GOLD_LEAF } else { mix_col(GOLD_LEAF, IVORY, 0.35) };
                    let mut prev = pa;
                    for s in 1..=6 {
                        let u = s as f32 / 6.0;
                        let cur = bezier(pa, c1, c2, pb, u);
                        let um = u - 0.5 / 6.0;
                        let brush_w = (0.65 + 1.55 * (1.0 - (um - 0.5).abs() * 2.0)) * rs;
                        let alpha = (if is_hub { 0.16 } else { 0.085 }) + 0.18 * e;
                        lu.trait_(prev, cur, brush_w.max(0.5), col(col_stroke, alpha * (0.65 + 0.35 * (um * PI).sin())), [Colle; 2]);
                        prev = cur;
                    }
                }
            }
        }
    }

    // 8. Dendrites ramifiées en Y + épines scintillantes (Cortex)
    if nodes_st == 1 && app.cfg.on(6) {
        for (i2, nd) in app.g.nodes.iter().enumerate() {
            let (p, hov) = mnode(i2);
            let e = (app.energy[i2] + hov * 0.55).min(1.0);
            let bio = mix_col(nd.c, BIO_TINT, 0.35 + 0.35 * e);
            let base_a = 0.14 + 0.48 * e;
            let base_r = nd.r * rn;

            for (di, d) in app.dendrites[i2].iter().enumerate() {
                let sway = 0.09 * (t * 0.55 + d.ang * 3.1 + nd.ph).sin();
                let a0 = d.ang + sway;
                let a1 = a0 + d.curve;
                let l1 = base_r * d.len * 0.58;
                let l2 = base_r * d.len * 0.46;
                let ((s0, c0), (s1, c1)) = (a0.sin_cos(), a1.sin_cos());
                let p1 = Vector2::new(p.X + c0 * l1, p.Y + s0 * l1);
                let p2 = Vector2::new(p1.X + c1 * l2, p1.Y + s1 * l2);

                lu.trait_(p, p1, (1.85 * rs).max(0.9), col(bio, base_a), [Colle; 2]);
                lu.trait_(p1, p2, (1.15 * rs).max(0.65), col(bio, base_a * 0.78), [Colle; 2]);

                let lf = l2 * 0.62;
                let spine_tw = 0.5 + 0.5 * (t * 3.6 + di as f32 * 2.1 + nd.ph).sin();
                for sgn in [-1.0f32, 1.0] {
                    let (sf, cf) = (a1 + sgn * d.fork).sin_cos();
                    let pf = Vector2::new(p2.X + cf * lf, p2.Y + sf * lf);
                    lu.trait_(p2, pf, (0.75 * rs).max(0.5), col(mix_col(bio, IVORY, 0.35 * e), base_a * 0.58), [Colle, Rond]);
                    if e > 0.25 {
                        lu.disque(pf, (1.2 + 0.7 * spine_tw) * rs, col(IVORY, e * 0.55 * spine_tw));
                    }
                }
            }
        }
    }

    // 9. Nœuds (pilotés par mix_nodes)
    for (i2, nd) in app.g.nodes.iter().enumerate() {
        let (p, hov) = mnode(i2);
        let e = (app.energy[i2] + hov * 0.5).min(1.0);
        let breath = 1.0 + 0.06 * (t * 0.42 + nd.ph).sin();

        if nd.hub {
            let hr = nd.r * rn * (if nodes_st == 4 { 4.8 } else { 7.0 }) * breath;
            lu.poser(halo(i2, HALO), mat_xform(p, 0.0, hr, hr), clair(if nodes_st == 4 { 0.28 } else { 1.0 }));
        }

        match nodes_st {
            // Astrolabe
            0 => {
                if nd.hub && app.cfg.on(8) {
                    let pastel = mix_col(nd.c, IVORY, 0.45);
                    let r_in = nd.r * rn * 2.25;
                    let r_mid = nd.r * rn * 3.15;
                    let r_out = nd.r * rn * 4.05;

                    cercle(p, 0.0, r_in, r_in, (0.85 * rs).max(0.6), col(pastel, 0.16 + 0.12 * e), &[]);

                    cercle(p, t * 0.10 + nd.ph, r_mid, r_mid, (1.15 * rs).max(0.75), col(pastel, 0.26), &TIRETS_ASTRO);

                    cercle(p, -t * 0.065 + nd.ph * 1.7, r_out, r_out, (0.85 * rs).max(0.6), col(IVORY, 0.14), &TIRETS_ASTRO);

                    // Lunes orbitales + doux reflet d'éclipse
                    for &(spd, orb, lr) in &[(0.22f32, r_mid, 2.5f32), (-0.14, r_out, 1.8)] {
                        let ang = t * spd + nd.ph * 2.3;
                        let eclipse = 0.72 + 0.28 * ang.sin().abs();
                        let lp = Vector2::new(p.X + ang.cos() * orb, p.Y + ang.sin() * orb);
                        lu.poser(halo(i2, ETOILE), mat_xform(lp, 0.0, lr * 2.4 * rs, lr * 2.4 * rs), clair(0.88 * eclipse));
                    }
                }

                let gr = nd.r * rn * (2.8 + 0.65 * e) * breath;
                lu.poser(halo(i2, ETOILE), mat_xform(p, 0.0, gr, gr), clair(0.95));

                if app.cfg.on(6) && (nd.hub || app.g.adj[i2].len() >= 3) {
                    let sl = nd.r * rn * (if nd.hub { 6.8 } else { 3.5 }) * (1.0 + 0.22 * e) * breath;
                    let sw = ((if nd.hub { 1.45 } else { 0.90 }) * rs).max(0.55);
                    // Plus fin qu'un pixel, un fuseau tomberait entre deux : élargi, et pâli d'autant.
                    let fuseau = |ang: f32, l: f32, w: f32, a: f32| {
                        let large = w.max(1.2);
                        lu.poser(halo(i2, FUSEAU), mat_xform(p, ang, l, large), clair(a * w / large));
                    };
                    let a = if nd.hub { 0.56 } else { 0.36 };
                    fuseau(0.0, sl, sw, a);
                    fuseau(PI * 0.5, sl, sw, a);
                    if nd.hub {
                        fuseau(PI * 0.25, sl * 0.58, sw * 0.78, 0.28);
                        fuseau(PI * 0.75, sl * 0.58, sw * 0.78, 0.28);
                    }
                }
            }
            // Cortex
            1 => {
                let mr = nd.r * rn * (if nd.hub { 2.35 } else { 1.85 }) * (1.0 + 0.16 * e);
                let wob1 = 1.0 + 0.10 * (t * 0.65 + nd.ph).sin();
                let wob2 = 1.0 + 0.10 * (t * 0.58 + nd.ph * 1.4).cos();
                lu.poser(halo(i2, SOMA), mat_xform(p, nd.ph + t * 0.12, mr * 1.18 * wob1, mr * 0.86 * wob2), clair(0.78 + 0.20 * e));
                lu.poser(halo(i2, SOMA), mat_xform(p, nd.ph + 1.05 - t * 0.09, mr * 1.12 * wob2, mr * 0.84 * wob1), clair(0.52 + 0.20 * e));

                let nuc_off = Vector2::new(p.X + nd.ph.cos() * mr * 0.12, p.Y + nd.ph.sin() * mr * 0.12);
                let nr = mr * 0.46;
                lu.poser(halo(i2, ETOILE), mat_xform(nuc_off, 0.0, nr, nr), clair(0.92));

                if nd.hub && app.cfg.on(8) {
                    let bio = mix_col(nd.c, BIO_TINT, 0.42);
                    let env_r = mr * 1.45;
                    let repos = nd.r * rn * 2.35 * 1.45 * 1.14;
                    lu.anneau(mat_xform(p, t * 0.14 + nd.ph, env_r * 1.14, env_r * 0.90), repos, (1.1 * rs / env_r.max(1.0)).max(0.012), col(bio, 0.20 + 0.18 * e), &[]);
                }
            }
            // Bokeh f/1.2
            2 => {
                let lr = nd.r * rn * (if nd.hub { 2.35 } else { 1.95 }) * (1.0 + 0.14 * e) * breath;
                if nd.hub && app.cfg.on(8) {
                    let shift = (3.2 * rs).max(1.5);
                    let ang = t * 0.11 + nd.ph;
                    let (dx, dy) = (ang.cos() * shift, ang.sin() * shift);
                    lu.poser(&lu.halos[FRANGE_CHAUDE], mat_xform(Vector2::new(p.X + dx, p.Y + dy), 0.0, lr * 1.06, lr * 1.06), clair(0.65 + 0.25 * e));
                    lu.poser(&lu.halos[FRANGE_FROIDE], mat_xform(Vector2::new(p.X - dx, p.Y - dy), 0.0, lr * 1.06, lr * 1.06), clair(0.65 + 0.25 * e));
                }
                lu.poser(halo(i2, LENTILLE), mat_xform(p, 0.0, lr, lr), clair(0.84 + 0.16 * e));

                let cr = lr * 0.48;
                lu.poser(halo(i2, ETOILE), mat_xform(p, 0.0, cr, cr), clair(0.55 + 0.30 * e));

                if app.cfg.on(6) {
                    let hl = Vector2::new(p.X - lr * 0.36, p.Y - lr * 0.36);
                    let hr = (lr * 0.20).max(1.2 * rs);
                    lu.poser(halo(i2, ETOILE), mat_xform(hl, -PI * 0.25, hr * 1.35, hr * 0.75), clair(0.70));
                }
            }
            // Topographique : balise de sommet IGN
            3 => {
                let r = nd.r * rn * (if nd.hub { 0.85 } else { 0.58 }) * (1.0 + 0.18 * e);
                let lc = mix_col(nd.c, IVORY, 0.45);
                lu.disque(p, r, col(lc, 0.85 + 0.15 * e));
                if nd.hub {
                    cercle(p, 0.0, r * 2.1, nd.r * rn * 0.85 * 2.1, (1.1 * rs).max(0.7), col(TOPO_LINE, 0.55 + 0.30 * e), &[]);
                }
                if app.cfg.on(6) && nd.hub {
                    let sl = r * 3.4;
                    lu.trait_(Vector2::new(p.X - sl, p.Y), Vector2::new(p.X + sl, p.Y), (0.75 * rs).max(0.5), col(IVORY, 0.35), [Franc; 2]);
                    lu.trait_(Vector2::new(p.X, p.Y - sl), Vector2::new(p.X, p.Y + sl), (0.75 * rs).max(0.5), col(IVORY, 0.35), [Franc; 2]);
                }
            }
            // Horlogerie : rouages engrenés, lampe au centre
            5 => {
                let r = nd.r * rn * (if nd.hub { 2.5 } else { 1.7 }) * (1.0 + 0.10 * e);
                let sens = if i2 % 2 == 0 { 1.0 } else { -1.0 };
                let tour = sens * t * (if nd.hub { 0.16 } else { 0.30 }) + nd.ph;
                lu.rouage(r, mat_xform(p, tour, r, r), col(mix_col(BRASS, nd.c, 0.16), 0.90));
                lu.disque(p, r * 0.46, col(INK_WARM, 0.92));
                let lr = r * (0.55 + 0.35 * e);
                lu.poser(halo(i2, ETOILE), mat_xform(p, 0.0, lr, lr), clair(0.70 + 0.30 * e));
                if nd.hub && app.cfg.on(8) {
                    cercle(p, -t * 0.05 + nd.ph, r * 1.6, nd.r * rn * 2.5 * 1.6, (1.2 * rs).max(0.8), col(BRASS_LIGHT, 0.30), &TIRETS_ASTRO);
                }
            }
            // Encre & feuille d'or (sumi-e)
            4 => {
                let repos = nd.r * rn * (if nd.hub { 1.55 } else { 1.05 });
                let r = repos * (1.0 + 0.12 * e);
                // Tache d'encre chaude mate
                lu.disque(p, r * 1.15, col(INK_WARM, 0.88));
                // Légère lavis couleur pôle
                let wash = mix_col(nd.c, GOLD_LEAF, 0.52);
                lu.disque(p, r * 0.85, col(wash, 0.28 + 0.32 * e));
                // Cercle d'or brossé
                cercle(p, 0.0, r * 1.22, repos * 1.22, (if nd.hub { 1.6 } else { 1.0 } * rs).max(0.7), col(GOLD_LEAF, 0.58 + 0.32 * e), &[]);
                if nd.hub && app.cfg.on(8) {
                    lu.anneau(mat_xform(p, t * 0.05 + nd.ph, r * 2.25, r * 2.15), repos * 2.25, (0.9 * rs / (r * 2.2).max(1.0)).max(0.01), col(GOLD_LEAF, 0.24), &TIRETS_ASTRO);
                }
                let core_r = r * 0.28;
                lu.disque(p, core_r, col(IVORY, 0.72 + 0.25 * e));
            }
            _ => {}
        }
    }

    // 10. Impulsions + cascades synaptiques + ondes (pilotées par mix_pulses)
    if app.cfg.on(2) {
        let draw_pulse_at = |a: usize, b: usize, u_in: f32, idx_hint: usize| {
            let (pa, _) = mnode(a);
            let (pb, _) = mnode(b);
            let u = 0.5 - 0.5 * (u_in * PI).cos();
            match pulses_st {
                0 => {
                    let u_tail = (u - 0.16).max(0.0);
                    let head = Vector2::new(pa.X + (pb.X - pa.X) * u, pa.Y + (pb.Y - pa.Y) * u);
                    let tail = Vector2::new(pa.X + (pb.X - pa.X) * u_tail, pa.Y + (pb.Y - pa.Y) * u_tail);
                    lu.barre(TRAINEE, tail, head, (2.3 * rs).max(1.1), clair(0.75));
                    let hr = 7.5 * rs;
                    lu.poser(halo(a, ETOILE), mat_xform(head, 0.0, hr, hr), clair(0.88));
                }
                1 => {
                    let (p0, p3, idx_key) = if a < b {
                        (pa, pb, app.g.edges.iter().position(|&e| e == (a, b)).unwrap_or(idx_hint))
                    } else {
                        (pb, pa, app.g.edges.iter().position(|&e| e == (b, a)).unwrap_or(idx_hint))
                    };
                    let (c1, c2, _) = axon_ctrl(p0, p3, idx_key, t);
                    let dir = if a < b { 1.0 } else { -1.0 };
                    let u_head = if a < b { u } else { 1.0 - u };
                    let c_base = mix_col(mix_col(app.g.nodes[a].c, app.g.nodes[b].c, u), BIO_TINT, 0.45);
                    for seg in 0..5 {
                        let f0 = seg as f32 / 5.0;
                        let f1 = (seg + 1) as f32 / 5.0;
                        let u0 = (u_head - dir * 0.18 * (1.0 - f0)).clamp(0.0, 1.0);
                        let u1 = (u_head - dir * 0.18 * (1.0 - f1)).clamp(0.0, 1.0);
                        let q0 = bezier(p0, c1, c2, p3, u0);
                        let q1 = bezier(p0, c1, c2, p3, u1);
                        let c_seg = mix_col(c_base, IVORY, f1 * 0.65);
                        lu.trait_(q0, q1, (1.2 + 2.4 * f1) * rs, col(c_seg, 0.16 + 0.52 * f1 * f1), [Rond; 2]);
                    }
                    let head = bezier(p0, c1, c2, p3, u_head);
                    let hr = 7.2 * rs;
                    lu.poser(halo(b, SOMA), mat_xform(head, 0.0, hr, hr), clair(0.85));
                }
                2 => {
                    let dist = ((pb.X - pa.X).powi(2) + (pb.Y - pa.Y).powi(2)).sqrt();
                    let sag = (dist * 0.13).min(78.0 * rs);
                    let sway_x = wind_at((pa.X + pb.X) * 0.5, t, rs);
                    let base_p = catenary_pt(pa, pb, sag, sway_x, u);
                    let fp = Vector2::new(
                        base_p.X + (t * 2.4 + idx_hint as f32 * 1.9).sin() * 4.5 * rs,
                        base_p.Y + (t * 3.1 + idx_hint as f32 * 2.3).cos() * 3.8 * rs,
                    );
                    let br_rad = (14.0 + 4.0 * (t * 4.0 + idx_hint as f32).sin()) * rs;
                    lu.poser(&lu.halos[idx_hint % 4], mat_xform(fp, 0.0, br_rad, br_rad), clair(0.95));
                    let cr = 5.5 * rs;
                    lu.poser(halo(a, ETOILE), mat_xform(fp, 0.0, cr, cr), clair(0.92));
                }
                5 => {
                    for k in (0..4).rev() {
                        let uk = (u - 0.05 * k as f32).max(0.0);
                        let q = Vector2::new(pa.X + (pb.X - pa.X) * uk, pa.Y + (pb.Y - pa.Y) * uk);
                        lu.disque(q, (2.6 + 1.1 * k as f32) * rs * if k == 0 { 1.0 } else { 0.7 }, col(if k == 0 { IVORY } else { EMBER }, 0.90 - 0.22 * k as f32));
                    }
                }
                3 => {
                    let head = Vector2::new(pa.X + (pb.X - pa.X) * u, pa.Y + (pb.Y - pa.Y) * u);
                    cercle(head, 0.0, 5.2 * rs, 5.2 * rs, (1.1 * rs).max(0.7), col(TOPO_LINE, 0.72), &[]);
                    lu.disque(head, 2.2 * rs, col(IVORY, 0.90));
                }
                _ => {
                    let u_tail = (u - 0.22).max(0.0);
                    let head = Vector2::new(pa.X + (pb.X - pa.X) * u, pa.Y + (pb.Y - pa.Y) * u);
                    let tail = Vector2::new(pa.X + (pb.X - pa.X) * u_tail, pa.Y + (pb.Y - pa.Y) * u_tail);
                    lu.barre(TRAINEE_OR, tail, head, (2.2 * rs).max(1.0), clair(0.88));
                    lu.disque(head, 2.2 * rs, col(IVORY, 0.85));
                }
            }
        };

        for (pi, pl) in app.pulses.iter().enumerate() {
            draw_pulse_at(pl.a, pl.b, pl.u, pi);
        }
        for (bi, bp) in app.burst_pulses.iter().enumerate() {
            draw_pulse_at(bp.a, bp.b, bp.u, bi + 32);
        }
        for rp in &app.ripples {
            let k = (rp.age / rp.dur).min(1.0);
            let fade = (1.0 - k).powi(2) * (k * 5.0).min(1.0);
            let nd = &app.g.nodes[rp.node];
            let (p, _) = mnode(rp.node);
            let rad = nd.r * rn * (1.5 + k * 4.8);
            let rc = match pulses_st {
                1 => mix_col(nd.c, BIO_TINT, 0.45),
                3 => TOPO_LINE,
                4 => GOLD_LEAF,
                5 => EMBER,
                _ => mix_col(nd.c, IVORY, 0.45),
            };
            cercle(p, 0.0, rad, rad, (1.1 * rs).max(0.6), col(rc, fade * 0.28), &[]);
        }
    }

    // 11. Gouttes de rosée qui tombent (mode Bokeh)
    if links_st == 2 && app.cfg.on(1) {
        for d in &app.drops {
            let f = (d.age / d.dur).min(1.0);
            let fade = (1.0 - f).max(0.0) * (f * 6.0).min(1.0);
            let dp = map(Vector2::new(d.x, d.y));
            lu.ellipse(dp, 1.9 * rs, 3.1 * rs, col(d.c, fade * 0.42));
            lu.disque(Vector2::new(dp.X, dp.Y + 0.6 * rs), 1.0 * rs, col(IVORY, fade * 0.65));
        }
    }

    // 12. Grands diaphragmes polygonaux de bokeh d'avant-plan (mode Bokeh)
    if app.cfg.on(4) && links_st == 2 && !image {
        lu.vider();
        for (k, b) in app.bokeh.iter().enumerate() {
            let x = (b[0] + t * b[3] * 0.0035).rem_euclid(1.0);
            let y = (b[1] + 0.022 * (t * 0.07 + b[4] * 6.28).sin()).rem_euclid(1.0);
            let r = (36.0 + 105.0 * b[2]) * rs;
            let br = &tg.bokeh_lens[k % 4];
            let p = Vector2::new(x * wf, y * hf);
            rt.SetTransform(&mat_xform(p, b[4] * 6.28 + t * 0.04, r, r));
            br.SetOpacity(0.36 + 0.40 * (0.5 + 0.5 * (t * 0.08 + b[4] * 9.0).sin()));
            rt.FillGeometry(&tg.heptagon, br, None);
            rt.SetTransform(&IDENTITY);
        }
    }

    // 13. Étoiles filantes soyeuses
    if app.cfg.on(5) && !image {
        for mt in &app.meteors {
            let f = (mt.age / mt.dur).min(1.0);
            let fade = (1.0 - f).max(0.0) * (f * 7.0).min(1.0);
            let head_g = Vector2::new(mt.x + mt.vx * mt.age, mt.y + mt.vy * mt.age);
            let len = (mt.vx * mt.vx + mt.vy * mt.vy).sqrt().max(1.0);
            let tail_g = Vector2::new(head_g.X - mt.vx / len * 290.0, head_g.Y - mt.vy / len * 290.0);
            let (head, tail) = (map(head_g), map(tail_g));
            lu.barre(TRAINEE, tail, head, (2.4 * rs).max(1.0), clair(fade * 0.85));
            lu.disque(head, 2.8 * rs, col(IVORY, fade * 0.90));
        }
    }
    lu.vider();

    // 14. Cycle jour / nuit automatique (si activé)
    if app.cfg.auto_daynight {
        let h = app.day_hour;
        // 0..6h très doux, 7..17h neutre, 18..21h ambre léger, 22..24h sombre
        let night_dim = if h < 6.0 || h >= 22.0 {
            0.34
        } else if h < 8.0 {
            0.34 * (1.0 - (h - 6.0) / 2.0)
        } else if h >= 19.0 {
            0.34 * ((h - 19.0) / 3.0)
        } else {
            0.0
        };
        if (17.5..=22.0).contains(&h) {
            let k = 1.0 - ((h - 19.75) / 2.25).abs();
            tg.solid.SetColor(&col([0.95, 0.56, 0.22], 0.08 * k.max(0.0)));
            rt.FillRectangle(&rect(0.0, 0.0, wf, hf), &tg.solid);
        }
        if night_dim > 0.005 {
            tg.solid.SetColor(&col([0.02, 0.03, 0.08], night_dim));
            rt.FillRectangle(&rect(0.0, 0.0, wf, hf), &tg.solid);
        }
    }

    // Voile de teinte et luminosité (réglages manuels du menu)
    if app.cfg.tint > 0 {
        tg.solid.SetColor(&col(TINTS[app.cfg.tint], 0.15));
        rt.FillRectangle(&rect(0.0, 0.0, wf, hf), &tg.solid);
    }
    crate::effets::dessiner(&rt, &tg.solid, wf, hf);
    if app.cfg.bright > 0 {
        tg.solid.SetColor(&col([0.0, 0.0, 0.0], 1.0 - BRIGHTS[app.cfg.bright]));
        rt.FillRectangle(&rect(0.0, 0.0, wf, hf), &tg.solid);
    }

    // Fondu doux au changement de style / mixeur / panorama
    if app.fade > 0.001 {
        let smooth = app.fade * app.fade * (3.0 - 2.0 * app.fade);
        tg.solid.SetColor(&col([0.008, 0.012, 0.022], smooth * 0.72));
        rt.FillRectangle(&rect(0.0, 0.0, wf, hf), &tg.solid);
    }

    if app.cfg.on(9) {
        rt.FillRectangle(&rect(0.0, 0.0, wf, hf), &tg.vig);
    }

    crate::fondu::poser(rt);
    match rt.EndDraw(None, None) {
        Err(e) => e.code() == HRESULT(0x8899000Cu32 as i32),
        Ok(()) => false,
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Temps processeur consommé par le fil appelant (noyau + programme), en millisecondes.
    pub unsafe fn temps_du_fil() -> f64 {
        use windows::Win32::System::Threading::{GetCurrentThread, GetThreadTimes};
        let mut t = [FILETIME::default(); 4];
        let [a, b, noyau, programme] = &mut t;
        GetThreadTimes(GetCurrentThread(), a, b, noyau, programme).unwrap();
        let ms = |f: &FILETIME| ((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) as f64 / 10_000.0;
        ms(&t[2]) + ms(&t[3])
    }

    /// 80 nœuds (8 pôles, une couleur chacun) et 200 liens, dans le format de graphe.txt.
    fn graphe_fictif() -> Graph {
        let couleurs = ["224 82 82", "224 177 82", "177 224 82", "82 224 82", "224 82 177", "166 138 232", "82 224 177", "82 177 224"];
        let mut s = String::from("3840 2160 80 200\n");
        for i in 0..80 {
            let (x, y) = (220 + (i * 7 % 80) * 43, 160 + (i * 37 % 80) * 23);
            let (r, hub) = if i < 8 { (20.0, 1) } else { (7.3 + (i % 5) as f32 * 0.8, 0) };
            s += &format!("{x} {y} {r} {} {hub}\n", couleurs[i % 8]);
        }
        for k in 0..200 {
            let a = k % 80;
            s += &format!("{a} {}\n", (a + [8, 13, 29][k / 80]) % 80);
        }
        parse(&s)
    }

    #[test]
    fn graphe_aux_couleurs_du_theme_puis_aux_siennes() {
        let mut g = graphe_fictif();
        let origine: Vec<[f32; 3]> = g.nodes.iter().map(|n| n.c).collect();
        g.accorder(Some([0xff0000, 0x00ff00, 0x0000ff, 0xffffff, 0x000000]));
        // Titre, bordure, texte doux, texte, puis de nouveau titre ; un même groupe garde une même couleur.
        assert_eq!([0, 1, 2, 3, 4, 8].map(|i| g.nodes[i].c), [[1.0, 0.0, 0.0], [1.0; 3], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, 0.0]]);
        g.accorder(None);
        assert!(g.nodes.iter().map(|n| n.c).eq(origine));
    }

    #[test]
    fn style_neutre_sauf_s_il_est_ecrit() {
        let theme = |t: &str, base| crate::themes::lire(&format!("format=1\nid=\"moi.a\"\nnom=\"a\"\n{t}"), "a", std::path::Path::new("absent"), base).unwrap();
        let suivre = |t: &str, base| {
            let mut c = Cfg::DEFAULT;
            suivre_theme(&mut c, &theme(t, base));
            c
        };
        let neutre = suivre("", None);
        assert!(neutre.style == 0 && !neutre.on(0) && !neutre.on(6) && !neutre.on(8) && neutre.on(1));
        for (t, base, style) in [("style=5", None, 5), ("style=0", None, 0), ("", Some(3), 3)] {
            let mut attendu = Cfg::DEFAULT;
            apply_style_preset(&mut attendu, style);
            assert!(suivre(t, base) == attendu, "{t} {base:?}");
        }
    }

    /// Repère relatif, pour comparer deux versions du rendu sur la même machine : ce n'est pas la consommation
    /// réelle. L'image est calculée sans carte graphique, et les fils de calcul de WARP ne sont pas comptés.
    /// `cargo test --release cout_du_rendu -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn cout_du_rendu() {
        use windows::Win32::Graphics::Imaging::{GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnDemand};
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        const IMAGES: u32 = 200;
        unsafe {
            crate::config::sans_dossier();
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).unwrap();
            let rtp = D2D1_RENDER_TARGET_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let g = Rc::new(graphe_fictif());
            let neb = Rc::new(vec![0u8; creation::NW * creation::NH * 4]);
            // La 4K en taille grande : la planche la plus chargée.
            for (w, h, taille) in [(2560u32, 1440u32, None), (3840, 2160, Some(2))] {
                println!("{w} × {h}");
                let image = commun::wic().unwrap().CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnDemand).unwrap();
                commun::hors_ecran(factory.CreateWicBitmapRenderTarget(&image, &rtp).unwrap());
                let vue = View { rc: RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 }, w, h, pano: None };
                for style in 0..STYLES.len() {
                    commun::choisir_theme(style);
                    let mut c = Cfg::DEFAULT;
                    apply_style_preset(&mut c, style);
                    c.size = taille.unwrap_or(c.size);
                    let mut sim = Sim::new(c, g.clone(), neb.clone());
                    let cible = create_target(&sim, &factory, HWND::default(), &vue).unwrap();
                    // Hors mesure : le décor se charge à la première image.
                    for _ in 0..5 {
                        sim.step(1.0 / 16.0);
                        assert!(!render(&sim, &cible, &vue));
                    }
                    crate::lutins::COMPTE.set((0, 0));
                    let debut = temps_du_fil();
                    for _ in 0..IMAGES {
                        sim.step(1.0 / 16.0);
                        assert!(!render(&sim, &cible, &vue));
                    }
                    let duree = (temps_du_fil() - debut) / IMAGES as f64;
                    let (lutins, traces) = crate::lutins::COMPTE.get();
                    let n = IMAGES as usize;
                    println!("style {style} : {duree:.2} ms, {} lutins et {} anneaux sans image par image ({})", lutins / n, traces / n, STYLES[style]);
                }
            }
        }
    }
}
