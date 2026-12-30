// Le nom du programme et ce qui en dépend. Deux programmes, un seul code : « Wonderpane » (public)
// et « Hublot » (feature `perso`). Ne l'écrire nulle part ailleurs.
use windows::core::{w, PCWSTR};

macro_rules! selon {
    ($($n:ident = $perso:literal / $public:literal;)*) => {
        $(
            #[cfg(feature = "perso")]
            pub const $n: PCWSTR = w!($perso);
            #[cfg(not(feature = "perso"))]
            pub const $n: PCWSTR = w!($public);
        )*
    };
}

/// Nom affiché, dossier de `%APPDATA%` et valeur de démarrage avec Windows.
pub const NOM: &str = if cfg!(feature = "perso") { "Hublot" } else { "Wonderpane" };

/// Le dossier de `%APPDATA%` de la version privée, que la version publique n'utilise jamais.
pub const DOSSIER_PRIVE: &str = "Hublot";

selon! {
    TITRE = "Hublot" / "Wonderpane";
    MUTEX = "Hublot.Instance" / "Wonderpane.Instance";
    FENETRE = "HublotWindow" / "WonderpaneWindow";
    MENU = "Hublot menu" / "Wonderpane menu";
    CHAT = "HublotChat" / "WonderpaneChat";
    CHAT_TITRE = "Hublot - chat" / "Wonderpane - chat";
    REGLAGES = "HublotReglages" / "WonderpaneReglages";
    PLAN = "HublotPlan" / "WonderpanePlan";
    PARCHEMIN = "HublotParchemin" / "WonderpaneParchemin";
    MESSAGE_TITRE = "Hublot - message" / "Wonderpane - message";
}
