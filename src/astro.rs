// Calculs astronomiques locaux : Soleil, Lune, planètes, et la station spatiale à partir de ses éléments
// orbitaux. Précision de l'ordre du dixième au demi-degré, largement assez pour un fond d'écran.
// Angles en degrés ; les instants sont des secondes depuis 1970 (UTC).
use std::f64::consts::TAU;

const TERRE: f64 = 6378.137; // km
const APLAT: f64 = 0.006_694_38; // carré de l'excentricité de la Terre

fn sin(a: f64) -> f64 {
    a.to_radians().sin()
}
fn cos(a: f64) -> f64 {
    a.to_radians().cos()
}
fn atan2(y: f64, x: f64) -> f64 {
    y.atan2(x).to_degrees()
}
fn modulo(a: f64) -> f64 {
    a.rem_euclid(360.0)
}

/// Jours juliens depuis le 1er janvier 2000 à midi.
pub fn jours(t: f64) -> f64 {
    t / 86400.0 + 2_440_587.5 - 2_451_545.0
}

/// Temps sidéral de Greenwich.
fn sideral(t: f64) -> f64 {
    modulo(280.460_618_37 + 360.985_647_366_29 * jours(t))
}

#[derive(Clone, Copy)]
pub struct Lieu {
    pub latitude: f64,
    pub longitude: f64,
}

/// Position dans le ciel : hauteur au-dessus de l'horizon, azimut depuis le nord vers l'est.
#[derive(Clone, Copy, Default, Debug)]
pub struct Position {
    pub hauteur: f64,
    pub azimut: f64,
}

/// Des coordonnées équatoriales de la date à celles de l'observateur.
pub fn horizontales(ascension: f64, declinaison: f64, t: f64, l: Lieu) -> Position {
    let h = sideral(t) + l.longitude - ascension;
    let (p, d) = (l.latitude, declinaison);
    let z = sin(p) * sin(d) + cos(p) * cos(d) * cos(h);
    Position {
        hauteur: z.clamp(-1.0, 1.0).asin().to_degrees(),
        azimut: modulo(atan2(-cos(d) * sin(h), sin(d) * cos(p) - cos(d) * cos(h) * sin(p))),
    }
}

/// Précession approchée : des coordonnées J2000 à celles de la date.
pub fn precession(ascension: f64, declinaison: f64, t: f64) -> (f64, f64) {
    let ans = jours(t) / 365.25;
    let d = declinaison.clamp(-89.0, 89.0);
    let a = ascension + (3.075 + 1.336 * sin(ascension) * d.to_radians().tan()) * 15.0 / 3600.0 * ans;
    (modulo(a), declinaison + 20.04 / 3600.0 * cos(ascension) * ans)
}

/// Longitude et latitude écliptiques vers ascension droite et déclinaison.
fn equatoriales(lon: f64, lat: f64, obliquite: f64) -> (f64, f64) {
    let a = atan2(sin(lon) * cos(obliquite) - lat.to_radians().tan() * sin(obliquite), cos(lon));
    let d = (sin(lat) * cos(obliquite) + cos(lat) * sin(obliquite) * sin(lon)).asin().to_degrees();
    (modulo(a), d)
}

fn longitude_soleil(t: f64) -> f64 {
    let n = jours(t);
    let g = 357.528 + 0.985_600_3 * n;
    modulo(280.460 + 0.985_647_4 * n + 1.915 * sin(g) + 0.020 * sin(2.0 * g))
}

fn soleil_equatorial(t: f64) -> (f64, f64) {
    equatoriales(longitude_soleil(t), 0.0, 23.439 - 0.000_000_4 * jours(t))
}

pub fn soleil(t: f64, l: Lieu) -> Position {
    let (a, d) = soleil_equatorial(t);
    horizontales(a, d, t, l)
}

pub struct Lune {
    pub position: Position,
    /// Part éclairée, de 0 à 1.
    pub eclairee: f64,
    pub croissante: bool,
}

fn kepler(anomalie: f64, e: f64) -> f64 {
    let m = modulo(anomalie).to_radians();
    let mut x = m;
    for _ in 0..8 {
        x -= (x - e * x.sin() - m) / (1.0 - e * x.cos());
    }
    x
}

pub fn lune(t: f64, l: Lieu) -> Lune {
    // Méthode de P. Schlyter, avec ses principales perturbations.
    let d = jours(t) + 1.5;
    let n = 125.1228 - 0.052_953_808_3 * d;
    let i = 5.1454;
    let w = 318.0634 + 0.164_357_322_3 * d;
    let (a, e) = (60.2666, 0.054_900);
    let m = 115.3654 + 13.064_992_950_9 * d;
    let ex = kepler(m, e);
    let (xv, yv) = (a * (ex.cos() - e), a * (1.0 - e * e).sqrt() * ex.sin());
    let (v, mut r) = (atan2(yv, xv), xv.hypot(yv));
    let xh = cos(n) * cos(v + w) - sin(n) * sin(v + w) * cos(i);
    let yh = sin(n) * cos(v + w) + cos(n) * sin(v + w) * cos(i);
    let zh = sin(v + w) * sin(i);
    let mut lon = atan2(yh, xh);
    let mut lat = atan2(zh, xh.hypot(yh));

    let ms = 356.0470 + 0.985_600_258_5 * d;
    let ls = ms + 282.9404 + 0.000_047_093_5 * d;
    let lm = m + w + n;
    let dm = lm - ls;
    let f = lm - n;
    lon += -1.274 * sin(m - 2.0 * dm) + 0.658 * sin(2.0 * dm) - 0.186 * sin(ms) - 0.059 * sin(2.0 * m - 2.0 * dm)
        - 0.057 * sin(m - 2.0 * dm + ms)
        + 0.053 * sin(m + 2.0 * dm)
        + 0.046 * sin(2.0 * dm - ms)
        + 0.041 * sin(m - ms)
        - 0.035 * sin(dm)
        - 0.031 * sin(m + ms)
        - 0.015 * sin(2.0 * f - 2.0 * dm)
        + 0.011 * sin(m - 4.0 * dm);
    lat += -0.173 * sin(f - 2.0 * dm) - 0.055 * sin(m - f - 2.0 * dm) - 0.046 * sin(m + f - 2.0 * dm) + 0.033 * sin(f + 2.0 * dm) + 0.017 * sin(2.0 * m + f);
    r += -0.58 * cos(m - 2.0 * dm) - 0.46 * cos(2.0 * dm);

    let (asc, dec) = equatoriales(lon, lat, 23.4393 - 0.000_000_356 * d);
    let mut position = horizontales(asc, dec, t, l);
    // La Lune est proche : vue d'ici, elle est plus basse que vue du centre de la Terre.
    position.hauteur -= (1.0 / r).asin().to_degrees() * cos(position.hauteur);
    let soleil = longitude_soleil(t);
    let ecart = (cos(lon - soleil) * cos(lat)).clamp(-1.0, 1.0).acos();
    Lune { position, eclairee: (1.0 - ecart.cos()) / 2.0, croissante: modulo(lon - soleil) < 180.0 }
}

/// Éléments képlériens approchés (JPL, 1800-2050) : a, e, i, L, périhélie, nœud, puis leurs variations par siècle.
const ORBITES: [[f64; 12]; 6] = [
    [0.387_099_27, 0.205_635_93, 7.004_979_02, 252.250_323_50, 77.457_796_28, 48.330_765_93, 0.000_000_37, 0.000_019_06, -0.005_947_49, 149_472.674_111_75, 0.160_476_89, -0.125_340_81],
    [0.723_335_66, 0.006_776_72, 3.394_676_05, 181.979_099_50, 131.602_467_18, 76.679_842_55, 0.000_003_90, -0.000_041_07, -0.000_788_90, 58_517.815_387_29, 0.002_683_29, -0.277_694_18],
    [1.000_002_61, 0.016_711_23, -0.000_015_31, 100.464_571_66, 102.937_681_93, 0.0, 0.000_005_62, -0.000_043_92, -0.012_946_68, 35_999.372_449_81, 0.323_273_64, 0.0],
    [1.523_710_34, 0.093_394_10, 1.849_691_42, -4.553_432_05, -23.943_629_59, 49.559_538_91, 0.000_018_47, 0.000_078_82, -0.008_131_31, 19_140.302_684_99, 0.444_410_88, -0.292_573_43],
    [5.202_887_00, 0.048_386_24, 1.304_396_95, 34.396_440_51, 14.728_479_83, 100.473_909_09, -0.000_116_07, -0.000_132_53, -0.001_837_14, 3_034.746_127_75, 0.212_526_68, 0.204_691_06],
    [9.536_675_94, 0.053_861_79, 2.485_991_87, 49.954_244_23, 92.598_878_31, 113.662_424_48, -0.001_250_60, -0.000_509_91, 0.001_936_09, 1_222.493_622_01, -0.418_972_16, -0.288_677_94],
];

/// Les planètes visibles à l'œil nu : nom et rang dans `ORBITES`.
pub const PLANETES: [(&str, usize); 5] = [("Mercure", 0), ("Vénus", 1), ("Mars", 3), ("Jupiter", 4), ("Saturne", 5)];

fn heliocentrique(k: usize, t: f64) -> [f64; 3] {
    let s = jours(t) / 36525.0;
    let v = |i: usize| ORBITES[k][i] + ORBITES[k][i + 6] * s;
    let (a, e, i, long, peri, noeud) = (v(0), v(1), v(2), v(3), v(4), v(5));
    let ex = kepler(long - peri, e);
    let (x, y) = (a * (ex.cos() - e), a * (1.0 - e * e).sqrt() * ex.sin());
    let w = peri - noeud;
    [
        (cos(w) * cos(noeud) - sin(w) * sin(noeud) * cos(i)) * x + (-sin(w) * cos(noeud) - cos(w) * sin(noeud) * cos(i)) * y,
        (cos(w) * sin(noeud) + sin(w) * cos(noeud) * cos(i)) * x + (-sin(w) * sin(noeud) + cos(w) * cos(noeud) * cos(i)) * y,
        sin(w) * sin(i) * x + cos(w) * sin(i) * y,
    ]
}

pub fn planete(k: usize, t: f64, l: Lieu) -> Position {
    let (p, terre) = (heliocentrique(k, t), heliocentrique(2, t));
    let g = [p[0] - terre[0], p[1] - terre[1], p[2] - terre[2]];
    let (a, d) = equatoriales(atan2(g[1], g[0]), atan2(g[2], g[0].hypot(g[1])), 23.439_28);
    let (a, d) = precession(a, d, t);
    horizontales(a, d, t, l)
}

// ---------------------------------------------------------------- station spatiale

/// Éléments orbitaux d'un fichier TLE.
#[derive(Clone, Copy)]
pub struct Orbite {
    pub epoque: f64,
    moyen: f64,       // rad/s
    derive: f64,      // moitié de la variation du mouvement moyen, tours/jour²
    inclinaison: f64,
    noeud: f64,
    excentricite: f64,
    perigee: f64,
    anomalie: f64,
}

/// Jours entre le 1er janvier 1970 et le 1er janvier de l'année.
fn jours_avant(annee: i64) -> i64 {
    let a = annee - 1;
    365 * (annee - 1970) + (a / 4 - 1969 / 4) - (a / 100 - 1969 / 100) + (a / 400 - 1969 / 400)
}

pub fn tle(texte: &str) -> Option<Orbite> {
    let ligne = |c: &str| texte.lines().find(|l| l.starts_with(c) && l.len() >= 63);
    let (l1, l2) = (ligne("1 ")?, ligne("2 ")?);
    let n = |l: &str, a: usize, b: usize| l.get(a..b)?.trim().parse::<f64>().ok();
    let aa: i64 = l1.get(18..20)?.trim().parse().ok()?;
    let annee = if aa < 57 { 2000 + aa } else { 1900 + aa };
    Some(Orbite {
        epoque: (jours_avant(annee) as f64 + n(l1, 20, 32)? - 1.0) * 86400.0,
        derive: n(l1, 33, 43)?,
        inclinaison: n(l2, 8, 16)?,
        noeud: n(l2, 17, 25)?,
        excentricite: format!("0.{}", l2.get(26..33)?.trim()).parse().ok()?,
        perigee: n(l2, 34, 42)?,
        anomalie: n(l2, 43, 51)?,
        moyen: n(l2, 52, 63)? * TAU / 86400.0,
    })
}

/// Position dans le repère des étoiles, en km : képlérienne, avec l'aplatissement de la Terre (J2).
// ponytail: pas de SGP4 complet ; avec des éléments de moins de deux jours, l'écart reste d'une minute au plus.
fn propager(o: &Orbite, t: f64) -> [f64; 3] {
    let dt = t - o.epoque;
    let a = (398_600.441_8 / (o.moyen * o.moyen)).cbrt();
    let e = o.excentricite;
    let k = 1.5 * 0.001_082_626 * (TERRE / (a * (1.0 - e * e))).powi(2) * o.moyen;
    let noeud = o.noeud + (-k * cos(o.inclinaison) * dt).to_degrees();
    let perigee = o.perigee + (k * (2.0 - 2.5 * sin(o.inclinaison).powi(2)) * dt).to_degrees();
    let anomalie = o.anomalie + (o.moyen * dt).to_degrees() + 360.0 * o.derive * (dt / 86400.0).powi(2);
    let ex = kepler(anomalie, e);
    let (x, y) = (a * (ex.cos() - e), a * (1.0 - e * e).sqrt() * ex.sin());
    let u = perigee + atan2(y, x);
    let r = x.hypot(y);
    let i = o.inclinaison;
    [
        r * (cos(noeud) * cos(u) - sin(noeud) * sin(u) * cos(i)),
        r * (sin(noeud) * cos(u) + cos(noeud) * sin(u) * cos(i)),
        r * sin(u) * sin(i),
    ]
}

/// Point survolé : (latitude, longitude). Sert à vérifier contre une source extérieure.
#[cfg(test)]
fn survol(o: &Orbite, t: f64) -> (f64, f64) {
    let p = propager(o, t);
    let lat = (p[2] / (p[0].hypot(p[1]) * (1.0 - APLAT))).atan().to_degrees();
    (lat, modulo(atan2(p[1], p[0]) - sideral(t) + 180.0) - 180.0)
}

/// La station vue du lieu : position dans le ciel et vrai si le Soleil l'éclaire.
pub fn station(o: &Orbite, t: f64, l: Lieu) -> (Position, bool) {
    let p = propager(o, t);
    let lst = sideral(t) + l.longitude;
    let n = TERRE / (1.0 - APLAT * sin(l.latitude).powi(2)).sqrt();
    let ici = [n * cos(l.latitude) * cos(lst), n * cos(l.latitude) * sin(lst), n * (1.0 - APLAT) * sin(l.latitude)];
    let d = [p[0] - ici[0], p[1] - ici[1], p[2] - ici[2]];
    let portee = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let dec = (d[2] / portee).asin().to_degrees();
    let h = lst - atan2(d[1], d[0]);
    let z = sin(l.latitude) * sin(dec) + cos(l.latitude) * cos(dec) * cos(h);
    let position = Position {
        hauteur: z.asin().to_degrees(),
        azimut: modulo(atan2(-cos(dec) * sin(h), sin(dec) * cos(l.latitude) - cos(dec) * cos(h) * sin(l.latitude))),
    };
    // Ombre de la Terre : un cylindre à l'opposé du Soleil.
    let (a, ds) = soleil_equatorial(t);
    let s = [cos(ds) * cos(a), cos(ds) * sin(a), sin(ds)];
    let avant = p[0] * s[0] + p[1] * s[1] + p[2] * s[2];
    let cote: f64 = (0..3).map(|i| (p[i] - avant * s[i]).powi(2)).sum::<f64>().sqrt();
    (position, avant > 0.0 || cote > TERRE)
}

#[derive(Clone, Copy, Debug)]
pub struct Passage {
    pub debut: f64,
    pub fin: f64,
    pub depart: f64, // azimut au début
    pub arrivee: f64,
    pub hauteur: f64, // la plus haute
}

/// Prochain passage visible dans les cinq jours : station à plus de 10°, éclairée, et ciel assez sombre.
pub fn prochain_passage(o: &Orbite, depuis: f64, l: Lieu) -> Option<Passage> {
    let mut t = depuis;
    let mut p: Option<Passage> = None;
    while t < depuis + 5.0 * 86400.0 {
        let (pos, eclairee) = station(o, t, l);
        let vu = pos.hauteur > 10.0 && eclairee && soleil(t, l).hauteur < -6.0;
        match (&mut p, vu) {
            (None, true) => p = Some(Passage { debut: t, fin: t, depart: pos.azimut, arrivee: pos.azimut, hauteur: pos.hauteur }),
            (Some(x), true) => (x.fin, x.arrivee, x.hauteur) = (t, pos.azimut, x.hauteur.max(pos.hauteur)),
            // Les passages de quelques secondes ne valent pas la peine de sortir.
            (Some(x), false) if x.fin - x.debut >= 60.0 => return p,
            (Some(_), false) => p = None,
            (None, false) => {}
        }
        t += 10.0;
    }
    None
}

#[cfg(all(test, feature = "perso"))]
#[path = "astro_tests_perso.rs"]
mod tests;
