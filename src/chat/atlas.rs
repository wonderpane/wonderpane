// Images du chat : lecture du fichier « CATA » (8 lignes de 8 poses, BGRA prémultiplié) et mise à l'échelle.

const COTE_MAX: i32 = 1024;
/// Le plus gros atlas accepté d'ailleurs (le chat livré fait 4,6 Mo).
pub const MAX_ATLAS: u64 = 12 << 20;

/// Un atlas venu d'ailleurs, plus strict que `charger` : exactement 64 poses de 600 × 570 au plus, contenues dans le
/// fichier, ancres près de l'image. La somme des poses tient dans le fichier : 64 poses ne peuvent pas partager les
/// mêmes octets pour réclamer 64 fois leur mémoire.
pub fn sain(b: &[u8]) -> bool {
    if b.len() as u64 > MAX_ATLAS || b.get(..8) != Some(&b"CATA\x40\0\0\0"[..]) {
        return false;
    }
    let mut total = 0;
    (0..64).all(|n| {
        let Some(e) = b.get(8 + n * 16..24 + n * 16) else { return false };
        let mot = |i: usize| [e[i], e[i + 1], e[i + 2], e[i + 3]];
        let demi = |i: usize| usize::from(u16::from_le_bytes([e[i], e[i + 1]]));
        let (off, l, h) = (u32::from_le_bytes(mot(0)) as usize, demi(4), demi(6));
        let (ax, ay) = (f32::from_le_bytes(mot(8)), f32::from_le_bytes(mot(12)));
        if !(1..=600).contains(&l) || !(1..=570).contains(&h) {
            return false;
        }
        total += l * h * 4;
        // NaN et l'infini ne sont dans aucun intervalle.
        off >= 8 + 64 * 16
            && off.checked_add(l * h * 4).is_some_and(|fin| fin <= b.len())
            && total <= b.len()
            && (-100.0..=(l + 100) as f32).contains(&ax)
            && (-100.0..=(h + 100) as f32).contains(&ay)
    })
}

pub struct Pose {
    pub ox: i32,
    pub oy: i32,
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
}

pub struct Atlas {
    pub poses: Vec<Pose>,
    pub demi: i32,
    pub haut: i32,
    pub bas: i32,
    pub echelle: f32,
}

impl Atlas {
    pub fn largeur(&self) -> i32 {
        self.demi * 2
    }
    pub fn hauteur(&self) -> i32 {
        self.bas - self.haut
    }

    /// Un fichier abîmé ou piégé rend None : ni débordement, ni image démesurée.
    /// Moyenne par aire, repérée depuis les pattes : aucun tremblement d'une pose à l'autre.
    pub fn charger(blob: &[u8], s: f32) -> Option<Atlas> {
        if blob.get(..4)? != b"CATA" {
            return None;
        }
        let u32_a = |i: usize| blob.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let mut a = Atlas { poses: Vec::with_capacity(64), demi: 1, haut: 0, bas: 1, echelle: s };
        for n in 0..64 {
            let e = 8 + n * 16;
            let (off, dim) = (u32_a(e)? as usize, u32_a(e + 4)?);
            let (sw, sh) = ((dim & 0xffff) as i32, (dim >> 16) as i32);
            let (ax, ay) = (f32::from_bits(u32_a(e + 8)?), f32::from_bits(u32_a(e + 12)?));
            // Poses livrées : 201 × 147 au plus, pattes dans l'image.
            if sw > COTE_MAX || sh > COTE_MAX || ![ax, ay].iter().all(|v| v.abs() <= COTE_MAX as f32) {
                return None;
            }
            let src = blob.get(off..off.checked_add((sw * sh * 4) as usize)?)?;
            let (x0, x1) = ((-ax * s).floor() as i32, ((sw as f32 - ax) * s).ceil() as i32);
            let (y0, y1) = ((-ay * s).floor() as i32, ((sh as f32 - ay) * s).ceil() as i32);
            let mut px = vec![0u32; ((x1 - x0) * (y1 - y0)) as usize];
            let inv = 1.0 / s;
            for j in 0..y1 - y0 {
                let v0 = ay + (y0 + j) as f32 * inv;
                let v1 = v0 + inv;
                for i in 0..x1 - x0 {
                    let u0 = ax + (x0 + i) as f32 * inv;
                    let u1 = u0 + inv;
                    let mut acc = [0.0f32; 4];
                    for r in (v0.floor() as i32).max(0)..(v1.ceil() as i32).min(sh) {
                        let wy = (v1.min(r as f32 + 1.0) - v0.max(r as f32)).max(0.0);
                        for c in (u0.floor() as i32).max(0)..(u1.ceil() as i32).min(sw) {
                            let w = wy * (u1.min(c as f32 + 1.0) - u0.max(c as f32)).max(0.0);
                            let p = ((r * sw + c) * 4) as usize;
                            for k in 0..4 {
                                acc[k] += w * f32::from(src[p + k]);
                            }
                        }
                    }
                    let o = acc.map(|v| (v * s * s + 0.5).min(255.0) as u32);
                    px[(j * (x1 - x0) + i) as usize] = o[0].min(o[3]) | (o[1].min(o[3]) << 8) | (o[2].min(o[3]) << 16) | (o[3] << 24);
                }
            }
            a.demi = a.demi.max(-x0).max(x1);
            a.haut = a.haut.min(y0);
            a.bas = a.bas.max(y1);
            a.poses.push(Pose { ox: x0, oy: y0, w: x1 - x0, h: y1 - y0, px });
        }
        Some(a)
    }

    /// Compose la pose courante (et, pendant un fondu, la précédente) dans une image de largeur × hauteur.
    pub fn composer(&self, dst: &mut [u32], pose: (usize, i32), avant: (usize, i32), poids_avant: u32) {
        dst.fill(0);
        if poids_avant > 0 {
            let w = poids_avant.min(256);
            self.ajouter(dst, avant, w);
            self.ajouter(dst, pose, 256 - w);
        } else {
            self.ajouter(dst, pose, 256);
        }
    }

    /// `w` à 256 : la seule pose de l'image, sur un fond vide.
    fn ajouter(&self, dst: &mut [u32], (n, sens): (usize, i32), w: u32) {
        let f = &self.poses[n];
        let (cw, ch) = (self.largeur(), self.hauteur());
        for y in 0..f.h {
            let dy = f.oy + y - self.haut;
            if dy < 0 || dy >= ch {
                continue;
            }
            // Seule dans l'image : recopiée par lignes. Le cadre de l'atlas contient toutes les poses.
            let g = if sens > 0 { self.demi + f.ox } else { self.demi - f.ox - f.w };
            if w == 256 && g >= 0 && g + f.w <= cw {
                let source = &f.px[(y * f.w) as usize..((y + 1) * f.w) as usize];
                let cible = &mut dst[(dy * cw + g) as usize..(dy * cw + g + f.w) as usize];
                if sens > 0 {
                    cible.copy_from_slice(source);
                } else {
                    cible.iter_mut().zip(source.iter().rev()).for_each(|(d, p)| *d = *p);
                }
                continue;
            }
            for x in 0..f.w {
                let mut p = f.px[(y * f.w + x) as usize];
                let dx = if sens > 0 { self.demi + f.ox + x } else { self.demi - f.ox - 1 - x };
                if p == 0 || dx < 0 || dx >= cw {
                    continue;
                }
                if w < 256 {
                    p = ((((p & 0x00ff_00ff) * w) >> 8) & 0x00ff_00ff) | ((((p >> 8) & 0x00ff_00ff) * w) & 0xff00_ff00);
                }
                let d = &mut dst[(dy * cw + dx) as usize];
                *d = d.wrapping_add(p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_atlas_piege_est_refuse() {
        let fait = |l: u16, h: u16, ax: f32| {
            let mut b = b"CATA\x40\0\0\0".to_vec();
            for _ in 0..64 {
                b.extend(1032u32.to_le_bytes());
                b.extend([l.to_le_bytes(), h.to_le_bytes()].concat());
                b.extend([ax.to_le_bytes(), 1f32.to_le_bytes()].concat());
            }
            b.extend([255; 16]);
            Atlas::charger(&b, 0.62)
        };
        assert!(fait(2, 2, 1.0).is_some());
        // 32768 × 32768 × 4 vaut 0 sur 32 bits.
        for (l, h, ax) in [(32768, 32768, 1.0), (65535, 65535, 1.0), (3, 2, 1.0), (2, 2, f32::NAN), (2, 2, 1e30), (2, 2, f32::NEG_INFINITY)] {
            assert!(fait(l, h, ax).is_none(), "{l} {h} {ax}");
        }
    }
}
