// Scènes : une page par écran, une luminosité et une heure de début. Une scène est une photo des réglages :
// elle est recopiée quand son heure arrive, puis tout changement fait à la main tient jusqu'à la suivante.
// L'alternance de pages fait partie de la scène. Seule une panne passe devant (voir `main.rs`).
use crate::config::{Config, MAX_ECRANS};

pub const NOMS: [&str; 3] = ["Matin", "Journée", "Soir"];

#[derive(Clone, Copy, PartialEq)]
pub struct Scene {
    pub debut: u8, // heure, 0 à 23
    pub luminosite: usize,
    pub pages: [u8; MAX_ECRANS],
    pub alternance: [u16; MAX_ECRANS],
    pub durees: [u8; MAX_ECRANS],
}

impl Scene {
    pub const VIDE: Scene = Scene { debut: 0, luminosite: 0, pages: [1; MAX_ECRANS], alternance: [0; MAX_ECRANS], durees: [1; MAX_ECRANS] };
}

/// Enregistre l'affichage actuel dans la scène `i`.
pub fn photographier(c: &mut Config, i: usize) {
    let s = &mut c.scenes[i];
    s.luminosite = c.luminosite;
    for (k, e) in c.ecrans.iter().enumerate() {
        (s.pages[k], s.alternance[k], s.durees[k]) = (e.page, e.alternance, e.alternance_duree as u8);
    }
}

/// Recopie la scène `i` dans les réglages.
pub fn appliquer(c: &mut Config, i: usize) {
    let s = c.scenes[i];
    c.luminosite = s.luminosite;
    for (k, e) in c.ecrans.iter_mut().enumerate() {
        (e.page, e.alternance, e.alternance_duree) = (s.pages[k], s.alternance[k], usize::from(s.durees[k]));
    }
    c.scene_appliquee = i;
}

/// Trois scènes de départ, tirées de l'affichage en cours ; le soir est plus sombre.
pub fn initialiser(c: &mut Config) {
    for (i, debut) in [7u8, 9, 20].into_iter().enumerate() {
        photographier(c, i);
        c.scenes[i].debut = debut;
    }
    c.scenes[2].luminosite = (c.luminosite + 1).min(4);
}

/// La scène en cours à cette heure : la dernière commencée, ou celle d'hier soir.
pub fn courante(s: &[Scene; 3], heure: u8) -> usize {
    (0..3)
        .filter(|&i| s[i].debut <= heure)
        .max_by_key(|&i| s[i].debut)
        .unwrap_or_else(|| (0..3).max_by_key(|&i| s[i].debut).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_selon_l_heure() {
        let mut c = Config::DEFAULT;
        initialiser(&mut c);
        assert_eq!(courante(&c.scenes, 3), 2);
        assert_eq!(courante(&c.scenes, 7), 0);
        assert_eq!(courante(&c.scenes, 14), 1);
        assert_eq!(courante(&c.scenes, 23), 2);
        assert_eq!(c.scenes[2].luminosite, 1);
        c.ecrans[0].page = 3;
        photographier(&mut c, 0);
        c.ecrans[0].page = 1;
        appliquer(&mut c, 0);
        assert_eq!((c.ecrans[0].page, c.scene_appliquee), (3, 0));
    }
}
