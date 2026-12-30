# Contributing

Themes are the best contribution: they need images, not code.

## Make a theme
A theme is a folder with a `theme.toml` file and images. No code. The full guide, in French, is `docs/Créer un thème.md`; a template is in `docs/modele-theme/`.

1. Copy the template folder and rename it.
2. Add 16:9 backgrounds (2560×1440 or larger): `ciel.jpeg`, `musique.jpeg`, `perfs.jpeg`, and `cerveau.jpeg` / `atelier.jpeg` for the Obsidian pages.
3. Fill in `theme.toml` (`format`, `id` and `nom` are required) and set the zones where the panels go. The performance page has dials at fixed places: start from an existing theme.
4. Put the folder in `%APPDATA%\Wonderpane\themes\`, or zip it and use "Import a theme (.zip)".
5. Check every page with `--apercu` at 1920×1080 and 3440×1440.

## Rules for images
- Only images you have the right to publish under **CC0**. Say which AI made them, if any.
- No real people, brands, or characters belonging to someone else.
- No text baked into the image. Remove Exif and XMP metadata.

## Code and bugs
Open an issue first for anything bigger than a small fix. Include your Windows version, screen layout and theme. Never paste logs containing personal information.
