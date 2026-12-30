# Wonderpane

<img src="docs/img/icon.png" width="96" alt="Wonderpane icon: an arched window with a rising sun">

![Wonderpane: the Clock page in the Steampunk theme, with example data](docs/img/hero.png)

**Your Windows desktop becomes a living scene that shows the time, the sky, your music and your PC, with a little companion.**

**[Download for Windows](https://github.com/wonderpane/wonderpane/releases/latest)** · free and open source, no ads, no telemetry, no account

[Français plus bas](#wonderpane-en-français)

## Three ways to use it

1. **A clock you can read from across the room.** Time, date, today's weather, sunrise and sunset, and your next three appointments if you add a calendar link.
2. **The sky above your city.** Stars, planets, the Moon, the Sun's path, the next space station pass.
3. **Your PC and your music at a glance.** Processor, memory, graphics card, disks, network, and whatever Windows is playing, on a spinning record.

Each screen shows its own page, or alternates between several.

## Also
- Three themes: Steampunk, Bokeh & dew, Celestial astrolabe. Import others as a `.zip` of images, and export a picture of your desktop with example data.
- A companion lives on your desktop. You can turn it off. It can also be built from a photo of your pet, by copying prompts into the image AI of your choice.
- Other programs can make it speak: `Wonderpane.exe --message "Build finished"`.
- **Open my AI**: double-click the companion to open the website, application or terminal agent you chose.
- Optional connected AI (your own key, or a model running on your PC) for short questions. Off by default.
- If you use **Obsidian**, turn the option on to get two more pages: your notes as a graph, and your ongoing projects.
- English and French. °C or °F. Screens are recognised by name, and the layout keeps clear of the taskbar.

## Install
Unzip, put the `Wonderpane` folder somewhere it can stay (Documents, for example), keep it whole and run the program in it. No installer. Windows 10 or 11, 64-bit. A first window asks for your city, a theme and a page per screen. The program is not code-signed, so Windows SmartScreen may warn you the first time. It then starts with Windows: to stop that, open Settings, **System**, and untick **Start with Windows**.

## Updates and feedback
Once a day at most, Wonderpane asks GitHub whether a newer version exists. When there is one, the settings open on **System** with its version, its changes and its size: **Update**, **Later** or **Skip this version**. Nothing is downloaded or installed until you click **Update**; the download is checked (signature) before anything is replaced, and the previous version is put back if the new one does not start. Your own files in the folder are left alone. Replaced files are kept in `wonderpane-maj\ancien`, next to the program, and go to the Recycle Bin at the following update. No administrator rights are needed, but the program's folder must be writable.

In the same place: **Check now**, **Receive test versions** (off by default), and the daily check, which you can untick.

**Give feedback** opens a new GitHub issue in your browser with a short template (a GitHub account is needed to send it). Nothing about your PC is attached: paste the diagnostic yourself if you wish.

To remove it: Settings, **Remove everything…**, then delete the folder.

## What it costs your PC
Measured on 30 December 2026 on one PC (AMD Ryzen 7 3800X, NVIDIA RTX 2080), three screens all uncovered, showing Music, Clock and Performance. Median of three 2-minute runs; indicative only.

| | Wonderpane |
|---|---|
| Processor, share of **one** core | 2.4 % |
| Private memory | 192 MB |
| Graphics card (3D engine) | 0.2 % |
| Download | about 20 MB |

Screens covered by a window are not drawn, and a game in exclusive full screen stops its screen and slows or stops the others. On battery, in energy saver, over Remote Desktop or with Windows animations off, the picture is updated only every two seconds. A light mode is turned on at first launch on modest PCs.

## Privacy
Pages are computed on your PC. The program opens no network port and sends no statistics. Its own network requests are:

| Service | What is sent | When |
|---|---|---|
| Open-Meteo | the city you type, then its coordinates | only once you search for or choose a city |
| CelesTrak | a request for the space station orbit | at most once a day, Sky page |
| Your calendar link | a download of that link | only if you add one, every 15 minutes |
| Your AI provider | your question, the model name, a fixed instruction and the boxes you ticked (time, weather, PC state) | off by default, only when you ask |
| GitHub | a request for the list of published versions; if you click Update, the download of that version. As with any web request, GitHub sees your IP address | at most once a day (can be turned off), or when you click Check now |

"Open my AI" opens a site or program of your choice: what happens there is up to them.

Settings stay in your user folder (`%APPDATA%\Wonderpane`). The calendar link is stored there **in clear text**. AI keys go to the Windows Credential Manager. The Obsidian option reads your vault and never writes to it. "Copy the diagnostic" only fills your clipboard, without names, folders, city or keys.

## Limits
- Windows only. A live wallpaper uses more power than a still one.
- Tested on very few PCs: AMD and Intel graphics, laptops and Windows 10 still need reports.
- No automatic location: you type your city.
- The music page shows what Windows reports; it does not analyse sound.
- Processor temperature needs HWiNFO running.
- Screens that are not 16:9 get darkened borders. In portrait, side panel text is small.
- Some calendar recurrences or time zones may be read incorrectly.

## Build from source
Install Rust (MSVC toolchain), then `cargo build --release` and `cargo test --release`. The executable is `target\release\Wonderpane.exe`. It looks for the `images` folder next to itself or up to two levels above.

Code: [MIT](LICENSE). Images: [CC0, created with an AI](LICENSE-IMAGES.md). Fonts and data: [details](LICENSE-FONTS.md). Contributing: [themes first](CONTRIBUTING.md).

---

# Wonderpane, en français

**Votre bureau Windows devient un décor vivant, qui montre l'heure, le ciel, votre musique et votre PC, avec un petit compagnon.**

**[Télécharger pour Windows](https://github.com/wonderpane/wonderpane/releases/latest)** · gratuit et libre, sans publicité, sans télémétrie, sans compte

## Trois usages

1. **Une horloge lisible à trois mètres.** Heure, date, météo du jour, lever et coucher du soleil, et vos trois prochains rendez-vous si vous ajoutez un lien d'agenda.
2. **Le ciel au-dessus de votre ville.** Étoiles, planètes, Lune, course du Soleil, prochain passage de la station spatiale.
3. **Votre PC et votre musique d'un coup d'œil.** Processeur, mémoire, carte graphique, disques, réseau, et ce que joue Windows sur un disque qui tourne.

Chaque écran affiche sa page, ou en alterne plusieurs.

## Et aussi
- Trois thèmes : Steampunk, Bokeh & rosée, Astrolabe céleste. D'autres s'importent en `.zip` d'images ; une image de votre bureau (données d'exemple) peut être exportée.
- Un compagnon vit sur le bureau. Vous pouvez l'éteindre. Il peut aussi être fabriqué à partir d'une photo de votre animal, en copiant des textes dans l'IA d'images de votre choix.
- D'autres programmes peuvent le faire parler : `Wonderpane.exe --message "Compilation terminée"`.
- **Ouvrir mon IA** : un double-clic sur le compagnon ouvre le site, l'application ou l'agent en terminal choisi.
- IA connectée en option (votre clé, ou un modèle sur votre PC) pour de courtes questions. Éteinte par défaut.
- Avec **Obsidian** (option), deux pages de plus : vos notes en graphe et vos projets en cours.
- Français et anglais. °C ou °F. Les écrans sont reconnus par leur nom et la mise en page évite la barre des tâches.

## Installer
Décompressez, rangez le dossier `Wonderpane` à un endroit où il restera (Documents, par exemple), gardez-le entier et lancez le programme qu'il contient. Pas d'installateur. Windows 10 ou 11, 64 bits. Une première fenêtre demande votre ville, un thème et une page par écran. Le programme n'est pas signé : Windows SmartScreen peut avertir au premier lancement. Il démarre ensuite avec Windows : pour l'en empêcher, ouvrez les réglages, **Système**, et décochez **Démarrer avec Windows**.

## Mises à jour et avis
Une fois par jour au plus, Wonderpane demande à GitHub s'il existe une version plus récente. S'il y en a une, les réglages s'ouvrent sur **Système** avec son numéro, ses changements et sa taille : **Mettre à jour**, **Plus tard** ou **Ignorer cette version**. Rien n'est téléchargé ni installé sans un clic sur **Mettre à jour** ; le téléchargement est contrôlé (signature) avant tout remplacement, et l'ancienne version est remise en place si la nouvelle ne démarre pas. Vos propres fichiers dans ce dossier ne sont pas touchés. Les fichiers remplacés sont gardés dans `wonderpane-maj\ancien`, à côté du programme, et vont à la corbeille à la mise à jour suivante. Aucun droit d'administrateur n'est demandé, mais le dossier du programme doit être modifiable.

Au même endroit : **Vérifier maintenant**, **Recevoir les versions d'essai** (éteint par défaut), et la vérification quotidienne, que vous pouvez décocher.

**Donner mon avis** ouvre une nouvelle remarque GitHub dans votre navigateur, avec un modèle court (l'envoi demande un compte GitHub). Rien de votre PC n'est joint : collez vous-même le diagnostic si vous le souhaitez.

Pour l'enlever : réglages, **Tout retirer…**, puis supprimez le dossier.

## Consommation
Mesuré le 30 décembre 2026 sur un seul PC (AMD Ryzen 7 3800X, NVIDIA RTX 2080), trois écrans dégagés, avec Musique, Horloge et Performances. Médiane de trois essais de 2 minutes ; chiffres indicatifs.

| | Wonderpane |
|---|---|
| Processeur, part d'**un** cœur | 2,4 % |
| Mémoire privée | 192 Mo |
| Carte graphique (moteur 3D) | 0,2 % |
| Téléchargement | environ 20 Mo |

Les écrans couverts par une fenêtre ne sont pas dessinés ; un jeu en plein écran exclusif arrête son écran et ralentit ou arrête les autres. Sur batterie, en économie d'énergie, en bureau à distance ou avec les animations de Windows éteintes, l'image n'est mise à jour que toutes les deux secondes. Un mode léger s'allume au premier lancement sur un PC modeste.

## Vie privée
Les pages sont calculées sur votre PC. Le programme n'ouvre aucun port et n'envoie aucune statistique. Ses requêtes réseau :

| Service | Ce qui part | Quand |
|---|---|---|
| Open-Meteo | la ville tapée, puis ses coordonnées | seulement une fois une ville cherchée ou choisie |
| CelesTrak | une demande de l'orbite de la station | une fois par jour au plus, page Ciel |
| Votre lien d'agenda | le téléchargement de ce lien | seulement si vous en ajoutez un, toutes les 15 min |
| Votre fournisseur d'IA | la question, le nom du modèle, une consigne fixe et les cases cochées (heure, météo, état du PC) | éteint par défaut, seulement à votre demande |
| GitHub | une demande de la liste des versions publiées ; si vous cliquez sur Mettre à jour, le téléchargement de cette version. Comme pour toute requête web, GitHub voit votre adresse IP | une fois par jour au plus (peut être coupé), ou au clic sur Vérifier maintenant |

« Ouvrir mon IA » ouvre un site ou un programme de votre choix : ce qui s'y passe dépend de lui.

Les réglages restent dans votre dossier (`%APPDATA%\Wonderpane`). Le lien d'agenda y est écrit **en clair**. Les clés d'IA vont au Gestionnaire d'identification de Windows. L'option Obsidian lit votre coffre sans jamais y écrire. « Copier le diagnostic » remplit seulement votre presse-papiers, sans nom, dossier, ville ni clé.

## Limites
- Windows seulement. Un fond animé consomme plus qu'un fond fixe.
- Essayé sur très peu de PC : cartes AMD et Intel, portables et Windows 10 attendent des retours.
- Pas de localisation automatique : vous tapez votre ville.
- La page Musique affiche ce que Windows annonce ; elle n'analyse pas le son.
- La température du processeur demande HWiNFO ouvert.
- Hors 16:9, les bords sont assombris. En vertical, les textes des panneaux sont petits.
- Certaines répétitions ou certains fuseaux d'agenda peuvent être mal lus.

## Compiler
Installez Rust (chaîne MSVC), puis `cargo build --release` et `cargo test --release`. L'exécutable est `target\release\Wonderpane.exe`. Le dossier `images` est cherché à côté de lui ou jusqu'à deux niveaux au-dessus.
