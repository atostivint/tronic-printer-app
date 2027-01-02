//! The settings strip: text, image, font, frame and preset controls, and the print options.

use rune::tok::{motion, type_};
use rune::{Color, Drag, El, FileDialogOptions, Phase, ScrollSpec, SurfaceFit, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ScrollBar, TextInput, glyphs};
use crate::app::{App, Mode, Popover};
use crate::jobs::clamp_copies;
use crate::render::{self, Align, Dither, FontChoice, FrameId, Target, Theme};
use crate::style::{self, coral, dim, ink, panel, pink};

use super::{kit, caption, hit_area, choice_fit, strip_item, strip_switch, print_key, segmented_press_over};

// One "Aa" raster per face. The bytes are cached here so rebuilding the view does not rasterize
// fifteen samples each frame.
thread_local! {
    static FONT_SAMPLES: std::cell::RefCell<std::collections::HashMap<FontChoice, (u32, u32, std::sync::Arc<[u8]>)>> = std::cell::RefCell::new(std::collections::HashMap::new());
    /// The decoded handle built from each face's bytes, for a single `ImageCache` generation.
    ///
    /// `ImageCache::rgba` hashes the whole RGBA slice with blake3 before it even looks its
    /// entries up, and the Fonts picker asks for up to fifteen previews on every view rebuild
    /// (hover, animation), so the handle itself is cached here and reused without calling
    /// `rgba` again. The cache exposes no identity of its own (it is not `Arc`d), so the
    /// generation is keyed by its address, and when the observed address changes the map is
    /// cleared: that drops the previous cache's handles instead of letting strong `Image`s
    /// accumulate for the life of the thread across headless runtimes and tests, each of which
    /// builds and drops its own cache. Bounded at one handle per face for the live cache.
    ///
    /// Clearing on an address change is also what makes the key sound under allocator reuse:
    /// if a dead cache's address is recycled by a new one and the stale generation is mistaken
    /// for the new cache, the bytes above are a pure function of the face (pinned by
    /// `a_font_sample_is_deterministic_for_the_same_face`), so the leftover handle carries the
    /// identical picture — its decoded pixels live in the handle's own `Arc`, a dropped cache
    /// finishes its queued decodes, and in headless runs the handle was already waited on when
    /// it was created. It can only ever serve the same face's picture, never a wrong one.
    static FONT_PREVIEW_IMAGES: std::cell::RefCell<Option<(usize, std::collections::HashMap<FontChoice, rune::Image>)>> = std::cell::RefCell::new(None);
}

/// Test instrumentation: how many times a preview really went through `ImageCache::rgba`
/// (the full rehash this cache exists to skip). Zero-cost outside tests.
#[cfg(test)]
thread_local! {
    static FONT_PREVIEW_MISSES: std::cell::Cell<u32> = std::cell::Cell::new(0);
}

#[cfg(test)]
fn note_font_preview_miss() {
    FONT_PREVIEW_MISSES.with(|misses| misses.set(misses.get() + 1));
}

#[cfg(not(test))]
fn note_font_preview_miss() {}

/// Test-only: forget every cached handle and zero the miss counter, so a test measures its
/// own calls on this thread regardless of which tests ran here before it.
#[cfg(test)]
fn reset_font_preview_cache_for_test() {
    FONT_PREVIEW_IMAGES.with(|images| *images.borrow_mut() = None);
    FONT_PREVIEW_MISSES.with(|misses| misses.set(0));
}

#[cfg(test)]
fn font_preview_misses() -> u32 {
    FONT_PREVIEW_MISSES.with(|misses| misses.get())
}

/// Test-only: the live generation's cache address and how many handles it retains, so a test
/// can see a generation switch drop the previous cache's entries.
#[cfg(test)]
fn font_preview_cache_state() -> (Option<usize>, usize) {
    FONT_PREVIEW_IMAGES.with(|images| match &*images.borrow() {
        Some((generation, map)) => (Some(*generation), map.len()),
        None => (None, 0),
    })
}

pub(crate) fn font_preview(s: &App, choice: FontChoice) -> Option<rune::Image> {
    let cache = s.images.as_ref()?;
    let generation = cache as *const rune::ImageCache as usize;
    let hit = FONT_PREVIEW_IMAGES.with(|images| {
        let mut images = images.borrow_mut();
        match images.as_mut() {
            Some((seen, map)) if *seen == generation => map.get(&choice).cloned(),
            _ => {
                *images = Some((generation, std::collections::HashMap::new()));
                None
            }
        }
    });
    if let Some(image) = hit {
        // Already built through this cache (and waited on, in headless runs, when it was
        // created): hand back the same handle without hashing the bytes again.
        return Some(image);
    }
    let (w, h, bytes) = FONT_SAMPLES.with(|samples| {
        let mut samples = samples.borrow_mut();
        if let Some(seen) = samples.get(&choice) { return Some(seen.clone()); }
        let bitmap = choice.sample_bitmap().ok()?;
        let (w, h, rgba) = render::icon_rgba(&bitmap);
        let seen = (w, h, std::sync::Arc::from(rgba));
        samples.insert(choice, seen.clone());
        Some(seen)
    })?;
    note_font_preview_miss();
    let image = cache.rgba(w, h, bytes);
    if rune::is_headless() { let _ = image.wait(); }
    FONT_PREVIEW_IMAGES.with(|images| {
        let mut images = images.borrow_mut();
        match images.as_mut() {
            Some((seen, map)) if *seen == generation => {
                map.insert(choice, image.clone());
            }
            _ => *images = Some((generation, std::collections::HashMap::from([(choice, image.clone())]))),
        }
    });
    Some(image)
}

/// A horizontal slider from -1 to +1, shown as a percentage. Drag it, click on the track, or use
/// the arrow keys when it has focus. `w` is the whole track, knob included.
pub(crate) fn slider_track(key: &'static str, title: &str, value: f32, set: fn(&mut App, f32), w: f32) -> El {
    const H: f32 = 22.0;
    const KNOB: f32 = 16.0;
    const BAR: f32 = 4.0;
    let travel = w - KNOB;
    let u = ((value + 1.0) / 2.0).clamp(0.0, 1.0);
    let at = move |x: f32| (((x - KNOB / 2.0) / travel).clamp(0.0, 1.0) * 2.0 - 1.0).clamp(-1.0, 1.0);
    let snap = |v: f32| (v * 100.0).round() / 100.0;
    el()
        .key(key)
        .role("slider")
        .label(title.to_string())
        .focusable(true)
        .size(w, H)
        .motion(motion::SNAPPY)
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
            match d.phase {
                Phase::Down | Phase::Move => {
                    set(s, snap(at(d.x)));
                    tx.instant();
                }
                Phase::Up => {}
            }
        })
        .on_step(move |s: &mut App, dir: i32, _: &mut Tx| set(s, snap((value + dir as f32 * 0.05).clamp(-1.0, 1.0))))
        .child(el().key("track").size(w, BAR).absolute(0.0, (H - BAR) / 2.0).radius(BAR / 2.0).fill(Color::WHITE.alpha(0.12)))
        .child(el().key("fill").size(KNOB / 2.0 + u * travel, BAR).absolute(0.0, (H - BAR) / 2.0).radius(BAR / 2.0).gradient(coral(), pink()))
        .child(el().key("knob").size(KNOB, KNOB).absolute(u * travel, (H - KNOB) / 2.0).radius(KNOB / 2.0).fill(Color::WHITE).shadow(1.0, 4.0, Color::BLACK.alpha(0.5)))
}

/// A slider on one line of the strip: its name, the track, and the value it holds.
pub(crate) fn slider_inline(key: &'static str, title: &str, value: f32, set: fn(&mut App, f32)) -> El {
    const W: f32 = 80.0;
    strip_item(
        title,
        row()
            .gap(8.0)
            .center_y()
            .child(slider_track(key, title, value, set, W))
            .child(text(format!("{:+.0}%", value * 100.0)).font(type_::LABEL).color(dim()).w(32.0).truncate()),
        true,
    )
}

/// A compact slider for the editor toolbar: its name, a short track and the value it holds, all
/// on one content-sized line. Unlike [`slider_inline`] it never stacks its label above the track
/// or stretches to the row width, so several of them can share the toolbar's single row.
pub(crate) fn toolbar_slider(key: &'static str, title: &str, value: f32, set: fn(&mut App, f32)) -> El {
    const W: f32 = 64.0;
    row()
        .gap(6.0)
        .center_y()
        .child(text(title.to_string()).font(type_::LABEL).color(dim()))
        .child(slider_track(key, title, value, set, W))
        .child(text(format!("{:+.0}%", value * 100.0)).font(type_::LABEL).color(dim()).w(32.0).truncate())
}

/// The three looks most pictures want, so the dithering names stay out of the way.
pub(crate) const LOOKS: [(&str, Dither); 4] = [("Photo", Dither::FloydSteinberg), ("Meme", Dither::Atkinson), ("Line art", Dither::Threshold), ("Soft", Dither::Ordered)];

/// True when the Print space offers a copies count. One print is one label, so the count would
/// only lie on a label printer; the pocket printer still prints a series.
pub(crate) fn print_space_shows_copies(label: bool) -> bool {
    !label
}

// ---- Atelier Lot 2: the contextual editor toolbar and its popovers ----------

/// The density names of the compact Print options popover. The legacy Print card says "Medium";
/// the Atelier wording is "Normal" for the middle step (index 1).
const TOOLBAR_DENSITIES: [&str; 3] = ["Light", "Normal", "Dark"];

/// A compact pill used by every trigger and toggle of the editor toolbar. Height 32 with tight
/// 6 pt horizontal padding and a 4 pt inner gap keeps it inline even in the widest Text Plain
/// state at 1000 pt (#345 follow-up); the active popover wears a 2 pt accent border.
fn toolbar_pill(key: &str, label: String, active: bool) -> El {
    row()
        .key(key)
        .role("button")
        .label(label.clone())
        .help(label)
        .focusable(true)
        .h(32.0)
        .px(6.0)
        .gap(4.0)
        .center_y()
        .radius(10.0)
        .fill(if active { coral().alpha(0.16) } else { Color::TRANSPARENT })
        // Tactile wash on the pill itself (callers attach on_press): the press goes through
        // segmented_press_over so pressing over hover lands exactly on kit().c.pressed.
        .hover(kit().c.hover)
        .press(segmented_press_over(kit().c.hover, kit().c.pressed))
        .border(if active { 2.0 } else { 1.0 }, if active { coral() } else { style::control_border() })
}

/// A popover trigger gives Return the same effect as Space. Rune otherwise routes Return on an
/// ordinary button to the window default; consuming it here avoids focus_highlight, which would
/// also move focus on hover.
fn toolbar_popover_trigger(key: &str, label: String, active: bool, popover: Popover) -> El {
    toolbar_pill(key, label, active)
        .on_press(move |s: &mut App| s.toggle_popover(popover))
        .on_key(move |s: &mut App, e: &rune::KeyEvent, tx: &mut Tx| {
            if e.key != rune::Key::Enter || e.mods != rune::Mods::default() {
                return false;
            }
            if !tx.key_repeat() {
                s.toggle_popover(popover);
            }
            true
        })
}

/// A quiet vertical hairline between logical tool groups of the toolbar: 1 pt wide, 20 pt tall.
fn toolbar_divider(key: &str) -> El {
    el().key(key).w(1.0).h(20.0).fill(Color::WHITE.alpha(0.10)).a11y_hidden()
}

/// The left toggle: opens the library, or hides it when it is already open. The label follows
/// the mode so a closed drawer says what it would show.
fn library_toggle(s: &App) -> El {
    let say = if s.drawer_open {
        "Hide library"
    } else {
        match s.mode {
            Mode::Text => "Themes",
            Mode::Image => "Images",
            Mode::Codes => "Templates",
            Mode::Terminal => "CLI & MCP",
        }
    };
    // rune_kit has no left/right chevron glyph, so CHEVRON_DOWN turns 90 degrees: clockwise
    // (+PI/2) points left, the edge an open drawer folds to; counter-clockwise (-PI/2) points
    // right, into the closed drawer.
    toolbar_pill("toolbar-library-toggle", say.to_string(), false)
        .on_press(|s: &mut App| s.toggle_drawer())
        .child(
            icon(&glyphs::CHEVRON_DOWN, 12.0)
                .key("toolbar-library-toggle-chevron")
                .color(dim())
                .rotate(if s.drawer_open { std::f32::consts::FRAC_PI_2 } else { -std::f32::consts::FRAC_PI_2 })
                .a11y_hidden(),
        )
        .child(text(say.to_string()).font(type_::LABEL).color(ink()))
}

/// The Font trigger: a real fontdue "Aa" swatch beside the current face's plain name and a
/// caret. Pressing it opens the compact Fonts popover instead of rendering all fifteen inline.
fn font_trigger(s: &App) -> El {
    let choice = s.text_opts.font;
    let active = s.active_popover == Some(Popover::Fonts);
    let mut pill = toolbar_popover_trigger("toolbar-font-trigger", format!("Font: {}", choice.display_name()), active, Popover::Fonts);
    if let Some(image) = font_preview(s, choice) {
        pill = pill.child(
            el()
                .key("toolbar-font-trigger-swatch")
                .size(20.0, 20.0)
                .pixels_fit(image.pixels(), SurfaceFit::Fit),
        );
    } else {
        pill = pill.child(text("Aa".to_string()).key("toolbar-font-trigger-swatch").font(type_::LABEL).color(ink()));
    }
    // The visible name is capped at 48 pt (the full name stays in the pill's accessible label):
    // at the old 60 pt cap the longest faces are ~32 pt wider than Sans, which alone ate the
    // Text Plain row's slack at 1000 pt (#345 follow-up).
    pill
        .child(text(choice.display_name().to_string()).key("toolbar-font-trigger-name").font(type_::LABEL).color(ink()).max_w(48.0).truncate())
        .child(
            icon(&glyphs::CHEVRON_DOWN, 12.0)
                .key("toolbar-font-trigger-caret")
                .color(dim())
                .rotate(if active { std::f32::consts::PI } else { 0.0 })
                .a11y_hidden(),
        )
}

/// The Frame trigger: hidden on Plain (a plain sheet has nothing for a frame to draw around),
/// otherwise it names the chosen frame or says "Frame". It stays on a label ticket: the
/// post-render frame in `render::frame::apply` is composited by `render::theme::render` for
/// every theme with no `Target` check, so a chosen frame really does print on a Label tag —
/// hiding the trigger there would only strand a frame the user already picked.
fn frame_trigger(s: &App) -> Option<El> {
    if s.theme == Theme::Plain {
        return None;
    }
    let name = s.frame.map(FrameId::label).unwrap_or("Frame");
    let active = s.active_popover == Some(Popover::Frames);
    Some(
        toolbar_popover_trigger("toolbar-frame-trigger", format!("Frame: {name}"), active, Popover::Frames)
            .child(text(name.to_string()).key("toolbar-frame-trigger-name").font(type_::LABEL).color(ink()))
            .child(
                icon(&glyphs::CHEVRON_DOWN, 12.0)
                    .key("toolbar-frame-trigger-caret")
                    .color(dim())
                    .rotate(if active { std::f32::consts::PI } else { 0.0 })
                    .a11y_hidden(),
            ),
    )
}

/// Whether the Pictograms trigger is offered: never on a label ticket. A label printer takes a
/// 30 × 14 mm tag with no room for a pinned pictogram to read, whether the label side comes
/// from the connected (or chosen) printer or from the theme on the Text tab.
pub(crate) fn pictograms_shown(s: &App) -> bool {
    !(s.on_a_label_printer() || s.theme.target() == Target::Label)
}

/// The Pictograms trigger, with a small accent badge carrying the number of placed pictograms.
/// Absent on a label ticket (`pictograms_shown`).
fn pictograms_trigger(s: &App) -> Option<El> {
    if !pictograms_shown(s) {
        return None;
    }
    let active = s.active_popover == Some(Popover::Pictograms);
    let mut pill = toolbar_popover_trigger("toolbar-pictograms-trigger", "Pictograms".to_string(), active, Popover::Pictograms)
        .child(text("Pictograms".to_string()).key("toolbar-pictograms-label").font(type_::LABEL).color(ink()));
    if !s.placements.is_empty() {
        pill = pill.child(
            el()
                .key("toolbar-pictogram-count")
                .h(16.0)
                .min_w(16.0)
                .px(3.0)
                .center()
                .radius(8.0)
                .fill(coral())
                .child(text(s.placements.len().to_string()).font(type_::LABEL).color(style::on_accent())),
        );
    }
    Some(pill.child(icon(&glyphs::CHEVRON_DOWN, 12.0).color(dim()).a11y_hidden()))
}

/// The Presets trigger.
fn presets_trigger(s: &App) -> El {
    let active = s.active_popover == Some(Popover::Presets);
    toolbar_popover_trigger("toolbar-presets-trigger", "Presets".to_string(), active, Popover::Presets)
        .child(text("Presets".to_string()).key("toolbar-presets-label").font(type_::LABEL).color(ink()))
        .child(icon(&glyphs::CHEVRON_DOWN, 12.0).color(dim()).a11y_hidden())
}

/// The summary in the Print options pill: the density word and the copies count (or "label" on
/// the label printer, which prints one at a time).
fn print_summary(s: &App) -> String {
    let density = TOOLBAR_DENSITIES[s.density.min(2)];
    if print_space_shows_copies(s.on_a_label_printer()) {
        format!("{density} · ×{}", s.copies)
    } else {
        format!("{density} · label")
    }
}

/// The right-hand Print options pill, summarising the current print settings.
fn print_options_trigger(s: &App) -> El {
    let active = s.active_popover == Some(Popover::PrintOpts);
    let summary = print_summary(s);
    toolbar_popover_trigger("toolbar-print-options-trigger", format!("Print options: {summary}"), active, Popover::PrintOpts)
        .child(text("Print options".to_string()).key("toolbar-print-options-label").font(type_::LABEL).color(ink()))
        .child(text(summary).key("toolbar-print-options-summary").font(type_::LABEL).color(dim()))
        .child(
            icon(&glyphs::CHEVRON_DOWN, 12.0)
                .key("toolbar-print-options-caret")
                .color(dim())
                .rotate(if active { std::f32::consts::PI } else { 0.0 })
                .a11y_hidden(),
        )
}

/// A compact Ink choice for the toolbar: the visible word is "Black" or "White" with a small
/// paper swatch, while the accessible name keeps the full "Black on white" / "White on black"
/// phrase. A 2 pt accent border marks the chosen polarity (not colour alone).
fn toolbar_ink_choice(key: &str, short: &'static str, full: &'static str, white_on_black: bool, on: bool, bg: Color, fg: Color, setter: fn(&mut App, bool)) -> El {
    row()
        .key(key)
        .role("button")
        .label(full.to_string())
        .help(full.to_string())
        .focusable(true)
        .focus_selected(on)
        .h(28.0)
        .px(6.0)
        .gap(4.0)
        .center_y()
        .radius(8.0)
        .border(if on { 2.0 } else { 1.0 }, if on { coral() } else { Color::WHITE.alpha(0.08) })
        .hover(kit().c.hover)
        .press(segmented_press_over(kit().c.hover, kit().c.pressed))
        .on_press(move |s: &mut App| setter(s, white_on_black))
        .child(
            el()
                .key(format!("{key}-swatch"))
                .size(14.0, 14.0)
                .radius(4.0)
                .center()
                .fill(bg)
                .child(text("A".to_string()).key(format!("{key}-glyph")).font(rune::TextStyle::new(11.0, 700.0)).color(fg)),
        )
        .child(text(short.to_string()).key(format!("{key}-label")).font(type_::LABEL).color(if on { ink() } else { dim() }))
}

fn toolbar_ink_control(s: &App, inverted: bool, setter: fn(&mut App, bool)) -> El {
    let _ = s;
    let paper = style::paper();
    let letter = style::paper_ink();
    // No "Ink" caption: the A swatches already say polarity, and the words Black/White plus
    // the accessible phrases carry the meaning. Dropping the caption is what lets the Text
    // Plain row fit one line at 1000 pt (#345).
    row()
        .gap(4.0)
        .center_y()
        .child(toolbar_ink_choice("toolbar-ink-black", "Black", "Black on white", false, !inverted, paper, letter, setter))
        .child(toolbar_ink_choice("toolbar-ink-white", "White", "White on black", true, inverted, letter, paper, setter))
}

/// The profile picture of a theme that shows one (the tweet): a file, not a line on the paper,
/// so it keeps a picker of its own in the Text toolbar. Compact pills in the toolbar's own
/// style: `Avatar…` (or `Change…` once a picture is set) opens the picture file
/// dialog and writes the chosen path into the `avatar` field, `Clear` empties that field (the
/// theme then draws a ring with the author's initials), and the trailing text names the file
/// that is set. Absent entirely on themes with no `avatar` field.
fn avatar_pick(s: &App) -> Option<El> {
    let label = s.theme.fields().iter().find(|f| f.key == "avatar")?.label;
    let path = s.theme_edits.get("avatar").map(|e| e.display().0.trim().to_string()).unwrap_or_default();
    let name = path.rsplit(['\\', '/']).next().unwrap_or("").to_string();
    let choose = if path.is_empty() { "Avatar\u{2026}" } else { "Change\u{2026}" };
    Some(
        row()
            .key("toolbar-avatar")
            .gap(6.0)
            .center_y()
            .child(
                toolbar_pill("toolbar-avatar-pick", format!("{label}: choose a profile picture"), false)
                    .on_press_tx(move |_s: &mut App, tx: &mut Tx| {
                        let dialog = FileDialogOptions { title: "Choose a profile picture".into(), ..Default::default() }
                            .filter("Pictures", &["png", "jpg", "jpeg", "bmp", "gif", "webp"]);
                        tx.open_file(dialog, move |s: &mut App, result, _| {
                            // Errors are dropped here, so a dialog already showing (Rune's
                            // "already open") is a no-op already, and a picker that cannot
                            // open leaves the avatar as it was.
                            if let Ok(Some(path)) = result {
                                s.edit_for("avatar").replace_text(path.to_string_lossy().to_string());
                                s.touch();
                            }
                        });
                    })
                    .child(text(choose.to_string()).key("toolbar-avatar-pick-label").font(type_::LABEL).color(ink())),
            )
            .child(
                toolbar_pill("toolbar-avatar-clear", format!("Clear {label}"), false)
                    .on_press(|s: &mut App| {
                        s.edit_for("avatar").replace_text("");
                        s.touch();
                    })
                    .child(text("Clear".to_string()).key("toolbar-avatar-clear-label").font(type_::LABEL).color(ink())),
            )
            .child(
                text(if name.is_empty() { "a ring with the initials".to_string() } else { name })
                    .key("toolbar-avatar-name")
                    .font(type_::LABEL)
                    .color(dim())
                    .max_w(110.0)
                    .truncate(),
            ),
    )
}

/// The S/M/L/XL segment of the compact Size control: a short word, accent ink when picked.
fn size_segment_label(i: usize, on: bool) -> El {
    text(["S", "M", "L", "XL"][i].to_string())
        .key("label")
        .font(if on { rune::TextStyle::new(12.0, 600.0) } else { type_::LABEL })
        .color(if on { style::on_accent() } else { kit().c.text_muted })
        .truncate()
        .a11y_hidden()
}

/// The alignment glyph of the compact Align control: three bars in a 16x10 box, flush left,
/// centred or flush right. Built from `el()` primitives (rune_kit has no align glyph); the
/// radio segment carries the accessible name, so the drawing itself stays hidden.
fn align_glyph(i: usize, on: bool) -> El {
    let key = ["toolbar-align-glyph-left", "toolbar-align-glyph-center", "toolbar-align-glyph-right"][i];
    let ink_color = if on { style::on_accent() } else { kit().c.text_muted };
    let widths = [16.0, 11.0, 14.0];
    let mut glyph = el().key(key).size(16.0, 10.0).a11y_hidden();
    for (row_i, w) in widths.iter().enumerate() {
        let x = match i {
            0 => 0.0,
            1 => (16.0 - w) / 2.0,
            _ => 16.0 - w,
        };
        glyph = glyph.child(el().size(*w, 2.0).radius(1.0).fill(ink_color).absolute(x, row_i as f32 * 4.0));
    }
    glyph
}

/// A fixed-width segmented radio group for the Text Plain row (#345): the same shell and
/// hover/press convention as the Image Look selector, but every segment is narrow enough
/// (Align at most 22 pt, Size at most 24 pt) that the whole row fits one line at 1000 pt even
/// in its widest reachable state. `labels` are the accessible names; `glyph(i, on)` draws what
/// is seen.
fn compact_segmented(key: &str, labels: &[&str], widths: &[f32], selected: usize, glyph: fn(usize, bool) -> El, pick: fn(&mut App, usize)) -> El {
    let k = kit();
    let c = &k.c;
    let n = labels.len().max(1);
    let mut root = row()
        .key(key)
        .role("radiogroup")
        .focus_group()
        .h(28.0)
        .padding(2.0)
        .gap(2.0)
        .center_y()
        .radius(6.0)
        .fill(c.layer_01)
        .box_shadow(rune::Shadow { spread: 0.5, color: c.border_base, ..Default::default() });
    for (i, label) in labels.iter().enumerate() {
        let on = i == selected;
        let mut seg = row()
            .key(format!("segment{i}"))
            .role("radio")
            .label((*label).to_string())
            .help((*label).to_string())
            .focusable(true)
            .focus_selected(on)
            .focus_ring(2.0, 1.0, c.border_focus)
            .position_in_set(i + 1, n)
            .w(widths[i])
            .h(24.0)
            .center()
            .radius(5.0)
            .fill(if on { coral() } else { Color::TRANSPARENT });
        // Only an unselected segment wears the hover/press overlays: on the selected one they
        // would paint over the solid coral fill (same rule as `choice_fit` and the Look selector).
        if !on {
            seg = seg.hover(c.hover).press(segmented_press_over(c.hover, c.pressed));
        }
        root = root.child(seg.on_press_tx(move |s: &mut App, _: &mut Tx| pick(s, i)).child(glyph(i, on)));
    }
    root
}

/// The Text-mode centre of the toolbar: Font trigger, inline Size/Align/Ink on a plain sheet,
/// the Frame trigger on any themed ticket, the avatar picker on a theme that has one,
/// Pictograms and Presets.
fn text_toolbar_controls(s: &App) -> El {
    let o = s.text_opts;
    // Plain Text is sized to stay on one line at 1000 pt (#345), so it never wraps; a themed
    // ticket keeps the wrap it had.
    let mut controls = row().key("toolbar-text-controls").gap(4.0).center_y();
    if s.theme != Theme::Plain {
        controls = controls.flex_wrap();
    }
    // The plain typography row (Font/Size/Align/Ink) is one group; Frame/avatar, then
    // Pictograms/Presets are the next. The divider below marks that seam.
    let mut grouped = s.theme == Theme::Plain;
    if s.theme == Theme::Plain {
        let size_ix = [22.0, 32.0, 48.0, 72.0].iter().position(|p| *p == o.px).unwrap_or(1);
        let align_ix = [Align::Left, Align::Center, Align::Right].iter().position(|a| *a == o.align).unwrap_or(0);
        controls = controls
            .child(font_trigger(s))
            .child(compact_segmented("toolbar-size", &["S", "M", "L", "XL"], &[20.0, 20.0, 20.0, 24.0], size_ix, size_segment_label, |s, i| {
                s.text_opts.px = [22.0, 32.0, 48.0, 72.0][i];
                s.touch();
            }))
            .child(compact_segmented(
                "toolbar-align",
                &["Align left", "Align center", "Align right"],
                &[22.0, 22.0, 22.0],
                align_ix,
                align_glyph,
                |s, i| {
                    s.text_opts.align = [Align::Left, Align::Center, Align::Right][i];
                    s.touch();
                },
            ))
            .child(toolbar_ink_control(s, o.invert, |s: &mut App, white_on_black| {
                s.text_opts.invert = white_on_black;
                s.touch();
            }));
    }
    if let Some(frame) = frame_trigger(s) {
        controls = controls.child(frame);
        grouped = true;
    }
    if let Some(pick) = avatar_pick(s) {
        controls = controls.child(pick);
        grouped = true;
    }
    if grouped {
        controls = controls.child(toolbar_divider("toolbar-divider-text-groups"));
    }
    if let Some(pictograms) = pictograms_trigger(s) {
        controls = controls.child(pictograms);
    }
    controls.child(presets_trigger(s))
}

/// The inline Look selector for the Image mode: four content-sized pills, never truncating
/// "Line art". The chosen look is accented with a border and heavier label.
fn toolbar_look_selector(selected: usize) -> El {
    let mut r = row()
        .key("toolbar-look")
        .role("radiogroup")
        .focus_group()
        .h(28.0)
        .padding(2.0)
        .gap(2.0)
        .center_y()
        .radius(6.0)
        .fill(kit().c.layer_01)
        .box_shadow(rune::Shadow { spread: 0.5, color: kit().c.border_base, ..Default::default() });
    for (i, (label, dither)) in LOOKS.iter().enumerate() {
        let on = i == selected;
        let mut seg = row()
            .key(format!("toolbar-look-{i}"))
            .role("radio")
            .label((*label).to_string())
            .focusable(true)
            .focus_selected(on)
            .h(24.0)
            .px(10.0)
            .center()
            .radius(5.0)
            .fill(if on { coral() } else { Color::TRANSPARENT });
        // Only an unselected segment wears the kit hover/press overlays: on the selected one
        // they would paint over the solid coral fill (same rule as the top-bar tabs).
        if !on {
            seg = seg.hover(kit().c.hover).press(segmented_press_over(kit().c.hover, kit().c.pressed));
        }
        r = r.child(
            seg.on_press_tx(move |s: &mut App, _: &mut Tx| {
                s.pic_opts.dither = *dither;
                s.touch();
            })
            .child(
                text((*label).to_string())
                    .key("label")
                    .font(if on { rune::TextStyle::new(12.0, 600.0) } else { type_::LABEL })
                    .color(if on { style::on_accent() } else { dim() }),
            ),
        );
    }
    r
}

/// The Image-mode centre of the toolbar: Look, compact Brightness and Contrast sliders, the Ink
/// toggle and the More fold toggle.
fn image_toolbar_controls(s: &App) -> El {
    let o = s.pic_opts;
    let look_ix = LOOKS.iter().position(|(_, d)| *d == o.dither).unwrap_or(0);
    let more_on = s.active_popover == Some(Popover::ImageMore);
    row()
        .key("toolbar-image-controls")
        .gap(8.0)
        .center_y()
        .flex_wrap()
        .child(toolbar_look_selector(look_ix))
        .child(toolbar_slider("brightness", "Brightness", o.brightness, |s, v| {
            s.pic_opts.brightness = v;
            s.touch();
        }))
        .child(toolbar_slider("contrast", "Contrast", o.contrast, |s, v| {
            s.pic_opts.contrast = v;
            s.touch();
        }))
        .child(toolbar_ink_control(s, o.invert, |s: &mut App, white_on_black| {
            s.pic_opts.invert = white_on_black;
            s.touch();
        }))
        .child(
            toolbar_popover_trigger("toolbar-image-more", "More".to_string(), more_on, Popover::ImageMore)
                .child(text("More".to_string()).key("toolbar-image-more-label").font(type_::LABEL).color(if more_on { coral() } else { ink() }))
                .child(
                    icon(&glyphs::CHEVRON_DOWN, 12.0)
                        .color(dim())
                        .rotate(if more_on { std::f32::consts::PI } else { 0.0 })
                        .a11y_hidden(),
                ),
        )
}

/// The Atelier contextual editor toolbar: one horizontal strip (8 pt 12 pt padding, 4 pt gap)
/// with the library toggle on the left, the mode's controls in the middle and the Print options
/// pill on the right. It wraps rather than clipping when the window is narrow — except Text
/// Plain, whose compact controls are sized (and trimmed again for the widest reachable state:
/// longest font name, pictogram badge, label summary, ×5 copies) for one line at 1000 pt and
/// must never wrap (#345).
#[allow(dead_code)]
pub(super) fn editor_toolbar(s: &App) -> El {
    let mut bar = row()
        .key("editor-toolbar")
        .w_full()
        .px(12.0)
        .py(8.0)
        .gap(4.0)
        .center_y()
        .radius(12.0)
        .fill(panel())
        .border(1.0, Color::WHITE.alpha(0.10))
        .child(library_toggle(s))
        .child(toolbar_divider("toolbar-divider-library"));
    if !(s.mode == Mode::Text && s.theme == Theme::Plain) {
        bar = bar.flex_wrap();
    }
    bar = match s.mode {
        Mode::Text => bar.child(text_toolbar_controls(s)),
        Mode::Image => bar.child(image_toolbar_controls(s)),
        Mode::Codes => bar.child(super::codes::toolbar_controls(s)),
        Mode::Terminal => bar.child(super::terminal::toolbar_controls(s)),
    };
    bar.child(row().key("toolbar-spacer").grow(1.0)).child(print_options_trigger(s))
}

// ---- compact picker popovers ------------------------------------------------

fn toolbar_popover_close() -> El {
    row()
        .key("toolbar-popover-close")
        .role("button")
        .label("Close")
        .help("Close")
        .focusable(true)
        .size(32.0, 32.0)
        .center()
        .radius(8.0)
        // Tactile wash, same as the top-bar popover close (popovers.rs): press pre-compensated
        // over hover so it lands exactly on kit().c.pressed.
        .hover(kit().c.hover)
        .press(segmented_press_over(kit().c.hover, kit().c.pressed))
        .on_press(|s: &mut App| s.close_popover())
        .child(icon(&glyphs::CLOSE, 14.0).color(dim()).a11y_hidden())
}

/// The tallest a toolbar popover's scrolling body may grow before its own viewport scrolls:
/// one cap for the Fonts grid, the Pictograms block and the Print options body, so no picker
/// body outgrows the others (the Presets list caps lower, at `PRESET_LIST_MAX_H`).
const POPOVER_BODY_MAX_H: f32 = 300.0;

/// The tallest a whole toolbar popover panel may grow when it fits beside its trigger: shell
/// padding (32 pt) + the head row (32 pt) + the gap under it, plus the tallest body above —
/// rounded up. This is only the static ceiling. The real viewport clamp is `anchored_fit` on
/// the shell: when the panel fits on neither side of its trigger, Rune bounds its height to
/// the larger room (8 pt inside the window) and relayouts, and the `.shrink()`/`.min_h(0.0)`
/// chain on the body and its scroll viewports lets those viewports shrink and scroll instead
/// of clipping. Plain `anchored` would NOT do this: it only keeps the start edge inside the
/// window and lets a Bottom panel run off the far end (flipping above the top bar is not a
/// place a toolbar popover can go), which is exactly how a 440 pt panel overflows a 640 pt
/// window carrying the update banner.
const POPOVER_PANEL_MAX_H: f32 = 440.0;

/// The tallest the Presets list grows before it scrolls: the name row and any inline error
/// stay put above it, the saved rows scroll underneath.
const PRESET_LIST_MAX_H: f32 = 180.0;

/// The shared shell of every compact picker popover: the anchored panel alone, with a title and
/// a close cross. The panel hangs below its own trigger (`anchor_key`), aligned to the trigger's
/// start edge — or to its end edge for the right-hand Print options pill. There is deliberately
/// no scrim here: the caller mounts the panel inside the one shared `popover_backdrop` (see
/// `active_popover_layer` in mod.rs), so every popover gets exactly one click-outside backdrop.
///
/// Close-on-pick rule, the same for every compact picker popover: **picking never closes the
/// popover.** A second pick inside one open popover is a normal gesture here — re-clicking the
/// chosen frame clears it, pictograms pin one by one, presets apply and delete in a session,
/// print options adjust repeatedly — so closing on pick would force a reopen per item. A
/// popover closes only through its cross, the backdrop, Escape, or its own trigger.
fn toolbar_popover_shell(width: f32, title: &str, anchor_key: &str, align: rune::Align, body: El) -> El {
    let head = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(caption(title).grow(1.0).min_w(0.0))
        .child(toolbar_popover_close());
    col()
        .key("toolbar-popover")
        .role("dialog")
        .label(title.to_string())
        .anchored_fit(anchor_key, rune::Side::Bottom, align, 8.0)
        .w(width)
        .max_h(POPOVER_PANEL_MAX_H)
        .padding(16.0)
        .gap(10.0)
        .radius(12.0)
        .fill(panel())
        .border(1.0, style::control_border())
        .shadow(16.0, 40.0, Color::BLACK.alpha(0.45))
        .on_press(|_: &mut App| {})
        .child(head)
        // The body may shrink below its content height when `anchored_fit` bounds the panel
        // to the window; its own scroll viewports shrink with it (each carries the same pair).
        .child(body.shrink().min_h(0.0))
}

/// The Fonts popover: all fifteen faces in a two-column scrollable grid with real "Aa" swatches,
/// and the fallback line naming what fontdue actually opened for the current face.
fn fonts_popover_body(s: &App) -> El {
    let current = s.text_opts.font;
    let mut grid = col().w_full().gap(6.0);
    for pair in FontChoice::ALL.chunks(2) {
        let mut line = row().w_full().gap(6.0);
        for &choice in pair {
            let on = choice == current;
            let mut chip = row()
                .key(format!("toolbar-font-option-{}", choice.id()))
                .role("button")
                .label(choice.display_name().to_string())
                .help(format!("{} · {}", choice.display_name(), choice.label()))
                .focusable(true)
                .focus_selected(on)
                .grow(1.0)
                .min_w(0.0)
                .h(36.0)
                .px(8.0)
                .gap(6.0)
                .center_y()
                .radius(8.0)
                .fill(if on { coral().alpha(0.14) } else { Color::TRANSPARENT })
                .border(if on { 2.0 } else { 1.0 }, if on { coral() } else { Color::WHITE.alpha(0.08) })
                .hover(kit().c.hover)
                .press(segmented_press_over(kit().c.hover, kit().c.pressed));
            if let Some(image) = font_preview(s, choice) {
                chip = chip.child(
                    el()
                        .key(format!("toolbar-font-option-swatch-{}", choice.id()))
                        .size(20.0, 20.0)
                        .pixels_fit(image.pixels(), SurfaceFit::Fit),
                );
            }
            chip = chip.child(
                text(choice.display_name().to_string())
                    .key(format!("toolbar-font-option-name-{}", choice.id()))
                    .font(if on { rune::TextStyle::new(12.0, 600.0) } else { type_::LABEL })
                    .color(ink())
                    .truncate(),
            );
            line = line.child(chip.on_press(move |s: &mut App| {
                s.text_opts.font = choice;
                s.touch();
                // No close_popover: picking never closes a toolbar popover (see the shell).
            }));
        }
        if pair.len() == 1 {
            line = line.child(row().grow(1.0));
        }
        grid = grid.child(line);
    }
    let scroll = col()
        .key("toolbar-font-scroll")
        .w_full()
        .max_h(POPOVER_BODY_MAX_H)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(grid)
        // Shrinkable under the shell's `anchored_fit` bound: the viewport scrolls instead
        // of clipping when the panel is capped to the window (Rune's anchored_fit recipe).
        .scroll_bar(kit())
        .shrink()
        .min_h(0.0);
    col()
        .w_full()
        .gap(8.0)
        .child(scroll)
        .child(
            text(format!("Rendered with: {}", current.resolved_face()))
                .key("toolbar-font-resolved-face")
                .font(type_::LABEL)
                .color(dim())
                .wrap(),
        )
}

/// The Frames popover: the five FrameId pills. Pressing the chosen pill again clears the frame
/// through App::set_frame.
fn frames_popover_body(s: &App) -> El {
    let mut pills = row().key("toolbar-frame-list").w_full().gap(6.0).flex_wrap();
    for id in FrameId::ALL {
        let on = s.frame == Some(id);
        pills = pills.child(
            row()
                .key(format!("toolbar-frame-option-{}", id.id()))
                .role("button")
                .label(id.label().to_string())
                .help(id.label().to_string())
                .focusable(true)
                .focus_selected(on)
                .h(32.0)
                .px(10.0)
                .center_y()
                .radius(8.0)
                .fill(if on { coral().alpha(0.16) } else { Color::TRANSPARENT })
                .border(if on { 2.0 } else { 1.0 }, if on { coral() } else { style::control_border() })
                .hover(kit().c.hover)
                .press(segmented_press_over(kit().c.hover, kit().c.pressed))
                .on_press(move |s: &mut App| s.set_frame(id))
                .child(
                    text(id.label().to_string())
                        .key("label")
                        .font(if on { rune::TextStyle::new(12.0, 600.0) } else { type_::LABEL })
                        .color(if on { ink() } else { dim() }),
                ),
        );
    }
    col()
        .w_full()
        .gap(8.0)
        .child(pills)
        .child(text("Press the chosen frame again to clear it.".to_string()).font(type_::LABEL).color(dim()).wrap())
}

/// The Pictograms popover: the pictograms actually on the ticket first, each a compact cream
/// paper chip with its own cross to remove just that one, then "None / Clear" and the forty-two
/// vendored monochrome icons in a scrollable grid. A press adds a pictogram to the ticket;
/// Clear removes every placement.
fn pictograms_popover_body(s: &App) -> El {
    let paper = style::paper();
    let clear = row()
        .key("toolbar-pictograms-clear")
        .role("button")
        .label("None / Clear".to_string())
        .help("Remove all pictograms".to_string())
        .focusable(true)
        .w_full()
        .h(32.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(8.0)
        .border(1.0, style::control_border())
        .hover(kit().c.hover)
        .press(segmented_press_over(kit().c.hover, kit().c.pressed))
        .on_press(|s: &mut App| {
            s.placements.clear();
            s.set_icon("");
        })
        .child(icon(&glyphs::CLOSE, 14.0).color(dim()).a11y_hidden())
        .child(text("None / Clear".to_string()).font(type_::LABEL).color(ink()));
    let mut tiles = row().key("toolbar-icons-grid").w_full().gap(6.0).flex_wrap();
    for &(name, _) in render::svg::ICONS {
        let on = s.icon == name;
        let mut chip = el()
            .size(30.0, 30.0)
            .radius(6.0)
            .center()
            .fill(paper)
            .border(if on { 2.0 } else { 1.0 }, if on { coral() } else { ink().alpha(0.12) });
        if let Some(image) = s.icon_thumbs.get(name) {
            chip = chip.child(el().size(22.0, 22.0).pixels_fit(image.pixels(), SurfaceFit::Fit));
        }
        chip = chip.child(hit_area(
            format!("toolbar-pictogram-{name}"),
            name.to_string(),
            Some(name.to_string()),
            30.0,
            30.0,
            (36.0, 36.0),
            move |s: &mut App| s.add_icon(name),
        ));
        tiles = tiles.child(chip);
    }
    // The placed chips and Clear are pinned above the grid's own scroll viewport inside one
    // 150 pt-capped block: the grid viewport shrinks by exactly what they take (30 pt for the
    // placed strip, 32 pt for Clear, 8 pt gaps), so pinning a pictogram never grows the
    // popover. The block keeps the `toolbar-icons-scroll` key and its 150 pt cap.
    let placed_h = if s.placements.is_empty() { 0.0 } else { 30.0 };
    let gaps_h = if placed_h > 0.0 { 16.0 } else { 8.0 };
    let grid = col()
        .key("toolbar-icons-grid-scroll")
        .w_full()
        .max_h(150.0 - placed_h - 32.0 - gaps_h)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(tiles)
        .scroll_bar(kit())
        .shrink()
        .min_h(0.0);
    let mut block = col().key("toolbar-icons-scroll").w_full().max_h(150.0).gap(8.0);
    if !s.placements.is_empty() {
        // The pictograms on the ticket, one compact cream paper chip each, rebuilt every frame
        // so the index captured by each cross always matches the placement it removes, even
        // after earlier ones go. The cross is a sibling of the preview, never nested inside a
        // press target of its own, so a press on it removes exactly that placement. The strip
        // is one chip tall and clipped, like the old settings card: pinning a dozen icons never
        // grows the popover, however many wrap below the fold.
        let mut placed = row().key("toolbar-placed-icons").w_full().h(30.0).gap(6.0).flex_wrap().clip_rounded(0.0);
        for (index, p) in s.placements.iter().enumerate() {
            let name = p.name.clone();
            let mut chip = row()
                .key(format!("placed-icon-{index}"))
                .h(30.0)
                .px(6.0)
                .gap(4.0)
                .center_y()
                .radius(6.0)
                .fill(paper)
                .border(1.0, ink().alpha(0.12))
                .help(format!("{} ({}, {})", p.name, p.x, p.y));
            if let Some(image) = s.icon_thumbs.get(p.name.as_str()) {
                chip = chip.child(el().size(20.0, 20.0).pixels_fit(image.pixels(), SurfaceFit::Fit));
            } else {
                // No preview raster yet: the pictogram's own name, in the paper's brown ink,
                // which stays readable on the cream chip in every palette.
                chip = chip.child(text(name.clone()).font(type_::LABEL).color(style::paper_brown()).truncate());
            }
            // Paper-kit ink is dark, so the cross reads on the cream swatch in every palette;
            // its own label names the pictogram it removes.
            let cross = row()
                .key(format!("placed-icon-close-{index}"))
                .role("button")
                .label(format!("Remove {name}"))
                .help(format!("Remove {name}"))
                .focusable(true)
                .size(20.0, 20.0)
                .center()
                .radius(10.0)
                .on_press(move |s: &mut App| s.remove_icon(index))
                .child(icon(&glyphs::CLOSE, 11.0).color(style::paper_kit().c.text_base));
            placed = placed.child(chip.child(cross));
        }
        block = block.child(placed);
    }
    block.child(clear).child(grid)
}

/// Whether `s.error` holds one of the preset validation refusals `App::save_preset`,
/// `apply_preset` and `delete_preset` report through `preset_error` (app.rs): the nameless
/// save, the too-long/control-character name, and the unknown-name apply/delete (which
/// quotes the name between curly quotes). Matched exactly, so no other global error can be
/// mistaken for a preset error here; app.rs could later expose a typed flag and retire this.
fn is_preset_error(message: &str) -> bool {
    message == "Give the preset a name first."
        || message == "That preset name is too long or has a control character."
        || (message.starts_with("No preset called “") && message.ends_with("”."))
}

/// The Presets popover: a name input with Save, then the saved presets as rows that apply or
/// delete a named ticket.
fn presets_popover_body(s: &App) -> El {
    let input = TextInput::new(&s.preset_name)
        .placeholder("Preset name")
        .width(None)
        .on_key(print_key)
        .on_edit(|s: &mut App| &mut s.preset_name)
        .build(kit())
        .grow(1.0)
        .min_w(0.0)
        .key("toolbar-preset-name");
    let save = Button::new("Save")
        .on_press(|s: &mut App| {
            let name = s.preset_name.display().0.trim().to_string();
            s.save_preset(&name);
        })
        .build(kit())
        .key("toolbar-preset-save");
    let name_row = row().w_full().gap(8.0).center_y().child(input).child(save);
    let mut body = col().w_full().gap(8.0).child(name_row);
    // A failed save (or apply/delete of an unknown name) reports in `s.error`, but the stage
    // banner that shows it sits behind this popover's scrim. Repeat the message inline,
    // above the list where the eye already is, until the next successful save/apply/delete
    // clears `s.error` and with it this line. `s.error` itself is left set for the banner.
    // Only the preset validation refusals repeat here (`is_preset_error`): any other global
    // error in `s.error` (printer offline, a poll failure, the review notice) is not this
    // popover's to show, and must not reappear under the name row on reopen. A genuine preset
    // refusal does persist across close/reopen until the next successful save/apply/delete
    // (or another error replaces `s.error`) — the same lifetime the stage banner gives it;
    // clearing it on reopen would need a hook in the popover trigger, which lives outside
    // this file, so the predicate is the gate here.
    if let Some(error) = s.error.as_deref().filter(|m| is_preset_error(m)) {
        body = body.child(
            text(error.to_string())
                .key("toolbar-presets-error")
                .font(type_::LABEL)
                .color(style::red())
                .wrap(),
        );
    }
    if s.presets().is_empty() {
        return body.child(text("Save a ticket to pin it here.".to_string()).font(type_::LABEL).color(dim()).wrap());
    }
    let mut list = col().key("toolbar-preset-list").w_full().gap(6.0);
    for preset in s.presets() {
        let pname = preset.name.clone();
        let apply_name = pname.clone();
        let del_name = pname.clone();
        list = list.child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(
                    row()
                        .key(format!("toolbar-preset-{}", pname))
                        .role("button")
                        .label(pname.clone())
                        .help(format!("Apply preset {pname}"))
                        .focusable(true)
                        .grow(1.0)
                        .min_w(0.0)
                        .h(32.0)
                        .px(8.0)
                        .center_y()
                        .radius(8.0)
                        .border(1.0, style::control_border())
                        .hover(kit().c.hover)
                        .press(segmented_press_over(kit().c.hover, kit().c.pressed))
                        .on_press(move |s: &mut App| s.apply_preset(&apply_name))
                        .child(text(pname.clone()).font(type_::LABEL).color(ink()).truncate()),
                )
                .child(
                    row()
                        .key(format!("toolbar-preset-del-{}", pname))
                        .role("button")
                        .label(format!("Remove preset {pname}"))
                        .help(format!("Remove preset {pname}"))
                        .focusable(true)
                        .size(28.0, 28.0)
                        .center()
                        .radius(8.0)
                        .hover(kit().c.hover)
                        .press(segmented_press_over(kit().c.hover, kit().c.pressed))
                        .on_press(move |s: &mut App| s.delete_preset(&del_name))
                        .child(icon(&glyphs::CLOSE, 12.0).color(dim()).a11y_hidden()),
                ),
        );
    }
    body = body.child(
        col()
            .key("toolbar-preset-scroll")
            .w_full()
            .max_h(PRESET_LIST_MAX_H)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(list)
            .scroll_bar(kit())
            .shrink()
            .min_h(0.0),
    );
    body
}

/// Blank paper above the pocket picture, 0 to [`render::MAX_SPACE_MM`] mm: a 1 mm stepper beside
/// the millimetre presets the legacy image settings offered. Hidden on a label printer, whose
/// label is cut at its edge and has no paper to leave above the picture.
fn image_space_before_control(s: &App) -> El {
    let presets = [0u8, 5, 10, 20];
    let picked = presets.iter().position(|v| *v == s.pic_opts.space_before);
    row()
        .key("toolbar-image-space-before")
        .w_full()
        .gap(6.0)
        .center_y()
        .flex_wrap()
        .child(
            Button::new("−")
                .on_press(|s: &mut App| {
                    s.pic_opts.space_before = s.pic_opts.space_before.saturating_sub(1);
                    s.touch();
                })
                .build(kit())
                .key("toolbar-image-space-before-minus"),
        )
        .child(text(format!("{} mm", s.pic_opts.space_before)).key("toolbar-image-space-before-value").font(type_::LABEL).color(ink()).w(50.0).truncate())
        .child(
            Button::new("+")
                .on_press(|s: &mut App| {
                    s.pic_opts.space_before = (s.pic_opts.space_before + 1).min(render::MAX_SPACE_MM);
                    s.touch();
                })
                .build(kit())
                .key("toolbar-image-space-before-plus"),
        )
        .child(
            choice_fit(&["0", "5", "10", "20"], picked, |s, i| {
                s.pic_opts.space_before = [0u8, 5, 10, 20][i];
                s.touch();
            })
            .key("toolbar-image-space-before-presets"),
        )
}

/// The Image "More" popover: everything about the picture that does not earn a place on the
/// toolbar row itself — the blank paper above it, turning and flipping it, starting over, and
/// (on the pocket printer) the 30×14 label-crop window with its position sliders. On a label
/// printer the space and the crop switch stay hidden (the label render always applies its own
/// 14:30 window) and the popover instead says how the picture is placed: by dragging it.
fn image_more_popover_body(s: &App) -> El {
    let o = s.pic_opts;
    let on_label = s.on_a_label_printer();
    let crop_on = o.crop.is_some();
    let (cx, cy) = o.crop.map(|c| (c.x, c.y)).unwrap_or((0.5, 0.5));
    let mut body = col().w_full().gap(10.0);
    if !on_label {
        body = body.child(
            col()
                .w_full()
                .gap(4.0)
                .child(caption("Space before"))
                .child(image_space_before_control(s)),
        );
    }
    body = body
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .flex_wrap()
                .child(
                    Button::new("Rotate")
                        .on_press(|s: &mut App| {
                            s.pic_opts.rotate = (s.pic_opts.rotate + 1) % 4;
                            s.touch();
                        })
                        .build(kit())
                        .key("toolbar-image-rotate"),
                )
                .child(
                    Button::new("Flip")
                        .on_press(|s: &mut App| {
                            s.pic_opts.flip_h = !s.pic_opts.flip_h;
                            s.touch();
                        })
                        .build(kit())
                        .key("toolbar-image-flip"),
                )
                .child(
                    Button::new("Reset")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut App| {
                            s.pic_opts = Default::default();
                            s.touch();
                        })
                        .build(kit())
                        .key("toolbar-image-reset"),
                ),
        );
    if !on_label {
        body = body.child(strip_switch("Label 30×14", crop_on, |s: &mut App| {
            if s.pic_opts.crop.is_some() {
                s.pic_opts.crop = None;
            } else {
                s.pic_opts.crop = Some(render::Crop::centered(30.0 / 14.0));
            }
            s.touch();
        }));
    }
    if crop_on {
        body = body
            .child(slider_inline("crop_x", "Crop X", cx * 2.0 - 1.0, |s, v| {
                let prev = s.pic_opts.crop.unwrap_or_else(|| render::Crop::centered(30.0 / 14.0));
                s.pic_opts.crop = Some(render::Crop {
                    aspect: prev.aspect,
                    x: ((v + 1.0) / 2.0).clamp(0.0, 1.0),
                    y: prev.y,
                });
                s.touch();
            }))
            .child(slider_inline("crop_y", "Crop Y", cy * 2.0 - 1.0, |s, v| {
                let prev = s.pic_opts.crop.unwrap_or_else(|| render::Crop::centered(30.0 / 14.0));
                s.pic_opts.crop = Some(render::Crop {
                    aspect: prev.aspect,
                    x: prev.x,
                    y: ((v + 1.0) / 2.0).clamp(0.0, 1.0),
                });
                s.touch();
            }));
    }
    if on_label {
        body = body.child(
            col()
                .w_full()
                .gap(4.0)
                .child(caption("Place"))
                .child(text("Drag the picture on the paper to place it".to_string()).font(type_::LABEL).color(dim()).wrap()),
        );
    }
    body
}

/// The Print options popover: Density (Light / Normal / Dark), Copies on the pocket printer,
/// Space after on the pocket printer, and compact hardware info.
fn print_opts_popover_body(s: &App) -> El {
    let density = choice_fit(&TOOLBAR_DENSITIES, Some(s.density.min(2)), |s, i| {
        s.density = i.min(2);
        s.touch();
    })
    .key("toolbar-density");
    let mut body = col()
        .w_full()
        .gap(10.0)
        .child(col().w_full().gap(4.0).child(caption("Density")).child(density));
    if print_space_shows_copies(s.on_a_label_printer()) {
        let copies = row()
            .key("toolbar-copies")
            .gap(6.0)
            .center_y()
            .child(
                Button::new("−")
                    .on_press(|s: &mut App| {
                        s.copies = clamp_copies(s.copies.saturating_sub(1));
                        s.touch();
                    })
                    .build(kit())
                    .key("toolbar-copies-minus"),
            )
            .child(text(format!("×{}", s.copies)).key("toolbar-copies-value").font(type_::BODY).color(ink()).w(32.0).truncate())
            .child(
                Button::new("+")
                    .on_press(|s: &mut App| {
                        s.copies = clamp_copies(s.copies + 1);
                        s.touch();
                    })
                    .build(kit())
                    .key("toolbar-copies-plus"),
            );
        body = body.child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(text("Copies".to_string()).font(type_::BODY).color(ink()).grow(1.0).min_w(0.0))
                .child(copies),
        );
    }
    if !s.on_a_label_printer() {
        let space = row()
            .key("toolbar-space")
            .gap(6.0)
            .center_y()
            .child(
                Button::new("−")
                    .on_press(|s: &mut App| s.set_space_after(s.space_after.saturating_sub(5)))
                    .build(kit())
                    .key("toolbar-space-minus"),
            )
            .child(text(format!("{} mm", s.space_after)).key("toolbar-space-value").font(type_::LABEL).color(ink()).w(50.0).truncate())
            .child(
                Button::new("+")
                    .on_press(|s: &mut App| s.set_space_after(s.space_after.saturating_add(5)))
                    .build(kit())
                    .key("toolbar-space-plus"),
            );
        body = body.child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(text("Space after".to_string()).font(type_::BODY).color(ink()).grow(1.0).min_w(0.0))
                .child(space),
        );
    }
    let model = s.info.model.as_deref().unwrap_or("—");
    let firmware = s.info.firmware.as_deref().unwrap_or("—");
    let battery = s.battery.or(s.info.battery).map(|b| format!("{b}%")).unwrap_or_else(|| "—".to_string());
    let hardware = col()
        .w_full()
        .gap(2.0)
        .child(caption("Printer"))
        .child(text(format!("Model: {model}")).key("toolbar-hw-model").font(type_::LABEL).color(dim()).wrap())
        .child(text(format!("Firmware: {firmware}")).key("toolbar-hw-firmware").font(type_::LABEL).color(dim()).wrap())
        .child(text(format!("Battery: {battery}")).key("toolbar-hw-battery").font(type_::LABEL).color(dim()).wrap());
    let body = body.child(row().w_full().h(1.0).fill(Color::WHITE.alpha(0.08))).child(hardware);
    // The same bounded, internally scrolling body shape as the other pickers: short today,
    // capped at the shared body max so a future row cannot push the panel off a short window.
    col()
        .key("toolbar-print-scroll")
        .w_full()
        .max_h(POPOVER_BODY_MAX_H)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(body)
        .scroll_bar(kit())
        .shrink()
        .min_h(0.0)
}

/// The compact picker popover for the active Atelier popover, or None when no toolbar popover
/// is open (the Printers and App popovers belong to the top bar). The returned element is the
/// anchored panel alone: the caller mounts it inside the one shared backdrop, so a toolbar
/// popover never carries a scrim of its own. Each popover anchors below its own trigger — the
/// Print options pill, at the right-hand end of the toolbar, aligns by its end edge so the panel
/// stays under the pill instead of running off the window.
#[allow(dead_code)]
pub(super) fn toolbar_popover(s: &App) -> Option<El> {
    let which = s.active_popover?;
    let (width, title, anchor_key, align, body) = match which {
        Popover::Fonts => (348.0, "Fonts", "toolbar-font-trigger", rune::Align::Start, fonts_popover_body(s)),
        Popover::Frames => (340.0, "Frames", "toolbar-frame-trigger", rune::Align::Start, frames_popover_body(s)),
        Popover::Pictograms => (340.0, "Pictograms", "toolbar-pictograms-trigger", rune::Align::Start, pictograms_popover_body(s)),
        Popover::Presets => (300.0, "Presets", "toolbar-presets-trigger", rune::Align::Start, presets_popover_body(s)),
        Popover::ImageMore => (320.0, "More", "toolbar-image-more", rune::Align::Start, image_more_popover_body(s)),
        Popover::PrintOpts => (300.0, "Print options", "toolbar-print-options-trigger", rune::Align::End, print_opts_popover_body(s)),
        _ => return None,
    };
    Some(toolbar_popover_shell(width, title, anchor_key, align, body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{CodeKind, Crop, EcLevel, FrameId, PictureOpts};
    use crate::style;
    use crate::ui::popovers::popover_backdrop;
    use rune::{El, col, row};

    fn toolbar_view(s: &App, _cx: &mut rune::Cx<App>) -> El {
        let mut body = col()
            .key("test-window")
            .w_full()
            .h_full()
            .padding(24.0)
            .gap(14.0)
            .gradient(style::bg_top(), style::bg_bottom())
            .child(row().key("top-bar").w_full().h(56.0));
        // Mirror mod.rs: the update banner, when there is one, sits between the top bar and
        // the toolbar — the short-window popover tests rely on it pushing the triggers down.
        if let Some(update) = &s.update {
            body = body.child(crate::ui::update_banner(update));
        }
        let body = body.child(editor_toolbar(s));
        // Mirror mod.rs::active_popover_layer: the anchored toolbar panel rides inside the one
        // shared backdrop, which carries the only scrim.
        let overlays: Vec<El> = toolbar_popover(s).map(popover_backdrop).into_iter().collect();
        rune_kit::root(body, overlays)
    }

    fn scene(setup: impl FnOnce(&mut App)) -> rune::Runtime<App> {
        scene_at(1280.0, 940.0, setup)
    }

    /// Alias kept for the tests that name the width-only helper (`scene_width`).
    fn scene_width(width: f32, height: f32, setup: impl FnOnce(&mut App)) -> rune::Runtime<App> {
        scene_at(width, height, setup)
    }

    fn scene_at(width: f32, height: f32, setup: impl FnOnce(&mut App)) -> rune::Runtime<App> {
        let mut app = App::default();
        let waker: rune::Waker = std::sync::Arc::new(|| {});
        app.images = Some(rune::ImageCache::new(waker));
        app.drawer_open = false;
        app.collapsed_families.clear(); // clean UI state, independent of the restored settings
        setup(&mut app);
        let mut rt = rune::Runtime::new(app, toolbar_view, (width, height), rune::Env::new(false, 1.0));
        for _ in 0..4 {
            rt.invalidate();
            rt.frame(1.0 / 60.0);
        }
        rt
    }

    fn settle(rt: &mut rune::Runtime<App>) {
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn rect_of(rt: &rune::Runtime<App>, key: &str) -> [f32; 4] {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no element keyed {key}"))
            .rect
    }

    fn center_of(rt: &rune::Runtime<App>, key: &str) -> (f32, f32) {
        let r = rect_of(rt, key);
        (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5)
    }

    fn click_at(rt: &mut rune::Runtime<App>, at: (f32, f32)) {
        rt.pointer_down(at.0, at.1);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(at.0, at.1);
        rt.frame(1.0 / 60.0);
        settle(rt);
    }

    fn click_key(rt: &mut rune::Runtime<App>, key: &str) {
        let at = center_of(rt, key);
        click_at(rt, at);
    }

    fn has_key(rt: &rune::Runtime<App>, key: &str) -> bool {
        rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
    }

    fn has_text(rt: &rune::Runtime<App>, text: &str) -> bool {
        rt.elements().into_iter().any(|e| !e.exiting && e.opacity > 0.0 && e.text.as_deref() == Some(text))
    }

    fn element_with(rt: &rune::Runtime<App>, key: &str) -> rune::ElementInfo {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no element keyed {key}"))
    }

    /// A bare `App` carrying its own image cache, for calling `font_preview` directly.
    fn font_preview_app() -> App {
        let mut app = App::default();
        let waker: rune::Waker = std::sync::Arc::new(|| {});
        app.images = Some(rune::ImageCache::new(waker));
        app
    }

    /// The generation key `font_preview` derives from an app's cache: its address.
    fn font_preview_generation_of(app: &App) -> usize {
        app.images.as_ref().unwrap() as *const rune::ImageCache as usize
    }

    #[test]
    fn font_preview_reuses_the_cached_handle_without_rehashing() {
        reset_font_preview_cache_for_test();
        let app = font_preview_app();
        let first = font_preview(&app, FontChoice::Sans).expect("Sans previews");
        assert_eq!(font_preview_misses(), 1, "the first ask must build the handle through rgba once");
        // Repeat asks (the hover/animation rebuilds) hand back the very same handle: the
        // pixels object is the one inside the handle's shared state, so pointer equality
        // proves no new handle was built, and the miss counter proves no rehash happened.
        for _ in 0..4 {
            let again = font_preview(&app, FontChoice::Sans).expect("Sans previews");
            assert!(std::ptr::eq(first.pixels(), again.pixels()), "a repeat ask built a new handle instead of reusing the cached one");
            assert_eq!(again.id(), first.id(), "a repeat ask changed the picture");
        }
        assert_eq!(font_preview_misses(), 1, "repeat asks rehashed the bytes through ImageCache::rgba");

        // A second face misses exactly once, then is cached too.
        let mono = font_preview(&app, FontChoice::Mono).expect("Mono previews");
        assert_eq!(font_preview_misses(), 2, "a second face must build through rgba exactly once");
        assert!(!std::ptr::eq(first.pixels(), mono.pixels()), "two faces share one handle");
        let _ = font_preview(&app, FontChoice::Sans).expect("Sans previews");
        let _ = font_preview(&app, FontChoice::Mono).expect("Mono previews");
        assert_eq!(font_preview_misses(), 2, "asking again for either face missed");

        let (generation, retained) = font_preview_cache_state();
        assert_eq!(generation, Some(font_preview_generation_of(&app)), "the live generation is not this app's cache");
        assert_eq!(retained, 2, "the live generation must retain one handle per asked face");
    }

    #[test]
    fn font_preview_drops_the_previous_cache_generation() {
        reset_font_preview_cache_for_test();
        // Both apps (and caches) stay alive for the whole test: two live allocations cannot
        // share an address, so the generation switch below is deterministic and never relies
        // on allocator reuse.
        let first_app = font_preview_app();
        let first = font_preview(&first_app, FontChoice::Sans).expect("Sans previews in the first cache");
        let _ = font_preview(&first_app, FontChoice::Serif).expect("Serif previews in the first cache");
        assert_eq!(font_preview_misses(), 2, "the first cache must build each asked face once");
        let (generation, retained) = font_preview_cache_state();
        assert_eq!(generation, Some(font_preview_generation_of(&first_app)));
        assert_eq!(retained, 2, "the first generation must retain both asked faces");

        let second_app = font_preview_app();
        assert_ne!(font_preview_generation_of(&second_app), font_preview_generation_of(&first_app),
            "two live caches share an address: the generation switch would be a coin flip");
        let second = font_preview(&second_app, FontChoice::Sans).expect("Sans previews in the second cache");
        assert_eq!(font_preview_misses(), 3, "a new cache generation must build through rgba again, not reuse the dead cache's handle");
        assert!(!std::ptr::eq(first.pixels(), second.pixels()), "the second cache was handed the first cache's handle");
        let (generation, retained) = font_preview_cache_state();
        assert_eq!(generation, Some(font_preview_generation_of(&second_app)), "the live generation did not switch to the new cache");
        assert_eq!(retained, 1, "the previous generation's handles were not dropped on the switch");

        // And the new generation serves repeats itself, still without a rehash.
        let again = font_preview(&second_app, FontChoice::Sans).expect("Sans previews in the second cache");
        assert!(std::ptr::eq(second.pixels(), again.pixels()), "the new generation built a fresh handle on a repeat ask");
        assert_eq!(font_preview_misses(), 3, "a repeat ask in the new generation missed");
    }

    #[test]
    fn font_preview_is_none_without_an_image_cache() {
        let app = App::default();
        assert!(app.images.is_none(), "the fixture lost its cache-less shape");
        assert!(font_preview(&app, FontChoice::Sans).is_none(), "no cache must keep the text fallback");
    }

    /// The top-left a Start-aligned, below-side popover must land at for `trigger`, mirroring
    /// Rune's `anchor_position` (pinned revision, `runtime/anchor.rs`): the panel's left edge on
    /// the trigger's left edge (its right edge when that would overflow the window and the
    /// flipped alignment fits), 8 pt below the trigger's bottom edge (above it when below does
    /// not fit and above does), then clamped inside the 1280×940 test window with an 8 pt
    /// margin. The 8 pt gap is the one `toolbar_popover_shell` passes to `.anchored`.
    fn expected_start_anchor(trigger: [f32; 4], panel: [f32; 4]) -> (f32, f32) {
        const VIEW_W: f32 = 1280.0;
        const VIEW_H: f32 = 940.0;
        const GAP: f32 = 8.0;
        const MARGIN: f32 = 8.0;
        let (w, h) = (panel[2], panel[3]);
        let mut x = trigger[0];
        let mut y = trigger[1] + trigger[3] + GAP;
        if y + h > VIEW_H - MARGIN && trigger[1] - h - GAP >= MARGIN {
            y = trigger[1] - h - GAP;
        }
        if x + w > VIEW_W - MARGIN && trigger[0] + trigger[2] - w >= MARGIN {
            x = trigger[0] + trigger[2] - w;
        }
        x = x.clamp(MARGIN, (VIEW_W - w - MARGIN).max(MARGIN));
        y = y.max(MARGIN);
        (x, y)
    }

    /// Asserts the mounted `toolbar-popover` hangs from `trigger_key`'s own rect: left edge at
    /// the Start-aligned x and top edge 8 pt below the trigger's bottom (see
    /// `expected_start_anchor` for the flip/clamp Rune applies near the window edges). The
    /// expectation is derived from the intended trigger alone, so a typo'd anchor key (panel
    /// left unanchored in the backdrop flow), a swapped key (panel at another trigger) or the
    /// old whole-toolbar anchor all land somewhere else and fail — unlike a mere
    /// "panel below trigger" check, which the toolbar anchor also satisfies.
    fn assert_panel_anchored_below_trigger(rt: &rune::Runtime<App>, trigger_key: &str) {
        let trigger = rect_of(rt, trigger_key);
        let panel = rect_of(rt, "toolbar-popover");
        assert!(
            trigger[2] > 0.0 && trigger[3] > 0.0,
            "the {trigger_key} trigger has no size: {trigger:?}"
        );
        assert!(panel[2] > 0.0 && panel[3] > 0.0, "the popover panel has no size: {panel:?}");
        let (want_x, want_y) = expected_start_anchor(trigger, panel);
        assert!(
            (panel[0] - want_x).abs() <= 2.0,
            "the popover panel {panel:?} is not Start-aligned under its {trigger_key} trigger \
             {trigger:?}: left edge {:.1}, expected {want_x:.1}",
            panel[0]
        );
        assert!(
            (panel[1] - want_y).abs() <= 2.0,
            "the popover panel {panel:?} does not hang 8 pt below its {trigger_key} trigger \
             {trigger:?}: top edge {:.1}, expected {want_y:.1}",
            panel[1]
        );
    }

    #[test]
    fn pictograms_trigger_is_hidden_on_a_label_ticket_and_shown_on_pocket() {
        // Pocket ticket: the Pictograms trigger is offered (and Plain hides Frame as before).
        let pocket = scene(|s| {
            s.mode = Mode::Text;
            s.theme = Theme::Plain;
        });
        assert!(has_key(&pocket, "toolbar-pictograms-trigger"), "the pocket ticket lost its Pictograms trigger");
        assert!(!has_key(&pocket, "toolbar-frame-trigger"), "Frame must stay hidden on Theme::Plain");

        // Pocket printer online (or offline) carrying a Label theme: the theme alone hides
        // Pictograms; Frame is not Plain, so it stays (frames apply to every Target after render).
        let label_ticket = scene(|s| {
            s.mode = Mode::Text;
            s.set_theme(Theme::LabelName);
        });
        assert!(!label_ticket.state.on_a_label_printer(), "no Label printer is picked: the ticket alone is a label");
        assert_eq!(label_ticket.state.theme.target(), Target::Label);
        assert!(!has_key(&label_ticket, "toolbar-pictograms-trigger"), "a Label theme must hide the Pictograms trigger");
        assert!(has_key(&label_ticket, "toolbar-frame-trigger"), "a Label ticket lost its Frame trigger");
        assert!(has_key(&label_ticket, "toolbar-presets-trigger"), "the Presets trigger is missing beside the hidden Pictograms");

        // A Label printer picked: Pictograms is hidden on any theme, including Plain.
        let label_printer_plain = scene(|s| {
            s.mode = Mode::Text;
            s.theme = Theme::Plain;
            s.preferred_kind = Some(crate::protocol::Kind::Label);
        });
        assert!(label_printer_plain.state.on_a_label_printer(), "the picked Label printer must count as a label printer");
        assert!(!has_key(&label_printer_plain, "toolbar-pictograms-trigger"), "a Label printer must hide the Pictograms trigger");
        assert!(!has_key(&label_printer_plain, "toolbar-frame-trigger"), "Frame stays hidden on Theme::Plain");

        let label_printer = scene(|s| {
            s.mode = Mode::Text;
            s.set_theme(Theme::LabelName);
            s.preferred_kind = Some(crate::protocol::Kind::Label);
        });
        assert!(label_printer.state.on_a_label_printer());
        assert!(!has_key(&label_printer, "toolbar-pictograms-trigger"), "a Label printer with a Label theme shows Pictograms");
        assert!(has_key(&label_printer, "toolbar-frame-trigger"), "a Label ticket on a Label printer lost its Frame trigger");

        // And the decision itself, without building the toolbar.
        let mut app = App::default();
        assert!(pictograms_shown(&app), "a Pocket printer with Plain shows Pictograms");
        app.preferred_kind = Some(crate::protocol::Kind::Label);
        assert!(!pictograms_shown(&app), "a Label printer never shows Pictograms");
        app.preferred_kind = Some(crate::protocol::Kind::Pocket);
        app.theme = Theme::LabelName;
        assert!(!pictograms_shown(&app), "a Label theme never shows Pictograms");
    }

    #[test]
    fn text_toolbar_exposes_picker_triggers_without_inline_font_chips() {
        let rt = scene(|s| {
            s.mode = Mode::Text;
            s.theme = Theme::Plain;
        });
        assert!(has_key(&rt, "editor-toolbar"), "the editor toolbar is missing");
        assert!(has_text(&rt, "Themes"), "the closed library toggle should offer Themes");
        assert!(has_key(&rt, "toolbar-font-trigger"), "the Font trigger is missing");
        assert!(has_key(&rt, "toolbar-pictograms-trigger"), "the Pictograms trigger is missing");
        assert!(has_key(&rt, "toolbar-presets-trigger"), "the Presets trigger is missing");
        assert!(has_key(&rt, "toolbar-print-options-trigger"), "the Print options pill is missing");
        assert!(has_text(&rt, "Sans"), "the current font name is not shown");
        assert!(has_text(&rt, "Normal · ×1"), "the Print options summary is missing");
        assert!(!has_key(&rt, "toolbar-frame-trigger"), "Frame must stay hidden on Theme::Plain");
        assert!(
            !rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("font-chip-"))),
            "all fifteen font chips are still rendered inline"
        );
        // A themed ticket shows the Frame trigger and hides the plain-only typography row.
        let themed = scene(|s| {
            s.mode = Mode::Text;
            s.set_theme(Theme::Receipt);
        });
        assert!(has_key(&themed, "toolbar-frame-trigger"), "Frame trigger is missing on a themed ticket");
        assert!(has_text(&themed, "Frame"));
        assert!(!has_key(&themed, "toolbar-font-trigger"), "Font trigger must be hidden on a non-Plain theme");
        assert!(!has_key(&themed, "toolbar-size"), "plain-only Size control leaked onto a themed ticket");
    }

    #[test]
    fn clicking_font_trigger_opens_fonts_popover_with_all_fifteen_and_fallback() {
        let mut rt = scene(|s| {
            s.mode = Mode::Text;
        });
        let fallback = format!("Rendered with: {}", FontChoice::Sans.resolved_face());
        click_key(&mut rt, "toolbar-font-trigger");
        assert_eq!(rt.state.active_popover, Some(Popover::Fonts), "the Font trigger did not open Popover::Fonts");
        assert!(has_key(&rt, "toolbar-popover"), "the compact popover is not mounted");
        for choice in FontChoice::ALL {
            assert!(
                has_key(&rt, &format!("toolbar-font-option-{}", choice.id())),
                "missing font option {}",
                choice.display_name()
            );
            assert!(has_text(&rt, choice.display_name()), "font name {} not visible", choice.display_name());
        }
        assert!(has_text(&rt, &fallback), "fallback line {fallback:?} is missing");
        let at = center_of(&rt, "toolbar-font-option-mono");
        assert!(rt.contains("toolbar-font-option-mono", at.0, at.1), "the Mono option is not pickable");
        click_at(&mut rt, at);
        assert_eq!(rt.state.text_opts.font, FontChoice::Mono, "clicking a font did not select it");
        assert_eq!(rt.state.active_popover, Some(Popover::Fonts), "choosing a font keeps the popover open (stay-open-on-pick rule)");
    }

    #[test]
    fn image_mode_line_art_is_never_truncated_and_controls_work() {
        let mut rt = scene(|s| {
            s.mode = Mode::Image;
        });
        assert!(has_key(&rt, "toolbar-look"), "the Look selector is missing");
        let label = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some("Line art"))
            .expect("the Line art label is missing");
        let (needed, _) = rune::text::measure("Line art", &[], type_::LABEL, None);
        assert!(label.rect[2] > 0.0, "the Line art label has no width");
        assert!(
            label.rect[2] + 0.5 >= needed,
            "the Line art label box is {} pt wide, its text needs {needed:.1} pt (truncated)",
            label.rect[2]
        );
        let at = (label.rect[0] + label.rect[2] * 0.5, label.rect[1] + label.rect[3] * 0.5);
        click_at(&mut rt, at);
        assert_eq!(rt.state.pic_opts.dither, Dither::Threshold, "clicking Line art did not pick Threshold");
        assert!(has_key(&rt, "brightness"), "the Brightness slider is missing");
        assert!(has_key(&rt, "contrast"), "the Contrast slider is missing");
        assert!(has_key(&rt, "toolbar-ink-black"), "the Ink black option is missing");
        assert!(has_key(&rt, "toolbar-ink-white"), "the Ink white option is missing");
        assert!(has_key(&rt, "toolbar-image-more"), "the More toggle is missing");
        click_key(&mut rt, "toolbar-image-more");
        assert_eq!(rt.state.active_popover, Some(Popover::ImageMore), "More did not open Popover::ImageMore");
        assert!(has_key(&rt, "toolbar-popover"), "the Image More popover is not mounted");
    }

    #[test]
    fn image_more_popover_actions_mutate_pic_opts() {
        let mut rt = scene(|s| {
            s.mode = Mode::Image;
            s.pic_opts.brightness = 0.25;
        });
        click_key(&mut rt, "toolbar-image-more");
        assert_eq!(rt.state.active_popover, Some(Popover::ImageMore), "More did not open Popover::ImageMore");
        assert!(has_key(&rt, "toolbar-popover"), "the Image More popover is not mounted");
        assert!(has_text(&rt, "SPACE BEFORE"), "the Space before section is missing");
        assert!(has_key(&rt, "toolbar-image-rotate"), "Rotate is missing");
        assert!(has_key(&rt, "toolbar-image-flip"), "Flip is missing");
        assert!(has_key(&rt, "toolbar-image-reset"), "Reset is missing");
        assert!(!has_key(&rt, "crop_x"), "the Crop X slider showed before any crop was chosen");
        // The panel hangs from its own More trigger — Start-aligned to the trigger's left edge,
        // 8 pt below the trigger's bottom edge — not from the whole toolbar. A plain "below the
        // trigger" check also passes under the old `editor-toolbar` anchor (the panel then sits
        // 8 pt below the toolbar, at its left edge), so pin both coordinates to the trigger and
        // keep the panel away from the toolbar's left edge.
        assert_panel_anchored_below_trigger(&rt, "toolbar-image-more");
        let panel = rect_of(&rt, "toolbar-popover");
        let toolbar = rect_of(&rt, "editor-toolbar");
        assert!(
            (panel[0] - toolbar[0]).abs() > 2.0,
            "the Image More panel {panel:?} sits at the toolbar's left edge {toolbar:?}, \
             as the old editor-toolbar anchor left it"
        );

        click_key(&mut rt, "toolbar-image-rotate");
        assert_eq!(rt.state.pic_opts.rotate, 1, "Rotate did not turn the picture a quarter turn");
        click_key(&mut rt, "toolbar-image-rotate");
        assert_eq!(rt.state.pic_opts.rotate, 2, "Rotate did not turn the picture again");

        click_key(&mut rt, "toolbar-image-flip");
        assert!(rt.state.pic_opts.flip_h, "Flip did not mirror the picture");

        click_key(&mut rt, "toolbar-image-space-before-plus");
        assert_eq!(rt.state.pic_opts.space_before, 1, "the + stepper did not add 1 mm of space before");
        assert!(has_text(&rt, "1 mm"), "the space-before value did not follow the stepper");
        click_key(&mut rt, "toolbar-image-space-before-minus");
        assert_eq!(rt.state.pic_opts.space_before, 0, "the − stepper did not take the space back off");
        // The 10 mm preset, picked through the segmented control's own segment.
        let group = element_with(&rt, "toolbar-image-space-before-presets");
        let prefix = format!("{}/", group.path);
        let seg = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.path.starts_with(&prefix) && e.key.as_deref() == Some("segment2"))
            .expect("no 10 mm preset segment in the Space before control");
        assert_eq!(seg.label.as_deref(), Some("10"));
        click_at(&mut rt, (seg.rect[0] + seg.rect[2] * 0.5, seg.rect[1] + seg.rect[3] * 0.5));
        assert_eq!(rt.state.pic_opts.space_before, 10, "the 10 mm preset did not set the space before");
        assert!(has_text(&rt, "10 mm"), "the space-before value did not follow the preset");

        // The label-crop switch brings its window and the Crop X/Y sliders with it.
        click_role_label(&mut rt, "switch", "Label 30×14");
        let crop = rt.state.pic_opts.crop.expect("the Label 30×14 switch did not set a crop window");
        assert!((crop.aspect - 30.0 / 14.0).abs() < 0.001, "the crop window is {}:1, not 30:14", crop.aspect);
        assert_eq!((crop.x, crop.y), (0.5, 0.5), "the crop window does not start centred");
        assert!(has_key(&rt, "crop_x"), "the Crop X slider is missing once a crop is set");
        assert!(has_key(&rt, "crop_y"), "the Crop Y slider is missing once a crop is set");

        // Pressing near the right-hand end of a crop track moves that axis near its far edge.
        let track = rect_of(&rt, "crop_x");
        click_at(&mut rt, (track[0] + track[2] - 4.0, track[1] + track[3] * 0.5));
        let crop = rt.state.pic_opts.crop.expect("the Crop X slider lost the crop window");
        assert!(crop.x > 0.8, "the Crop X slider did not move the window right: x = {}", crop.x);
        let track = rect_of(&rt, "crop_y");
        click_at(&mut rt, (track[0] + track[2] - 4.0, track[1] + track[3] * 0.5));
        let crop = rt.state.pic_opts.crop.expect("the Crop Y slider lost the crop window");
        assert!(crop.y > 0.8, "the Crop Y slider did not move the window down: y = {}", crop.y);

        // Reset starts the picture options over, crop sliders included.
        click_key(&mut rt, "toolbar-image-reset");
        assert_eq!(rt.state.pic_opts, PictureOpts::default(), "Reset did not restore the default picture options");
        assert!(!has_key(&rt, "crop_x"), "the Crop X slider stayed after Reset cleared the crop");
        assert_eq!(rt.state.active_popover, Some(Popover::ImageMore), "Reset closed the popover it lives in");
    }

    #[test]
    fn image_more_popover_on_a_label_printer_hides_space_and_crop_switch_and_shows_the_hint() {
        let rt = scene(|s| {
            s.mode = Mode::Image;
            s.preferred_kind = Some(crate::protocol::Kind::Label);
            s.pic_opts.crop = Some(Crop::centered(30.0 / 14.0));
            s.active_popover = Some(Popover::ImageMore);
        });
        assert!(has_key(&rt, "toolbar-popover"), "the Image More popover is not mounted on a label printer");
        assert!(has_key(&rt, "toolbar-image-rotate"), "Rotate is missing on a label printer");
        assert!(has_key(&rt, "toolbar-image-flip"), "Flip is missing on a label printer");
        assert!(has_key(&rt, "toolbar-image-reset"), "Reset is missing on a label printer");
        for key in ["toolbar-image-space-before", "toolbar-image-space-before-minus", "toolbar-image-space-before-value", "toolbar-image-space-before-plus", "toolbar-image-space-before-presets"] {
            assert!(!has_key(&rt, key), "{key} must stay hidden on a label printer");
        }
        assert!(!has_text(&rt, "SPACE BEFORE"), "Space before is offered on a label printer");
        assert!(
            !rt.elements().into_iter().any(|e| !e.exiting && e.role == "switch" && e.label.as_deref() == Some("Label 30×14")),
            "the Label 30×14 crop switch is offered on a label printer"
        );
        // A crop that is already set keeps its position sliders; the placement is by dragging.
        assert!(has_key(&rt, "crop_x"), "the Crop X slider vanished with a crop set on a label printer");
        assert!(has_key(&rt, "crop_y"), "the Crop Y slider vanished with a crop set on a label printer");
        assert!(has_text(&rt, "Drag the picture on the paper to place it"), "the label placement hint is missing");
    }

    #[test]
    fn image_toolbar_controls_share_one_row_at_1280() {
        let rt = scene(|s| {
            s.mode = Mode::Image;
            s.drawer_open = false;
        });
        let mut centers: Vec<(f32, f32, f32)> = Vec::new();
        for key in ["toolbar-look", "brightness", "contrast", "toolbar-ink-black", "toolbar-image-more"] {
            let r = rect_of(&rt, key);
            centers.push((r[1] + r[3] * 0.5, r[0], r[2]));
        }
        let lo = centers.iter().map(|c| c.0).fold(f32::INFINITY, f32::min);
        let hi = centers.iter().map(|c| c.0).fold(f32::NEG_INFINITY, f32::max);
        assert!(
            hi - lo <= 12.0,
            "the Image toolbar controls are not on one row at 1280 px (centre Ys {centers:?}, spread {:.1} pt)",
            hi - lo
        );
        let bar = rect_of(&rt, "editor-toolbar");
        assert!(bar[3] <= 64.0, "the Image toolbar stacks vertically at 1280 px ({} pt tall: {bar:?})", bar[3]);
    }

    #[test]
    fn print_opts_popover_anchors_right_under_its_trigger_with_one_scrim() {
        let mut rt = scene(|s| {
            s.density = 1;
            s.copies = 1;
        });
        click_key(&mut rt, "toolbar-print-options-trigger");
        assert_eq!(rt.state.active_popover, Some(Popover::PrintOpts), "the pill did not open PrintOpts");
        let trigger = rect_of(&rt, "toolbar-print-options-trigger");
        let panel = rect_of(&rt, "toolbar-popover");
        let trigger_right = trigger[0] + trigger[2];
        let panel_right = panel[0] + panel[2];
        assert!(
            (panel_right - trigger_right).abs() <= 2.0,
            "the Print options panel {panel:?} is not right-aligned under its trigger {trigger:?}"
        );
        let gap = panel[1] - (trigger[1] + trigger[3]);
        assert!(
            (gap - 8.0).abs() <= 2.0,
            "the Print options panel {panel:?} does not hang 8 pt below its trigger {trigger:?} (gap {gap:.1})"
        );
        // Exactly one backdrop scrim is mounted, and the panel rides inside its layer.
        let layers = rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref() == Some("popover-layer")).count();
        assert_eq!(layers, 1, "expected one popover layer, got {layers}");
        let scrims = rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref() == Some("popover-backdrop")).count();
        assert_eq!(scrims, 1, "expected one popover-backdrop scrim, got {scrims}");
        let stale = rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref() == Some("toolbar-popover-backdrop")).count();
        assert_eq!(stale, 0, "the toolbar shell still mounts its own scrim ({stale})");
        let layer_path = element_with(&rt, "popover-layer").path;
        let panel_path = element_with(&rt, "toolbar-popover").path;
        assert!(panel_path.starts_with(&layer_path), "the panel {panel_path:?} is not inside its layer {layer_path:?}");
    }

    #[test]
    fn start_popovers_anchor_below_their_own_triggers() {
        // Fonts, Pictograms and Presets coexist on a Plain ticket. Their triggers sit at
        // distinct x positions, so a swapped or typo'd anchor key in `toolbar_popover` moves
        // the panel and fails the exact Start/below-8pt assertions — a click-by-centre test
        // alone would still pass with an unanchored panel. Frames only exists on a themed
        // ticket (where Font is hidden), so it gets its own scene.
        let plain = scene(|s| {
            s.mode = Mode::Text;
            s.theme = Theme::Plain;
        });
        let font = rect_of(&plain, "toolbar-font-trigger");
        let pictos = rect_of(&plain, "toolbar-pictograms-trigger");
        let presets = rect_of(&plain, "toolbar-presets-trigger");
        for (a_name, a, b_name, b) in [
            ("toolbar-font-trigger", font, "toolbar-pictograms-trigger", pictos),
            ("toolbar-pictograms-trigger", pictos, "toolbar-presets-trigger", presets),
            ("toolbar-font-trigger", font, "toolbar-presets-trigger", presets),
        ] {
            assert!(
                (a[0] - b[0]).abs() > 8.0,
                "{a_name} {a:?} and {b_name} {b:?} share a left edge, so swapping their anchor keys would go unnoticed"
            );
        }

        let mut rt = scene(|s| {
            s.mode = Mode::Text;
            s.theme = Theme::Plain;
        });
        click_key(&mut rt, "toolbar-font-trigger");
        assert_eq!(rt.state.active_popover, Some(Popover::Fonts), "the Font trigger did not open Popover::Fonts");
        assert!(has_key(&rt, "toolbar-popover"), "the Fonts popover is not mounted");
        assert_panel_anchored_below_trigger(&rt, "toolbar-font-trigger");

        let mut rt = scene(|s| {
            s.mode = Mode::Text;
            s.set_theme(Theme::Receipt);
        });
        click_key(&mut rt, "toolbar-frame-trigger");
        assert_eq!(rt.state.active_popover, Some(Popover::Frames), "the Frame trigger did not open Popover::Frames");
        assert!(has_key(&rt, "toolbar-popover"), "the Frames popover is not mounted");
        assert_panel_anchored_below_trigger(&rt, "toolbar-frame-trigger");

        let mut rt = scene(|s| {
            s.mode = Mode::Text;
            s.theme = Theme::Plain;
        });
        click_key(&mut rt, "toolbar-pictograms-trigger");
        assert_eq!(rt.state.active_popover, Some(Popover::Pictograms), "the Pictograms trigger did not open Popover::Pictograms");
        assert!(has_key(&rt, "toolbar-popover"), "the Pictograms popover is not mounted");
        assert_panel_anchored_below_trigger(&rt, "toolbar-pictograms-trigger");

        let mut rt = scene(|s| {
            s.mode = Mode::Text;
            s.theme = Theme::Plain;
        });
        click_key(&mut rt, "toolbar-presets-trigger");
        assert_eq!(rt.state.active_popover, Some(Popover::Presets), "the Presets trigger did not open Popover::Presets");
        assert!(has_key(&rt, "toolbar-popover"), "the Presets popover is not mounted");
        assert!(has_key(&rt, "toolbar-preset-name"), "the Presets popover body is not mounted");
        assert_panel_anchored_below_trigger(&rt, "toolbar-presets-trigger");
    }

    #[test]
    fn print_opts_popover_updates_density_and_copies() {
        let mut rt = scene(|s| {
            s.density = 1;
            s.copies = 1;
            s.info.model = Some("A2Y".into());
            s.info.firmware = Some("V1.06LY".into());
            s.battery = Some(82);
        });
        assert!(has_text(&rt, "Normal · ×1"), "the summary pill should read Normal · ×1");
        click_key(&mut rt, "toolbar-print-options-trigger");
        assert_eq!(rt.state.active_popover, Some(Popover::PrintOpts), "the pill did not open PrintOpts");
        for name in ["Light", "Normal", "Dark"] {
            assert!(has_text(&rt, name), "density label {name} is missing");
        }
        let group = element_with(&rt, "toolbar-density");
        let prefix = format!("{}/", group.path);
        let seg = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.path.starts_with(&prefix) && e.key.as_deref() == Some("segment2"))
            .expect("no Dark segment in the Density control");
        assert_eq!(seg.label.as_deref(), Some("Dark"));
        let at = (seg.rect[0] + seg.rect[2] * 0.5, seg.rect[1] + seg.rect[3] * 0.5);
        click_at(&mut rt, at);
        assert_eq!(rt.state.density, 2, "clicking Dark did not update density");
        for _ in 0..2 {
            click_key(&mut rt, "toolbar-copies-plus");
        }
        assert_eq!(rt.state.copies, 3, "the + key did not increment copies");
        assert!(has_text(&rt, "×3"), "the copies value did not update");
        for _ in 0..10 {
            click_key(&mut rt, "toolbar-copies-plus");
        }
        assert_eq!(rt.state.copies, 5, "copies must clamp at 5");
        click_key(&mut rt, "toolbar-copies-minus");
        assert_eq!(rt.state.copies, 4);
        assert!(has_text(&rt, "Dark · ×4"), "the Print options summary did not follow");
        assert!(has_text(&rt, "Model: A2Y"), "model hardware info missing");
        assert!(has_text(&rt, "Firmware: V1.06LY"), "firmware hardware info missing");
        assert!(has_text(&rt, "Battery: 82%"), "battery hardware info missing");
    }

    #[test]
    fn print_opts_hides_copies_and_space_on_a_label_printer() {
        let rt = scene(|s| {
            s.preferred_kind = Some(crate::protocol::Kind::Label);
            s.active_popover = Some(Popover::PrintOpts);
            s.density = 1;
        });
        assert!(has_key(&rt, "toolbar-popover"));
        assert!(has_key(&rt, "toolbar-density"));
        assert!(!has_key(&rt, "toolbar-copies-plus"), "copies must be hidden on a label printer");
        assert!(!has_key(&rt, "toolbar-copies-minus"));
        assert!(!has_key(&rt, "toolbar-space-plus"), "Space after must be hidden on a label printer");
        assert!(has_text(&rt, "Normal · label"), "the label summary should name the density only");
    }

    #[test]
    fn frames_popover_lists_five_pills_and_reclick_clears() {
        let mut rt = scene(|s| {
            s.mode = Mode::Text;
            s.set_theme(Theme::Receipt);
        });
        click_key(&mut rt, "toolbar-frame-trigger");
        assert_eq!(rt.state.active_popover, Some(Popover::Frames));
        for id in FrameId::ALL {
            assert!(has_key(&rt, &format!("toolbar-frame-option-{}", id.id())), "frame pill {} missing", id.label());
            assert!(has_text(&rt, id.label()), "frame label {} is not visible", id.label());
        }
        click_key(&mut rt, "toolbar-frame-option-corners");
        assert_eq!(rt.state.frame, Some(FrameId::Corners));
        click_key(&mut rt, "toolbar-frame-option-corners");
        assert_eq!(rt.state.frame, None, "re-clicking the chosen frame must clear it");
    }

    #[test]
    fn pictograms_popover_lists_42_icons_and_clear_removes_placements() {
        let mut rt = scene(|s| {
            s.mode = Mode::Text;
        });
        click_key(&mut rt, "toolbar-pictograms-trigger");
        assert_eq!(rt.state.active_popover, Some(Popover::Pictograms));
        let icons: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| {
                !e.exiting
                    && e.role == "button"
                    && e.key.as_deref().is_some_and(|k| k.starts_with("toolbar-pictogram-"))
            })
            .collect();
        assert_eq!(icons.len(), 42, "expected the 42 vendored pictograms, got {}", icons.len());
        click_key(&mut rt, "toolbar-pictogram-airplane-fill");
        assert_eq!(rt.state.placements.len(), 1, "clicking a pictogram did not add a placement");
        assert_eq!(rt.state.placements[0].name, "airplane-fill");
        click_key(&mut rt, "toolbar-pictograms-clear");
        assert!(rt.state.placements.is_empty(), "None / Clear did not remove the placements");
        assert!(rt.state.icon.is_empty());
    }

    #[test]
    fn tweet_theme_exposes_avatar_controls_plain_and_receipt_do_not() {
        let mut rt = scene(|s| {
            s.mode = Mode::Text;
            s.set_theme(Theme::Tweet);
            s.edit_for("avatar").replace_text(r"C:\pics\me.png");
        });
        assert!(has_key(&rt, "toolbar-avatar"), "the avatar picker is missing on the Tweet theme");
        assert!(has_key(&rt, "toolbar-avatar-pick"), "the avatar choose pill is missing");
        assert!(has_key(&rt, "toolbar-avatar-clear"), "the avatar clear pill is missing");
        assert_eq!(
            element_with(&rt, "toolbar-avatar-pick").label.as_deref(),
            Some("Profile picture: choose a profile picture"),
            "the avatar pill's accessible name should say what it chooses"
        );
        assert!(has_text(&rt, "Change\u{2026}"), "a set avatar should offer to change it");
        assert!(has_text(&rt, "me.png"), "the chosen file's name should be shown");
        assert!(has_text(&rt, "Clear"), "the clear pill label is missing");
        // The choose pill itself is not pressed here: it opens a native file dialog, which a
        // headless test must never spawn. Its presence, key and accessible name are pinned
        // above; the clear pill is pressed for real and must empty the avatar field.
        click_key(&mut rt, "toolbar-avatar-clear");
        assert_eq!(
            rt.state.theme_edits.get("avatar").map(|e| e.display().0),
            Some(String::new()),
            "Clear did not empty the avatar field"
        );
        assert!(has_text(&rt, "Avatar\u{2026}"), "a cleared avatar should offer to choose one");
        assert!(has_text(&rt, "a ring with the initials"), "a cleared avatar should name the fallback drawing");

        let plain = scene(|s| {
            s.mode = Mode::Text;
            s.theme = Theme::Plain;
        });
        for key in ["toolbar-avatar", "toolbar-avatar-pick", "toolbar-avatar-clear"] {
            assert!(!has_key(&plain, key), "{key} must stay hidden on Theme::Plain");
        }
        let receipt = scene(|s| {
            s.mode = Mode::Text;
            s.set_theme(Theme::Receipt);
        });
        for key in ["toolbar-avatar", "toolbar-avatar-pick", "toolbar-avatar-clear"] {
            assert!(!has_key(&receipt, key), "{key} must stay hidden on Theme::Receipt");
        }
    }

    #[test]
    fn pictograms_popover_placed_chips_remove_only_that_placement() {
        let mut rt = scene(|s| {
            s.mode = Mode::Text;
            s.add_icon("airplane-fill");
            s.add_icon("heart-fill");
        });
        click_key(&mut rt, "toolbar-pictograms-trigger");
        assert_eq!(rt.state.active_popover, Some(Popover::Pictograms));
        assert_eq!(rt.state.placements.len(), 2, "the scene should start with two placements");
        for key in ["placed-icon-0", "placed-icon-1", "placed-icon-close-0", "placed-icon-close-1"] {
            assert!(has_key(&rt, key), "placed pictogram chip {key} is missing");
        }
        let chip_top = rect_of(&rt, "placed-icon-close-0")[1];
        let clear_top = rect_of(&rt, "toolbar-pictograms-clear")[1];
        assert!(
            chip_top < clear_top,
            "the placed chips ({chip_top:.1}) should sit above None / Clear ({clear_top:.1}) at the top of the popover"
        );
        click_key(&mut rt, "placed-icon-close-0");
        assert_eq!(rt.state.placements.len(), 1, "the cross did not remove a placement");
        assert_eq!(rt.state.placements[0].name, "heart-fill", "only the first placement should be gone");
        assert!(has_key(&rt, "placed-icon-close-0"), "the surviving chip should be reindexed to 0");
        assert!(!has_key(&rt, "placed-icon-close-1"), "the removed chip's cross should be gone");
        assert_eq!(rt.state.active_popover, Some(Popover::Pictograms), "removing a placement closed the popover");
    }

    static PRESET_UI_FILE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    #[test]
    fn presets_popover_saves_lists_and_applies() {
        let n = PRESET_UI_FILE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let file = std::env::temp_dir().join(format!("tronic-toolbar-preset-{}-{}.txt", std::process::id(), n));
        let mut rt = scene(|s| {
            s.preset_file = Some(file.clone());
            s.presets.clear();
            s.mode = Mode::Text;
            s.preset_name = rune::TextEdit::new("pin");
            s.text = rune::TextEdit::new("hello");
        });
        click_key(&mut rt, "toolbar-presets-trigger");
        assert_eq!(rt.state.active_popover, Some(Popover::Presets));
        assert!(has_key(&rt, "toolbar-preset-name"));
        click_key(&mut rt, "toolbar-preset-save");
        assert_eq!(rt.state.presets().len(), 1, "Save did not store the preset");
        assert_eq!(rt.state.presets()[0].name, "pin");
        assert!(has_key(&rt, "toolbar-preset-pin"), "the saved preset row is missing");
        rt.state.text = rune::TextEdit::new("changed");
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        click_key(&mut rt, "toolbar-preset-pin");
        assert_eq!(rt.state.text.display().0, "hello", "applying the preset did not restore the body");
        click_key(&mut rt, "toolbar-preset-del-pin");
        assert!(rt.state.presets().is_empty(), "the delete cross did not remove the preset");
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn toolbar_popovers_stay_inside_the_window_at_two_sizes() {
        // A dozen saved presets, so the Presets list really overflows its cap and scrolls,
        // and two pinned pictograms, so the Pictograms placed-strip branch (grid cap 72 pt)
        // is the one under test, not only the empty-placements one.
        let seed = |s: &mut App| {
            let n = PRESET_UI_FILE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let file = std::env::temp_dir().join(format!("tronic-toolbar-preset-h-{}-{}.txt", std::process::id(), n));
            s.preset_file = Some(file);
            s.mode = Mode::Text;
            s.theme = Theme::Plain;
            s.text = rune::TextEdit::new("hello");
            for i in 0..12 {
                s.save_preset(&format!("p{i}"));
            }
            s.add_icon("heart-fill");
            s.add_icon("star-fill");
        };
        for (w, h) in [(1280.0, 940.0), (960.0, 720.0)] {
            let mut rt = scene_at(w, h, seed);
            // Always show scroll bars: the thumb assertions below then measure a drawn
            // thumb, not an automatic-overlay one the headless runtime may keep hidden.
            rt.set_system_scroll_bars(rune::ScrollBars::Always);
            let inside = |rt: &rune::Runtime<App>, what: &str| {
                let p = rect_of(rt, "toolbar-popover");
                assert!(p[3] > 0.0 && p[3] <= POPOVER_PANEL_MAX_H + 0.5, "{w}x{h} {what}: panel {p:?} taller than the panel cap");
                assert!(
                    p[0] >= -0.5 && p[1] >= -0.5 && p[0] + p[2] <= w + 0.5 && p[1] + p[3] <= h + 0.5,
                    "{w}x{h} {what}: panel {p:?} leaves the window"
                );
            };

            click_key(&mut rt, "toolbar-font-trigger");
            inside(&rt, "Fonts");
            let fonts = rect_of(&rt, "toolbar-font-scroll");
            assert!(fonts[3] > 0.0 && fonts[3] <= POPOVER_BODY_MAX_H + 0.5, "{w}x{h} Fonts body {} pt over the body cap", fonts[3]);
            // The grid really overflows its viewport (the last row sits below the foot) and
            // a scroll thumb is drawn as a fraction of it: dropping `.scroll` or
            // `.scroll_bar` from the wrapper would fail one of these.
            let last_font = rect_of(&rt, &format!("toolbar-font-option-{}", FontChoice::ALL[FontChoice::ALL.len() - 1].id()));
            assert!(last_font[1] + last_font[3] > fonts[1] + fonts[3] + 1.0, "{w}x{h} Fonts: last font {last_font:?} inside the viewport — nothing to scroll");
            assert!(has_key(&rt, "scroll-bar") && has_key(&rt, "thumb"), "{w}x{h} Fonts: no scroll bar mounted");
            let thumb = rect_of(&rt, "thumb");
            assert!(thumb[3] > 0.0 && thumb[3] < fonts[3], "{w}x{h} Fonts: thumb {} pt is not a fraction of the {} pt viewport", thumb[3], fonts[3]);
            click_key(&mut rt, "toolbar-popover-close");
            assert_eq!(rt.state.active_popover, None, "the close cross did not close Fonts");

            click_key(&mut rt, "toolbar-pictograms-trigger");
            inside(&rt, "Pictograms");
            let icons = rect_of(&rt, "toolbar-icons-scroll");
            assert!((icons[3] - 150.0).abs() <= 1.0, "{w}x{h} Pictograms block {} pt, expected its 150 pt cap", icons[3]);
            // The seed pinned two pictograms: the placed strip takes 30 pt + its gaps, so
            // the grid viewport caps at 72 pt — and still overflows inside it.
            let grid = rect_of(&rt, "toolbar-icons-grid-scroll");
            assert!(grid[3] > 0.0 && grid[3] <= 72.5, "{w}x{h} Pictograms grid {} pt, expected the placed-strip branch cap 72", grid[3]);
            let last_icon_name = render::svg::ICONS[render::svg::ICONS.len() - 1].0;
            let last_chip = rect_of(&rt, &format!("toolbar-pictogram-{last_icon_name}"));
            assert!(last_chip[1] + last_chip[3] > grid[1] + grid[3] + 1.0, "{w}x{h} Pictograms: last chip {last_chip:?} inside the grid viewport — nothing to scroll");
            click_key(&mut rt, "toolbar-popover-close");

            click_key(&mut rt, "toolbar-presets-trigger");
            inside(&rt, "Presets");
            let list = rect_of(&rt, "toolbar-preset-scroll");
            assert!(list[3] > 0.0 && list[3] <= PRESET_LIST_MAX_H + 0.5, "{w}x{h} Presets list {} pt over its cap", list[3]);
            let last_row = rect_of(&rt, "toolbar-preset-p11");
            assert!(last_row[1] + last_row[3] > list[1] + list[3] + 1.0, "{w}x{h} Presets: last row {last_row:?} inside the list viewport — nothing to scroll");
            let thumb = rect_of(&rt, "thumb");
            assert!(thumb[3] > 0.0 && thumb[3] < list[3], "{w}x{h} Presets: thumb {} pt is not a fraction of the {} pt viewport", thumb[3], list[3]);
            click_key(&mut rt, "toolbar-popover-close");

            click_key(&mut rt, "toolbar-print-options-trigger");
            inside(&rt, "Print options");
            let print = rect_of(&rt, "toolbar-print-scroll");
            assert!(print[3] > 0.0 && print[3] <= POPOVER_BODY_MAX_H + 0.5, "{w}x{h} Print options body {} pt over the body cap", print[3]);
            assert!(has_key(&rt, "scroll-bar") && has_key(&rt, "thumb"), "{w}x{h} Print options: no scroll bar mounted on its wrapper");
            click_key(&mut rt, "toolbar-popover-close");
            assert_eq!(rt.state.active_popover, None, "the close cross did not close Print options");

            if let Some(file) = &rt.state.preset_file {
                let _ = std::fs::remove_file(file);
            }
        }
    }

    #[test]
    fn toolbar_popovers_fit_the_minimum_window_height_with_the_update_banner() {
        // The app's minimum window height (640 pt) with the update banner pushing the
        // toolbar down: every panel must still end inside the window. This is the case a
        // static max-height alone fails — 216 pt of chrome + a 440 pt panel runs past 632.
        let mut rt = scene_at(1280.0, 640.0, |s| {
            s.mode = Mode::Text;
            s.theme = Theme::Plain;
            s.update = Some(crate::update::Update { version: "9.9.9".into(), url: "https://example.invalid/release".into() });
        });
        settle(&mut rt);
        for (trigger, what) in [
            ("toolbar-font-trigger", "Fonts"),
            ("toolbar-pictograms-trigger", "Pictograms"),
            ("toolbar-presets-trigger", "Presets"),
            ("toolbar-print-options-trigger", "Print options"),
        ] {
            click_key(&mut rt, trigger);
            let p = rect_of(&rt, "toolbar-popover");
            assert!(p[1] >= -0.5 && p[1] + p[3] <= 640.5, "{what}: panel {p:?} leaves the 640 pt window");
            assert!(p[3] <= POPOVER_PANEL_MAX_H + 0.5, "{what}: panel {p:?} over the panel cap");
            click_key(&mut rt, "toolbar-popover-close");
            assert_eq!(rt.state.active_popover, None, "{what}: the close cross did not close it");
        }
        assert!(rt.state.update.is_some(), "the banner was dismissed by the popover clicks");
    }

    #[test]
    fn a_bounded_popover_shrinks_its_scroll_viewport_instead_of_clipping() {
        // Shorter than the app's minimum, on purpose: the room below the trigger is smaller
        // than the Fonts panel, so `anchored_fit` must bound the panel to the window and the
        // font viewport must shrink inside it (not paint past its foot) while still
        // overflowing — the `.shrink()`/`.min_h(0.0)` chain is what that asserts.
        let mut rt = scene_at(1280.0, 480.0, |s| {
            s.mode = Mode::Text;
            s.theme = Theme::Plain;
            s.update = Some(crate::update::Update { version: "9.9.9".into(), url: "https://example.invalid/release".into() });
        });
        settle(&mut rt);
        click_key(&mut rt, "toolbar-font-trigger");
        let panel = rect_of(&rt, "toolbar-popover");
        let viewport = rect_of(&rt, "toolbar-font-scroll");
        assert!(panel[1] >= -0.5 && panel[1] + panel[3] <= 480.5, "bounded Fonts panel {panel:?} leaves the 480 pt window");
        assert!(
            viewport[1] + viewport[3] <= panel[1] + panel[3] + 0.5,
            "font viewport {viewport:?} paints past the bounded panel {panel:?} — the shrink chain is missing"
        );
        assert!(
            viewport[3] < POPOVER_BODY_MAX_H - 1.0,
            "font viewport {} pt was not shrunk by the bound (body cap {POPOVER_BODY_MAX_H})",
            viewport[3]
        );
        let last_font = rect_of(&rt, &format!("toolbar-font-option-{}", FontChoice::ALL[FontChoice::ALL.len() - 1].id()));
        assert!(
            last_font[1] + last_font[3] > viewport[1] + viewport[3] + 1.0,
            "last font {last_font:?} inside the shrunk viewport — the bounded popover no longer scrolls"
        );
    }

    #[test]
    fn picking_keeps_every_toolbar_popover_open() {
        // The stay-open-on-pick rule (see `toolbar_popover_shell`): Fonts used to be the one
        // popover that closed on pick; pictograms, frames, presets and print options already
        // stayed open for their multi-pick flows, and Fonts now matches them.
        let mut rt = scene(|s| {
            s.mode = Mode::Text;
            s.theme = Theme::Plain;
        });
        click_key(&mut rt, "toolbar-font-trigger");
        click_key(&mut rt, "toolbar-font-option-mono");
        assert_eq!(rt.state.text_opts.font, FontChoice::Mono, "the font pick did not land");
        assert_eq!(rt.state.active_popover, Some(Popover::Fonts), "a font pick closed the popover");
        click_key(&mut rt, "toolbar-popover-close");
        assert_eq!(rt.state.active_popover, None, "the cross still closes Fonts");

        let n = PRESET_UI_FILE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let file = std::env::temp_dir().join(format!("tronic-toolbar-preset-d-{}-{}.txt", std::process::id(), n));
        let mut rt = scene(|s| {
            s.preset_file = Some(file.clone());
            s.presets.clear();
            s.mode = Mode::Text;
            s.preset_name = rune::TextEdit::new("pin");
            s.text = rune::TextEdit::new("hello");
        });
        click_key(&mut rt, "toolbar-presets-trigger");
        click_key(&mut rt, "toolbar-preset-save");
        assert_eq!(rt.state.presets().len(), 1, "Save did not store the preset");
        rt.state.text = rune::TextEdit::new("changed");
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        click_key(&mut rt, "toolbar-preset-pin");
        assert_eq!(rt.state.text.display().0, "hello", "applying the preset did not restore the body");
        assert_eq!(rt.state.active_popover, Some(Popover::Presets), "applying a preset closed the popover");
        click_key(&mut rt, "toolbar-popover-close");
        assert_eq!(rt.state.active_popover, None, "the cross still closes Presets");
        let _ = std::fs::remove_file(&file);

        // Frames: a pill pick, and re-clicking it to clear, both keep the popover open.
        let mut rt = scene(|s| {
            s.mode = Mode::Text;
            s.set_theme(Theme::Receipt);
        });
        click_key(&mut rt, "toolbar-frame-trigger");
        click_key(&mut rt, "toolbar-frame-option-corners");
        assert_eq!(rt.state.frame, Some(FrameId::Corners), "the frame pick did not land");
        assert_eq!(rt.state.active_popover, Some(Popover::Frames), "a frame pick closed the popover");
        click_key(&mut rt, "toolbar-frame-option-corners");
        assert_eq!(rt.state.frame, None, "re-clicking the chosen frame did not clear it");
        assert_eq!(rt.state.active_popover, Some(Popover::Frames), "clearing the frame closed the popover");

        // Pictograms: pinning a tile keeps the popover open for the next pin.
        let mut rt = scene(|s| {
            s.mode = Mode::Text;
        });
        click_key(&mut rt, "toolbar-pictograms-trigger");
        click_key(&mut rt, "toolbar-pictogram-airplane-fill");
        assert_eq!(rt.state.placements.len(), 1, "the pictogram pick did not pin");
        assert_eq!(rt.state.active_popover, Some(Popover::Pictograms), "a pictogram pick closed the popover");

        // Print options: a density pick and a copies step both keep it open.
        let mut rt = scene(|s| {
            s.density = 1;
            s.copies = 1;
        });
        click_key(&mut rt, "toolbar-print-options-trigger");
        let group = element_with(&rt, "toolbar-density");
        let prefix = format!("{}/", group.path);
        let seg = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.path.starts_with(&prefix) && e.key.as_deref() == Some("segment2"))
            .expect("no Dark segment in the Density control");
        click_at(&mut rt, (seg.rect[0] + seg.rect[2] * 0.5, seg.rect[1] + seg.rect[3] * 0.5));
        assert_eq!(rt.state.density, 2, "the density pick did not land");
        assert_eq!(rt.state.active_popover, Some(Popover::PrintOpts), "a density pick closed the popover");
        click_key(&mut rt, "toolbar-copies-plus");
        assert_eq!(rt.state.copies, 2, "the copies step did not land");
        assert_eq!(rt.state.active_popover, Some(Popover::PrintOpts), "a copies step closed the popover");

        // Image More: an action press keeps it open.
        let mut rt = scene(|s| {
            s.mode = Mode::Image;
        });
        click_key(&mut rt, "toolbar-image-more");
        click_key(&mut rt, "toolbar-image-rotate");
        assert_eq!(rt.state.pic_opts.rotate, 1, "Rotate did not land");
        assert_eq!(rt.state.active_popover, Some(Popover::ImageMore), "Rotate closed the popover");
    }

    #[test]
    fn a_failed_preset_save_shows_its_error_inside_the_popover() {
        let n = PRESET_UI_FILE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let file = std::env::temp_dir().join(format!("tronic-toolbar-preset-e-{}-{}.txt", std::process::id(), n));
        let mut rt = scene(|s| {
            s.preset_file = Some(file.clone());
            s.presets.clear();
            s.mode = Mode::Text;
            s.preset_name = rune::TextEdit::new("");
        });
        click_key(&mut rt, "toolbar-presets-trigger");
        assert!(!has_key(&rt, "toolbar-presets-error"), "an error line showed before any failed save");

        click_key(&mut rt, "toolbar-preset-save");
        assert!(rt.state.presets().is_empty(), "an unnamed save stored something");
        assert_eq!(rt.state.error.as_deref(), Some("Give the preset a name first."), "the refusal is still reported on the app");
        assert!(has_key(&rt, "toolbar-presets-error"), "the popover shows no inline error");
        assert!(has_text(&rt, "Give the preset a name first."), "the inline error text is missing");
        let err = rect_of(&rt, "toolbar-presets-error");
        let panel = rect_of(&rt, "toolbar-popover");
        assert!(
            err[0] >= panel[0] && err[1] >= panel[1] && err[0] + err[2] <= panel[0] + panel[2] + 0.5 && err[1] + err[3] <= panel[1] + panel[3] + 0.5,
            "inline error {err:?} leaves the popover {panel:?}"
        );

        // A good save clears both the inline line and the app error together.
        rt.state.preset_name = rune::TextEdit::new("pin");
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        click_key(&mut rt, "toolbar-preset-save");
        assert_eq!(rt.state.presets().len(), 1, "the named save did not store the preset");
        assert!(rt.state.error.is_none(), "a successful save left the old error");
        assert!(!has_key(&rt, "toolbar-presets-error"), "the inline error stayed after a good save");
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn unrelated_errors_never_show_as_preset_errors() {
        // The inline line is gated on the preset validation refusals only: a global error
        // sitting in `s.error` must not reappear under the name row, however it got there.
        for message in ["The printer is not connected: press Connect.", crate::app::REVIEW_STATUS] {
            let rt = scene(|s| {
                s.mode = Mode::Text;
                s.error = Some(message.to_string());
                s.active_popover = Some(Popover::Presets);
            });
            assert!(!has_key(&rt, "toolbar-presets-error"), "{message:?} showed as a preset error");
        }
        // The genuine validation refusal still shows (the gate is the message, not the
        // absence of `s.error`).
        let rt = scene(|s| {
            s.mode = Mode::Text;
            s.error = Some("Give the preset a name first.".to_string());
            s.active_popover = Some(Popover::Presets);
        });
        assert!(has_key(&rt, "toolbar-presets-error"), "the validation refusal did not show inline");
        assert!(has_text(&rt, "Give the preset a name first."), "the validation text is missing");

        // Failed save, close, an unrelated error overwrites `s.error`, reopen: still no
        // preset line — the stale-refusal persistence ends where `s.error` changes.
        let mut rt = scene(|s| {
            s.mode = Mode::Text;
            s.preset_name = rune::TextEdit::new("");
        });
        click_key(&mut rt, "toolbar-presets-trigger");
        click_key(&mut rt, "toolbar-preset-save");
        assert!(has_key(&rt, "toolbar-presets-error"), "the failed save showed no inline error");
        click_key(&mut rt, "toolbar-popover-close");
        assert_eq!(rt.state.active_popover, None, "the cross did not close Presets");
        rt.state.error = Some("The printer is not connected: press Connect.".to_string());
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        click_key(&mut rt, "toolbar-presets-trigger");
        assert_eq!(rt.state.active_popover, Some(Popover::Presets));
        assert!(!has_key(&rt, "toolbar-presets-error"), "the unrelated error showed as a preset error after reopen");
    }

    fn center_of_role_label(rt: &rune::Runtime<App>, role: &str, label: &str) -> (f32, f32) {
        let e = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.role == role && e.label.as_deref() == Some(label))
            .unwrap_or_else(|| panic!("no element role {role} labelled {label:?}"));
        (e.rect[0] + e.rect[2] * 0.5, e.rect[1] + e.rect[3] * 0.5)
    }

    fn click_role_label(rt: &mut rune::Runtime<App>, role: &str, label: &str) {
        let at = center_of_role_label(rt, role, label);
        click_at(rt, at);
    }

    #[test]
    fn codes_toolbar_is_compact_horizontal() {
        let mut rt = scene(|s| {
            s.mode = Mode::Codes;
            s.drawer_open = false;
        });
        let bar = rect_of(&rt, "editor-toolbar");
        assert!(has_key(&rt, "editor-toolbar"));
        assert!(!has_text(&rt, "Live auto-print"), "Terminal controls leaked into Codes mode");
        assert!(has_text(&rt, "Type"));
        for kind in CodeKind::ALL {
            assert!(has_text(&rt, kind.label()), "code kind {} is missing", kind.label());
        }
        assert!(has_text(&rt, "Correction"), "Correction should show for the default QR kind");
        assert!(has_text(&rt, "Text underneath"));
        let trigger = rect_of(&rt, "toolbar-print-options-trigger");
        assert!(
            trigger[0] >= bar[0] - 0.5 && trigger[0] + trigger[2] <= bar[0] + bar[2] + 0.5,
            "the Print options pill leaves the toolbar horizontally: trigger {trigger:?}, bar {bar:?}"
        );
        assert!(
            trigger[1] >= bar[1] - 0.5 && trigger[1] + trigger[3] <= bar[1] + bar[3] + 0.5,
            "the Print options pill is pushed off the toolbar strip: trigger {trigger:?}, bar {bar:?}"
        );
        assert!(bar[3] <= 64.0, "the Codes toolbar stacks vertically ({} pt tall)", bar[3]);

        // Switching to Code 128 hides Correction; back to QR brings it back. The delegated
        // codes::toolbar_controls carries the code setters.
        click_role_label(&mut rt, "radio", "Code 128");
        assert_eq!(rt.state.code_opts.kind, CodeKind::Code128);
        assert!(!has_text(&rt, "Correction"), "Correction must be hidden for non-QR codes");
        click_role_label(&mut rt, "radio", "QR");
        assert_eq!(rt.state.code_opts.kind, CodeKind::Qr);
        assert!(has_text(&rt, "Correction"), "Correction is missing when returning to QR");
        click_role_label(&mut rt, "radio", "H");
        assert_eq!(rt.state.code_opts.ec, EcLevel::High);
        assert!(rt.state.code_opts.caption);
        click_role_label(&mut rt, "switch", "Text underneath");
        assert!(!rt.state.code_opts.caption, "Text underneath did not toggle off");
    }

    #[test]
    fn terminal_toolbar_is_compact_horizontal() {
        let mut rt = scene(|s| {
            s.mode = Mode::Terminal;
            s.drawer_open = false;
        });
        let bar = rect_of(&rt, "editor-toolbar");
        assert!(!has_text(&rt, "Text underneath"), "Codes controls leaked into Terminal mode");
        assert!(has_text(&rt, "Size"));
        for label in ["S", "M", "L"] {
            assert!(has_text(&rt, label), "terminal size {label} is missing");
        }
        assert!(has_text(&rt, "Live auto-print"));
        assert!(has_key(&rt, "term-status"), "the delegated Terminal status pill is missing");
        assert!(has_text(&rt, "○ Idle · 0 lines"), "the idle status pill is missing");
        assert!(has_key(&rt, "term-clear"), "the delegated Terminal Clear button is missing");
        let trigger = rect_of(&rt, "toolbar-print-options-trigger");
        assert!(
            trigger[0] >= bar[0] - 0.5 && trigger[0] + trigger[2] <= bar[0] + bar[2] + 0.5,
            "the Print options pill leaves the toolbar horizontally: trigger {trigger:?}, bar {bar:?}"
        );
        assert!(
            trigger[1] >= bar[1] - 0.5 && trigger[1] + trigger[3] <= bar[1] + bar[3] + 0.5,
            "the Print options pill is pushed off the toolbar strip: trigger {trigger:?}, bar {bar:?}"
        );
        assert!(bar[3] <= 64.0, "the Terminal toolbar stacks vertically ({} pt tall)", bar[3]);

        click_role_label(&mut rt, "radio", "L");
        assert_eq!(rt.state.term.size, 2, "clicking L did not set the terminal text size");
        assert!(rt.state.term.auto, "Live auto-print starts on");
        click_role_label(&mut rt, "switch", "Live auto-print");
        assert!(!rt.state.term.auto, "Live auto-print did not toggle off");
    }

    #[test]
    fn library_toggle_follows_mode_and_toggles_the_drawer() {
        let mut rt = scene(|s| {
            s.mode = Mode::Text;
            s.drawer_open = false;
            // The toggle clicks below go through the persisting toggle_drawer; review mode
            // keeps them in-memory so the real settings.txt stays untouched.
            s.review_mode = true;
        });
        assert!(has_text(&rt, "Themes"));
        click_key(&mut rt, "toolbar-library-toggle");
        assert!(rt.state.drawer_open, "the library toggle did not open the drawer");
        assert!(has_text(&rt, "Hide library"), "the open drawer label is missing");
        click_key(&mut rt, "toolbar-library-toggle");
        assert!(!rt.state.drawer_open, "the library toggle did not close the drawer");
        for (mode, label) in [(Mode::Image, "Images"), (Mode::Codes, "Templates"), (Mode::Terminal, "CLI & MCP")] {
            let rt = scene(|s| {
                s.mode = mode;
                s.drawer_open = false;
            });
            assert!(has_text(&rt, label), "mode {mode:?} closed library label missing: {label}");
        }
    }

    #[test]
    fn toolbar_vector_chevrons_dividers_and_tactile_states() {
        let mut rt = scene(|s| {
            s.mode = Mode::Text;
            s.theme = Theme::Plain;
            // The library-pill press below fires the persisting toggle_drawer; keep it in-memory.
            s.review_mode = true;
        });
        // No raw Unicode triangle survives as visible text anywhere in the toolbar tree.
        for e in rt.elements() {
            if !e.exiting {
                if let Some(t) = e.text.as_deref() {
                    assert!(!["◀", "▶", "▾"].contains(&t), "raw triangle {t:?} is still rendered as text");
                }
            }
        }
        // The vector chevrons replacing them are mounted under the old caret keys, with a box.
        for key in ["toolbar-library-toggle-chevron", "toolbar-font-trigger-caret", "toolbar-print-options-caret"] {
            assert!(has_key(&rt, key), "{key} chevron is missing");
            let r = rect_of(&rt, key);
            assert!(r[2] > 0.0 && r[3] > 0.0, "{key} chevron has no box: {r:?}");
        }
        let themed = scene(|s| {
            s.mode = Mode::Text;
            s.set_theme(Theme::Receipt);
        });
        assert!(has_key(&themed, "toolbar-frame-trigger-caret"), "the Frame chevron is missing on a themed ticket");
        // Group dividers: after the library toggle and between the Text groups, 1x20 hairlines.
        for key in ["toolbar-divider-library", "toolbar-divider-text-groups"] {
            let r = rect_of(&rt, key);
            assert!((r[2] - 1.0).abs() <= 0.6 && (r[3] - 20.0).abs() <= 0.6, "{key} is {r:?}, not a 1x20 hairline");
        }
        // A pill answers hover and press (ElementInfo carries the live state amounts).
        let at = center_of(&rt, "toolbar-library-toggle");
        rt.pointer_move(at.0, at.1);
        settle(&mut rt);
        settle(&mut rt);
        assert!(element_with(&rt, "toolbar-library-toggle").hover > 0.0, "the library pill does not answer hover");
        rt.pointer_down(at.0, at.1);
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        assert!(element_with(&rt, "toolbar-library-toggle").press > 0.0, "the library pill does not answer press");
        rt.pointer_up(at.0, at.1);
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        assert!(rt.state.drawer_open, "pressing the library pill did not toggle the drawer");
        rt.state.drawer_open = false;
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        assert!(has_text(&rt, "Themes"), "the library pill did not return to its closed label");
        // The Ink choices answer hover too.
        let at = center_of(&rt, "toolbar-ink-black");
        rt.pointer_move(at.0, at.1);
        settle(&mut rt);
        settle(&mut rt);
        assert!(element_with(&rt, "toolbar-ink-black").hover > 0.0, "the Ink choice does not answer hover");
        // Look selector: the selected segment (Photo at rest) wears no overlay, an unselected
        // one answers hover and press.
        let mut img = scene(|s| {
            s.mode = Mode::Image;
        });
        let at = center_of(&img, "toolbar-look-0");
        img.pointer_move(at.0, at.1);
        settle(&mut img);
        settle(&mut img);
        assert_eq!(element_with(&img, "toolbar-look-0").hover, 0.0, "the selected Look segment wears a hover overlay");
        let at = center_of(&img, "toolbar-look-2");
        img.pointer_move(at.0, at.1);
        settle(&mut img);
        settle(&mut img);
        assert!(element_with(&img, "toolbar-look-2").hover > 0.0, "an unselected Look segment does not answer hover");
        img.pointer_down(at.0, at.1);
        img.frame(1.0 / 60.0);
        settle(&mut img);
        assert!(element_with(&img, "toolbar-look-2").press > 0.0, "an unselected Look segment does not answer press");
        img.pointer_up(at.0, at.1);
        img.frame(1.0 / 60.0);
        settle(&mut img);
        assert_eq!(img.state.pic_opts.dither, Dither::Threshold, "pressing Line art did not pick it");
    }

    #[test]
    fn toolbar_popover_options_and_close_answer_hover_and_press() {
        // Fonts popover: the close cross and an unselected font option.
        let mut rt = scene(|s| {
            s.mode = Mode::Text;
            s.theme = Theme::Plain;
        });
        click_key(&mut rt, "toolbar-font-trigger");
        assert_eq!(rt.state.active_popover, Some(Popover::Fonts));
        for key in ["toolbar-popover-close", "toolbar-font-option-mono"] {
            let at = center_of(&rt, key);
            rt.pointer_move(at.0, at.1);
            settle(&mut rt);
            settle(&mut rt);
            assert!(element_with(&rt, key).hover > 0.0, "{key} does not answer hover in the Fonts popover");
        }
        let at = center_of(&rt, "toolbar-font-option-mono");
        rt.pointer_down(at.0, at.1);
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        assert!(element_with(&rt, "toolbar-font-option-mono").press > 0.0, "the Mono option does not answer press");
        rt.pointer_up(at.0, at.1);
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        assert_eq!(rt.state.text_opts.font, FontChoice::Mono, "pressing Mono did not select it");
        assert_eq!(rt.state.active_popover, Some(Popover::Fonts), "choosing a font keeps the popover open (stay-open-on-pick rule)");
        // Frames popover: an unselected frame pill.
        let mut rt = scene(|s| {
            s.mode = Mode::Text;
            s.set_theme(Theme::Receipt);
        });
        click_key(&mut rt, "toolbar-frame-trigger");
        assert_eq!(rt.state.active_popover, Some(Popover::Frames));
        let at = center_of(&rt, "toolbar-frame-option-corners");
        rt.pointer_move(at.0, at.1);
        settle(&mut rt);
        settle(&mut rt);
        assert!(element_with(&rt, "toolbar-frame-option-corners").hover > 0.0, "the Corners pill does not answer hover");
        rt.pointer_down(at.0, at.1);
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        assert!(element_with(&rt, "toolbar-frame-option-corners").press > 0.0, "the Corners pill does not answer press");
        rt.pointer_up(at.0, at.1);
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        assert_eq!(rt.state.frame, Some(FrameId::Corners), "pressing Corners did not set the frame");
        // Pictograms popover: the None / Clear button.
        let mut rt = scene(|s| {
            s.mode = Mode::Text;
            s.add_icon("airplane-fill");
        });
        click_key(&mut rt, "toolbar-pictograms-trigger");
        assert_eq!(rt.state.active_popover, Some(Popover::Pictograms));
        let at = center_of(&rt, "toolbar-pictograms-clear");
        rt.pointer_move(at.0, at.1);
        settle(&mut rt);
        settle(&mut rt);
        assert!(element_with(&rt, "toolbar-pictograms-clear").hover > 0.0, "None / Clear does not answer hover");
        // Presets popover: a saved row and its delete cross.
        let n = PRESET_UI_FILE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let file = std::env::temp_dir().join(format!("tronic-toolbar-preset-hover-{}-{}.txt", std::process::id(), n));
        let mut rt = scene(|s| {
            s.preset_file = Some(file.clone());
            s.presets.clear();
            s.mode = Mode::Text;
            s.preset_name = rune::TextEdit::new("pin");
        });
        click_key(&mut rt, "toolbar-presets-trigger");
        click_key(&mut rt, "toolbar-preset-save");
        assert!(has_key(&rt, "toolbar-preset-pin"), "the saved preset row is missing");
        for key in ["toolbar-preset-pin", "toolbar-preset-del-pin"] {
            let at = center_of(&rt, key);
            rt.pointer_move(at.0, at.1);
            settle(&mut rt);
            settle(&mut rt);
            assert!(element_with(&rt, key).hover > 0.0, "{key} does not answer hover in the Presets popover");
        }
        let at = center_of(&rt, "toolbar-preset-del-pin");
        rt.pointer_down(at.0, at.1);
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        assert!(element_with(&rt, "toolbar-preset-del-pin").press > 0.0, "the preset delete cross does not answer press");
        rt.pointer_up(at.0, at.1);
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        assert!(rt.state.presets().is_empty(), "pressing the delete cross did not remove the preset");
        let _ = std::fs::remove_file(&file);
    }

    /// Asserts the Text Plain row is one line in `rt` at `width`: every group on one centre
    /// line, pairwise disjoint, the bar one strip tall, and the Print options pill flush with
    /// the bar's inner right edge. The flush assertion is tight (±1 pt around bar-right − 12,
    /// the toolbar's own right padding): with `flex_wrap` gone a too-wide row cannot wrap, so
    /// the pill protrudes past that edge instead — a ±32 pt tolerance let exactly that pass.
    fn assert_text_plain_one_row(rt: &rune::Runtime<App>, width: f32, state: &str) {
        assert_text_plain_one_row_inner(rt, width, state, true);
    }

    /// The same check when the scene is a label printer, whose row hides the Pictograms trigger
    /// (#347): the trigger must be absent, every other group still on one line.
    fn assert_text_plain_one_row_inner(rt: &rune::Runtime<App>, width: f32, state: &str, expect_pictograms: bool) {
        let keys = [
            "toolbar-library-toggle",
            "toolbar-font-trigger",
            "toolbar-size",
            "toolbar-align",
            "toolbar-ink-black",
            "toolbar-ink-white",
            "toolbar-pictograms-trigger",
            "toolbar-presets-trigger",
            "toolbar-print-options-trigger",
        ];
        let mut rects: Vec<(&str, [f32; 4])> = Vec::new();
        for key in keys {
            if key == "toolbar-pictograms-trigger" && !expect_pictograms {
                assert!(!has_key(rt, key), "{key} must be hidden in {state}");
                continue;
            }
            assert!(has_key(rt, key), "{key} is missing at {width} pt ({state})");
            rects.push((key, rect_of(rt, key)));
        }
        let centers: Vec<f32> = rects.iter().map(|(_, r)| r[1] + r[3] * 0.5).collect();
        let lo = centers.iter().fold(f32::INFINITY, |a, c| a.min(*c));
        let hi = centers.iter().fold(f32::NEG_INFINITY, |a, c| a.max(*c));
        assert!(
            hi - lo <= 12.0,
            "Text Plain controls are not on one row at {width} pt ({state}; centre Ys {centers:?}, spread {:.1} pt)",
            hi - lo
        );
        for (i, (ka, a)) in rects.iter().enumerate() {
            for (kb, b) in &rects[i + 1..] {
                let disjoint = a[0] + a[2] <= b[0] + 0.5 || b[0] + b[2] <= a[0] + 0.5 || a[1] + a[3] <= b[1] + 0.5 || b[1] + b[3] <= a[1] + 0.5;
                assert!(disjoint, "{ka} {a:?} overlaps {kb} {b:?} at {width} pt ({state})");
            }
        }
        let bar = rect_of(rt, "editor-toolbar");
        assert!(bar[3] <= 64.0, "the Text Plain toolbar stacks vertically at {width} pt ({state}; {} pt tall: {bar:?})", bar[3]);
        let print_r = rect_of(rt, "toolbar-print-options-trigger");
        let right = print_r[0] + print_r[2];
        let inner_right = bar[0] + bar[2] - 12.0;
        assert!(
            (right - inner_right).abs() <= 1.0,
            "Print options is not flush right at {width} pt ({state}): right edge {right:.1}, \
             bar inner right edge {inner_right:.1} (bar {bar:?}, pill {print_r:?}) — \
             the row overflows the bar instead of fitting it"
        );
    }

    #[test]
    fn text_plain_toolbar_fits_one_row_at_1000_and_1280() {
        // #345: with the library closed, every Text Plain group — Themes, Font, Size, Align,
        // Ink (both polarities), Pictograms, Presets and Print options — shares one line at
        // 1000 pt and at 1280 pt instead of wrapping Print options onto a second row.
        for width in [1000.0f32, 1280.0] {
            let rt = scene_width(width, 800.0, |s| {
                s.mode = Mode::Text;
                s.theme = Theme::Plain;
                s.drawer_open = false;
            });
            assert_text_plain_one_row(&rt, width, "default state");
        }
    }

    #[test]
    fn text_plain_toolbar_fits_one_row_at_1000_in_widest_reachable_state() {
        // The default state above is not the widest the row can get: the longest font display
        // name (capped in the trigger), a non-empty pictogram badge and the widest Print
        // summary each widen it — by ~70 pt together, against ~22 pt of default slack. Pin
        // both widest summaries at 1000 pt: the label printer's "Normal · label" and the
        // pocket printer's "Normal · ×5" (Normal is also the widest density word), with the
        // longest font by measured advance and a two-digit placement badge (12 placements).
        let longest_font = FontChoice::ALL
            .iter()
            .copied()
            .max_by(|a, b| {
                let (wa, _) = rune::text::measure(a.display_name(), &[], type_::LABEL, None);
                let (wb, _) = rune::text::measure(b.display_name(), &[], type_::LABEL, None);
                wa.partial_cmp(&wb).unwrap_or(std::cmp::Ordering::Equal)
            })
            .expect("the font list is not empty");
        let widest = |s: &mut App| {
            s.mode = Mode::Text;
            s.theme = Theme::Plain;
            s.drawer_open = false;
            s.text_opts.font = longest_font;
            for _ in 0..12 {
                s.add_icon("heart-fill");
            }
            s.density = 1;
            s.copies = 5;
        };
        let pocket = scene_width(1000.0, 800.0, |s| {
            widest(s);
            s.preferred_kind = Some(crate::protocol::Kind::Pocket);
        });
        assert!(has_key(&pocket, "toolbar-pictogram-count"), "the placements badge is missing with 12 pictograms placed");
        assert!(has_text(&pocket, "12"), "the two-digit placements badge is not shown");
        assert!(has_text(&pocket, "Normal · ×5"), "the pocket widest summary is missing");
        assert_text_plain_one_row(&pocket, 1000.0, "widest pocket state: longest font, badge, Normal · ×5");

        let label = scene_width(1000.0, 800.0, |s| {
            widest(s);
            s.preferred_kind = Some(crate::protocol::Kind::Label);
        });
        // #347: a label printer hides the Pictograms trigger, so no badge rides the label row.
        assert!(!has_key(&label, "toolbar-pictogram-count"), "the placements badge is hidden on a label printer");
        assert!(has_text(&label, "Normal · label"), "the label widest summary is missing");
        assert_text_plain_one_row_inner(&label, 1000.0, "widest label state: longest font, no badge, Normal · label", false);
    }

    #[test]
    fn compact_align_and_ink_keep_accessible_names_and_clicks() {
        // #345: Align wears drawn bar glyphs (no visible Left/Center/Right words) and Ink
        // drops its "Ink" caption, but the radio semantics, accessible phrases and clicks
        // are unchanged — and every Align segment stays at most ~32 pt wide.
        let mut rt = scene(|s| {
            s.mode = Mode::Text;
            s.theme = Theme::Plain;
            s.drawer_open = false;
        });
        for word in ["Left", "Center", "Right", "Ink"] {
            assert!(!has_text(&rt, word), "the wide visible word {word:?} is still drawn in the compact toolbar");
        }
        let group = element_with(&rt, "toolbar-align");
        assert_eq!(group.role, "radiogroup", "toolbar-align lost its radiogroup role");
        let prefix = format!("{}/", group.path);
        let segments: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting && e.path.starts_with(&prefix) && e.key.as_deref().is_some_and(|k| k.starts_with("segment")))
            .collect();
        assert_eq!(segments.len(), 3, "the Align control should have three segments");
        for seg in &segments {
            assert_eq!(seg.role, "radio", "an Align segment lost its radio role");
            assert!(seg.rect[2] <= 32.5, "an Align segment is {} pt wide, over the ~32 pt budget: {:?}", seg.rect[2], seg.rect);
        }
        for key in ["toolbar-align-glyph-left", "toolbar-align-glyph-center", "toolbar-align-glyph-right"] {
            assert!(has_key(&rt, key), "{key} glyph is missing");
            let r = rect_of(&rt, key);
            assert!(r[2] > 0.0 && r[3] > 0.0, "{key} glyph has no box: {r:?}");
        }
        for (label, want) in [("Align left", Align::Left), ("Align center", Align::Center), ("Align right", Align::Right)] {
            click_role_label(&mut rt, "radio", label);
            assert_eq!(rt.state.text_opts.align, want, "clicking {label} did not set the alignment");
        }
        click_role_label(&mut rt, "radio", "XL");
        assert_eq!(rt.state.text_opts.px, 72.0, "the compact Size control lost its XL click");
        click_role_label(&mut rt, "radio", "S");
        assert_eq!(rt.state.text_opts.px, 22.0, "the compact Size control lost its S click");

        for (key, full) in [("toolbar-ink-black", "Black on white"), ("toolbar-ink-white", "White on black")] {
            assert_eq!(element_with(&rt, key).label.as_deref(), Some(full), "{key} lost its full accessible name");
        }
        assert!(!rt.state.text_opts.invert, "the scene starts black on white");
        click_key(&mut rt, "toolbar-ink-white");
        assert!(rt.state.text_opts.invert, "the compact Ink white choice did not invert the text");
        click_key(&mut rt, "toolbar-ink-black");
        assert!(!rt.state.text_opts.invert, "the compact Ink black choice did not clear the inversion");
    }

    /// The `segment{ix}` radio of the compact group `group_key`, found by path so the identical
    /// segment keys of the Size and Align groups cannot be confused.
    fn segment_element(rt: &rune::Runtime<App>, group_key: &str, ix: usize) -> rune::ElementInfo {
        let group = element_with(rt, group_key);
        let prefix = format!("{}/", group.path);
        let key = format!("segment{ix}");
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.path.starts_with(&prefix) && e.key.as_deref() == Some(key.as_str()))
            .unwrap_or_else(|| panic!("no {key} in {group_key}"))
    }

    #[test]
    fn compact_align_glyph_bars_and_unselected_segments_are_pinned() {
        // The glyph bars themselves, not just their parent box: three 2 pt bars (16/11/14 pt
        // wide, 4 pt apart) flush left for Align left, centred for Align center and flush
        // right for Align right. Swapping the left/right x computation in `align_glyph` (or
        // losing a bar) fails here even though the parent box and the clicks stay green.
        let mut rt = scene(|s| {
            s.mode = Mode::Text;
            s.theme = Theme::Plain;
            s.drawer_open = false;
        });
        for (key, mode) in [
            ("toolbar-align-glyph-left", 0usize),
            ("toolbar-align-glyph-center", 1usize),
            ("toolbar-align-glyph-right", 2usize),
        ] {
            let glyph = element_with(&rt, key);
            let gr = glyph.rect;
            assert!((gr[2] - 16.0).abs() <= 1.0 && (gr[3] - 10.0).abs() <= 1.0, "{key} glyph box is {gr:?}, not 16x10");
            let prefix = format!("{}/", glyph.path);
            let mut bars: Vec<rune::ElementInfo> = rt
                .elements()
                .into_iter()
                .filter(|e| !e.exiting && e.path.starts_with(&prefix))
                .collect();
            bars.sort_by(|a, b| a.rect[1].partial_cmp(&b.rect[1]).unwrap_or(std::cmp::Ordering::Equal));
            assert_eq!(bars.len(), 3, "the {key} glyph should draw three bars, got {} elements", bars.len());
            for (row_i, bar) in bars.iter().enumerate() {
                let r = bar.rect;
                let want_w = [16.0, 11.0, 14.0][row_i];
                assert!((r[2] - want_w).abs() <= 1.0, "{key} bar {row_i} is {r:?}, expected {want_w:.0} pt wide");
                assert!((r[3] - 2.0).abs() <= 1.0, "{key} bar {row_i} is {r:?}, expected 2 pt tall");
                assert!((r[1] - (gr[1] + row_i as f32 * 4.0)).abs() <= 1.0, "{key} bar {row_i} at {r:?} is not {} pt below the glyph top {gr:?}", row_i * 4);
                let flush = match mode {
                    0 => (r[0] - gr[0]).abs(),
                    1 => ((r[0] + r[2] * 0.5) - (gr[0] + gr[2] * 0.5)).abs(),
                    _ => ((r[0] + r[2]) - (gr[0] + gr[2])).abs(),
                };
                assert!(flush <= 1.0, "{key} bar {row_i} {r:?} is not flush for its alignment against glyph {gr:?} (off by {flush:.1} pt)");
            }
        }
        // Hover/press overlays on the compact segments: the selected segment (Size M and
        // Align left at rest) wears none, an unselected one answers both and picks on release.
        assert_eq!(rt.state.text_opts.px, 32.0, "the scene should start at Size M");
        assert_eq!(rt.state.text_opts.align, Align::Left, "the scene should start Align left");
        let seg = segment_element(&rt, "toolbar-size", 1);
        let at = (seg.rect[0] + seg.rect[2] * 0.5, seg.rect[1] + seg.rect[3] * 0.5);
        rt.pointer_move(at.0, at.1);
        settle(&mut rt);
        settle(&mut rt);
        assert_eq!(segment_element(&rt, "toolbar-size", 1).hover, 0.0, "the selected Size segment wears a hover overlay");
        let seg = segment_element(&rt, "toolbar-size", 3);
        let at = (seg.rect[0] + seg.rect[2] * 0.5, seg.rect[1] + seg.rect[3] * 0.5);
        rt.pointer_move(at.0, at.1);
        settle(&mut rt);
        settle(&mut rt);
        assert!(segment_element(&rt, "toolbar-size", 3).hover > 0.0, "an unselected Size segment does not answer hover");
        rt.pointer_down(at.0, at.1);
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        assert!(segment_element(&rt, "toolbar-size", 3).press > 0.0, "an unselected Size segment does not answer press");
        rt.pointer_up(at.0, at.1);
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        assert_eq!(rt.state.text_opts.px, 72.0, "pressing the unselected XL Size segment did not pick it");

        let seg = segment_element(&rt, "toolbar-align", 0);
        let at = (seg.rect[0] + seg.rect[2] * 0.5, seg.rect[1] + seg.rect[3] * 0.5);
        rt.pointer_move(at.0, at.1);
        settle(&mut rt);
        settle(&mut rt);
        assert_eq!(segment_element(&rt, "toolbar-align", 0).hover, 0.0, "the selected Align segment wears a hover overlay");
        let seg = segment_element(&rt, "toolbar-align", 2);
        let at = (seg.rect[0] + seg.rect[2] * 0.5, seg.rect[1] + seg.rect[3] * 0.5);
        rt.pointer_move(at.0, at.1);
        settle(&mut rt);
        settle(&mut rt);
        assert!(segment_element(&rt, "toolbar-align", 2).hover > 0.0, "an unselected Align segment does not answer hover");
        rt.pointer_down(at.0, at.1);
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        assert!(segment_element(&rt, "toolbar-align", 2).press > 0.0, "an unselected Align segment does not answer press");
        rt.pointer_up(at.0, at.1);
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        assert_eq!(rt.state.text_opts.align, Align::Right, "pressing the unselected Align right segment did not pick it");
    }
}
