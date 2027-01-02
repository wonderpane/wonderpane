// `--apercu <page> <thème> <largeur> <hauteur> <fichier.png> [--cas portable|bureau|complet|station|minimal|choisi]
// [--meteo 1-6 (soleil, nuages, brume, pluie, neige, orage)] [--sombre] [--nombre N] [--coffre <dossier>]` : une page dessinée hors écran avec des données d'exemple. Aucune fenêtre, aucun réseau, rien n'est lu ni écrit dans le profil réel.
// `page` : cerveau, suivi, performances, actions, ciel, musique, atelier, horloge (les deux premières pages
// absentes de la version publique le sont aussi ici). `thème` : nom de dossier ou rang.
use std::rc::Rc;

use windows::core::{Error, Result};
use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnDemand};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

use crate::config::{self, ATELIER, AUCUNE, CERVEAU, CIEL, HORLOGE, MUSIQUE, PAGES, PERFS};
#[cfg(feature = "perso")]
use crate::config::{ACTIONS, SUIVI};
use crate::{cerveau, commun};

fn refus(texte: &str) -> Error {
    Error::new(E_INVALIDARG, texte)
}

pub unsafe fn lancer(args: &[String]) -> Result<()> {
    let [page, theme, largeur, hauteur, fichier, ..] = args else {
        return Err(refus("--apercu <page> <thème> <largeur> <hauteur> <fichier.png>"));
    };
    // La fenêtre de premier lancement : `--apercu accueil <thème> <l> <h> <png>`, à sa propre taille.
    if page.eq_ignore_ascii_case("accueil") {
        if config::profil().is_none() {
            config::sans_dossier();
        }
        crate::perso::fictif();
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        return crate::accueil::capturer(std::path::Path::new(fichier)).ok_or_else(|| Error::from_hresult(E_FAIL));
    }
    // Une rubrique des réglages : `--apercu reglages0 <thème> <l> <h> <png> [--ppp 144] [--defile 300]`.
    // `reglages0simple` : sans « Tous les réglages ».
    let rubrique = page.strip_prefix("reglages").map(|n| (n.trim_end_matches("simple"), n.ends_with("simple")));
    if let Some((n, simple)) = rubrique.and_then(|(n, s)| Some((n.parse::<u8>().ok()?, s))).filter(|r| r.0 < 5) {
        if config::profil().is_none() {
            config::sans_dossier();
        }
        crate::perso::fictif();
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let nombre = |nom: &str| args.iter().position(|a| a == nom).and_then(|i| args.get(i + 1)).and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
        let (l, h) = (largeur.parse().unwrap_or(780), hauteur.parse().unwrap_or(720));
        // `--offre` : une version fictive à proposer, en mémoire seulement (version publique).
        if args.iter().any(|a| a == "--offre") {
            crate::maj::exemple();
        }
        // `--createur` : « Apparence » ouvert sur « Créer un thème ».
        if args.iter().any(|a| a == "--createur") {
            crate::fenetre::voir_createur();
        }
        // `--animal` : « Mon compagnon » ouvert sur « Mon animal ».
        if args.iter().any(|a| a == "--animal") {
            crate::fenetre::voir_animal();
        }
        return crate::fenetre::capturer(n, !simple, l, h, nombre("--ppp") as u32, nombre("--defile"), std::path::Path::new(fichier)).ok_or_else(|| Error::from_hresult(E_FAIL));
    }
    let page = (AUCUNE + 1..PAGES.len() as u8)
        .find(|&p| config::existe(p) && PAGES[p as usize].eq_ignore_ascii_case(page))
        .ok_or_else(|| refus("page inconnue ou absente de cette version"))?;
    let taille = |s: &str| s.parse::<u32>().ok().filter(|v| (64..=8192).contains(v)).ok_or_else(|| refus("taille refusée"));
    let (w, h) = (taille(largeur)?, taille(hauteur)?);

    if config::profil().is_none() {
        config::sans_dossier();
    }
    crate::unites::AMERICAIN.store(args.iter().any(|a| a == "--12h"), std::sync::atomic::Ordering::Relaxed);
    crate::unites::regler(if args.iter().any(|a| a == "--fahrenheit") { 2 } else { 0 });
    crate::perso::fictif();
    // Un agenda fictif : rien n'est demandé, seul l'affichage en dépend.
    let mut l = crate::lieu::actuel();
    l.agenda = "https://example.invalid/demo.ics".into();
    crate::lieu::regler_en_memoire(l);
    // Image destinée à être montrée : noms et tâches masqués.
    if std::env::args().any(|a| a == "--partage") {
        commun::MASQUE.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    let theme = crate::themes::rang(theme)
        .or_else(|| theme.parse().ok().filter(|&i| crate::themes::liste().iter().any(|t| t.0 == i)))
        .ok_or_else(|| refus("thème inconnu"))?;
    commun::choisir_theme(theme);
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
    let wic = commun::wic().ok_or_else(|| Error::from_hresult(E_FAIL))?;
    let image = wic.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnDemand)?;
    let rtp = D2D1_RENDER_TARGET_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0,
        dpiY: 96.0,
        ..Default::default()
    };
    commun::hors_ecran(factory.CreateWicBitmapRenderTarget(&image, &rtp)?);
    // `--barre 0,0,0,48` : la place prise par une barre des tâches (gauche, haut, droite, bas).
    if let Some(v) = args.iter().position(|a| a == "--barre").and_then(|i| args.get(i + 1)) {
        let mut m = [0.0; 4];
        m.iter_mut().zip(v.split(',')).for_each(|(m, x)| *m = x.parse().unwrap_or(0.0));
        commun::regler_marges(m);
    }
    dessiner(&factory, page, theme, w, h, args)?;

    let mut pixels = vec![0u8; (w * h * 4) as usize];
    image.CopyPixels(std::ptr::null(), w * 4, &mut pixels)?;
    let bgr: Vec<u8> = pixels.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    crate::assistant::png(std::path::Path::new(fichier), w as usize, h as usize, &bgr)
}

unsafe fn dessiner(factory: &ID2D1Factory, page: u8, theme: usize, w: u32, h: u32, args: &[String]) -> Result<()> {
    let hwnd = HWND::default();
    // Le profil de PC simulé. « minimal » : ni ville, ni musique, ni mesure facultative.
    let cas = args.iter().position(|a| a == "--cas").and_then(|i| args.get(i + 1)).map_or("complet", String::as_str);
    if !crate::perfs::CAS.contains(&cas) {
        return Err(refus("--cas : portable, bureau, complet, station, minimal ou choisi"));
    }
    let minimal = cas == "minimal";
    if let Some(essai) = args.iter().position(|a| a == "--meteo").and_then(|i| args.get(i + 1)).and_then(|v| v.parse().ok()) {
        crate::effets::regler(true, 1, essai);
    }
    // Le nombre d'éléments d'exemple (Atelier, Actions) ; 0 : le jeu habituel.
    let nombre: usize = args.iter().position(|a| a == "--nombre").and_then(|i| args.get(i + 1)).and_then(|v| v.parse().ok()).unwrap_or(0);
    if minimal {
        crate::lieu::oublier();
    }
    // `--tour N` : la page N+1 d'un contenu qui alterne (Atelier, Actions).
    let tour: u64 = args.iter().position(|a| a == "--tour").and_then(|i| args.get(i + 1)).and_then(|v| v.parse().ok()).unwrap_or(0);
    let perdu = match page {
        CERVEAU => {
            let mut c = cerveau::Cfg::DEFAULT;
            cerveau::suivre_theme(&mut c, crate::themes::theme(theme));
            // `--coffre` : un coffre d'essai, lu comme le programme le fait (graphe d'exemple s'il est trop petit).
            let coffre = args.iter().position(|a| a == "--coffre").and_then(|i| args.get(i + 1));
            let texte = coffre.and_then(|d| crate::creation::graph_text(std::path::Path::new(d))).unwrap_or_else(|| crate::DATA.to_string());
            let g = Rc::new(cerveau::parse(&texte));
            let neb = Rc::new(crate::creation::nebula(&texte, 1));
            let mut sim = cerveau::Sim::new(c, g, neb);
            sim.day_hour = 21.0;
            for _ in 0..200 {
                sim.step(0.05);
            }
            let vue = cerveau::View { rc: RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 }, w, h, pano: None };
            let t = cerveau::create_target(&sim, factory, hwnd, &vue)?;
            cerveau::render(&sim, &t, &vue)
        }
        PERFS => {
            crate::perfs::donnees_fictives(cas);
            let mut c = crate::perfs::Cible::creer(factory, hwnd, w, h)?;
            c.sombre = args.iter().any(|a| a == "--sombre");
            c.choix = crate::perfs::choix_essai(cas);
            // Les aiguilles montent en quelques images : attendre qu'elles soient posées.
            for _ in 0..if cfg!(test) { 1 } else { 60 } {
                c.dessiner(true, 1.0);
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            crate::controle::vider();
            c.recomposer();
            c.dessiner(true, 1.0)
        }
        CIEL => {
            crate::ciel::donnees_fictives();
            if args.iter().any(|a| a == "--sans-ville") {
                crate::lieu::oublier();
            }
            if !minimal {
                crate::meteo::donnees_fictives();
            }
            crate::ciel::Cible::creer(factory, hwnd, w, h)?.dessiner(7, 1.0)
        }
        MUSIQUE => {
            if !minimal {
                crate::musique::donnees_fictives(nombre > 0);
            }
            crate::musique::Cible::creer(factory, hwnd, w, h)?.dessiner(3, 1.0)
        }
        ATELIER => {
            crate::atelier::donnees_fictives(nombre);
            let mut c = crate::atelier::Cible::creer(factory, hwnd, w, h)?;
            c.avancer(tour);
            c.dessiner(3, 1.0)
        }
        HORLOGE => {
            if !minimal {
                crate::meteo::donnees_fictives();
                crate::agenda::donnees_fictives();
            }
            if args.iter().any(|a| a == "--sans-ville") {
                crate::lieu::oublier();
            }
            crate::horloge::Cible::creer(factory, hwnd, w, h)?.dessiner(1.0)
        }
        #[cfg(feature = "perso")]
        SUIVI => {
            crate::suivi::donnees_fictives();
            crate::suivi::Cible::creer(factory, hwnd, w, h)?.dessiner(0, true, 1.0)
        }
        #[cfg(feature = "perso")]
        ACTIONS => {
            crate::bourse::donnees_fictives(nombre);
            let mut c = crate::actions::Cible::creer(factory, hwnd, w, h)?;
            c.avancer(tour);
            c.dessiner(1.0)
        }
        _ => true,
    };
    if perdu {
        return Err(Error::new(E_FAIL, "le dessin a échoué"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Une page dessinée hors écran ; rend les textes qui ne tiennent pas dans leur cadre.
    unsafe fn defauts(factory: &ID2D1Factory, page: u8, theme: usize, (w, h): (u32, u32), options: &[&str]) -> Vec<String> {
        let wic = commun::wic().expect("WIC");
        let image = wic.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnDemand).unwrap();
        let rtp = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        commun::hors_ecran(factory.CreateWicBitmapRenderTarget(&image, &rtp).unwrap());
        let args: Vec<String> = options.iter().map(|s| s.to_string()).collect();
        crate::controle::commencer();
        dessiner(factory, page, theme, w, h, &args).unwrap();
        let releve = crate::controle::finir();
        assert!(!releve.textes.is_empty() || page == CERVEAU, "aucun texte relevé : page {page} {options:?} {w}x{h}");
        crate::controle::defauts(&releve)
    }

    #[test]
    fn chaque_texte_tient_dans_son_cadre() {
        // `HUBLOT_CADRAGE=ciel` : une seule page, pour corriger.
        let seule = std::env::var("HUBLOT_CADRAGE").unwrap_or_default();
        unsafe {
            config::sans_dossier();
            crate::perso::fictif();
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).unwrap();
            let mut rapport = Vec::new();
            for page in AUCUNE + 1..PAGES.len() as u8 {
                if !config::existe(page) || page == CERVEAU || (!seule.is_empty() && !PAGES[page as usize].eq_ignore_ascii_case(&seule)) {
                    continue;
                }
                let variantes: Vec<Vec<&str>> = match PAGES[page as usize].to_ascii_lowercase().as_str() {
                    "actions" => vec![vec!["--nombre", "3"], vec!["--nombre", "18"], vec!["--nombre", "18", "--tour", "1"], vec!["--nombre", "40"], vec!["--nombre", "40", "--tour", "1"], vec!["--nombre", "40", "--tour", "2"]],
                    "atelier" => vec![vec![], vec!["--nombre", "12"], vec!["--nombre", "12", "--tour", "1"], vec!["--nombre", "12", "--tour", "2"], vec!["--nombre", "12", "--tour", "3"]],
                    "ciel" => vec![vec![], vec!["--sans-ville"]],
                    "musique" => vec![vec![], vec!["--nombre", "1"], vec!["--cas", "minimal"]],
                    "performances" => crate::perfs::CAS.iter().map(|c| vec!["--cas", *c]).collect(),
                    "horloge" => vec![vec![], vec!["--cas", "minimal"], vec!["--sans-ville"]],
                    _ => vec![vec![]],
                };
                for (theme, t) in crate::themes::liste() {
                    let nom = &t.id;
                    commun::choisir_theme(theme);
                    for langue in [2u8, 1] {
                        crate::langue::regler(langue);
                        for options in &variantes {
                            for taille in [(1920, 1080), (2560, 1440), (3440, 1440), (1080, 1920), (1366, 768)] {
                                for d in defauts(&factory, page, theme, taille, options) {
                                    rapport.push(format!("{} {nom} {} {options:?} {taille:?} : {d}", PAGES[page as usize], if langue == 1 { "en" } else { "fr" }));
                                }
                            }
                        }
                    }
                }
            }
            assert!(rapport.is_empty(), "{} défauts :\n{}", rapport.len(), rapport.join("\n"));
        }
    }
}
