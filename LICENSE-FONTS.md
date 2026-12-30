# Fonts, data and third-party code

## Fonts
**No font file is distributed with Wonderpane.**

- **Segoe UI** and **Cambria** are used from your Windows installation, under its own license.
- **Source Sans 3** (SIL Open Font License 1.1) is optional: if you put `source-sans-3.woff2` in a `polices` folder next to the program, it replaces Segoe UI. If you redistribute that file, ship its OFL license with it.

## Data
- Weather and city search: [Open-Meteo](https://open-meteo.com/), data under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Its free service is for non-commercial use.
- City names found by the Open-Meteo search come from [GeoNames](https://www.geonames.org/) (CC BY 4.0).
- Space station orbit: [CelesTrak](https://celestrak.org/).
- Stars: a small extract of the Bright Star Catalogue (NASA HEASARC).

## Rust crates
`windows`, `windows-numerics`, `serde`, `serde_json`, `toml`, `zip` and their dependencies, listed in `Cargo.lock`, under MIT and/or Apache-2.0 terms (see each crate).
