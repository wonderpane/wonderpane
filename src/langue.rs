// Deux langues : `tr("English", "Français")`, selon la langue de Windows.
// Forcée par le réglage `langue` (0 = Windows, 1 = anglais, 2 = français) ou par `--langue en|fr`, qui passe devant.
use std::sync::atomic::{AtomicBool, Ordering};

static ANGLAIS: AtomicBool = AtomicBool::new(false);

#[link(name = "kernel32")]
extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

/// L'option `--langue` de la ligne de commande, sinon le réglage, sinon Windows.
pub fn regler(reglage: u8) {
    let args: Vec<String> = std::env::args().collect();
    let option = args.iter().position(|a| a == "--langue").and_then(|i| args.get(i + 1)).map(String::as_str);
    let anglais = match (option, reglage) {
        (Some("en"), _) => true,
        (Some("fr"), _) => false,
        (_, 1) => true,
        (_, 2) => false,
        // Les dix bits bas donnent la langue ; 0x0C : français.
        _ => unsafe { GetUserDefaultUILanguage() & 0x3FF != 0x0C },
    };
    ANGLAIS.store(anglais, Ordering::Relaxed);
}

pub fn anglais() -> bool {
    ANGLAIS.load(Ordering::Relaxed)
}

/// Le texte dans la langue courante. Pour un menu ou une fenêtre : `HSTRING::from(tr("Quit", "Quitter"))`.
pub fn tr<'a>(en: &'a str, fr: &'a str) -> &'a str {
    if anglais() { en } else { fr }
}

/// Les noms tenus en français dans des tables (thèmes, essais de météo, scènes, ciel) : à passer par ici avant affichage.
pub fn nom(fr: &str) -> &str {
    if !anglais() {
        return fr;
    }
    match fr {
        "Astrolabe céleste" => "Celestial astrolabe",
        "Bokeh & rosée" => "Bokeh & dew",
        "Topographie nocturne" => "Night topography",
        "Encre & feuille d'or" => "Ink & gold leaf",
        "Astrolabe céleste (méridiens & fuseaux)" => "Celestial astrolabe (meridians & zones)",
        "Bokeh & fils de rosée (diaphragmes & brise)" => "Bokeh & dew threads (apertures & breeze)",
        "Topographique (courbes de niveau nocturnes)" => "Topographic (night contour lines)",
        "Encre & feuille d'or (sumi-e minimaliste)" => "Ink & gold leaf (minimal sumi-e)",
        "Horlogerie (steampunk)" => "Clockwork (steampunk)",
        "Discrète" => "Subtle",
        "Normale" => "Normal",
        "Marquée" => "Strong",
        "Météo réelle" => "Real weather",
        "Soleil" => "Sun",
        "Nuages" => "Clouds",
        "Brume" => "Mist",
        "Pluie" => "Rain",
        "Neige" => "Snow",
        "Orage" => "Storm",
        "Matin" => "Morning",
        "Journée" => "Day",
        "Soir" => "Evening",
        "Other / Autre" => "Other",
        "Mercure" => "Mercury",
        "Vénus" => "Venus",
        "Saturne" => "Saturn",
        "Grande Ourse" => "Ursa Major",
        "Petite Ourse" => "Ursa Minor",
        "Cassiopée" => "Cassiopeia",
        "Céphée" => "Cepheus",
        "Cygne" => "Cygnus",
        "Lyre" => "Lyra",
        "Aigle" => "Aquila",
        "Hercule" => "Hercules",
        "Couronne boréale" => "Corona Borealis",
        "Bouvier" => "Boötes",
        "Lion" => "Leo",
        "Vierge" => "Virgo",
        "Gémeaux" => "Gemini",
        "Cocher" => "Auriga",
        "Taureau" => "Taurus",
        "Grand Chien" => "Canis Major",
        "Petit Chien" => "Canis Minor",
        "Persée" => "Perseus",
        "Andromède" => "Andromeda",
        "Pégase" => "Pegasus",
        "Scorpion" => "Scorpius",
        "Sagittaire" => "Sagittarius",
        "Bélier" => "Aries",
        "Poisson austral" => "Piscis Austrinus",
        _ => fr,
    }
}
