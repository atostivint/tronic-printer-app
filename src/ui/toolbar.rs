//! The settings strip: text, image, font, frame and preset controls, and the print options.

use rune::tok::{motion, type_};
use rune::{Color, Drag, El, Phase, ScrollSpec, SurfaceFit, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ScrollBar, SegmentedControl, TextInput, glyphs};
use crate::app::{App, Mode};
use crate::jobs::clamp_copies;
use crate::render::{self, Align, Dither, FontChoice, FrameId, Theme};
use crate::style::{self, coral, dim, ink, panel, pink};

use super::{ROW_GAP, STRIP_GAP, ICON_CHIP, ICON_CHIP_GAP, FONT_CHIP_W, FONT_CHIP_H, FONT_CHIP_GAP, FONT_SWATCH, ICON_PITCH, kit, caption, field, hit_area, row_label, choice_fit, strip_item, strip_switch, ink_control, print_key, fold_panel, avatar_pick, code_settings, terminal_settings};

// One "Aa" raster per face. The bytes are cached here so rebuilding the view does not rasterize
// fifteen samples each frame; ImageCache::rgba deduplicates the handle by content, so asking for
// it again is cheap and the same picture is reused.
thread_local! {
    static FONT_SAMPLES: std::cell::RefCell<std::collections::HashMap<FontChoice, (u32, u32, std::sync::Arc<[u8]>)>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

pub(crate) fn font_preview(s: &App, choice: FontChoice) -> Option<rune::Image> {
    let cache = s.images.as_ref()?;
    let (w, h, bytes) = FONT_SAMPLES.with(|samples| {
        let mut samples = samples.borrow_mut();
        if let Some(seen) = samples.get(&choice) { return Some(seen.clone()); }
        let bitmap = choice.sample_bitmap().ok()?;
        let (w, h, rgba) = render::icon_rgba(&bitmap);
        let seen = (w, h, std::sync::Arc::from(rgba));
        samples.insert(choice, seen.clone());
        Some(seen)
    })?;
    let image = cache.rgba(w, h, bytes);
    if rune::is_headless() { let _ = image.wait(); }
    Some(image)
}

/// The full font list as wrapped chips, each with its "Aa" sample and its plain name. Unlike the
/// old five-label segmented row this does not guess the face from the label: the line under the
/// chips names the file fontdue actually opened, so a missing display face reads "Arial (fallback)"
/// instead of pretending to be "Old English". The marker is the same as every other choice: a
/// 2 pt accent border and a heavier name, never colour alone (TP-84b).
pub(crate) fn font_picker(s: &App) -> El {
    let current = s.text_opts.font;
    let mut chips = row().key("font-chips").w_full().gap(FONT_CHIP_GAP).flex_wrap();
    for choice in FontChoice::ALL {
        let on = choice == current;
        let mut chip = row()
            .key(format!("font-chip-{}", choice.id()))
            .role("button")
            .label(choice.display_name().to_string())
            .help(format!("{} · {}", choice.display_name(), choice.label()))
            .focusable(true)
            .focus_selected(on)
            .w(FONT_CHIP_W)
            .h(FONT_CHIP_H)
            .px(6.0)
            .gap(FONT_CHIP_GAP)
            .center_y()
            .radius(10.0)
            .border(if on { 2.0 } else { 1.0 }, if on { coral() } else { Color::WHITE.alpha(0.08) });
        if let Some(image) = font_preview(s, choice) {
            chip = chip.child(
                el()
                    .key(format!("font-sample-{}", choice.id()))
                    .size(FONT_SWATCH, FONT_SWATCH)
                    .pixels_fit(image.pixels(), SurfaceFit::Fit),
            );
        }
        chip = chip.child(
            text(choice.display_name().to_string())
                .key(format!("font-name-{}", choice.id()))
                .font(if on { rune::TextStyle::new(12.0, 600.0) } else { type_::LABEL })
                .color(ink()),
        );
        chips = chips.child(chip.on_press(move |s: &mut App| {
            s.text_opts.font = choice;
            s.touch();
        }));
    }
    col()
        .w_full()
        .gap(8.0)
        .child(chips)
        .child(
            text(format!("Rendered with: {}", current.resolved_face()))
                .key("font-resolved-face")
                .font(type_::LABEL)
                .color(dim()),
        )
}

/// The Text settings, on the strip under the paper. Font, size, alignment and white on black
/// only dress a plain sheet; a themed ticket draws its own type, so its line is a reminder of
/// what the theme is for instead. The profile picture a theme asks for (the tweet) rides along.
pub(crate) fn text_settings(s: &App) -> El {
    let o = s.text_opts;
    let mut out = row().w_full().gap(STRIP_GAP).center_y().flex_wrap();
    if s.theme == Theme::Plain {
        let size_ix = [22.0, 32.0, 48.0, 72.0].iter().position(|p| *p == o.px).unwrap_or(1);
        let align_ix = [Align::Left, Align::Center, Align::Right].iter().position(|a| *a == o.align).unwrap_or(0);
        out = out
            .child(strip_item("Font", font_picker(s), true))
            .child(strip_item(
                "Size",
                choice_fit(&["S", "M", "L", "XL"], Some(size_ix), |s, i| {
                    s.text_opts.px = [22.0, 32.0, 48.0, 72.0][i];
                    s.touch();
                }),
                true,
            ))
            .child(strip_item(
                "Align",
                choice_fit(&["Left", "Center", "Right"], Some(align_ix), |s, i| {
                    s.text_opts.align = [Align::Left, Align::Center, Align::Right][i];
                    s.touch();
                }),
                true,
            ))
            .child(ink_control(s, o.invert, |s: &mut App, white_on_black| {
                s.text_opts.invert = white_on_black;
                s.touch();
            }));
    } else {
        out = out.child(text(s.theme.tagline().to_string()).font(type_::LABEL).color(dim()).truncate());
    }
    if let Some(pick) = avatar_pick(s) {
        out = out.child(pick);
    }
    out
}

/// The Text-mode pictogram picker, under the strip in the Theme settings card: a "none" chip that
/// removes every pictogram, then every vendored icon in alphabetical order, each a small paper
/// swatch with its preview fitted in. Promoting the last-picked chip keeps its coral border in the
/// first line however far down the list it sits. The icon's name is the tooltip, not a visible
/// caption. A press *adds* that pictogram to the ticket — `add_icon` appends a placement and
/// touches the app, so the preview rebuilds on the next frame.
///
/// With forty-two icons the chips wrap onto five lines. They live in a viewport fixed at three
/// lines (80 pt): the overflow scrolls instead of growing the card, so adding an icon no longer
/// pushes the card's bottom down — the defect the old three-line row used to guard against. A
/// quiet caption and a down chevron under the viewport say that more icons wait below, since the
/// scroll bar follows the system preference and hides at rest.
///
/// Under the caption, the pictograms actually on the ticket are listed as compact chips, each with
/// a cross to remove just that one. The row is one chip tall and clipped, so pinning a dozen icons
/// never grows the card. Every pocket theme can hold them now (Plain, Fine, Receipt — all of them),
/// so the picker is shown on every Text-mode ticket.
pub(crate) fn pictogram_section(s: &App) -> El {
    let paper = style::paper();
    let chosen = s.icon.trim();
    let mut tiles = row().w_full().gap(ICON_CHIP_GAP).flex_wrap();

    // The first chip removes every pictogram. A small close cross stands in for the icon preview.
    let none_on = chosen.is_empty();
    tiles = tiles.child(
        el()
            .size(ICON_CHIP, ICON_CHIP)
            .radius(6.0)
            .center()
            .fill(paper)
            .border(if none_on { 2.0 } else { 1.0 }, if none_on { coral() } else { ink().alpha(0.12) })
            // Paper swatch: draw with the paper kit's own ink, which is dark in every palette.
            // `ink()` is white in the default palette and vanished against the cream fill.
            .child(icon(&glyphs::CLOSE, 16.0).color(style::paper_kit().c.text_base))
            .child(hit_area(
                "icon-none".to_string(),
                "Remove all pictograms".to_string(),
                Some("Remove all pictograms".to_string()),
                ICON_CHIP, ICON_CHIP, (ICON_PITCH, ICON_PITCH),
                |s: &mut App| {
                    s.placements.clear();
                    s.set_icon("");
                },
            )),
    );

    // The chosen pictogram leads the alphabetical list so its coral border is always on screen.
    // It is skipped in the main pass below, so no chip is duplicated, and a stale or unknown name
    // in state simply adds no chip — every vendored icon still appears exactly once.
    let mut names: Vec<&'static str> = Vec::with_capacity(render::svg::ICONS.len());
    if let Some(&(name, _)) = render::svg::ICONS.iter().find(|(name, _)| *name == chosen) {
        names.push(name);
    }
    names.extend(render::svg::ICONS.iter().map(|(name, _)| *name).filter(|name| *name != chosen));

    for name in names {
        let on = chosen == name;
        let mut chip = el()
            .size(ICON_CHIP, ICON_CHIP)
            .radius(6.0)
            .center()
            .fill(paper)
            .border(if on { 2.0 } else { 1.0 }, if on { coral() } else { ink().alpha(0.12) });
        if let Some(image) = s.icon_thumbs.get(name) {
            // Fit the preview inside a square inset of the paper swatch. Painting the pixels on
            // the chip itself cropped a wide glyph at the swatch's edge; a centred child keeps the
            // picture, the paper fill underneath and the chip's border, press and tooltip intact.
            chip = chip.child(
                el()
                    .size(ICON_CHIP - 4.0, ICON_CHIP - 4.0)
                    .pixels_fit(image.pixels(), SurfaceFit::Fit),
            );
        }
        // The press lives on a transparent overlay, not on the swatch: a 28 pt box covers the
        // 24 pt chip and meets its neighbours exactly (pitch = chip + gap), so no press is stolen.
        chip = chip.child(hit_area(
            format!("icon-{name}"), name.to_string(), Some(name.to_string()),
            ICON_CHIP, ICON_CHIP, (ICON_PITCH, ICON_PITCH),
            move |s: &mut App| s.add_icon(name),
        ));
        tiles = tiles.child(chip);
    }
    // Three lines tall and clipped: `scroll` overflows the row's wrapped lines inside the fixed
    // height, and `scroll_bar` overlays a wheel/drag thumb. `take_box_placement` (called by
    // `scroll_bar`) moves this fixed height onto the scroll bar's wrapper, so the viewport fills
    // exactly 80 pt and the card keeps its height however many icons there are.
    const VIEW_H: f32 = ICON_CHIP * 3.0 + ICON_CHIP_GAP * 2.0;
    let viewport = col()
        .key("pictogram-scroll")
        .w_full()
        .h(VIEW_H)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(tiles);
    // A scroll bar only follows the system preference and fades out at rest, so on its own it
    // cannot tell a user that the three visible lines are not the whole set. This hint does. It
    // uses the palette's own secondary ink — the same as the other disclosure rows — so it reads
    // on the card in every palette, and one line at 14 pt adds no noticeable height to the card.
    let more = row()
        .gap(4.0)
        .center_y()
        .h(14.0)
        .child(caption("Scroll for more"))
        .child(icon(&glyphs::CHEVRON_DOWN, 14.0).color(dim()).a11y_hidden());
    let mut out = col().w_full().gap(ROW_GAP).child(caption("Pictogram"));
    if !s.placements.is_empty() {
        // The pictograms on the ticket, one compact chip each. Rebuilt every frame, so the index
        // captured by each cross always matches the placement it removes, even after earlier ones
        // go. Fixed at one chip tall and clipped, so the card never grows however many are pinned.
        let mut placed = row().w_full().gap(ICON_CHIP_GAP).flex_wrap().h(ICON_CHIP).clip_rounded(0.0);
        for (index, p) in s.placements.iter().enumerate() {
            let mut chip = col()
                .key(format!("placed-icon-{index}"))
                .size(34.0, ICON_CHIP)
                .radius(6.0)
                .fill(paper)
                .border(1.0, ink().alpha(0.12))
                .help(format!("{} ({}, {})", p.name, p.x, p.y));
            if let Some(image) = s.icon_thumbs.get(p.name.as_str()) {
                chip = chip.child(el().key("preview").absolute(2.0, 2.0).size(20.0, 20.0).pixels_fit(image.pixels(), SurfaceFit::Fit));
            }
            // The cross sits at the chip's right edge. Paper-kit ink is dark, so it reads on the
            // cream swatch in every palette; its own label names the pictogram it removes.
            let cross = el()
                .key(format!("placed-icon-close-{index}"))
                .role("button")
                .label(format!("Remove {}", p.name))
                .focusable(true)
                .absolute(22.0, 6.0)
                .size(12.0, 12.0)
                .center()
                .on_press(move |s: &mut App| s.remove_icon(index))
                .child(icon(&glyphs::CLOSE, 11.0).color(style::paper_kit().c.text_base));
            placed = placed.child(chip.child(cross));
        }
        out = out.child(placed);
    }
    out.child(viewport.scroll_bar(kit())).child(more)
}

/// The named tickets in the right column: type a name, press Save, then press a chip to put that
/// ticket back or its little cross to forget it. The row is one chip tall and clipped, like the
/// pictograms pinned to the ticket above it, so saving a dozen names never grows the card. Bad or
/// empty names set `App::error`, which the window already shows in its error banner.
pub(crate) fn preset_section(s: &App) -> El {
    const CHIP_H: f32 = 24.0;
    const CHIP_GAP: f32 = 4.0;
    const CROSS: f32 = 14.0;

    let name = row()
        .w_full()
        .gap(ROW_GAP)
        .center_y()
        .child(
            TextInput::new(&s.preset_name)
                .placeholder("Preset name")
                .width(None)
                .on_key(print_key)
                .on_edit(|s: &mut App| &mut s.preset_name)
                .build(kit())
                .grow(1.0)
                .min_w(0.0),
        )
        .child(Button::new("Save").on_press(|s: &mut App| {
            // Read the box at press time: the closure cannot hold a borrow of `s` across `save_preset`.
            let name = s.preset_name.display().0.trim().to_string();
            s.save_preset(&name);
        }).build(kit()));

    let out = col().w_full().gap(ROW_GAP).child(caption("Presets")).child(name);
    if s.presets().is_empty() {
        return out.child(text("Save a ticket to pin it here.".to_string()).font(type_::LABEL).color(dim()).wrap());
    }
    let mut chips = row().key("preset-chips").w_full().gap(CHIP_GAP).flex_wrap().h(CHIP_H).clip_rounded(0.0);
    for preset in s.presets() {
        let pname = preset.name.clone();
        let apply_name = pname.clone();
        let del_name = pname.clone();
        // The name and the cross are siblings, not nested press targets: a press on the cross must
        // delete, never also apply the ticket the chip names.
        chips = chips.child(
            row()
                .h(CHIP_H)
                .gap(4.0)
                .center_y()
                .px(6.0)
                .radius(6.0)
                .fill(panel())
                .border(1.0, Color::WHITE.alpha(0.08))
                .child(
                    el()
                        .key(format!("preset-{pname}"))
                        .role("button")
                        .label(pname.clone())
                        .focusable(true)
                        .on_press(move |s: &mut App| s.apply_preset(&apply_name))
                        .child(text(pname.clone()).font(type_::LABEL).color(ink()).max_w(140.0).truncate()),
                )
                .child(
                    el()
                        .key(format!("preset-del-{del_name}"))
                        .role("button")
                        .label(format!("Remove preset {del_name}"))
                        .focusable(true)
                        .size(CROSS, CROSS)
                        .center()
                        .radius(CROSS / 2.0)
                        .on_press(move |s: &mut App| s.delete_preset(&del_name))
                        .child(icon(&glyphs::CLOSE, 11.0).color(dim())),
                ),
        );
    }
    out.child(chips)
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

/// The three looks most pictures want, so the dithering names stay out of the way.
pub(crate) const LOOKS: [(&str, Dither); 4] = [("Photo", Dither::FloydSteinberg), ("Meme", Dither::Atkinson), ("Line art", Dither::Threshold), ("Soft", Dither::Ordered)];

/// The Image settings, on the strip under the paper. The look, the two tones sliders, the white
/// space before the picture, and the four ways to turn it.
///
/// A label printer has no paper to space before the picture, and its 14:30 window is always
/// applied by the render: those two controls would only lie there, so they stay off its strip.
pub(crate) fn image_settings(s: &App) -> El {
    let o = s.pic_opts;
    let on_label = s.on_a_label_printer();
    let look_ix = LOOKS.iter().position(|(_, d)| *d == o.dither).unwrap_or(0);
    let crop_on = o.crop.is_some();
    let (cx, cy) = o.crop.map(|c| (c.x, c.y)).unwrap_or((0.5, 0.5));
    // Three visible decisions, always in sight.
    let mut out = row()
        .w_full()
        .gap(STRIP_GAP)
        .center_y()
        .flex_wrap()
        .child(strip_item(
            "Look",
            choice_fit(&LOOKS.map(|(n, _)| n), Some(look_ix), |s, i| {
                s.pic_opts.dither = LOOKS[i].1;
                s.touch();
            }),
            true,
        ))
        .child(slider_inline("brightness", "Brightness", o.brightness, |s, v| {
            s.pic_opts.brightness = v;
            s.touch();
        }))
        .child(slider_inline("contrast", "Contrast", o.contrast, |s, v| {
            s.pic_opts.contrast = v;
            s.touch();
        }))
        .child(ink_control(s, o.invert, |s: &mut App, white_on_black| {
            s.pic_opts.invert = white_on_black;
            s.touch();
        }));
    // Everything else goes behind a single "More" fold row.
    let mut fold_body = col().w_full().gap(ROW_GAP);
    if !on_label {
        fold_body = fold_body.child(strip_item(
            "Space",
            row()
                .gap(8.0)
                .center_y()
                .child(Button::new("−").on_press(|s: &mut App| {
                    s.pic_opts.space_before = s.pic_opts.space_before.saturating_sub(1);
                    s.touch();
                }).build(kit()))
                .child(text(format!("{} mm", o.space_before)).font(type_::LABEL).color(ink()).w(50.0).truncate())
                .child(Button::new("+").on_press(|s: &mut App| {
                    s.pic_opts.space_before = (s.pic_opts.space_before + 1).min(render::MAX_SPACE_MM);
                    s.touch();
                }).build(kit()))
                .child(choice_fit(&["0", "5", "10", "20"], [0u8, 5, 10, 20].iter().position(|v| *v == o.space_before), |s, i| {
                    s.pic_opts.space_before = [0u8, 5, 10, 20][i];
                    s.touch();
                })),
            true,
        ));
    }
    fold_body = fold_body.child(row()
        .w_full()
        .gap(8.0)
        .center_y()
        .flex_wrap()
        .child(Button::new("Rotate").on_press(|s: &mut App| {
            s.pic_opts.rotate = (s.pic_opts.rotate + 1) % 4;
            s.touch();
        }).build(kit()))
        .child(Button::new("Flip").on_press(|s: &mut App| {
            s.pic_opts.flip_h = !s.pic_opts.flip_h;
            s.touch();
        }).build(kit()))
        .child(Button::new("Reset").variant(ButtonVariant::Ghost).on_press(|s: &mut App| {
            s.pic_opts = Default::default();
            s.touch();
        }).build(kit())),
    );
    if !on_label {
        fold_body = fold_body.child(strip_switch("Label 30×14", crop_on, |s: &mut App| {
            if s.pic_opts.crop.is_some() {
                s.pic_opts.crop = None;
            } else {
                s.pic_opts.crop = Some(render::Crop::centered(30.0 / 14.0));
            }
            s.touch();
        }));
    }
    if crop_on {
        fold_body = fold_body.child(slider_inline("crop_x", "Crop X", cx * 2.0 - 1.0, |s, v| {
            let prev = s.pic_opts.crop.unwrap_or_else(|| render::Crop::centered(30.0 / 14.0));
            s.pic_opts.crop = Some(render::Crop {
                aspect: prev.aspect,
                x: ((v + 1.0) / 2.0).clamp(0.0, 1.0),
                y: prev.y,
            });
            s.touch();
        }));
        fold_body = fold_body.child(slider_inline("crop_y", "Crop Y", cy * 2.0 - 1.0, |s, v| {
            let prev = s.pic_opts.crop.unwrap_or_else(|| render::Crop::centered(30.0 / 14.0));
            s.pic_opts.crop = Some(render::Crop {
                aspect: prev.aspect,
                x: prev.x,
                y: ((v + 1.0) / 2.0).clamp(0.0, 1.0),
            });
            s.touch();
        }));
    }
    if s.on_a_label_printer() && s.mode == Mode::Image {
        fold_body = fold_body.child(strip_item(
            "Place",
            text("Drag the picture on the paper to place it").font(type_::LABEL).color(dim()).wrap(),
            false,
        ));
    }
    out = out.child(fold_panel("More", s.image_more_open, "image-more", App::toggle_image_more, fold_body));
    out
}

/// The frame picker, a row of five pills under the text strip. The frame is applied after the
/// theme, so it is a property of the ticket rather than of Plain's font settings; Plain itself
/// keeps its whole sheet writable, which leaves a frame nothing to draw on, so the picker is not
/// shown there. Pressing the chosen pill again clears it — no sixth "none" pill to fit in.
pub(crate) fn frame_picker(s: &App) -> Option<El> {
    if s.theme == Theme::Plain {
        return None;
    }
    let labels = FrameId::ALL.map(FrameId::label);
    let picked = s.frame.and_then(|id| FrameId::ALL.iter().position(|f| *f == id));
    Some(field(
        "Frame",
        choice_fit(&labels, picked, |s: &mut App, i| s.set_frame(FrameId::ALL[i])),
    ))
}

/// The settings of the mode, on one line under the paper (two when the window is narrow): they
/// belong to the page, not to the drawer of galleries. Built in the same widgets and handlers the
/// drawer used, only laid out beside their names instead of in a card.
pub(crate) fn settings_strip(s: &App) -> El {
    match s.mode {
        // The strip stays exactly where it was; the frame and pictogram chips sit under it in the
        // same card. The other tabs keep the card they have today.
        Mode::Text => {
            let mut out = col().w_full().gap(ROW_GAP).child(text_settings(s));
            if let Some(pick) = frame_picker(s) {
                out = out.child(pick);
            }
            out.child(pictogram_section(s)).child(preset_section(s))
        },
        Mode::Image => image_settings(s),
        Mode::Codes => code_settings(s),
        Mode::Terminal => terminal_settings(s),
    }
}

/// True when the Print space offers a copies count. One print is one label, so the count would
/// only lie on a label printer; the pocket printer still prints a series.
pub(crate) fn print_space_shows_copies(label: bool) -> bool {
    !label
}

/// Darkness, the number of copies and the blank paper below the ticket: the whole Print space of
/// the drawer. The density fits its three words whole instead of a fixed share of the drawer that
/// cut "Medium" to "Medi…".
///
/// The density and the copies share a line only while they fit in the card: together they ask for
/// more than a card gives, so the row wraps rather than pushing the "+" out of the panel. On a
/// label printer there are no copies to count, and the line holds the density alone.
pub(crate) fn print_options(s: &App) -> El {
    let k = kit();
    let density = SegmentedControl::new(&["Light", "Medium", "Dark"], Some(s.density)).fit().on_pick(|s: &mut App, i, _| {
        s.density = i;
        s.touch();
    }).build(k);
    let copies = row()
        .gap(6.0)
        .center_y()
        .child(Button::new("−").on_press(|s: &mut App| {
            s.copies = clamp_copies(s.copies.saturating_sub(1));
            s.touch();
        }).build(k))
        .child(text(format!("×{}", s.copies)).font(type_::BODY).color(ink()).w(26.0))
        .child(Button::new("+").on_press(|s: &mut App| {
            s.copies = clamp_copies(s.copies + 1);
            s.touch();
        }).build(k));
    let mut line = row().w_full().gap(ROW_GAP).center_y().flex_wrap().child(density);
    if print_space_shows_copies(s.on_a_label_printer()) {
        line = line.child(copies);
    }
    let mut body = col().w_full().gap(ROW_GAP).child(caption("Print")).child(line);
    // A label is cut at its edge, so there is no paper to leave below it: the row is the pocket
    // printer's alone.
    if !s.on_a_label_printer() {
        body = body.child(row_label("Space after", dim(), space_after_control(s), false));
    }
body
}

/// Blank paper below the pocket ticket, 0 to [`render::MAX_SPACE_MM`], in 5 mm steps: enough to
/// tear the sheet off without cutting into the next one.
pub(crate) fn space_after_control(s: &App) -> El {
    let k = kit();
    row()
        .gap(6.0)
        .center_y()
        .child(Button::new("−").on_press(|s: &mut App| {
            s.set_space_after(s.space_after.saturating_sub(5));
        }).build(k))
        .child(text(format!("{} mm", s.space_after)).font(type_::LABEL).color(ink()).w(50.0).truncate())
        .child(Button::new("+").on_press(|s: &mut App| {
            s.set_space_after(s.space_after.saturating_add(5));
        }).build(k))
}
