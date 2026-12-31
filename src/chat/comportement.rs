// Comportement du chat : porté du programme C « TeckelBureau » (même machine à états), avec 8 poses par ligne.
use super::atlas::Atlas;

pub struct Entrees {
    pub curseur: (f32, f32),
    pub curseur_ici: bool,
    pub dessus: bool,
    pub bouton: bool,
    pub inactif: f32,
    pub zone: (f32, f32, f32, f32), // gauche, haut, droite, bas
    pub sol: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Ordre {
    Jouer,
    Etirer,
    Dormir,
    Venir,
    Descendre,
    Special,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Etat {
    Debout,
    Assis,
    Marche,
    Course,
    Saut,
    Jeu,
    Etirement,
    Couche,
    Sommeil,
    Reveil,
    Porte,
    Chute,
    Vol, // capacité propre au thème (jetpack en steampunk)
}

#[derive(Clone, Copy, PartialEq)]
enum Apres {
    Penser,
    Dormir,
    Jouer,
    Guetter,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Elan,
    Vol,
    Reception,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Une,
    AllerRetour,
}

struct Anim {
    ligne: i32,
    mode: Mode,
    poses: &'static [i32], // vide : poses 0..n dans l'ordre
    ms: &'static [f32],
}

static DEBOUT: Anim = Anim { ligne: 0, mode: Mode::AllerRetour, poses: &[], ms: &[2400.0, 180.0, 180.0, 220.0, 280.0, 300.0, 420.0, 900.0] };
static ASSIS: Anim = Anim { ligne: 3, mode: Mode::AllerRetour, poses: &[], ms: &[2600.0, 200.0, 200.0, 220.0, 500.0, 420.0, 420.0, 1200.0] };
static SOMMEIL: Anim = Anim { ligne: 4, mode: Mode::AllerRetour, poses: &[], ms: &[420.0; 8] };
static JEU: Anim = Anim { ligne: 6, mode: Mode::Une, poses: &[0, 1, 2, 3, 4, 5, 6, 4, 2, 3, 4, 5, 6, 7, 1, 0], ms: &[220.0, 260.0, 220.0, 200.0, 180.0, 180.0, 200.0, 180.0, 180.0, 200.0, 180.0, 180.0, 200.0, 240.0, 240.0, 300.0] };
static ETIREMENT: Anim = Anim { ligne: 7, mode: Mode::Une, poses: &[], ms: &[200.0, 200.0, 260.0, 700.0, 500.0, 240.0, 200.0, 300.0] };
static COUCHER: Anim = Anim { ligne: 6, mode: Mode::Une, poses: &[1, 0, 0], ms: &[320.0, 380.0, 520.0] };
static LEVER: Anim = Anim { ligne: 6, mode: Mode::Une, poses: &[0, 1, 1], ms: &[380.0, 260.0, 200.0] };

const TOUJOURS: f32 = 1e9;

fn borne(v: f32, a: f32, b: f32) -> f32 {
    v.max(a).min(b.max(a))
}

pub struct Chat {
    pub x: f32,
    pub y: f32, // pieds, en coordonnées du bureau
    pub sens: i32,
    pub ligne: i32,
    pub col: i32,
    pub avant: (i32, i32, i32), // ligne, colonne, sens (pour le fondu)
    pub fondu: f32,
    pub change: bool,
    pub attente_ms: u32,
    pub etat: Etat,
    pub au_sol: bool,
    /// Tenue du thème portée : elle donne aussi les capacités propres au thème.
    pub tenue: bool,
    /// Secondes écoulées, pour les effets animés.
    pub horloge: f32,
    etapes: u8,
    pub poursuit_toujours: bool,
    s: f32,
    demi: f32,
    dessus_haut: f32,
    hasard: u32,
    demarre: bool,
    t: f32,
    duree: f32,
    vitesse: f32,
    vmax: f32,
    vy: f32,
    but: (f32, f32),
    apres: Apres,
    pas: f32,
    phase: Phase,
    ts: f32,
    tvol: f32,
    hsaut: f32,
    depart: (f32, f32),
    arrivee: (f32, f32),
    anim: Option<&'static Anim>,
    ai: i32,
    adir: i32,
    afini: bool,
    at: f32,
    adur: f32,
    energie: f32,
    eveille: f32,
    poursuite: bool,
    t_poursuite: f32,
    repos_poursuite: f32,
    repos_bond: f32,
    force: f32,
    curseur_avant: (f32, f32),
    curseur_fixe: f32,
    survol: f32,
    repos_survol: f32,
    depuis_clic: f32,
    clics: u32,
    prise: (f32, f32),
    inactif_avant: f32,
    reveil_dans: f32,
    derniere_action: usize,
}

impl Chat {
    pub fn nouveau(a: &Atlas, graine: u32) -> Chat {
        let mut c = Chat {
            x: 0.0, y: 0.0, sens: 1, ligne: -1, col: -1, avant: (0, 0, 1), fondu: 0.0, change: true, attente_ms: 100,
            etat: Etat::Debout, au_sol: false, tenue: false, horloge: 0.0, etapes: 0, poursuit_toujours: false,
            s: a.echelle, demi: a.demi as f32, dessus_haut: a.haut as f32, hasard: graine | 1, demarre: false,
            t: 0.0, duree: 0.0, vitesse: 0.0, vmax: 0.0, vy: 0.0, but: (0.0, 0.0), apres: Apres::Penser, pas: 0.0,
            phase: Phase::Vol, ts: 0.0, tvol: 0.3, hsaut: 0.0, depart: (0.0, 0.0), arrivee: (0.0, 0.0),
            anim: None, ai: 0, adir: 1, afini: false, at: 0.0, adur: 1.0,
            energie: 0.85, eveille: 60.0, poursuite: false, t_poursuite: 0.0, repos_poursuite: 20.0, repos_bond: 5.0,
            force: 0.0, curseur_avant: (0.0, 0.0), curseur_fixe: 0.0, survol: 0.0, repos_survol: 0.0, depuis_clic: 9.0,
            clics: 0, prise: (0.0, 0.0), inactif_avant: 0.0, reveil_dans: 0.0, derniere_action: usize::MAX,
        };
        c.entrer_debout();
        c.demarre = true;
        c
    }

    pub fn echelle(&mut self, a: &Atlas) {
        self.s = a.echelle;
        self.demi = a.demi as f32;
        self.dessus_haut = a.haut as f32;
        self.change = true;
    }

    fn alea(&mut self) -> f32 {
        self.hasard ^= self.hasard << 13;
        self.hasard ^= self.hasard >> 17;
        self.hasard ^= self.hasard << 5;
        (self.hasard >> 8) as f32 / 16_777_216.0
    }
    fn entre(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.alea()
    }
    fn larg(&self) -> f32 {
        190.0 * self.s
    }
    fn haut(&self) -> f32 {
        120.0 * self.s
    }
    fn recul(&self) -> f32 {
        0.85 * self.larg()
    }
    fn xmin(&self, e: &Entrees) -> f32 {
        e.zone.0 + self.demi * 0.8
    }
    fn xmax(&self, e: &Entrees) -> f32 {
        (e.zone.2 - self.demi * 0.8).max(self.xmin(e))
    }
    fn ymin(&self, e: &Entrees) -> f32 {
        e.zone.1 - self.dessus_haut * 0.95
    }

    fn montrer(&mut self, ligne: i32, col: i32) {
        if ligne == self.ligne && col == self.col {
            return;
        }
        if ligne != self.ligne && self.demarre {
            self.avant = (self.ligne, self.col, self.sens);
            self.fondu = 1.0;
        }
        self.ligne = ligne;
        self.col = col;
        self.change = true;
    }
    fn tourner(&mut self, sens: i32) {
        if sens != self.sens {
            self.sens = sens;
            self.change = true;
        }
    }

    // ---- animations

    fn anim_montrer(&mut self) {
        let Some(a) = self.anim else { return };
        let col = a.poses.get(self.ai as usize).copied().unwrap_or(self.ai);
        self.montrer(a.ligne, col);
    }
    fn anim_lancer(&mut self, a: &'static Anim) {
        self.anim = Some(a);
        self.ai = 0;
        self.adir = 1;
        self.afini = false;
        self.at = 0.0;
        self.adur = a.ms[0];
        self.anim_montrer();
    }
    fn anim_avancer(&mut self, dt: f32) {
        let Some(a) = self.anim else { return };
        if self.afini {
            return;
        }
        let n = a.ms.len() as i32;
        self.at += dt * 1000.0;
        while self.at >= self.adur {
            self.at -= self.adur;
            if a.mode == Mode::Une {
                if self.ai + 1 >= n {
                    self.afini = true;
                    self.at = 0.0;
                    return;
                }
                self.ai += 1;
            } else {
                self.ai += self.adir;
                if self.ai >= n - 1 {
                    self.ai = n - 1;
                    self.adir = -1;
                }
                if self.ai <= 0 {
                    self.ai = 0;
                    self.adir = 1;
                }
            }
            let j = if a.mode == Mode::AllerRetour { self.entre(0.8, 1.3) } else { 1.0 };
            self.adur = a.ms[self.ai as usize] * j;
            self.anim_montrer();
        }
    }

    // ---- entrées d'état

    fn poser(&mut self, etat: Etat, a: &'static Anim) {
        self.etat = etat;
        self.t = 0.0;
        self.vitesse = 0.0;
        self.anim_lancer(a);
    }
    fn entrer_debout(&mut self) {
        self.duree = self.entre(3.0, 7.0);
        if self.alea() < 0.3 {
            self.tourner(-self.sens);
        }
        self.poser(Etat::Debout, &DEBOUT);
    }
    fn entrer_assis(&mut self, duree: f32) {
        self.duree = duree;
        if self.alea() < 0.3 {
            self.tourner(-self.sens);
        }
        self.poser(Etat::Assis, &ASSIS);
    }
    fn entrer_sommeil(&mut self) {
        self.duree = self.entre(35.0, 120.0);
        self.reveil_dans = 0.0;
        self.poser(Etat::Sommeil, &SOMMEIL);
    }
    fn aller(&mut self, tx: f32, ty: f32, courir: bool, apres: Apres) {
        self.etat = if courir { Etat::Course } else { Etat::Marche };
        self.but = (tx, ty);
        self.apres = apres;
        self.t = 0.0;
        self.vmax = (if courir { 340.0 } else { 112.0 * self.entre(0.85, 1.15) }) * self.s;
        self.anim = None;
        if (tx - self.x).abs() > 3.0 * self.s {
            self.tourner(if tx > self.x { 1 } else { -1 });
        }
    }
    fn sauter(&mut self, x1: f32, y1: f32, sommet: f32, elan: bool, apres: Apres) {
        self.etat = Etat::Saut;
        self.ts = 0.0;
        self.apres = apres;
        self.anim = None;
        self.vitesse = 0.0;
        self.depart = (self.x, self.y);
        self.arrivee = (x1, y1);
        self.hsaut = sommet;
        let d = (x1 - self.x).hypot(y1 - self.y);
        self.tvol = borne(0.30 + d / (1100.0 * self.s), 0.32, 0.60);
        if (x1 - self.x).abs() > 3.0 * self.s {
            self.tourner(if x1 > self.x { 1 } else { -1 });
        }
        self.phase = if elan { Phase::Elan } else { Phase::Vol };
        self.montrer(5, if elan { 0 } else { 2 });
    }
    fn atterrir(&mut self, apres: Apres) {
        self.etat = Etat::Saut;
        self.phase = Phase::Reception;
        self.ts = 0.0;
        self.apres = apres;
        self.anim = None;
        self.vitesse = 0.0;
        self.montrer(5, 4);
    }
    fn bondir(&mut self, e: &Entrees, dx: f32, dy: f32, elan: bool, apres: Apres) {
        let x1 = borne(self.x + dx, self.xmin(e), self.xmax(e));
        let y1 = if self.au_sol { self.y } else { borne(self.y + dy, self.ymin(e), e.sol) };
        let d = (x1 - self.x).hypot(y1 - self.y);
        self.sauter(x1, y1, 0.42 * self.haut() + 0.22 * d, elan, apres);
    }
    /// Décollage : quelques détours dans les airs, puis retour sur la barre des tâches.
    fn decoller(&mut self, e: &Entrees) {
        self.etat = Etat::Vol;
        self.anim = None;
        self.poursuite = false;
        self.t = 0.0;
        self.ts = 0.0;
        self.vitesse = 0.0;
        self.etapes = 2 + (self.alea() * 3.0) as u8;
        self.viser_en_vol(e);
        self.montrer(5, 1);
    }
    fn viser_en_vol(&mut self, e: &Entrees) {
        let (x0, x1, y0) = (self.xmin(e), self.xmax(e), self.ymin(e));
        let tx = self.entre(x0, x1);
        let ty = if self.etapes == 0 { e.sol } else { self.entre(y0, y0 + (e.sol - y0) * 0.65) };
        self.but = (tx, ty);
    }
    /// Vrai pendant l'élan, avant que les réacteurs ne poussent.
    pub fn en_elan(&self) -> bool {
        self.etat == Etat::Vol && self.ts < 0.45
    }
    fn avancer_vol(&mut self, e: &Entrees, dt: f32) {
        self.ts += dt;
        self.change = true;
        if self.en_elan() {
            self.montrer(5, 1);
            return;
        }
        self.montrer(5, 3);
        let (dx, dy) = (self.but.0 - self.x, self.but.1 - self.y);
        let d = dx.hypot(dy);
        if d < 6.0 {
            if self.etapes == 0 {
                self.atterrir(Apres::Penser);
                return;
            }
            self.etapes -= 1;
            self.viser_en_vol(e);
            return;
        }
        let vt = (330.0 * self.s).min(60.0 * self.s + d * 2.0);
        self.vitesse += (vt - self.vitesse) * (dt * 2.5).min(1.0);
        let pas = (self.vitesse * dt).min(d);
        // Léger tangage, qui s'efface à l'approche du sol.
        let tangage = (self.ts * 5.0).sin() * 28.0 * self.s * (d / (200.0 * self.s)).min(1.0);
        self.x += dx / d * pas;
        self.y += dy / d * pas + tangage * dt;
        if dx.abs() > 30.0 * self.s {
            self.tourner(if dx > 0.0 { 1 } else { -1 });
        }
    }

    fn arriver(&mut self) {
        self.vitesse = 0.0;
        match self.apres {
            Apres::Dormir => self.poser(Etat::Couche, &COUCHER),
            Apres::Jouer => self.poser(Etat::Jeu, &JEU),
            Apres::Guetter => {
                let d = if self.poursuite { TOUJOURS } else { self.entre(3.0, 7.0) };
                self.entrer_assis(d);
            }
            Apres::Penser => {
                if self.alea() < 0.5 {
                    let d = self.entre(4.0, 12.0);
                    self.entrer_assis(d);
                } else {
                    self.entrer_debout();
                }
            }
        }
    }

    // ---- destinations

    fn un_endroit(&mut self, e: &Entrees, dmin: f32, dmax: f32) -> (f32, f32) {
        let mut p = (self.x, self.y);
        let (x0, x1, y0) = (self.xmin(e), self.xmax(e), self.ymin(e));
        for _ in 0..10 {
            let tx = self.entre(x0, x1);
            let ty = if self.au_sol {
                e.sol
            } else if self.alea() < 0.45 {
                e.sol - self.entre(0.0, 90.0 * self.s)
            } else {
                self.entre(y0, e.sol)
            };
            let d = (tx - self.x).hypot(ty - self.y);
            let dc = if e.curseur_ici { (tx - e.curseur.0).hypot(ty - self.haut() * 0.5 - e.curseur.1) } else { 1e9 };
            p = (tx, ty);
            if d >= dmin * self.s && d <= dmax * self.s && dc > 140.0 * self.s {
                break;
            }
        }
        p
    }
    fn point_de_guet(&self, e: &Entrees) -> (f32, f32) {
        let cote = if self.x < e.curseur.0 { -1.0 } else { 1.0 };
        let y = if self.au_sol { e.sol } else { e.curseur.1 + 0.5 * self.haut() };
        (borne(e.curseur.0 + cote * self.recul(), self.xmin(e), self.xmax(e)), borne(y, self.ymin(e), e.sol))
    }
    fn aller_dormir(&mut self, e: &Entrees) {
        self.poursuite = false;
        let l = e.zone.2 - e.zone.0;
        let tx = borne(e.zone.0 + l * self.entre(0.06, 0.94), self.xmin(e), self.xmax(e));
        let ty = e.sol;
        let d = (tx - self.x).hypot(ty - self.y);
        if (ty - self.y).abs() > 50.0 * self.s && d < 340.0 * self.s {
            self.sauter(tx, ty, 0.35 * self.haut() + 0.2 * d, true, Apres::Dormir);
        } else {
            self.aller(tx, ty, d > 520.0 * self.s, Apres::Dormir);
        }
    }
    /// Le curseur reste sur le chat : il s'écarte poliment.
    fn s_ecarter(&mut self, e: &Entrees) {
        let dormait = matches!(self.etat, Etat::Sommeil | Etat::Couche | Etat::Reveil);
        let mut dir = if self.x < e.curseur.0 { -1.0 } else { 1.0 };
        let mut tx = self.x + dir * self.entre(170.0, 330.0) * self.s;
        if tx < self.xmin(e) || tx > self.xmax(e) {
            dir = -dir;
            tx = self.x + dir * self.entre(170.0, 330.0) * self.s;
        }
        tx = borne(tx, self.xmin(e), self.xmax(e));
        let ty = if self.au_sol { e.sol } else { borne(self.y + self.entre(-60.0, 60.0) * self.s, self.ymin(e), e.sol) };
        self.poursuite = false;
        self.aller(tx, ty, dormait, Apres::Penser);
    }
    fn veut_poursuivre(&mut self, e: &Entrees) -> bool {
        if !e.curseur_ici || e.bouton {
            return false;
        }
        let d = (e.curseur.0 - self.x).hypot(e.curseur.1 - (self.y - 0.5 * self.haut()));
        if d < self.recul() * 1.5 {
            return false;
        }
        if self.force > 0.0 {
            return true;
        }
        if self.poursuit_toujours {
            return self.curseur_fixe < 2.5;
        }
        self.repos_poursuite <= 0.0 && self.curseur_fixe < 1.5 && d < 1100.0 * self.s && self.alea() < 0.35
    }
    fn poursuivre(&mut self, e: &Entrees) {
        self.poursuite = true;
        self.t_poursuite = if self.force > 0.0 {
            self.force
        } else if self.poursuit_toujours {
            TOUJOURS
        } else {
            self.repos_poursuite = self.entre(35.0, 90.0);
            self.entre(8.0, 18.0)
        };
        let (tx, ty) = self.point_de_guet(e);
        let d = (tx - self.x).hypot(ty - self.y);
        self.aller(tx, ty, d > 300.0 * self.s, Apres::Guetter);
    }

    // ---- décisions

    fn penser(&mut self, e: &Entrees) {
        if self.veut_poursuivre(e) {
            self.poursuivre(e);
            return;
        }
        let absent = e.inactif > 120.0;
        if (self.eveille > 45.0 || self.energie < 0.12)
            && (self.energie < 0.12 || (self.energie < 0.45 && self.alea() < 0.30) || (absent && self.alea() < 0.5))
        {
            self.aller_dormir(e);
            return;
        }
        // marcher, courir, s'asseoir, rester debout, s'étirer, jouer, bondir, voler
        let vol = if self.tenue && !self.au_sol && self.energie > 0.3 { 5.0 } else { 0.0 };
        let mut poids = [30.0f32, 7.0, 14.0, 6.0, 8.0, 8.0, 8.0, vol];
        if let Some(p) = poids.get_mut(self.derniere_action) {
            *p *= 0.25;
        }
        let mut r = self.alea() * poids.iter().sum::<f32>();
        let mut a = 0;
        while a < poids.len() - 1 && r >= poids[a] {
            r -= poids[a];
            a += 1;
        }
        self.derniere_action = a;
        match a {
            0 => {
                let (x, y) = self.un_endroit(e, 120.0, 700.0);
                self.aller(x, y, false, Apres::Penser);
            }
            1 => {
                let (x, y) = self.un_endroit(e, 380.0, 3000.0);
                self.aller(x, y, true, Apres::Penser);
            }
            2 => {
                let d = self.entre(4.0, 12.0);
                self.entrer_assis(d);
            }
            3 => self.entrer_debout(),
            4 => self.poser(Etat::Etirement, &ETIREMENT),
            5 => self.poser(Etat::Jeu, &JEU),
            7 => self.decoller(e),
            _ => {
                let dir = if self.alea() < 0.5 { -1.0 } else { 1.0 };
                let (dx, dy) = (dir * self.entre(70.0, 230.0) * self.s, self.entre(-60.0, 60.0) * self.s);
                self.bondir(e, dx, dy, true, Apres::Penser);
            }
        }
    }

    pub fn ordonner(&mut self, o: Ordre, e: &Entrees) {
        if matches!(self.etat, Etat::Porte | Etat::Chute | Etat::Vol) {
            return;
        }
        self.poursuite = false;
        match o {
            Ordre::Jouer => self.poser(Etat::Jeu, &JEU),
            Ordre::Etirer => self.poser(Etat::Etirement, &ETIREMENT),
            Ordre::Dormir => {
                self.eveille = 100.0;
                self.aller_dormir(e);
            }
            Ordre::Special => {
                if self.tenue {
                    self.decoller(e);
                }
            }
            Ordre::Venir => {
                self.force = 15.0;
                if e.curseur_ici {
                    self.poursuivre(e);
                }
            }
            Ordre::Descendre => {
                if self.y < e.sol - 2.0 {
                    let h = 0.3 * self.haut() + 0.15 * (e.sol - self.y);
                    self.sauter(self.x, e.sol, h, true, Apres::Penser);
                }
            }
        }
    }

    fn avancer_deplacement(&mut self, e: &Entrees, dt: f32) {
        let s = self.s;
        if self.poursuite {
            self.but = self.point_de_guet(e);
            let d = (self.but.0 - self.x).hypot(self.but.1 - self.y);
            if self.etat == Etat::Marche && d > 380.0 * s {
                (self.etat, self.vmax) = (Etat::Course, 340.0 * s);
            } else if self.etat == Etat::Course && d < 220.0 * s {
                (self.etat, self.vmax) = (Etat::Marche, 112.0 * s);
            }
        }
        let (dx, dy) = (self.but.0 - self.x, self.but.1 - self.y);
        let d = dx.hypot(dy);
        if d < 2.0 {
            self.arriver();
            return;
        }
        let vt = self.vmax.min(28.0 * s + d * 4.5);
        self.vitesse += (vt - self.vitesse) * (dt * 6.0).min(1.0);
        let pas = (self.vitesse * dt).min(d);
        self.x += dx / d * pas;
        self.y += dy / d * pas;
        // La cadence des pattes suit la distance parcourue : pas de glissement.
        self.pas = (self.pas + pas / ((if self.etat == Etat::Course { 190.0 } else { 100.0 }) * s)).fract();
        if dx.abs() > 3.0 * s {
            self.tourner(if dx > 0.0 { 1 } else { -1 });
        }
        let ligne = if self.etat == Etat::Course { 2 } else { 1 };
        self.montrer(ligne, (self.pas * 8.0) as i32 % 8);
        self.t += dt;
    }

    fn avancer_saut(&mut self, dt: f32) {
        self.ts += dt;
        match self.phase {
            Phase::Elan => {
                self.montrer(5, if self.ts < 0.14 { 0 } else { 1 });
                if self.ts >= 0.27 {
                    (self.phase, self.ts) = (Phase::Vol, 0.0);
                    self.montrer(5, 2);
                }
            }
            Phase::Vol => {
                let u = self.ts / self.tvol;
                if u >= 1.0 {
                    (self.x, self.y) = self.arrivee;
                    (self.phase, self.ts) = (Phase::Reception, 0.0);
                    self.montrer(5, 4);
                } else {
                    self.x = self.depart.0 + (self.arrivee.0 - self.depart.0) * u;
                    self.y = self.depart.1 + (self.arrivee.1 - self.depart.1) * u - 4.0 * self.hsaut * u * (1.0 - u);
                    self.montrer(5, if u < 0.35 { 2 } else { 3 });
                }
            }
            Phase::Reception => {
                self.montrer(5, if self.ts < 0.12 { 4 } else { 5 });
                if self.ts >= 0.30 {
                    self.arriver();
                }
            }
        }
    }

    fn avancer_repos(&mut self, e: &Entrees, dt: f32) {
        self.anim_avancer(dt);
        self.t += dt;
        if self.poursuite && self.duree > 1e8 {
            let (tx, ty) = self.point_de_guet(e);
            let d = (tx - self.x).hypot(ty - self.y);
            let dc = (e.curseur.0 - self.x).hypot(e.curseur.1 - (self.y - 0.5 * self.haut()));
            if (e.curseur.0 - self.x).abs() > 30.0 * self.s {
                self.tourner(if e.curseur.0 > self.x { 1 } else { -1 });
            }
            if d > 70.0 * self.s {
                self.aller(tx, ty, d > 320.0 * self.s, Apres::Guetter);
            } else if self.repos_bond <= 0.0 && dc < 2.6 * self.haut() && self.alea() < dt * 0.45 {
                let cote = if self.x < e.curseur.0 { -1.0 } else { 1.0 };
                let lx = borne(e.curseur.0 + cote * self.recul() * 0.5, self.xmin(e), self.xmax(e));
                let ly = if self.au_sol { e.sol } else { borne(e.curseur.1 + 0.5 * self.haut(), self.ymin(e), e.sol) };
                let h = 0.6 * self.haut() + 0.2 * (lx - self.x).hypot(ly - self.y);
                self.sauter(lx, ly, h, true, Apres::Jouer);
                self.repos_bond = self.entre(7.0, 14.0);
            }
        } else if self.t >= self.duree {
            self.penser(e);
        }
    }

    pub fn avancer(&mut self, e: &Entrees, dt: f32) {
        let dt = borne(dt, 0.0, (3.0 * self.attente_ms as f32 * 0.001).max(0.1));
        self.change = false;
        let occupe = matches!(self.etat, Etat::Porte | Etat::Chute | Etat::Vol);
        self.horloge += dt;

        let md = (e.curseur.0 - self.curseur_avant.0).hypot(e.curseur.1 - self.curseur_avant.1);
        if md > 6.0 {
            self.curseur_fixe = 0.0;
            self.curseur_avant = e.curseur;
        } else {
            self.curseur_fixe += dt;
        }
        self.repos_poursuite -= dt;
        self.repos_bond -= dt;
        self.repos_survol -= dt;
        self.depuis_clic += dt;
        self.force = (self.force - dt).max(0.0);
        if !matches!(self.etat, Etat::Sommeil | Etat::Couche | Etat::Reveil) {
            self.eveille += dt;
        }
        if self.fondu > 0.0 {
            self.fondu = (self.fondu - dt / 0.12).max(0.0);
            self.change = true;
        }
        // Il se fatigue en bougeant et récupère en dormant.
        let mut taux = match self.etat {
            Etat::Marche => -1.0 / 160.0,
            Etat::Course => -1.0 / 90.0,
            Etat::Saut | Etat::Jeu | Etat::Vol => -1.0 / 120.0,
            Etat::Sommeil => 1.0 / 55.0,
            Etat::Couche | Etat::Reveil => 0.0,
            _ => -1.0 / 500.0,
        };
        if e.inactif > 120.0 && taux < 0.0 {
            taux *= 0.2;
        }
        self.energie = borne(self.energie + taux * dt, 0.0, 1.0);
        // Retour après une longue absence : réveil paresseux.
        if self.inactif_avant > 90.0 && e.inactif < 3.0 && self.etat == Etat::Sommeil {
            self.reveil_dans = self.entre(5.0, 20.0);
        }
        self.inactif_avant = e.inactif;

        if !occupe && e.dessus && !e.bouton && self.repos_survol <= 0.0 && self.etat != Etat::Saut {
            self.survol += dt;
            let limite = if matches!(self.etat, Etat::Sommeil | Etat::Couche) { 1.6 } else { 0.9 };
            if self.survol > limite {
                self.survol = 0.0;
                self.repos_survol = 5.0;
                self.s_ecarter(e);
            }
        } else {
            self.survol = (self.survol - dt * 2.0).max(0.0);
        }

        if self.poursuite {
            self.t_poursuite -= dt;
            if e.bouton || !e.curseur_ici || self.t_poursuite <= 0.0 || (self.poursuit_toujours && self.curseur_fixe > 8.0)
                || matches!(self.etat, Etat::Sommeil | Etat::Couche | Etat::Reveil)
            {
                self.poursuite = false;
                self.force = 0.0;
                if matches!(self.etat, Etat::Assis | Etat::Debout) && self.duree > 1e8 {
                    self.duree = 0.0;
                }
            }
        }

        match self.etat {
            Etat::Debout | Etat::Assis => self.avancer_repos(e, dt),
            Etat::Marche | Etat::Course => self.avancer_deplacement(e, dt),
            Etat::Saut => self.avancer_saut(dt),
            Etat::Jeu => {
                self.anim_avancer(dt);
                if self.afini {
                    if self.poursuite {
                        self.entrer_assis(TOUJOURS);
                    } else if self.alea() < 0.5 {
                        let d = self.entre(3.0, 8.0);
                        self.entrer_assis(d);
                    } else {
                        self.penser(e);
                    }
                }
            }
            Etat::Etirement => {
                self.anim_avancer(dt);
                if self.afini {
                    if self.alea() < 0.5 {
                        let d = self.entre(4.0, 10.0);
                        self.entrer_assis(d);
                    } else {
                        self.entrer_debout();
                    }
                }
            }
            Etat::Couche => {
                self.anim_avancer(dt);
                if self.afini {
                    self.entrer_sommeil();
                }
            }
            Etat::Sommeil => {
                self.anim_avancer(dt);
                self.t += dt;
                let mut limite = self.duree;
                if e.inactif > 75.0 {
                    limite = limite.max(900.0);
                }
                if self.reveil_dans > 0.0 {
                    self.reveil_dans -= dt;
                    if self.reveil_dans <= 0.0 {
                        limite = 0.0;
                    }
                }
                if self.t >= limite {
                    self.eveille = 0.0;
                    self.poser(Etat::Reveil, &LEVER);
                }
            }
            Etat::Reveil => {
                self.anim_avancer(dt);
                if self.afini {
                    self.poser(Etat::Etirement, &ETIREMENT);
                }
            }
            Etat::Porte => self.montrer(5, 3),
            Etat::Vol => self.avancer_vol(e, dt),
            Etat::Chute => {
                self.vy += 2600.0 * self.s * dt;
                self.y += self.vy * dt;
                self.montrer(5, 3);
                if self.y >= e.sol {
                    self.y = e.sol;
                    self.vy = 0.0;
                    self.atterrir(Apres::Penser);
                }
            }
        }

        self.x = borne(self.x, self.xmin(e), self.xmax(e));
        if self.etat != Etat::Saut {
            self.y = borne(self.y, self.ymin(e), e.sol);
        } else {
            self.y = self.y.min(e.sol);
        }
        if self.au_sol && !matches!(self.etat, Etat::Saut | Etat::Porte | Etat::Chute | Etat::Vol) {
            self.y = e.sol;
        }

        // Délai avant le prochain pas : le moins de réveils possible.
        let mut ms: u32 = match self.etat {
            Etat::Marche => 33,
            Etat::Course | Etat::Chute => 16,
            Etat::Vol => 16,
            Etat::Saut => if self.phase == Phase::Vol { 16 } else { 33 },
            Etat::Porte => 100,
            // Les engrenages du dormeur demandent quelques images par seconde.
            Etat::Sommeil if self.tenue => 100,
            Etat::Sommeil => 500,
            _ => 150,
        };
        if self.anim.is_some() && !self.afini {
            ms = ms.min((self.adur - self.at).max(0.0) as u32 + 1);
        }
        if self.fondu > 0.0 {
            ms = ms.min(16);
        }
        if self.poursuite || e.dessus {
            ms = ms.min(66);
        }
        self.attente_ms = ms.max(16);
    }

    pub fn cliquer(&mut self, e: &Entrees) {
        if self.etat == Etat::Vol {
            return;
        }
        self.survol = 0.0;
        self.repos_survol = 3.0;
        self.clics = if self.depuis_clic < 2.0 { self.clics + 1 } else { 1 };
        self.depuis_clic = 0.0;
        self.poursuite = false;
        self.force = 0.0;
        if matches!(self.etat, Etat::Sommeil | Etat::Couche | Etat::Reveil) {
            self.energie = self.energie.max(0.5);
            self.bondir(e, 0.0, 0.0, false, Apres::Penser);
            return;
        }
        if self.clics >= 4 {
            let (x, y) = self.un_endroit(e, 500.0, 3000.0);
            self.clics = 0;
            self.aller(x, y, true, Apres::Penser);
            return;
        }
        let r = self.alea();
        if r < 0.5 {
            let apres = if self.alea() < 0.5 { Apres::Jouer } else { Apres::Penser };
            self.bondir(e, 0.0, 0.0, false, apres);
        } else if r < 0.8 {
            self.poser(Etat::Jeu, &JEU);
        } else {
            self.poser(Etat::Etirement, &ETIREMENT);
        }
    }

    /// Posé ailleurs d'un coup (autre écran) : il oublie sa course, sinon il marcherait contre le bord.
    pub fn poser_a(&mut self, x: f32, y: f32) {
        (self.x, self.y) = (x, y);
        self.poursuite = false;
        self.force = 0.0;
        self.entrer_debout();
    }

    pub fn saisir(&mut self, cx: f32, cy: f32) {
        self.etat = Etat::Porte;
        self.anim = None;
        self.vitesse = 0.0;
        self.poursuite = false;
        self.force = 0.0;
        self.survol = 0.0;
        self.prise = (self.x - cx, self.y - cy);
        self.montrer(5, 3);
    }
    pub fn trainer(&mut self, e: &Entrees, cx: f32, cy: f32) {
        if self.etat != Etat::Porte {
            return;
        }
        let nx = borne(cx + self.prise.0, self.xmin(e), self.xmax(e));
        if (nx - self.x).abs() > 2.0 {
            self.tourner(if nx > self.x { 1 } else { -1 });
        }
        self.x = nx;
        self.y = borne(cy + self.prise.1, self.ymin(e), e.sol);
        self.change = true;
    }
    pub fn lacher(&mut self, e: &Entrees) {
        if self.etat != Etat::Porte {
            return;
        }
        if self.au_sol && self.y < e.sol - 2.0 {
            (self.etat, self.vy) = (Etat::Chute, 0.0);
        } else {
            self.atterrir(Apres::Penser);
        }
        self.repos_survol = 3.0;
    }
}
