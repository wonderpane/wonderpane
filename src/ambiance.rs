// Les trois ambiances : d'un clic, tout ce qui touche au mouvement et à la consommation, sur tous les écrans.
// Rien n'est enregistré : l'ambiance en cours se reconnaît en comparant les réglages.
// La vitesse et l'amplitude du Cerveau n'en font pas partie : elles viennent du thème et ne coûtent rien.
use crate::config::{Config, MAX_ECRANS};
use crate::musique::TOURNE;

pub const CALME: usize = 0;
pub const EQUILIBRE: usize = 1; // les réglages d'origine
pub const SPECTACLE: usize = 2;

pub fn appliquer(c: &mut Config, ambiance: usize) {
    (c.fluidite_max, c.transitions, c.effets, c.effets_intensite) = match ambiance {
        CALME => (0, false, false, 0),
        SPECTACLE => (3, true, true, 2),
        _ => (3, true, true, 1),
    };
    // Images par seconde du Cerveau, animation du Suivi, période de mesure de Performances, disque de Musique.
    let (fps, suivi, mesures, disque) = match ambiance {
        CALME => (0, 0, 3, 0),
        SPECTACLE => (2, 2, 0, TOURNE),
        _ => (1, 1, 1, TOURNE),
    };
    for e in c.ecrans.iter_mut() {
        (e.cerveau.fps, e.suivi_anim, e.perf_periode, e.musique) = (fps, suivi, mesures, e.musique & !TOURNE | disque);
    }
}

/// L'ambiance que donnent les réglages des `nombre` premiers écrans ; None : personnalisés.
pub fn en_cours(c: &Config, nombre: usize) -> Option<usize> {
    let n = nombre.min(MAX_ECRANS);
    [CALME, EQUILIBRE, SPECTACLE].into_iter().find(|&i| {
        let mut v = *c;
        appliquer(&mut v, i);
        v.ecrans[n..].copy_from_slice(&c.ecrans[n..]);
        v == *c
    })
}

/// Un écran branché arrive avec les réglages d'origine, ou ses anciens : Calme et Spectacle le couvrent aussi.
pub fn etendre(avant: &Config, c: &mut Config, nombre: usize) {
    if let Some(i) = en_cours(avant, nombre).filter(|&i| i != EQUILIBRE) {
        appliquer(c, i);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ecrire, lire, CIEL, MUSIQUE};

    #[test]
    fn chaque_ambiance_se_reconnait() {
        assert_eq!(en_cours(&Config::DEFAULT, MAX_ECRANS), Some(EQUILIBRE));
        for i in [CALME, EQUILIBRE, SPECTACLE] {
            let mut c = Config::DEFAULT;
            appliquer(&mut c, i);
            assert_eq!(en_cours(&c, MAX_ECRANS), Some(i));
            assert_eq!(en_cours(&lire(&ecrire(&c)), MAX_ECRANS), Some(i));
            // Le thème et les scènes ne la changent pas.
            for t in 0..crate::commun::THEMES.len() {
                crate::config::choisir_theme(&mut c, t);
                assert_eq!(en_cours(&c, MAX_ECRANS), Some(i));
            }
            crate::scenes::initialiser(&mut c);
            crate::scenes::appliquer(&mut c, 2);
            assert_eq!(en_cours(&c, MAX_ECRANS), Some(i));
        }
    }

    #[test]
    fn un_detail_change_donne_personnalise() {
        let mut c = Config::DEFAULT;
        c.fluidite_max = 2;
        assert_eq!(en_cours(&c, 1), None);
        let mut c = Config::DEFAULT;
        appliquer(&mut c, CALME);
        // Un écran débranché ne compte pas.
        c.ecrans[1].perf_periode = 0;
        assert_eq!((en_cours(&c, 1), en_cours(&c, 2)), (Some(CALME), None));
        appliquer(&mut c, SPECTACLE);
        assert_eq!(en_cours(&c, 2), Some(SPECTACLE));
        c.ecrans[0].musique &= !TOURNE;
        assert_eq!(en_cours(&c, 2), None);
    }

    #[test]
    fn le_reste_ne_bouge_pas() {
        let mut c = Config::DEFAULT;
        (c.theme, c.luminosite, c.chat, c.pause_auto, c.masque, c.effets_essai, c.theme_hasard) = (2, 3, true, false, true, 4, true);
        (c.scenes_actives, c.scene_appliquee, c.musique_auto, c.avance) = (true, 1, true, true);
        crate::scenes::initialiser(&mut c);
        (c.ecrans[0].page, c.ecrans[0].alternance, c.ecrans[0].alternance_duree) = (CIEL, 1 << MUSIQUE, 3);
        (c.ecrans[1].musique, c.ecrans[1].ciel, c.ecrans[1].perf_sombre) = (0, 2, true);
        (c.ecrans[2].cerveau.speed, c.ecrans[2].cerveau.amp, c.ecrans[2].cerveau.panorama) = (3, 3, true);
        for i in [CALME, EQUILIBRE, SPECTACLE] {
            let mut v = c;
            appliquer(&mut v, i);
            // Une fois remis ce qu'une ambiance a le droit de changer, tout est comme avant.
            (v.fluidite_max, v.transitions, v.effets, v.effets_intensite) = (c.fluidite_max, c.transitions, c.effets, c.effets_intensite);
            for (a, b) in v.ecrans.iter_mut().zip(&c.ecrans) {
                (a.cerveau.fps, a.suivi_anim, a.perf_periode) = (b.cerveau.fps, b.suivi_anim, b.perf_periode);
                a.musique = a.musique & !TOURNE | b.musique & TOURNE;
            }
            assert!(v == c, "ambiance {i}");
        }
    }

    #[test]
    fn un_ecran_branche_suit_l_ambiance_choisie() {
        let mut avant = Config::DEFAULT;
        appliquer(&mut avant, CALME);
        let mut c = avant;
        c.ecrans[1] = crate::config::Ecran::DEFAULT;
        etendre(&avant, &mut c, 2);
        assert_eq!(en_cours(&c, 2), Some(CALME));
        // Équilibré est l'origine : un écran déjà réglé garde ses détails.
        let mut c = Config::DEFAULT;
        c.ecrans[1].perf_periode = 3;
        etendre(&Config::DEFAULT, &mut c, 2);
        assert_eq!(c.ecrans[1].perf_periode, 3);
    }
}
