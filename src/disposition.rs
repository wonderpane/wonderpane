// La disposition « Trois écrans » : d'un clic, une page par écran. Seules les pages et leur alternance changent.
use crate::config::{Config, CERVEAU, HORLOGE, MAX_ECRANS, PERFS};

/// `principal` : un élément par écran branché, de gauche à droite, vrai pour l'écran principal.
/// 3 écrans ou plus : Cerveau au principal, Horloge puis Performances sur les deux premiers autres.
/// 2 écrans : Cerveau et Performances. 1 écran : Cerveau, en alternance avec Performances et Horloge.
pub fn appliquer(c: &mut Config, principal: &[bool]) {
    let n = principal.len().min(MAX_ECRANS);
    if n == 0 {
        return;
    }
    let centre = principal[..n].iter().position(|&p| p).unwrap_or(0);
    c.ecrans[centre].page = CERVEAU;
    c.ecrans[centre].alternance = if n == 1 { 1 << PERFS | 1 << HORLOGE } else { 0 };
    let pages: &[u8] = if n == 2 { &[PERFS] } else { &[HORLOGE, PERFS] };
    for (i, &page) in (0..n).filter(|&i| i != centre).zip(pages) {
        (c.ecrans[i].page, c.ecrans[i].alternance) = (page, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{CIEL, MUSIQUE};

    /// Des réglages où chaque écran a une page et une alternance qui ne viennent pas de la disposition.
    fn avant() -> Config {
        let mut c = Config::DEFAULT;
        for e in c.ecrans.iter_mut() {
            (e.page, e.alternance, e.alternance_duree) = (CIEL, 1 << MUSIQUE, 3);
        }
        c
    }

    fn pages(principal: &[bool]) -> Vec<(u8, u16)> {
        let mut c = avant();
        appliquer(&mut c, principal);
        c.ecrans.iter().take(principal.len()).map(|e| (e.page, e.alternance)).collect()
    }

    #[test]
    fn un_ecran_alterne() {
        assert_eq!(pages(&[true]), [(CERVEAU, 1 << PERFS | 1 << HORLOGE)]);
    }

    #[test]
    fn deux_ecrans() {
        assert_eq!(pages(&[true, false]), [(CERVEAU, 0), (PERFS, 0)]);
        assert_eq!(pages(&[false, true]), [(PERFS, 0), (CERVEAU, 0)]);
    }

    #[test]
    fn trois_ecrans_ou_le_principal_soit() {
        assert_eq!(pages(&[false, true, false]), [(HORLOGE, 0), (CERVEAU, 0), (PERFS, 0)]);
        assert_eq!(pages(&[true, false, false]), [(CERVEAU, 0), (HORLOGE, 0), (PERFS, 0)]);
        assert_eq!(pages(&[false, false, true]), [(HORLOGE, 0), (PERFS, 0), (CERVEAU, 0)]);
    }

    #[test]
    fn le_quatrieme_ne_change_pas() {
        assert_eq!(pages(&[false, true, false, false]), [(HORLOGE, 0), (CERVEAU, 0), (PERFS, 0), (CIEL, 1 << MUSIQUE)]);
    }

    #[test]
    fn le_reste_ne_bouge_pas() {
        let mut c = avant();
        (c.theme, c.luminosite, c.fluidite_max, c.effets) = (2, 3, 1, false);
        (c.ecrans[1].cerveau.speed, c.ecrans[2].perf_periode) = (3, 3);
        for principal in [&[true][..], &[false, true], &[false, true, false], &[false, true, false, false]] {
            let mut v = c;
            appliquer(&mut v, principal);
            // Une fois remises les pages et l'alternance, tout est comme avant (durées comprises).
            for (a, b) in v.ecrans.iter_mut().zip(&c.ecrans) {
                (a.page, a.alternance) = (b.page, b.alternance);
            }
            assert!(v == c, "{principal:?}");
        }
    }
}
