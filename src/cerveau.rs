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

pub struct Node {
    x: f32,
    y: f32,
    r: f32,
    c: [f32; 3],
    hub: bool,
    ph: f32,
}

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
        nodes.push(Node { x, y, r: r * 1.5, c, hub, ph: i as f32 * 1.713 });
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
    Graph { w, h, nodes, edges, adj }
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
    decor: std::cell::OnceCell<Option<ID2D1Bitmap>>, // chargé au premier usage
    bg: [ID2D1RadialGradientBrush; 6],
    vig: ID2D1RadialGradientBrush,
    bokeh_astro: [ID2D1RadialGradientBrush; 3],
    bokeh_bio: [ID2D1RadialGradientBrush; 3],
    bokeh_lens: [ID2D1RadialGradientBrush; 4],
    glow_star: Vec<ID2D1RadialGradientBrush>,
    glow_soma: Vec<ID2D1RadialGradientBrush>,
    glow_lens: Vec<ID2D1RadialGradientBrush>,
    spindle: Vec<ID2D1RadialGradientBrush>,
    halo: Vec<Option<ID2D1RadialGradientBrush>>,
    edge_astro: Vec<ID2D1LinearGradientBrush>,
    trail_grad: ID2D1LinearGradientBrush,
    gold_grad: ID2D1LinearGradientBrush,
    fringe_warm: ID2D1RadialGradientBrush,
    fringe_cool: ID2D1RadialGradientBrush,
    heptagon: ID2D1PathGeometry,
    astro_dash: ID2D1StrokeStyle,
    topo_dash: ID2D1StrokeStyle,
    round_stroke: ID2D1StrokeStyle,
    solid: ID2D1SolidColorBrush,
    back: Option<ID2D1Bitmap>,
}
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

thread_local! {
    /// Les dégradés identiques (même couleur de nœud) sont partagés : chacun prend de la mémoire graphique.
    /// Vidé à chaque création de cible, à laquelle ils appartiennent.
    static DEGRADES: std::cell::RefCell<std::collections::HashMap<Vec<u32>, ID2D1GradientStopCollection>> = Default::default();
}

unsafe fn degrade(rt: &ID2D1RenderTarget, stops: &[(f32, [f32; 3], f32)]) -> Result<ID2D1GradientStopCollection> {
    let cle: Vec<u32> = stops.iter().flat_map(|&(p, c, a)| [p, c[0], c[1], c[2], a].map(f32::to_bits)).collect();
    if let Some(d) = DEGRADES.with(|d| d.borrow().get(&cle).cloned()) {
        return Ok(d);
    }
    let gs: Vec<D2D1_GRADIENT_STOP> =
        stops.iter().map(|&(p, c, a)| D2D1_GRADIENT_STOP { position: p, color: col(c, a) }).collect();
    let d = rt.CreateGradientStopCollection(&gs, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
    DEGRADES.with(|m| m.borrow_mut().insert(cle, d.clone()));
    Ok(d)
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

unsafe fn linear(
    rt: &ID2D1RenderTarget,
    stops: &[(f32, [f32; 3], f32)],
) -> Result<ID2D1LinearGradientBrush> {
    let coll = degrade(rt, stops)?;
    let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
        startPoint: Vector2::new(0.0, 0.0),
        endPoint: Vector2::new(100.0, 0.0),
    };
    rt.CreateLinearGradientBrush(&props, None, &coll)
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
    DEGRADES.with(|d| d.borrow_mut().clear());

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
    let make_lens = |c: [f32; 3]| -> Result<ID2D1RadialGradientBrush> {
        radial(&rt, z, 1.0, 1.0, &[(0.0, c, 0.03), (0.74, c, 0.08), (0.92, c, 0.20), (1.0, c, 0.0)])
    };
    let bokeh_lens = [
        make_lens(BOKEH_LENS[0])?,
        make_lens(BOKEH_LENS[1])?,
        make_lens(BOKEH_LENS[2])?,
        make_lens(BOKEH_LENS[3])?,
    ];

    let mut glow_star = Vec::with_capacity(app.g.nodes.len());
    let mut glow_soma = Vec::with_capacity(app.g.nodes.len());
    let mut glow_lens = Vec::with_capacity(app.g.nodes.len());
    let mut spindle = Vec::with_capacity(app.g.nodes.len());
    let mut halo = Vec::with_capacity(app.g.nodes.len());

    for nd in &app.g.nodes {
        let pastel = mix_col(nd.c, IVORY, 0.40);
        let bio = mix_col(nd.c, BIO_TINT, 0.34);
        let warm = mix_col(nd.c, CHAMPAGNE, 0.42);

        glow_star.push(radial(
            &rt,
            z,
            1.0,
            1.0,
            &[(0.0, IVORY, 0.96), (0.18, pastel, 0.72), (0.48, nd.c, 0.24), (1.0, nd.c, 0.0)],
        )?);
        glow_soma.push(radial(
            &rt,
            z,
            1.0,
            1.0,
            &[(0.0, IVORY, 0.75), (0.30, bio, 0.42), (0.72, bio, 0.26), (0.90, nd.c, 0.12), (1.0, nd.c, 0.0)],
        )?);
        glow_lens.push(radial(
            &rt,
            z,
            1.0,
            1.0,
            &[(0.0, warm, 0.18), (0.64, warm, 0.26), (0.88, IVORY, 0.62), (0.96, warm, 0.30), (1.0, warm, 0.0)],
        )?);
        spindle.push(radial(
            &rt,
            z,
            1.0,
            1.0,
            &[(0.0, IVORY, 0.85), (0.35, pastel, 0.40), (1.0, pastel, 0.0)],
        )?);
        halo.push(if nd.hub {
            Some(radial(&rt, z, 100.0, 100.0, &[(0.0, pastel, 0.28), (0.48, nd.c, 0.09), (1.0, nd.c, 0.0)])?)
        } else {
            None
        });
    }

    let mut edge_astro = Vec::with_capacity(app.g.edges.len());
    for &(a, b) in &app.g.edges {
        let ca = mix_col(app.g.nodes[a].c, IVORY, 0.38);
        let cb = mix_col(app.g.nodes[b].c, IVORY, 0.38);
        let cm = mix_col(ca, cb, 0.5);
        let hi = if app.g.nodes[a].hub || app.g.nodes[b].hub { 0.34 } else { 0.23 };
        edge_astro.push(linear(
            &rt,
            &[(0.0, ca, hi), (0.28, ca, 0.045), (0.50, cm, 0.018), (0.72, cb, 0.045), (1.0, cb, hi)],
        )?);
    }

    let trail_grad = linear(&rt, &[(0.0, IVORY, 0.0), (0.55, CHAMPAGNE, 0.22), (1.0, IVORY, 0.72)])?;
    let gold_grad = linear(&rt, &[(0.0, GOLD_LEAF, 0.0), (0.55, GOLD_LEAF, 0.48), (1.0, IVORY, 0.85)])?;
    let fringe_warm = radial(
        &rt,
        z,
        1.0,
        1.0,
        &[(0.0, ROSE_FRINGE, 0.05), (0.84, ROSE_FRINGE, 0.24), (0.96, ROSE_FRINGE, 0.10), (1.0, ROSE_FRINGE, 0.0)],
    )?;
    let fringe_cool = radial(
        &rt,
        z,
        1.0,
        1.0,
        &[(0.0, OPAL_FRINGE, 0.05), (0.84, OPAL_FRINGE, 0.24), (0.96, OPAL_FRINGE, 0.10), (1.0, OPAL_FRINGE, 0.0)],
    )?;

    // Les pinceaux gardent leurs dégradés : la table n'a plus à les retenir.
    DEGRADES.with(|d| d.borrow_mut().clear());

    let heptagon = make_soft_heptagon(factory)?;

    let dash_props = D2D1_STROKE_STYLE_PROPERTIES {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        dashCap: D2D1_CAP_STYLE_ROUND,
        lineJoin: D2D1_LINE_JOIN_ROUND,
        miterLimit: 2.0,
        dashStyle: D2D1_DASH_STYLE_CUSTOM,
        dashOffset: 0.0,
    };
    let astro_dash = factory.CreateStrokeStyle(&dash_props, Some(&[6.5, 4.0, 1.4, 4.0]))?;
    let topo_dash = factory.CreateStrokeStyle(&dash_props, Some(&[10.0, 5.5]))?;

    let round_props = D2D1_STROKE_STYLE_PROPERTIES {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        dashCap: D2D1_CAP_STYLE_ROUND,
        lineJoin: D2D1_LINE_JOIN_ROUND,
        miterLimit: 2.0,
        dashStyle: D2D1_DASH_STYLE_SOLID,
        dashOffset: 0.0,
    };
    let round_stroke = factory.CreateStrokeStyle(&round_props, None)?;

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
    let decor = std::cell::OnceCell::new();

    Ok(Target {
        gear,
        decor,
        rt,
        bg,
        vig,
        bokeh_astro,
        bokeh_bio,
        bokeh_lens,
        glow_star,
        glow_soma,
        glow_lens,
        spindle,
        halo,
        edge_astro,
        trail_grad,
        gold_grad,
        fringe_warm,
        fringe_cool,
        heptagon,
        astro_dash,
        topo_dash,
        round_stroke,
        solid,
        back,
    })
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
    let rnd_st = Some(&tg.round_stroke);
    let unit_el = el(Vector2::new(0.0, 0.0), 1.0);

    let map = |p: Vector2| Vector2::new(p.X * sx_sc + ox, p.Y * sy_sc + oy);
    let mnode = |idx: usize| node_screen_pos(app, idx, sx_sc, sy_sc, ox, oy, cur, rs);

    rt.BeginDraw();
    rt.Clear(Some(&col([0.008, 0.014, 0.026], 1.0) as *const D2D1_COLOR_F));
    rt.FillRectangle(&rect(0.0, 0.0, wf, hf), &tg.bg[style]);

    // 0 bis. Décor en image du thème (couvre l'écran, ou tout le panorama). Avec lui, les fonds dessinés
    // (poussière, bokeh, météores, profondeur) s'effacent et la nébuleuse s'atténue.
    let (l, tp, w, h) = match scr.pano {
        Some((dx, dy, dw, dh)) => (dx - scr.rc.left as f32, dy - scr.rc.top as f32, dw, dh),
        None => (0.0, 0.0, wf, hf),
    };
    let decor = tg.decor.get_or_init(|| commun::image_theme(rt, "cerveau")).as_ref();
    let image = decor.is_some();
    match decor {
        Some(img) => commun::couvrir(rt, img, rect(l, tp, l + w, tp + h), 0.92),
        // Décor provisoire du steampunk sans son image : deux grands rouages
        None if style == 5 && commun::theme() == "steampunk" => {
            for &(cx, cy, r, sp) in &[(0.06f32, 0.88f32, 0.46f32, 0.012f32), (0.96, 0.08, 0.36, -0.017)] {
                rt.SetTransform(&mat_xform(Vector2::new(l + cx * w, tp + cy * h), t * sp, r * h, r * h));
                tg.solid.SetColor(&col(BRASS, 0.09));
                rt.FillGeometry(&tg.gear, &tg.solid, None);
                rt.SetTransform(&IDENTITY);
            }
        }
        None => {}
    }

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
            tg.solid.SetColor(&col(base_c, a));
            let rad = (0.55 + 1.15 * s[3]) * rs.max(0.6);
            rt.FillEllipse(&el(Vector2::new(sx, sy), rad), &tg.solid);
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
                tg.solid.SetColor(&col(c, 0.04));
                rt.DrawLine(gp(app.pos[a]), gp(app.pos[b]), &tg.solid, (0.95 * rs).max(0.6), rnd_st);
            }
        }
        for (i2, nd) in app.g.nodes.iter().enumerate() {
            if nodes_st == 2 && !nd.hub && i2 % 2 == 1 {
                continue;
            }
            let p = gp(app.pos[i2]);
            let r = nd.r * rn * gz * if nodes_st == 2 { 4.2 } else { 2.6 };
            if nodes_st == 2 {
                let br = &tg.bokeh_lens[i2 % 4];
                rt.SetTransform(&mat_xform(p, t * 0.03 + nd.ph, r, r));
                br.SetOpacity(0.50);
                rt.FillGeometry(&tg.heptagon, br, None);
                rt.SetTransform(&IDENTITY);
            } else if nodes_st == 4 {
                tg.solid.SetColor(&col(GOLD_LEAF, 0.04));
                rt.FillEllipse(&el(p, r), &tg.solid);
            } else {
                let br = &tg.glow_star[i2];
                rt.SetTransform(&mat_xform(p, 0.0, r, r));
                br.SetOpacity(0.14);
                rt.FillEllipse(&unit_el, br);
                rt.SetTransform(&IDENTITY);
            }
        }
    }

    // 4. Brume / bokeh d'arrière-plan (élément 4)
    if app.cfg.on(4) && links_st != 2 && !image {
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
            tg.solid.SetColor(&col(IVORY, 0.075));
            for s in 1..=12 {
                let u = s as f32 / 12.0;
                let v = 1.0 - u;
                let cur = Vector2::new(
                    v * v * pa.X + 2.0 * v * u * ctrl.X + u * u * pb.X,
                    v * v * pa.Y + 2.0 * v * u * ctrl.Y + u * u * pb.Y,
                );
                rt.DrawLine(prev, cur, &tg.solid, (0.75 * rs).max(0.5), Some(&tg.astro_dash));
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
                let rad = nd.r * rn * (1.7 + lv as f32 * 1.45) * wave;
                let a = (0.24 - lv as f32 * 0.038).max(0.05) + 0.14 * e * (1.0 - frac);
                tg.solid.SetColor(&col(lc, a));
                let rot = nd.ph + 0.06 * (t * 0.12 + nd.ph).sin();
                rt.SetTransform(&mat_xform(p, rot, rad * (1.16 + 0.06 * (lv as f32 * 1.3).sin()), rad * 0.88));
                rt.DrawEllipse(
                    &unit_el,
                    &tg.solid,
                    ((if lv == 0 { 1.35 } else { 0.85 }) * rs / rad.max(1.0)).max(0.008),
                    if lv % 2 == 1 { Some(&tg.topo_dash) } else { None },
                );
                rt.SetTransform(&IDENTITY);
            }
        }
    }

    // 7. Liens (pilotés par mix_links)
    if app.cfg.on(1) {
        match links_st {
            // Astrolabe : liens fondus au centre + repères d'arpentage
            0 => {
                let lw = (1.3 * rs).max(0.8);
                for (ei, &(a, b)) in app.g.edges.iter().enumerate() {
                    let (pa, ha) = mnode(a);
                    let (pb, hb) = mnode(b);
                    let e = app.energy[a].max(app.energy[b]).max(ha.max(hb) * 0.6).min(1.0);
                    let br = &tg.edge_astro[ei];
                    br.SetStartPoint(pa);
                    br.SetEndPoint(pb);
                    br.SetOpacity((0.85 + 0.65 * e).min(1.0));
                    rt.DrawLine(pa, pb, br, lw * (1.0 + 0.35 * e), rnd_st);

                    if app.g.nodes[a].hub || app.g.nodes[b].hub {
                        let (dx, dy) = (pb.X - pa.X, pb.Y - pa.Y);
                        let len = (dx * dx + dy * dy).sqrt().max(1.0);
                        if len > 90.0 * rs {
                            let (nx, ny) = (-dy / len * 3.2 * rs, dx / len * 3.2 * rs);
                            let u = if app.g.nodes[a].hub { 0.16 } else { 0.84 };
                            let tp = Vector2::new(pa.X + dx * u, pa.Y + dy * u);
                            tg.solid.SetColor(&col(IVORY, 0.16 + 0.18 * e));
                            rt.DrawLine(
                                Vector2::new(tp.X - nx, tp.Y - ny),
                                Vector2::new(tp.X + nx, tp.Y + ny),
                                &tg.solid,
                                (0.8 * rs).max(0.5),
                                rnd_st,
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
                        tg.solid.SetColor(&col(ca, 0.14 + 0.18 * app.energy[a].min(1.0)));
                        rt.DrawLine(Vector2::new(pa.X + nrm.X * off, pa.Y + nrm.Y * off), p_join, &tg.solid, base_w * 0.85, rnd_st);
                        rt.DrawLine(Vector2::new(pa.X - nrm.X * off, pa.Y - nrm.Y * off), p_join, &tg.solid, base_w * 0.85, rnd_st);
                    }
                    if nb.hub || nb.r > 12.0 {
                        let p_join = bezier(pa, c1, c2, pb, 0.86);
                        let off = nb.r * rn * 0.55;
                        tg.solid.SetColor(&col(cb, 0.14 + 0.18 * app.energy[b].min(1.0)));
                        rt.DrawLine(Vector2::new(pb.X + nrm.X * off, pb.Y + nrm.Y * off), p_join, &tg.solid, base_w * 0.85, rnd_st);
                        rt.DrawLine(Vector2::new(pb.X - nrm.X * off, pb.Y - nrm.Y * off), p_join, &tg.solid, base_w * 0.85, rnd_st);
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
                        tg.solid.SetColor(&col(c, alpha));
                        rt.DrawLine(prev, cur, &tg.solid, w, rnd_st);

                        // Gainage de myéline translucide sur les grandes artères neuronales
                        if myelin && (s == 2 || s == 4 || s == 6) {
                            tg.solid.SetColor(&col(mix_col(c, IVORY, 0.45), 0.10 + 0.18 * e));
                            rt.DrawLine(prev, cur, &tg.solid, base_w * 3.1, rnd_st);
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
                        tg.solid.SetColor(&col(mix_col(ca, cb, um), end_fade));
                        rt.DrawLine(prev, cur, &tg.solid, fw, rnd_st);
                        prev = cur;
                    }

                    if dist > 85.0 * rs {
                        // Une perle glisse très lentement vers le point bas du fil
                        let slide_u = 0.22 + 0.28 * (0.5 + 0.5 * (t * 0.14 + ei as f32 * 0.7).sin());
                        for &du in &[slide_u, 0.50, 0.72] {
                            let dp = catenary_pt(pa, pb, sag, sway_x, du);
                            let dc = mix_col(ca, cb, du);
                            let dr = (1.6 + if (du - 0.5).abs() < 0.05 { 0.75 } else { 0.0 }) * rs;
                            tg.solid.SetColor(&col(dc, 0.22 + 0.25 * e));
                            rt.FillEllipse(&el(dp, dr * 1.8), &tg.solid);
                            tg.solid.SetColor(&col(IVORY, 0.52 + 0.30 * e));
                            rt.FillEllipse(&el(Vector2::new(dp.X - dr * 0.25, dp.Y - dr * 0.25), dr * 0.65), &tg.solid);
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
                    tg.solid.SetColor(&col(c, 0.14 + 0.24 * e));
                    rt.DrawLine(pa, pb, &tg.solid, lw, Some(&tg.topo_dash));
                }
            }
            // Horlogerie : tringles de laiton avec rivets
            5 => {
                for &(a, b) in &app.g.edges {
                    let (pa, ha) = mnode(a);
                    let (pb, hb) = mnode(b);
                    let e = app.energy[a].max(app.energy[b]).max(ha.max(hb) * 0.6).min(1.0);
                    tg.solid.SetColor(&col(BRASS_DARK, 0.30 + 0.20 * e));
                    rt.DrawLine(pa, pb, &tg.solid, (3.2 * rs).max(1.8), rnd_st);
                    tg.solid.SetColor(&col(BRASS_LIGHT, 0.26 + 0.34 * e));
                    rt.DrawLine(pa, pb, &tg.solid, (0.9 * rs).max(0.6), rnd_st);
                    tg.solid.SetColor(&col(BRASS_LIGHT, 0.45));
                    rt.FillEllipse(&el(Vector2::new((pa.X + pb.X) * 0.5, (pa.Y + pb.Y) * 0.5), 2.2 * rs), &tg.solid);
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
                        tg.solid.SetColor(&col(col_stroke, alpha * (0.65 + 0.35 * (um * PI).sin())));
                        rt.DrawLine(prev, cur, &tg.solid, brush_w.max(0.5), rnd_st);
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
                let p1 = Vector2::new(p.X + a0.cos() * l1, p.Y + a0.sin() * l1);
                let p2 = Vector2::new(p1.X + a1.cos() * l2, p1.Y + a1.sin() * l2);

                tg.solid.SetColor(&col(bio, base_a));
                rt.DrawLine(p, p1, &tg.solid, (1.85 * rs).max(0.9), rnd_st);
                tg.solid.SetColor(&col(bio, base_a * 0.78));
                rt.DrawLine(p1, p2, &tg.solid, (1.15 * rs).max(0.65), rnd_st);

                let lf = l2 * 0.62;
                let spine_tw = 0.5 + 0.5 * (t * 3.6 + di as f32 * 2.1 + nd.ph).sin();
                tg.solid.SetColor(&col(mix_col(bio, IVORY, 0.35 * e), base_a * 0.58));
                for sgn in [-1.0f32, 1.0] {
                    let af = a1 + sgn * d.fork;
                    let pf = Vector2::new(p2.X + af.cos() * lf, p2.Y + af.sin() * lf);
                    rt.DrawLine(p2, pf, &tg.solid, (0.75 * rs).max(0.5), rnd_st);
                    if e > 0.25 {
                        tg.solid.SetColor(&col(IVORY, e * 0.55 * spine_tw));
                        rt.FillEllipse(&el(pf, (1.2 + 0.7 * spine_tw) * rs), &tg.solid);
                        tg.solid.SetColor(&col(mix_col(bio, IVORY, 0.35 * e), base_a * 0.58));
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

        if let Some(h) = &tg.halo[i2] {
            let hr = nd.r * rn * (if nodes_st == 4 { 4.8 } else { 7.0 }) * breath;
            h.SetCenter(p);
            h.SetRadiusX(hr);
            h.SetRadiusY(hr);
            h.SetOpacity(if nodes_st == 4 { 0.28 } else { 1.0 });
            rt.FillEllipse(&el(p, hr), h);
        }

        match nodes_st {
            // Astrolabe
            0 => {
                if nd.hub && app.cfg.on(8) {
                    let pastel = mix_col(nd.c, IVORY, 0.45);
                    let r_in = nd.r * rn * 2.25;
                    let r_mid = nd.r * rn * 3.15;
                    let r_out = nd.r * rn * 4.05;

                    tg.solid.SetColor(&col(pastel, 0.16 + 0.12 * e));
                    rt.DrawEllipse(&el(p, r_in), &tg.solid, (0.85 * rs).max(0.6), None);

                    rt.SetTransform(&mat_xform(p, t * 0.10 + nd.ph, 1.0, 1.0));
                    tg.solid.SetColor(&col(pastel, 0.26));
                    rt.DrawEllipse(&el(Vector2::new(0.0, 0.0), r_mid), &tg.solid, (1.15 * rs).max(0.75), Some(&tg.astro_dash));

                    rt.SetTransform(&mat_xform(p, -t * 0.065 + nd.ph * 1.7, 1.0, 1.0));
                    tg.solid.SetColor(&col(IVORY, 0.14));
                    rt.DrawEllipse(&el(Vector2::new(0.0, 0.0), r_out), &tg.solid, (0.85 * rs).max(0.6), Some(&tg.astro_dash));
                    rt.SetTransform(&IDENTITY);

                    // Lunes orbitales + doux reflet d'éclipse
                    for &(spd, orb, lr) in &[(0.22f32, r_mid, 2.5f32), (-0.14, r_out, 1.8)] {
                        let ang = t * spd + nd.ph * 2.3;
                        let eclipse = 0.72 + 0.28 * ang.sin().abs();
                        let lp = Vector2::new(p.X + ang.cos() * orb, p.Y + ang.sin() * orb);
                        let g = &tg.glow_star[i2];
                        rt.SetTransform(&mat_xform(lp, 0.0, lr * 2.4 * rs, lr * 2.4 * rs));
                        g.SetOpacity(0.88 * eclipse);
                        rt.FillEllipse(&unit_el, g);
                        rt.SetTransform(&IDENTITY);
                    }
                }

                let gr = nd.r * rn * (2.8 + 0.65 * e) * breath;
                let g = &tg.glow_star[i2];
                rt.SetTransform(&mat_xform(p, 0.0, gr, gr));
                g.SetOpacity(0.95);
                rt.FillEllipse(&unit_el, g);

                if app.cfg.on(6) && (nd.hub || app.g.adj[i2].len() >= 3) {
                    let sl = nd.r * rn * (if nd.hub { 6.8 } else { 3.5 }) * (1.0 + 0.22 * e) * breath;
                    let sw = ((if nd.hub { 1.45 } else { 0.90 }) * rs).max(0.55);
                    let sp = &tg.spindle[i2];
                    sp.SetOpacity(if nd.hub { 0.56 } else { 0.36 });
                    rt.SetTransform(&mat_xform(p, 0.0, sl, sw));
                    rt.FillEllipse(&unit_el, sp);
                    rt.SetTransform(&mat_xform(p, 0.0, sw, sl));
                    rt.FillEllipse(&unit_el, sp);
                    if nd.hub {
                        sp.SetOpacity(0.28);
                        rt.SetTransform(&mat_xform(p, PI * 0.25, sl * 0.58, sw * 0.78));
                        rt.FillEllipse(&unit_el, sp);
                        rt.SetTransform(&mat_xform(p, PI * 0.25, sw * 0.78, sl * 0.58));
                        rt.FillEllipse(&unit_el, sp);
                    }
                }
                rt.SetTransform(&IDENTITY);
            }
            // Cortex
            1 => {
                let mr = nd.r * rn * (if nd.hub { 2.35 } else { 1.85 }) * (1.0 + 0.16 * e);
                let wob1 = 1.0 + 0.10 * (t * 0.65 + nd.ph).sin();
                let wob2 = 1.0 + 0.10 * (t * 0.58 + nd.ph * 1.4).cos();
                let gs = &tg.glow_soma[i2];
                gs.SetOpacity(0.78 + 0.20 * e);
                rt.SetTransform(&mat_xform(p, nd.ph + t * 0.12, mr * 1.18 * wob1, mr * 0.86 * wob2));
                rt.FillEllipse(&unit_el, gs);
                gs.SetOpacity(0.52 + 0.20 * e);
                rt.SetTransform(&mat_xform(p, nd.ph + 1.05 - t * 0.09, mr * 1.12 * wob2, mr * 0.84 * wob1));
                rt.FillEllipse(&unit_el, gs);

                let nuc_off = Vector2::new(p.X + nd.ph.cos() * mr * 0.12, p.Y + nd.ph.sin() * mr * 0.12);
                let nr = mr * 0.46;
                let gn = &tg.glow_star[i2];
                gn.SetOpacity(0.92);
                rt.SetTransform(&mat_xform(nuc_off, 0.0, nr, nr));
                rt.FillEllipse(&unit_el, gn);
                rt.SetTransform(&IDENTITY);

                if nd.hub && app.cfg.on(8) {
                    let bio = mix_col(nd.c, BIO_TINT, 0.42);
                    tg.solid.SetColor(&col(bio, 0.20 + 0.18 * e));
                    let env_r = mr * 1.45;
                    rt.SetTransform(&mat_xform(p, t * 0.14 + nd.ph, env_r * 1.14, env_r * 0.90));
                    rt.DrawEllipse(&unit_el, &tg.solid, (1.1 * rs / env_r.max(1.0)).max(0.012), None);
                    rt.SetTransform(&IDENTITY);
                }
            }
            // Bokeh f/1.2
            2 => {
                let lr = nd.r * rn * (if nd.hub { 2.35 } else { 1.95 }) * (1.0 + 0.14 * e) * breath;
                if nd.hub && app.cfg.on(8) {
                    let shift = (3.2 * rs).max(1.5);
                    let ang = t * 0.11 + nd.ph;
                    let (dx, dy) = (ang.cos() * shift, ang.sin() * shift);
                    tg.fringe_warm.SetOpacity(0.65 + 0.25 * e);
                    rt.SetTransform(&mat_xform(Vector2::new(p.X + dx, p.Y + dy), 0.0, lr * 1.06, lr * 1.06));
                    rt.FillEllipse(&unit_el, &tg.fringe_warm);
                    tg.fringe_cool.SetOpacity(0.65 + 0.25 * e);
                    rt.SetTransform(&mat_xform(Vector2::new(p.X - dx, p.Y - dy), 0.0, lr * 1.06, lr * 1.06));
                    rt.FillEllipse(&unit_el, &tg.fringe_cool);
                }
                let gl = &tg.glow_lens[i2];
                gl.SetOpacity(0.84 + 0.16 * e);
                rt.SetTransform(&mat_xform(p, 0.0, lr, lr));
                rt.FillEllipse(&unit_el, gl);

                let gs = &tg.glow_star[i2];
                let cr = lr * 0.48;
                gs.SetOpacity(0.55 + 0.30 * e);
                rt.SetTransform(&mat_xform(p, 0.0, cr, cr));
                rt.FillEllipse(&unit_el, gs);

                if app.cfg.on(6) {
                    let hl = Vector2::new(p.X - lr * 0.36, p.Y - lr * 0.36);
                    let hr = (lr * 0.20).max(1.2 * rs);
                    gs.SetOpacity(0.70);
                    rt.SetTransform(&mat_xform(hl, -PI * 0.25, hr * 1.35, hr * 0.75));
                    rt.FillEllipse(&unit_el, gs);
                }
                rt.SetTransform(&IDENTITY);
            }
            // Topographique : balise de sommet IGN
            3 => {
                let r = nd.r * rn * (if nd.hub { 0.85 } else { 0.58 }) * (1.0 + 0.18 * e);
                let lc = mix_col(nd.c, IVORY, 0.45);
                tg.solid.SetColor(&col(lc, 0.85 + 0.15 * e));
                rt.FillEllipse(&el(p, r), &tg.solid);
                if nd.hub {
                    tg.solid.SetColor(&col(TOPO_LINE, 0.55 + 0.30 * e));
                    rt.DrawEllipse(&el(p, r * 2.1), &tg.solid, (1.1 * rs).max(0.7), None);
                }
                if app.cfg.on(6) && nd.hub {
                    let sl = r * 3.4;
                    tg.solid.SetColor(&col(IVORY, 0.35));
                    rt.DrawLine(Vector2::new(p.X - sl, p.Y), Vector2::new(p.X + sl, p.Y), &tg.solid, (0.75 * rs).max(0.5), None);
                    rt.DrawLine(Vector2::new(p.X, p.Y - sl), Vector2::new(p.X, p.Y + sl), &tg.solid, (0.75 * rs).max(0.5), None);
                }
            }
            // Horlogerie : rouages engrenés, lampe au centre
            5 => {
                let r = nd.r * rn * (if nd.hub { 2.5 } else { 1.7 }) * (1.0 + 0.10 * e);
                let sens = if i2 % 2 == 0 { 1.0 } else { -1.0 };
                let tour = sens * t * (if nd.hub { 0.16 } else { 0.30 }) + nd.ph;
                rt.SetTransform(&mat_xform(p, tour, r, r));
                tg.solid.SetColor(&col(mix_col(BRASS, nd.c, 0.16), 0.90));
                rt.FillGeometry(&tg.gear, &tg.solid, None);
                rt.SetTransform(&IDENTITY);
                tg.solid.SetColor(&col(INK_WARM, 0.92));
                rt.FillEllipse(&el(p, r * 0.46), &tg.solid);
                let g = &tg.glow_star[i2];
                let lr = r * (0.55 + 0.35 * e);
                g.SetOpacity(0.70 + 0.30 * e);
                rt.SetTransform(&mat_xform(p, 0.0, lr, lr));
                rt.FillEllipse(&unit_el, g);
                rt.SetTransform(&IDENTITY);
                if nd.hub && app.cfg.on(8) {
                    tg.solid.SetColor(&col(BRASS_LIGHT, 0.30));
                    rt.SetTransform(&mat_xform(p, -t * 0.05 + nd.ph, 1.0, 1.0));
                    rt.DrawEllipse(&el(Vector2::new(0.0, 0.0), r * 1.6), &tg.solid, (1.2 * rs).max(0.8), Some(&tg.astro_dash));
                    rt.SetTransform(&IDENTITY);
                }
            }
            // Encre & feuille d'or (sumi-e)
            4 => {
                let r = nd.r * rn * (if nd.hub { 1.55 } else { 1.05 }) * (1.0 + 0.12 * e);
                // Tache d'encre chaude mate
                tg.solid.SetColor(&col(INK_WARM, 0.88));
                rt.FillEllipse(&el(p, r * 1.15), &tg.solid);
                // Légère lavis couleur pôle
                let wash = mix_col(nd.c, GOLD_LEAF, 0.52);
                tg.solid.SetColor(&col(wash, 0.28 + 0.32 * e));
                rt.FillEllipse(&el(p, r * 0.85), &tg.solid);
                // Cercle d'or brossé
                tg.solid.SetColor(&col(GOLD_LEAF, 0.58 + 0.32 * e));
                rt.DrawEllipse(&el(p, r * 1.22), &tg.solid, (if nd.hub { 1.6 } else { 1.0 } * rs).max(0.7), rnd_st);
                if nd.hub && app.cfg.on(8) {
                    rt.SetTransform(&mat_xform(p, t * 0.05 + nd.ph, r * 2.25, r * 2.15));
                    tg.solid.SetColor(&col(GOLD_LEAF, 0.24));
                    rt.DrawEllipse(&unit_el, &tg.solid, (0.9 * rs / (r * 2.2).max(1.0)).max(0.01), Some(&tg.astro_dash));
                    rt.SetTransform(&IDENTITY);
                }
                let core_r = r * 0.28;
                tg.solid.SetColor(&col(IVORY, 0.72 + 0.25 * e));
                rt.FillEllipse(&el(p, core_r), &tg.solid);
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
                    tg.trail_grad.SetStartPoint(tail);
                    tg.trail_grad.SetEndPoint(head);
                    tg.trail_grad.SetOpacity(0.75);
                    rt.DrawLine(tail, head, &tg.trail_grad, (2.3 * rs).max(1.1), rnd_st);
                    let g = &tg.glow_star[a];
                    let hr = 7.5 * rs;
                    rt.SetTransform(&mat_xform(head, 0.0, hr, hr));
                    g.SetOpacity(0.88);
                    rt.FillEllipse(&unit_el, g);
                    rt.SetTransform(&IDENTITY);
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
                        tg.solid.SetColor(&col(c_seg, 0.16 + 0.52 * f1 * f1));
                        rt.DrawLine(q0, q1, &tg.solid, (1.2 + 2.4 * f1) * rs, rnd_st);
                    }
                    let head = bezier(p0, c1, c2, p3, u_head);
                    let g = &tg.glow_soma[b];
                    let hr = 7.2 * rs;
                    rt.SetTransform(&mat_xform(head, 0.0, hr, hr));
                    g.SetOpacity(0.85);
                    rt.FillEllipse(&unit_el, g);
                    rt.SetTransform(&IDENTITY);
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
                    let bl = &tg.bokeh_lens[idx_hint % 4];
                    let br_rad = (14.0 + 4.0 * (t * 4.0 + idx_hint as f32).sin()) * rs;
                    rt.SetTransform(&mat_xform(fp, 0.0, br_rad, br_rad));
                    bl.SetOpacity(0.95);
                    rt.FillEllipse(&unit_el, bl);
                    let gs = &tg.glow_star[a];
                    let cr = 5.5 * rs;
                    rt.SetTransform(&mat_xform(fp, 0.0, cr, cr));
                    gs.SetOpacity(0.92);
                    rt.FillEllipse(&unit_el, gs);
                    rt.SetTransform(&IDENTITY);
                }
                5 => {
                    for k in (0..4).rev() {
                        let uk = (u - 0.05 * k as f32).max(0.0);
                        let q = Vector2::new(pa.X + (pb.X - pa.X) * uk, pa.Y + (pb.Y - pa.Y) * uk);
                        tg.solid.SetColor(&col(if k == 0 { IVORY } else { EMBER }, 0.90 - 0.22 * k as f32));
                        rt.FillEllipse(&el(q, (2.6 + 1.1 * k as f32) * rs * if k == 0 { 1.0 } else { 0.7 }), &tg.solid);
                    }
                }
                3 => {
                    let head = Vector2::new(pa.X + (pb.X - pa.X) * u, pa.Y + (pb.Y - pa.Y) * u);
                    tg.solid.SetColor(&col(TOPO_LINE, 0.72));
                    rt.DrawEllipse(&el(head, 5.2 * rs), &tg.solid, (1.1 * rs).max(0.7), None);
                    tg.solid.SetColor(&col(IVORY, 0.90));
                    rt.FillEllipse(&el(head, 2.2 * rs), &tg.solid);
                }
                _ => {
                    let u_tail = (u - 0.22).max(0.0);
                    let head = Vector2::new(pa.X + (pb.X - pa.X) * u, pa.Y + (pb.Y - pa.Y) * u);
                    let tail = Vector2::new(pa.X + (pb.X - pa.X) * u_tail, pa.Y + (pb.Y - pa.Y) * u_tail);
                    tg.gold_grad.SetStartPoint(tail);
                    tg.gold_grad.SetEndPoint(head);
                    tg.gold_grad.SetOpacity(0.88);
                    rt.DrawLine(tail, head, &tg.gold_grad, (2.2 * rs).max(1.0), rnd_st);
                    tg.solid.SetColor(&col(IVORY, 0.85));
                    rt.FillEllipse(&el(head, 2.2 * rs), &tg.solid);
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
            tg.solid.SetColor(&col(rc, fade * 0.28));
            rt.DrawEllipse(&el(p, rad), &tg.solid, (1.1 * rs).max(0.6), None);
        }
    }

    // 11. Gouttes de rosée qui tombent (mode Bokeh)
    if links_st == 2 && app.cfg.on(1) {
        for d in &app.drops {
            let f = (d.age / d.dur).min(1.0);
            let fade = (1.0 - f).max(0.0) * (f * 6.0).min(1.0);
            let dp = map(Vector2::new(d.x, d.y));
            tg.solid.SetColor(&col(d.c, fade * 0.42));
            rt.FillEllipse(&D2D1_ELLIPSE { point: dp, radiusX: 1.9 * rs, radiusY: 3.1 * rs }, &tg.solid);
            tg.solid.SetColor(&col(IVORY, fade * 0.65));
            rt.FillEllipse(&el(Vector2::new(dp.X, dp.Y + 0.6 * rs), 1.0 * rs), &tg.solid);
        }
    }

    // 12. Grands diaphragmes polygonaux de bokeh d'avant-plan (mode Bokeh)
    if app.cfg.on(4) && links_st == 2 && !image {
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
            tg.trail_grad.SetStartPoint(tail);
            tg.trail_grad.SetEndPoint(head);
            tg.trail_grad.SetOpacity(fade * 0.85);
            rt.DrawLine(tail, head, &tg.trail_grad, (2.4 * rs).max(1.0), rnd_st);
            tg.solid.SetColor(&col(IVORY, fade * 0.90));
            rt.FillEllipse(&el(head, 2.8 * rs), &tg.solid);
        }
    }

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
