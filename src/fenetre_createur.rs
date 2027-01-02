// Vue « Créer un thème » de la rubrique Apparence, export et suppression d'un thème personnel. La logique est dans creer_theme.rs.
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::Dialogs::{ChooseColorW, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW};
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::{h, lire, ppp, Champ, Mise, EM_SETLIMITTEXT, RECONSTRUIRE};
use crate::accueil::nom_page;
use crate::config::{Config, AUCUNE, CIEL, PERFS};
use crate::creer_theme::{self, Demande, MAX_SAISIE};
use crate::decor;
use crate::langue::tr;
use crate::{partage, photo, themes};

/// Mis de côté, repris en 1.0. À `false`, le bouton « Créer un thème… » n'apparaît pas et rien n'ouvre la vue ; l'export et
/// la suppression d'un thème restent.
pub const PROPOSE: bool = false;

pub static VISIBLE: AtomicBool = AtomicBool::new(false);

pub const OUVRIR: u8 = 0;
const RETOUR: u8 = 1;
const EXPORTER: u8 = 2;
const NOM: u8 = 3;
const AUTEUR: u8 = 4;
const CREER: u8 = 5;
const RECOMMENCER: u8 = 6;
const AMBIANCE: u8 = 7;
const COPIER: u8 = 8;
const SUPPRIMER: u8 = 9;
/// Puis le numéro de la page.
const IMAGE: u8 = 10;
const RETIRER: u8 = 20;
/// Puis le rang de la couleur.
const COULEUR: u8 = 30;

/// `wParam` de `RECONSTRUIRE` quand la création est finie.
pub const CREE: usize = 2;

/// Une image acceptée et ce qu'on y a vu.
#[derive(Clone)]
struct Image {
    chemin: PathBuf,
    /// Proposées d'après elle.
    couleurs: [u32; 5],
    /// Elle porte des cadrans aux places de Performances (regardé pour cette page seulement).
    cadrans: bool,
    /// Pages où elle est trop claire ou trop chargée sous les textes.
    claire: Vec<u8>,
}

/// Une page dans l'ordre des choix : son rang est pris dès le choix, avant la fin du contrôle.
struct Case {
    page: u8,
    image: Option<Image>,
    /// Le contrôle attendu pour cette page, 0 : aucun.
    demande: u32,
}

/// Ce qui est saisi, gardé d'une construction de la fenêtre à l'autre.
struct Brouillon {
    nom: String,
    auteur: String,
    cases: Vec<Case>,
    /// Les couleurs changées à la main.
    choisies: [Option<u32>; 5],
    /// Ce que raconte le thème, pour le texte à donner à une IA d'images ; et si le presse-papiers l'a pris.
    ambiance: String,
    copie: Option<bool>,
    message: String,
    /// Création en cours, puis son résultat (dossier du thème) à appliquer.
    creation: bool,
    cree: Option<Result<String, String>>,
}

impl Brouillon {
    const VIDE: Brouillon = Brouillon { nom: String::new(), auteur: String::new(), cases: Vec::new(), choisies: [None; 5], ambiance: String::new(), copie: None, message: String::new(), creation: false, cree: None };

    /// Page et image, dans l'ordre des choix.
    fn images(&self) -> Vec<(u8, Image)> {
        self.cases.iter().filter_map(|c| Some((c.page, c.image.clone()?))).collect()
    }

    fn attente(&self) -> bool {
        self.cases.iter().any(|c| c.demande != 0)
    }

    fn couleurs(&self) -> [u32; 5] {
        let images = self.images();
        // AUCUNE n'a pas d'image à elle : celle des pages sans image.
        let proposees = creer_theme::de_page(&images, cadrans(&images), AUCUNE).map_or(themes::COULEURS, |i| i.1.couleurs);
        std::array::from_fn(|i| self.choisies[i].unwrap_or(proposees[i]))
    }

    /// Prend le rang d'une page (ou garde le sien) et note le contrôle attendu.
    fn reserver(&mut self, page: u8, demande: u32) {
        match self.cases.iter_mut().find(|c| c.page == page) {
            Some(c) => c.demande = demande,
            None => self.cases.push(Case { page, image: None, demande }),
        }
    }

    /// Le résultat d'un contrôle. Ignoré si l'image a été retirée ou rechoisie entre-temps.
    fn poser(&mut self, page: u8, demande: u32, resultat: Result<Image, String>) {
        let Some(i) = self.cases.iter().position(|c| c.page == page && c.demande == demande) else { return };
        self.cases[i].demande = 0;
        match resultat {
            Ok(image) => self.cases[i].image = Some(image),
            Err(e) => {
                self.message = e;
                if self.cases[i].image.is_none() {
                    self.cases.remove(i);
                }
            }
        }
    }
}

static BROUILLON: Mutex<Brouillon> = Mutex::new(Brouillon::VIDE);
/// Numéro du prochain contrôle d'image.
static DEMANDE: AtomicU32 = AtomicU32::new(1);

fn brouillon() -> std::sync::MutexGuard<'static, Brouillon> {
    BROUILLON.lock().unwrap_or_else(|e| e.into_inner())
}

/// L'image choisie pour Performances porte-t-elle ses cadrans ?
fn cadrans(images: &[(u8, Image)]) -> bool {
    images.iter().any(|(page, i)| *page == PERFS && i.cadrans)
}

/// Les pages où l'image, à elles ou commune, est trop claire ou trop chargée. Une image qui porte ses cadrans clairs
/// va comme elle est.
fn trop_claires(images: &[(u8, Image)]) -> Vec<u8> {
    let cadrans = cadrans(images);
    creer_theme::pages()
        .filter(|&p| creer_theme::de_page(images, cadrans, p).is_some_and(|i| i.1.claire.contains(&p) && !(p == PERFS && i.0 == PERFS && cadrans)))
        .collect()
}

/// Contrôle une image et en tire des couleurs. Décode l'image : hors du fil de la fenêtre. COM initialisé.
fn examiner(page: u8, chemin: PathBuf) -> Result<Image, String> {
    creer_theme::lire_image(&chemin)?;
    let illisible = || tr("This picture could not be read.", "Cette image n'a pas pu être lue.").to_string();
    let pixels = unsafe { crate::accueil::reduire(&chemin, 64, 36) }.ok_or_else(illisible)?;
    let reduite = photo::reduite(&chemin).ok_or_else(illisible)?;
    let claire = creer_theme::pages().filter(|&p| {
        let zones = decor::zones(p);
        !zones.is_empty() && !reduite.conforme(&zones)
    });
    Ok(Image { couleurs: creer_theme::proposer(&pixels), cadrans: page == PERFS && photo::cadrans(&chemin), claire: claire.collect(), chemin })
}

/// La vue remplie avec le décor d'un thème livré, pour `--apercu`.
pub fn exemple() {
    VISIBLE.store(true, Ordering::Relaxed);
    let image = crate::commun::racine().join("images").join("themes").join("bokeh").join("ciel.jpeg");
    let mut b = brouillon();
    b.nom = tr("My lagoon", "Mon lagon").into();
    if let Ok(i) = examiner(CIEL, image) {
        b.reserver(CIEL, 1);
        b.poser(CIEL, 1, Ok(i));
    }
}

/// Sous les vignettes, à droite de « Partager mon bureau » : l'export et la suppression d'un thème créé ou importé.
/// Rend le `y` qui suit.
pub(super) unsafe fn exporter(m: &Mise, rang: usize, x: i32, y: i32, l: i32) -> i32 {
    let racine = themes::dossier_perso();
    let t = themes::theme(rang);
    if !racine.as_ref().is_some_and(|d| t.dossier.parent() == Some(d.as_path())) {
        return y + 38;
    }
    m.bouton(Champ::Createur(EXPORTER), tr("Export this theme (.zip)", "Exporter ce thème (.zip)"), x + 178, y, 200);
    if racine.is_some_and(|d| themes::supprimable(t, &d)) {
        m.bouton(Champ::Createur(SUPPRIMER), tr("Delete this theme…", "Supprimer ce thème…"), x + 386, y, 170);
    }
    m.paragraphe(tr("Only share pictures you have the right to share.", "Ne partagez que des images que vous avez le droit de partager."), x, y + 34, l) + 4
}

/// Demande, puis met à la corbeille le dossier du thème en cours. Un échec laisse tout comme avant.
unsafe fn supprimer(f: HWND) {
    let rang = crate::config().theme;
    let t = themes::theme(rang);
    let echec = || {
        let pourquoi = tr("Nothing changed. One of its files may be open in another program.", "Rien n'a changé. Un de ses fichiers est peut-être ouvert dans un autre programme.");
        partage::signaler(Err(format!("{}\n{pourquoi}", tr("This theme was not deleted.", "Ce thème n'a pas été supprimé."))));
    };
    if !themes::dossier_perso().is_some_and(|d| themes::supprimable(t, &d)) {
        return echec();
    }
    let suite = tr("Its folder goes to the Recycle Bin.", "Son dossier va à la corbeille.");
    let question = format!("{} {}{}\n\n{suite}", tr("Delete the theme", "Supprimer le thème"), t.nom(), tr("?", " ?"));
    if !partage::oui(f, &question) {
        return;
    }
    // Un thème fourni d'abord : plus rien n'affiche les images qui partent.
    let avant = crate::config();
    let repli = themes::valide(usize::MAX);
    if avant.theme == rang {
        crate::appliquer(Config { theme: repli, ..avant });
    }
    if !crate::retirer::corbeille(std::slice::from_ref(&t.dossier)) && t.dossier.exists() {
        if avant.theme == rang {
            // Changer de thème remet le Cerveau à neuf : la seconde fois rend ses réglages.
            crate::appliquer(avant);
            crate::appliquer(avant);
        }
        return echec();
    }
    t.retirer();
    super::oublier_theme(rang, repli);
}

pub(super) unsafe fn construire(m: &Mise, x: i32, mut y: i32, l: i32) -> i32 {
    // Une copie : un verrou tenu bloquerait la pastille qui se dessine pendant la construction.
    let (nom_saisi, auteur, images, couleurs, message, attente, creation, ambiance, copie) = {
        let b = brouillon();
        (b.nom.clone(), b.auteur.clone(), b.images(), b.couleurs(), b.message.clone(), b.attente(), b.creation, b.ambiance.clone(), b.copie)
    };
    m.intertitre(tr("Create a theme", "Créer un thème"), x, y, 200);
    m.bouton(Champ::Createur(RETOUR), tr("Back to the themes", "Retour aux thèmes"), x + l - 180, y - 5, 180);
    y += 34;
    for (id, nom, texte) in [(NOM, tr("Name", "Nom"), &nom_saisi), (AUTEUR, tr("Author (optional)", "Auteur (facultatif)"), &auteur)] {
        m.etiquette(nom, x, y, 150);
        let c = m.champ(Champ::Createur(id), w!("EDIT"), texte, WS_BORDER.0 | ES_AUTOHSCROLL as u32, x + 160, y - 3, 280, 24);
        SendMessageW(c, EM_SETLIMITTEXT, Some(WPARAM(MAX_SAISIE)), Some(LPARAM(0)));
        y += 30;
    }
    y += 8;
    m.intertitre(tr("1. Have the pictures made by an AI", "1. Faire faire les images par une IA"), x, y, l);
    y += 24;
    y = m.paragraphe(
        tr(
            "Copy the text and paste it into the picture AI of your choice. It says what to draw and where to leave room; the AI asks for your wishes, then makes one picture per page.",
            "Copiez le texte et collez-le dans l'IA d'images de votre choix. Il dit quoi dessiner et où laisser la place ; l'IA demande vos souhaits, puis fait une image par page.",
        ),
        x, y, l,
    );
    m.etiquette(tr("Mood (optional)", "Ambiance (facultatif)"), x, y + 3, 150);
    let c = m.champ(Champ::Createur(AMBIANCE), w!("EDIT"), &ambiance, WS_BORDER.0 | ES_AUTOHSCROLL as u32, x + 160, y, l - 160, 24);
    SendMessageW(c, EM_SETLIMITTEXT, Some(WPARAM(2 * MAX_SAISIE)), Some(LPARAM(0)));
    y += 28;
    y = m.paragraphe(tr("Example: a lagoon at night, coral, soft turquoise light.", "Exemple : un lagon la nuit, des coraux, une douce lumière turquoise."), x + 160, y, l - 160);
    m.bouton(Champ::Createur(COPIER), tr("Copy the text for the AI", "Copier le texte pour l'IA"), x, y, 230);
    y += 36;
    if let Some(fait) = copie {
        let suite = if fait {
            tr("Text copied: paste it into your picture AI.", "Texte copié : collez-le dans votre IA d'images.")
        } else {
            tr("The clipboard is busy: try again.", "Le presse-papiers est occupé : réessayez.")
        };
        y = m.paragraphe(suite, x, y, l);
    }
    y += 8;
    m.intertitre(tr("2. Choose the pictures", "2. Choisir les images"), x, y, l);
    y += 24;
    y = m.paragraphe(tr("One picture is enough: a page without its own uses the first one you chose. The program draws the dials.", "Une seule image suffit : une page sans image à elle prend la première que vous avez choisie. Le programme dessine les cadrans."), x, y, l);
    for page in creer_theme::pages() {
        let nom = images.iter().find(|i| i.0 == page).and_then(|i| i.1.chemin.file_name()).map(|n| n.to_string_lossy().into_owned());
        let etat = nom.unwrap_or_else(|| {
            if images.is_empty() {
                "—".into()
            } else {
                tr("Same as the first", "Comme la première").into()
            }
        });
        m.etiquette(nom_page(page), x, y + 2, 150);
        let choisie = images.iter().any(|i| i.0 == page);
        m.etiquette(&etat.replace('&', "&&"), x + 160, y + 2, l - if choisie { 390 } else { 290 });
        if choisie {
            m.bouton(Champ::Createur(RETIRER + page), tr("Remove", "Retirer"), x + l - 220, y - 3, 90);
        }
        m.bouton(Champ::Createur(IMAGE + page), tr("Choose…", "Choisir…"), x + l - 120, y - 3, 120);
        y += 32;
    }
    let claires = trop_claires(&images);
    if !claires.is_empty() {
        let noms: Vec<&str> = claires.into_iter().map(nom_page).collect();
        let suite = tr("Texts will be harder to read there: ask the AI for a darker, calmer version.", "Les textes s'y liront moins bien : demandez à l'IA une version plus sombre et plus calme.");
        y = m.paragraphe(&format!("{} {}. {suite}", tr("Picture too bright or too busy for:", "Image trop claire ou trop chargée pour :"), noms.join(", ")), x, y, l);
    }
    y += 8;
    m.intertitre(tr("3. Colors (click to change)", "3. Couleurs (cliquer pour changer)"), x, y, l);
    y += 24;
    let noms = [tr("Title", "Titre"), tr("Text", "Texte"), tr("Soft text", "Texte doux"), tr("Border", "Bordure"), tr("Card", "Carte")];
    let large = (l + 4) / 5;
    for (i, nom) in noms.into_iter().enumerate() {
        m.champ(Champ::Createur(COULEUR + i as u8), w!("BUTTON"), nom, BS_OWNERDRAW as u32, x + large * i as i32, y, large - 4, 30);
    }
    y += 38;
    if !creer_theme::lisibles(couleurs) {
        y = m.paragraphe(tr("Some text will be hard to read on the card.", "Certains textes se liront mal sur la carte."), x, y, l);
    }
    if !message.is_empty() {
        y = m.paragraphe(&message, x, y, l);
    } else if creation {
        y = m.paragraphe(tr("Creating the theme, a few seconds…", "Création en cours, quelques secondes…"), x, y, l);
    } else if attente {
        y = m.paragraphe(tr("Checking the picture…", "Contrôle de l'image…"), x, y, l);
    }
    m.bouton(Champ::Createur(CREER), tr("Create and apply", "Créer et appliquer"), x, y, 200);
    m.bouton(Champ::Createur(RECOMMENCER), tr("Start over", "Recommencer"), x + 212, y, 150);
    y += 36;
    y = m.paragraphe(tr("Your pictures are copied, never moved. If you share the theme, only use pictures you have the right to share.", "Vos images sont copiées, jamais déplacées. Si vous partagez le thème, ne prenez que des images que vous avez le droit de partager."), x, y, l);
    y + 8
}

/// Un bouton de couleur : sa pastille et son nom.
pub(super) unsafe fn pastille(d: &DRAWITEMSTRUCT, id: u8) {
    let Some(i) = id.checked_sub(COULEUR).filter(|&i| i < 5) else { return };
    let c = brouillon().couleurs()[usize::from(i)];
    let k = ppp(GetParent(d.hwndItem).unwrap_or_default()) as f32 / 96.0;
    let px = |v: f32| (v * k) as i32;
    let (dc, r) = (d.hDC, d.rcItem);
    FillRect(dc, &r, GetSysColorBrush(COLOR_BTNFACE));
    let mut pastille = r;
    (pastille.left, pastille.top, pastille.bottom) = (r.left + px(5.0), r.top + px(5.0), r.bottom - px(5.0));
    pastille.right = pastille.left + px(20.0);
    let fond = CreateSolidBrush(colorref(c));
    FillRect(dc, &pastille, fond);
    let _ = DeleteObject(fond.into());
    let _ = FrameRect(dc, &pastille, GetSysColorBrush(COLOR_BTNSHADOW));
    let mut nom = [0u16; 32];
    let n = GetWindowTextW(d.hwndItem, &mut nom).max(0) as usize;
    let mut boite = r;
    boite.left = pastille.right + px(6.0);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, COLORREF(GetSysColor(COLOR_BTNTEXT)));
    let avant = SelectObject(dc, HGDIOBJ(lire(|e| e.police) as *mut _));
    DrawTextW(dc, &mut nom[..n], &mut boite, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
    SelectObject(dc, avant);
    if d.itemState.0 & ODS_FOCUS.0 != 0 {
        let _ = DrawFocusRect(dc, &r);
    }
}

/// `0xrrggbb` ↔ COLORREF (`0x00bbggrr`) : le même échange dans les deux sens.
fn colorref(c: u32) -> COLORREF {
    COLORREF(c.swap_bytes() >> 8)
}

/// La boîte de couleurs de Windows. None : on renonce.
unsafe fn choisir_couleur(parent: HWND, c: u32) -> Option<u32> {
    let mut gardees = [COLORREF(0x00ff_ffff); 16];
    let mut o = CHOOSECOLORW {
        lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: parent,
        rgbResult: colorref(c),
        lpCustColors: gardees.as_mut_ptr(),
        Flags: CC_RGBINIT | CC_FULLOPEN,
        ..Default::default()
    };
    ChooseColorW(&mut o).as_bool().then(|| colorref(o.rgbResult.0).0)
}

/// Quitter un champ de saisie le garde.
pub(super) unsafe fn quitter(id: u8) {
    let Some(c) = lire(|e| e.champs.iter().find(|x| x.0 == Champ::Createur(id)).map(|x| x.1)) else { return };
    let mut t = [0u16; 2 * MAX_SAISIE + 1];
    let n = GetWindowTextW(h(c), &mut t).max(0) as usize;
    let t = String::from_utf16_lossy(&t[..n]);
    match id {
        NOM => brouillon().nom = t,
        AUTEUR => brouillon().auteur = t,
        AMBIANCE => brouillon().ambiance = t,
        _ => {}
    }
}

/// Fait le travail dans un fil (COM initialisé), puis fait reconstruire la fenêtre avec ce `wParam`.
/// Fenêtre fermée entre-temps : `sans_fenetre`.
fn en_fil(f: HWND, wp: usize, travail: impl FnOnce() + Send + 'static, sans_fenetre: fn()) {
    let fenetre = f.0 as isize;
    crate::commun::fil("aperçu", move || unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        travail();
        if PostMessageW(Some(HWND(fenetre as *mut _)), RECONSTRUIRE, WPARAM(wp), LPARAM(0)).is_err() {
            sans_fenetre();
        }
    });
}

/// Contrôle l'image choisie ; son rang est pris tout de suite.
fn ajouter(f: HWND, page: u8, chemin: PathBuf) {
    let demande = DEMANDE.fetch_add(1, Ordering::Relaxed);
    {
        let mut b = brouillon();
        b.message.clear();
        b.reserver(page, demande);
    }
    let travail = move || {
        let resultat = examiner(page, chemin);
        brouillon().poser(page, demande, resultat);
    };
    en_fil(f, 0, travail, || {});
}

unsafe fn copier(f: HWND) {
    let texte = decor::texte(&brouillon().ambiance);
    let fait = crate::diagnostic::copier(f, &texte.replace('\n', "\r\n"));
    let mut b = brouillon();
    b.copie = Some(fait);
    b.message.clear();
}

/// « Créer et appliquer » : la copie des images se fait dans un fil.
fn creer(f: HWND) {
    let (nom, auteur, images, couleurs) = {
        let mut b = brouillon();
        if b.attente() {
            return;
        }
        b.creation = true;
        b.message.clear();
        (b.nom.clone(), b.auteur.clone(), b.images(), b.couleurs())
    };
    let cadrans = cadrans(&images);
    let images: Vec<(u8, PathBuf)> = images.into_iter().map(|(p, i)| (p, i.chemin)).collect();
    themes::rescanner();
    let existants: Vec<(String, String)> = themes::liste().into_iter().map(|(_, t)| (t.id.clone(), t.identite.clone())).collect();
    let travail = move || {
        let resultat = themes::dossier_perso()
            .ok_or_else(|| tr("No data folder.", "Aucun dossier de données.").to_string())
            .and_then(|racine| creer_theme::creer(&Demande { nom: &nom, auteur: &auteur, images: &images, couleurs, cadrans }, &racine, &existants));
        brouillon().cree = Some(resultat);
    };
    // Sans fenêtre, le thème attend dans les vignettes, sans être appliqué.
    en_fil(f, CREE, travail, || *brouillon() = Brouillon::VIDE);
}

/// La création est finie : appliquer, avec l'annulation habituelle. Sur le fil de la fenêtre.
pub(super) fn recevoir() {
    let Some(resultat) = brouillon().cree.take() else { return };
    match resultat {
        Ok(id) => {
            themes::rescanner();
            if let Some(rang) = themes::rang(&id) {
                super::changer(Champ::Theme(rang), |c| c.theme = rang);
            }
            *brouillon() = Brouillon::VIDE;
            VISIBLE.store(false, Ordering::Relaxed);
        }
        Err(e) => {
            let mut b = brouillon();
            b.creation = false;
            b.message = format!("{} {e}", tr("The theme was not created.", "Le thème n'a pas été créé."));
        }
    }
}

/// Vrai si la fenêtre est à reconstruire.
pub(super) unsafe fn action(f: HWND, id: u8) -> bool {
    // Pendant la création, le brouillon ne change plus.
    if brouillon().creation && !matches!(id, OUVRIR | RETOUR) {
        return false;
    }
    match id {
        OUVRIR | RETOUR => {
            VISIBLE.store(id == OUVRIR, Ordering::Relaxed);
            lire(|e| e.defile = 0);
        }
        EXPORTER => {
            crate::partage::exporter_theme(f, crate::config().theme);
            return false;
        }
        CREER => creer(f),
        RECOMMENCER => *brouillon() = Brouillon::VIDE,
        COPIER => copier(f),
        SUPPRIMER => supprimer(f),
        COULEUR.. => {
            let i = usize::from(id - COULEUR);
            let avant = brouillon().couleurs()[i];
            let Some(c) = choisir_couleur(f, avant) else { return false };
            brouillon().choisies[i] = Some(c);
        }
        RETIRER.. => brouillon().cases.retain(|c| c.page != id - RETIRER),
        IMAGE.. => {
            let Some(chemin) = crate::partage::choisir_image(f) else { return false };
            ajouter(f, id - IMAGE, chemin);
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::MUSIQUE;

    #[test]
    fn avertissement_selon_l_image_de_chaque_page() {
        let image = |cadrans, claire: &[u8]| Image { chemin: PathBuf::new(), couleurs: themes::COULEURS, cadrans, claire: claire.to_vec() };
        assert!(trop_claires(&[]).is_empty());
        // La première image sert aussi à Performances ; Musique a la sienne.
        let images = [(CIEL, image(false, &[CIEL, MUSIQUE, PERFS])), (MUSIQUE, image(false, &[]))];
        assert_eq!(trop_claires(&images), [PERFS, CIEL]);
        // Des cadrans clairs dessinés dans l'image sont voulus.
        let images = [(CIEL, image(false, &[])), (PERFS, image(true, &[PERFS]))];
        assert!(cadrans(&images) && trop_claires(&images).is_empty());
    }
}
