# Attribution

Every asset bundled in this repository (images, icons, fonts, data files) is listed here with its
author, source and licence. `cargo xtask assets` fails if a file under `assets/`, `docs/brand/` or
`docs/images/` is missing from this list.

FigCraft's user-interface icons are drawn in code (`crates/ui-egui/src/icons.rs`): original work,
MIT OR Apache-2.0. The separately packaged Camaleón edition loads optional appearance resources.

## Assets in this repository

| Path | Author | Source | Licence | Notes |
|---|---|---|---|---|
| `assets/app-icon/` (all files: `figcraft.svg`, `figcraft-small.svg`, `figcraft-*.png`, `figcraft.ico`, `hicolor/`) | The project owner (engraving-style drawing, vectorised) | Original work, see [`assets/app-icon/README.md`](assets/app-icon/README.md); derived files rendered by `cargo xtask icon` | MIT OR Apache-2.0, [`assets/app-icon/LICENSE.txt`](assets/app-icon/LICENSE.txt) | FigCraft app icon (chameleon) |
| `docs/brand/artcraft-logo.svg`, `docs/brand/artcraft-logo.png`, `docs/brand/artcraft-logo-white.svg`, `docs/brand/artcraft-logo-white.png`, `docs/brand/artcraft-mark.svg`, `docs/brand/artcraft-mark.png`, `docs/brand/artcraft-mark-black.svg`, `docs/brand/artcraft-mark-black.png` | ArtCraft Team | ArtCraft brand kit | ArtCraft brand terms (`docs/brand/LICENSE-brand.txt`), not open source | Trademarks; unmodified use within FigCraft only |
| `docs/images/` (all screenshots and exports: `shot-*.png`, `art-*.png`) | FigCraft contributors | Screenshots of FigCraft showing synthetic demo documents made in FigCraft, and PNG exports of those documents by FigCraft's renderer | MIT OR Apache-2.0 | No third-party artwork |
| `examples/*.figcraft` | FigCraft contributors | Synthetic demo documents built through FigCraft's command API; invented copy, shapes and vectors drawn from scratch, no images or embedded fonts | MIT OR Apache-2.0 | Text uses Inter (OFL, from craft-fonts or the system); no third-party artwork |
| `camaleon/artwork/Chameleon.png`, `camaleon/macos/Resources/Camaleon-v2.icns`, `camaleon/macos/Resources/Appearance/Chameleon.png` | Camaleón edition | Original generated artwork for the local Camaleón edition, with smaller macOS and in-app variants | Local Camaleón artwork | Separate from the upstream FigCraft brand |
| `camaleon/macos/Resources/CamaleonDocument.{png,icns}` | Camaleón edition | Original paper artwork drawn by `camaleon/make-document-icon.swift`, using this edition’s own `Appearance/Chameleon.png` mark | Local Camaleón artwork | Document icon for `.figcraft`; no third-party artwork |
| `camaleon/macos/Resources/Appearance/InterTight-{Regular,Semibold}.ttf` | The Inter Project Authors | [Inter Tight on Google Fonts](https://fonts.google.com/specimen/Inter+Tight), web distribution v9 | OFL-1.1, `InterTight-OFL.txt` alongside the fonts | Camaleón interface |
| `camaleon/macos/Resources/Appearance/Phosphor-Light.ttf` | Phosphor Icons | [@phosphor-icons/web 2.1.1](https://www.npmjs.com/package/@phosphor-icons/web/v/2.1.1) | MIT, `Phosphor-MIT.txt` alongside the font | Camaleón interface |

## Fonts (build input, not in this repository)

Release builds embed fonts from the optional craft-fonts build input
([storytold/craft-fonts](https://github.com/storytold/craft-fonts), `CRAFT_FONTS_DIR`). Its own
`ATTRIBUTION.md` and licence files are authoritative; the packages ship each font's licence.

| Family | Licence | Upstream |
|---|---|---|
| Inter | SIL Open Font License 1.1 | https://github.com/rsms/inter |
| Archivo | SIL Open Font License 1.1 | [Google Fonts / Archivo](https://github.com/google/fonts/tree/6c70c829f09ea345d3590406693220ea35c6553f/ofl/archivo) |
| Roboto, Montserrat, Lato, Open Sans, Poppins, Nunito Sans, Merriweather, Playfair Display, Carlito, Caladea | SIL Open Font License 1.1 | Google Fonts / upstream repositories (see craft-fonts) |
| Liberation Sans, Serif, Mono | SIL Open Font License 1.1 | https://github.com/liberationfonts |
| BIZ UDPGothic, BIZ UDMincho, Shippori Mincho, Noto Sans Arabic, Noto Sans Georgian | SIL Open Font License 1.1 | Google Fonts (see craft-fonts) |

The central catalog also contains Adobe-authored Source Sans 3 and Source Serif 4.
FigCraft filters both families from every build in accordance with its asset policy.

egui's default fonts (compiled into the `egui`/`epaint` crates) keep their own licences (OFL / Apache-2.0 / Ubuntu Font Licence); see those crates.

## egui dependency font icons

| Asset | Author | Source | Licence | Use |
|---|---|---|---|---|
| `epaint_default_fonts::EGUI_ICONS`, `epaint_default_fonts::EMOJI_ICON` (dependency font inputs) | John Slegers | [egui 6d518fc7](https://github.com/storytold/egui/tree/6d518fc799681571963842f95b55a6b68431b15a/crates/epaint_default_fonts/fonts), [emoji-icon-font](https://github.com/jslegers/emoji-icon-font) | MIT (Copyright (c) 2014 John Slegers; full upstream text in `NOTICE`) | egui-icons.ttf is the five-glyph subset, included by default_fonts independently of monochrome_emoji_fonts; emoji-icon-font.ttf is the full monochrome fallback. Dependency assets unmodified here; no font file copied into this repository. |

## Arabic interface catalog

| Path | Contributor | Source | Licence | Review |
|---|---|---|---|---|
| `crates/ui-egui/locales/ar.toml` | @hussain-hz with OpenAI Codex (AI-assisted) | Original Arabic wording from FigCraft's English catalog and engine command labels; no proprietary localisation consulted | MIT OR Apache-2.0 | Draft; native-speaker review and maintainer approval pending |

## Camaleón package resources (outside the source repository)

- Inter Tight Regular and Semibold, The Inter Project Authors, [Google Fonts, version 9](https://fonts.google.com/specimen/Inter+Tight), OFL-1.1.
- Phosphor Light and its glyph assignments, Phosphor Icons, [web package 2.1.1](https://github.com/phosphor-icons/web/tree/v2.1.1), MIT.
- The Camaleón app mark was generated for this edition with OpenAI ImageGen.


## Cami brand artwork

- `cami/artwork/App.svg` and `cami/artwork/Inside.svg`: original SVGs supplied by the project owner for Cami on 2026-12-10. Included with the owner's authorization; brand rights remain with the owner.
- `cami/artwork/Inside-mask.svg`: the supplied inside mark with white fills for runtime tinting; geometry unchanged.
- `cami/macos/Resources/Appearance/App.png`, `Dock.png`, `Inside.png`, `Cami.icns`, and `CamiDocument.*`: generated from those SVGs by `cami/make-icons.sh` and `cami/make-document-icon.sh`. The inside mark is tinted #00FF8F in dark mode and #000000 in light mode.

### Optional Material Symbols catalogue

The in-app downloader fetches `@material-symbols/svg-400` 0.51.0 from its [npm release](https://www.npmjs.com/package/@material-symbols/svg-400/v/0.51.0), packaged by Marella from Google's [Material Symbols](https://github.com/google/material-design-icons). The SVG artwork is by Google, Apache-2.0. No artwork is embedded in this repository; the pinned archive (SHA-256 `1309760a7a0593dc74b054aefa33e016839a6f6b07849741d269734631db93d7`) is downloaded only after the user's permission, and its LICENSE is retained beside the installed files. Shape/fill variants are stored separately; underscores in names become hyphens.

`crates/engine/src/cmd/project_runtime.tsx` is original Cami project-template code under this repository's MIT/Apache-2.0 licences. The generated smoke-test designs are constructed from original shapes and text in `cmd/project.rs`; no third-party design assets are used.

### Generated React websites

New website templates reference [Tailwind CSS and its Vite plugin](https://github.com/tailwindlabs/tailwindcss) 4.3.5, MIT, copyright (c) Tailwind Labs, Inc. npm installs these packages with their licence files in the generated website when requested. Cami does not bundle the packages.

### Cami loading animation

`cami/artwork/Loading.png` is an original sprite sheet derived from the Cami owner’s Inside.svg and original branch and tool drawings made for this project. Same branding terms as Inside.svg.
