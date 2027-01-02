# Créer un thème

Un thème est un dossier : un fichier `theme.toml` et des images. Il ne contient aucun code.

## En cinq minutes
1. Copier `docs\modele-theme` et renommer la copie (le nom du dossier identifie le thème ; pas celui d'un thème livré).
2. Y mettre les images (16:9, 2560 × 1440 ou plus) : `ciel.jpeg`, `musique.jpeg`, `perfs.jpeg`, et avec l'option Obsidian `cerveau.jpeg`, `atelier.jpeg`.
3. Compléter `theme.toml` : `id`, nom, phrase, auteur, licence.
4. Déposer le dossier dans `%APPDATA%\Wonderpane\themes\`.
5. Ouvrir les réglages, rubrique « Apparence » : cliquer sur la vignette du thème. S'il est refusé, la raison est écrite sous les vignettes.

Vérifier une page sans toucher au bureau :
`Wonderpane.exe --profil <dossier d'essai> --apercu ciel <nom du dossier> 2560 1440 essai.png`
(le thème est alors cherché dans `<dossier d'essai>\themes\`).

## Partager un thème
Compresser le dossier en `.zip`. La personne qui le reçoit clique sur « Importer un thème (.zip) ». Pour un thème déjà dans la liste : « Exporter ce thème (.zip) », sous les vignettes, retire au passage les métadonnées des images (lieu, appareil, dates). « Supprimer ce thème… » met son dossier à la corbeille (jamais un thème fourni).

Sont refusés : tout autre fichier que des images (`.jpeg`, `.jpg`, `.png`, `.webp`) et `theme.toml` ; les chemins qui sortent du dossier, les dossiers imbriqués, les liens, les zips chiffrés ; les noms avec des caractères spéciaux ; plus de 40 fichiers, 60 Mo en tout, 15 Mo, 8192 pixels de côté ou 40 millions de pixels par image ; les zips au format zip64. Un import ne remplace jamais un thème existant.

Pour partager, choisir des images que l'on a le droit de diffuser et l'écrire dans `licence`.

## theme.toml
`format`, `id` et `nom` sont obligatoires. Un champ inconnu fait refuser le thème.

| Champ | Rôle |
|---|---|
| `format` | version du format : `1`. Un format plus récent que le programme est refusé, avec un message |
| `id` | `auteur.nom` : minuscules sans accent, chiffres, tirets. Identifie le thème partout : ne plus le changer |
| `version` | version du thème, `1.0.0` par défaut |
| `version_min` | version du programme nécessaire au minimum. Un programme plus ancien refuse le thème et demande une mise à jour |
| `nom`, `nom_fr` | nom en anglais, et en français |
| `phrase`, `phrase_fr` | une phrase sous le nom, 60 caractères au plus |
| `auteur`, `licence` | affichés à l'import |
| `style` | style du graphe (option Obsidian), 0 à 5. Absent : points et liens simples, aux couleurs du thème |
| `cadrans_dessines` | `true` : l'image de Performances n'a pas de cadrans, le programme les dessine par-dessus. Absent : ceux de l'image servent. Demande `version_min = "0.9.0"` |
| `chat` | costume du compagnon repris d'un thème livré : `astrolabe`, `bokeh`, `cortex`, `encre`, `steampunk`, `topographie` |
| `[couleurs]` | `titre`, `texte`, `texte_doux`, `bordure`, `carte` en `#rrggbb` |
| `[images]` | nom du fichier de chaque page ; sinon `<page>.jpeg`, `.jpg`, `.png` ou `.webp` |
| `[zones.ciel]`, `[zones.musique]` | la voûte ou le disque (`centre`, `rayon`) et le `panneau` de droite |
| `[zones.atelier]` | l'`etabli` et le `panneau` |

Les zones sont en fractions de l'image : `[x, y]` pour un centre, `[gauche, haut, droite, bas]` pour un cadre ; le `rayon` est compté sur la largeur. Sans zones, les panneaux gardent leur place par défaut et le programme dessine lui-même le disque.

La page Performances a des cadrans à place fixe : partir de l'image d'un thème livré et la faire rhabiller (voir ci-dessous), ou écrire `cadrans_dessines = true` au-dessus de `[couleurs]` et laisser le programme les dessiner. Dessinés par lui, ils prennent les couleurs du thème (fond `carte`, chiffres `texte`, cerclage `bordure`), sauf si `titre`, `texte` ou `texte_doux` se lisent mal sur `carte` : ils restent alors crème.

## Textes pour une IA d'images
Ils font dessiner les cadres et le tourne-disque dans l'image ; il faut ensuite noter leurs places dans `[zones]`.

Places par défaut, sans `[zones]`, en % de la largeur et de la hauteur :

| Page | Rond ou cadre de gauche | Panneau de droite |
|---|---|---|
| Ciel | centre 39 / 50, diamètre 47 % de la largeur | 69 à 95 / 5 à 86 |
| Musique | centre 35 / 52, diamètre 39 % de la largeur | 64 à 94 / 29 à 75 |
| Atelier | 4 à 67 / 5 à 93 | 69 à 96 / 5 à 93 |
| Horloge (image à elle, ou Ciel sans zones) | 21 à 79 / 10 à 90 | |
| Cerveau | centre 50 / 50, diamètre 51 % de la largeur | |
| Performances | trois cadrans, centres 34, 50 et 65 / 26, diamètre 13 % de la largeur ; courbes 29 à 71 / 44 à 61 | 30 à 70 / 69 à 84 (en bas) |

Luminosité des thèmes livrés : 20 % en moyenne, 12 % sous les textes.

Remplacer `{AMBIANCE}` par la sienne, par exemple : *an underwater lagoon at night, coral, soft turquoise light*.

**ciel.jpeg**
> Create an image: a 16:9 wallpaper in the theme {AMBIANCE}. Empty layout for live data: one very large perfectly circular empty sky window left of center, framed by a thin ring; on the right three empty dark panels stacked. No text, no letters, no numbers, fine detail.

**musique.jpeg**
> Create an image: a 16:9 wallpaper in the theme {AMBIANCE}. Empty layout for live data: a large record player seen exactly from above left of center with a perfectly round empty platter; on the right one wide dark empty panel. No text, no letters, no numbers, fine detail.

**perfs.jpeg** (joindre `images\themes\steampunk\perfs.jpeg`)
> Create an image: restyle this wallpaper into the theme {AMBIANCE}. STRICT LAYOUT RULE: keep the three round dials blank with their tick marks, the chart window blank and light, the dark panel empty, all at the same place. No text, no letters, no numbers. 16:9, fine detailed illustration.

**cerveau.jpeg** (joindre `images\themes\steampunk\cerveau.jpeg`)
> Create an image: restyle this wallpaper into the theme {AMBIANCE}. STRICT LAYOUT RULE: a calm, dark center (a graph of dots and lines is drawn on top), detail only toward the edges. No text, no letters, no numbers. 16:9, fine detailed illustration.

**atelier.jpeg**
> Create an image: a 16:9 wallpaper in the theme {AMBIANCE}. Empty layout for live data: a workbench seen from the front with eight empty alcoves (2 rows of 4) with blank name plates; on the right two empty dark panels stacked. No text, no letters, no numbers, fine detail.

Ensuite, relever sur chaque image la place du disque et des panneaux (position en pixels divisée par la largeur ou la hauteur), la noter dans `[zones]`, et contrôler avec `--apercu`.
