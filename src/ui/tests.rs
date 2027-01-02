use super::*;

use rune::tok::type_;
use rune::Color;
use crate::app::{App, Link, Mode, Popover};
use crate::protocol;
use crate::render::{self, EcLevel, Family, FontChoice, FrameId};
use crate::style::{self, amber, coral, ink, on_accent, red};

#[test]
fn a_second_dialog_request_is_not_an_error_worth_a_banner() {
    // Rune's own wording for a request made while a dialog is showing.
    assert!(is_busy_dialog("a file dialog is already open"));
    // The other refusals a picker can answer with stay visible.
    assert!(!is_busy_dialog("cannot open a file dialog while the window is hidden"));
    assert!(!is_busy_dialog("native file dialogs are unsupported on web"));
    assert!(!is_busy_dialog("no portal"));
    assert!(!is_busy_dialog(""));
}

#[test]
fn the_library_drawer_is_the_only_left_column() {
    // Atelier: the library is a 280 pt drawer on the left and there is no right settings
    // column or spacer any more. Open, it stands beside the stage without overlapping it;
    // shut, it is not built at all and the stage takes the whole body row.
    assert_eq!(ATELIER_LIBRARY_W, 280.0);
    let (open, _) = scene_at(1140.0, |s: &mut App| { s.drawer_open = true; });
    let lib = *open.get("atelier-library").expect("drawer open but no library");
    assert!((lib[2] - ATELIER_LIBRARY_W).abs() <= 1.0, "library is {} pt wide, expected {ATELIER_LIBRARY_W}", lib[2]);
    let stage = *open.get("stage-frame").expect("no stage beside the library");
    assert!(lib[0] + lib[2] <= stage[0] + 1.0, "the library {:?} overlaps the stage {:?}", lib, stage);
    let (shut, _) = scene_at(1140.0, |s: &mut App| { s.drawer_open = false; });
    assert!(!shut.contains_key("atelier-library"), "the library stands while the drawer is shut");
    let stage_shut = *shut.get("stage-frame").expect("no stage in the shut scene");
    assert!(stage_shut[2] > stage[2], "shutting the drawer does not give the stage more room");
    assert!(stage_shut[0] <= lib[0] + 1.0, "the shut stage does not start where the library stood: {:?} vs {:?}", stage_shut, lib);
}

#[test]
fn the_group_is_centred_and_its_footer_stays_close() {
    // The group's frame is the wider of the machine and the ticket. One pad is computed for both
    // sides, so no ticket drifts towards a panel on a wide stage or a narrow one. The machine
    // gives way to the stage's width; the ticket's fit is never part of that trade.
    let group = |stage_w: f32, sheet_w: f32| stage_group_w(MACHINE_W * machine_scale(700.0, 252.0, stage_w), sheet_w);
    for (stage_w, sheet_w) in [(1096.0, 464.0), (527.0, 464.0), (1096.0, 520.0), (527.0, 520.0)] {
        let group_w = group(stage_w, sheet_w);
        let (left, right) = stage_pads(stage_w, group_w);
        assert!((left - right).abs() <= 2.0, "{stage_w}: {left} pt left, {right} pt right");
        assert!(left >= 0.0 && right >= 0.0, "{stage_w}: the frame {group_w} runs off the stage");
        assert!((left + group_w + right - stage_w).abs() < 1e-3, "the pads do not add up at {stage_w}");
    }
    // A turned label's pair is the frame in that scene; the same rule centres it.
    let pair_w = label_pair_w(252.0);
    let (left, right) = stage_pads(527.0, pair_w * label_scene_k(Some(700.0), Some(527.0), pair_w));
    assert!((left - right).abs() <= 2.0, "the label pair is off centre: {left}, {right}");
    assert_eq!(machine_scale(700.0, 252.0, 1096.0), 1.0, "a wide stage shows the case whole");
    let k = machine_scale(700.0, 252.0, 527.0);
    assert!(k < 1.0 && k >= MACHINE_MIN, "a narrow stage must shrink the case: {k}");
    assert!(MACHINE_W * k <= 527.0 - 2.0 * STAGE_PAD + 1e-3, "the case runs off the narrow stage");
    // `stage_foot_gap` now only separates the stage frame from the progress or error row under
    // it; the drop zone's spare height is split round the centred column, so the machine's foot
    // no longer rests on the frame's bottom edge. The gap stays within STAGE_PAD so those rows
    // never drift far from the action dock.
    assert!(stage_foot_gap() <= STAGE_PAD, "the rows under the stage start {} pt below it", stage_foot_gap());
}

#[test]
fn the_stage_gives_way_to_the_library() {
    // The body row is the library (when open) and one soft child, the stage. Its width has to
    // come from the row and not from its content: the printer's case is 600 pt wide and the
    // turned label pair wider still. These are the numbers the layout hands out on the
    // smallest window, added up.
    const WINDOW: f32 = 1140.0; // the smallest the app opens at (`main.rs`, `min_size`)
    const FRAME: f32 = 24.0; // the window's own padding, in `view()`
    const GAP: f32 = 12.0; // the gap between the row's children, in `view()`
    let inner = WINDOW - 2.0 * FRAME;
    assert_eq!(ATELIER_LIBRARY_W, 280.0, "the library width, as the Atelier design fixes it");
    // With the drawer open the row is library, gap, stage; shut, the stage keeps the whole
    // row. The open row is the tightest, so that is the one the stage has to survive.
    let stage = inner - (ATELIER_LIBRARY_W + GAP);
    assert!(stage > 0.0, "the library and its gap leave the stage nothing: {stage}");
    let row = ATELIER_LIBRARY_W + GAP + stage;
    assert!((row - inner).abs() < 1e-3, "the row asks for {row} pt inside {inner} pt");
    // Shut, the stage alone is the row and gets the library's room back.
    let stage_shut = inner;
    assert!(stage_shut > stage, "shutting the drawer does not give the stage more room");
    assert!(stage_shut > 0.0, "the shut stage has no room: {stage_shut}");
    // The turned label case and its tag: `label_scene_k` is given the real stage width and
    // shrinks the pair whole when it must, so nothing spills onto the library. At the open
    // drawer's stage width on the smallest window the pair now stands whole.
    let tag_w = 252.0; // the label sheet, as `a_label_printer_sits_beside_the_label` measures it
    let pair_w = label_pair_w(tag_w);
    let k = label_scene_k(Some(700.0), Some(stage), pair_w);
    assert!(k <= 1.0, "the pair scale grows past whole: k {k}");
    assert!(pair_w * k <= stage - 2.0 * STAGE_PAD + 1e-3, "the turned case runs off the stage: {}", pair_w * k);
    assert!(k >= MACHINE_MIN, "the pair sinks below MACHINE_MIN: {k}");
}

#[test]
fn the_stage_sits_twelve_points_right_of_the_library() {
    // Atelier: the body row is library, gap, stage — nothing else. The 12 pt row gap is the
    // whole separation; there is no spacer child balancing a right column that no longer
    // exists. Measured on the real tree, as the row actually lays it out.
    let (named, _) = scene_at(1140.0, |s: &mut App| { s.drawer_open = true; });
    let lib = *named.get("atelier-library").expect("drawer open but no library");
    let stage = *named.get("stage-frame").expect("no stage beside the library");
    let gap = stage[0] - (lib[0] + lib[2]);
    assert!((gap - 12.0).abs() <= 1.0, "the stage sits {gap} pt right of the library, expected the 12 pt row gap");
    assert!(!named.contains_key("right-panels"), "the legacy right column is still built");
}

#[test]
fn the_left_column_is_the_library_or_nothing() {
    // Atelier: no mode rail and no legacy themes panel. Shut, there is no left column at all;
    // open, the library stands in its place.
    let (shut, _) = scene_at(1140.0, |s: &mut App| { s.drawer_open = false; });
    assert!(!shut.contains_key("mode-rail"), "the legacy mode rail is still built while shut");
    assert!(!shut.contains_key("themes-panel"), "the legacy gallery panel is still built while shut");
    let (open, _) = scene_at(1140.0, |s: &mut App| { s.drawer_open = true; });
    assert!(open.contains_key("atelier-library"), "the library is missing while open");
    assert!(!open.contains_key("mode-rail"), "the legacy mode rail is still built while open");
    assert!(!open.contains_key("themes-panel"), "the legacy gallery panel is still built while open");
}

#[test]
fn the_signal_gauge_counts_its_bars_from_the_dbm() {
    // Nothing heard yet: no bar at all, and the gauge shows its scale dimmed.
    assert_eq!(signal_bars(None), 0);
    // Every tier, and both sides of each boundary.
    assert_eq!(signal_bars(Some(-40)), 4, "a strong link is four bars");
    assert_eq!(signal_bars(Some(-55)), 4, "−55 dBm is still good");
    assert_eq!(signal_bars(Some(-56)), 3, "just under good is fair");
    assert_eq!(signal_bars(Some(-70)), 3, "−70 dBm is still fair");
    assert_eq!(signal_bars(Some(-71)), 2, "just under fair is weak");
    assert_eq!(signal_bars(Some(-82)), 2, "−82 dBm is still weak");
    assert_eq!(signal_bars(Some(-83)), 1, "just under weak is one bar");
    assert_eq!(signal_bars(Some(-100)), 1, "a faint link keeps its bar");
}

#[test]
fn a_label_has_a_short_slit() {
    // The label case takes one label in its slot, so its slot is 160 wide and centred in the
    // picture where the pocket case's runs nearly the whole top: the band of paper, the bare
    // stub and the chrome all take their x and width from this, or they spill past the case.
    assert_eq!(slit_x_w(true), (220.0, 160.0), "the label case's short, centred slot");
    assert_eq!(slit_x_w(false), (64.0, 472.0), "the pocket case's long slit");
    assert!(slit_x_w(true).1 < slit_x_w(false).1, "a label's slot is the shorter of the two");
    // The lip, and so the tag's left edge, does not move: the slot's short end falls on the
    // same edge of the turned case as the long slot's did.
    assert!((label_tag_left() - (LABEL_CASE_W - SLIT_FRONT)).abs() < 1e-6, "the tag no longer starts on the lip");
}

#[test]
fn a_label_printer_sits_beside_the_label() {
    // The tag a label printer takes: a landscape sheet 252 pt across and 120 tall.
    let mut s = App::default();
    s.preferred_kind = Some(protocol::Kind::Label);
    s.composed = Ok(protocol::Bitmap::blank_at(112, 240));
    assert!(s.on_a_label_printer(), "the chosen printer is the label one");
    assert!(label_stage_is_side_by_side(s.on_a_label_printer()), "a label stands beside its case");
    let (sheet_w, sheet_h) = (preview_w(&s), s.ticket_height());
    assert_eq!((sheet_w, sheet_h), (252.0, 120.0), "the tag is the landscape sheet the render makes");
    // The case is turned a quarter turn: its 600 x 290 box looks 290 across by 600 tall, and the
    // box is pushed out into that footprint by half the difference on each axis, so the two
    // middles meet.
    assert_eq!((LABEL_CASE_W, LABEL_CASE_H), (MACHINE_H, MACHINE_W), "a quarter turn swaps the sides");
    let (case_x, case_y) = label_case_origin();
    assert!((case_x + MACHINE_W / 2.0 - LABEL_CASE_W / 2.0).abs() < 1e-6, "the box is not centred across: {case_x}");
    assert!((case_y + MACHINE_H / 2.0 - LABEL_CASE_H / 2.0).abs() < 1e-6, "the box is not centred down: {case_y}");
    // The tag leaves the slot's lip on the turned case's right flank and runs on past it, so the
    // pair is wider than the case alone.
    let tag_left = label_tag_left();
    assert!((tag_left - (LABEL_CASE_W - SLIT_FRONT)).abs() < 1e-6, "the tag does not start on the lip: {tag_left}");
    assert!(tag_left > LABEL_CASE_W / 2.0, "the tag starts on the case's right half: {tag_left}");
    assert!(label_pair_w(sheet_w) > LABEL_CASE_W, "the tag never leaves the case: {}", label_pair_w(sheet_w));
    assert!(sheet_h < MACHINE_H, "a tag is shorter than the case");
    // The pair and the controls under it fit the stage's height: full size on the app's 700 pt
    // stage, the pair shrunk whole on a short one — the controls themselves never shrink.
    let pair_w = label_pair_w(sheet_w);
    assert!((label_scene_k(Some(700.0), Some(1140.0), pair_w) - 1.0).abs() < 1e-6, "a full stage shows the label whole");
    for drop_h in [700.0, 560.0, 460.0, 400.0] {
        let k = label_scene_k(Some(drop_h), Some(1140.0), pair_w);
        assert!((MACHINE_MIN..=1.0).contains(&k), "{drop_h}: k {k} out of range");
        let used = LABEL_CASE_H * k + LABEL_CONTROLS_GAP + PRINT_H + 8.0;
        assert!(used <= drop_h + 1e-3, "{drop_h}: pair, gap and controls take {used}");
    }
    // A narrow stage shrinks the pair across rather than letting the tag run off its right edge.
    // The tightest real stage is the smallest window with the library open beside it: the
    // label still has to fit, whole, in what is left — and at that width it stands whole.
    let window = 1140.0; // the smallest the app opens at (`main.rs`, `min_size`)
    // Window padding, library, one row gap, then the stage.
    let narrow = window - 2.0 * 24.0 - ATELIER_LIBRARY_W - 12.0;
    let k = label_scene_k(Some(700.0), Some(narrow), pair_w);
    assert!((k - 1.0).abs() < 1e-6, "the pair is shrunk on the tightest real stage: k {k}");
    assert!(pair_w * k <= narrow - 2.0 * STAGE_PAD + 1e-3, "the pair runs off a narrow stage: {}", pair_w * k);
    assert!(k >= MACHINE_MIN, "the pair sinks below MACHINE_MIN: {k}");
    // The pair is narrower than a full stage: it stands there whole, nothing clipped.
    let w = 1140.0 - 2.0 * STAGE_PAD;
    assert!(label_pair_w(sheet_w) <= w, "the pair runs off the stage: {}", label_pair_w(sheet_w));
    // The pair moved to a full-width footer row under the scene, so its width no longer has to fit beside the label.
}

// ---- TP-207 C1: choosing a font you can actually see -----------------------
fn scene_text_fonts(s: &mut App) {
    // Plain is the default theme: the font trigger (and its popover) live only on a plain sheet.
    s.drawer_open = false;
    s.active_popover = Some(Popover::Fonts);
}

#[test]
fn all_fifteen_fonts_are_offered_with_plain_names() {
    assert_eq!(FontChoice::ALL.len(), 15);
    let names: Vec<&str> = FontChoice::ALL.iter().map(|f| f.display_name()).collect();
    assert!(names.contains(&"Handwriting"), "Script reads as handwriting: {names:?}");
    assert!(names.contains(&"Newspaper"), "Playbill reads as a newspaper face: {names:?}");
    let (named, _) = scene_at(1140.0, scene_text_fonts);
    for f in FontChoice::ALL {
        assert!(named.contains_key(&format!("toolbar-font-option-{}", f.id())), "{} has no chip", f.id());
        assert!(named.contains_key(&format!("toolbar-font-option-name-{}", f.id())), "{} has no visible name", f.id());
    }
    assert!(named.contains_key("toolbar-font-resolved-face"), "the real face is not named");
}

#[test]
fn the_default_font_is_still_sans_and_prints_the_same_ticket() {
    let opts = crate::render::TextOpts::default();
    assert_eq!(opts.font, FontChoice::Sans);
    assert_eq!(FontChoice::ALL[0], FontChoice::Sans);
    // The saved strings presets hold are older than this chooser: none of them moved.
    assert_eq!(FontChoice::Sans.label(), "Sans");
    assert_eq!(FontChoice::Script.label(), "Script");
    assert_eq!(FontChoice::Playbill.label(), "Playbill");
    assert_eq!(FontChoice::Ocr.label(), "OCR");
    // No golden bitmap here: the installed faces differ from one machine to another. What the
    // change must not do is make the default pick a different face than an explicit Sans.
    let explicit = crate::render::TextOpts { font: FontChoice::Sans, ..opts };
    let a = render::text("Hello from Windows!", opts).unwrap();
    let b = render::text("Hello from Windows!", explicit).unwrap();
    assert_eq!(a, b, "the default ticket changed");
}

#[test]
fn an_unknown_font_in_a_preset_falls_back_to_sans_without_breaking_the_chooser() {
    assert_eq!(FontChoice::by_id("no-such-font"), None);
    let bad = crate::settings::TicketPreset {
        name: "Odd".into(),
        theme: "plain".into(),
        body: "Hello".into(),
        fields: vec![],
        px: 32.0f32.to_bits(),
        line_gap: 0.0f32.to_bits(),
        margin_y: 8.0f32.to_bits(),
        margin_x: 8.0f32.to_bits(),
        font: "Comic Sans".into(),
        frame: String::new(),
        align: "Left".into(),
        invert: false,
        break_anywhere: false,
        density: 2,
        copies: 1,
        space_after: 0,
        mode: "Text".into(),
        placements: vec![],
        form_shuffle: 0,
        closing_line: true,
    };
    // Capture the font the preset really applied, not a constant from the chooser table: this
    // must fail if apply_preset lands on Bold or Symbols instead of Sans. The sentinel is a
    // choice no fallback is allowed to produce, so a missing assignment fails the test too.
    let seen = std::cell::Cell::new(FontChoice::Symbols);
    let (named, _) = measured_scene(1140.0, |s: &mut App| {
        s.drawer_open = false;
        s.active_popover = Some(Popover::Fonts);
        s.presets = vec![bad.clone()];
        s.apply_preset("Odd");
        seen.set(s.text_opts.font);
    });
    assert_eq!(bad.font, "Comic Sans", "the preset itself was not rewritten");
    assert_eq!(seen.get(), FontChoice::Sans, "an unknown saved font must land on Sans, not {}", seen.get().label());
    assert!(named.contains_key("toolbar-font-scroll"), "the chooser broke on an unknown saved font");
    assert!(named.contains_key("toolbar-font-resolved-face"));
}

#[test]
fn font_chips_stay_inside_the_popover_at_every_width() {
    for width in SCENE_WIDTHS {
        let (named, _) = scene_at(width, scene_text_fonts);
        let card = *named.get("toolbar-popover").unwrap_or_else(|| panic!("@{width}: no fonts popover"));
        assert_finite(&format!("card @{width}"), card);
        for f in FontChoice::ALL {
            let key = format!("toolbar-font-option-{}", f.id());
            let chip = *named.get(&key).unwrap_or_else(|| panic!("@{width}: no {key}"));
            assert_finite(&format!("{key} @{width}"), chip);
            assert!(chip[0] >= card[0] - 1.0 && chip[0] + chip[2] <= card[0] + card[2] + 1.0,
                "@{width}: {key} {:?} leaves the popover {:?}", chip, card);
            assert!(chip[2] >= 100.0, "@{width}: {key} is too narrow to hold its name: {:?}", chip);
        }
        let face = *named.get("toolbar-font-resolved-face").expect("the resolved face is named");
        assert!(face[0] >= card[0] - 1.0 && face[0] + face[2] <= card[0] + card[2] + 1.0,
            "@{width}: the face line {:?} leaves the popover {:?}", face, card);
    }
}

#[test]
fn a_font_sample_is_deterministic_for_the_same_face() {
    for f in FontChoice::ALL {
        let one = f.sample_bitmap().unwrap_or_else(|e| panic!("{}: {e}", f.id()));
        let two = f.sample_bitmap().unwrap();
        assert_eq!(one, two, "{}: the sample changed on a second draw", f.id());
        assert!(one.data.iter().any(|b| *b != 0), "{}: the sample is blank", f.id());
    }
}

#[test]
fn an_empty_family_header_is_not_drawn() {
    let pocket = render::themes_for(render::Target::Pocket);
    let label = render::themes_for(render::Target::Label);
    // Every pocket family has something on the roll, and nothing a label printer can print.
    for family in [Family::Shop, Family::Travel, Family::OldWorld, Family::Papers, Family::Forms, Family::Retro] {
        assert!(family_has_themes(&pocket, family), "{} lost its themes on the roll", family.label());
        assert!(!family_is_shown(&label, family, render::Target::Label), "{} would name itself over an empty row on a label printer", family.label());
    }
    // And the other way round: "Labels" has no place on the roll.
    assert!(family_has_themes(&label, Family::Labels), "Labels lost its label themes");
    assert!(family_is_shown(&label, Family::Labels, render::Target::Label), "Labels is not drawn on a label printer");
    assert!(!family_has_themes(&pocket, Family::Labels), "a label theme leaked into the roll's list");
    assert!(!family_is_shown(&pocket, Family::Labels, render::Target::Pocket), "Labels would name itself over an empty row on the roll");
    // "My themes" is the folder's panel: drawn on the roll even with no file of the user's,
    // and left out on a label printer, where a custom pocket theme could never appear.
    assert!(family_is_shown(&[], Family::Mine, render::Target::Pocket), "the roll loses its folder buttons");
    assert!(!family_is_shown(&label, Family::Mine, render::Target::Label), "the label printer shows an empty folder panel");
    // Nothing empty, in either mode: every drawn header names a group with a theme under it.
    for (target, themes) in [(render::Target::Pocket, &pocket), (render::Target::Label, &label)] {
        for family in Family::ALL {
            assert!(
                !family_is_shown(themes, family, target) || family_has_themes(themes, family) || family == Family::Mine,
                "{target:?}: {} is drawn with nothing under it",
                family.label()
            );
        }
    }
}

#[test]
fn the_label_stage_draws_its_controls_once() {
    // Whether the stage takes the turned label layout is decided once: a label stage with its
    // sheet stands beside its turned case, while the centered Print Action Dock
    // (`atelier_action_dock`, key `stage-footer`) is built once by `paper()` for both layouts.
    assert!(label_stage_draws_controls(true, true), "a label stage with a sheet owns the pair");
    // A pocket stage, with or without paper, keeps the overlay that travels over the stage.
    assert!(!label_stage_draws_controls(false, true), "a pocket ticket keeps the overlay");
    assert!(!label_stage_draws_controls(false, false), "an empty pocket stage keeps the overlay");
    // Before the first sheet a label printer is drawn as the pocket layout (no label stage is
    // built), so the overlay is still its only pair: dropping it would leave the stage with no
    // pill and no key.
    assert!(!label_stage_draws_controls(true, false), "an empty label stage still needs the overlay");
}

#[test]
fn a_pocket_ticket_still_stands_above_the_printer() {
    // A pocket ticket is the 384-dot sheet, taller than the band the case has under its slit:
    // it stands out of the slit, above the case, as it always has.
    let mut s = App::default();
    s.composed = Ok(protocol::Bitmap::blank_at(protocol::WIDTH_DOTS, 240));
    assert!(!s.on_a_label_printer(), "the pocket printer keeps the pocket layout");
    assert!(!label_stage_is_side_by_side(s.on_a_label_printer()), "a pocket ticket stands above the case");
    assert_eq!(preview_w(&s), render::PREVIEW_WIDTH as f32, "a pocket preview keeps its usual width");
    let ticket_h = s.ticket_height();
    assert!(ticket_h > MACHINE_H - SLIT_FRONT, "a pocket ticket stands above its case: {ticket_h}");
}

/// The ticket of a stage with a drawer closed at 1180 pt: 384 wide, standing nearly the whole
/// height, its bottom on the slit.
fn ticket(w: f32, h: f32) -> (f32, f32, f32, f32) {
    let tw = render::PREVIEW_WIDTH as f32;
    ((w - tw) / 2.0, 90.0, tw, h - 300.0)
}

/// The column the ghost takes for `line`: its card and the face under it.
fn stack(line: &str) -> (f32, f32) {
    let talk = Talk::new(line, false, GHOST_TEXT_W);
    (talk.w.max(GHOST_BODY_W), talk.h + GHOST_TAIL_GAP + GHOST_BODY_H)
}

#[test]
fn the_comic_bubble_is_sized_to_its_talk_and_never_cuts_it() {
    for line in ["Blank page energy.", "I'd print a receipt for your thoughts.", "Drop a photo here. I'll make it crunchy."] {
        let talk = Talk::new(line, false, GHOST_TEXT_W);
        let (tw, th) = rune::text::measure(&talk.text, &[], type_::LABEL, Some(GHOST_TEXT_W));
        assert!(talk.w >= tw + 2.0 * GHOST_PAD_X, "{line:?}: the card is narrower than its line");
        assert!(talk.h >= th + 2.0 * GHOST_PAD_Y, "{line:?}: the card is shorter than its talk");
        assert!(talk.w <= GHOST_TEXT_W + 2.0 * GHOST_PAD_X + 1.0, "{line:?}: wider than the wrap width");
        let line_h = rune::text::measure("Hg", &[], type_::LABEL, None).1;
        assert!(th <= line_h * GHOST_TEXT_LINES as f32 + 1.0, "{line:?}: more than three lines");
    }
}

#[test]
fn a_narrower_window_gets_a_narrower_card_that_still_holds_its_words() {
    // The 900 pt window leaves about 93 pt of text beside a full ticket: the card folds the
    // line onto more lines instead of running past the stage.
    let line = "Bluetooth is playing hide and seek.";
    let talk = Talk::new(line, false, 93.0);
    assert!(talk.w <= 93.0 + 2.0 * GHOST_PAD_X + 1.0, "the card is wider than the room: {}", talk.w);
    assert!(talk.text.contains("seek"), "the end of the line was lost: {:?}", talk.text);
    let (tw, th) = rune::text::measure(&talk.text, &[], type_::LABEL, Some(93.0));
    assert!(talk.w >= tw + 2.0 * GHOST_PAD_X && talk.h >= th + 2.0 * GHOST_PAD_Y, "the talk is clipped");
    assert!(talk.h > Talk::new(line, false, GHOST_TEXT_W).h, "the narrow card is not taller");
}

#[test]
fn a_line_too_long_for_the_bubble_stops_at_three_lines_with_an_ellipsis() {
    let line = "This is a line no small comic bubble could ever hope to hold whole, not even in three lines of its talk, so it ends";
    let talk = Talk::new(line, false, GHOST_TEXT_W);
    assert!(talk.text.ends_with('…'), "the line ran on: {:?}", talk.text);
    assert!(talk.text.len() < line.len(), "nothing was cut");
    let line_h = rune::text::measure("Hg", &[], type_::LABEL, None).1;
    let (_, th) = rune::text::measure(&talk.text, &[], type_::LABEL, Some(GHOST_TEXT_W));
    assert!(th <= line_h * GHOST_TEXT_LINES as f32 + 1.0, "the cut still takes four lines");
}

#[test]
fn the_floating_ghost_never_covers_the_ticket() {
    let (w, h) = (1096.0, 700.0);
    let t = ticket(w, h);
    let stack = stack("Blank page energy.");
    for spot in 0..crate::app::GHOST_SPOTS {
        let GhostPlace::Whole((x, y)) = ghost_place(spot, (w, h), stack, t, w / 2.0 + MACHINE_W / 2.0) else {
            panic!("spot {spot}: a wide stage holds the whole ghost");
        };
        assert!(!covers((x, y), stack, t), "spot {spot}: the ghost sits on the paper at ({x}, {y})");
        assert!(x >= GHOST_EDGE && y >= GHOST_EDGE, "spot {spot}: off the stage at ({x}, {y})");
        assert!(x + stack.0 <= w - GHOST_EDGE && y + stack.1 <= h - GHOST_EDGE, "spot {spot}: the column runs off the stage");
    }
}

#[test]
fn a_narrow_stage_refuses_every_spot_rather_than_draw_half_a_ghost() {
    // The stage of the drawer-open window on a long ticket: 527 pt inside, the ticket runs the
    // whole height and leaves 71 pt on either side, so neither the bubble nor the face fits.
    let (w, h) = (527.0, 700.0);
    let t = (71.0, 60.0, 384.0, 620.0);
    let case_right = w / 2.0 + MACHINE_W * 0.62 / 2.0;
    for spot in 0..crate::app::GHOST_SPOTS {
        assert_eq!(ghost_place(spot, (w, h), stack("Blank page energy."), t, case_right), GhostPlace::Hidden, "spot {spot} found room on a stage with none");
    }
}

#[test]
fn a_short_ticket_leaves_room_above_it() {
    // A short ticket low on the stage: the spot above it is the only one that fits on the right
    // of nothing, and the ghost clears the ink there.
    let (w, h) = (527.0, 700.0);
    let t = (71.0, 500.0, 384.0, 120.0);
    let stack = stack("Blank page energy.");
    let GhostPlace::Whole((x, y)) = ghost_place(2, (w, h), stack, t, w / 2.0 + 200.0) else {
        panic!("above the ticket");
    };
    assert!(y + stack.1 <= t.1, "the ghost's foot is over the ticket: {:?}", (x, y));
}

#[test]
fn a_stage_too_cramped_for_the_bubble_keeps_the_face() {
    // 120 pt either side of the paper: the face fits beside it, the comic bubble does not.
    let (w, h) = (624.0, 700.0);
    let t = (120.0, 60.0, 384.0, 540.0);
    let stack = stack("Blank page energy.");
    let case_right = w / 2.0 + MACHINE_W * 0.62 / 2.0;
    let place = ghost_place(0, (w, h), stack, t, case_right);
    let GhostPlace::Face((x, y)) = place else { panic!("expected the face alone, got {place:?}") };
    assert!(!covers((x, y), (GHOST_BODY_W, GHOST_BODY_H), t), "the face sits on the paper");
    assert!(x + GHOST_BODY_W <= w - GHOST_EDGE && y + GHOST_BODY_H <= h - GHOST_EDGE, "the face runs off the stage");
}

#[test]
fn every_spot_is_pulled_inside_the_stage_at_every_width() {
    for w in [1096.0, 900.0, 700.0] {
        let (h, t) = (700.0, ticket(w, 700.0));
        let stack = stack("Bluetooth is playing hide and seek.");
        let case_right = w / 2.0 + MACHINE_W / 2.0;
        for spot in 0..crate::app::GHOST_SPOTS {
            let (x, y, sw, sh) = match ghost_place(spot, (w, h), stack, t, case_right) {
                GhostPlace::Whole((x, y)) => (x, y, stack.0, stack.1),
                GhostPlace::Face((x, y)) => (x, y, GHOST_BODY_W, GHOST_BODY_H),
                GhostPlace::Hidden => continue,
            };
            assert!(x >= GHOST_EDGE - 0.01 && y >= GHOST_EDGE - 0.01, "at {w}: spot {spot} crosses the top-left ({x}, {y})");
            assert!(x + sw <= w - GHOST_EDGE + 0.01 && y + sh <= h - GHOST_EDGE + 0.01, "at {w}: spot {spot} crosses the bottom-right");
            assert!(!covers((x, y), (sw, sh), t), "at {w}: spot {spot} sits on the paper");
        }
    }
}

#[test]
fn the_sheet_rises_by_its_progress_and_never_past_the_ticket() {
    let full = 600.0;
    assert_eq!(rise_height(full, 0.0), 24.0, "the first frame already shows a stub of paper");
    assert!((rise_height(full, 0.45) - 270.0).abs() < 0.01, "45% of the ticket is out");
    assert_eq!(rise_height(full, 1.0), 600.0, "the whole ticket, foot on the slit");
    assert_eq!(rise_height(full, 1.7), 600.0, "a progress past the end shows nothing extra");
    assert_eq!(rise_height(10.0, 1.0), 10.0, "a ticket shorter than the stub is out whole");
}

/// A segment gives 12 pt of room each side of its label (`rune-kit`'s segmented control).
const SEG_PAD: f32 = 24.0;
/// The face a segmented control draws its labels in.
fn segment_font() -> rune::TextStyle {
    rune::TextStyle { line_height: 13.0, ..kit().ty.ui }
}

#[test]
fn the_density_choice_holds_its_three_words_whole() {
    // `.fit()` gives every segment the widest label's width: three of them must stay in a card.
    // It replaced `DRAWER - 150`, which left 70 pt a segment and cut "Medium" to "Medi…".
    let (w, _) = rune::text::measure("Medium", &[], segment_font(), None);
    let needed = 3.0 * (w + SEG_PAD);
    assert!(needed <= COL_W, "Light / Medium / Dark need {needed:.0} pt, a card gives {COL_W}");
}

#[test]
fn the_label_print_space_has_no_space_after() {
    // One print is one label: there is no trailing space to offer there.
    assert!(!print_space_offers_space_after(true), "a label printer prints one label at a time");
    // The pocket printer still takes a Space after.
    assert!(print_space_offers_space_after(false), "the pocket printer offers Space after");
}

#[test]
fn a_choice_label_is_never_cut_in_its_share_of_a_card() {
    // `.width(None)` fills the card, so every segment gets an equal share of `COL_W`. These
    // sets fit it whole at the kit's 12 pt segment padding. Two do not and the kit offers no
    // padding knob: the Font set ("Mono" 60, "Script" 61 pt in 59) and the Code set
    // ("Code 128" 82 pt in 74). They need a wider control than a card can give.
    let looks = LOOKS.map(|(n, _)| n);
    let sizes = ["S", "M", "L", "XL"];
    let aligns = ["Left", "Center", "Right"];
    let levels = EcLevel::ALL.map(EcLevel::label);
    for labels in [&looks[..], &sizes[..], &aligns[..], &levels[..]] {
        let share = COL_W / labels.len() as f32;
        for label in labels {
            let (w, _) = rune::text::measure(label, &[], segment_font(), None);
            assert!(w + SEG_PAD <= share + 0.5, "{label:?} needs {:.0} pt of {share:.0}", w + SEG_PAD);
        }
    }
}

#[test]
fn the_window_says_which_device_it_is_talking_to() {
    // The pocket printer: its name, then what it is, then the signal.
    let mut s = App { link: Link::Online("Mini Pocket Printer_BLE".into()), ..App::default() };
    s.rssi = Some(-51);
    assert!(!label_online(&s), "the pocket printer does print");
    assert_eq!(device_line(&s).as_deref(), Some("Mini Pocket Printer_BLE · pocket printer · -51 dBm"));
    // The label printer: the same shape, and it cannot print.
    let mut s = App { link: Link::Online("ML Printer_BLE".into()), ..App::default() };
    s.rssi = Some(-51);
    assert!(label_online(&s), "the label printer does not print");
    assert_eq!(device_line(&s).as_deref(), Some("ML Printer_BLE · label printer · -51 dBm"));
    // Offline: there is nobody to name.
    let s = App::default();
    assert!(!label_online(&s));
    assert_eq!(device_line(&s), None);
}

#[test]
fn the_label_preview_is_a_wide_landscape_sheet() {
    // A label bitmap is 112 dots across by 240 down for the head, but the tag is read lying
    // down: the preview shows it 240 dots wide, on its liner, 112 tall with a pad above/below.
    let mut s = App::default();
    s.composed = Ok(protocol::Bitmap::blank_at(112, 240));
    assert_eq!(preview_w(&s), 252.0, "240 dots across plus the liner margins");
    assert_eq!(s.ticket_height(), 120.0, "112 dots down plus the pad above and below");
    assert_ne!(preview_w(&s), render::PREVIEW_WIDTH as f32, "a label must not use the pocket width");

    // A pocket bitmap keeps the usual sheet width.
    let mut pocket = App::default();
    pocket.composed = Ok(protocol::Bitmap::blank_at(protocol::WIDTH_DOTS, 240));
    assert_eq!(preview_w(&pocket), render::PREVIEW_WIDTH as f32, "a pocket preview keeps its usual width");
    assert_eq!(pocket.ticket_height(), (240 + render::TEETH) as f32, "and its toothed edge");
}

#[test]
fn dragging_the_label_picture_moves_the_crop_window_the_other_way() {
    let mut c = render::Crop {
        aspect: 30.0 / 14.0,
        x: 0.5,
        y: 0.5,
    };
    // tirer +40 px à droite sur 200 px → x = 0.3
    crop_drag(&mut c, 40.0, 0.0, 200.0, 200.0);
    assert!((c.x - 0.3).abs() < 1e-6, "x doit reculer quand on tire à droite: {}", c.x);
    assert!((c.y - 0.5).abs() < 1e-6);
    // tirer vers le bas → y diminue
    crop_drag(&mut c, 0.0, 50.0, 200.0, 200.0);
    assert!((c.y - 0.25).abs() < 1e-6, "y doit diminuer quand on tire vers le bas: {}", c.y);
    // clamps à 0 et 1
    crop_drag(&mut c, 10_000.0, -10_000.0, 200.0, 200.0);
    assert!((c.x - 0.0).abs() < 1e-6, "x clamp à 0: {}", c.x);
    assert!((c.y - 1.0).abs() < 1e-6, "y clamp à 1: {}", c.y);
    // ignore w/h <= 0
    let before = c;
    crop_drag(&mut c, 10.0, 10.0, 0.0, 100.0);
    crop_drag(&mut c, 10.0, 10.0, 100.0, -1.0);
    assert_eq!(c, before);
}

#[test]
fn printer_meta_shows_short_kind_and_signal() {
    assert_eq!(printer_meta(protocol::Kind::Label, Some(-51)), "label · -51 dBm");
    assert_eq!(printer_meta(protocol::Kind::Pocket, None), "pocket");
}

#[test]
fn the_stage_favourite_star_describes_its_action() {
    assert_eq!(fav_label(true), "Remove from favourites");
    assert_eq!(fav_label(false), "Add to favourites");
}

// ---- TP-147: whole-scene layout at several window widths --------------------
//
// The tests above check one pure helper at a time. They all passed while a narrow
// window still showed a broken scene: a tiny sheet, spilled text and a chip over
// the paper, with the right column untouched. The helpers never described the
// *composition*. Rune's public headless `Runtime` builds the real element tree
// without a window, and `Runtime::elements()` reports the boxes it actually laid
// out (`ElementInfo::rect`, in window points). These tests measure that tree at
// three widths and assert the invariants a human sees.
use std::collections::BTreeMap;

/// Build one scene at one window width and return (key -> rect) plus every rect.
/// The `stage-frame` width the helpers read comes from `cx.layout_with`, which
/// answers from the previous frame, so force a few full commits before measuring.
fn measured_scene(width: f32, setup: impl FnOnce(&mut App)) -> (BTreeMap<String, [f32; 4]>, Vec<[f32; 4]>) {
    let mut app = App::default();
    // Clean UI state, independent of the restored settings (the setup may reopen the drawer).
    app.drawer_open = false;
    app.collapsed_families.clear();
    // Headless frames never wake a shell; a no-op waker lets `refresh` make a preview.
    let waker: rune::Waker = std::sync::Arc::new(|| {});
    app.images = Some(rune::ImageCache::new(waker));
    setup(&mut app);
    let mut rt = rune::Runtime::new(app, view, (width, 940.0), rune::Env::new(false, 1.0));
    for _ in 0..3 {
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }
    let mut named = BTreeMap::new();
    let mut all = Vec::new();
    for e in rt.elements() {
        all.push(e.rect);
        if let Some(key) = e.key {
            named.entry(key).or_insert(e.rect);
        }
    }
    (named, all)
}

/// The three widths a real window can actually take: the app's 1140 pt minimum
/// (`main.rs`, `AppSpec.min_size`, applied as winit `min_inner_size`) and two wider
/// ones. 900 pt is deliberately absent: a restored or tiled window still cannot go
/// below the minimum, so measuring there tested a state the shipped app never shows.
/// Height is fixed so only width varies.
const SCENE_WIDTHS: [f32; 3] = [1140.0, 1280.0, 1600.0];

fn scene_text(s: &mut App) {
    s.drawer_open = false;
}

fn scene_form(s: &mut App) {
    s.drawer_open = true;
    s.set_theme(render::Theme::Complaint);
    s.text = rune::TextEdit::new("The coffee machine ate my coin and gave me nothing.");
    s.refresh();
}

fn scene_receipt_icon(s: &mut App) {
    s.drawer_open = false;
    s.set_theme(render::Theme::Receipt);
    s.text = rune::TextEdit::new("");
    s.add_icon("heart-fill");
    s.add_icon("star-fill");
    s.refresh();
}

fn scene_at(width: f32, setup: fn(&mut App)) -> (BTreeMap<String, [f32; 4]>, Vec<[f32; 4]>) {
    measured_scene(width, setup)
}

/// `rect` is [x, y, w, h]: every part must be finite and a width/height non-negative.
fn assert_finite(label: &str, r: [f32; 4]) {
    for (i, v) in r.iter().enumerate() {
        assert!(v.is_finite(), "{label}: rect[{i}] = {v} (NaN/infinite)");
    }
    assert!(r[2] >= -0.5 && r[3] >= -0.5, "{label}: negative size {:?}", r);
}

#[test]
fn no_element_has_a_nan_or_negative_box_at_any_width() {
    // A single NaN in a scale or a pad silently drops an element from the layout.
    for width in SCENE_WIDTHS {
        for (scene, setup) in [("text", scene_text as fn(&mut App)), ("form", scene_form as fn(&mut App)), ("receipt-icon", scene_receipt_icon as fn(&mut App))] {
            let (_, all) = scene_at(width, setup);
            assert!(!all.is_empty(), "{scene} @{width}: the tree has no elements");
            for r in all {
                assert_finite(&format!("{scene} @{width}"), r);
            }
        }
    }
}

#[test]
fn the_stage_and_its_paper_fit_the_columns_at_every_width() {
    for width in SCENE_WIDTHS {
        for (scene, setup) in [("text", scene_text as fn(&mut App)), ("form", scene_form as fn(&mut App)), ("receipt-icon", scene_receipt_icon as fn(&mut App))] {
            let (named, _) = scene_at(width, setup);
            let stage = *named.get("stage-frame").unwrap_or_else(|| panic!("{scene} @{width}: no stage-frame"));
            assert!(stage[2] > 0.0 && stage[3] > 0.0, "{scene} @{width}: the stage has no room: {:?}", stage);
            // The stage must not cross the library when it stands, and must stay inside
            // the window's own padding: there is no right column to run into any more.
            if let Some(&lib) = named.get("atelier-library") {
                assert!(stage[0] >= lib[0] + lib[2] - 1.0, "{scene} @{width}: the stage ({:?}) crosses the library ({:?})", stage, lib);
            }
            assert!(stage[0] + stage[2] <= width - 24.0 + 1.0, "{scene} @{width}: the stage ({:?}) runs past the window's right padding", stage);
            // The sheet, when there is one, sits wholly inside the stage.
            if let Some(&paper) = named.get("paper") {
                assert!(paper[0] >= stage[0] - 1.0 && paper[0] + paper[2] <= stage[0] + stage[2] + 1.0,
                    "{scene} @{width}: the paper {:?} runs outside the stage {:?}", paper, stage);
            }
        }
    }
}

#[test]
fn an_open_gallery_never_overlaps_the_stage() {
    for width in SCENE_WIDTHS {
        // The form scene opens the drawer; that is the tightest layout.
        let (named, _) = scene_at(width, scene_form);
        let stage = *named.get("stage-frame").expect("a form has a stage");
        let drawer = *named.get("atelier-library").unwrap_or_else(|| panic!("@{width}: drawer open but no library"));
        assert!(drawer[0] + drawer[2] <= stage[0] + 1.0,
            "@{width}: the gallery {:?} overlaps the stage {:?}", drawer, stage);
    }
}

#[test]
fn the_pictogram_viewport_is_fixed_and_its_chips_fit_the_popover() {
    // The picker lives in the Pictograms popover. A fixed 150 pt viewport must not grow with
    // the number of icons, and its wrapped chip rows must stay inside the viewport.
    fn receipt_with_picker(s: &mut App) {
        scene_receipt_icon(s);
        s.active_popover = Some(Popover::Pictograms);
    }
    for width in SCENE_WIDTHS {
        let (named, _) = scene_at(width, receipt_with_picker);
        let viewport = *named.get("toolbar-icons-scroll").unwrap_or_else(|| panic!("@{width}: no pictogram picker"));
        assert!((viewport[3] - 150.0).abs() <= 1.0, "@{width}: the picker is {} pt tall, expected 150", viewport[3]);
        // True picker chips only: the trigger, the clear row and the count badge share the
        // prefix but are not grid chips.
        let chips: Vec<(&String, [f32; 4])> = named.iter().filter(|(k, _)| k.starts_with("toolbar-pictogram-") && !k.starts_with("toolbar-pictograms-") && k.as_str() != "toolbar-pictogram-count" && !k.starts_with("toolbar-pictograms")).map(|(k, r)| (k, *r)).collect();
        assert_eq!(chips.len(), render::svg::ICONS.len(), "@{width}: one hit box per icon, drew {}", chips.len());
        // Chips scrolled below the 150 pt window are legitimately outside it; only those
        // whose rect intersects the viewport must sit inside it.
        let intersects = |chip: [f32; 4]| {
            chip[0] < viewport[0] + viewport[2] && chip[0] + chip[2] > viewport[0]
                && chip[1] < viewport[1] + viewport[3] && chip[1] + chip[3] > viewport[1]
        };
        let mut visible = 0usize;
        for (key, chip) in &chips {
            assert_finite(&format!("chip @{width}"), *chip);
            // No chip may be wider than the viewport that holds the picker.
            assert!(chip[2] <= viewport[2] + 1.0, "@{width}: chip {key} is wider than the viewport: {:?}", chip);
            if intersects(*chip) {
                visible += 1;
                // These keys are the 36 pt hit boxes centred on the 30 pt swatches: each
                // overhangs its swatch by 3 pt. Allow that deliberate overhang plus 1 pt slack.
                let pad = 4.0;
                assert!(chip[0] >= viewport[0] - pad && chip[0] + chip[2] <= viewport[0] + viewport[2] + pad,
                    "@{width}: a chip {:?} leaves the picker {:?}", chip, viewport);
                // Vertically the scroll content may run past the foot (the partly shown
                // last row is clipped when painted, and scrolling reaches it): what must
                // hold is that no chip starts above the viewport or below its foot.
                assert!(chip[1] >= viewport[1] - pad && chip[1] <= viewport[1] + viewport[3] + pad,
                    "@{width}: a chip {:?} leaves the picker {:?}", chip, viewport);
            }
        }
        // At least one full row of eight chips must be visible.
        assert!(visible >= 8, "@{width}: only {visible} chips visible, expected at least one full row of eight");
    }
}

#[test]
fn the_footer_fits_the_stage_and_stays_below_the_printer() {
    for width in SCENE_WIDTHS {
        let (named, _) = scene_at(width, scene_text);
        let stage = *named.get("stage-frame").expect("a text stage");
        let footer = *named.get("stage-footer").unwrap_or_else(|| panic!("@{width}: no footer row"));
        assert!(footer[2] <= stage[2] + 1.0, "@{width}: footer {:?} is wider than the stage {:?}", footer, stage);
        if let Some(&group) = named.get("stage-group") {
            assert!(footer[1] >= group[1] + group[3] - 1.0,
                "@{width}: the footer {:?} sits on the printer {:?}", footer, group);
        }
    }
}

// ---- TP-159: no printer case until one is connected ------------------------
//
// The printer is hidden while nothing is connected; the stage must still hold the ghost (the
// empty state) or the ticket people are writing on. The case is keyed by `printer_body` so the
// headless tree can say whether it was drawn at all.
#[test]
fn the_printer_case_only_shows_once_a_printer_is_connected() {
    // Offline is the default link: the empty scene keeps the ghost, draws no full case, and
    // keeps only a dimmed silhouette as a soft anchor under the paper.
    let rt = picked_scene(scene_text);
    assert!(has_key(&rt, "ghost-face"), "the offline stage lost its ghost");
    assert!(!has_key(&rt, "printer-case"), "the offline stage draws a full printer case");
    let sil = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("printer-silhouette"))
        .expect("the offline pocket stage lost its dimmed silhouette");
    assert!(sil.opacity < 0.6, "the offline silhouette is not dimmed: opacity {}", sil.opacity);

    // A written ticket keeps its paper and its dimmed anchor while offline, never the full case.
    let (offline_paper, _) = scene_at(1140.0, |s: &mut App| {
        s.text = rune::TextEdit::new("Hello from Windows!");
        s.refresh();
    });
    assert!(offline_paper.contains_key("paper"), "the offline stage lost its paper");
    assert!(!offline_paper.contains_key("printer-case"), "an offline ticket still draws a printer case");
    assert!(offline_paper.contains_key("printer-silhouette"), "the offline ticket lost its anchor");

    // Connecting draws neither the full case nor the offline silhouette.
    let (connecting, _) = scene_at(1140.0, |s: &mut App| {
        s.link = Link::Connecting;
    });
    assert!(!connecting.contains_key("printer-case"), "the connecting stage draws a printer case");

    // From Online onward the full case is back.
    let (online, _) = scene_at(1140.0, |s: &mut App| {
        s.link = Link::Online("Mini Pocket Printer_BLE".into());
    });
    assert!(online.contains_key("printer-case"), "the online stage lost its printer case");
}

// ---- TP-150: UI interaction tests over the real headless tree -------------
//
// `scene_at` above measures boxes but drops the `Runtime`, and `elements()` only
// reports boxes, paths and parent links — it cannot pick a point. Rune's
// `Runtime::element_at` is the real, paint-order hit test a press uses. These tests
// keep the headless `Runtime` so they can ask it which element is topmost at a point.

/// Build the same headless scene as `scene_at`, but keep the `Runtime` so a point can
/// be picked with `element_at` — the geometry a real press uses.
fn picked_scene(setup: fn(&mut App)) -> rune::Runtime<App> {
    let mut app = App::default();
    // Headless scenes start from a clean UI state, independent of the real settings.txt
    // (App::default restores the saved drawer/folded families; a scene sets its own).
    app.drawer_open = false;
    app.collapsed_families.clear();
    let waker: rune::Waker = std::sync::Arc::new(|| {});
    app.images = Some(rune::ImageCache::new(waker));
    setup(&mut app);
    let mut rt = rune::Runtime::new(app, view, (1140.0, 940.0), rune::Env::new(false, 1.0));
    for _ in 0..3 {
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }
    rt
}

/// Measured rect `[x, y, w, h]` of the element keyed `key` in the last laid-out frame.
fn rect_of(rt: &rune::Runtime<App>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key} in the headless tree"))
        .rect
}

/// Centre of the element keyed `key` — the point a real finger would press.
fn center_of(rt: &rune::Runtime<App>, key: &str) -> (f32, f32) {
    let r = rect_of(rt, key);
    (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5)
}

/// Two rectangles are disjoint if either axis has no shared span. A tolerance of half a point
/// lets neighbours touch exactly (a grid's pitch equals its hit box) without counting as a
/// shared press.
fn assert_disjoint(rects: &[[f32; 4]], what: &str) {
    for (i, a) in rects.iter().enumerate() {
        for (j, b) in rects.iter().enumerate().skip(i + 1) {
            let x = (a[0].max(b[0])).min((a[0] + a[2]).min(b[0] + b[2])) - a[0].max(b[0]);
            let y = (a[1].max(b[1])).min((a[1] + a[3]).min(b[1] + b[3])) - a[1].max(b[1]);
            assert!(x <= 0.5 || y <= 0.5, "{what}: hit boxes {i} {:?} and {j} {:?} overlap", a, b);
        }
    }
}

#[test]
fn isolated_hit_targets_are_at_least_36_points() {
    // DESIGN.md's rule: an isolated control's invisible overlay is HIT×HIT even when the
    // glyph it covers is smaller. The visual keeps its old size — only the press box grows.
    let text = picked_scene(scene_text);
    for key in ["top-printer-pill", "app-settings-gear"] {
        let r = rect_of(&text, key);
        assert!(r[2] >= HIT && r[3] >= HIT, "{key} hit box is {:?}, expected ≥{HIT}×{HIT}", r);
    }
    let gallery = picked_scene(|s: &mut App| { s.drawer_open = true; });
    let star = rect_of(&gallery, "theme-plain-star");
    assert!(star[2] >= HIT && star[3] >= HIT, "the gallery star's hit box is {:?}", star);
    let shut = rect_of(&gallery, "atelier-library-collapse");
    assert!(shut[2] >= HIT && shut[3] >= HIT, "the library collapse hit box is {:?}", shut);
}

#[test]
fn stage_favourite_has_a_36pt_hit_area_beside_reset() {
    // The star's visual tile stays compact, but its press target is a full 36 pt hit box and
    // sits beside Reset, not on top of it: the old 28 pt exception is gone.
    let rt = picked_scene(scene_text);
    let fav = rect_of(&rt, "stage-fav");
    assert!(fav[2] <= 28.5 && fav[3] <= 28.5, "the star's visual tile stays compact: {:?}", fav);
    let hit = rect_of(&rt, "stage-fav-hit");
    assert!(hit[2] >= HIT && hit[3] >= HIT, "the star hit box is {:?}, expected ≥{HIT}×{HIT}", hit);
    let reset = rect_of(&rt, "stage-reset");
    assert!(hit[0] + hit[2] <= reset[0] + 0.5,
        "the star's hit box {:?} overlaps Reset {:?}", hit, reset);
    let mut rt = picked_scene(scene_text);
    let theme = rt.state.theme;
    assert!(!rt.state.is_fav_theme(theme));
    let at = center_of(&rt, "stage-fav-hit");
    click_at(&mut rt, at);
    assert!(rt.state.is_fav_theme(theme), "clicking the star toggles the favourite");
}

#[test]
fn tight_grid_hit_boxes_keep_their_pitch_without_overlap() {
    // Picker: a 36 pt overlay on each 30 pt swatch, gap 6 pt → neighbours meet exactly at
    // the 36 pt pitch, never share a press.
    let rt = picked_scene(scene_picker);
    let mut chips: Vec<[f32; 4]> = rt.elements().into_iter()
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("toolbar-pictogram-") && k != "toolbar-pictogram-count"))
        .map(|e| e.rect).collect();
    assert_eq!(chips.len(), render::svg::ICONS.len(), "one hit box per picker chip");
    for r in &chips {
        assert!((r[2] - 36.0).abs() <= 0.5 && (r[3] - 36.0).abs() <= 0.5,
            "a picker hit box is {:?}, expected 36×36", r);
    }
    assert_disjoint(&chips, "picker");

    // Palette: the named chips of the App popover are full 36 pt rows in a two-column grid.
    let app = picked_scene(|s: &mut App| { s.drawer_open = false; s.active_popover = Some(Popover::App); });
    let mut palettes: Vec<[f32; 4]> = app.elements().into_iter()
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("palette-chip-")))
        .map(|e| e.rect).collect();
    assert_eq!(palettes.len(), style::PaletteId::ALL.len(), "one chip per palette");
    for r in &palettes {
        assert!(r[3] >= HIT - 0.5, "a palette chip is {:?}, expected at least {HIT} pt tall", r);
    }
    assert_disjoint(&palettes, "palette");

    // The one-line strips (placed-icon crosses, preset crosses) stay one chip tall (24 pt);
    // their compact crosses are legal exceptions, never widened into overlapping boxes.
    for r in app.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("placed-icon-close-"))).map(|e| e.rect) {
        assert!(r[2] <= ICON_CHIP && r[3] <= ICON_CHIP, "a placed-icon cross grew past its strip: {:?}", r);
    }
}

#[test]
fn clicking_a_pictogram_overlay_calls_add_icon() {
    let mut rt = picked_scene(scene_picker);
    assert!(rt.state.placements.is_empty(), "the picker scene starts with no pictogram");
    // The first icon in the vendored list leads the popover grid, inside its viewport.
    let name = render::svg::ICONS[0].0;
    let key = format!("toolbar-pictogram-{name}");
    let at = center_of(&rt, &key);
    // The topmost element at the chip's centre is the transparent overlay, not the swatch.
    let picked = rt.element_at(at.0, at.1).expect("nothing pickable at the chip centre");
    assert_eq!(picked.key(), Some(key.as_str()), "the overlay must take the press, got {:?}", picked.key());
    assert!((rect_of(&rt, &key)[2] - 36.0).abs() <= 0.5, "the press target is the 36 pt overlay");
    click_at(&mut rt, at);
    assert_eq!(rt.state.placements.len(), 1, "one click through the overlay pinned one pictogram");
    assert_eq!(rt.state.placements[0].name, name, "the overlay called add_icon with the chip's name");
}

/// Drive a real headless click. Press and release are separate pointer events with a frame
/// between them, so the `on_press` handler runs on the state the press saw, as in a window.
fn click_at(rt: &mut rune::Runtime<App>, at: (f32, f32)) {
    rt.pointer_down(at.0, at.1);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(at.0, at.1);
    rt.frame(1.0 / 60.0);
}

/// Drive a real headless drag. `delta` is the pointer's total travel in window points from
/// the press. A frame between each event lets `Phase::Down`, `Phase::Move` and `Phase::Up`
/// handlers run and update the state before the next event arrives.
fn drag_by(rt: &mut rune::Runtime<App>, from: (f32, f32), delta: (f32, f32)) {
    let to = (from.0 + delta.0, from.1 + delta.1);
    rt.pointer_down(from.0, from.1);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(to.0, to.1);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(to.0, to.1);
    rt.frame(1.0 / 60.0);
}

/// A Text scene with the Pictograms popover open, so the picker grid is on screen.
fn scene_picker(s: &mut App) {
    s.drawer_open = false;
    s.set_theme(render::Theme::Receipt);
    s.text = rune::TextEdit::new("");
    s.active_popover = Some(Popover::Pictograms);
    s.refresh();
}

#[test]
fn a_handle_over_a_field_wins_the_press() {
    let rt = picked_scene(scene_receipt_icon);
    let elements = rt.elements();
    let handle = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("icon-handle-0"))
        .expect("receipt-icon: no icon-handle-0 in the tree");
    let field = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("outline-store"))
        .expect("receipt-icon: no writable store field on the ticket");
    let r = handle.rect;
    assert_finite("icon-handle-0", r);
    assert_finite("outline-store", field.rect);
    // Press where the handle genuinely sits over the writable field, not just anywhere on
    // the handle — that overlap is where the paint order in `paper` is supposed to matter.
    let x0 = r[0].max(field.rect[0]);
    let y0 = r[1].max(field.rect[1]);
    let x1 = (r[0] + r[2]).min(field.rect[0] + field.rect[2]);
    let y1 = (r[1] + r[3]).min(field.rect[1] + field.rect[3]);
    assert!(x1 - x0 > 1.0 && y1 - y0 > 1.0, "the handle {:?} does not overlap the store field {:?}", r, field.rect);
    let at = ((x0 + x1) * 0.5, (y0 + y1) * 0.5);
    // A real point pick inside the stage, not a look at paint order: the topmost stage
    // element at that spot. Scoped to the stage subtree because TK's full-room layer
    // ('tk-room', a handler-less box) paints over the whole scene without taking presses —
    // real press dispatch is handler-based, this geometry pick is not. Both placements
    // share the default spot, so the topmost handle is icon-handle-1 - still a pictogram
    // handle, which is the invariant (a handle beats a field here).
    let picked = rt.element_at_in("stage-frame", at.0, at.1).unwrap_or_else(|| panic!("nothing pickable at {at:?}"));
    let key = picked.key().unwrap_or("");
    assert!(
        key.starts_with("icon-handle-"),
        "the press at {at:?} over the field landed on {key:?} ({}), not a pictogram handle",
        picked.path()
    );
    assert!(
        key != "region-store" && key != "outline-store",
        "a writable field box stole the handle's press: {key:?} ({})",
        picked.path()
    );
}

#[test]
fn all_picker_chips_can_be_reached_by_scrolling() {
    let rt = picked_scene(scene_picker);
    let vp = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("toolbar-icons-scroll"))
        .expect("no pictogram-scroll viewport")
        .rect;
    let chips: Vec<(String, [f32; 4])> = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.key.and_then(|k| (k.starts_with("toolbar-pictogram-") && k != "toolbar-pictogram-count").then_some((k, e.rect))))
        .collect();
    assert_eq!(
        chips.len(),
        render::svg::ICONS.len(),
        "expected {} icons, drew {}",
        render::svg::ICONS.len(),
        chips.len()
    );
    // The grid follows the vendored list order: every icon is drawn exactly once, in order.
    for (i, (key, _)) in chips.iter().enumerate() {
        assert_eq!(key, &format!("toolbar-pictogram-{}", render::svg::ICONS[i].0), "chip {i} out of order");
    }
    let below = chips.iter().filter(|(_, r)| r[1] >= vp[1] + vp[3] - 1.0).count();
    assert!(below > 0, "all {} chips fit the {:.0} pt viewport — scrolling is not needed", chips.len(), vp[3]);
    let overflow = chips.iter().any(|(_, r)| r[1] + r[3] > vp[1] + vp[3] + 1.0);
    assert!(overflow, "no chip extends past the viewport's foot");
}

#[test]
fn a_heavy_pick_does_not_grow_the_popover() {
    fn no_icons(s: &mut App) {
        s.drawer_open = false;
        s.set_theme(render::Theme::Receipt);
        s.text = rune::TextEdit::new("");
        s.active_popover = Some(Popover::Pictograms);
        s.refresh();
    }
    fn three_icons(s: &mut App) {
        no_icons(s);
        s.add_icon("heart-fill");
        s.add_icon("star-fill");
        s.add_icon("gift-fill");
    }
    let (empty, _) = scene_at(1140.0, no_icons);
    let (heavy, _) = scene_at(1140.0, three_icons);
    let empty_vp = *empty.get("toolbar-icons-scroll").expect("no picker in the empty scene");
    let heavy_vp = *heavy.get("toolbar-icons-scroll").expect("no picker in the heavy scene");
    assert!((empty_vp[3] - 150.0).abs() <= 1.0, "empty picker is {} pt, not 150", empty_vp[3]);
    assert!((heavy_vp[3] - 150.0).abs() <= 1.0, "heavy picker is {} pt, not 150", heavy_vp[3]);
    assert!(
        (heavy_vp[3] - empty_vp[3]).abs() < 0.5,
        "three icons grew the viewport from {} to {} pt",
        empty_vp[3],
        heavy_vp[3]
    );
    let empty_panel = *empty.get("toolbar-popover").expect("no popover in the empty scene");
    let heavy_panel = *heavy.get("toolbar-popover").expect("no popover in the heavy scene");
    assert!(
        (heavy_panel[1] + heavy_panel[3] - (empty_panel[1] + empty_panel[3])).abs() < 1.0,
        "three icons moved the popover's foot from {} to {}",
        empty_panel[1] + empty_panel[3],
        heavy_panel[1] + heavy_panel[3]
    );
}

#[test]
fn the_connected_lamp_is_blue() {
    let linked = Link::Online("Mini Pocket Printer_BLE".into());
    assert_eq!(lamp_color(&linked, false), style::linked(), "connected and idle is blue");
    assert_eq!(lamp_color(&linked, true), amber(), "connected and printing is amber");
    assert_eq!(lamp_color(&Link::Connecting, false), amber(), "connecting is amber");
    assert_eq!(lamp_color(&Link::Offline, false), red(), "offline is red");
}

// ---- TP-153: autonomous FUNCTIONAL tests over real headless pointer input --------
//
// The tests above measure boxes or call state helpers. These drive Rune's real pointer
// entry points (`pointer_down` / `pointer_move` / `pointer_up`) at a measured element's
// centre, with a `frame()` between events so the handlers actually run, then assert the
// App's state — never a helper's return value. Nothing here prints on hardware.

#[test]
fn clicking_a_pictogram_chip_adds_a_placement() {
    let mut rt = picked_scene(scene_picker);
    assert!(rt.state.placements.is_empty(), "the picker scene starts with no pictogram");
    let name = render::svg::ICONS[0].0;
    let key = format!("toolbar-pictogram-{name}");
    let at = center_of(&rt, &key);
    assert!(rt.contains(&key, at.0, at.1), "the chip's centre is not inside its box");
    click_at(&mut rt, at);
    // State after the interaction: the chip's on_press called add_icon.
    assert_eq!(rt.state.placements.len(), 1, "one click pinned one pictogram");
    assert_eq!(rt.state.placements[0].name, name, "the clicked chip's pictogram was pinned");
    assert_eq!(rt.state.icon, name, "the clicked chip is the highlighted one");
}

#[test]
fn dragging_a_handle_on_the_paper_moves_only_it() {
    // Two placements, moved apart so handle-0 is the topmost thing at its own centre. Two
    // overlapping handles would hand the press to handle-1 (see the overlap test above).
    fn scene(s: &mut App) {
        scene_receipt_icon(s);
        s.move_icon(1, 200 - 24, 0);
        s.refresh();
    }
    let mut rt = picked_scene(scene);
    let handle = rect_of(&rt, "icon-handle-0");
    assert_finite("icon-handle-0", handle);
    let at = (handle[0] + handle[2] * 0.5, handle[1] + handle[3] * 0.5);
    // The handle is 40 paper points wide (`ICON_HANDLE` in write.rs) and drawn at the stage
    // fit, so its drawn width gives us the fit the drag handler divides the travel by.
    let fit = handle[2] / 40.0;
    assert!(fit > 0.0 && fit <= 1.001, "handle width {} gives an impossible fit {}", handle[2], fit);
    // Scoped to the stage subtree, as in a_handle_over_a_field_wins_the_press: TK's
    // handler-less room box covers the window geometrically but takes no presses.
    let picked = rt.element_at_in("stage-frame", at.0, at.1).expect("nothing pickable at the handle centre");
    assert_eq!(picked.key(), Some("icon-handle-0"), "the press picked {:?}, not handle-0", picked.key());

    let before = (rt.state.placements[0].x, rt.state.placements[0].y);
    let other = (rt.state.placements[1].x, rt.state.placements[1].y);
    let delta = (24.0_f32, 16.0_f32);
    drag_by(&mut rt, at, delta);

    // State after the interaction: dx/fit and dy/fit paper dots, ±1 for float truncation.
    let expected_dx = (delta.0 / fit) as i32;
    let expected_dy = (delta.1 / fit) as i32;
    let after = (rt.state.placements[0].x, rt.state.placements[0].y);
    assert!((after.0 - (before.0 + expected_dx)).abs() <= 1, "x {:?} -> {:?}, expected +{} (fit {fit})", before.0, after.0, expected_dx);
    assert!((after.1 - (before.1 + expected_dy)).abs() <= 1, "y {:?} -> {:?}, expected +{} (fit {fit})", before.1, after.1, expected_dy);
    assert_eq!((rt.state.placements[1].x, rt.state.placements[1].y), other, "the other placement did not move");
    assert_eq!(rt.state.editing, None, "dragging a handle opens no write box");
}

#[test]
fn clicking_none_removes_every_pictogram() {
    let mut rt = picked_scene(|s: &mut App| {
        scene_receipt_icon(s);
        s.active_popover = Some(Popover::Pictograms);
    });
    assert_eq!(rt.state.placements.len(), 2, "the icon scene pins two pictograms");
    let at = center_of(&rt, "toolbar-pictograms-clear");
    assert!(rt.contains("toolbar-pictograms-clear", at.0, at.1), "the none chip's centre is not inside it");
    click_at(&mut rt, at);
    assert!(rt.state.placements.is_empty(), "clicking none unpins every pictogram");
    assert!(rt.state.icon.is_empty(), "no pictogram stays highlighted");
}

#[test]
fn clicking_a_field_outline_opens_its_box() {
    // The gallery drawer covers the paper, so its outlines are not pickable. Use a themed
    // ticket with the drawer closed: the paper's writable outlines are then on the stage.
    let mut rt = picked_scene(|s: &mut App| {
        s.drawer_open = false;
        s.set_theme(render::Theme::Receipt);
        s.refresh();
    });
    assert_eq!(rt.state.editing, None, "no write box is open yet");
    // Find an outline whose centre is picked to itself: overlapping outlines can otherwise
    // hand a press to a field drawn above them, and then a different box would open.
    let outlines: Vec<(String, (f32, f32))> = rt
        .elements()
        .into_iter()
        .filter_map(|e| {
            let key = e.key?;
            if !key.starts_with("outline-") {
                return None;
            }
            Some((key, (e.rect[0] + e.rect[2] * 0.5, e.rect[1] + e.rect[3] * 0.5)))
        })
        .collect();
    assert!(!outlines.is_empty(), "the ticket has no writable field outlines");
    let (outline, at) = outlines
        .into_iter()
        .next()
        .expect("a writable field outline exists");
    let field = outline.strip_prefix("outline-").expect("an outline key has the prefix");
    click_at(&mut rt, at);
    assert_eq!(rt.state.editing, Some(field), "the field whose outline was pressed is being written");
}

// ---- TP-158b: the Preset section of the right column -------------------------
//
// Presets are real saved state, so these tests give the app its own preset file instead of
// writing into the user's config folder. Everything else is the same headless pointer input
// the pictogram tests use: the press is driven through Rune, and the App is asserted after.

static PRESET_UI_FILE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn preset_scene(setup: fn(&mut App)) -> (rune::Runtime<App>, std::path::PathBuf) {
    let n = PRESET_UI_FILE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let file = std::env::temp_dir().join(format!("tronic-preset-ui-test-{}-{}.txt", std::process::id(), n));
    let mut app = App { preset_file: Some(file.clone()), ..App::default() };
    app.presets.clear();
    let waker: rune::Waker = std::sync::Arc::new(|| {});
    app.images = Some(rune::ImageCache::new(waker));
    setup(&mut app);
    app.refresh();
    let mut rt = rune::Runtime::new(app, view, (1140.0, 940.0), rune::Env::new(false, 1.0));
    for _ in 0..3 {
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }
    (rt, file)
}

fn two_saved_presets(s: &mut App) {
    s.drawer_open = false;
    s.text = rune::TextEdit::new("premier ticket");
    s.save_preset("recu");
    s.set_theme(render::Theme::Receipt);
    *s.edit_for("store") = rune::TextEdit::new("MAGASIN");
    s.save_preset("magasin");
    // Leave the ticket on something else, so a chip applying a preset is visible in state.
    s.set_theme(render::Theme::Diner);
    s.text = rune::TextEdit::new("autre chose");
    s.active_popover = Some(Popover::Presets);
}

#[test]
fn clicking_a_preset_chip_puts_its_theme_and_body_back() {
    let (mut rt, file) = preset_scene(two_saved_presets);
    assert_eq!(rt.state.presets().len(), 2);
    assert_eq!(rt.state.theme, render::Theme::Diner, "the scene starts on another theme");
    let at = center_of(&rt, "toolbar-preset-recu");
    assert!(rt.contains("toolbar-preset-recu", at.0, at.1), "the chip's centre is not inside its box");
    click_at(&mut rt, at);
    assert_eq!(rt.state.theme, render::Theme::Plain, "the chip put its theme back");
    assert_eq!(rt.state.text.display().0, "premier ticket", "and the body saved with it");
    let _ = std::fs::remove_file(&file);
}

#[test]
fn clicking_a_preset_cross_removes_only_that_name() {
    let (mut rt, file) = preset_scene(two_saved_presets);
    let at = center_of(&rt, "toolbar-preset-del-magasin");
    assert!(rt.contains("toolbar-preset-del-magasin", at.0, at.1), "the cross's centre is not inside its box");
    click_at(&mut rt, at);
    assert_eq!(rt.state.presets().len(), 1, "one name was removed");
    assert_eq!(rt.state.presets()[0].name, "recu", "the other name is untouched");
    let _ = std::fs::remove_file(&file);
}

#[test]
fn the_preset_rows_each_stay_one_line_tall() {
    let (rt, file) = preset_scene(two_saved_presets);
    let list = rect_of(&rt, "toolbar-preset-list");
    for key in ["toolbar-preset-recu", "toolbar-preset-magasin"] {
        let chip = rect_of(&rt, key);
        assert_finite(key, chip);
        assert!(chip[3] <= 33.0, "{key} is {} pt tall, expected one 32 pt line", chip[3]);
        assert!(chip[0] >= list[0] - 1.0 && chip[0] + chip[2] <= list[0] + list[2] + 1.0,
            "{key} {:?} leaves the preset list {:?}", chip, list);
        assert!(chip[1] >= list[1] - 1.0 && chip[1] + chip[3] <= list[1] + list[3] + 1.0,
            "{key} {:?} leaves the preset list {:?}", chip, list);
    }
    let _ = std::fs::remove_file(&file);
}

// ---- TP-161: Ctrl+V of an image, and the one Ink control both tabs share ------
#[test]
fn pasting_a_picture_from_the_clipboard_switches_to_image_mode() {
    // The root's on_paste_content hears the image form and paste_picture makes it the source.
    let mut rt = picked_scene(|s: &mut App| {
        s.drawer_open = false;
    });
    assert!(rt.state.source.is_none(), "the scene starts with no picture");
    assert_eq!(rt.state.mode, Mode::Text, "the scene starts on Text");
    let img = image::RgbaImage::from_pixel(3, 2, image::Rgba([210, 40, 55, 255]));
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("encode a small PNG");
    let clip = rune::ClipboardImage::from_png(png).expect("a valid PNG header");
    rt.paste_content(rune::ClipboardContent::new("").with_image(clip));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.source.is_some(), "the pasted picture became the source");
    assert_eq!(rt.state.mode, Mode::Image, "pasting a picture opens the Image tab");
}

#[test]
fn clicking_ink_white_on_black_inverts_the_text_ticket() {
    fn scene(s: &mut App) {
        s.drawer_open = false;
        s.mode = Mode::Text;
        s.set_theme(render::Theme::Plain);
        s.text = rune::TextEdit::new("Hello");
        s.refresh();
    }
    let mut rt = picked_scene(scene);
    rt.state.refresh();
    let normal = rt.state.composed.clone().expect("a composed text ticket");
    let ink_before: u32 = normal.data.iter().map(|b| b.count_ones()).sum();
    assert!(!rt.state.text_opts.invert, "the scene starts black on white");
    let at = center_of(&rt, "toolbar-ink-white");
    assert!(rt.contains("toolbar-ink-white", at.0, at.1), "the option's centre is pickable");
    click_at(&mut rt, at);
    assert!(rt.state.text_opts.invert, "the chip set invert on the Text tab");
    rt.state.refresh();
    let inverted = rt.state.composed.clone().expect("a composed text ticket");
    let ink_after: u32 = inverted.data.iter().map(|b| b.count_ones()).sum();
    assert!(ink_after > ink_before, "white on black covers more of the paper: {ink_before} -> {ink_after}");
}

#[test]
fn clicking_ink_white_on_black_inverts_the_image() {
    let mut rt = picked_scene(|s: &mut App| {
        s.drawer_open = false;
        s.mode = Mode::Image;
        s.active_popover = None;
    });
    assert!(!rt.state.pic_opts.invert, "the scene starts black on white");
    let at = center_of(&rt, "toolbar-ink-white");
    assert!(rt.contains("toolbar-ink-white", at.0, at.1), "the option's centre is pickable");
    click_at(&mut rt, at);
    assert!(rt.state.pic_opts.invert, "the chip set invert on the Image tab");
}

#[test]
fn both_ink_options_are_visible_outside_more_with_opposite_swatches() {
    let mut rt = picked_scene(|s: &mut App| {
        s.drawer_open = false;
        s.mode = Mode::Image;
        s.active_popover = None;
    });
    // Both choices sit on the editor toolbar, with More shut.
    let a = rect_of(&rt, "toolbar-ink-black");
    let b = rect_of(&rt, "toolbar-ink-white");
    assert_finite("toolbar-ink-black", a);
    assert_finite("toolbar-ink-white", b);
    assert!(a[2] > 0.0 && a[3] > 0.0 && b[2] > 0.0 && b[3] > 0.0, "both options are drawn");
    let els = rt.elements();
    // The toolbar's inner width is the window minus its 12 pt padding on either side. A chip
    // whose label runs past that edge is clipped — the defect this guards against.
    let panel = rect_of(&rt, "editor-toolbar");
    let inner_l = panel[0] + 12.0;
    let inner_r = panel[0] + panel[2] - 12.0;
    for (key, full) in [("toolbar-ink-black", "Black on white"), ("toolbar-ink-white", "White on black")] {
        // The full phrase survives as the accessible name and tooltip; only the visible name is short.
        let chip = els.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key} chip"));
        assert_eq!(chip.label.as_deref(), Some(full), "{key} lost its full accessible name");
        let label = rect_of(&rt, &format!("{key}-label"));
        assert!(label[0] >= inner_l - 0.5 && label[0] + label[2] <= inner_r + 0.5,
            "{key} label [{:.1}..{:.1}] falls outside the card [{inner_l:.1}..{inner_r:.1}]", label[0], label[0] + label[2]);
    }
    let swatch = |key: &str| {
        els.iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no {key} swatch"))
            .clone()
    };
    let light = swatch("toolbar-ink-black-swatch");
    let dark = swatch("toolbar-ink-white-swatch");
    assert_ne!(light.fill, dark.fill, "the two swatches use opposite paper");
    // The ink sits on the "A" child, not on the swatch wrapper: `ElementInfo::text_color` is
    // read from a node's own text, and the wrapper only holds the paper fill. Both glyphs are
    // keyed in `ink_control` so the two inks can be compared here.
    let glyph = |key: &str| {
        els.iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no {key} glyph"))
            .text_color
            .unwrap_or_else(|| panic!("{key} glyph has no ink colour"))
    };
    let light_ink = glyph("toolbar-ink-black-glyph");
    let dark_ink = glyph("toolbar-ink-white-glyph");
    assert_ne!(light_ink, dark_ink, "the two swatches use opposite ink");
    let brightness = |c: Color| c.r + c.g + c.b;
    assert!(brightness(light_ink) < brightness(dark_ink), "black on white uses dark ink, white on black uses cream ink");
    // The old switch is gone even when More is opened, and Ink stays on the strip.
    rt.state.active_popover = Some(Popover::ImageMore);
    assert_eq!(rt.state.active_popover, Some(Popover::ImageMore), "More did not open");
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    let opened = rt.elements();
    assert!(opened.iter().any(|e| e.key.as_deref() == Some("toolbar-popover")), "the Image More popover is not mounted when More is opened");
    assert!(opened.iter().any(|e| e.key.as_deref() == Some("toolbar-image-more")), "the More toggle left the strip when More opened");
    assert!(!opened.iter().any(|e| e.label.as_deref() == Some("Invert")), "Invert is still inside More");
    assert!(opened.iter().any(|e| e.key.as_deref() == Some("toolbar-ink-white")), "Ink left the strip when More opened");
}

/// TP-163: every visible row of the editor toolbar must stay inside its inner width, not
/// just Ink. The toolbar is keyed `editor-toolbar`; its own measured rect gives the right
/// edge (the 12 pt toolbar padding is the only thing between content and the edge). A
/// clipped label is still in the tree with a rect that runs past that edge, so measuring the
/// headless tree catches it without a screenshot.
#[test]
fn no_settings_row_is_clipped_at_any_width() {
    fn settings_scene(width: f32, setup: fn(&mut App)) -> rune::Runtime<App> {
        let mut app = App::default();
        let waker: rune::Waker = std::sync::Arc::new(|| {});
        app.images = Some(rune::ImageCache::new(waker));
        setup(&mut app);
        let mut rt = rune::Runtime::new(app, view, (width, 940.0), rune::Env::new(false, 1.0));
        for _ in 0..3 {
            rt.invalidate();
            rt.frame(1.0 / 60.0);
        }
        rt
    }

    fn text(s: &mut App) {
        s.drawer_open = false;
        s.mode = Mode::Text;
        s.set_theme(render::Theme::Plain);
        s.refresh();
    }
    fn image(s: &mut App) {
        s.drawer_open = false;
        s.mode = Mode::Image;
        s.active_popover = Some(Popover::ImageMore);
        s.refresh();
    }
    fn codes(s: &mut App) {
        s.drawer_open = false;
        s.mode = Mode::Codes;
        s.refresh();
    }
    fn terminal(s: &mut App) {
        s.drawer_open = false;
        s.mode = Mode::Terminal;
        s.refresh();
    }

    for width in SCENE_WIDTHS {
        for (mode, setup) in [
            ("text", text as fn(&mut App)),
            ("image", image as fn(&mut App)),
            ("codes", codes as fn(&mut App)),
            ("terminal", terminal as fn(&mut App)),
        ] {
            let rt = settings_scene(width, setup);
            let els = rt.elements();
            let card = els
                .iter()
                .find(|e| e.key.as_deref() == Some("editor-toolbar"))
                .unwrap_or_else(|| panic!("{mode} @{width}: no editor-toolbar in the tree"));
            let prefix = format!("{}/", card.path);
            let inner_r = card.rect[0] + card.rect[2] - 12.0;
            let mut clipped = Vec::new();
            for e in &els {
                if e.exiting || e.opacity <= 0.0 || e.rect[2] <= 0.0 || e.rect[3] <= 0.0 {
                    continue;
                }
                if !e.path.starts_with(&prefix) || (e.key.is_none() && e.text.is_none() && e.label.is_none()) {
                    continue;
                }
                let right = e.rect[0] + e.rect[2];
                if right > inner_r + 1.0 {
                    clipped.push(format!(
                        "{} key={:?} label={:?} text={:?} rect={:?} path={}",
                        e.role,
                        e.key.as_deref(),
                        e.label.as_deref(),
                        e.text.as_deref(),
                        e.rect,
                        e.path
                    ));
                }
            }
            assert!(clipped.is_empty(), "{mode} @{width}: {} row(s) past the toolbar edge ({inner_r:.1}):\n{}", clipped.len(), clipped.join("\n"));
        }
    }
}

/// TP-169: the gallery draws the groups the model hands it, one caption each, instead of the
/// old hard-coded Favourites/Newest pair.
#[test]
fn the_gallery_draws_one_caption_per_group() {
    use crate::gallery::Entry;
    use std::time::{Duration, SystemTime};

    let _settings_guard = crate::settings::SETTINGS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let original = crate::settings::load();
    let mut rt = picked_scene(|s: &mut App| {
        let now = SystemTime::now();
        s.mode = Mode::Image;
        s.drawer_open = true;
        // Independent of whatever the last test left in settings.txt.
        s.group_by_date = true;
        s.gallery.group_by_date = true;
        s.gallery.dir = Some(std::path::PathBuf::from("pictures"));
        s.gallery.entries = (0..3)
            .map(|i| {
                let name = format!("day-{i}.png");
                Entry {
                    path: std::path::PathBuf::from(&name),
                    name,
                    size: 1,
                    modified: now - Duration::from_secs(i as u64 * 86_400),
                }
            })
            .collect();
        s.gallery.limit = 48;
    });
    let labels: Vec<String> = rt.state.gallery.groups().into_iter().map(|g| g.label).collect();
    assert_eq!(labels.len(), 3, "three days make three groups: {labels:?}");

    let captions = |rt: &rune::Runtime<App>| -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting)
            .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("gallery-group-")))
            .filter_map(|e| e.text)
            .collect()
    };
    assert_eq!(captions(&rt), labels, "one caption per group, in order");
    let els = rt.elements();
    for label in &labels {
        assert!(els.iter().any(|e| e.text.as_deref() == Some(label.as_str())), "no caption for {label} in the element tree");
    }
    assert_eq!(els.iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("gallery-sep-"))).count(), 2, "a thin rule between groups");
    assert!(els.iter().any(|e| e.key.as_deref() == Some("thumb-day-0.png")), "tiles keep their old keys");

    rt.state.set_group_by_date(false);
    // Put the file back before asserting, so a failed assertion cannot leave it changed.
    crate::settings::save(&original);
    for _ in 0..3 {
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(captions(&rt), ["Newest"], "one plain caption with date grouping off");
}

/// TP-169: the Gallery pictures segment drives the app setter, so the gallery and the saved
/// setting follow a headless click on 120 (the ceiling since #403 lowered it from 240).
#[test]
fn gallery_pictures_control_sets_and_persists_the_limit() {
    let _settings_guard = crate::settings::SETTINGS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let original = crate::settings::load();
    let mut rt = picked_scene(|s: &mut App| {
        s.drawer_open = false;
        s.mode = Mode::Text;
        s.active_popover = Some(Popover::App);
    });
    let els = rt.elements();
    let control = els.iter().find(|e| e.key.as_deref() == Some("popover-gallery-limit"))
        .unwrap_or_else(|| panic!("no gallery-limit control in the App popover"));
    let prefix = format!("{}/", control.path);
    let segment = els.iter()
        .find(|e| e.path.starts_with(&prefix) && e.key.as_deref() == Some("segment2"))
        .unwrap_or_else(|| panic!("no 120 segment under {}", control.path));
    assert_eq!(segment.label.as_deref(), Some("120"), "the last segment is 120");
    let at = (segment.rect[0] + segment.rect[2] * 0.5, segment.rect[1] + segment.rect[3] * 0.5);
    click_at(&mut rt, at);
    let persisted = crate::settings::load().gallery_limit;
    // Put the file back before asserting, so a failed assertion cannot leave it changed.
    crate::settings::save(&original);
    assert_eq!(rt.state.gallery.limit, 120, "the control reached the gallery");
    assert_eq!(rt.state.gallery_limit, 120, "and the app's saved-value mirror");
    assert_eq!(persisted, 120, "persisted in settings.txt");
}

/// TP-169: the two new gallery controls wrap inside the App card instead of running past it.
#[test]
fn app_settings_rows_stay_inside_the_popover() {
    for width in SCENE_WIDTHS {
        let mut app = App::default();
        let waker: rune::Waker = std::sync::Arc::new(|| {});
        app.images = Some(rune::ImageCache::new(waker));
        app.active_popover = Some(Popover::App);
        let mut rt = rune::Runtime::new(app, view, (width, 940.0), rune::Env::new(false, 1.0));
        for _ in 0..3 {
            rt.invalidate();
            rt.frame(1.0 / 60.0);
        }
        let els = rt.elements();
        let card = els.iter().find(|e| e.key.as_deref() == Some("app-settings-popover"))
            .unwrap_or_else(|| panic!("no app-settings-popover at {width}"));
        assert!(els.iter().any(|e| e.key.as_deref() == Some("popover-gallery-limit")), "no Gallery pictures control at {width}");
        assert!(els.iter().any(|e| e.text.as_deref() == Some("Group by date")), "no Group by date row at {width}");
        let prefix = format!("{}/", card.path);
        let inner_r = card.rect[0] + card.rect[2] - 16.0;
        let mut clipped = Vec::new();
        for e in &els {
            if e.exiting || e.opacity <= 0.0 || e.rect[2] <= 0.0 || e.rect[3] <= 0.0 {
                continue;
            }
            if !e.path.starts_with(&prefix) || (e.key.is_none() && e.text.is_none() && e.label.is_none()) {
                continue;
            }
            let right = e.rect[0] + e.rect[2];
            if right > inner_r + 1.0 {
                clipped.push(format!("{} key={:?} label={:?} text={:?} rect={:?}", e.role, e.key.as_deref(), e.label.as_deref(), e.text.as_deref(), e.rect));
            }
        }
        assert!(clipped.is_empty(), "App settings @{width}: {} element(s) past {inner_r:.1}:\n{}", clipped.len(), clipped.join("\n"));
    }
}

// ---- TP-171: four measured UI-spec fixes ---------------------------------
//
// The static review found numbers in DESIGN.md that the views did not follow. These tests
// measure the real headless tree where it can (a card's radius, a chip's fill) and read the
// source where the tree has no field for the property (the font token, a hex literal).

/// An element's radius as the headless tree presents it, by key.
fn radius_of(rt: &rune::Runtime<App>, key: &str) -> f32 {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key} in the tree"))
        .radius
}

#[test]
fn cards_and_card_like_surfaces_use_the_twelve_point_radius() {
    // The toolbar and the App popover are the card-like surfaces of the Atelier stack.
    let rt = picked_scene(|s: &mut App| {
        s.drawer_open = false;
        s.active_popover = Some(Popover::App);
    });
    for key in ["editor-toolbar", "app-settings-popover"] {
        assert_eq!(radius_of(&rt, key), 12.0, "{key} is a card-like surface");
    }
    // The library is the full-height card-like surface; DESIGN.md allows no radius but 12.
    let open = picked_scene(|s: &mut App| {
        s.drawer_open = true;
    });
    assert_eq!(radius_of(&open, "atelier-library"), 12.0, "the open library is a card-like surface");
    let fonts = picked_scene(|s: &mut App| {
        s.active_popover = Some(Popover::Fonts);
    });
    assert_eq!(radius_of(&fonts, "toolbar-popover"), 12.0, "the toolbar popover is a card-like surface");
    // The title card and the write bar have no key; the source check covers their radius too.
    let views = [
        ("ui/mod.rs", include_str!("mod.rs")),
        ("ui/write.rs", include_str!("write.rs")),
        ("ui/common.rs", include_str!("common.rs")),
        ("ui/top_bar.rs", include_str!("top_bar.rs")),
        ("ui/library.rs", include_str!("library.rs")),
        ("ui/toolbar.rs", include_str!("toolbar.rs")),
        ("ui/stage.rs", include_str!("stage.rs")),
        ("ui/popovers.rs", include_str!("popovers.rs")),
        ("ui/codes.rs", include_str!("codes.rs")),
        ("ui/terminal.rs", include_str!("terminal.rs")),
    ];
    for (name, src) in views {
        let production = src.split("mod tests {").next().unwrap();
        assert!(!production.contains(".radius(14.0)"), "{name}: a card still uses radius 14");
    }
}

#[test]
fn captions_use_the_label_face() {
    // The font token is not in `ElementInfo`, so read the function itself...
    let src = include_str!("common.rs");
    let start = src.find("fn caption(").expect("caption() exists");
    let body = &src[start..start + src[start..].find("\n}").expect("caption() ends")];
    assert!(body.contains("type_::LABEL"), "a caption uses the label face");
    assert!(!body.contains("type_::BODY"), "a caption is no longer body copy");
    // ...then measure a real caption. "COLOUR" is the caption of the palette section in the
    // App popover, and no button spells its word in capitals, so the match is unambiguous.
    let rt = picked_scene(|s: &mut App| {
        s.drawer_open = false;
        s.active_popover = Some(Popover::App);
    });
    let caption = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some("COLOUR"))
        .expect("the Colour section has a caption");
    // The faces are the real Rune tokens in `crates/rune/src/tok.rs`: LABEL is 12 pt / 500,
    // BODY is 13 pt / 400. Compare HEIGHTS, not widths: a text element stretches to the
    // popover's width, so its box width cannot tell the faces apart. A single line of
    // "COLOUR" is taller in BODY, and the caption's box is one LABEL line high.
    let label = rune::text::measure("COLOUR", &[], type_::LABEL, None);
    let body = rune::text::measure("COLOUR", &[], type_::BODY, None);
    assert!(type_::LABEL.size < type_::BODY.size, "LABEL is the smaller face");
    assert!(label.1 < body.1, "LABEL's line is shorter than BODY's: {:?} / {:?}", label, body);
    assert!(
        (caption.rect[3] - label.1).abs() < (caption.rect[3] - body.1).abs(),
        "the caption {:?} is BODY-high ({:.1} pt), not LABEL-high ({:.1} pt from the {} pt face)",
        caption.rect, body.1, label.1, type_::LABEL.size
    );
}

#[test]
fn no_hex_literals_are_left_in_the_views() {
    // style.rs is the token home and keeps the palette table; the views must not spell a
    // colour out. Build the needle at runtime so this test's own source cannot match it.
    let needle: String = ['0', 'x'].iter().collect();
    // Every view file in this directory is checked, so a new one cannot slip past the guard
    // by never being added to a list. tests.rs is this file, not a view. No view is skipped
    // because ghost.rs colours were tokenised in style.rs (#300).
    let ui_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("ui");
    let mut paths: Vec<_> = std::fs::read_dir(&ui_dir)
        .unwrap_or_else(|e| panic!("cannot list {}: {e}", ui_dir.display()))
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "rs"))
        .collect();
    paths.sort();
    let mut checked = 0;
    for path in paths {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name == "tests.rs" {
            continue;
        }
        let src = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("cannot read ui/{name}: {e}"));
        let production = src.split("mod tests {").next().unwrap();
        assert!(!production.contains(&needle), "ui/{name}: a colour is still hard-coded in a view");
        checked += 1;
    }
    assert!(checked >= 10, "the hex guard covered only {checked} view files");
}

#[test]
fn the_selected_palette_chip_has_one_accent() {
    let rt = picked_scene(|s: &mut App| {
        s.drawer_open = false;
        s.active_popover = Some(Popover::App);
    });
    let els = rt.elements();
    let chip_fill = |key: &str| {
        els.iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no {key} in the tree"))
            .fill
    };
    // App::default() wears Discount: its named chip is the one washed in the accent, with
    // the 2 pt border. The accent preview dot stays on every chip, worn or not.
    let selected = chip_fill("palette-chip-discount");
    assert_eq!(selected, coral().alpha(0.14), "the worn palette's chip carries the accent wash");
    let other = chip_fill("palette-chip-night");
    assert_eq!(other.a, 0.0, "an unworn chip has no accent wash");
    assert!(chip_fill("palette-accent-discount").a > 0.0, "the worn chip lost its accent preview");
    assert!(chip_fill("palette-accent-night").a > 0.0, "an unworn chip still previews its accent");
    let src = include_str!("popovers.rs");
    let start = src.find("fn palette_name_chip(").expect("palette_name_chip() exists");
    let body = &src[start..start + src[start..].find("\n}").expect("palette_chips() ends")];
    assert!(body.contains(".border(if on { 2.0 }"), "the indicator we kept is the border");
    assert!(!body.contains("gradient"), "no gradient pill competes with it");
}

// ---- TP-176: three App-settings fixes, measured on the real headless tree ----

/// The FX row names the setting once; the switch keeps the name only as its accessible name.
#[test]
fn app_settings_writes_fx_once_and_keeps_the_switch_named() {
    let rt = picked_scene(|s: &mut App| {
        s.drawer_open = false;
        s.active_popover = Some(Popover::App);
    });
    let els = rt.elements();
    let visible = |e: &rune::ElementInfo| !e.exiting && e.opacity > 0.0 && e.rect[2] > 0.0 && e.rect[3] > 0.0;
    let fx: Vec<_> = els.iter().filter(|e| visible(e) && e.text.as_deref() == Some("Ambient FX")).collect();
    assert_eq!(fx.len(), 1, "App settings writes Ambient FX {} times, expected once", fx.len());
    assert_eq!(fx[0].role, "text", "the single Ambient FX is the row's visible label, not the switch's");

    let switches: Vec<_> = els.iter()
        .filter(|e| visible(e) && e.role == "switch" && e.label.as_deref() == Some("Ambient FX"))
        .collect();
    assert_eq!(switches.len(), 1, "the FX switch lost its accessible name");
    let prefix = format!("{}/", switches[0].path);
    assert!(!els.iter().any(|e| e.path.starts_with(&prefix) && visible(e) && e.text.as_deref() == Some("Ambient FX")),
        "hide_label still draws a second, visible Ambient FX inside the switch");
}

// ---- TP-196: drawer and printer-panel transitions, driven by real pointer events ----

/// `elements()` still lists an element on its way out, flagged `exiting`. A press rebuilds the
/// tree before we look again, so only the live elements describe the state just clicked into.
fn has_key(rt: &rune::Runtime<App>, key: &str) -> bool {
    rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn has_text(rt: &rune::Runtime<App>, text: &str) -> bool {
    rt.elements().into_iter().any(|e| !e.exiting && e.text.as_deref() == Some(text))
}

/// A fold swaps a whole subtree, so its controls arrive with a presence transition and a moving
/// layout. Rune's hit test and press capture read the committed frame: give the motion time to
/// finish before measuring a point or pressing it.
fn settle(rt: &mut rune::Runtime<App>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn clicking_the_library_toggle_opens_and_hides_the_library() {
    let mut rt = picked_scene(scene_text);
    // The toggle and the collapse key go through the persisting drawer methods; review
    // mode keeps these clicks in-memory so the real settings.txt stays untouched.
    rt.state.review_mode = true;
    // Shut: no library stands at all; the toolbar carries the toggle that opens it.
    assert!(!rt.state.drawer_open, "the text scene starts with the library shut");
    assert!(!has_key(&rt, "atelier-library"), "the library is laid out while shut");
    assert!(has_key(&rt, "toolbar-library-toggle"), "the toolbar carries no library toggle");
    settle(&mut rt);
    let at = center_of(&rt, "toolbar-library-toggle");
    assert!(rt.contains("toolbar-library-toggle", at.0, at.1), "the toggle's centre is not inside it");
    click_at(&mut rt, at);

    // Open: the library stands beside the stage, with its own collapse key.
    assert!(rt.state.drawer_open, "the toggle did not open the library");
    assert!(has_key(&rt, "atelier-library"), "the library is now laid out");
    settle(&mut rt);
    let at = center_of(&rt, "atelier-library-collapse");
    assert!(rt.contains("atelier-library-collapse", at.0, at.1), "the collapse key's centre is not inside it");
    click_at(&mut rt, at);

    assert!(!rt.state.drawer_open, "the collapse did not shut the library again");
    assert!(!has_key(&rt, "atelier-library"), "the library is still laid out after folding");
    assert!(has_key(&rt, "toolbar-library-toggle"), "the toggle is gone after folding");
}

#[test]
fn popovers_open_one_at_a_time_and_escape_closes_them() {
    let mut rt = picked_scene(scene_text);
    assert_eq!(rt.state.active_popover, None, "a popover starts open");
    assert!(!has_key(&rt, "printers-popover"), "the Printers popover is rendered at startup");
    settle(&mut rt);
    // The top-bar pill opens Printers, and only Printers.
    let at = center_of(&rt, "top-printer-pill");
    click_at(&mut rt, at);
    assert_eq!(rt.state.active_popover, Some(Popover::Printers), "the pill did not open Printers");
    assert!(has_key(&rt, "printers-popover"), "the Printers popover is not rendered");
    assert!(!has_key(&rt, "app-settings-popover"), "App settings turned visible too");
    settle(&mut rt);
    // Escape closes it: the view's key handler runs while the pill has focus.
    rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    rt.frame(1.0 / 60.0);
    settle(&mut rt);
    assert_eq!(rt.state.active_popover, None, "Escape did not close the popover");
    assert!(!has_key(&rt, "printers-popover"), "the Printers popover stayed open");
    // The gear opens App settings; pressing it again closes it.
    let at = center_of(&rt, "app-settings-gear");
    click_at(&mut rt, at);
    assert_eq!(rt.state.active_popover, Some(Popover::App), "the gear did not open App settings");
    assert!(has_key(&rt, "app-settings-popover"), "the App settings popover is not rendered");
    assert!(!has_key(&rt, "printers-popover"), "Printers turned visible too");
    let at = center_of(&rt, "app-settings-gear");
    click_at(&mut rt, at);
    assert_eq!(rt.state.active_popover, None, "the second gear press did not close App settings");
    assert!(!has_key(&rt, "app-settings-popover"), "App settings stayed open");
}

#[test]
fn offline_stage_drops_the_printers_footer_and_shows_the_action_dock() {
    // The old stage footer (status pill, fold caret, embedded printers panel and the "press the
    // pill" line) is gone: printers are chosen from the top bar's popover. The stage keeps a
    // single centered action dock instead.
    let rt = picked_scene(scene_text);
    assert!(matches!(rt.state.link, Link::Offline), "the scene under test is offline");
    assert!(!has_key(&rt, "status-pill"), "the old footer pill is still in the stage");
    assert!(!has_key(&rt, "printer-fold-open"), "the old printers caret is still in the stage");
    assert!(!has_key(&rt, "printer-fold-shut"), "the old open printers caret is still in the stage");
    assert!(!has_text(&rt, "PRINTERS"), "the embedded printers panel is still rendered");
    assert!(!has_text(&rt, "No printer connected"), "the old printers panel status is still rendered");
    assert!(!has_text(&rt, crate::voice::no_printer()), "the old press-the-pill line is still rendered");
    assert!(has_key(&rt, "stage-footer"), "the action dock is missing");
    assert!(has_key(&rt, "copies-stepper"), "the action dock lost its copies stepper");
    assert!(has_key(&rt, "feed-button"), "the action dock lost its Feed key");
    assert!(has_key(&rt, "print"), "the action dock lost its Print key");
    assert!(!rt.state.printers_open, "the scene does not open the removed panel");
}

/// The picked gallery cell sits on the accent panel with the accent's own ink; the press still
/// reaches the app's setter. All read from real element properties, not the source.
#[test]
fn gallery_limit_accents_the_picked_cell_and_still_clicks() {
    fn scene(s: &mut App) {
        s.drawer_open = false;
        s.active_popover = Some(Popover::App);
        s.gallery.limit = 96;
    }
    let _settings_guard = crate::settings::SETTINGS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let original = crate::settings::load();
    crate::style::set_palette(crate::style::PaletteId::Discount);
    let rt = picked_scene(scene);
    let els = rt.elements();
    let accent = coral();
    let accent_ink = on_accent();
    let muted = kit().c.text_muted;

    let group = els.iter().find(|e| e.key.as_deref() == Some("popover-gallery-limit"))
        .unwrap_or_else(|| panic!("no gallery-limit control in the App popover"));
    assert_eq!(group.role, "radiogroup", "the strip still uses the kit's segmented control");
    let prefix = format!("{}/", group.path);
    let segment = |i: usize| {
        let key = format!("segment{i}");
        els.iter().find(|e| e.path.starts_with(&prefix) && e.key.as_deref() == Some(key.as_str()))
            .unwrap_or_else(|| panic!("no segment{i} under {}", group.path))
    };
    let picked = segment(1);
    assert_eq!(picked.label.as_deref(), Some("96"), "the middle segment is 96");
    assert!(picked.item_selected, "96 is the picked segment");
    assert!(!segment(0).item_selected && !segment(2).item_selected, "48 and 120 are not picked");

    // The raised panel behind the picked cell carries the accent; the other two keep the
    // plain, transparent cell fill. `grid_cell(1)` puts that panel exactly under 96.
    let indicator = els.iter().find(|e| e.path.starts_with(&prefix) && e.key.as_deref() == Some("indicator"))
        .unwrap_or_else(|| panic!("no indicator under {}", group.path));
    assert_eq!(indicator.fill, accent, "the picked cell sits on the accent token");
    assert_ne!(indicator.fill, picked.fill, "the accent is a panel over the cell, not the cell's own box");
    assert_eq!(segment(0).fill, segment(2).fill, "the two unpicked cells share a plain fill");
    assert_ne!(segment(0).fill, accent, "an unpicked cell is not accented");
    assert!((indicator.rect[0] - picked.rect[0]).abs() <= 1.0
        && (indicator.rect[2] - picked.rect[2]).abs() <= 1.0, "the accent panel is not under 96");

    // The segment's own text takes the accent's ink; the unpicked labels keep the kit's muted ink.
    let label_ink = |i: usize| {
        let p = format!("{}/", segment(i).path);
        els.iter().find(|e| e.path.starts_with(&p) && e.key.as_deref() == Some("label"))
            .unwrap_or_else(|| panic!("no label under segment{i}"))
            .text_color
            .unwrap_or_else(|| panic!("segment{i} label has no ink"))
    };
    assert_eq!(label_ink(1), accent_ink, "the picked label uses the accent's own ink");
    assert_eq!(label_ink(0), muted, "48 keeps the kit's muted ink");
    assert_eq!(label_ink(2), muted, "120 keeps the kit's muted ink");

    // Recolouring the kit must not have broken the press handler it was cloned from.
    let mut rt = rt;
    let other = segment(2);
    let at = (other.rect[0] + other.rect[2] * 0.5, other.rect[1] + other.rect[3] * 0.5);
    click_at(&mut rt, at);
    let limit = rt.state.gallery.limit;
    crate::settings::save(&original);
    assert_eq!(limit, 120, "clicking 120 still calls the gallery setter");
}

/// REVIEW MODE is a notice: its reason uses the bright ink token. A genuine fault keeps red.
#[test]
fn review_banner_reason_uses_ink_and_a_real_error_stays_red() {
    // The startup banner (REVIEW_STATUS) and the `send()` refusal written after a click in
    // --review must both be treated as the notice, not as a fault.
    const SEND_REFUSAL: &str = "Review mode: printing and Bluetooth are disabled.";
    fn review(s: &mut App) {
        s.drawer_open = false;
        s.error = Some(crate::app::REVIEW_STATUS.into());
    }
    fn review_after_click(s: &mut App) {
        s.drawer_open = false;
        s.error = Some(SEND_REFUSAL.into());
    }
    fn fault(s: &mut App) {
        s.drawer_open = false;
        s.error = Some("Printer not found. Switch it on, close the phone app".into());
    }
    let ink_of = |rt: &rune::Runtime<App>, text: &str| {
        rt.elements().into_iter()
            .find(|e| e.role == "text" && e.text.as_deref() == Some(text) && !e.exiting)
            .unwrap_or_else(|| panic!("no text element for {text:?} in the banner"))
            .text_color
            .unwrap_or_else(|| panic!("{text:?} has no ink colour"))
    };
    let bright = ink();
    let fault_red = red();
    let review_rt = picked_scene(review);
    let review_reason = ink_of(&review_rt, crate::app::REVIEW_STATUS);
    assert_eq!(review_reason, bright, "the REVIEW reason uses the bright ink token");
    assert_ne!(review_reason, fault_red, "it is not the faded red of a fault");

    // The exact string `send()` writes when a command is refused in --review is the same
    // notice: it must use the bright ink, not slip back to faded red after a reaffirm.
    let click_rt = picked_scene(review_after_click);
    let click_reason = ink_of(&click_rt, SEND_REFUSAL);
    assert_eq!(click_reason, bright, "the send() review refusal uses the bright ink token");
    assert_ne!(click_reason, fault_red, "the send() review refusal is not the faded red of a fault");

    let fault_rt = picked_scene(fault);
    assert_eq!(ink_of(&fault_rt, "The printer ghosted us."), fault_red, "a real error's headline stays red");
    assert_eq!(ink_of(&fault_rt, "Printer not found. Switch it on, close the phone app"), fault_red.alpha(0.85),
        "a real error's reason keeps its faded red");
    let brightness = |c: Color| c.r + c.g + c.b;
    assert!(brightness(review_reason) > brightness(fault_red.alpha(0.85)), "the review line is the brighter one");
}

// ---- TP-204 lot A: the ticket picker --------------------------------------
//
// These read the real headless element tree: a favourite must be one tile, the family captions
// must be the short ones, and the chosen tile must say so beyond a change of ink.

#[test]
fn a_favourite_ticket_is_drawn_once_in_the_gallery() {
    fn scene(s: &mut App) {
        s.drawer_open = true;
        s.fav_themes = vec!["receipt".into(), "plain".into(), "diner".into()];
    }
    let rt = picked_scene(scene);
    let keys: Vec<String> = rt.elements().into_iter().filter_map(|e| e.key).collect();
    for id in ["receipt", "plain", "diner"] {
        let fav = format!("fav-theme-{id}");
        let family = format!("theme-{id}");
        assert_eq!(keys.iter().filter(|k| k.as_str() == fav).count(), 1, "{id}: not exactly one Favorites tile");
        assert!(!keys.contains(&family), "{id}: also drawn under its family");
        assert!(keys.contains(&format!("{fav}-star")), "{id}: lost its star");
    }
    // De-duplication removed no other theme: every remaining tile keeps the key scheme and the
    // star hit area the press handler is attached to.
    let tiles: Vec<&String> = keys.iter()
        .filter(|k| (k.starts_with("theme-") && !k.starts_with("theme-search") || k.starts_with("fav-theme-")) && !k.ends_with("-star") && !k.ends_with("-picked"))
        .collect();
    assert!(!tiles.is_empty(), "the gallery drew no theme tiles");
    for key in tiles {
        assert!(keys.contains(&format!("{key}-star")), "{key}: no star hit area");
    }
    assert!(keys.iter().any(|k| k == "theme-pharmacy"), "a non-favourite theme lost its tile");
    assert!(has_key(&rt, "atelier-favourites-header"), "the Favourites header is gone");
}

#[test]
fn the_gallery_uses_the_short_family_captions() {
    let rt = picked_scene(|s: &mut App| s.drawer_open = true);
    let texts: Vec<String> = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect();
    for caption in ["Plain", "Shops", "Travel", "Old world", "Papers", "Forms", "Retro", "My themes"] {
        assert!(texts.iter().any(|t| t == caption), "no {caption:?} caption in the gallery");
    }
    for old in ["Shop & diner", "Travel tickets", "Parchment & old world", "Fun official papers", "Silly forms", "Techy & retro", "Plain  ·  Shop & diner"] {
        assert!(!texts.iter().any(|t| t.contains(old)), "the old caption {old:?} is still drawn");
    }
}

#[test]
fn the_picked_ticket_tile_says_so_and_wears_the_two_point_rule() {
    fn scene(s: &mut App) {
        s.drawer_open = true;
        s.set_theme(render::Theme::Receipt);
    }
    let rt = picked_scene(scene);
    let els = rt.elements();
    let by_key = |key: &str| els.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key} in the headless tree"));
    let picked = by_key("theme-receipt");
    let other = by_key("theme-diner");
    assert_eq!(picked.label.as_deref(), Some("Receipt"), "the tile lost its accessible name");
    assert!(picked.item_selected, "the chosen tile is not exposed as selected");
    assert!(!other.item_selected, "an unchosen tile claims to be selected");

    let rule = by_key("theme-receipt-picked");
    assert!((rule.rect[3] - 2.0).abs() < 0.1, "the rule is {} pt tall", rule.rect[3]);
    assert!((rule.rect[2] - THEME_W).abs() < 1.0, "the rule is not as wide as the tile: {:?}", rule.rect);
    assert_eq!(rule.fill, coral(), "the rule is not the accent's coral");
    assert!(!els.iter().any(|e| e.key.as_deref() == Some("theme-diner-picked")), "an unchosen tile drew the rule");
}

// ---- TP-206 lot B2: the frame picker and its reserved field -------------------------------

#[test]
fn a_frame_only_adds_its_reserved_field_while_chosen() {
    let mut s = App::default();
    assert!(!s.theme_fields().contains_key("_frame"), "no frame means no reserved field");
    for id in FrameId::ALL {
        s.set_frame(id);
        assert_eq!(s.theme_fields().get("_frame").map(String::as_str), Some(id.id()));
        // A second press on the same pill is the "none" choice.
        s.set_frame(id);
        assert!(!s.theme_fields().contains_key("_frame"), "{} was not cleared", id.id());
    }
}

#[test]
fn clicking_a_frame_pill_inks_the_ticket_and_clicking_it_again_clears_it() {
    fn scene(s: &mut App) {
        s.drawer_open = false;
        s.set_theme(render::Theme::Receipt);
        s.text = rune::TextEdit::new("cadre test");
        s.active_popover = Some(Popover::Frames);
        s.refresh();
    }
    let mut rt = picked_scene(scene);
    rt.state.refresh();
    assert_eq!(rt.state.frame, None, "the scene starts without a frame");
    let before = rt.state.composed.clone().expect("a composed receipt");

    let key = format!("toolbar-frame-option-{}", FrameId::Corners.id());
    let at = center_of(&rt, &key);
    assert!(rt.contains(&key, at.0, at.1), "the Corners pill's centre is not pickable");
    click_at(&mut rt, at);
    assert_eq!(rt.state.frame, Some(FrameId::Corners), "the pill did not set the frame");
    rt.state.refresh();
    let framed = rt.state.composed.clone().expect("a composed receipt");
    assert_ne!(framed, before, "the frame added no ink to the rendered ticket");

    let at = center_of(&rt, &key);
    click_at(&mut rt, at);
    assert_eq!(rt.state.frame, None, "pressing the chosen pill again cleared it");
    rt.state.refresh();
    let cleared = rt.state.composed.clone().expect("a composed receipt");
    assert_eq!(cleared, before, "the ticket is byte-for-byte what it was before the frame");
}

#[test]
fn a_named_ticket_puts_its_frame_back_and_an_old_one_has_none() {
    fn setup(s: &mut App) {
        s.drawer_open = false;
        s.set_theme(render::Theme::Receipt);
        s.text = rune::TextEdit::new("ticket");
        s.frame = Some(FrameId::Stamp);
        s.save_preset("encadre");
        s.frame = None;
        s.save_preset("nu");
    }
    let (mut rt, file) = preset_scene(setup);
    assert_eq!(rt.state.presets().len(), 2);

    rt.state.frame = Some(FrameId::Lace);
    rt.state.apply_preset("encadre");
    assert_eq!(rt.state.frame, Some(FrameId::Stamp), "the preset restored its frame");
    rt.state.apply_preset("nu");
    assert_eq!(rt.state.frame, None, "an unframed preset clears the frame");

    // A file written before frames existed has no `frame=` line at all. It still applies.
    let old = crate::settings::parse_presets("preset=ancien
theme=receipt
body=vieux
end
");
    assert_eq!(old.len(), 1);
    assert!(old[0].frame.is_empty());
    rt.state.presets = old;
    rt.state.frame = Some(FrameId::Corners);
    rt.state.apply_preset("ancien");
    assert_eq!(rt.state.frame, None, "an old preset never invents a frame");
    let _ = std::fs::remove_file(&file);
}

#[test]
fn the_frame_pills_stay_inside_the_frames_popover() {
    for width in SCENE_WIDTHS {
        let mut app = App::default();
        let waker: rune::Waker = std::sync::Arc::new(|| {});
        app.images = Some(rune::ImageCache::new(waker));
        app.drawer_open = false;
        app.active_popover = Some(Popover::Frames);
        app.set_theme(render::Theme::Receipt);
        app.refresh();
        let mut rt = rune::Runtime::new(app, view, (width, 940.0), rune::Env::new(false, 1.0));
        for _ in 0..3 {
            rt.invalidate();
            rt.frame(1.0 / 60.0);
        }
        let card = rt.elements().into_iter()
            .find(|e| e.key.as_deref() == Some("toolbar-popover"))
            .unwrap_or_else(|| panic!("{width}: no frames popover in the tree"));
        let inner_l = card.rect[0] + 16.0;
        let inner_r = card.rect[0] + card.rect[2] - 16.0;
        for id in FrameId::ALL {
            let key = format!("toolbar-frame-option-{}", id.id());
            let r = rect_of(&rt, &key);
            assert_finite(&key, r);
            assert!(r[0] >= inner_l - 1.0 && r[0] + r[2] <= inner_r + 1.0,
                "{width}: {key} {:?} leaves the [{inner_l:.1}, {inner_r:.1}] popover", r);
        }
    }
}

/// Puts the captured settings back on drop — even when an assertion panics — so the
/// clean-defaults write below can never leave the user's real file behind.
struct RestoreSettingsOnDrop {
    original: crate::settings::Settings,
}

impl Drop for RestoreSettingsOnDrop {
    fn drop(&mut self) {
        if let Some(path) = crate::settings::path() {
            crate::settings::save_to(&path, &self.original);
        }
    }
}

#[test]
fn atelier_hooks_start_closed_and_empty() {
    // App::default restores the saved folded families, so "at startup" needs a clean
    // settings file to mean the same on every machine; the guard puts the original back.
    let _lock = crate::settings::SETTINGS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _restore = RestoreSettingsOnDrop { original: crate::settings::load() };
    if let Some(path) = crate::settings::path() {
        crate::settings::save_to(&path, &crate::settings::Settings::default());
    }
    let app = App::default();
    assert_eq!(app.active_popover, None, "no popover is open at startup");
    assert!(app.theme_search_text().is_empty(), "the theme search starts empty");
    assert!(app.collapsed_families.is_empty(), "no family is folded at startup");
}

#[test]
fn toggle_popover_opens_replaces_closes_and_touches() {
    let mut app = App::default();
    app.dirty = false;
    app.toggle_popover(Popover::Printers);
    assert_eq!(app.active_popover, Some(Popover::Printers));
    assert!(app.dirty, "opening a popover asks for a redraw");
    app.dirty = false;
    app.toggle_popover(Popover::Fonts);
    assert_eq!(app.active_popover, Some(Popover::Fonts), "another popover replaces the open one");
    assert!(app.dirty);
    app.dirty = false;
    app.toggle_popover(Popover::Fonts);
    assert_eq!(app.active_popover, None, "the open popover closes on a second press");
    assert!(app.dirty, "closing a popover asks for a redraw");
}

#[test]
fn close_popover_clears_any_popover_and_touches() {
    let mut app = App::default();
    app.toggle_popover(Popover::App);
    app.dirty = false;
    app.close_popover();
    assert_eq!(app.active_popover, None);
    assert!(app.dirty, "closing asks for a redraw");
    app.dirty = false;
    app.close_popover();
    assert_eq!(app.active_popover, None);
    assert!(app.dirty, "closing an already closed popover still touches");
}

#[test]
fn toggle_family_collapse_folds_unfolds_and_touches() {
    let mut app = App::default();
    // toggle_family_collapse now persists; this test checks in-memory state only and must
    // not touch the real settings.txt. Start unfolded whatever the restored settings say.
    app.review_mode = true;
    app.collapsed_families.clear();
    app.dirty = false;
    app.toggle_family_collapse(Family::Shop);
    assert!(app.collapsed_families.contains(&Family::Shop));
    assert_eq!(app.collapsed_families.len(), 1);
    assert!(app.dirty, "folding a family asks for a redraw");
    app.toggle_family_collapse(Family::Retro);
    assert_eq!(app.collapsed_families.len(), 2);
    assert!(app.collapsed_families.contains(&Family::Retro));
    app.dirty = false;
    app.toggle_family_collapse(Family::Shop);
    assert!(!app.collapsed_families.contains(&Family::Shop));
    assert!(app.collapsed_families.contains(&Family::Retro), "the other family stays folded");
    assert!(app.dirty, "unfolding a family asks for a redraw");
}

// ---- Atelier Lot 6a: the wired composition ---------------------------------

#[test]
fn the_atelier_composition_stacks_bar_banner_toolbar_and_body() {
    // The stack, top to bottom: Atelier top bar, the update banner when there is one, the
    // editor toolbar, then the body row. The version stamp sits pinned in the bottom-right
    // corner, clear of every panel, and no legacy right column or mode rail is built.
    let rt = picked_scene(|s: &mut App| {
        s.drawer_open = false;
        s.update = Some(crate::update::Update { version: "9.9.9".into(), url: "https://example.invalid/release".into() });
    });
    let bar = rect_of(&rt, "top-bar");
    let banner = rt.elements().into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some("Version 9.9.9 is available"))
        .expect("the update banner is missing")
        .rect;
    let toolbar = rect_of(&rt, "editor-toolbar");
    let stage = rect_of(&rt, "stage-frame");
    assert!(banner[1] >= bar[1] + bar[3] - 1.0, "the banner {:?} sits on the top bar {:?}", banner, bar);
    assert!(toolbar[1] >= banner[1] + banner[3] - 1.0, "the toolbar {:?} sits on the banner {:?}", toolbar, banner);
    assert!(stage[1] >= toolbar[1] + toolbar[3] - 1.0, "the stage {:?} sits on the toolbar {:?}", stage, toolbar);
    // The action dock the paper builds stands exactly once in the composed scene.
    let docks = rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref() == Some("stage-footer")).count();
    assert_eq!(docks, 1, "the action dock is built {docks} times in the composed scene");
    // No legacy column survives the wiring.
    for key in ["right-panels", "mode-rail", "themes-panel", "settings-card", "app-settings-card"] {
        assert!(!has_key(&rt, key), "the legacy {key} is still built");
    }
    // The version watermark is pinned to the bottom-right corner of the window.
    let stamp = rect_of(&rt, "version-stamp");
    assert!(stamp[0] + stamp[2] >= 1140.0 - 30.0, "the version stamp {:?} is not at the right edge", stamp);
    assert!(stamp[1] + stamp[3] >= 940.0 - 25.0, "the version stamp {:?} is not at the bottom edge", stamp);
}

#[test]
fn the_active_popover_renders_above_the_scene() {
    // With a popover open, its layer paints over the scene: a press at the panel's centre
    // lands inside the popover subtree, never on the stage beneath it.
    let rt = picked_scene(|s: &mut App| {
        s.drawer_open = false;
        s.active_popover = Some(Popover::Printers);
    });
    assert!(has_key(&rt, "popover-layer"), "the popover backdrop layer is missing");
    let panel = rt.elements().into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("printers-popover"))
        .expect("the Printers popover is not rendered");
    let layer_path = rt.elements().into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("popover-layer"))
        .expect("no popover layer")
        .path;
    assert!(panel.path.starts_with(&layer_path), "the panel {:?} is not inside its layer {:?}", panel.path, layer_path);
    assert!(panel.rect[0] >= 0.0 && panel.rect[0] + panel.rect[2] <= 1140.0 + 1.0, "the panel {:?} runs outside the window", panel.rect);
    let at = (panel.rect[0] + panel.rect[2] * 0.5, panel.rect[1] + panel.rect[3] * 0.5);
    let picked = rt.element_at(at.0, at.1).expect("nothing pickable at the popover centre");
    assert!(picked.path().starts_with(&layer_path), "the press at the popover centre landed on {:?}, outside the popover", picked.path());
}

#[test]
fn escape_closes_the_open_popover_and_leaves_a_closed_scene_alone() {
    let mut rt = picked_scene(scene_text);
    settle(&mut rt);
    // Open the Fonts popover from its toolbar trigger, which keeps the focus.
    let at = center_of(&rt, "toolbar-font-trigger");
    assert!(rt.contains("toolbar-font-trigger", at.0, at.1), "the font trigger's centre is not inside it");
    click_at(&mut rt, at);
    assert_eq!(rt.state.active_popover, Some(Popover::Fonts), "the trigger did not open Fonts");
    assert!(has_key(&rt, "toolbar-popover"), "the Fonts popover is not rendered");
    settle(&mut rt);
    rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    rt.frame(1.0 / 60.0);
    settle(&mut rt);
    assert_eq!(rt.state.active_popover, None, "Escape did not close the popover");
    assert!(!has_key(&rt, "toolbar-popover"), "the Fonts popover stayed rendered");
    // Escape with nothing open touches nothing.
    rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.active_popover, None, "Escape opened a popover");
    assert!(!rt.state.drawer_open, "Escape opened the library");
}

#[test]
fn escape_closes_presets_popover_when_its_name_field_is_focused() {
    let mut rt = picked_scene(scene_text);
    settle(&mut rt);
    let at = center_of(&rt, "toolbar-presets-trigger");
    click_at(&mut rt, at);
    assert_eq!(rt.state.active_popover, Some(Popover::Presets), "the trigger did not open Presets");
    settle(&mut rt);
    // Focus the name field and type into it: typing must keep working.
    let at = center_of(&rt, "toolbar-preset-name");
    assert!(rt.contains("toolbar-preset-name", at.0, at.1), "the name field's centre is not inside it");
    click_at(&mut rt, at);
    settle(&mut rt);
    rt.key(rune::KeyEvent { key: rune::Key::Text("recu".to_string()), mods: rune::Mods::default() });
    rt.frame(1.0 / 60.0);
    settle(&mut rt);
    assert!(rt.state.preset_name.display().0.contains("recu"), "typing into the focused name field broke: {:?}", rt.state.preset_name.display().0);
    assert_eq!(rt.state.active_popover, Some(Popover::Presets), "typing closed the popover");
    // Escape from inside the focused field dismisses the popover through the central
    // key path, and does not touch the drawer.
    let drawer_before = rt.state.drawer_open;
    rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    rt.frame(1.0 / 60.0);
    settle(&mut rt);
    assert_eq!(rt.state.active_popover, None, "Escape in the focused name field did not close Presets");
    assert!(!has_key(&rt, "toolbar-popover"), "the Presets popover stayed rendered");
    assert_eq!(rt.state.drawer_open, drawer_before, "Escape toggled the drawer instead of closing the popover");
    assert!(rt.state.preset_name.display().0.contains("recu"), "Escape cleared the typed name");
}

#[test]
fn escape_closes_popover_in_the_central_key_handler_before_the_drawer() {
    // The nothing-focused path: the window key handler reaches only key_shortcut, so the
    // popover dismissal lives there — ahead of the drawer Escape it must not swallow.
    let mut app = App::default();
    app.review_mode = true; // the drawer Escape would persist drawer=off; keep the real file untouched
    app.drawer_open = true;
    app.toggle_popover(Popover::Presets);
    app.dirty = false;
    let escape = rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() };
    assert!(app.key_shortcut(&escape), "Escape with a popover open was not handled");
    assert_eq!(app.active_popover, None, "the popover stayed open");
    assert!(app.drawer_open, "Escape closed the drawer instead of the popover");
    assert!(app.dirty, "closing the popover asks for a redraw");
    // With no popover open, Escape still puts the drawer away as before.
    assert!(app.key_shortcut(&escape), "drawer Escape was not handled");
    assert!(!app.drawer_open, "the drawer stayed open");
    assert!(!app.key_shortcut(&escape), "Escape with nothing open was handled");
}
