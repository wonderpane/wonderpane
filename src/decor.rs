// Ce que le programme pose sur le décor d'un thème sans `[zones]`, et le texte à donner à une IA d'images pour
// obtenir des décors qui laissent ces places libres. Rien n'est envoyé : le texte va dans le presse-papiers.
use crate::config::{ATELIER, CERVEAU, CIEL, HORLOGE, MUSIQUE, PERFS};
use crate::{atelier, ciel, musique, perfs};

/// Une place couverte de textes, sur la planche 2576 × 1449.
#[derive(Clone, Copy)]
pub enum Zone {
    /// Centre et rayon.
    Rond(f32, f32, f32),
    /// Gauche, haut, droite, bas.
    Cadre([f32; 4]),
}
use Zone::{Cadre, Rond};

impl Zone {
    pub fn contient(self, x: f32, y: f32) -> bool {
        match self {
            Rond(cx, cy, r) => (x - cx).hypot(y - cy) <= r,
            Cadre([g, h, d, b]) => (g..=d).contains(&x) && (h..=b).contains(&y),
        }
    }

    /// En pourcentages de l'image, puis en pixels sur 2560 × 1440.
    fn place(self) -> String {
        let (x, y) = (|v: f32| (v / 25.76).round(), |v: f32| (v / 14.49).round());
        let px = |v: f32| (v / 2576.0 * 2560.0).round();
        match self {
            Rond(cx, cy, r) => format!("circle, center {}%, {}% ({}, {} px), diameter {}% of the width ({} px)", x(cx), y(cy), px(cx), px(cy), x(2.0 * r), px(2.0 * r)),
            Cadre([g, h, d, b]) => format!("rectangle, x {}-{}%, y {}-{}% (x {}-{}, y {}-{} px)", x(g), x(d), y(h), y(b), px(g), px(d), px(h), px(b)),
        }
    }
}

/// Vide : une page dont le décor porte lui-même les meubles, à place fixe (Suivi, Actions).
pub fn zones(page: u8) -> Vec<Zone> {
    match page {
        // Le graphe occupe tout ; le calme compte surtout au milieu.
        CERVEAU => vec![Rond(1288.0, 724.5, 652.0)],
        PERFS => {
            let ronds = perfs::Cible::CADRANS.map(|(x, y)| Rond(x, y, perfs::RAYON + perfs::CERCLAGE));
            ronds.into_iter().chain([Cadre(perfs::ENREGISTREUR), Cadre(perfs::VITRE)]).collect()
        }
        CIEL => vec![Rond(ciel::CX, ciel::CY, ciel::R), Cadre(ciel::PANNEAU)],
        // Le disque et sa couronne.
        MUSIQUE => vec![Rond(musique::CX, musique::CY, musique::R + 26.0), Cadre(musique::PANNEAU)],
        ATELIER => vec![Cadre(atelier::ETABLI), Cadre(atelier::PANNEAU)],
        // La carte centrée de `horloge::au_centre`, météo et rendez-vous compris.
        HORLOGE => vec![Cadre([538.0, 150.0, 2038.0, 1300.0])],
        _ => Vec::new(),
    }
}

/// Les pages du texte, dans l'ordre où l'IA les fait, et ce que le programme dessine dessus.
const PAGES: [(u8, &str, &str); 6] = [
    (CIEL, "Sky", "a round star map, a column of text"),
    (MUSIQUE, "Music", "a record player, the song title"),
    (PERFS, "Performance", "three round dials, a chart under them, a panel of figures at the bottom"),
    (HORLOGE, "Clock", "a large clock, the date, the weather"),
    (CERVEAU, "Brain (skip it unless I use Obsidian)", "a graph of glowing dots and thin lines, densest in the middle"),
    (ATELIER, "Workshop (skip it unless I use Obsidian)", "a board of project cards, a column of text"),
];

/// Le texte à coller dans une IA d'images. En anglais : c'est ce qu'elles suivent le mieux ; elle répond dans la
/// langue de la personne. Sans `ambiance`, elle commence par la demander.
pub fn texte(ambiance: &str) -> String {
    let debut = match ambiance.trim().trim_end_matches('.') {
        "" => "First ask me, in one short message, what I want: theme, mood, colors. Wait for my answer before drawing.".into(),
        a => format!("What I want: {a}. Start with picture 1 right away."),
    };
    let images: String = PAGES
        .iter()
        .enumerate()
        .map(|(i, &(page, nom, dessin))| {
            let libres: Vec<String> = zones(page).into_iter().map(|z| format!("- {}\n", z.place())).collect();
            format!("{}. {}.jpeg - {nom}. The app draws {dessin}. Free areas:\n{}", i + 1, crate::themes::CLES[usize::from(page)], libres.concat())
        })
        .collect();
    format!(
        "Help me make a set of matching desktop wallpapers. {}, a Windows app, draws live data on top of them. Always answer in my language.\n\
         {debut}\n\
         Make one picture per page, one at a time: after each, give me its file name and wait for my OK. Same style, palette, light and level of detail in all of them, but a different view of the same world for each page.\n\n\
         RULES FOR EVERY PICTURE\n\
         - Landscape, exactly 16:9, 2560 x 1440 pixels (or the largest 16:9 size you can make). JPEG or PNG, under 15 MB.\n\
         - Dark and calm, like a night scene: about 20% average brightness, 10% in the free areas. A few soft glows near the edges; no bright sky, no white areas.\n\
         - No text, letters, numbers, logo or watermark.\n\
         - Free areas: the app draws its own dials, frames and text there. Keep them very dark, soft and almost plain, as a natural part of the scene. Draw no circle, dial, clock, frame, panel, screen or turntable in them, and do not outline them. Put the scenery and the fine detail around them, toward the edges.\n\
         - Positions start from the left and top edges: in %, then in pixels for 2560 x 1440.\n\n\
         PICTURES\n{images}\n\
         AT THE END\n\
         - The app picks matching text colors by itself. Only if I ask, give five colors as #rrggbb: title, text, soft text (light, easy to read on the card), border, card (very dark).\n\
         - Remind me to save each picture under its file name, then choose them in the app: Settings, Appearance, Create a theme.",
        crate::nom::NOM
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_texte_dit_les_dimensions_et_les_places() {
        let t = texte("  un lagon la nuit. ");
        for mot in [
            "What I want: un lagon la nuit. Start", "exactly 16:9", "2560 x 1440", "JPEG or PNG", "15 MB", "No text", "logo", "in my language", "#rrggbb",
            "1. ciel.jpeg", "2. musique.jpeg", "3. perfs.jpeg", "4. horloge.jpeg", "5. cerveau.jpeg", "6. atelier.jpeg",
            "- circle, center 39%, 50% (994, 714 px), diameter 47% of the width (1212 px)\n- rectangle, x 69-95%, y 5-86% (x 1769-2445, y 70-1237 px)\n",
            "- circle, center 34%, 26% (882, 376 px), diameter 13% of the width (330 px)\n",
        ] {
            assert!(t.contains(mot), "{mot}\n{t}");
        }
        assert!(texte(" ").contains("First ask me") && !t.contains("First ask me"));
        // Assez court pour toutes les IA, même avec la plus longue ambiance.
        let long = texte(&"x".repeat(2 * crate::creer_theme::MAX_SAISIE)).len();
        assert!(long <= 3500 && texte("").is_ascii(), "{long}");
    }

    #[test]
    fn les_zones_sont_dans_l_image() {
        for (page, _, _) in PAGES {
            assert!(!zones(page).is_empty(), "page {page}");
            for z in zones(page) {
                let [g, h, d, b] = match z {
                    Rond(x, y, r) => [x - r, y - r, x + r, y + r],
                    Cadre(c) => c,
                };
                assert!(g >= 0.0 && h >= 0.0 && d <= 2576.0 && b <= 1449.0 && g < d && h < b, "page {page}");
                assert!(z.contient((g + d) * 0.5, (h + b) * 0.5) && !z.contient(g - 1.0, h - 1.0), "page {page}");
            }
        }
        assert!(!Rond(100.0, 100.0, 50.0).contient(140.0, 140.0) && Cadre([50.0, 50.0, 150.0, 150.0]).contient(140.0, 140.0));
    }
}
