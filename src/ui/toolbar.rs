//! The settings strip: text, image, font, frame and preset controls, and the print options.

use rune::tok::{motion, type_};
use rune::{Color, Drag, El, Phase, ScrollSpec, SurfaceFit, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ScrollBar, SegmentedControl, TextInput, glyphs};
use crate::app::{App, Mode, Popover};
use crate::jobs::clamp_copies;
use crate::render::{self, Align, CodeKind, Dither, EcLevel, FontChoice, FrameId, Theme};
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

// ---- Atelier Lot 2: the contextual editor toolbar and its popovers ----------

/// The density names of the compact Print options popover. The legacy Print card says "Medium";
/// the Atelier wording is "Normal" for the middle step (index 1).
const TOOLBAR_DENSITIES: [&str; 3] = ["Light", "Normal", "Dark"];

/// A compact pill used by every trigger and toggle of the editor toolbar. Height 32 and an
/// 8-pt rhythm keep it inline; the active popover wears a 2 pt accent border.
fn toolbar_pill(key: &str, label: String, active: bool) -> El {
    row()
        .key(key)
        .role("button")
        .label(label.clone())
        .help(label)
        .focusable(true)
        .h(32.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(10.0)
        .fill(if active { coral().alpha(0.16) } else { Color::TRANSPARENT })
        .border(if active { 2.0 } else { 1.0 }, if active { coral() } else { style::control_border() })
}

/// The left toggle: opens the library, or hides it when it is already open. The label follows
/// the mode so a closed drawer says what it would show.
fn library_toggle(s: &App) -> El {
    let say = if s.drawer_open {
        "◀ Hide library"
    } else {
        match s.mode {
            Mode::Text => "▶ Themes",
            Mode::Image => "▶ Images",
            Mode::Codes => "▶ Templates",
            Mode::Terminal => "▶ CLI & MCP",
        }
    };
    toolbar_pill("toolbar-library-toggle", say.to_string(), false)
        .on_press(|s: &mut App| s.toggle_drawer())
        .child(text(say.to_string()).font(type_::LABEL).color(ink()))
}

/// The Font trigger: a real fontdue "Aa" swatch beside the current face's plain name and a
/// caret. Pressing it opens the compact Fonts popover instead of rendering all fifteen inline.
fn font_trigger(s: &App) -> El {
    let choice = s.text_opts.font;
    let active = s.active_popover == Some(Popover::Fonts);
    let mut pill = toolbar_pill("toolbar-font-trigger", format!("Font: {}", choice.display_name()), active)
        .on_press(|s: &mut App| s.toggle_popover(Popover::Fonts));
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
    pill
        .child(text(choice.display_name().to_string()).key("toolbar-font-trigger-name").font(type_::LABEL).color(ink()))
        .child(text("▾".to_string()).key("toolbar-font-trigger-caret").font(type_::LABEL).color(dim()))
}

/// The Frame trigger: hidden on Plain (a plain sheet has nothing for a frame to draw around),
/// otherwise it names the chosen frame or says "Frame".
fn frame_trigger(s: &App) -> Option<El> {
    if s.theme == Theme::Plain {
        return None;
    }
    let name = s.frame.map(FrameId::label).unwrap_or("Frame");
    let active = s.active_popover == Some(Popover::Frames);
    Some(
        toolbar_pill("toolbar-frame-trigger", format!("Frame: {name}"), active)
            .on_press(|s: &mut App| s.toggle_popover(Popover::Frames))
            .child(text(name.to_string()).key("toolbar-frame-trigger-name").font(type_::LABEL).color(ink()))
            .child(text("▾".to_string()).key("toolbar-frame-trigger-caret").font(type_::LABEL).color(dim())),
    )
}

/// The Pictograms trigger, with a small accent badge carrying the number of placed pictograms.
fn pictograms_trigger(s: &App) -> El {
    let active = s.active_popover == Some(Popover::Pictograms);
    let mut pill = toolbar_pill("toolbar-pictograms-trigger", "Pictograms".to_string(), active)
        .on_press(|s: &mut App| s.toggle_popover(Popover::Pictograms))
        .child(text("Pictograms".to_string()).key("toolbar-pictograms-label").font(type_::LABEL).color(ink()));
    if !s.placements.is_empty() {
        pill = pill.child(
            el()
                .key("toolbar-pictogram-count")
                .h(18.0)
                .min_w(18.0)
                .px(4.0)
                .center()
                .radius(9.0)
                .fill(coral())
                .child(text(s.placements.len().to_string()).font(type_::LABEL).color(style::on_accent())),
        );
    }
    pill.child(icon(&glyphs::CHEVRON_DOWN, 12.0).color(dim()).a11y_hidden())
}

/// The Presets trigger.
fn presets_trigger(s: &App) -> El {
    let active = s.active_popover == Some(Popover::Presets);
    toolbar_pill("toolbar-presets-trigger", "Presets".to_string(), active)
        .on_press(|s: &mut App| s.toggle_popover(Popover::Presets))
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
    toolbar_pill("toolbar-print-options-trigger", format!("Print options: {summary}"), active)
        .on_press(|s: &mut App| s.toggle_popover(Popover::PrintOpts))
        .child(text("Print options ▾".to_string()).key("toolbar-print-options-label").font(type_::LABEL).color(ink()))
        .child(text(summary).key("toolbar-print-options-summary").font(type_::LABEL).color(dim()))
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
        .px(8.0)
        .gap(5.0)
        .center_y()
        .radius(8.0)
        .border(if on { 2.0 } else { 1.0 }, if on { coral() } else { Color::WHITE.alpha(0.08) })
        .on_press(move |s: &mut App| setter(s, white_on_black))
        .child(
            el()
                .key(format!("{key}-swatch"))
                .size(16.0, 16.0)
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
    row()
        .gap(4.0)
        .center_y()
        .child(text("Ink".to_string()).font(type_::LABEL).color(dim()))
        .child(toolbar_ink_choice("toolbar-ink-black", "Black", "Black on white", false, !inverted, paper, letter, setter))
        .child(toolbar_ink_choice("toolbar-ink-white", "White", "White on black", true, inverted, letter, paper, setter))
}

/// The Text-mode centre of the toolbar: Font trigger, inline Size/Align/Ink on a plain sheet,
/// the Frame trigger on any themed ticket, Pictograms and Presets.
fn text_toolbar_controls(s: &App) -> El {
    let o = s.text_opts;
    let mut controls = row().key("toolbar-text-controls").gap(8.0).center_y().flex_wrap();
    if s.theme == Theme::Plain {
        let size_ix = [22.0, 32.0, 48.0, 72.0].iter().position(|p| *p == o.px).unwrap_or(1);
        let align_ix = [Align::Left, Align::Center, Align::Right].iter().position(|a| *a == o.align).unwrap_or(0);
        controls = controls
            .child(font_trigger(s))
            .child(
                choice_fit(&["S", "M", "L", "XL"], Some(size_ix), |s, i| {
                    s.text_opts.px = [22.0, 32.0, 48.0, 72.0][i];
                    s.touch();
                })
                .key("toolbar-size"),
            )
            .child(
                choice_fit(&["Left", "Center", "Right"], Some(align_ix), |s, i| {
                    s.text_opts.align = [Align::Left, Align::Center, Align::Right][i];
                    s.touch();
                })
                .key("toolbar-align"),
            )
            .child(toolbar_ink_control(s, o.invert, |s: &mut App, white_on_black| {
                s.text_opts.invert = white_on_black;
                s.touch();
            }));
    }
    if let Some(frame) = frame_trigger(s) {
        controls = controls.child(frame);
    }
    controls.child(pictograms_trigger(s)).child(presets_trigger(s))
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
        r = r.child(
            row()
                .key(format!("toolbar-look-{i}"))
                .role("radio")
                .label((*label).to_string())
                .focusable(true)
                .focus_selected(on)
                .h(24.0)
                .px(10.0)
                .center()
                .radius(5.0)
                .fill(if on { coral() } else { Color::TRANSPARENT })
                .on_press_tx(move |s: &mut App, _: &mut Tx| {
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
    let more_on = s.image_more_open;
    row()
        .key("toolbar-image-controls")
        .gap(8.0)
        .center_y()
        .flex_wrap()
        .child(toolbar_look_selector(look_ix))
        .child(slider_inline("brightness", "Brightness", o.brightness, |s, v| {
            s.pic_opts.brightness = v;
            s.touch();
        }))
        .child(slider_inline("contrast", "Contrast", o.contrast, |s, v| {
            s.pic_opts.contrast = v;
            s.touch();
        }))
        .child(toolbar_ink_control(s, o.invert, |s: &mut App, white_on_black| {
            s.pic_opts.invert = white_on_black;
            s.touch();
        }))
        .child(
            toolbar_pill("toolbar-image-more", "More".to_string(), more_on)
                .on_press(|s: &mut App| s.toggle_image_more())
                .child(text("More".to_string()).key("toolbar-image-more-label").font(type_::LABEL).color(if more_on { coral() } else { ink() }))
                .child(
                    icon(&glyphs::CHEVRON_DOWN, 12.0)
                        .color(dim())
                        .rotate(if more_on { std::f32::consts::PI } else { 0.0 })
                        .a11y_hidden(),
                ),
        )
}

/// The Codes-mode centre of the toolbar: compact horizontal chips mirroring code_settings
/// exactly (Type, Correction only on QR, Text underneath), sized to content rather than the
/// w_full stacked rows of the legacy card so the Print options pill stays on the strip.
fn code_toolbar_controls(s: &App) -> El {
    let o = s.code_opts;
    let kind_ix = CodeKind::ALL.iter().position(|k| *k == o.kind).unwrap_or(0);
    let ec_ix = EcLevel::ALL.iter().position(|e| *e == o.ec).unwrap_or(1);
    let mut out = row()
        .key("toolbar-code-controls")
        .gap(STRIP_GAP)
        .center_y()
        .flex_wrap()
        .child(
            strip_item(
                "Type",
                choice_fit(&CodeKind::ALL.map(CodeKind::label), Some(kind_ix), |s, i| {
                    s.code_opts.kind = CodeKind::ALL[i];
                    s.touch();
                })
                .key("toolbar-code-kind"),
                false,
            )
            .key("toolbar-code-type"),
        );
    if o.kind == CodeKind::Qr {
        out = out.child(
            strip_item(
                "Correction",
                choice_fit(&EcLevel::ALL.map(EcLevel::label), Some(ec_ix), |s, i| {
                    s.code_opts.ec = EcLevel::ALL[i];
                    s.touch();
                })
                .key("toolbar-code-ec"),
                false,
            )
            .key("toolbar-code-correction"),
        );
    }
    out.child(
        strip_switch("Text underneath", o.caption, |s: &mut App| {
            s.code_opts.caption = !s.code_opts.caption;
            s.touch();
        })
        .key("toolbar-code-caption"),
    )
}

/// The Terminal-mode centre of the toolbar: compact horizontal Text size chips and the Print
/// live output switch, mirroring terminal_settings without its w_full stacked rows.
fn terminal_toolbar_controls(s: &App) -> El {
    row()
        .key("toolbar-terminal-controls")
        .gap(STRIP_GAP)
        .center_y()
        .flex_wrap()
        .child(
            strip_item(
                "Text size",
                choice_fit(&["Small", "Medium", "Large"], Some(s.term.size), |s, i| {
                    s.term.size = i;
                    s.touch();
                })
                .key("toolbar-term-size-choice"),
                false,
            )
            .key("toolbar-term-size"),
        )
        .child(
            strip_switch("Print live output", s.term.auto, |s: &mut App| {
                s.term.auto = !s.term.auto;
                s.touch();
            })
            .key("toolbar-term-live"),
        )
}

/// The Atelier contextual editor toolbar: one horizontal strip (8 pt 12 pt padding, 8 pt gap)
/// with the library toggle on the left, the mode's controls in the middle and the Print options
/// pill on the right. It wraps rather than clipping when the window is narrow.
#[allow(dead_code)]
pub(super) fn editor_toolbar(s: &App) -> El {
    let mut bar = row()
        .key("editor-toolbar")
        .w_full()
        .px(12.0)
        .py(8.0)
        .gap(8.0)
        .center_y()
        .flex_wrap()
        .radius(12.0)
        .fill(panel())
        .border(1.0, Color::WHITE.alpha(0.10))
        .child(library_toggle(s));
    bar = match s.mode {
        Mode::Text => bar.child(text_toolbar_controls(s)),
        Mode::Image => bar.child(image_toolbar_controls(s)),
        Mode::Codes => bar.child(code_toolbar_controls(s)),
        Mode::Terminal => bar.child(terminal_toolbar_controls(s)),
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
        .on_press(|s: &mut App| s.close_popover())
        .child(icon(&glyphs::CLOSE, 14.0).color(dim()).a11y_hidden())
}

/// The shared shell of every compact picker popover: a click-outside backdrop plus a panel
/// anchored below the editor toolbar, with a title and a close cross.
fn toolbar_popover_shell(width: f32, title: &str, body: El) -> El {
    let head = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(caption(title).grow(1.0).min_w(0.0))
        .child(toolbar_popover_close());
    let panel = col()
        .key("toolbar-popover")
        .role("dialog")
        .label(title.to_string())
        .anchored("editor-toolbar", rune::Side::Bottom, rune::Align::Start, 8.0)
        .w(width)
        .padding(16.0)
        .gap(10.0)
        .radius(12.0)
        .fill(panel())
        .border(1.0, style::control_border())
        .shadow(16.0, 40.0, Color::BLACK.alpha(0.45))
        .on_press(|_: &mut App| {})
        .child(head)
        .child(body);
    el()
        .key("toolbar-popover-layer")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .child(rune_kit::scrim("toolbar-popover-backdrop", |s: &mut App| s.close_popover()))
        .child(panel)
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
                .border(if on { 2.0 } else { 1.0 }, if on { coral() } else { Color::WHITE.alpha(0.08) });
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
                s.close_popover();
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
        .h(300.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(grid)
        .scroll_bar(kit());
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

/// The Pictograms popover: "None / Clear" followed by the forty-two vendored monochrome icons
/// in a scrollable grid. A press adds a pictogram to the ticket; Clear removes every placement.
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
    let scroll = col()
        .key("toolbar-icons-scroll")
        .w_full()
        .h(150.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(tiles)
        .scroll_bar(kit());
    col().w_full().gap(8.0).child(clear).child(scroll)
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
                        .on_press(move |s: &mut App| s.delete_preset(&del_name))
                        .child(icon(&glyphs::CLOSE, 12.0).color(dim()).a11y_hidden()),
                ),
        );
    }
    body = body.child(
        col()
            .key("toolbar-preset-scroll")
            .w_full()
            .max_h(180.0)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(list)
            .scroll_bar(kit()),
    );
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
    body.child(row().w_full().h(1.0).fill(Color::WHITE.alpha(0.08))).child(hardware)
}

/// The compact picker popover for the active Atelier popover, or None when no toolbar popover
/// is open (the Printers and App popovers belong to the top bar). Mount the returned element in
/// the root overlay layer.
#[allow(dead_code)]
pub(super) fn toolbar_popover(s: &App) -> Option<El> {
    let which = s.active_popover?;
    let (width, title, body) = match which {
        Popover::Fonts => (348.0, "Fonts", fonts_popover_body(s)),
        Popover::Frames => (340.0, "Frames", frames_popover_body(s)),
        Popover::Pictograms => (340.0, "Pictograms", pictograms_popover_body(s)),
        Popover::Presets => (300.0, "Presets", presets_popover_body(s)),
        Popover::PrintOpts => (300.0, "Print options", print_opts_popover_body(s)),
        _ => return None,
    };
    Some(toolbar_popover_shell(width, title, body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::FrameId;
    use crate::style;
    use rune::{El, col, row};

    fn toolbar_view(s: &App, _cx: &mut rune::Cx<App>) -> El {
        let body = col()
            .key("test-window")
            .w_full()
            .h_full()
            .padding(24.0)
            .gap(14.0)
            .gradient(style::bg_top(), style::bg_bottom())
            .child(row().key("top-bar").w_full().h(56.0))
            .child(editor_toolbar(s));
        let overlays: Vec<El> = toolbar_popover(s).into_iter().collect();
        rune_kit::root(body, overlays)
    }

    fn scene(setup: impl FnOnce(&mut App)) -> rune::Runtime<App> {
        let mut app = App::default();
        let waker: rune::Waker = std::sync::Arc::new(|| {});
        app.images = Some(rune::ImageCache::new(waker));
        app.drawer_open = false;
        setup(&mut app);
        let mut rt = rune::Runtime::new(app, toolbar_view, (1280.0, 940.0), rune::Env::new(false, 1.0));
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

    #[test]
    fn text_toolbar_exposes_picker_triggers_without_inline_font_chips() {
        let rt = scene(|s| {
            s.mode = Mode::Text;
            s.theme = Theme::Plain;
        });
        assert!(has_key(&rt, "editor-toolbar"), "the editor toolbar is missing");
        assert!(has_text(&rt, "▶ Themes"), "the closed library toggle should offer Themes");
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
        assert_eq!(rt.state.active_popover, None, "choosing a font closes the compact popover");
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
        assert!(rt.state.image_more_open, "More did not toggle the image fold open");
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
    fn codes_toolbar_is_compact_horizontal_and_matches_code_settings() {
        let mut rt = scene(|s| {
            s.mode = Mode::Codes;
            s.drawer_open = false;
        });
        let bar = rect_of(&rt, "editor-toolbar");
        assert!(has_key(&rt, "editor-toolbar"));
        assert!(has_key(&rt, "toolbar-code-controls"), "compact Codes controls are missing");
        assert!(!has_key(&rt, "toolbar-terminal-controls"));
        assert!(has_text(&rt, "Type"));
        for kind in CodeKind::ALL {
            assert!(has_text(&rt, kind.label()), "code kind {} is missing", kind.label());
        }
        assert!(has_key(&rt, "toolbar-code-kind"));
        assert!(has_text(&rt, "Correction"), "Correction should show for the default QR kind");
        assert!(has_key(&rt, "toolbar-code-ec"));
        assert!(has_text(&rt, "Text underneath"));
        assert!(has_key(&rt, "toolbar-code-caption"));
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

        // Switching to Code 128 hides Correction; back to QR brings it back.
        click_role_label(&mut rt, "radio", "Code 128");
        assert_eq!(rt.state.code_opts.kind, CodeKind::Code128);
        assert!(!has_key(&rt, "toolbar-code-ec"), "Correction must be hidden for non-QR codes");
        click_role_label(&mut rt, "radio", "QR");
        assert_eq!(rt.state.code_opts.kind, CodeKind::Qr);
        assert!(has_key(&rt, "toolbar-code-ec"), "Correction is missing when returning to QR");
        click_role_label(&mut rt, "radio", "H");
        assert_eq!(rt.state.code_opts.ec, EcLevel::High);
        assert!(rt.state.code_opts.caption);
        click_role_label(&mut rt, "switch", "Text underneath");
        assert!(!rt.state.code_opts.caption, "Text underneath did not toggle off");
    }

    #[test]
    fn terminal_toolbar_is_compact_horizontal_and_matches_terminal_settings() {
        let mut rt = scene(|s| {
            s.mode = Mode::Terminal;
            s.drawer_open = false;
        });
        let bar = rect_of(&rt, "editor-toolbar");
        assert!(has_key(&rt, "toolbar-terminal-controls"), "compact Terminal controls are missing");
        assert!(!has_key(&rt, "toolbar-code-controls"));
        assert!(has_text(&rt, "Text size"));
        for label in ["Small", "Medium", "Large"] {
            assert!(has_text(&rt, label), "terminal size {label} is missing");
        }
        assert!(has_key(&rt, "toolbar-term-size"));
        assert!(has_text(&rt, "Print live output"));
        assert!(has_key(&rt, "toolbar-term-live"));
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

        click_role_label(&mut rt, "radio", "Large");
        assert_eq!(rt.state.term.size, 2, "clicking Large did not set the terminal text size");
        assert!(rt.state.term.auto, "Print live output starts on");
        click_role_label(&mut rt, "switch", "Print live output");
        assert!(!rt.state.term.auto, "Print live output did not toggle off");
    }

    #[test]
    fn library_toggle_follows_mode_and_toggles_the_drawer() {
        let mut rt = scene(|s| {
            s.mode = Mode::Text;
            s.drawer_open = false;
        });
        assert!(has_text(&rt, "▶ Themes"));
        click_key(&mut rt, "toolbar-library-toggle");
        assert!(rt.state.drawer_open, "the library toggle did not open the drawer");
        assert!(has_text(&rt, "◀ Hide library"), "the open drawer label is missing");
        click_key(&mut rt, "toolbar-library-toggle");
        assert!(!rt.state.drawer_open, "the library toggle did not close the drawer");
        for (mode, label) in [(Mode::Image, "▶ Images"), (Mode::Codes, "▶ Templates"), (Mode::Terminal, "▶ CLI & MCP")] {
            let rt = scene(|s| {
                s.mode = mode;
                s.drawer_open = false;
            });
            assert!(has_text(&rt, label), "mode {mode:?} closed library label missing: {label}");
        }
    }
}
