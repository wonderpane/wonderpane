// Ce qu'on regarde dans une image choisie pour un thème : assez sombre et calme sous les textes ? des cadrans déjà en
// place ? L'image est copiée telle quelle.
use crate::decor::Zone;

/// Luminosité moyenne, la même dans les zones de texte, puis détail (écart entre points voisins) partout et dans ces
/// zones, de 0 à 1. Plus fortes valeurs des six thèmes livrés, réduits à 160 × 90 : 0,301 0,238 0,106 0,094.
const BORNES: [f32; 4] = [0.32, 0.25, 0.12, 0.105];
/// Largeur de l'image mesurée.
const REDUITE: u32 = 160;

/// Une image en BGR, trois octets par pixel, sans marge en fin de ligne.
pub struct Image {
    pub l: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

fn clarte(p: &[f32]) -> f32 {
    0.114 * p[0] + 0.587 * p[1] + 0.299 * p[2]
}

impl Image {
    /// Vrai si le centre du pixel est dans une zone (sur la planche 2576 × 1449).
    fn dedans(&self, zones: &[Zone], x: usize, y: usize) -> bool {
        let (x, y) = ((x as f32 + 0.5) / self.l as f32 * 2576.0, (y as f32 + 0.5) / self.h as f32 * 1449.0);
        zones.iter().any(|z| z.contient(x, y))
    }

    fn point(&self, x: usize, y: usize) -> [f32; 3] {
        let i = (y * self.l + x) * 3;
        [self.px[i], self.px[i + 1], self.px[i + 2]].map(|v| f32::from(v) / 255.0)
    }

    /// Dans l'ordre de `BORNES`.
    fn mesurer(&self, zones: &[Zone]) -> [f32; 4] {
        let mut s = [0.0f32; 4];
        let mut dedans = 0.0f32;
        for y in 0..self.h {
            for x in 0..self.l {
                let c = clarte(&self.point(x, y));
                let voisin = |x: usize, y: usize| (clarte(&self.point(x.min(self.l - 1), y.min(self.h - 1))) - c).abs();
                let d = voisin(x + 1, y) + voisin(x, y + 1);
                (s[0], s[2]) = (s[0] + c, s[2] + d);
                if self.dedans(zones, x, y) {
                    (s[1], s[3], dedans) = (s[1] + c, s[3] + d, dedans + 1.0);
                }
            }
        }
        let n = ((self.l * self.h) as f32).max(1.0);
        [s[0] / n, s[1] / dedans.max(1.0), s[2] / n, s[3] / dedans.max(1.0)]
    }

    /// Vrai si l'image (réduite) va telle quelle sous les textes.
    pub fn conforme(&self, zones: &[Zone]) -> bool {
        self.mesurer(zones).iter().zip(BORNES).all(|(v, b)| *v <= b)
    }

    /// Vrai si les cadrans clairs de la page Performances sont à leur place : clairs jusqu'au bord, plus sombre autour.
    /// Le programme y pose ses aiguilles et ses chiffres sans rien redessiner dessous.
    pub fn cadrans_en_place(&self) -> bool {
        let clair = |x: f32, y: f32| {
            let (x, y) = ((x / 2576.0 * self.l as f32) as usize, (y / 1449.0 * self.h as f32) as usize);
            clarte(&self.point(x.min(self.l - 1), y.min(self.h - 1)))
        };
        let ronds = crate::perfs::Cible::CADRANS.iter().all(|&(cx, cy)| {
            let tour = |r: f32| (0..24).map(move |i| clair(cx + r * (i as f32 * 0.2618).cos(), cy + r * (i as f32 * 0.2618).sin()));
            let autour = tour(195.0).sum::<f32>() / 24.0;
            tour(60.0).chain(tour(125.0)).all(|c| c > 0.55 && c > autour + 0.15)
        });
        // La fenêtre des courbes, d'un bord à l'autre.
        ronds && (0..=20).all(|i| [670.0, 760.0, 850.0].iter().all(|&y| clair(775.0 + 51.0 * i as f32, y) > 0.55))
    }
}

// ---------------------------------------------------------------- fichiers (WIC, COM initialisé)

use windows::core::{Result, HSTRING};
use windows::Win32::Foundation::{E_FAIL, GENERIC_READ};
use windows::Win32::Graphics::Imaging::*;

/// Le milieu 16:9 de l'image, sur `large` pixels au plus.
unsafe fn ouvrir(chemin: &std::path::Path, large: u32) -> Result<Image> {
    let f = crate::commun::wic().ok_or(E_FAIL)?;
    let dec = f.CreateDecoderFromFilename(&HSTRING::from(chemin.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
    let source = crate::commun::trame(&dec)?;
    let (mut l, mut h) = (0, 0);
    source.GetSize(&mut l, &mut h)?;
    let (cl, ch) = (l.min((h * 16).div_ceil(9)), h.min((l * 9).div_ceil(16)));
    let coupe = f.CreateBitmapClipper()?;
    coupe.Initialize(&source, &WICRect { X: ((l - cl) / 2) as i32, Y: ((h - ch) / 2) as i32, Width: cl as i32, Height: ch as i32 })?;
    let l = cl.min(large);
    let h = (l * 9 / 16).max(1);
    let reduite = f.CreateBitmapScaler()?;
    reduite.Initialize(&coupe, l, h, WICBitmapInterpolationModeFant)?;
    let conv = f.CreateFormatConverter()?;
    conv.Initialize(&reduite, &GUID_WICPixelFormat24bppBGR, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
    let mut px = vec![0u8; (l * h * 3) as usize];
    conv.CopyPixels(std::ptr::null(), l * 3, &mut px)?;
    Ok(Image { l: l as usize, h: h as usize, px })
}

/// L'image réduite, pour `conforme`.
pub fn reduite(chemin: &std::path::Path) -> Option<Image> {
    unsafe { ouvrir(chemin, REDUITE) }.ok()
}

/// `cadrans_en_place` pour un fichier.
pub fn cadrans(chemin: &std::path::Path) -> bool {
    unsafe { ouvrir(chemin, 1288) }.is_ok_and(|i| i.cadrans_en_place())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ATELIER, CERVEAU, CIEL, HORLOGE, MUSIQUE, PERFS};
    use crate::decor::zones;

    fn image(l: usize, h: usize, f: impl Fn(usize, usize) -> [u8; 3]) -> Image {
        Image { l, h, px: (0..h).flat_map(|y| (0..l).map(move |x| (x, y))).flat_map(|(x, y)| f(x, y)).collect() }
    }

    /// Un ciel de jour avec des nuages blancs.
    fn ciel(l: usize) -> Image {
        image(l, l * 9 / 16, |x, y| {
            let n = ((x as f32 * 30.0 / l as f32).sin() * (y as f32 * 40.0 / l as f32).cos() * 0.5 + 0.5) * 0.8;
            [(235.0, n), (170.0, n), (110.0, n)].map(|(v, n)| (v + (255.0 - v) * n) as u8)
        })
    }

    #[test]
    fn une_image_claire_ou_chargee_se_voit() {
        for page in [CERVEAU, PERFS, CIEL, MUSIQUE, ATELIER, HORLOGE] {
            for claire in [ciel(320), image(320, 180, |_, _| [255; 3]), image(320, 180, |x, y| if (x / 3 + y / 3) % 2 == 0 { [255; 3] } else { [0; 3] })] {
                assert!(!claire.conforme(&zones(page)), "page {page}");
            }
        }
    }

    #[test]
    fn une_image_sombre_et_calme_va_telle_quelle() {
        let nuit = image(160, 90, |x, _| [60 + (x / 8) as u8, 40, 25]);
        assert!(nuit.conforme(&zones(CIEL)));
        // Sombre mais trop chargée.
        let grille = image(160, 90, |x, y| if (x + y) % 2 == 0 { [90; 3] } else { [10; 3] });
        assert!(!grille.conforme(&zones(CIEL)));
    }

    #[test]
    fn les_cadrans_decales_se_voient() {
        let decor = |dx: f32, l: usize| {
            image(l, l * 9 / 16, |x, y| {
                let k = 2576.0 / l as f32;
                let (x, y) = (x as f32 * k - dx, y as f32 * k);
                let rond = [(888.0, 378.0), (1287.0, 376.0), (1686.0, 378.0)].iter().any(|c: &(f32, f32)| (x - c.0).hypot(y - c.1) < 150.0);
                if rond || ((750.0..1826.0).contains(&x) && (637.0..889.0).contains(&y)) { [208, 232, 241] } else { [40, 25, 20] }
            })
        };
        assert!(decor(0.0, 1288).cadrans_en_place() && decor(8.0, 1288).cadrans_en_place());
        assert!(!decor(60.0, 1288).cadrans_en_place() && !ciel(640).cadrans_en_place());
        assert!(!image(64, 36, |_, _| [255; 3]).cadrans_en_place());
    }

    /// Les images livrées vont telles quelles, et les cadrans se reconnaissent.
    #[test]
    fn les_themes_livres_sont_dans_les_bornes() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        for (id, _) in crate::commun::THEMES {
            let d = crate::commun::racine().join("images").join("themes").join(id);
            for (page, nom) in [(CERVEAU, "cerveau"), (CIEL, "ciel"), (HORLOGE, "ciel"), (MUSIQUE, "musique"), (ATELIER, "atelier")] {
                assert!(reduite(&d.join(format!("{nom}.jpeg"))).unwrap().conforme(&zones(page)), "{id} {nom}");
            }
            assert!(cadrans(&d.join("perfs.jpeg")) && !cadrans(&d.join("ciel.jpeg")), "{id}");
        }
    }
}
