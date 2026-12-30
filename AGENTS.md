# Notes for coding agents

Wonderpane is a native Windows live wallpaper: Rust, Direct2D, DirectWrite, WIC. No web engine.

## Commands
- Build: `cargo build --release`. Tests: `cargo test --release`. Some tests are ignored because they need the network or external files.
- Try it with a separate data folder, never your real settings: `--profil <folder>`.
- Check a page off screen: `--apercu <page> <theme> <width> <height> <file.png>`.

## Layout
`src/main.rs` (desktop window, idle handling, tray icon), one file per page (`horloge`, `cerveau`, `ciel`, `musique`, `atelier`, `perfs`), `commun.rs` (images, fonts, drawing), `fenetre.rs` (settings window), `config.rs`, `accueil.rs` (first run), `langue.rs` (`tr("English", "Français")` for every visible text), `themes.rs` (`theme.toml`), `message.rs`, `ia.rs`, `agent.rs` ("Open my AI"), `chat/` (companion). `images/themes/<theme>/<page>.jpeg` are the backgrounds.

The Cargo feature `perso` belongs to the maintainers' private build. Its files are not in this repository: leave it off.

## Rules
- Code and comments are written in French; follow the existing style.
- Small, focused changes. A new dependency only if it avoids fragile code.
- Light on resources: nothing should be drawn on a covered screen or in front of a game.
- No telemetry, no network call the user has not turned on or that is not listed in the README.
- No secrets, personal paths or names in code, tests or examples.
- Say what you really checked: compiled, tested with fake data, seen in an exported image, or seen on screen.
