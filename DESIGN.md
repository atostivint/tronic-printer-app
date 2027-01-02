# Design system

The app is one window (the Atelier): a top bar, a contextual editor toolbar, a left library that folds, the center stage — the printer and its paper as they will print — with its print action dock under the scene, and on-demand popovers. Everything follows this file; when a number is missing here, copy the nearest one instead of inventing a value.

## Colour

Every colour comes from the active palette in `src/style.rs`: seven palettes, one token set. Never hardcode a hex in a view.

| Token | Use |
|---|---|
| `bg_top`, `bg_bottom` | the window's gradient, behind everything |
| `panel()` | cards, pills — one step above the background |
| `text`, `dim()` | primary and secondary text |
| `accent` (`coral()`), `accent2` (`amber()`) | selection, the one primary action, the favourite star, focus |
| `ok`, `warn`, `err` | state only, never decoration |
| paper cream | the preview and anything typed on it, in every palette |

The accent is used widely, not sparingly: the selected tile, the star, the active section's caret, the Print key, the word being edited. Two accents never compete inside one control: `accent` marks the current choice, `accent2` marks a favourited or pinned thing.

Contrast floors: body text 4.5:1 on `panel()` and on the window gradient; large text (18 pt and up) 3:1; every control's boundary 3:1. `text_dim` is for secondary information only, never for a control's label.

## Type

One scale, five steps, from `rune::tok::type_`:

| Step | Size | Used for |
|---|---|---|
| `LABEL` | 12 | captions, section heads, the pill, measurements |
| `BODY` | 13 | settings labels, body copy |
| `TITLE` | 15 | a panel's title, the theme's name |
| tabs | 16 | the four mode words |
| display | 22 | the page title only (brand) |

Uppercase is for section captions and the brand, never for a control that does something.

## Shape and depth

Three radii: 12 for cards and tiles, 10 for controls, 999 for pills. Nothing else.

One elevation per element, with one named exception: flat cards carry a hairline border only (`Color::WHITE.alpha(0.06..0.08)`), never a shadow. Floating on-demand popovers carry both a subtle `control_border()` hairline and an elevation shadow (`.shadow(16.0, 40.0, Color::BLACK.alpha(0.45))`), so they separate crisply over dark surfaces. Cards are flat: fill `panel()`, radius 12, padding 12. Nested cards are forbidden — a section is a card, its content is not.

## Spacing

An 8 pt rhythm: 8 inside a control group, 16 between groups, 24 at the window's edges. Section gaps use 16, never 14 or 18.

## Layout

- Top bar: the brand and the four mode tabs on the left; the always-visible printer pill and the App-settings gear on the right. One compact 56 pt row of 36 pt targets.
- Contextual Editor Toolbar: below the top bar, one horizontal strip — the library toggle on the left, the current mode's controls in the middle, and the Print options pill on the right. It wraps rather than clipping when the window is narrow.
- Left Library, collapsible: open, a 280 pt panel with a mode-specific header, a collapse button and a scrolling body for the mode (themes, pictures, codes or terminal); shut, the library is absent entirely and the stage takes the whole row. Reopen it with the library toggle at the left of the Contextual Editor Toolbar.
- Center stage (WYSIWYG): a compact canvas header (`canvas-header`) travels with the scene, centred with it above the paper and a short fixed gap under it, at least 380 pt wide so the narrow Label preview does not crush it, rendered in every mode: in Text mode, the theme name, the favourite star and — on a themed (non-Plain, non-empty) ticket — the tagline (`canvas-tagline`) as one quiet line under the name, plus the measurement badge and Reset; in Image, Codes and Terminal, the mode name, still with the measurement badge and Reset (the star is Text-only). Then the printer and its paper, drawn as they will print. Nothing overlaps the paper.
- Print Action Dock: centered under the scene — the copies stepper (pocket printers only), Feed, and the hero Print key. A theme's write bar, when it needs one, sits between the scene and the dock, never under the Print key and never over the case or the tag.
- On-demand popovers: Printers and App settings hang top-right below the top bar (320 pt and 300 pt); the toolbar's Fonts, Frames, Pictograms, Presets and Print options open as compact picker popovers. A scrim closes them; a press inside never does.
- The paper is the only large white surface; everything else stays on the palette.

## Controls

- A control never clips and never leaves its card. If a row of choices is wider than the card, it wraps to a second line; if a label and its control do not fit side by side, the control goes under the label.
- Hit area at least 36 × 36 pt, even when the glyph is smaller.
- Every icon comes from `rune_kit::glyphs` for the interface, and from the vendored set in `assets/icons/` for anything printed; a system symbol font is a fallback, not a source, because the user's machine may not have the same faces.
- States, all four: resting, hover (one step lighter fill), pressed (one step darker), disabled (dim, no pointer change). Focus is the accent at 2 pt, never removed.
- A control names its action ("Open folder", "Print"); a tooltip explains a thing, it never replaces its label.

## Motion

One authored moment per state change, 150–250 ms, ease-out. Motion explains where something came from (a section folding, the paper rising); nothing moves on its own except TK and the printer's effects.

## Stickers

A sticker is a 30 × 14 mm label read lying down, drawn on a 240 × 112 dot page: one SVG unit is one dot of the 112-dot head, one dot 0.125 mm. The sticker is 112 dots tall, so type earns every dot.

- The big line is 40–52 (5–6.5 mm), and it is the only thing a passer-by reads.
- At most one caption, at 20 (2.5 mm) or above; or no caption.
- Nothing within 8 dots of any edge.
- No stroke thinner than 3 dots: a 1-dot line vanishes on thermal paper.
- At most one decoration, and it belongs to the idea — the punched hole of a price tag, the corners of a bookplate; never decoration for its own sake.
- A long word shrinks to fit. A word cut by its clip box is worse than one set smaller.
- Judge the set side by side, not one by one: `THEME_SHEETS=dir cargo test label_sheets -- --ignored` writes a contact sheet of all seventeen at 2×, in reading orientation.

## Craft floor

- Contrast, spacing, radii and type come from this file, not from habit.
- No card inside a card. No gradient text. No decorative glow without a state behind it.
- Copy in the product's own voice: plain, warm, never filler.
- Before shipping a visual change: build, take the `--snap` captures of the touched scenes, and look at them at the window's real size.