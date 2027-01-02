use super::*;

// The test module used to be inline in `app.rs`, where it saw the parent module's imports.
// `use super::*` only re-exports public items, so the private ones the tests reach for are
// imported here explicitly.
use std::path::PathBuf;
use std::time::Instant;

use rune::{ImageCache, KeyEvent, TextEdit};

use crate::ble::{Cmd, Event};
use crate::gallery;
use crate::ipc::IpcMsg;
use crate::protocol::{self, Bitmap};
use crate::render::{self, Align, FontChoice, TextOpts, Theme};
use crate::settings;
use crate::term;
use crate::voice;

    use std::sync::atomic::{AtomicUsize, Ordering};

    static PRESET_TEST_FILE: AtomicUsize = AtomicUsize::new(0);

    /// A preset file of our own, so a test never writes into the user's config folder.
    fn preset_app() -> (App, PathBuf) {
        let n = PRESET_TEST_FILE.fetch_add(1, Ordering::Relaxed);
        let file = std::env::temp_dir().join(format!("tronic-preset-app-test-{}-{}.txt", std::process::id(), n));
        let mut app = App { preset_file: Some(file.clone()), ..App::default() };
        app.presets.clear();
        (app, file)
    }

    #[test]
    fn a_saved_plain_ticket_is_reproduced_byte_for_byte_after_everything_changes() {
        let (mut app, file) = preset_app();
        app.text = TextEdit::new("deux lignes\nle héros");
        app.text_opts.px = 24.0;
        app.text_opts.font = FontChoice::Mono;
        app.text_opts.align = Align::Center;
        app.text_opts.invert = true;
        app.density = 2;
        app.copies = 3;
        app.space_after = 7;
        app.add_icon("star-fill");
        app.refresh();
        let before = app.composed.clone().expect("a Plain ticket");
        app.save_preset("jour");
        assert!(app.error.is_none());
        assert_eq!(app.presets().len(), 1);
        assert_eq!(app.presets()[0].name, "jour");

        app.text = TextEdit::new("autre chose");
        app.text_opts.px = 32.0;
        app.text_opts.font = FontChoice::Sans;
        app.text_opts.align = Align::Left;
        app.text_opts.invert = false;
        app.density = 0;
        app.copies = 1;
        app.space_after = 0;
        app.placements.clear();
        app.mode = Mode::Codes;
        app.refresh();
        assert_ne!(app.composed.clone().ok(), Some(before.clone()), "the state really moved on");

        app.apply_preset("jour");
        assert!(app.error.is_none());
        assert_eq!(app.composed.clone().expect("the preset ticket"), before, "the composed bitmap is identical");
        assert_eq!((app.density, app.copies, app.space_after), (2, 3, 7));
        assert_eq!((app.theme, app.mode), (Theme::Plain, Mode::Text));
        assert_eq!(app.placements.len(), 1);
        assert_eq!(app.placements[0].name, "star-fill");
        assert_eq!(app.text_opts.px, 24.0);
        assert_eq!(app.text_opts.font, FontChoice::Mono);
        assert_eq!(app.text_opts.align, Align::Center);
        assert!(app.text_opts.invert);

        // The saved name is on disk, so a new run can find it again.
        let reloaded = App { preset_file: Some(file.clone()), presets: settings::load_presets_from(&file), ..App::default() };
        assert_eq!(reloaded.presets().len(), 1, "the preset survives a restart");
        assert_eq!(reloaded.presets()[0].name, "jour");
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn a_saved_themed_ticket_with_a_placement_is_reproduced_byte_for_byte() {
        let (mut app, file) = preset_app();
        app.set_theme(Theme::Receipt);
        *app.edit_for("store") = TextEdit::new("LE SHOP DES RÊVES");
        *app.edit_for("address") = TextEdit::new("12, rue du Café");
        app.add_icon("heart-fill");
        app.move_icon(0, 140, 90);
        app.refresh();
        let before = app.composed.clone().expect("a Receipt ticket with an icon");
        app.save_preset("recu");

        app.set_theme(Theme::Diner);
        app.placements.clear();
        app.refresh();
        assert_ne!(app.composed.clone().ok(), Some(before.clone()), "a different theme draws a different ticket");

        app.apply_preset("recu");
        assert_eq!(app.composed.clone().expect("the preset ticket"), before, "theme, fields and icon all came back");
        assert_eq!(app.theme, Theme::Receipt);
        assert_eq!(app.theme_edits.get("store").unwrap().display().0, "LE SHOP DES RÊVES");
        assert_eq!(app.theme_edits.get("address").unwrap().display().0, "12, rue du Café");
        assert_eq!(app.placements.len(), 1);
        assert_eq!((app.placements[0].name.as_str(), app.placements[0].x, app.placements[0].y), ("heart-fill", 164, 114));
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn two_presets_keep_their_own_theme_and_body() {
        let (mut app, file) = preset_app();
        app.text = TextEdit::new("premier ticket");
        app.save_preset("un");
        app.set_theme(Theme::Receipt);
        *app.edit_for("store") = TextEdit::new("MAGASIN");
        app.save_preset("deux");
        assert_eq!(app.presets().len(), 2);

        app.apply_preset("un");
        assert_eq!((app.theme, app.text.display().0), (Theme::Plain, "premier ticket".to_string()));
        app.apply_preset("deux");
        assert_eq!(app.theme, Theme::Receipt);
        assert_eq!(app.text.display().0, Theme::Receipt.sample());
        assert_eq!(app.theme_edits.get("store").unwrap().display().0, "MAGASIN");
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn deleting_a_preset_removes_only_that_name() {
        let (mut app, file) = preset_app();
        app.save_preset("un");
        app.save_preset("deux");
        app.delete_preset("un");
        assert!(app.error.is_none());
        assert_eq!(app.presets().len(), 1);
        assert_eq!(app.presets()[0].name, "deux");
        let on_disk = settings::load_presets_from(&file);
        assert_eq!(on_disk.len(), 1, "the deletion was written out");
        assert_eq!(on_disk[0].name, "deux");
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn bad_preset_names_are_reported_and_never_panic() {
        let (mut app, file) = preset_app();
        app.save_preset("   ");
        assert!(app.error.is_some(), "an empty name is refused");
        assert!(app.presets().is_empty());
        app.save_preset("a name with a\nnewline");
        assert!(app.error.is_some());
        assert!(app.presets().is_empty());
        app.save_preset("un");
        app.error = None;
        app.apply_preset("missing");
        assert!(app.error.is_some(), "an unknown name is refused");
        assert_eq!(app.presets().len(), 1, "and nothing was removed");
        app.error = None;
        app.delete_preset("missing");
        assert!(app.error.is_some());
        assert_eq!(app.presets().len(), 1);
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn an_empty_text_cannot_be_printed_even_when_connected() {
        let mut app = App { link: Link::Online("p".into()), ..App::default() };
        app.refresh();
        assert!(!app.can_print());
        app.text = TextEdit::new("hello");
        app.refresh();
        assert!(app.can_print());
    }

    #[test]
    fn an_empty_plain_ticket_is_a_blank_sheet_with_a_body_to_write_in() {
        let mut app = App::default();
        assert_eq!((app.mode, app.theme), (Mode::Text, Theme::Plain), "the startup state");
        let sheet = app.compose().expect("a blank sheet, not an error");
        assert!(sheet.height > render::TEETH, "the paper stands out of the slot");
        app.refresh();
        assert_eq!(app.composed.as_ref().unwrap().height, sheet.height, "the stage shows it");
        let body = app.regions.iter().find(|r| r.key == "body").expect("the sheet says where to write");
        assert_eq!((body.x0, body.x1), (0, protocol::WIDTH_DOTS), "the full width is writable");
        assert_eq!((body.y0, body.y1), (0, sheet.height), "and the whole sheet is");
        // Clicking the sheet starts the text box; one character brings the real rendering back.
        app.edit_region("body");
        assert_eq!(app.editing.as_deref(), Some("body"));
        assert!(app.text.focused);
        app.text = TextEdit::new("A");
        app.refresh();
        assert_eq!(app.composed.as_ref().unwrap().height, render::text("A", app.text_opts).unwrap().height);
    }

    /// Count dots that turned black inside a pictogram-sized box: how we tell where an icon landed.
    fn added_ink(before: &Bitmap, after: &Bitmap, x: i32, y: i32) -> usize {
        let (x, y) = (x as usize, y as usize);
        let mut n = 0;
        for row in y..y + ICON_DOTS as usize {
            for col in x..x + ICON_DOTS as usize {
                if after.get(col, row) && !before.get(col, row) {
                    n += 1;
                }
            }
        }
        n
    }

    /// A Plain ticket tall enough for two 40-dot boxes at y = 24.
    fn tall_plain_app() -> App {
        let mut app = App::default();
        app.text = TextEdit::new("one\ntwo\nthree\nfour\nfive\nsix\nseven\neight");
        app
    }

    #[test]
    fn a_short_plain_ticket_still_receives_a_clamped_icon() {
        let mut app = App::default();
        app.text = TextEdit::new("hi");
        let bare = app.compose().expect("a one-line Plain ticket");
        assert!(bare.height < ICON_DEFAULT_Y as usize + ICON_DOTS as usize, "one line is shorter than the old skip threshold");
        app.add_icon("star-fill");
        let with = app.compose().expect("the icon composes on a short ticket");
        assert_eq!(with.height, bare.height, "clamping never adds a row");

        let x = ICON_DEFAULT_X.clamp(0, bare.width.saturating_sub(ICON_DOTS as usize) as i32);
        let y = ICON_DEFAULT_Y.min(bare.height.saturating_sub(ICON_DOTS as usize) as i32);
        assert!(y < ICON_DEFAULT_Y, "the box slid down onto the short paper instead of being dropped");
        assert!(added_ink(&bare, &with, x, y) > 0, "star ink landed at the clamped spot");
        assert!((x as usize + ICON_DOTS as usize) <= with.width, "the box stays on the paper horizontally");
        assert!((y as usize + ICON_DOTS as usize) <= with.height, "and vertically");

        // A body that is barely non-empty still keeps the icon on the paper.
        app.placements.clear();
        app.text = TextEdit::new("A");
        let bare_short = app.compose().unwrap();
        app.add_icon("star-fill");
        let with_short = app.compose().unwrap();
        let y_short = ICON_DEFAULT_Y.min(bare_short.height.saturating_sub(ICON_DOTS as usize) as i32);
        assert!(added_ink(&bare_short, &with_short, x, y_short) > 0, "still drawn on an even shorter body");
        assert!((y_short as usize + ICON_DOTS as usize) <= with_short.height, "box still on paper");
    }

    #[test]
    fn several_placements_are_all_drawn_over_a_pocket_ticket() {
        let mut app = tall_plain_app();
        let bare = app.compose().expect("a Plain ticket");
        assert!(bare.height >= ICON_DEFAULT_Y as usize + ICON_DOTS as usize, "the test paper is tall enough");
        app.add_icon("star-fill");
        app.add_icon("heart-fill");
        assert_eq!(app.placements.len(), 2, "there is no cap on how many may be pinned");
        app.move_icon(1, 176, 0); // 24 -> 200, well inside the 384-dot paper
        let with = app.compose().unwrap();
        assert_eq!(with.height, bare.height, "placements overwrite dots; they never add a row");
        assert!(added_ink(&bare, &with, ICON_DEFAULT_X, ICON_DEFAULT_Y) > 0, "the first icon is drawn");
        assert!(added_ink(&bare, &with, 200, ICON_DEFAULT_Y) > 0, "the second icon is drawn too");
        app.refresh();
        assert_eq!(app.composed.as_ref().unwrap(), &with, "the preview and the print carry both");
    }

    #[test]
    fn removing_one_placement_leaves_the_other_in_place() {
        let mut app = tall_plain_app();
        let bare = app.compose().unwrap();
        app.add_icon("star-fill");
        app.add_icon("heart-fill");
        app.move_icon(1, 176, 0);
        app.dirty = false;
        app.remove_icon(0);
        assert_eq!(app.placements.len(), 1);
        assert_eq!(app.placements[0].name, "heart-fill");
        assert!(app.dirty, "removing asks for a redraw");
        let with = app.compose().unwrap();
        assert_eq!(added_ink(&bare, &with, ICON_DEFAULT_X, ICON_DEFAULT_Y), 0, "the removed icon is gone");
        assert!(added_ink(&bare, &with, 200, ICON_DEFAULT_Y) > 0, "the other one stays");
    }

    #[test]
    fn removing_icons_keeps_the_highlight_on_a_survivor_and_clears_it_at_the_end() {
        let mut app = tall_plain_app();
        app.add_icon("star-fill");
        app.add_icon("heart-fill");
        assert_eq!(app.icon, "heart-fill");
        app.remove_icon(0);
        assert_eq!(app.icon, "heart-fill", "the survivor stays highlighted");
        app.remove_icon(0);
        assert!(app.icon.is_empty(), "nothing left to highlight");
    }

    #[test]
    fn moving_a_placement_moves_its_ink_and_clamps_to_the_paper() {
        let mut app = tall_plain_app();
        let bare = app.compose().unwrap();
        app.add_icon("star-fill");
        let start = app.compose().unwrap();
        assert!(added_ink(&bare, &start, ICON_DEFAULT_X, ICON_DEFAULT_Y) > 0);
        app.dirty = false;
        app.move_icon(0, 100, 0);
        let moved = app.compose().unwrap();
        assert_eq!(added_ink(&bare, &moved, ICON_DEFAULT_X, ICON_DEFAULT_Y), 0, "the old spot is clean again");
        assert!(added_ink(&bare, &moved, ICON_DEFAULT_X + 100, ICON_DEFAULT_Y) > 0, "the ink moved with it");
        assert!(app.dirty, "moving asks for a redraw");
        app.move_icon(0, 10_000, 0);
        assert_eq!(app.placements[0].x, protocol::WIDTH_DOTS as i32 - ICON_DOTS as i32, "x stops at the right edge");
        app.move_icon(0, -10_000, 0);
        assert_eq!(app.placements[0].x, 0, "x stops at the left edge");
        app.move_icon(0, 0, -10_000);
        assert_eq!(app.placements[0].y, 0, "y never goes above the paper");
    }

    #[test]
    fn a_drag_uses_absolute_pointer_travel_so_the_icon_stays_under_the_cursor() {
        let mut app = tall_plain_app();
        app.add_icon("star-fill");
        assert_eq!((app.placements[0].x, app.placements[0].y), (ICON_DEFAULT_X, ICON_DEFAULT_Y));
        app.dirty = false;
        app.begin_icon_drag(0, 0.0, 0.0);
        // Rune reports total travel since the press, so these frames repeat the whole 10/20/30
        // points. An incremental move would land at 24 + 10 + 20 + 30 = 84.
        for travel in [10.0_f32, 20.0, 30.0] {
            app.drag_icon_to(travel, travel, 1.0);
        }
        assert_eq!((app.placements[0].x, app.placements[0].y), (54, 54));
        assert!(app.dirty, "a move asks for a redraw");
        // The same travel again changes nothing: no fresh offset is added on each frame.
        app.drag_icon_to(30.0, 30.0, 1.0);
        assert_eq!((app.placements[0].x, app.placements[0].y), (54, 54));
        // Letting go ends the drag: later travel reports cannot move the icon or touch the app.
        app.end_icon_drag();
        app.dirty = false;
        app.drag_icon_to(100.0, 100.0, 1.0);
        assert_eq!((app.placements[0].x, app.placements[0].y), (54, 54));
        assert!(!app.dirty, "and nothing after the release touches the app");
    }

    #[test]
    fn an_icon_drag_turns_pointer_points_into_paper_dots_at_the_stage_fit() {
        let mut app = tall_plain_app();
        app.add_icon("star-fill");
        let fit = 0.87_f32;
        app.begin_icon_drag(0, 0.0, 0.0);
        for travel in [10.0_f32, 20.0, 30.0] {
            app.drag_icon_to(travel, 0.0, fit);
        }
        // 30 / 0.87 = 34.48..., so the box sits at 24 + 34, not 24 + 30.
        assert_eq!(app.placements[0].x, ICON_DEFAULT_X + (30.0_f32 / fit) as i32);
        assert_eq!(app.placements[0].x, 58);
        app.drag_icon_to(30.0, 0.0, fit);
        assert_eq!(app.placements[0].x, 58, "a repeated travel is still absolute");
        // A press that reports travel already under way subtracts it, so the icon does not jump.
        app.end_icon_drag();
        app.begin_icon_drag(0, 10.0, 0.0);
        app.drag_icon_to(20.0, 0.0, 1.0);
        assert_eq!(app.placements[0].x, 68, "only the travel since the press counts");
        // Clamped the same way as a programmatic move.
        app.drag_icon_to(10_000.0, -10_000.0, 1.0);
        assert_eq!(app.placements[0].x, protocol::WIDTH_DOTS as i32 - ICON_DOTS as i32);
        assert_eq!(app.placements[0].y, 0);
    }

    #[test]
    fn an_unknown_or_empty_name_adds_no_placement() {
        let mut app = tall_plain_app();
        let bare = app.compose().unwrap();
        app.dirty = false;
        app.add_icon("not-an-icon");
        app.add_icon("");
        assert!(app.placements.is_empty(), "only vendored names are pinned");
        assert!(app.icon.is_empty(), "and the chip stays empty");
        assert!(!app.dirty, "nothing changed, so there is nothing to redraw");
        assert_eq!(app.compose().unwrap(), bare, "the ticket is byte-for-byte the same");
    }

    #[test]
    fn a_label_ticket_never_receives_a_placement() {
        let mut app = tall_plain_app();
        app.preferred_kind = Some(protocol::Kind::Label);
        let label = app.compose().unwrap();
        app.add_icon("star-fill");
        assert_eq!(app.placements.len(), 1, "the state keeps the pick");
        assert_eq!(app.compose().unwrap(), label, "but the label has no pictogram");
        app.refresh();
        assert_eq!(app.composed.as_ref().unwrap(), &label, "and neither does the preview");
    }

    #[test]
    fn a_themed_pocket_ticket_gets_the_placement_once_and_no_slot_is_fed() {
        let mut app = App::default();
        app.set_theme(Theme::Receipt);
        app.text = TextEdit::new("hello");
        let bare = app.compose().unwrap();
        app.add_icon("heart-fill");
        let with = app.compose().unwrap();
        assert!(bare.height >= ICON_DEFAULT_Y as usize + ICON_DOTS as usize, "the receipt is tall enough");
        assert_eq!(with.height, bare.height, "no free row is stacked under the frame");
        assert!(added_ink(&bare, &with, ICON_DEFAULT_X, ICON_DEFAULT_Y) > 0, "the pinned icon is drawn over the theme");
        assert!(!app.theme_fields().contains_key("_icon.receipt"), "the app no longer feeds the slot");
        app.refresh();
        assert_eq!(app.composed.as_ref().unwrap(), &with, "the preview matches the print");
    }

    #[test]
    fn theme_fields_carry_no_icon_slot_keys() {
        for theme in [Theme::Receipt, Theme::Coupon, Theme::Fridge] {
            let mut app = App::default();
            app.set_theme(theme);
            app.add_icon("heart-fill");
            let fields = app.theme_fields();
            assert!(
                fields.keys().all(|k| !k.starts_with("_icon")),
                "{:?} leaked an _icon key: {:?}",
                theme,
                fields.keys().filter(|k| k.starts_with("_icon")).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn placements_only_reach_pocket_text_tickets() {
        let mut app = App::default();
        app.add_icon("star-fill");
        let blank = app.compose().expect("a blank sheet");
        app.placements.clear();
        assert_eq!(app.compose().unwrap(), blank, "the blank sheet has no pictogram");

        app.add_icon("star-fill");
        app.code_text = TextEdit::new("https://example.com");
        app.mode = Mode::Codes;
        let code = app.compose().unwrap();
        app.placements.clear();
        assert_eq!(app.compose().unwrap(), code, "Codes has no pictogram");

        app.mode = Mode::Image;
        let image = app.compose().unwrap();
        app.add_icon("star-fill");
        assert_eq!(app.compose().unwrap(), image, "Image has no pictogram");
    }

    #[test]
    fn the_blank_plain_sheet_is_still_refused_at_print_time() {
        let (mut app, mut rx) = online_app();
        app.refresh();
        assert!(app.composed.is_ok(), "the blank sheet sits on the stage");
        app.print();
        assert_eq!(app.error.as_deref(), Some("nothing to print"));
        assert_eq!(app.printing, Printing::Idle);
        assert!(rx.try_recv().is_err(), "nothing was sent to the printer");
    }

    #[test]
    fn switching_mode_changes_what_is_composed() {
        let mut app = App::default();
        app.code_text = TextEdit::new("abc");
        app.mode = Mode::Codes;
        assert!(app.compose().is_ok());
        app.mode = Mode::Image;
        let sheet = app.compose().expect("no picture chosen: a blank sheet, not an error");
        assert!(sheet.height > render::TEETH, "the paper still stands out of the slot");
    }

    #[test]
    fn an_empty_code_is_a_blank_sheet_with_a_place_to_type_it() {
        let mut app = App { mode: Mode::Codes, ..App::default() };
        let sheet = app.compose().expect("a blank sheet, not an error");
        assert!(sheet.height > render::TEETH, "the paper stands out of the slot");
        app.refresh();
        assert_eq!(app.composed.as_ref().unwrap().height, sheet.height, "the stage shows it");
        let code = app.regions.iter().find(|r| r.key == "_code").expect("the sheet says where the code goes");
        assert_eq!((code.x0, code.x1), (0, protocol::WIDTH_DOTS), "the full width is the code box");
        assert_eq!((code.y0, code.y1), (0, sheet.height), "and the whole sheet is");
        // Clicking the sheet starts the code box; the first character turns it into the real code.
        app.edit_region("_code");
        assert_eq!(app.editing.as_deref(), Some("_code"));
        assert!(app.code_text.focused);
        app.code_text = TextEdit::new("A");
        app.refresh();
        assert_eq!(app.composed.as_ref().unwrap().height, render::code("A", app.code_opts).unwrap().height);
        assert_eq!(app.editing.as_deref(), Some("_code"), "the box stays up while the code is typed");
    }

    #[test]
    fn no_picture_is_a_blank_sheet_with_nothing_to_type_on() {
        let mut app = App { mode: Mode::Image, ..App::default() };
        let sheet = app.compose().expect("a blank sheet, not an error");
        assert!(sheet.height > render::TEETH, "the paper stands out of the slot");
        app.refresh();
        assert!(app.composed.is_ok(), "the stage shows it");
        assert!(app.regions.is_empty(), "the picture comes from the panel, not the paper");
    }

    #[test]
    fn an_empty_terminal_is_a_blank_sheet_with_nothing_to_type_on() {
        let mut app = App { mode: Mode::Terminal, ..App::default() };
        let sheet = app.compose().expect("a blank sheet, not an error");
        assert!(sheet.height > render::TEETH, "the paper stands out of the slot");
        app.refresh();
        assert!(app.composed.is_ok(), "the stage shows it");
        assert!(app.regions.is_empty(), "the lines arrive from the pipe, not the paper");
    }

    #[test]
    fn the_space_after_is_blank_rows_at_the_bottom_and_nothing_at_zero() {
        let content = render::text("hello", TextOpts::default()).unwrap();
        println!("a ticket is {} rows high; with 10 mm of blank paper below it, {} rows", content.height, with_space_after(content.clone(), 10).height);
        assert_eq!(with_space_after(content.clone(), 0), content, "0 mm changes nothing");
        let spaced = with_space_after(content.clone(), 10);
        assert_eq!(spaced.height, content.height + 10 * render::DOTS_PER_MM, "10 mm of paper below");
        assert_eq!(&spaced.data[..content.data.len()], &content.data[..], "the print itself is untouched");
        assert!(spaced.data[content.data.len()..].iter().all(|b| *b == 0), "and the rows below it are blank");
        let capped = with_space_after(content.clone(), 200);
        assert_eq!(capped.height, content.height + render::MAX_SPACE_MM as usize * render::DOTS_PER_MM, "more than the cap is cut to the cap");
    }

    #[test]
    fn the_saved_cap_on_the_blank_paper_is_the_printers_cap() {
        assert_eq!(settings::MAX_SPACE_MM, render::MAX_SPACE_MM, "the settings file cannot ask for more paper than the renderer");
    }

    #[test]
    fn text_and_codes_get_the_blank_paper_below_through_the_preview() {
        let composed = |space: u8, mode: Mode, body: &str| {
            let mut app = App { space_after: space, mode, ..App::default() };
            match mode {
                Mode::Text => app.text = TextEdit::new(body),
                Mode::Codes => app.code_text = TextEdit::new(body),
                _ => {}
            }
            app.refresh();
            app.composed.as_ref().expect("a ticket, not an error").clone()
        };
        for (mode, body) in [(Mode::Text, "hello"), (Mode::Codes, "https://example.com")] {
            let bare = composed(0, mode, body);
            let spaced = composed(10, mode, body);
            assert_eq!(spaced.height, bare.height + 10 * render::DOTS_PER_MM, "{mode:?}: 10 mm of blank paper below");
            let pad = 10 * render::DOTS_PER_MM * protocol::WIDTH_BYTES;
            assert_eq!(&spaced.data[..bare.data.len()], &bare.data[..], "{mode:?}: nothing else moves");
            assert!(spaced.data[bare.data.len()..].iter().all(|b| *b == 0), "{mode:?}: the rows below are blank paper");
            assert_eq!(spaced.data.len() - bare.data.len(), pad, "{mode:?}: and all of it is there");
        }
    }

    #[test]
    fn a_blank_sheet_is_never_padded() {
        for mode in [Mode::Text, Mode::Image, Mode::Codes, Mode::Terminal] {
            let mut app = App { space_after: 20, mode, ..App::default() };
            app.refresh();
            let sheet = app.compose().expect("a blank sheet, not an error");
            assert_eq!(app.composed.as_ref().unwrap().height, sheet.height, "{mode:?}: no job, no blank paper after it");
        }
    }

    #[test]
    fn the_blank_paper_below_a_print_is_sent_too() {
        let sent = |space: u8| {
            let (mut app, mut rx) = online_app();
            app.space_after = space;
            app.text = TextEdit::new("hello");
            app.refresh();
            app.print();
            let Ok(Cmd::Print(packets)) = rx.try_recv() else { panic!("a print") };
            packets.iter().map(Vec::len).sum::<usize>()
        };
        let bare = sent(0);
        let spaced = sent(10);
        assert!(spaced >= bare + 10 * render::DOTS_PER_MM * protocol::WIDTH_BYTES, "the blank rows reach the printer: {bare} then {spaced} bytes");
    }

    #[test]
    fn the_blank_sheets_of_the_other_tabs_are_still_refused_at_print_time() {
        for mode in [Mode::Image, Mode::Codes, Mode::Terminal] {
            let (mut app, mut rx) = online_app();
            app.mode = mode;
            app.refresh();
            assert!(app.composed.is_ok(), "{mode:?}: the sheet sits on the stage");
            assert!(!app.can_print(), "{mode:?}: the button is off");
            app.print();
            assert!(app.error.is_some(), "{mode:?}: the press says why");
            assert_eq!(app.printing, Printing::Idle, "{mode:?}: a refused print leaves the lifecycle alone");
            assert!(rx.try_recv().is_err(), "{mode:?}: nothing was sent to the printer");
        }
    }

    fn online_app() -> (App, tokio::sync::mpsc::UnboundedReceiver<Cmd>) {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        (App { cmd: Some(tx), link: Link::Online("p".into()), ..App::default() }, rx)
    }

    #[test]
    fn review_mode_refuses_every_command_at_the_send_gate() {
        let (mut app, mut rx) = online_app();
        app.review_mode = true;
        for cmd in [Cmd::Connect(None), Cmd::Disconnect, Cmd::Refresh, Cmd::Scan, Cmd::Print(vec![])] {
            assert!(!app.send(cmd), "the review gate refuses every command");
        }
        assert!(rx.try_recv().is_err(), "not one command reached the worker");
        assert!(app.error.as_deref().is_some_and(|e| e.contains("Review mode")), "{:?}", app.error);
        assert_eq!(app.status, REVIEW_STATUS);
    }

    #[test]
    fn a_refused_scan_or_connect_does_not_leave_a_stuck_pill_in_review_mode() {
        let (mut app, mut rx) = online_app();
        app.review_mode = true;
        app.preferred = Some("p".into());

        app.scan_printers();
        assert!(!app.scanning, "no worker will clear the flag, so never raise it");
        assert!(rx.try_recv().is_err(), "the scan never reached a worker");

        app.connect();
        assert_ne!(app.link, Link::Connecting, "a refused Connect must not read Connecting…");
        assert_eq!(app.link, Link::Offline);
        assert!(rx.try_recv().is_err(), "the connect never reached a worker");
        assert!(app.error.as_deref().is_some_and(|e| e.contains("Review mode")));
    }

    #[test]
    fn review_mode_silences_every_printing_entry_point() {
        let (mut app, mut rx, dir) = gallery_app("review", true, true);
        app.review_mode = true;
        app.preferred = Some("p".into());
        app.text = TextEdit::new("hello");
        app.refresh();
        let bitmap = app.composed.clone().expect("a real ticket: without the gate this would print");
        app.term.push("a line to print", Instant::now());
        write_png(&dir.join("new.png"));
        app.gallery.queue.push_back(dir.join("new.png"));

        app.print();
        assert!(app.press_at.is_none(), "even the button's press is not recorded");
        app.send_bitmap(&bitmap, 1, protocol::TEAR_OFF_DOTS, 0);
        app.flush_terminal(protocol::TEAR_OFF_DOTS);
        app.drain_gallery_queue();
        app.connect();
        app.scan_printers();
        app.refresh_info();
        app.disconnect();

        assert!(rx.try_recv().is_err(), "no Connect, Disconnect, Refresh, Scan or Print reached the worker");
        assert_eq!(app.printing, Printing::Idle, "no job was ever handed over");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn normal_mode_still_sends_a_print_job() {
        let (mut app, mut rx) = online_app();
        assert!(!app.review_mode, "the gate is off in a normal run");
        app.text = TextEdit::new("hello");
        app.refresh();
        app.print();
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))), "a normal click still prints");
        assert_eq!(app.printing, Printing::Sending);
    }

    #[test]
    fn review_mode_skips_the_persistence_closure() {
        let (mut app, _rx) = online_app();
        app.review_mode = true;
        let mut persisted = false;
        app.persist(|_| persisted = true);
        assert!(!persisted, "review mode never runs the write closure");

        app.review_mode = false;
        app.persist(|_| persisted = true);
        assert!(persisted, "a normal run still persists");
    }

    #[test]
    fn review_mode_changes_settings_in_memory_without_arming_the_watcher() {
        let _settings_guard = settings::SETTINGS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (mut app, _rx) = online_app();
        app.review_mode = true;
        let palette = app.palette;
        let fx = app.fx_on;
        let next = *crate::style::PaletteId::ALL.iter().find(|p| **p != palette).unwrap();
        app.set_palette(next);
        app.set_effects(!fx);
        app.set_auto_print(true);

        assert_ne!(app.palette, palette, "the palette still changes on screen");
        assert_ne!(app.fx_on, fx, "effects still change on screen");
        assert!(app.dirty, "the window is still repainted");
        assert!(!app.gallery.auto, "clicking auto-print never arms the watched folder in review mode");
    }

    #[test]
    fn review_banner_is_reaffirmed_but_keeps_a_later_real_error() {
        let (mut app, _rx) = online_app();
        app.review_mode = true;
        app.error = None;
        reaffirm_and_check(&mut app, Some(REVIEW_STATUS), "the banner is named at startup");

        // A bubble press clears `error` and can scramble `status`; poll reaffirms both.
        app.error = None;
        app.status = "something else".into();
        reaffirm_and_check(&mut app, Some(REVIEW_STATUS), "a cleared banner comes back");

        // A genuine error written afterwards must not be replaced by the mode line.
        app.error = Some("a real problem".into());
        reaffirm_and_check(&mut app, Some("a real problem"), "a later genuine error survives");

        app.review_mode = false;
        app.error = None;
        app.reaffirm_review_banner();
        assert!(app.error.is_none(), "a normal run leaves errors alone");
    }

    fn reaffirm_and_check(app: &mut App, expected: Option<&str>, why: &str) {
        app.reaffirm_review_banner();
        assert_eq!(app.error.as_deref(), expected, "{why}");
        assert_eq!(app.status, REVIEW_STATUS, "the footer still names the mode");
    }

    #[test]
    fn the_first_scan_tries_one_printer_even_with_none_remembered() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App { cmd: Some(tx), ..App::default() };
        let t0 = Instant::now();
        // Nothing remembered: the first scan still goes and asks the worker to pick.
        assert!(app.tick_connection(t0).is_some(), "a fresh install with nothing remembered goes looking");
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(None))), "the worker is sent to choose the first printer it finds");
        app.connect();
        assert_eq!(app.link, Link::Offline, "connect() without a pick sends nothing either");
        assert_eq!(app.status, "Choose a printer");
        assert!(rx.try_recv().is_err(), "connect() without a pick sends nothing either");
    }

    #[test]
    fn the_startup_chooser_opens_the_printer_space() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App { cmd: Some(tx), ..App::default() };
        app.startup_chooser();
        assert!(app.drawer_open, "the drawer opens by itself");
        assert_eq!(app.drawer_space, DrawerSpace::Printer, "on the printer list, not the themes");
        assert!(app.scanning, "and a scan is under way");
        assert!(matches!(rx.try_recv(), Ok(Cmd::Scan)), "the scan reaches the worker");
        assert!(app.preferred.is_none());
        assert_eq!(app.link, Link::Offline, "opening the chooser connects nothing");
    }

    #[test]
    fn the_app_connects_to_the_chosen_printer_and_retries_after_a_miss() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App { cmd: Some(tx), preferred: Some("Mini Pocket Printer_BLE".into()), preferred_kind: Some(protocol::Kind::Pocket), ..App::default() };
        let t0 = Instant::now();
        assert!(app.tick_connection(t0).is_some());
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(Some(id))) if id == "Mini Pocket Printer_BLE"),
            "the chosen printer, never another");
        assert_eq!(app.link, Link::Connecting);
        assert!(app.tick_connection(t0).is_none(), "no second scan while one runs");

        app.apply(Event::Error("Printer not found".into()));
        assert_eq!(app.link, Link::Offline);
        assert!(app.tick_connection(Instant::now()).is_some());
        assert!(rx.try_recv().is_err(), "too soon to retry");
        let later = Instant::now() + std::time::Duration::from_secs(13);
        app.tick_connection(later);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(Some(id))) if id == "Mini Pocket Printer_BLE"),
            "retries after a pause, on the same device");
    }

    #[test]
    fn pressing_disconnect_stops_the_automatic_connection_until_connect_is_pressed() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App {
            cmd: Some(tx),
            preferred: Some("Mini Pocket Printer_BLE".into()),
            preferred_kind: Some(protocol::Kind::Pocket),
            link: Link::Online("Mini Pocket Printer_BLE".into()),
            ..App::default()
        };
        app.disconnect();
        assert!(matches!(rx.try_recv(), Ok(Cmd::Disconnect)));
        app.apply(Event::Disconnected);
        let later = Instant::now() + std::time::Duration::from_secs(60);
        assert!(app.tick_connection(later).is_none());
        assert!(rx.try_recv().is_err(), "the user wanted it off");
        app.connect();
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(Some(id))) if id == "Mini Pocket Printer_BLE"));
    }

    #[test]
    fn preferring_a_label_printer_remembers_it_and_refuses_a_pocket_theme() {
        let (mut app, mut rx) = online_app();
        app.text = TextEdit::new("hello");
        app.refresh();
        app.prefer("ML Printer_BLE", protocol::Kind::Label);
        assert_eq!(app.preferred.as_deref(), Some("ML Printer_BLE"));
        assert_eq!(app.preferred_kind, Some(protocol::Kind::Label));
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(Some(id))) if id == "ML Printer_BLE"),
            "the pick is what the worker connects to");
        // A pocket theme put back on a label head is refused: that head prints pictures, or its
        // own label themes. (The pick itself brings a label theme; see the connect test below.)
        app.set_theme(Theme::Receipt);
        app.link = Link::Online("ML Printer_BLE".into());
        app.print();
        assert_eq!(app.error.as_deref(), Some(voice::label_pictures_only()));
        assert_eq!(app.printing, Printing::Idle, "a refused print leaves the lifecycle alone");
        assert!(rx.try_recv().is_err(), "a label printer gets no job");
    }

    #[test]
    fn connecting_to_a_label_printer_picks_a_label_theme() {
        // A plain app starts on a pocket theme, which that head can only draw as a blank tag.
        let mut app = App::default();
        assert_eq!((app.theme, app.theme.target()), (Theme::Plain, render::Target::Pocket));
        app.apply(Event::Connected("ML Printer_BLE".into(), None));
        assert_eq!(app.theme, Theme::LabelAddress, "the label printer gets a theme its tag can hold");
        app.refresh();
        assert!(app.composed.is_ok(), "{:?}", app.composed.as_ref().err());
        assert!(app.can_print(), "a label theme is a job that head can print");
        assert!(!app.shows_blank_sheet(), "the stage shows the ticket, not an empty tag");

        // An explicit pick does the same, before the link is even up; a pocket pick changes nothing.
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut picked = App { cmd: Some(tx), ..App::default() };
        picked.prefer("ML Printer_BLE", protocol::Kind::Label);
        assert_eq!(picked.theme, Theme::LabelAddress);
        picked.prefer("Mini Pocket Printer_BLE", protocol::Kind::Pocket);
        assert_eq!(picked.theme, Theme::Plain, "a pocket pick drops the label theme: see the going-back test");
    }

    #[test]
    fn a_chosen_label_theme_is_kept_on_connect() {
        let mut app = App::default();
        app.set_theme(Theme::LabelGift);
        app.apply(Event::Connected("ML Printer_BLE".into(), None));
        assert_eq!(app.theme, Theme::LabelGift, "a label theme the user chose is never swapped");

        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut picked = App { cmd: Some(tx), ..App::default() };
        picked.set_theme(Theme::LabelName);
        picked.prefer("ML Printer_BLE", protocol::Kind::Label);
        assert_eq!(picked.theme, Theme::LabelName, "the explicit pick keeps it too");
    }

    #[test]
    fn going_back_to_a_pocket_printer_leaves_the_label_theme() {
        // A label theme on a 384-dot head: `compose` would draw the 112-dot tag in a corner and
        // the rest of the ticket would be white. The link is what tells the app the head changed.
        let mut app = App::default();
        app.set_theme(Theme::LabelGift);
        app.apply(Event::Connected("ML Printer_BLE".into(), None));
        assert_eq!(app.theme, Theme::LabelGift, "still the label theme on its own printer");

        app.apply(Event::Connected("Mini Pocket Printer_BLE".into(), Some(-50)));
        assert_eq!(app.theme.target(), render::Target::Pocket, "the label theme gives way");
        assert_eq!(app.theme, Theme::Plain, "a plain pocket ticket, keeping what was typed");
        app.text = TextEdit::new("hello");
        app.refresh();
        assert_eq!(app.composed.as_ref().map(|b| b.width), Ok(protocol::WIDTH_DOTS), "a 384-dot ticket again");
        assert!(app.can_print(), "and a pocket head can print it");

        // The explicit pick does the same, before the link is even up.
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut picked = App { cmd: Some(tx), ..App::default() };
        picked.set_theme(Theme::LabelParcel);
        picked.prefer("ML Printer_BLE", protocol::Kind::Label);
        assert_eq!(picked.theme, Theme::LabelParcel, "a label pick keeps the label theme");
        picked.prefer("Mini Pocket Printer_BLE", protocol::Kind::Pocket);
        assert_eq!(picked.theme, Theme::Plain, "a pocket pick brings a pocket theme back");
    }

    #[test]
    fn a_label_theme_is_kept_within_the_label_printer() {
        // Reconnecting, a lost link, a repeat pick: as long as the head is the label printer, the
        // label theme stays. Only the kind of the device decides, never the number of connects.
        let mut app = App::default();
        app.set_theme(Theme::LabelPlant);
        app.apply(Event::Connected("ML Printer_BLE".into(), Some(-60)));
        app.apply(Event::Disconnected);
        app.apply(Event::Connected("ML Printer_BLE".into(), None));
        assert_eq!(app.theme, Theme::LabelPlant, "the tag survives a reconnect");

        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut picked = App { cmd: Some(tx), ..App::default() };
        picked.set_theme(Theme::LabelParcel);
        picked.prefer("ML Printer_BLE", protocol::Kind::Label);
        picked.prefer("ML Printer_BLE", protocol::Kind::Label);
        assert_eq!(picked.theme, Theme::LabelParcel, "a repeat pick of the same head changes nothing");
        picked.apply(Event::Connected("ML Printer_BLE".into(), None));
        assert_eq!(picked.theme, Theme::LabelParcel, "and the connect after it keeps it too");
        assert_eq!(picked.theme.target(), render::Target::Label);
    }

    #[test]
    fn a_picked_label_printer_cannot_print_a_text_ticket() {
        let (mut app, _rx) = online_app();
        app.text = TextEdit::new("hello");
        app.refresh();
        app.preferred_kind = Some(protocol::Kind::Label);
        assert!(!app.can_print(), "a text ticket cannot print on a label printer");
        app.mode = Mode::Image;
        app.source = Some(render::Source::from_image(
            "t",
            image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(64, 48, image::Rgba([90, 90, 90, 255]))),
        ));
        app.refresh();
        assert!(app.can_print(), "a picture can print on a label printer");
        app.preferred_kind = None;
        assert!(app.can_print(), "a pocket printer can print it too");
    }

    #[test]
    fn an_explicit_label_pick_picks_a_label_theme_and_refuses_a_pocket_job() {
        let (mut app, mut rx) = online_app();
        app.text = TextEdit::new("hello");
        app.set_theme(Theme::Receipt);
        app.refresh();
        assert_eq!(app.theme.target(), render::Target::Pocket, "start on a pocket theme");

        app.prefer("ML Printer_BLE", protocol::Kind::Label);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(Some(id))) if id == "ML Printer_BLE"));
        assert_eq!(app.theme.target(), render::Target::Label, "a label pick swaps in a label theme");
        assert!(app.on_a_label_printer(), "the pick is authoritative before the link comes up");

        // A pocket theme forced back on that head must not produce a pocket job.
        app.set_theme(Theme::Receipt);
        app.link = Link::Online("ML Printer_BLE".into());
        app.print();
        assert_eq!(app.error.as_deref(), Some(voice::label_pictures_only()));
        assert_eq!(app.printing, Printing::Idle);
        assert!(rx.try_recv().is_err(), "no pocket job reached the label head");
    }

    #[test]
    fn a_link_change_to_a_pocket_printer_drops_the_label_theme() {
        let (mut app, _rx) = online_app();
        app.set_theme(Theme::LabelGift);
        app.link = Link::Online("ML Printer_BLE".into());
        // Remembered pick AND live link say Label: only the connected head can change that.
        app.preferred_kind = Some(protocol::Kind::Label);
        assert!(app.on_a_label_printer(), "on the label head the label theme stays");

        app.apply(Event::Connected("Mini Pocket Printer_BLE".into(), Some(-50)));
        assert_eq!(app.preferred_kind, Some(protocol::Kind::Pocket), "the live Pocket realigns the pick");
        assert_eq!(app.theme.target(), render::Target::Pocket, "the label theme gives way");
        assert_eq!(app.theme, Theme::Plain);
        assert!(!app.on_a_label_printer(), "the live Pocket head is the answer now");
        app.text = TextEdit::new("hello");
        app.refresh();
        assert!(app.can_print(), "and its ticket is printable again");
    }

    #[test]
    fn a_stale_preferred_kind_cannot_flip_the_kind_of_the_live_link() {
        let (mut app, _rx) = online_app();
        app.text = TextEdit::new("hello");
        app.refresh();

        // The remembered pick says Label, but the head that came up is a Pocket (auto-connect).
        app.preferred_kind = Some(protocol::Kind::Label);
        app.apply(Event::Connected("Mini Pocket Printer_BLE".into(), None));
        assert_eq!(app.preferred_kind, Some(protocol::Kind::Pocket), "the live head reconciles the pick");
        assert_eq!(app.active_kind(), Some(protocol::Kind::Pocket));
        assert!(!app.on_a_label_printer(), "a connected Pocket is never answered as a Label");
        assert!(app.can_print(), "so its pocket job is not refused");

        // The other way: a stale Pocket pick must not excuse a pocket raster on a Label head.
        app.preferred_kind = Some(protocol::Kind::Pocket);
        app.apply(Event::Connected("ML Printer_BLE".into(), None));
        assert_eq!(app.preferred_kind, Some(protocol::Kind::Label), "the live head reconciles it back");
        assert_eq!(app.active_kind(), Some(protocol::Kind::Label));
        assert!(app.on_a_label_printer());
        app.set_theme(Theme::Receipt);
        app.refresh();
        assert!(!app.can_print(), "a pocket ticket is refused on that head");

        // No usable link: the pick is the only answer, including for a name we cannot classify.
        app.preferred_kind = Some(protocol::Kind::Label);
        app.link = Link::Offline;
        assert!(app.on_a_label_printer());
        app.link = Link::Online("p".into());
        assert!(app.on_a_label_printer(), "an unclassifiable name falls back to the pick");
    }

    #[test]
    fn preferring_a_pocket_printer_does_not_block_a_print() {
        let (mut app, mut rx) = online_app();
        app.text = TextEdit::new("hello");
        app.refresh();
        app.prefer("Mini Pocket Printer_BLE", protocol::Kind::Pocket);
        assert_eq!(app.preferred.as_deref(), Some("Mini Pocket Printer_BLE"));
        assert_eq!(app.preferred_kind, Some(protocol::Kind::Pocket));
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(Some(id))) if id == "Mini Pocket Printer_BLE"));
        app.link = Link::Online("Mini Pocket Printer_BLE".into());
        app.print();
        assert!(app.error.is_none(), "{:?}", app.error);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))), "a pocket printer gets the job");
    }

    #[test]
    fn a_printer_that_disappears_leaves_the_link_off() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App {
            cmd: Some(tx),
            preferred: Some("ML Printer_BLE".into()),
            preferred_kind: Some(protocol::Kind::Label),
            link: Link::Online("ML Printer_BLE".into()),
            ..App::default()
        };
        app.apply(Event::Disconnected);
        assert_eq!(app.link, Link::Offline);
        assert_eq!(app.preferred.as_deref(), Some("ML Printer_BLE"), "the pick is kept, never swapped for another printer");
        // It tries that device again, never the strongest Pocket of a scan.
        let later = Instant::now() + std::time::Duration::from_secs(13);
        app.tick_connection(later);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(Some(id))) if id == "ML Printer_BLE"));
    }

    #[test]
    fn an_auto_connect_with_only_a_label_present_connects_that_label() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App { cmd: Some(tx), ..App::default() };
        app.tick_connection(Instant::now());
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(None))),
            "with no remembered target the worker takes the first printer, Label included");
        app.apply(Event::Connected("ML Printer_BLE".into(), Some(-40)));
        assert_eq!(app.link, Link::Online("ML Printer_BLE".into()));
        assert_eq!(app.preferred.as_deref(), Some("ML Printer_BLE"), "it becomes the retry target");
        assert!(app.on_a_label_printer());
        // A connection is not a printing permission: a pocket theme stays refused on that head.
        app.text = TextEdit::new("hello");
        app.set_theme(Theme::Receipt);
        app.refresh();
        assert!(!app.can_print(), "connecting a Label never unlocks a pocket job");
    }

    #[test]
    fn a_sudden_disconnect_reconnects_to_the_same_printer() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App { cmd: Some(tx), ..App::default() };
        app.tick_connection(Instant::now());
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(None))));
        app.apply(Event::Connected("ML Printer_BLE".into(), None));
        app.apply(Event::Disconnected);
        assert_eq!(app.link, Link::Offline);
        assert!(rx.try_recv().is_err(), "no instant retry: the pause starts at the drop");
        let later = Instant::now() + std::time::Duration::from_secs(13);
        assert!(app.tick_connection(later).is_some());
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(Some(id))) if id == "ML Printer_BLE"),
            "the same head, never a fresh scan that might pick another one");
    }

    #[test]
    fn an_auto_miss_stays_offline_without_an_error_bubble() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App { cmd: Some(tx), ..App::default() };
        app.tick_connection(Instant::now());
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(None))));
        app.apply(Event::Error("Printer not found. Switch it on, close the phone app".into()));
        assert_eq!(app.link, Link::Offline);
        assert!(app.error.is_none(), "no ghost bubble when nobody answered an automatic scan");
        assert!(app.error_at.is_none(), "and no bubble timestamp");
        assert!(app.tick_connection(Instant::now()).is_some());
        assert!(rx.try_recv().is_err(), "even quiet misses wait for the retry pause");
        let later = Instant::now() + std::time::Duration::from_secs(13);
        app.tick_connection(later);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(None))), "still looking, quietly");
        app.apply(Event::Error("Printer not found".into()));
        assert!(app.error.is_none(), "a second miss is just as quiet");
    }

    #[test]
    fn a_remembered_printer_that_is_off_fails_quietly_too() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App { cmd: Some(tx), ..App::default() };
        app.tick_connection(Instant::now());
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(None))));
        app.apply(Event::Connected("ML Printer_BLE".into(), None));
        app.apply(Event::Disconnected);
        let later = Instant::now() + std::time::Duration::from_secs(13);
        app.tick_connection(later);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(Some(id))) if id == "ML Printer_BLE"));

        // The device was turned off: same "not found", same quiet Offline, target kept for later.
        app.apply(Event::Error("Printer not found. Switch it on".into()));
        assert_eq!(app.link, Link::Offline);
        assert!(app.error.is_none(), "an automatic retry of a remembered head is still quiet");
        assert_eq!(app.preferred.as_deref(), Some("ML Printer_BLE"));
    }

    #[test]
    fn preferring_another_printer_changes_the_reconnect_target() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App { cmd: Some(tx), ..App::default() };
        app.tick_connection(Instant::now());
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(None))));
        app.apply(Event::Connected("ML Printer_BLE".into(), None));
        assert_eq!(app.preferred.as_deref(), Some("ML Printer_BLE"), "auto-connect records the head it got");
        app.apply(Event::Disconnected);

        app.prefer("Mini Pocket Printer_BLE", protocol::Kind::Pocket);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(Some(id))) if id == "Mini Pocket Printer_BLE"),
            "the explicit pick is what Connect sends now");
        app.apply(Event::Disconnected);
        let later = Instant::now() + std::time::Duration::from_secs(13);
        app.tick_connection(later);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(Some(id))) if id == "Mini Pocket Printer_BLE"),
            "and it is the pick, not the old Label, that the ticker retries");
    }

    #[test]
    fn disconnect_stops_reconnecting_an_auto_connected_printer() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App { cmd: Some(tx), ..App::default() };
        app.tick_connection(Instant::now());
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(None))));
        app.apply(Event::Connected("ML Printer_BLE".into(), None));

        app.disconnect();
        assert!(matches!(rx.try_recv(), Ok(Cmd::Disconnect)));
        app.apply(Event::Disconnected);
        let later = Instant::now() + std::time::Duration::from_secs(60);
        assert!(app.tick_connection(later).is_none(), "Disconnect wins until a new Connect");
        assert!(rx.try_recv().is_err(), "nothing reaches the worker");

        app.connect();
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(Some(id))) if id == "ML Printer_BLE"),
            "Connect starts again, on the same head");
    }

    #[test]
    fn real_errors_keep_their_bubble_even_during_auto_connect() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App { cmd: Some(tx), ..App::default() };
        app.tick_connection(Instant::now());
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(None))));
        // The auto scan missed: that "not found" is normal, not a bubble. On the old code the
        // handler always set `error`, so this assertion fails there and proves the filter.
        app.apply(Event::Error("Printer not found. Switch it on and close the phone app".into()));
        assert!(app.error.is_none(), "an auto miss is quiet");
        app.apply(Event::Error("Bluetooth is not available: no adapter".into()));
        assert_eq!(app.link, Link::Offline);
        assert!(app.error.as_deref().is_some_and(|e| e.contains("Bluetooth is not available")));
        assert!(app.error_at.is_some(), "a dead radio is a real failure");

        // An explicit pick that misses is a real error too, not an automatic quiet miss.
        let (tx2, _rx2) = tokio::sync::mpsc::unbounded_channel();
        let mut picked = App { cmd: Some(tx2), preferred: Some("Missing Printer".into()), ..App::default() };
        picked.connect();
        picked.apply(Event::Error("Printer not found. Switch it on".into()));
        assert!(picked.error.is_some(), "the user asked for that printer: say it was not found");
    }

    #[test]
    fn device_info_and_signal_are_kept_and_cleared_with_the_link() {
        let mut app = App::default();
        app.apply(Event::Connected("Mini Pocket Printer_BLE".into(), Some(-51)));
        assert_eq!(app.status, "Connected to Mini Pocket Printer_BLE (-51 dBm)");
        app.apply(Event::Info(DeviceInfo { model: Some("A2Y".into()), battery: Some(98), ..DeviceInfo::default() }));
        assert_eq!((app.battery, app.info.model.as_deref()), (Some(98), Some("A2Y")));
        app.apply(Event::Disconnected);
        assert_eq!((app.battery, app.info.model.as_deref(), app.rssi), (None, None, None));
    }

    #[test]
    fn a_one_shot_print_from_the_command_line_is_sent_and_answered() {
        let (mut app, mut rx) = online_app();
        let (reply, mut answer) = tokio::sync::oneshot::channel();
        app.handle_ipc(IpcMsg::Once { text: "\x1b[32mhello\x1b[0m\n".into(), force: false, reply }, Instant::now());
        assert!(answer.try_recv().unwrap().starts_with("OK"));
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))));
    }

    #[test]
    fn a_one_shot_print_is_refused_when_offline_busy_or_huge() {
        let ask = |app: &mut App, text: &str, force: bool| {
            let (reply, mut answer) = tokio::sync::oneshot::channel();
            app.handle_ipc(IpcMsg::Once { text: text.into(), force, reply }, Instant::now());
            answer.try_recv().unwrap()
        };
        let mut offline = App::default();
        assert!(ask(&mut offline, "x", false).contains("not connected"));
        let (mut busy, _rx) = online_app();
        busy.printing = Printing::Sending;
        assert!(ask(&mut busy, "x", false).contains("busy"));
        let (mut app, _rx) = online_app();
        let long = "line\n".repeat(400);
        assert!(ask(&mut app, &long, false).contains("--force"));
        assert!(ask(&mut app, &long, true).starts_with("OK"));
    }

    #[test]
    fn the_oneshot_refuses_a_label_printer() {
        let (mut app, mut rx) = online_app();
        app.preferred_kind = Some(protocol::Kind::Label);
        let reply = app.print_once("hi", false);
        assert!(reply.starts_with("ERR"), "{reply}");
        assert!(reply.contains(voice::label_unprintable()), "{reply}");
        assert!(rx.try_recv().is_err(), "nothing was sent to the printer");
    }

    #[test]
    fn a_print_is_refused_while_offline_and_nothing_is_queued() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App { cmd: Some(tx), ..App::default() };
        app.text = TextEdit::new("hello");
        app.refresh();
        app.print();
        assert_eq!(app.printing, Printing::Idle, "a refused print leaves the lifecycle alone");
        assert!(rx.try_recv().is_err(), "offline: no job reaches the worker");
        assert!(app.error.as_deref().is_some_and(|e| e.contains("not connected")), "{:?}", app.error);
    }

    #[test]
    fn an_empty_ticket_is_refused_at_print_time_but_a_blank_form_still_prints() {
        let (mut app, mut rx) = online_app();
        app.set_theme(Theme::Receipt);
        app.text = TextEdit::new("");
        app.refresh();
        assert!(app.composed.is_ok(), "an emptied text box keeps the ticket on screen");
        app.print();
        assert_eq!(app.error.as_deref(), Some("nothing to print"));
        assert_eq!(app.printing, Printing::Idle, "a refused print leaves the lifecycle alone");
        assert!(rx.try_recv().is_err(), "an empty ticket sends no job");

        // A silly form prints blank: it is meant to be filled in by hand.
        let (mut form, mut rx) = online_app();
        form.set_theme(Theme::Complaint);
        form.text = TextEdit::new("");
        form.refresh();
        assert!(form.composed.is_ok());
        form.print();
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))), "a blank form prints");
        assert!(form.error.is_none(), "{:?}", form.error);
    }

    #[test]
    fn a_second_print_is_refused_while_one_is_sending_or_running() {
        let (mut app, mut rx) = online_app();
        app.text = TextEdit::new("hello");
        app.refresh();
        app.print();
        assert_eq!(app.printing, Printing::Sending);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))), "the first job went out");
        app.print();
        assert_eq!(app.printing, Printing::Sending, "the refused press changed nothing");
        assert!(rx.try_recv().is_err(), "no second job queued");
        assert!(app.error.as_deref().is_some_and(|e| e.contains("busy")), "{:?}", app.error);

        app.apply(Event::Progress(0.4));
        assert_eq!(app.printing, Printing::Running { progress: 0.4 });
        app.error = None;
        app.print();
        assert!(rx.try_recv().is_err(), "still running: nothing queued either");
        assert!(app.error.as_deref().is_some_and(|e| e.contains("busy")));

        // The Terminal tab's Print goes through the same guard.
        app.mode = Mode::Terminal;
        app.term.push("line", Instant::now());
        app.error = None;
        app.print();
        assert!(rx.try_recv().is_err(), "a terminal print waits for the running job");
        assert!(app.error.as_deref().is_some_and(|e| e.contains("busy")));
    }

    #[test]
    fn a_print_walks_from_sending_to_running_to_done_with_the_clock_stamp() {
        let (mut app, mut rx) = online_app();
        app.text = TextEdit::new("hello");
        app.refresh();
        app.print();
        assert_eq!(app.printing, Printing::Sending);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))));
        assert!(app.printing.is_busy());
        app.apply(Event::Progress(0.25));
        assert_eq!(app.printing, Printing::Running { progress: 0.25 });
        assert_eq!(app.printing.progress(), 0.25);
        app.clock = 9.5;
        app.apply(Event::PrintDone);
        assert_eq!(app.printing, Printing::Done { at: 9.5 });
        assert_eq!(app.printing.done_at(), Some(9.5));
        assert!(!app.printing.is_busy(), "the printer is free again");
    }

    #[test]
    fn a_print_that_fails_ends_in_failed() {
        let (mut app, _rx) = online_app();
        app.text = TextEdit::new("hello");
        app.refresh();
        app.print();
        app.clock = 4.0;
        app.apply(Event::Error("paper jam".into()));
        assert_eq!(app.printing, Printing::Failed { at: 4.0 });
        assert!(!app.printing.is_busy() && app.printing.done_at().is_none());
        // An error with no job running (a scan that found nothing) belongs to the link.
        app.printing = Printing::Idle;
        app.apply(Event::Error("Printer not found".into()));
        assert_eq!(app.printing, Printing::Idle, "and leaves the Print button available");
    }

    #[test]
    fn a_failed_print_does_not_block_the_next_one_once_online() {
        let (mut app, mut rx) = online_app();
        app.text = TextEdit::new("hello");
        app.refresh();
        app.print();
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))));
        app.apply(Event::Error("paper jam".into()));
        assert!(matches!(app.printing, Printing::Failed { .. }));
        assert!(app.can_print(), "a failure does not disable the button");
        app.print();
        assert_eq!(app.printing, Printing::Sending, "the next job goes out");
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))));
    }

    #[test]
    fn a_link_that_drops_mid_print_starts_idle_again_when_it_comes_back() {
        let (mut app, _rx) = online_app();
        app.text = TextEdit::new("hello");
        app.refresh();
        app.print();
        app.apply(Event::Disconnected);
        assert!(matches!(app.printing, Printing::Failed { .. }), "the job died with the link");
        app.apply(Event::Connected("p".into(), None));
        assert_eq!(app.printing, Printing::Idle, "a fresh link is a fresh start");
        assert!(app.can_print());
        // A finished job keeps its stamp: the effects still die down after it.
        app.printing = Printing::Done { at: 3.0 };
        app.apply(Event::Connected("p".into(), None));
        assert_eq!(app.printing, Printing::Done { at: 3.0 });
    }

    #[test]
    fn a_print_cannot_start_while_one_is_sending_or_running() {
        let (mut app, mut rx) = online_app();
        app.text = TextEdit::new("hello");
        app.refresh();
        app.print();
        assert_eq!(app.printing, Printing::Sending);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))));
        assert!(!app.can_print(), "sending: the button is off");
        app.apply(Event::Progress(0.3));
        assert!(!app.can_print(), "running: still off");
        app.print();
        assert!(rx.try_recv().is_err(), "and nothing is queued behind the running job");
    }

    #[test]
    fn the_live_terminal_refuses_a_label_printer() {
        let (mut app, mut rx) = online_app();
        app.link = Link::Online("ML Printer_BLE".into());
        app.term.push("x", Instant::now());
        app.flush_terminal(protocol::TEAR_OFF_DOTS);
        assert_eq!(app.error.as_deref(), Some(voice::label_unprintable()));
        assert!(rx.try_recv().is_err(), "nothing was sent to the printer");
    }

    #[test]
    fn a_link_on_a_label_printer_refuses_a_text_ticket_at_print_time() {
        let (mut app, mut rx) = online_app();
        app.link = Link::Online("ML Printer_BLE".into());
        app.text = TextEdit::new("hello");
        app.refresh();
        assert!(!app.can_print(), "a text ticket cannot print on a label printer");
        app.print();
        assert_eq!(app.error.as_deref(), Some(voice::label_pictures_only()));
        assert_eq!(app.printing, Printing::Idle, "a refused print leaves the lifecycle alone");
        assert!(rx.try_recv().is_err(), "a label printer gets no job");
    }

    #[test]
    fn a_text_tab_on_a_label_printer_shows_a_blank_label() {
        let (mut app, _rx) = online_app();
        app.link = Link::Online("ML Printer_BLE".into());
        // A theme with text in its box: had `refresh` gone through the pocket render, the stage
        // would hold a 384-dot ticket instead of the label.
        app.set_theme(Theme::Receipt);
        app.mode = Mode::Text;
        app.refresh();
        let sheet = app.composed.as_ref().expect("the label sits on the stage");
        assert_eq!((sheet.width, sheet.height), (render::LABEL_WIDTH, render::LABEL_HEIGHT), "the pocket theme must not reach a label printer");
        assert!(app.shows_blank_sheet(), "the blank label is no job: it leaves no paper after it");
        assert!(app.regions.is_empty(), "a label has nothing to write on: {:#?}", app.regions);
    }

    #[test]
    fn a_blank_label_gets_no_full_width_write_box() {
        let (mut app, _rx) = online_app();
        app.link = Link::Online("ML Printer_BLE".into());
        // Plain with an empty box is the case that used to push a 384-dot `body` region onto the
        // stage: on a label printer the sheet is 112 dots wide, and `compose` ignores that text.
        app.theme = Theme::Plain;
        app.text = TextEdit::new("");
        app.mode = Mode::Text;
        app.refresh();
        assert_eq!(app.composed.as_ref().map(|b| (b.width, b.height)), Ok((render::LABEL_WIDTH, render::LABEL_HEIGHT)), "still the blank label");
        assert!(!app.regions.iter().any(|r| r.x1 == protocol::WIDTH_DOTS), "no 384-dot write box on a 112-dot label: {:#?}", app.regions);
        assert!(app.regions.is_empty(), "and nothing else is writable there: {:#?}", app.regions);
    }

    #[test]
    fn a_label_theme_prints_from_the_text_tab() {
        let (mut app, mut rx) = online_app();
        app.link = Link::Online("ML Printer_BLE".into());
        app.set_theme(Theme::LabelAddress);
        // A tag is drawn from its fields; the text box is not on it, so an emptied box is no
        // reason to refuse the job.
        app.text = TextEdit::new("");
        app.edit_for("to").replace_text("Alex Dupont");
        app.refresh();
        {
            let label = app.composed.as_ref().expect("the tag sits on the stage");
            assert_eq!((label.width, label.height), (render::LABEL_WIDTH, render::LABEL_HEIGHT), "the label theme draws the 112-dot tag");
            assert!(label.data.iter().any(|b| *b != 0), "the tag carries its fields");
            assert!(!app.shows_blank_sheet(), "a label theme is a job, not the blank label");
            assert!(app.can_print(), "a label theme can print on the label printer");
        }
        app.print();
        assert!(app.error.is_none(), "{:?}", app.error);
        let Ok(Cmd::Print(job)) = rx.try_recv() else { panic!("a label print") };
        assert_eq!(job, protocol::label_job(app.composed.as_ref().unwrap(), app.density_level()));
        assert!(rx.try_recv().is_err(), "one label only");
    }

    #[test]
    fn a_pocket_theme_still_refused_on_a_label_printer() {
        let (mut app, mut rx) = online_app();
        app.link = Link::Online("ML Printer_BLE".into());
        app.set_theme(Theme::Receipt);
        app.refresh();
        assert_eq!(app.composed.as_ref().map(|b| (b.width, b.height)), Ok((render::LABEL_WIDTH, render::LABEL_HEIGHT)), "a pocket theme is no label");
        assert!(!app.can_print(), "a pocket theme cannot print on a label printer");
        app.print();
        assert_eq!(app.error.as_deref(), Some(voice::label_pictures_only()));
        assert_eq!(app.printing, Printing::Idle, "a refused print leaves the lifecycle alone");
        assert!(rx.try_recv().is_err(), "a label printer gets no job");
    }

    #[test]
    fn the_label_printer_refusal_cuts_the_terminal_debt() {
        let (mut app, mut rx) = online_app();
        app.link = Link::Online("ML Printer_BLE".into());
        let t0 = Instant::now();
        app.term.push("building the thing…", t0);
        assert!(app.term.due(t0 + term::IDLE), "the buffer owes a batch before the refusal");
        app.flush_terminal(protocol::TEAR_OFF_DOTS);
        assert_eq!(app.error.as_deref(), Some(voice::label_unprintable()));
        assert_eq!(app.term.unprinted(), 0, "the refused buffer no longer owes");
        assert!(!app.term.due(t0 + term::IDLE), "the tick must not ask for the same batch again");
        assert!(app.tick_terminal(t0 + term::IDLE).is_none(), "no further flush is scheduled");
        assert!(rx.try_recv().is_err(), "nothing was sent to the printer");
    }

    #[test]
    fn the_feed_only_tick_on_a_label_printer_sends_nothing_and_cuts_the_debt() {
        let (mut app, mut rx) = online_app();
        app.link = Link::Online("ML Printer_BLE".into());
        app.term.owes_feed = true;
        assert!(app.tick_terminal(Instant::now()).is_none(), "the feed-only tick asks for nothing on a label printer");
        assert!(!app.term.owes_feed, "the feed debt is cut on a label printer");
        assert!(rx.try_recv().is_err(), "no feed job was sent to the label printer");
    }

    #[test]
    fn a_gallery_picture_is_not_printed_on_a_label_printer() {
        let (mut app, mut rx, dir) = gallery_app("label", true, true);
        app.link = Link::Online("ML Printer_BLE".into());
        let t0 = Instant::now();
        app.tick_gallery(t0);
        write_png(&dir.join("new.png"));
        app.tick_gallery(t0 + gallery::SCAN_EVERY);
        app.tick_gallery(t0 + gallery::SCAN_EVERY * 2);
        assert!(rx.try_recv().is_err(), "a label printer gets no gallery job");
        assert_eq!(app.gallery.queue.len(), 1, "the queue is left alone on a label printer");
        assert_eq!(app.gallery.auto_printed, 0, "a label printer is never auto-printed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_label_printer_prints_a_picture_as_one_label() {
        let (mut app, mut rx) = online_app();
        app.link = Link::Online("ML Printer_BLE".into());
        app.mode = Mode::Image;
        app.source = Some(render::Source::from_image(
            "t",
            image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(64, 48, image::Rgba([90, 90, 90, 255]))),
        ));
        app.refresh();
        app.print();
        assert!(app.error.is_none(), "{:?}", app.error);
        let Ok(Cmd::Print(job)) = rx.try_recv() else { panic!("a label print") };
        assert_eq!(job, protocol::label_job(app.composed.as_ref().unwrap(), app.density_level()));
        assert!(rx.try_recv().is_err(), "one label only");
    }

    #[test]
    fn a_label_printer_refuses_a_text_ticket() {
        let (mut app, mut rx) = online_app();
        app.link = Link::Online("ML Printer_BLE".into());
        app.text = TextEdit::new("hello");
        app.refresh();
        app.print();
        assert_eq!(app.error.as_deref(), Some(voice::label_pictures_only()));
        assert_eq!(app.printing, Printing::Idle);
        assert!(rx.try_recv().is_err(), "nothing was sent");
    }

    #[test]
    fn a_label_print_ignores_the_copies_setting() {
        let (mut app, mut rx) = online_app();
        app.link = Link::Online("ML Printer_BLE".into());
        app.mode = Mode::Image;
        app.copies = 4;
        app.source = Some(render::Source::from_image(
            "t",
            image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(64, 48, image::Rgba([90, 90, 90, 255]))),
        ));
        app.refresh();
        app.print();
        let Ok(Cmd::Print(job)) = rx.try_recv() else { panic!("a label print") };
        assert_eq!(job, protocol::label_job(app.composed.as_ref().unwrap(), app.density_level()));
        assert!(rx.try_recv().is_err(), "copies ignored: one label");
    }

    #[test]
    fn a_pocket_printer_still_prints_with_the_pocket_job() {
        let (mut app, mut rx) = online_app();
        app.mode = Mode::Image;
        app.source = Some(render::Source::from_image(
            "t",
            image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(64, 48, image::Rgba([90, 90, 90, 255]))),
        ));
        app.refresh();
        app.print();
        let Ok(Cmd::Print(job)) = rx.try_recv() else { panic!("a pocket print") };
        let bitmap = app.composed.as_ref().unwrap();
        let spaced = with_space_after(bitmap.trimmed(protocol::EDGE_DOTS), app.space_after);
        assert_eq!(job, protocol::job_with_feed(&spaced, app.density_level(), protocol::TEAR_OFF_DOTS));
    }

    #[test]
    fn live_lines_print_after_a_pause_and_only_once() {
        let (mut app, mut rx) = online_app();
        let t0 = Instant::now();
        app.handle_ipc(IpcMsg::Live(true), t0);
        app.handle_ipc(IpcMsg::Line("building…".into()), t0);
        assert!(app.tick_terminal(t0).is_some(), "too early: asks to be called again");
        assert!(rx.try_recv().is_err());
        app.tick_terminal(t0 + term::IDLE);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))));
        app.printing = Printing::Idle;
        assert!(app.tick_terminal(t0 + term::IDLE * 2).is_none());
        assert!(rx.try_recv().is_err(), "nothing new, nothing printed");
    }

    fn feed_dots(job: &[Vec<u8>]) -> Option<u8> {
        job.iter().find(|c| c.len() == 3 && c[..2] == [0x1B, 0x4A]).map(|c| c[2])
    }

    #[test]
    fn live_batches_join_up_and_the_paper_advances_once_when_the_stream_ends() {
        let (mut app, mut rx) = online_app();
        let t0 = Instant::now();
        app.handle_ipc(IpcMsg::Live(true), t0);
        app.handle_ipc(IpcMsg::Line("one".into()), t0);
        app.tick_terminal(t0 + term::IDLE);
        let Ok(Cmd::Print(first)) = rx.try_recv() else { panic!("no batch") };
        assert_eq!(feed_dots(&first), None, "no white gap between batches");
        app.printing = Printing::Idle;

        app.handle_ipc(IpcMsg::Line("two".into()), t0 + term::IDLE);
        app.tick_terminal(t0 + term::IDLE * 3);
        let Ok(Cmd::Print(second)) = rx.try_recv() else { panic!("no second batch") };
        assert_eq!(feed_dots(&second), None);
        app.printing = Printing::Idle;

        app.handle_ipc(IpcMsg::Live(false), t0 + term::IDLE * 3);
        app.tick_terminal(t0 + term::IDLE * 4);
        let Ok(Cmd::Print(end)) = rx.try_recv() else { panic!("no closing feed") };
        assert_eq!(feed_dots(&end), Some(protocol::TEAR_OFF_DOTS), "one tear-off at the end");
        app.printing = Printing::Idle;
        app.tick_terminal(t0 + term::IDLE * 5);
        assert!(rx.try_recv().is_err(), "and only one");
    }

    #[test]
    fn live_terminal_opts_have_no_vertical_margin() {
        let app = App::default();
        assert_eq!(app.terminal_opts_tight().margin_y, 0.0, "a live batch must join the previous one");
        // Only the margin differs: the size and the monospace breaking stay put.
        assert_eq!(app.terminal_opts_tight(), TextOpts { margin_y: 0.0, ..app.terminal_opts() });
    }

    #[test]
    fn one_shot_terminal_opts_keep_their_margin() {
        let app = App::default();
        assert_eq!(app.terminal_opts().margin_y, 2.0, "a lone buffer gets its tear-off space");
    }

    #[test]
    fn a_tight_batch_stacks_its_lines_without_extra_blank_rows() {
        let app = App::default();
        let tall = render::text("WWWW\nWWWW\nWWWW", app.terminal_opts_tight()).unwrap();
        let one = render::text("WWWW", app.terminal_opts_tight()).unwrap();
        assert_eq!(tall.height, 3 * one.height, "no blank rows between lines or around the batch");
        // The regular opts of the same batch pay exactly the margin dots top and bottom.
        assert_eq!(
            render::text("WWWW\nWWWW\nWWWW", app.terminal_opts()).unwrap().height,
            tall.height + 4
        );
    }

    #[test]
    fn the_window_title_tells_what_the_printer_is_doing() {
        let mut app = App::default();
        assert_eq!(app.window_title(), "Tronic Printer");
        app.link = Link::Connecting;
        assert_eq!(app.window_title(), "Tronic Printer · Connecting…");
        app.link = Link::Online("p".into());
        app.battery = Some(87);
        assert_eq!(app.window_title(), "Tronic Printer · Connected · 87%");
        app.printing = Printing::Running { progress: 0.426 };
        assert_eq!(app.window_title(), "Tronic Printer · Printing 43%");
    }

    #[test]
    fn the_flames_rise_with_the_job_die_down_after_it_and_stay_out_when_effects_are_off() {
        let mut app = App { fx_on: true, printing: Printing::Running { progress: 0.5 }, ..App::default() };
        assert!((app.flame() - 0.65).abs() < 1e-6);
        app.printing = Printing::Done { at: 10.0 };
        app.clock = 10.0;
        assert!(app.flame() > 0.5, "just after the job the flames are still up");
        app.clock = 11.0;
        assert_eq!(app.flame(), 0.0, "and a second later they are out");
        app.fx_on = false;
        app.printing = Printing::Sending;
        assert_eq!(app.flame(), 0.0, "no effects, no flames");
    }

    #[test]
    fn the_konami_flames_burn_then_fade_and_keep_the_view_ticking() {
        let mut app = App { fx_on: true, clock: 5.0, ..App::default() };
        app.egg_fire();
        assert_eq!(app.flame(), 1.0);
        assert_eq!(app.tick_interval(), Some(FRAME_MOVE), "flames follow the clock");
        app.clock = 5.0 + 3.7;
        assert!(app.flame() > 0.0 && app.flame() < 1.0, "fading out");
        app.clock = 5.0 + 4.5;
        assert_eq!(app.flame(), 0.0);
        assert!(app.boo_until.is_some_and(|t| app.clock > t));
    }

    #[test]
    fn each_thing_that_moves_gets_its_own_frame_rate_and_a_still_window_gets_none() {
        assert_eq!(frame_step(false, false, false, true, false, false), Some(FRAME_DRAG), "a hand on something: 120 a second");
        assert_eq!(frame_step(false, false, false, true, true, false), Some(FRAME_DRAG), "a drag outranks the bob beside it");
        assert_eq!(frame_step(true, false, false, false, false, false), Some(FRAME_MOVE), "the tagline coming up: 60");
        assert_eq!(frame_step(false, true, false, false, false, false), Some(FRAME_MOVE), "flames, smoke, a shake: 60");
        assert_eq!(frame_step(false, false, true, false, false, false), Some(FRAME_MOVE), "a line typing itself out: 60");
        assert_eq!(frame_step(false, false, false, false, true, false), Some(FRAME_FLOAT), "Perf 317d: the ghost merely bobbing beside a ticket, and the aurora with no fast effect over it: the slow ambient rate, not 60");
        assert_eq!(frame_step(false, false, false, false, false, false), None, "nothing moving: the window rests");
        // Perf 317d, paused tier: at rest nothing ticks — not the bob, not a rise that happens
        // while nobody looks — but a hand coming back outranks the pause.
        assert_eq!(frame_step(false, false, false, false, true, true), None, "paused: no bob tick");
        assert_eq!(frame_step(true, true, true, false, true, true), None, "paused: nothing ticks at all");
        assert_eq!(frame_step(false, false, false, true, true, true), Some(FRAME_DRAG), "paused but dragged: the hand wakes it");
    }

    /// Perf 317d: the pause decision itself — focus loss pauses at once, foreground idleness
    /// after `FX_IDLE_PAUSE`, and neither a print in flight nor a drag ever pauses.
    #[test]
    fn the_ambient_pause_is_due_on_focus_loss_and_foreground_idleness_but_never_while_printing_or_dragging() {
        assert!(ambient_pause_due(false, 0.0, false, false), "focus lost: paused at once, however fresh the activity");
        assert!(!ambient_pause_due(true, 0.0, false, false), "focused and just active: awake");
        assert!(!ambient_pause_due(true, FX_IDLE_PAUSE - 1.0, false, false), "focused and still within the idle grace");
        assert!(ambient_pause_due(true, FX_IDLE_PAUSE, false, false), "focused but idle too long: paused");
        assert!(ambient_pause_due(true, FX_IDLE_PAUSE * 10.0, false, false));
        assert!(!ambient_pause_due(false, 0.0, true, false), "never pause during an active print, even unfocused");
        assert!(!ambient_pause_due(true, FX_IDLE_PAUSE * 10.0, true, false), "…and not for idleness either");
        assert!(!ambient_pause_due(false, 0.0, false, true), "never pause mid-drag, even unfocused");
        assert!(!ambient_pause_due(true, FX_IDLE_PAUSE * 10.0, false, true));
    }

    /// Perf 317d, through the app: focus loss pauses, focus return / interaction / a print /
    /// a drag wake at once, and the foreground idle timeout pauses after `FX_IDLE_PAUSE`
    /// seconds without input. `tick_interval` follows: paused asks for no frames, the bob
    /// alone ticks at the ambient rate, and a fast effect restores 60.
    #[test]
    fn focus_interaction_print_and_drag_wake_the_ambient_pause_and_idleness_brings_it() {
        // An image cache so `refresh` leaves a preview picture (see the cache test near the
        // end of this file): without one there is no ticket for the ghost to bob beside.
        let waker: rune::Waker = std::sync::Arc::new(|| {});
        let mut app = App { fx_on: true, images: Some(ImageCache::new(waker)), ..App::default() };
        app.clock = TAGLINE_RISE; // past the tagline's rise: only the bob could tick
        app.refresh();
        assert!(app.preview.is_some(), "a ticket on the stage for the ghost to bob beside");
        assert_eq!(app.tick_interval(), Some(FRAME_FLOAT), "bob and aurora only: the ambient rate");

        // A fast effect restores 60 even beside the bob.
        app.error_at = Some(app.clock);
        assert_eq!(app.tick_interval(), Some(FRAME_MOVE), "a shake over the bob: 60 again");
        app.error_at = None;

        // A fresh error is a quick effect, but a pause still silences every tick.
        app.fx_paused = true;
        assert_eq!(app.tick_interval(), None, "paused: the bob does not tick");

        // Interaction wakes at once.
        app.touch();
        assert!(!app.fx_paused, "touching anything lifts the pause");
        assert_eq!(app.last_activity_at, app.clock);

        // Losing focus pauses at once; regaining it is activity and wakes.
        app.set_window_focused(false);
        assert!(app.fx_paused, "background window: paused");
        assert_eq!(app.tick_interval(), None);
        app.clock += 5.0;
        app.set_window_focused(true);
        assert!(!app.fx_paused, "focus is back: awake");
        assert_eq!(app.last_activity_at, app.clock);

        // Foreground idleness: the pause arrives only once the grace has run out, measured
        // from the last activity (the focus return above).
        app.clock += FX_IDLE_PAUSE - 1.0;
        app.refresh_ambient_pause();
        assert!(!app.fx_paused, "still reading within the grace: awake");
        app.clock += 2.0;
        app.refresh_ambient_pause();
        assert!(app.fx_paused, "idle past the grace: paused even in the foreground");

        // A print in flight never pauses, however idle or unfocused.
        app.printing = Printing::Sending;
        app.refresh_ambient_pause();
        assert!(!app.fx_paused, "printing: never paused");
        app.printing = Printing::Idle;

        // A drag (the ghost's face, here) wakes and holds off the pause.
        app.ghost_drag = Some((100.0, 100.0));
        app.refresh_ambient_pause();
        assert!(!app.fx_paused, "dragging: awake");
        assert_eq!(app.tick_interval(), Some(FRAME_DRAG), "and the hand keeps its own rate");

        // Printing itself is activity: pressing Print restamps the idle clock. (Offline, the
        // job is refused — the stamp is what this asserts, not a print.)
        app.ghost_drag = None;
        app.refresh_ambient_pause();
        assert!(app.fx_paused, "pause is back once idle and still");
        app.clock += 10.0;
        let before = app.last_activity_at;
        app.print();
        assert!(app.last_activity_at > before, "pressing Print counts as activity");
        assert!(!app.fx_paused, "and lifts the pause at once");
    }

    /// Perf 317d review (should-fix): a job that runs longer than `FX_IDLE_PAUSE` must not
    /// freeze its own done/failed feedback in the poll that completes it. The job's own steps
    /// (`Progress`, `PrintDone`, and a loss or error that ends a running job) stamp like a
    /// print press, so the idle grace is measured from the job's end, not its start. A loss
    /// or error at idle stamps nothing.
    #[test]
    fn a_job_longer_than_the_idle_grace_does_not_freeze_its_done_or_failed_feedback() {
        let mut app = App { fx_on: true, ..App::default() };
        app.clock = 0.0;
        app.apply(Event::Progress(0.5));
        assert_eq!(app.last_activity_at, 0.0);

        // Done, long after the grace ran out: the completion stamps, so the flames play.
        app.clock = FX_IDLE_PAUSE + 30.0;
        app.apply(Event::PrintDone);
        assert_eq!(app.last_activity_at, app.clock, "PrintDone stamps the completion");
        app.refresh_ambient_pause();
        assert!(!app.fx_paused, "the done feedback is not paused in the poll that lands it");
        assert_eq!(app.tick_interval(), Some(FRAME_MOVE), "and the flames keep their fast tick");

        // Failed by an error that ends a running job: stamps the same way.
        app.clock = 200.0;
        app.apply(Event::Progress(0.2));
        app.clock = 300.0;
        app.apply(Event::Error("the printer stopped accepting data".into()));
        assert_eq!(app.last_activity_at, 300.0, "an error ending a job stamps");
        app.refresh_ambient_pause();
        assert!(!app.fx_paused, "the failed feedback plays out");
        assert_eq!(app.tick_interval(), Some(FRAME_MOVE), "the shake keeps its fast tick");

        // Failed by the link dying mid-job: stamps too.
        app.clock = 400.0;
        app.apply(Event::Progress(0.2));
        app.clock = 500.0;
        app.apply(Event::Disconnected);
        assert_eq!(app.last_activity_at, 500.0, "a disconnect ending a job stamps");
        app.refresh_ambient_pause();
        assert!(!app.fx_paused);

        // At idle, a disconnect or an error is the link's business, not a print's: no stamp.
        app.clock = 600.0;
        app.apply(Event::Disconnected);
        assert_eq!(app.last_activity_at, 500.0, "a disconnect at idle stamps nothing");
        app.clock = 700.0;
        app.apply(Event::Error("bluetooth is off".into()));
        assert_eq!(app.last_activity_at, 500.0, "an idle link error stamps nothing");
    }

    /// Perf 317d review: repeated automatic discoveries (the auto-connect retry cycles them
    /// faster than `FX_IDLE_PAUSE`) redraw but never restart the idle clock, so the pause
    /// still arrives behind an idle window; a user event (`touch`) resets it again.
    #[test]
    fn repeated_automatic_discoveries_do_not_advance_the_idle_clock_but_a_user_event_does() {
        let mut app = App { fx_on: true, ..App::default() };
        app.clock = 10.0;
        app.touch();
        assert_eq!(app.last_activity_at, 10.0);
        for step in 1..=6 {
            app.clock = 10.0 + 20.0 * step as f64;
            app.dirty = false;
            app.apply(Event::Discovered(Vec::new()));
            assert!(app.dirty, "discovery #{step}: the redraw still happens");
            assert_eq!(app.last_activity_at, 10.0, "discovery #{step}: the idle clock did not move");
        }
        app.refresh_ambient_pause();
        assert!(app.fx_paused, "the idle pause still arrives despite the discoveries");
        app.touch();
        assert_eq!(app.last_activity_at, app.clock, "a user event resets the idle clock");
        assert!(!app.fx_paused, "and lifts the pause");
    }

    /// Perf 317d review (audit of the remaining automatic `touch` sites): a streamed IPC
    /// line, the themes-folder reload's theme swap, and a gallery folder change all redraw
    /// via `touch_auto` — `dirty`, but no activity stamp. The user-called `set_theme` stamps.
    #[test]
    fn automatic_sources_redraw_without_stamping_activity() {
        let mut app = App::default();
        app.clock = 20.0;
        app.touch();
        assert_eq!(app.last_activity_at, 20.0);

        app.clock = 30.0;
        app.dirty = false;
        app.handle_ipc(IpcMsg::Line("streamed line".into()), Instant::now());
        assert!(app.dirty, "a streamed line redraws");
        assert!(app.term.text().contains("streamed line"), "and lands in the terminal");
        assert_eq!(app.last_activity_at, 20.0, "but a streamed line does not stamp activity");

        app.clock = 40.0;
        app.dirty = false;
        app.set_theme_stamped(Theme::Receipt, false);
        assert!(app.dirty, "an automatic theme swap redraws");
        assert_eq!(app.last_activity_at, 20.0, "and does not stamp activity");
        app.set_theme(Theme::Plain);
        assert_eq!(app.last_activity_at, 40.0, "the user-called set_theme stamps");

        let (mut app, _rx, dir) = gallery_app("idle-clock", false, false);
        write_png(&dir.join("a.png"));
        // On screen (Image tab, drawer open): the folder is walked — tick_gallery no
        // longer looks at it while the gallery is away (see the gallery scan tests).
        app.mode = Mode::Image;
        app.drawer_open = true;
        app.clock = 50.0;
        app.last_activity_at = 20.0;
        app.dirty = false;
        app.tick_gallery(Instant::now());
        assert!(app.dirty, "a folder change redraws");
        assert_eq!(app.last_activity_at, 20.0, "but a folder change does not stamp activity");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Perf 317d review: typing in the small editors is activity even though the focused
    /// editor takes those keys before `main::on_key` — `poll` stamps the change it sees.
    #[test]
    fn typing_in_the_small_editors_counts_as_activity() {
        let mut app = App::default();
        app.clock = 10.0;
        app.note_text_input_activity();
        assert_eq!(app.last_activity_at, 0.0, "nothing typed: nothing stamped");

        app.preset_name.replace_text("recu");
        app.clock = 20.0;
        app.note_text_input_activity();
        assert_eq!(app.last_activity_at, 20.0, "typing in the preset name stamps");

        app.clock = 30.0;
        app.note_text_input_activity();
        assert_eq!(app.last_activity_at, 20.0, "an unchanged poll stamps nothing");

        app.mcp_port.replace_text("7392");
        app.clock = 40.0;
        app.note_text_input_activity();
        assert_eq!(app.last_activity_at, 40.0, "typing in the port box stamps");

        app.code_text.replace_text("https://example.invalid");
        app.clock = 50.0;
        app.note_text_input_activity();
        assert_eq!(app.last_activity_at, 50.0, "and in the code box");
    }

    /// Perf 317d review: with effects on, the aurora ticks at the ambient rate even when
    /// there is no preview picture; paused, it ticks not at all.
    #[test]
    fn the_aurora_ticks_at_the_ambient_rate_even_without_a_preview() {
        let mut app = App { fx_on: true, ..App::default() };
        app.clock = TAGLINE_RISE;
        assert!(app.preview.is_none(), "no window, no picture: the state under review");
        assert_eq!(app.tick_interval(), Some(FRAME_FLOAT), "fx on and unpaused: the ambient tick carries the aurora");
        app.fx_paused = true;
        assert_eq!(app.tick_interval(), None, "paused: no ambient tick");
        app.fx_on = false;
        app.fx_paused = false;
        assert_eq!(app.tick_interval(), None, "effects off: no ambient tick either");
    }

    #[test]
    fn with_effects_off_the_line_still_rises_and_the_swing_still_settles_but_the_ghost_hangs_still() {
        let mut app = App { fx_on: false, ..App::default() };
        app.clock = 0.0;
        assert_eq!(app.tick_interval(), Some(FRAME_MOVE), "the line under the wordmark comes up anyway");
        app.clock = TAGLINE_RISE;
        assert_eq!(app.tick_interval(), None, "once it is out, nothing moves and the window sleeps");
        // A hand on the ghost is answered with the effects off too: the lean is a gesture, not a
        // decoration. It is also the only thing besides the line that wakes the window here.
        app.ghost_grab((100.0, 100.0));
        app.ghost_drag_to((160.0, 100.0));
        assert_eq!(app.tick_interval(), Some(FRAME_DRAG), "held by the hand: 120 a second");
        app.ghost_release();
        assert_eq!(app.tick_interval(), Some(FRAME_DRAG), "and the lean it left is still falling back");
        assert_eq!(app.tick_ghost_swing(10.0), None, "with the clock running on, it has settled");
        assert_eq!(app.tick_interval(), None, "settled: the window rests again");
        // The bob is an effect: off, the same ticket gets a ghost that hangs still, and no frames.
        assert_eq!(frame_step(false, false, false, false, false, false), None, "effects off: no bob, so nothing to draw");
        app.fx_on = true;
        assert_eq!(app.tick_interval(), Some(FRAME_FLOAT), "effects on: the bob (and aurora) tick at the ambient rate, preview or not");
    }

    #[test]
    fn the_ghost_ticks_only_with_effects_on_and_says_boo_after_five_logo_taps() {
        let mut app = App::default();
        // Past the tagline's rise: the line coming up is the only thing that moves with FX off.
        app.clock = TAGLINE_RISE;
        assert_eq!(app.tick_interval(), None, "effects off: the view never ticks on its own");
        app.fx_on = true;
        app.refresh();
        assert!(app.composed.is_ok(), "the blank sheet keeps the paper on the stage");
        assert_eq!(app.tick_interval(), Some(FRAME_FLOAT), "no preview picture without a window: the aurora alone still ticks at the ambient rate (Perf 317d review)");
        app.clock = 3.0;
        for _ in 0..4 {
            app.logo_tap();
        }
        assert_ne!(app.ghost_line(), "Boo!");
        app.logo_tap();
        assert_eq!(app.ghost_line(), "Boo!");
        app.clock = 7.0;
        assert_ne!(app.ghost_line(), "Boo!", "and the boo wears off");
    }

    #[test]
    fn the_ghost_drifts_round_the_ticket_only_with_effects_on_and_jumps_at_a_tap() {
        let mut app = App::default();
        assert_eq!(app.ghost_spot, 0, "it starts to the right of the ticket");
        assert!(!app.tick_ghost(10.0) && !app.tick_ghost(30.0), "effects off: it stays put");
        assert_eq!(app.ghost_spot, 0);
        app.fx_on = true;
        app.clock = 31.0;
        assert!(!app.tick_ghost(31.0), "the clock was noted while effects were off: nothing is overdue");
        app.clock = GHOST_MOVE + 31.0;
        assert!(app.tick_ghost(app.clock), "about every half minute it drifts");
        assert_eq!(app.ghost_spot, 1);
        app.clock += 1.0;
        app.ghost_poke();
        assert_eq!(app.ghost_spot, 2, "a tap sends it elsewhere at once");
        assert!(!app.tick_ghost(app.clock + 1.0), "and the drift waits its turn again");
        app.clock = app.ghost_moved_at + GHOST_MOVE;
        assert!(app.tick_ghost(app.clock));
        assert_eq!(app.ghost_spot, 3);
        app.clock = app.ghost_moved_at + GHOST_MOVE;
        assert!(app.tick_ghost(app.clock));
        assert_eq!(app.ghost_spot, 0, "and round again");
    }

    #[test]
    fn a_sideways_drag_leans_the_ghost_behind_the_hand_but_never_past_its_limit() {
        assert_eq!(swing_for(0.0), 0.0, "a hand that does not move it does not lean it");
        assert!(swing_for(20.0) < 0.0, "moving right trails the column left, behind the hand");
        assert!(swing_for(-20.0) > 0.0, "moving left trails it right");
        assert!(swing_for(3.0).abs() < swing_for(10.0).abs(), "a slow drag leans it less than a flick");
        assert_eq!(swing_for(10_000.0), -GHOST_SWING_MAX, "a flick stops at the limit");
        assert_eq!(swing_for(-10_000.0), GHOST_SWING_MAX);
    }

    #[test]
    fn the_lean_the_hand_gave_the_ghost_fades_away_after_it_lets_go() {
        let mut app = App { clock: 10.0, ..App::default() };
        app.ghost_grab((100.0, 100.0));
        app.ghost_drag_to((160.0, 100.0));
        assert_eq!(app.ghost_swing, -GHOST_SWING_MAX, "the quick step leans it hard, trailing left");
        assert_eq!(app.ghost_swing_at, 10.0, "the clock is noted when it was driven");
        app.ghost_release();
        assert_eq!(app.ghost_swing, -GHOST_SWING_MAX, "letting go keeps the lean rather than snapping");
        assert_eq!(app.tick_ghost_swing(10.0), Some(FRAME_DRAG), "it asks for the next frame, at the hand's own rate");
        assert_eq!(app.ghost_swing, -GHOST_SWING_MAX, "no time has passed, so it is no bigger and no smaller");
        assert_eq!(app.tick_ghost_swing(9.0), Some(FRAME_DRAG), "a clock that goes back does not grow it either");
        assert_eq!(app.ghost_swing, -GHOST_SWING_MAX);
        assert!(app.tick_ghost_swing(10.5).is_some(), "half a second on, it is still swaying");
        assert!(app.ghost_swing.abs() < GHOST_SWING_MAX && app.ghost_swing < 0.0, "and smaller, still trailing");
        assert_eq!(app.tick_ghost_swing(11.2), None, "a second later it has settled");
        assert_eq!((app.ghost_swing, app.tick_ghost_swing(12.0)), (0.0, None), "and stays still");
    }

    #[test]
    fn the_ghost_follows_the_hand_and_stays_where_it_is_let_go() {
        let mut app = App { fx_on: true, ..App::default() };
        app.dirty = false;
        assert_eq!((app.ghost_drag, app.ghost_at), (None, None), "it starts on its own spots");
        // A hand on the face does not move the ghost until the pointer moves, but the view is told.
        app.ghost_grab((24.0, 150.0));
        assert_eq!(app.ghost_drag, Some((24.0, 150.0)), "the place it stood at the press is kept");
        assert!(app.dirty, "grabbing it rebuilds the view");
        app.dirty = false;
        app.ghost_drag_to((300.0, 120.0));
        assert_eq!(app.ghost_at, Some((300.0, 120.0)), "the column follows the hand");
        assert!(app.dirty, "moving it rebuilds the view");
        app.dirty = false;
        app.ghost_release();
        assert_eq!(app.ghost_drag, None, "the hand is off");
        assert_eq!(app.ghost_at, Some((300.0, 120.0)), "letting go keeps it where it was put");
        assert!(app.dirty, "letting go rebuilds the view");
        app.dirty = false;
        // A hand that never grabbed it cannot move it.
        app.ghost_drag_to((10.0, 10.0));
        assert_eq!(app.ghost_at, Some((300.0, 120.0)), "nothing moves the ghost but a drag");
        assert!(!app.dirty);
        // The next automatic drift takes it back to its round, so a spot is never lost for good.
        app.clock = app.ghost_moved_at + GHOST_MOVE;
        assert!(app.tick_ghost(app.clock));
        assert_eq!(app.ghost_at, None, "the drift wins again");
    }

    #[test]
    fn the_tagline_rises_each_minute_and_the_ghost_line_prints_out_each_quarter_hour() {
        let mut app = App { fx_on: true, ..App::default() };
        assert_eq!(app.tagline_reveal(), 0.0, "at the minute's edge the line is still inside the printer");
        app.clock = TAGLINE_RISE + 0.05;
        assert_eq!(app.tagline_reveal(), 1.0, "a moment later it is out");
        app.clock = TAGLINE_TURN - 0.5;
        assert_eq!(app.tagline_reveal(), 1.0, "and it stays out for the rest of the minute");
        let first = app.tagline();
        app.clock = TAGLINE_TURN + 0.1;
        assert_ne!(app.tagline(), first, "the next minute brings another line");
        assert!(app.tagline_reveal() < 1.0, "which comes up from below in its turn");
        assert!(app.tick_tagline(app.clock) && !app.tick_tagline(app.clock), "the turn is noticed once");
        // The rise is the app's own face, not an effect: it keeps the window ticking with FX off,
        // then lets it rest until the next minute.
        app.fx_on = false;
        app.clock = 0.0;
        assert_eq!(app.tick_interval(), Some(FRAME_MOVE), "the line coming up keeps the window moving");
        app.clock = TAGLINE_RISE;
        assert_eq!(app.tick_interval(), None, "once it is out, the window rests");
        app.clock = TAGLINE_TURN + 0.2;
        assert_eq!(app.tick_interval(), Some(FRAME_MOVE), "and rises again the next minute");

        let mut ghost = App { fx_on: true, ..App::default() };
        ghost.refresh();
        assert!(!ghost.ghost_line_shown().1, "the first ghost line sits still");
        ghost.clock = GHOST_TURN + 0.2;
        assert!(ghost.ghost_line_shown().1, "a new ghost line prints itself out");
        ghost.clock = GHOST_TURN + 5.0;
        assert!(!ghost.ghost_line_shown().1, "then it stays there for fifteen minutes");
        ghost.ghost_poke();
        assert!(ghost.ghost_line_shown().1, "a tap starts another line at once");
    }

    #[test]
    fn a_new_tab_makes_the_ghost_explain_it() {
        let mut app = App { clock: 40.0, ..App::default() };
        let hints: std::collections::HashSet<&str> = Mode::ALL.iter().map(|m| voice::mode_hint(*m)).collect();
        assert!(!hints.contains(app.ghost_line()), "no switch yet: the window opens on a usual line");
        app.dirty = false;
        app.switch_mode(Mode::Terminal);
        assert_eq!(app.mode, Mode::Terminal);
        assert_eq!(app.ghost_line(), voice::mode_hint(Mode::Terminal), "the new tab says what it is for");
        assert_eq!(app.ghost_said_at, Some(40.0), "and the hint types out from the switch");
        assert!(app.dirty, "switching rebuilds the view");
    }

    #[test]
    fn the_hint_gives_way_to_the_tab_s_usual_lines_after_twelve_seconds() {
        let mut app = App { clock: 5.0, ..App::default() };
        app.switch_mode(Mode::Image);
        assert_eq!(app.ghost_line(), voice::mode_hint(Mode::Image));
        app.clock = 5.0 + GHOST_HINT - 1.0;
        assert_eq!(app.ghost_line(), voice::mode_hint(Mode::Image), "still explaining");
        app.clock = 5.0 + GHOST_HINT;
        let mood = app.ghost_mood();
        let pool: std::collections::HashSet<&str> = (0..120).map(|seed| voice::ghost(Mode::Image, mood, seed)).collect();
        assert!(pool.contains(app.ghost_line()), "now one of the Image tab's own lines");
    }

    #[test]
    fn pressing_the_tab_you_are_on_changes_nothing() {
        let mut app = App { clock: 30.0, ..App::default() };
        app.switch_mode(Mode::Codes);
        app.clock = 33.0;
        let (at, said) = (app.mode_at, app.ghost_said_at);
        app.switch_mode(Mode::Codes);
        assert_eq!(app.mode, Mode::Codes, "the mode stays");
        assert_eq!((app.mode_at, app.ghost_said_at), (at, said), "and the hint is not started over");
    }

    #[test]
    fn a_typed_line_keeps_its_last_frame() {
        let (shown, typing) = reveal("abc", 0.0);
        assert_eq!(shown, "");
        assert!(typing, "the cursor runs before the first character");
        let done = 3.0 / TYPE_CPS;
        let (shown, typing) = reveal("abc", done);
        assert_eq!(shown, "abc");
        assert!(typing, "one last frame shows the whole line with its cursor");
        assert!(!reveal("abc", done + 0.2).1, "then the cursor stops and the window can rest");
    }

    #[test]
    fn picking_a_theme_fills_an_empty_box_resets_the_form_and_changes_the_ticket() {
        let mut app = App::default();
        app.set_theme(Theme::Receipt);
        assert!(app.text.display().0.contains("Coffee"), "an empty box gets the example");
        let plain_h = render::text(&app.text.display().0, app.text_opts).unwrap().height;
        assert!(app.compose().unwrap().height > plain_h + 200);
        app.set_theme(Theme::Diner);
        assert_eq!(app.text.display().0, Theme::Diner.sample(), "an untouched example follows the theme");
        app.set_theme(Theme::Receipt);
        app.edit_for("store").replace_text("MY SHOP");
        assert_eq!(app.theme_fields().get("store").map(String::as_str), Some("MY SHOP"));
        app.text = TextEdit::new("Mine 1.00");
        app.set_theme(Theme::Diner);
        // The new rule: each theme shows its own example (or saved body), not text from another theme.
        assert_eq!(app.text.display().0, Theme::Diner.sample(), "a fresh theme shows its own sample");
        assert_eq!(app.theme_fields().get("place").map(String::as_str), Some(""), "the form starts empty");
        app.set_theme(Theme::Plain);
        // Plain always starts empty; "Mine 1.00" does not ride along.
        assert!(app.text.display().0.is_empty(), "Plain's body is blank");
    }

    #[test]
    fn a_theme_tile_clicked_picks_the_theme_and_pulled_onto_the_printer_prints_with_it() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App { cmd: Some(tx), link: Link::Online("p".into()), ..App::default() };
        app.theme_drag_start(Theme::Fortune);
        app.drag_end(false);
        assert_eq!(app.theme, Theme::Fortune, "a click picks it");
        assert!(rx.try_recv().is_err(), "and prints nothing");
        app.theme_drag_start(Theme::Receipt);
        app.drag_move(80.0, 0.0);
        app.over_stage = true;
        app.drag_end(false);
        assert_eq!(app.theme, Theme::Receipt);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))), "let go over the printer, it prints");
        app.printing = Printing::Idle;
        app.theme_drag_start(Theme::Diner);
        app.drag_move(80.0, 0.0);
        app.drag_end(false);
        assert_eq!(app.theme, Theme::Receipt, "let go anywhere else, nothing happens");
    }

    #[test]
    fn without_an_image_cache_there_are_no_gallery_pictures_and_no_ticking() {
        let mut app = App::default();
        assert!(app.tick_theme_thumbs().is_none());
        assert!(app.theme_thumbs.is_empty());
        assert!(app.icon_thumbs.is_empty(), "and no pictogram pictures either");
    }

    #[test]
    fn theme_thumbnails_fit_the_gallery_tile_box_without_upscaling() {
        // Inside the 192x236 box already: returned byte for byte.
        let small = vec![200u8; 100 * 80 * 4];
        let (w, h, px) = App::fit_thumb_rgba(100, 80, small.clone());
        assert_eq!((w, h), (100, 80), "a small thumbnail changed size");
        assert_eq!(px, small, "a small thumbnail changed pixels");

        // A tall ticket (192x1000) shrinks by height, keeping its aspect: the width the
        // tile can ever draw of it at 236 px tall is 45 px, and that is all it keeps.
        // (Opaque grey: alpha 255, so premultiplication changes nothing.)
        let mut tall = vec![128u8; 192 * 1000 * 4];
        for i in (3..tall.len()).step_by(4) {
            tall[i] = 255;
        }
        let (w, h, px) = App::fit_thumb_rgba(192, 1000, tall);
        assert_eq!((w, h), (45, 236), "a tall thumbnail did not fit the tile box");
        assert_eq!(px.len(), 45 * 236 * 4, "the fitted buffer is not tightly sized");
        assert!(px.chunks(4).all(|p| p == [128, 128, 128, 255]), "a uniform thumbnail did not stay uniform");

        // The shrink averages each destination pixel's source block (no stride sampling):
        // black left half, white right half, at exactly half size in both axes.
        let mut halves = Vec::with_capacity(384 * 472 * 4);
        for _y in 0..472 {
            for x in 0..384 {
                let v = if x < 192 { 0 } else { 255 };
                halves.extend([v, v, v, 255]);
            }
        }
        let (w, h, px) = App::fit_thumb_rgba(384, 472, halves);
        assert_eq!((w, h), (192, 236));
        assert_eq!(px[95 * 4], 0, "the last black destination column picked up white");
        assert_eq!(px[96 * 4], 255, "the first white destination column picked up black");

        // Averaging happens inside each block, in linear light — a checkerboard proves both
        // halves of that, where stride sampling would fail: every destination pixel covers
        // a 2x2 checker (two black, two white), so any single-sample pick lands on 0 or
        // 255, while the linear-light average is 0.5, which encodes back to sRGB 188
        // (0.5 linear -> 1.055 * 0.5^(1/2.4) - 0.055 = 0.7353 -> *255 = 187.5 -> 188; the
        // same value Rune's own mip test pins for a black/white pair). A raw sRGB byte
        // average would give 128 instead.
        let mut checker = Vec::with_capacity(384 * 472 * 4);
        for y in 0..472 {
            for x in 0..384 {
                let v = if (x + y) % 2 == 0 { 0 } else { 255 };
                checker.extend([v, v, v, 255]);
            }
        }
        let (w, h, px) = App::fit_thumb_rgba(384, 472, checker);
        assert_eq!((w, h), (192, 236));
        assert_eq!(px[0], 188, "a checkerboard block did not average in linear light at the corner");
        let mid = (100 * 192 + 100) * 4;
        assert_eq!(px[mid], 188, "a checkerboard block did not average in linear light in the middle");

        // Fractional ratios weight by overlap area, not by whole blocks: a 300-by-100 frame
        // (white, one black column at x=150) fits to 192x64, so destination column 96 covers
        // source [150, 151.5625): the black column weighs 1.0 of the 1.5625 width, giving a
        // linear average of 0.5625/1.5625 = 0.36 -> sRGB 162 (0.36^(1/2.4) encoded, *255).
        // Whole-block or stride sampling would land on 0 or 255 there instead.
        let mut line = Vec::with_capacity(300 * 100 * 4);
        for _y in 0..100 {
            for x in 0..300 {
                let v = if x == 150 { 0 } else { 255 };
                line.extend([v, v, v, 255]);
            }
        }
        let (w, h, px) = App::fit_thumb_rgba(300, 100, line);
        assert_eq!((w, h), (192, 64));
        assert_eq!(px[96 * 4], 162, "the fractional-overlap column did not area-weight the black line");
        assert_eq!(px[95 * 4], 255, "the column before the line picked up ink");
    }

    #[test]
    fn theme_thumbnails_stay_inside_their_memory_bound() {
        let waker: rune::Waker = std::sync::Arc::new(|| {});
        let mut app = App { images: Some(ImageCache::new(waker)), ..App::default() };
        app.make_theme_thumbs(true);
        assert!(!app.theme_thumbs.is_empty(), "no theme thumbnails were made");
        let mut total = 0usize;
        for (theme, image) in &app.theme_thumbs {
            // Outside a headless Runtime the cache decodes on its worker: wait for it here
            // (`make_theme_thumbs` only waits itself under `rune::is_headless()`).
            let _ = image.wait();
            let [w, h] = image.size().unwrap_or_else(|| panic!("{theme:?} thumbnail never decoded"));
            assert!(w <= 192 && h <= 236, "{theme:?} thumbnail {w}x{h} is over the 192x236 tile box");
            total += w as usize * h as usize * 4;
        }
        // Retained top-level RGBA for the whole gallery stays bounded: the mip chain Rune
        // builds from it scales with these bytes (atlas pages are fixed-size, not counted
        // here). Before the fit, tall samples alone kept 192-wide buffers hundreds of
        // rows past the tile's need.
        assert!(total < 12_000_000, "retained theme thumbnail RGBA is {total} bytes");
    }

    #[test]
    fn every_vendored_pictogram_gets_a_thumbnail() {
        let waker: rune::Waker = std::sync::Arc::new(|| {});
        let mut app = App { images: Some(ImageCache::new(waker)), ..App::default() };
        assert!(app.icon_thumbs.is_empty());
        app.make_icon_thumbs();
        assert_eq!(app.icon_thumbs.len(), render::svg::ICONS.len(), "one picture per vendored icon");
        for &(name, _) in render::svg::ICONS {
            assert!(app.icon_thumbs.contains_key(name), "{name} has a picture");
        }
        // Built once: a second call leaves the map alone.
        let before = app.icon_thumbs.len();
        app.make_icon_thumbs();
        assert_eq!(app.icon_thumbs.len(), before);
    }

    #[test]
    fn setting_then_clearing_the_icon_leaves_it_empty_and_touches_the_app() {
        let mut app = App::default();
        assert!(app.icon.is_empty());
        app.set_icon("heart-fill");
        assert_eq!(app.icon, "heart-fill");
        app.dirty = false;
        app.set_icon("");
        assert!(app.icon.is_empty(), "the pictogram was removed");
        assert!(app.dirty, "changing it asks for a redraw");
    }

    #[test]
    fn a_silly_form_can_be_shuffled_blanked_and_lose_its_closing_line() {
        let mut app = App::default();
        app.set_theme(Theme::Complaint);
        let first = app.compose().unwrap();
        app.shuffle_form();
        let shuffled = app.compose().unwrap();
        assert_ne!(shuffled, first, "other wording after a shuffle");
        app.closing_line = false;
        assert!(app.compose().unwrap().height < shuffled.height, "no closing line");
        app.blank_form();
        assert!(app.text.display().0.is_empty() && app.compose().is_ok(), "a blank sheet still prints");
        app.set_theme(Theme::Diner);
        assert_eq!(app.form_shuffle, 0);
    }

    #[test]
    fn writing_on_the_preview_edits_the_form_and_never_changes_what_is_printed() {
        let mut app = App::default();
        app.set_theme(Theme::Complaint);
        app.refresh();
        assert!(app.regions.iter().any(|r| r.key == "name"), "the form says where it can be written on");
        let clean = app.composed.clone().unwrap();
        app.edit_region("name");
        app.edit_for("name").replace_text("Alex");
        app.edit_for("name").focused = true;
        app.refresh();
        assert_eq!(app.editing.as_deref(), Some("name"));
        assert_ne!(app.composed.clone().unwrap(), clean, "the typed name is in the ticket");
        let with_name = app.composed.clone().unwrap();
        app.edit_region("body");
        assert!(!app.edit_for("name").focused && app.text.focused, "focus moves with the region");
        app.refresh();
        assert_eq!(app.composed.clone().unwrap(), with_name, "what prints is the real ticket, not the one with a blank part");
        app.stop_editing();
        assert!(app.editing.is_none() && !app.text.focused);
        app.set_theme(Theme::Receipt);
        app.refresh();
        assert!(!app.regions.is_empty() && app.editing.is_none());
    }

    #[test]
    fn writing_freezes_the_ticket_height_until_the_box_closes() {
        let mut app = App::default();
        app.set_theme(Theme::Complaint);
        app.text = TextEdit::new("A short complaint.");
        app.refresh();
        let before = app.ticket_height();
        assert!(before > render::TEETH as f32, "the preview has a ticket to lay out");
        app.edit_region("body");
        assert_eq!(app.edit_room, Some(before), "the box freezes the layout at the ticket it opened on");
        // A much longer message draws a taller ticket: the preview must not follow it while the
        // box is open, or the printer and the sheet's window would move on every keystroke.
        app.text = TextEdit::new("A long complaint, line after line.\n".repeat(20));
        app.refresh();
        assert_eq!(app.editing.as_deref(), Some("body"), "the box stays open");
        assert_eq!(app.ticket_height(), before, "the layout keeps the height it opened at");
        app.stop_editing();
        assert_eq!(app.edit_room, None, "closing the box drops the frozen height");
        app.refresh();
        assert!(app.ticket_height() > before, "the layout follows the grown ticket again");
    }

    #[test]
    fn another_theme_does_not_keep_a_frozen_height() {
        let mut app = App::default();
        app.set_theme(Theme::Complaint);
        app.refresh();
        app.edit_region("body");
        assert!(app.edit_room.is_some());
        app.set_theme(Theme::Receipt);
        assert!(app.edit_room.is_none() && app.editing.is_none(), "a new theme starts a new layout");
    }

    #[test]
    fn every_part_of_every_theme_can_be_written_on_in_the_preview_or_in_the_bar() {
        for theme in Theme::all() {
            // The label themes draw their fields only, never the text box: a tag has room for a
            // few short lines, so `body` is nowhere on the paper. Skip them here; what they print
            // with is checked by `a_label_theme_prints_from_the_text_tab`.
            if theme.target() == render::Target::Label {
                continue;
            }
            let mut app = App::default();
            app.set_theme(theme);
            app.text = TextEdit::new("First text");
            app.refresh();
            let before = app.composed.clone().unwrap_or_else(|e| panic!("{}: {e}", theme.id()));
            let mut keys: Vec<&str> = vec!["body"];
            keys.extend(theme.fields().iter().map(|f| f.key));
            let unmapped = app.unmapped();
            for key in &keys {
                // A part is written on where it is drawn, or, when the theme cannot say where, in the bar.
                let on_paper = app.regions.iter().any(|r| r.key == *key);
                assert!(on_paper || unmapped.iter().any(|(k, _)| k == key), "{}: {key} has nowhere to be written", theme.id());
                assert!(!(on_paper && unmapped.iter().any(|(k, _)| k == key)), "{}: {key} is in both", theme.id());
                app.edit_region(key);
                assert_eq!(app.editing.as_deref(), Some(*key), "{}", theme.id());
                app.refresh();
                assert_eq!(app.editing.as_deref(), Some(*key), "{}: a refresh keeps the editing open", theme.id());
            }
            app.region_edit_mut("body").replace_text("Second text, a little longer");
            assert_eq!(app.text.display().0, "Second text, a little longer", "{}", theme.id());
            for f in theme.fields() {
                let want: *const TextEdit = app.theme_edits.get(f.key).unwrap_or_else(|| panic!("{}: no box for {}", theme.id(), f.key));
                let got: *const TextEdit = app.region_edit_mut(f.key);
                assert!(std::ptr::eq(want, got), "{}: field {} reaches its own box", theme.id(), f.key);
            }
            app.refresh();
            assert_ne!(app.composed.clone().unwrap(), before, "{}: what is typed changes the ticket", theme.id());
            app.stop_editing();
            assert!(app.editing.is_none(), "{}", theme.id());
        }
    }

    #[test]
    fn writing_on_the_preview_goes_with_the_text_tab_and_the_theme() {
        let mut app = App::default();
        app.set_theme(Theme::Receipt);
        app.refresh();
        assert!(app.regions.iter().any(|r| r.key == "store"), "a receipt says where its store name is");
        app.edit_region("store");
        app.mode = Mode::Codes;
        app.refresh();
        assert!(app.editing.is_none(), "leaving the Text tab ends the writing");
        assert!(!app.regions.iter().any(|r| r.key == "store"), "and drops the form's parts");
        assert!(app.regions.iter().all(|r| r.key == "_code"), "the blank Codes sheet has its own box");
        app.mode = Mode::Text;
        app.edit_region("body");
        app.set_theme(Theme::Fortune);
        assert!(app.editing.is_none(), "so does another theme");
    }

    #[test]
    fn each_field_keeps_its_own_value_when_another_is_written_next() {
        let mut app = App::default();
        app.set_theme(Theme::Receipt);
        app.edit_for("store").replace_text("MY SHOP");
        app.edit_for("address").replace_text("12 Rue du Pain");
        app.refresh();
        app.edit_for("date").replace_text("yesterday");
        let fields = app.theme_fields();
        assert_eq!(fields.get("store").map(String::as_str), Some("MY SHOP"));
        assert_eq!(fields.get("address").map(String::as_str), Some("12 Rue du Pain"));
        assert_eq!(fields.get("date").map(String::as_str), Some("yesterday"));
    }

    #[test]
    fn a_theme_swap_under_the_form_does_not_move_a_value_into_another_key() {
        // `reload_themes` puts another theme under the form without `set_theme` (it assigns
        // `self.theme` when a custom theme was edited or removed). Boxes are keyed, so the store
        // name cannot land in the first box of whatever theme comes back.
        let mut app = App::default();
        app.set_theme(Theme::Receipt);
        app.edit_for("store").replace_text("MY SHOP");
        app.theme = Theme::Diner;
        let fields = app.theme_fields();
        assert_eq!(fields.get("place").map(String::as_str), Some(""), "the new form starts empty");
        assert_eq!(fields.get("table").map(String::as_str), Some(""));
        assert!(!fields.values().any(|v| v == "MY SHOP"), "the value is in no field of the new theme");
        let kept = app.theme_edits.get("store").map(|e| e.display().0.clone()).unwrap_or_default();
        assert_eq!(kept, "MY SHOP", "it stayed on its own key");
        // The old key is not part of the new theme: asking for it starts nothing.
        app.edit_region("store");
        assert!(app.editing.is_none(), "a key the theme no longer has cannot be written on");
        assert!(!app.text.focused, "and it does not take over the text box");
    }

    #[test]
    fn a_new_theme_starts_with_empty_boxes() {
        let mut app = App::default();
        app.set_theme(Theme::Receipt);
        app.edit_for("store").replace_text("MY SHOP");
        app.edit_for("date").replace_text("yesterday");
        app.set_theme(Theme::Receipt);
        for f in Theme::Receipt.fields() {
            assert_eq!(app.theme_fields().get(f.key).map(String::as_str), Some(""), "{} starts empty", f.key);
        }
        assert!(app.theme_edits.values().all(|e| e.display().0.is_empty()), "no box keeps an old value");
    }

    #[test]
    fn a_part_the_theme_no_longer_has_does_not_write_into_the_body() {
        let mut app = App::default();
        app.set_theme(Theme::Receipt);
        app.refresh();
        app.text.replace_text("keep me");
        assert!(!app.regions.iter().any(|r| r.key == "gone"), "not on the paper");
        assert!(!app.unmapped().iter().any(|(k, _)| *k == "gone"), "not in the bar either");
        app.edit_region("gone");
        assert!(app.editing.is_none(), "a key no theme has starts no writing");
        assert!(!app.text.focused && app.text.display().0 == "keep me", "and leaves the body box alone");
    }

    #[test]
    fn an_unchanged_ticket_keeps_its_picture_and_an_idle_window_asks_for_no_redraw() {
        let mut app = App::default();
        // Past the tagline's rise: an idle window then asks for nothing.
        app.clock = TAGLINE_RISE;
        app.set_theme(Theme::Receipt);
        app.refresh();
        let first = app.shown.clone();
        assert!(first.is_some());
        app.touch();
        app.refresh();
        assert_eq!(app.shown, first);
        assert_eq!(app.tick_interval(), None);
    }

    /// `cargo test --release refresh_cost -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn refresh_cost() {
        for theme in [Theme::Plain, Theme::Receipt, Theme::Complaint, Theme::Parchment] {
            let mut app = App::default();
            app.set_theme(theme);
            app.refresh();
            let t = std::time::Instant::now();
            for i in 0..20 {
                app.text = TextEdit::new(format!("Line {i} of the text
and another one"));
                app.refresh();
            }
            println!("{}: {:.1} ms per refresh", theme.id(), t.elapsed().as_secs_f64() * 1000.0 / 20.0);
        }
    }

    #[test]
    fn ctrl_or_cmd_p_is_the_print_button() {
        use rune::{Key, Mods};
        let chord = |c: char, mods: Mods| KeyEvent { key: Key::Command(c), mods };
        let cmd = Mods { cmd: true, ..Mods::default() };
        assert!(App::is_print_shortcut(&chord('p', cmd)));
        assert!(App::is_print_shortcut(&chord('P', cmd)), "either case");
        assert!(!App::is_print_shortcut(&chord('p', Mods { cmd: true, shift: true, ..Mods::default() })), "Shift+Ctrl+P is not Print");
        assert!(!App::is_print_shortcut(&chord('o', cmd)));
        assert!(!App::is_print_shortcut(&KeyEvent { key: Key::Text("p".into()), mods: Mods::default() }), "typing p prints nothing");
        // It does what the button does: offline, the same refusal and no crash.
        let mut app = App::default();
        app.text = TextEdit::new("hello");
        app.refresh();
        assert!(app.key_shortcut(&chord('p', cmd)));
        assert!(app.press_at.is_some(), "the button's own press happened");
        assert!(!app.key_shortcut(&chord('x', cmd)));
    }

    #[test]
    fn drawer_fx_and_escape_controls_all_ask_for_a_redraw() {
        // `poll` rebuilds the view only when `dirty` is set, so a drawer control that just flips
        // the flag is a dead button: opening it changed nothing on screen.
        let mut app = App::default();
        // In-memory checks only: toggle_drawer now persists, and this test must not write
        // the real settings.txt (review mode drops the write, the flag still flips).
        app.review_mode = true;
        app.drawer_open = false; // the scenario starts shut, whatever the restored setting says
        app.dirty = false;
        app.toggle_drawer();
        assert!(app.drawer_open);
        assert!(app.dirty, "opening the drawer must mark the app dirty");
        app.dirty = false;
        app.toggle_drawer();
        assert!(!app.drawer_open);
        assert!(app.dirty, "closing it from the button must mark the app dirty too");

        app.toggle_drawer();
        assert!(app.drawer_open);
        app.dirty = false;
        let esc = KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() };
        assert!(app.key_shortcut(&esc), "Escape is the app's");
        assert!(!app.drawer_open);
        assert!(app.dirty, "Escape must mark the app dirty");

        // The FX switch in the top bar had the same dead-control shape.
        app.dirty = false;
        let fx = app.fx_on;
        app.set_effects_quiet(!fx);
        assert_eq!(app.fx_on, !fx);
        assert!(app.dirty, "flipping FX must mark the app dirty");
    }

    #[test]
    fn escape_closes_layers_one_at_a_time_in_priority_order() {
        // Every layer open at once: editing, a popover, a search query and the drawer.
        // Each Escape press puts exactly one away, in that order, and nothing else moves.
        let mut app = App::default();
        app.review_mode = true; // the closing Escape would persist drawer=off; keep the real file untouched
        app.editing = Some("body");
        app.toggle_popover(Popover::Presets);
        app.theme_search = TextEdit::new("receipt");
        app.drawer_open = true;
        let esc = KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() };

        assert!(app.key_shortcut(&esc), "the first Escape is the app's");
        assert_eq!(app.editing, None, "first press stops editing");
        assert_eq!(app.active_popover, Some(Popover::Presets), "the popover survives the first press");
        assert_eq!(app.theme_search_text(), "receipt", "the search survives the first press");
        assert!(app.drawer_open, "the drawer survives the first press");

        assert!(app.key_shortcut(&esc), "the second Escape is the app's");
        assert_eq!(app.active_popover, None, "second press closes the popover");
        assert_eq!(app.theme_search_text(), "receipt", "the search survives the second press");
        assert!(app.drawer_open, "the drawer survives the second press");

        assert!(app.key_shortcut(&esc), "the third Escape is the app's");
        assert_eq!(app.theme_search_text(), "", "third press clears the search");
        assert!(app.drawer_open, "the drawer survives the third press");

        assert!(app.key_shortcut(&esc), "the fourth Escape is the app's");
        assert!(!app.drawer_open, "fourth press closes the drawer");

        assert!(!app.key_shortcut(&esc), "with nothing open, Escape is not the app's");
        assert_eq!(app.mode, Mode::Text, "Escape never changed the tab");
    }

    #[test]
    fn escape_skips_a_whitespace_only_search() {
        // The gallery filter trims the query, so a spaces-only search filters nothing and
        // is not an Escape layer: the press goes straight to the drawer. One predicate
        // (trim-based) in `escape_layer`, which every Escape path now goes through.
        let mut app = App::default();
        app.review_mode = true; // the closing Escape would persist drawer=off; keep the real file untouched
        app.theme_search = TextEdit::new("   ");
        app.drawer_open = true;
        let esc = KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() };
        assert!(app.key_shortcut(&esc), "Escape is the app's");
        assert!(!app.drawer_open, "the whitespace search was skipped, the drawer closed");
        assert_eq!(app.theme_search_text(), "   ", "the spaces stay (they filter nothing)");
    }

    #[test]
    fn ctrl_or_cmd_b_toggles_the_drawer_but_typing_b_does_not() {
        use rune::{Key, Mods};
        let chord = |c: char, mods: Mods| KeyEvent { key: Key::Command(c), mods };
        let cmd = Mods { cmd: true, ..Mods::default() };
        let ctrl = Mods { ctrl: true, ..Mods::default() };
        assert!(App::is_drawer_shortcut(&chord('b', cmd)));
        assert!(App::is_drawer_shortcut(&chord('B', ctrl)), "either case, Ctrl or Cmd");
        assert!(!App::is_drawer_shortcut(&chord('b', Mods { cmd: true, shift: true, ..Mods::default() })), "Shift+Ctrl+B is not the drawer chord");
        assert!(!App::is_drawer_shortcut(&chord('b', Mods { cmd: true, alt: true, ..Mods::default() })), "Alt+Ctrl+B is not the drawer chord");

        let mut app = App::default();
        app.review_mode = true; // the chord toggles through the persisting toggle_drawer; keep the real file untouched
        app.drawer_open = false; // the scenario starts shut, whatever the restored setting says
        assert!(app.key_shortcut(&chord('b', cmd)));
        assert!(app.drawer_open, "the chord opened the drawer");
        assert!(app.key_shortcut(&chord('B', ctrl)));
        assert!(!app.drawer_open, "the chord again shut it");
        let plain = KeyEvent { key: Key::Text("b".into()), mods: Mods::default() };
        assert!(!app.key_shortcut(&plain), "typing b is typing, not a chord");
        assert!(!app.drawer_open);
    }

    #[test]
    fn ctrl_or_cmd_k_and_f_open_the_theme_search_from_anywhere() {
        use rune::{Key, Mods};
        let chord = |c: char, mods: Mods| KeyEvent { key: Key::Command(c), mods };
        let cmd = Mods { cmd: true, ..Mods::default() };
        let ctrl = Mods { ctrl: true, ..Mods::default() };

        // From another tab, popover up, drawer shut, a ticket box being written on:
        // Ctrl+K lands on the Text search box, focused with its whole query selected on
        // the model (the Runtime-level truth of that is in ui/library.rs's tests).
        let mut app = App::default();
        app.mode = Mode::Codes;
        app.editing = Some("body");
        app.toggle_popover(Popover::Presets);
        app.theme_search = TextEdit::new("receipt");
        app.drawer_open = false;
        assert!(app.key_shortcut_tx(&chord('k', cmd), &mut rune::Tx::default()));
        assert_eq!(app.active_popover, None, "the popover closes");
        assert_eq!(app.editing, None, "the ticket box stops so typing goes to the search");
        assert_eq!(app.mode, Mode::Text, "the Text tab comes up");
        assert!(app.drawer_open, "the drawer opens on the search box");
        assert!(app.theme_search.focused, "the search field takes focus");
        assert_eq!(
            (app.theme_search.anchor, app.theme_search.focus),
            (0, app.theme_search.text.len()),
            "the whole query is selected"
        );

        // Ctrl+F does the same from the Image tab, Ctrl on Windows/Linux included.
        app.mode = Mode::Image;
        app.toggle_popover(Popover::App);
        app.drawer_open = false;
        assert!(app.key_shortcut_tx(&chord('f', ctrl), &mut rune::Tx::default()));
        assert_eq!(app.active_popover, None, "the popover closes again");
        assert_eq!(app.mode, Mode::Text);
        assert!(app.drawer_open);
        assert!(app.theme_search.focused, "the search field takes focus again");

        let plain = KeyEvent { key: Key::Text("k".into()), mods: Mods::default() };
        assert!(!App::is_theme_search_shortcut(&plain), "typing k is typing, not a chord");
    }

    #[test]
    fn ctrl_digit_shortcuts_switch_modes_for_qwerty_and_azerty() {
        use rune::{Key, Mods, PhysicalKeyCode};
        let chord = |c: char, mods: Mods| KeyEvent { key: Key::Command(c), mods };
        let cmd = Mods { cmd: true, ..Mods::default() };
        let ctrlshift = Mods { ctrl: true, shift: true, ..Mods::default() };

        // QWERTY: Rune sends the digit itself as the command character.
        assert_eq!(App::mode_shortcut(&chord('1', cmd), None), Some(Mode::Text));
        assert_eq!(App::mode_shortcut(&chord('2', cmd), None), Some(Mode::Image));
        assert_eq!(App::mode_shortcut(&chord('3', cmd), None), Some(Mode::Codes));
        assert_eq!(App::mode_shortcut(&chord('4', cmd), None), Some(Mode::Terminal));

        // AZERTY: the digit row types symbols until shifted, so the logical character is not
        // the digit — where the key sits (Tx::physical_key) still is.
        let azerty = |mods: Mods| KeyEvent { key: Key::Command('&'), mods };
        assert_eq!(App::mode_shortcut(&azerty(ctrlshift), Some(PhysicalKeyCode::Digit1)), Some(Mode::Text), "the Digit1 key, whatever it types");
        assert_eq!(App::mode_shortcut(&azerty(ctrlshift), Some(PhysicalKeyCode::Digit2)), Some(Mode::Image));
        assert_eq!(App::mode_shortcut(&azerty(Mods { ctrl: true, ..Mods::default() }), Some(PhysicalKeyCode::Digit3)), Some(Mode::Codes));
        assert_eq!(App::mode_shortcut(&azerty(Mods { ctrl: true, ..Mods::default() }), Some(PhysicalKeyCode::Digit4)), Some(Mode::Terminal));
        assert_eq!(App::mode_shortcut(&azerty(ctrlshift), None), None, "without the physical key, AZERTY has no digit to match");

        // Plain digits and Alt chords never switch (Alt is AltGr on Win/Linux: it types).
        assert_eq!(App::mode_shortcut(&KeyEvent { key: Key::Text("1".into()), mods: Mods::default() }, None), None);
        assert_eq!(App::mode_shortcut(&chord('1', Mods { cmd: true, alt: true, ..Mods::default() }), Some(PhysicalKeyCode::Digit1)), None, "Alt+1 is not a mode chord");

        // State: the chord goes through switch_mode, so the popover drops like a tab click.
        let mut app = App::default();
        app.toggle_popover(Popover::Presets);
        assert!(app.key_shortcut_tx(&chord('3', cmd), &mut rune::Tx::default()));
        assert_eq!(app.mode, Mode::Codes);
        assert_eq!(app.active_popover, None, "switching tabs closed the popover");
    }

    #[test]
    fn the_printers_fold_is_closed_by_default_and_toggles() {
        let mut app = App::default();
        assert!(!app.printers_open, "the printers fold starts closed");
        app.toggle_printers();
        assert!(app.printers_open, "toggle_printers opens it");
        assert!(app.dirty, "toggling the printers fold must mark the app dirty");
        app.dirty = false;
        app.toggle_printers();
        assert!(!app.printers_open, "toggle_printers closes it");
        assert!(app.dirty, "closing it must mark the app dirty too");
    }

    #[test]
    fn the_image_more_popover_is_closed_by_default_and_toggles() {
        let mut app = App::default();
        assert_eq!(app.active_popover, None, "no popover is open by default");
        app.toggle_popover(Popover::ImageMore);
        assert_eq!(app.active_popover, Some(Popover::ImageMore), "toggle_popover opens ImageMore");
        assert!(app.dirty, "toggling ImageMore must mark the app dirty");
        app.dirty = false;
        app.toggle_popover(Popover::ImageMore);
        assert_eq!(app.active_popover, None, "toggle_popover closes ImageMore");
        assert!(app.dirty, "closing it must mark the app dirty too");
    }

    #[test]
    fn the_right_drawer_defaults_to_theme_and_toggles_one_section_at_a_time() {
        let mut app = App::default();
        assert_eq!(app.right_open, Some(RightSection::Theme), "theme section starts open");

        app.dirty = false;
        app.toggle_right(RightSection::Print);
        assert_eq!(app.right_open, Some(RightSection::Print), "toggle selects Print");
        assert!(app.dirty, "toggling asks for a redraw");

        let mut app = App::default();
        app.right_open = Some(RightSection::Print);
        app.dirty = false;
        app.toggle_right(RightSection::Print);
        assert_eq!(app.right_open, None, "toggling the same section closes it");
        assert!(app.dirty, "closing asks for a redraw");
    }

    #[test]
    fn surprise_me_fills_the_text_box_and_picks_a_fitting_font() {
        let mut app = App::default();
        for _ in 0..24 {
            app.surprise_me();
            assert!(!app.text.display().0.trim().is_empty());
            assert_eq!(app.mode, Mode::Text);
        }
    }

    #[test]
    fn finishing_a_print_and_an_error_stamp_the_clock_for_the_effects() {
        let mut app = App { clock: 12.5, printing: Printing::Running { progress: 0.5 }, ..App::default() };
        app.apply(Event::PrintDone);
        assert_eq!(app.printing.done_at(), Some(12.5));
        app.apply(Event::Error("connection failed".into()));
        assert_eq!(app.error_at, Some(12.5));
        app.clock = 20.0;
        app.print();
        assert_eq!(app.press_at, Some(20.0));
    }

    fn write_png(path: &std::path::Path) {
        image::RgbaImage::from_pixel(24, 16, image::Rgba([20, 20, 20, 255])).save(path).unwrap();
    }

    /// PNG bytes in memory, the shape a clipboard paste hands us.
    fn png_bytes(image: &image::DynamicImage) -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    #[test]
    fn gallery_settings_are_saved_and_reach_the_gallery() {
        let _settings_guard = settings::SETTINGS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(gallery::DEFAULT_LIMIT, settings::DEFAULT_GALLERY_LIMIT, "the two defaults agree");
        assert_eq!(gallery::MAX_LIMIT, settings::MAX_GALLERY_LIMIT, "the two ceilings agree");

        let original = settings::load();
        let mut app = App::default();
        assert_eq!(app.gallery_limit, original.gallery_limit, "loaded from settings");
        assert_eq!(app.group_by_date, original.group_by_date);
        assert_eq!(app.gallery.limit, original.gallery_limit, "and pushed into the gallery");
        assert_eq!(app.gallery.group_by_date, original.group_by_date);

        app.set_gallery_limit(120);
        assert_eq!(app.gallery_limit, 120);
        assert_eq!(app.gallery.limit, 120);
        assert_eq!(settings::load().gallery_limit, 120, "persisted");

        app.set_gallery_limit(10_000);
        assert_eq!(app.gallery.limit, settings::MAX_GALLERY_LIMIT, "the ceiling is respected");
        assert_eq!(settings::load().gallery_limit, settings::MAX_GALLERY_LIMIT);

        app.set_group_by_date(false);
        assert!(!app.group_by_date);
        assert!(!app.gallery.group_by_date);
        assert!(!settings::load().group_by_date, "persisted");

        settings::save(&original);
    }

    fn gallery_app(tag: &str, auto: bool, online: bool) -> (App, tokio::sync::mpsc::UnboundedReceiver<Cmd>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("tronic-app-gallery-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App { cmd: Some(tx), link: if online { Link::Online("p".into()) } else { Link::Offline }, ..App::default() };
        // Gallery scenarios start with the drawer shut, whatever the restored setting says.
        app.drawer_open = false;
        app.gallery.set_dir(dir.clone());
        app.gallery.auto = auto;
        (app, rx, dir)
    }

    #[test]
    fn a_gallery_thumbnail_lands_at_thumbnail_size_through_the_tick() {
        // The tick only queues and drains: the decode runs on the gallery workers,
        // and what lands in gallery.thumbs is the 256 px thumbnail, never the full-size
        // picture Rune's file path would have retained.
        let (mut app, _rx, dir) = gallery_app("thumb-async", false, false);
        let path = dir.join("big.png");
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(1024, 768, image::Rgba([200, 30, 30, 255]))).save(&path).unwrap();
        app.images = Some(rune::ImageCache::new(std::sync::Arc::new(|| {})));
        app.mode = Mode::Image;
        app.drawer_open = true;
        app.tick_gallery(Instant::now());
        let deadline = Instant::now() + Duration::from_secs(10);
        while !app.gallery.thumbs.contains_key(&path) && Instant::now() < deadline {
            app.tick_gallery(Instant::now());
            if !app.gallery.thumbs.contains_key(&path) {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        let image = app.gallery.thumbs.get(&path).expect("the background thumbnail landed");
        assert_eq!(image.wait().ok(), Some([256, 192]), "the retained image is thumbnail-sized");
        assert!(!app.gallery.has_pending_thumbs());
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn leaving_the_gallery_releases_its_thumbnails_and_returning_rebuilds_them() {
        // #399: a populated gallery that leaves the screen (tab or drawer) drops
        // every retained thumbnail and forgets queued decodes at the next tick, and
        // while hidden nothing queues a new decode. Coming back rebuilds the thumbs
        // in the background even though the folder did not change while away - the
        // case a changed-only rebuild would leave empty forever.
        let (mut app, _rx, dir) = gallery_app("release-return", false, false);
        let pic1 = dir.join("one.png");
        write_png(&pic1);
        app.images = Some(rune::ImageCache::new(std::sync::Arc::new(|| {})));
        app.mode = Mode::Image;
        app.drawer_open = true;
        let t0 = Instant::now();
        app.tick_gallery(t0);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !app.gallery.thumbs.contains_key(&pic1) && Instant::now() < deadline {
            app.tick_gallery(t0);
            if !app.gallery.thumbs.contains_key(&pic1) {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        assert!(app.gallery.thumbs.contains_key(&pic1), "the thumbnail landed while visible");
        assert_eq!(app.gallery.thumbs.len(), 1);

        // A second picture queues a decode, then the gallery leaves before it lands.
        let pic2 = dir.join("two.png");
        write_png(&pic2);
        app.tick_gallery(t0 + gallery::SCAN_EVERY);
        assert_eq!(app.gallery.entries.len(), 2, "the new picture was listed");
        app.mode = Mode::Text;
        app.drawer_open = false;
        assert!(app.tick_gallery(t0 + gallery::SCAN_EVERY * 2).is_none(), "hidden, watcher off: no wake asked for");
        assert!(app.gallery.thumbs.is_empty(), "leaving the gallery releases every thumbnail");
        assert!(!app.gallery.has_pending_thumbs(), "and forgets the decode queued on the way out");

        // Further hidden ticks (and a direct make_thumbs) queue nothing and walk nothing.
        assert!(app.tick_gallery(t0 + gallery::SCAN_EVERY * 3).is_none());
        app.make_thumbs();
        assert!(app.gallery.thumbs.is_empty() && !app.gallery.has_pending_thumbs(), "nothing decodes while hidden");
        assert_eq!(app.gallery.scan_count, 2, "the folder was not walked while away either");

        // Back on screen inside the scan interval since the last walk: only the forced
        // return look can walk, and the entries come back unchanged - yet both
        // released thumbnails are rebuilt by the background path.
        app.mode = Mode::Image;
        app.drawer_open = true;
        let back = t0 + gallery::SCAN_EVERY + std::time::Duration::from_millis(500);
        app.tick_gallery(back);
        assert_eq!(app.gallery.scan_count, 3, "the return walks the folder at once");
        assert_eq!(app.gallery.entries.len(), 2, "unchanged while away: no rescan change to rebuild from");
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.gallery.thumbs.len() < 2 && Instant::now() < deadline {
            app.tick_gallery(back);
            if app.gallery.thumbs.len() < 2 {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        assert!(app.gallery.thumbs.contains_key(&pic1) && app.gallery.thumbs.contains_key(&pic2), "both thumbnails rebuilt after the return");
        let image = app.gallery.thumbs.get(&pic1).expect("the rebuilt thumbnail landed");
        assert_eq!(image.wait().ok(), Some([24, 16]), "rebuilt at thumbnail size, not full size");
        assert!(!app.gallery.has_pending_thumbs());
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_change_after_a_release_still_invalidates_the_old_thumbnails() {
        // #399 + #398 together: put the window away (thumbnails released), point the
        // gallery at another folder while away, come back - only the new folder's
        // thumbnail lands, the old folder's decoded work is generation-stale.
        let (mut app, _rx, dir) = gallery_app("release-folder", false, false);
        let old_pic = dir.join("old.png");
        write_png(&old_pic);
        app.images = Some(rune::ImageCache::new(std::sync::Arc::new(|| {})));
        app.mode = Mode::Image;
        app.drawer_open = true;
        let t0 = Instant::now();
        app.tick_gallery(t0);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !app.gallery.thumbs.contains_key(&old_pic) && Instant::now() < deadline {
            app.tick_gallery(t0);
            if !app.gallery.thumbs.contains_key(&old_pic) {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        assert!(app.gallery.thumbs.contains_key(&old_pic), "the old thumbnail landed while visible");

        app.window_active = false;
        assert!(app.tick_gallery(t0 + gallery::SCAN_EVERY).is_none(), "window away: no look scheduled");
        assert!(app.gallery.thumbs.is_empty(), "the window going away releases the thumbnails");
        assert!(!app.gallery.has_pending_thumbs());

        let dir2 = std::env::temp_dir().join(format!("tronic-app-gallery-release-folder2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir2);
        std::fs::create_dir_all(&dir2).unwrap();
        let new_pic = dir2.join("new.png");
        write_png(&new_pic);
        app.gallery.set_dir(dir2.clone());

        app.window_active = true;
        let back = t0 + gallery::SCAN_EVERY * 2;
        app.tick_gallery(back);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !app.gallery.thumbs.contains_key(&new_pic) && Instant::now() < deadline {
            app.tick_gallery(back);
            if !app.gallery.thumbs.contains_key(&new_pic) {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        assert!(app.gallery.thumbs.contains_key(&new_pic), "the new folder's thumbnail landed after the return");
        assert!(!app.gallery.thumbs.contains_key(&old_pic), "no thumbnail of the old folder survives the change");
        assert_eq!(app.gallery.entries.len(), 1);
        assert_eq!(app.gallery.entries[0].path, new_pic);
        assert!(!app.gallery.has_pending_thumbs());
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn a_picture_dropped_in_the_watched_folder_prints_by_itself_once_it_has_settled() {
        let (mut app, mut rx, dir) = gallery_app("auto", true, true);
        write_png(&dir.join("old.png"));
        let t0 = Instant::now();
        app.tick_gallery(t0);
        write_png(&dir.join("new.png"));
        app.tick_gallery(t0 + gallery::SCAN_EVERY);
        assert!(rx.try_recv().is_err(), "first sight: not printed yet, it may still be copying");
        app.tick_gallery(t0 + gallery::SCAN_EVERY * 2);
        let Ok(Cmd::Print(job)) = rx.try_recv() else { panic!("the new picture was not printed") };
        assert!(job.len() > 4);
        assert_eq!(app.gallery.auto_printed, 1);
        assert_eq!(app.source.as_ref().map(|s| s.name.as_str()), Some("new.png"));
        assert_eq!(app.mode, Mode::Image);
        assert!(rx.try_recv().is_err(), "and the old one never printed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_already_in_a_sub_folder_never_prints_but_a_new_nested_one_does() {
        let (mut app, mut rx, dir) = gallery_app("nested-auto", true, true);
        let sub = dir.join("holidays");
        std::fs::create_dir_all(&sub).unwrap();
        write_png(&sub.join("old.png"));
        let t0 = Instant::now();
        app.tick_gallery(t0);
        assert!(app.gallery.entries.iter().any(|e| e.path == sub.join("old.png")), "the nested picture already there is listed");
        assert!(rx.try_recv().is_err(), "and is not printed: the first look only takes note");
        write_png(&sub.join("new.png"));
        app.tick_gallery(t0 + gallery::SCAN_EVERY);
        assert!(rx.try_recv().is_err(), "first sight of the new nested picture: it may still be copying");
        app.tick_gallery(t0 + gallery::SCAN_EVERY * 2);
        let Ok(Cmd::Print(job)) = rx.try_recv() else { panic!("the new nested picture was not printed") };
        assert!(job.len() > 4);
        assert_eq!(app.gallery.auto_printed, 1);
        assert_eq!(app.source.as_ref().map(|s| s.name.as_str()), Some("new.png"));
        assert!(rx.try_recv().is_err(), "and the old nested one never printed");
        // A nested picture picked by hand previews like a top-level one.
        app.pick_from_gallery(sub.join("old.png"));
        assert_eq!(app.gallery.selected.as_deref(), Some(sub.join("old.png").as_path()));
        assert_eq!(app.source.as_ref().map(|s| s.name.as_str()), Some("old.png"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn arrivals_wait_for_a_free_connected_printer_and_never_print_with_the_watcher_off() {
        let (mut app, mut rx, dir) = gallery_app("wait", true, false);
        let t0 = Instant::now();
        app.tick_gallery(t0);
        write_png(&dir.join("a.png"));
        app.tick_gallery(t0 + gallery::SCAN_EVERY);
        app.tick_gallery(t0 + gallery::SCAN_EVERY * 2);
        assert_eq!(app.gallery.queue.len(), 1, "queued while the printer is offline");
        assert!(rx.try_recv().is_err());
        app.link = Link::Online("p".into());
        app.printing = Printing::Sending;
        app.tick_gallery(t0 + gallery::SCAN_EVERY * 3);
        assert!(rx.try_recv().is_err(), "and while it is busy");
        app.printing = Printing::Idle;
        app.tick_gallery(t0 + gallery::SCAN_EVERY * 4);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))));
        assert!(app.gallery.queue.is_empty());

        let (mut quiet, mut rx2, dir2) = gallery_app("quiet", false, true);
        // Watcher off, but the gallery is on screen: the folder is still listed, never printed.
        quiet.mode = Mode::Image;
        quiet.drawer_open = true;
        quiet.tick_gallery(t0);
        write_png(&dir2.join("b.png"));
        quiet.tick_gallery(t0 + gallery::SCAN_EVERY);
        quiet.tick_gallery(t0 + gallery::SCAN_EVERY * 2);
        assert!(rx2.try_recv().is_err(), "the watcher is off: the folder is left alone");
        assert_eq!(quiet.gallery.entries.len(), 1, "but the gallery still lists it");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn switching_the_watcher_off_forgets_what_was_waiting() {
        let _settings_guard = settings::SETTINGS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (mut app, _rx, dir) = gallery_app("off", true, false);
        app.gallery.queue.push_back(dir.join("x.png"));
        app.gallery.auto_printed = 3;
        app.set_auto_print(false);
        assert!(app.gallery.queue.is_empty() && app.gallery.auto_printed == 0 && !app.gallery.auto);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_gallery_folder_is_not_walked_while_off_screen_with_the_watcher_off() {
        let (mut app, _rx, dir) = gallery_app("idle-scan", false, true);
        // toggle_drawer now persists; with the watcher off nothing here prints, so review
        // mode can stay on and keep the real settings.txt untouched.
        app.review_mode = true;
        write_png(&dir.join("old.png"));
        let t0 = Instant::now();
        app.mode = Mode::Image;
        app.drawer_open = true;
        assert_eq!(app.tick_gallery(t0), Some(gallery::SCAN_EVERY), "on screen: the tick keeps its schedule");
        assert_eq!(app.gallery.scan_count, 1);
        assert_eq!(app.gallery.entries.len(), 1);
        assert_eq!(app.tick_gallery(t0 + gallery::SCAN_EVERY), Some(gallery::SCAN_EVERY));
        assert_eq!(app.gallery.scan_count, 2, "still on screen: walked again at the interval");

        // Away from the gallery, watcher off: no walk, and no wake-up asked for. The ticks
        // stay inside the interval since the last walk (t0 + 2 s, SCAN_EVERY after t0) on
        // purpose, so the return below can only rescan because coming back forces it: the
        // last of them is at t0 + 3.9 s, still inside that interval.
        app.mode = Mode::Text;
        app.drawer_open = false;
        write_png(&dir.join("new.png"));
        let ms = |n: u64| t0 + std::time::Duration::from_millis(n);
        assert!(app.tick_gallery(ms(2_500)).is_none(), "off screen: nothing schedules a look");
        assert!(app.tick_gallery(ms(3_000)).is_none());
        assert_eq!(app.gallery.scan_count, 2, "the folder was not walked while away");
        assert_eq!(app.gallery.entries.len(), 1, "what arrived meanwhile is not listed yet");

        // On screen again but the window put away: still no walk.
        app.mode = Mode::Image;
        app.drawer_open = true;
        app.window_active = false;
        assert!(app.tick_gallery(ms(3_500)).is_none(), "window away: no look either");
        assert_eq!(app.gallery.scan_count, 2);

        // Coming back (window active, tab and drawer as the user drives them) rescans at
        // once — 3.9 s is inside the interval since the walk at 2 s, so only the forced
        // return look can explain the new picture showing up now.
        app.window_active = true;
        app.mode = Mode::Text;
        app.drawer_open = false;
        app.switch_mode(Mode::Image);
        app.toggle_drawer();
        assert_eq!(app.tick_gallery(ms(3_900)), Some(gallery::SCAN_EVERY));
        assert_eq!(app.gallery.scan_count, 3, "the return to the gallery walks the folder");
        assert_eq!(app.gallery.entries.len(), 2, "and the picture dropped meanwhile is listed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_watcher_keeps_scanning_off_screen_and_prints_a_new_nested_picture_exactly_once() {
        let (mut app, mut rx, dir) = gallery_app("watch-sched", true, true);
        let sub = dir.join("holidays");
        std::fs::create_dir_all(&sub).unwrap();
        write_png(&sub.join("old.png"));
        let t0 = Instant::now();
        // Text tab, drawer shut (the gallery_app defaults): the watcher still walks.
        assert_eq!(app.mode, Mode::Text);
        assert!(!app.drawer_open);
        assert_eq!(app.tick_gallery(t0), Some(gallery::SCAN_EVERY), "watching: the tick keeps its schedule off screen");
        assert_eq!(app.gallery.scan_count, 1);
        assert!(rx.try_recv().is_err(), "the first look only notes the nested picture already there");
        write_png(&sub.join("new.png"));
        assert_eq!(app.tick_gallery(t0 + gallery::SCAN_EVERY), Some(gallery::SCAN_EVERY));
        assert!(rx.try_recv().is_err(), "first sight: still being copied");
        app.tick_gallery(t0 + gallery::SCAN_EVERY * 2);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))), "settled: the new nested picture prints");
        assert_eq!(app.gallery.auto_printed, 1);
        app.tick_gallery(t0 + gallery::SCAN_EVERY * 3);
        assert!(rx.try_recv().is_err(), "and never twice");
        assert_eq!(app.gallery.auto_printed, 1);
        assert_eq!(app.gallery.scan_count, 4, "every interval walked the folder, off screen included");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn returning_to_the_gallery_never_auto_prints_what_was_already_there() {
        // set_auto_print(true) below persists autoprint=on; the guard puts the real
        // settings.txt back on drop (review mode cannot be used: it disarms the watcher).
        let _guard = SettingsGuard::new();
        let (mut app, mut rx, dir) = gallery_app("return-prime", false, true);
        // toggle_drawer now persists, so it runs in review mode below; the watcher itself
        // must arm and print through the test channel, so review mode is off around it
        // (set_auto_print refuses to arm the watcher in review mode).
        app.review_mode = true;
        write_png(&dir.join("old.png"));
        let t0 = Instant::now();
        // Watcher off and gallery off screen: the folder has never been looked at, so the
        // watcher below starts unprimed with a picture already in it.
        assert!(app.tick_gallery(t0).is_none());
        assert_eq!(app.gallery.scan_count, 0);
        app.review_mode = false;
        app.set_auto_print(true);
        app.switch_mode(Mode::Image);
        app.review_mode = true;
        app.toggle_drawer();
        app.review_mode = false;
        app.tick_gallery(t0 + gallery::SCAN_EVERY);
        assert_eq!(app.gallery.entries.len(), 1, "the return look lists what was there");
        assert!(rx.try_recv().is_err(), "but prints none of it: that look only takes note");
        assert!(app.gallery.queue.is_empty() && app.gallery.auto_printed == 0);
        app.tick_gallery(t0 + gallery::SCAN_EVERY * 2);
        assert!(rx.try_recv().is_err(), "settled or not, yesterday's picture never prints");
        // A picture dropped only now is a real arrival and still prints, once.
        write_png(&dir.join("new.png"));
        app.tick_gallery(t0 + gallery::SCAN_EVERY * 3);
        assert!(rx.try_recv().is_err(), "first sight");
        app.tick_gallery(t0 + gallery::SCAN_EVERY * 4);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))), "the new one prints");
        assert_eq!(app.gallery.auto_printed, 1);
        assert!(rx.try_recv().is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_dropped_while_the_watcher_was_off_never_prints_when_it_is_switched_back_on() {
        // The load-bearing case for the watcher reset in `set_auto_print(true)`: here the
        // watcher IS primed (unlike the unprimed return above), so without the reset the
        // picture dropped while the watcher was off would look like a fresh arrival — first
        // sight, then settled — and print. Intended behaviour: it counts as pre-existing.
        // set_auto_print below persists autoprint; the guard restores the real settings.txt
        // on drop (review mode cannot be used: it disarms the watcher).
        let _guard = SettingsGuard::new();
        let (mut app, mut rx, dir) = gallery_app("reprime", true, true);
        write_png(&dir.join("old.png"));
        let t0 = Instant::now();
        app.mode = Mode::Image;
        app.drawer_open = true;
        app.tick_gallery(t0);
        assert_eq!(app.gallery.scan_count, 1, "primed: the first look noted old.png");
        assert!(rx.try_recv().is_err());

        app.set_auto_print(false);
        app.mode = Mode::Text;
        app.drawer_open = false;
        write_png(&dir.join("while-off.png"));
        assert!(app.tick_gallery(t0 + gallery::SCAN_EVERY).is_none(), "watcher off, gallery away: no look at all");
        assert_eq!(app.gallery.scan_count, 1, "while-off.png has not been seen by anyone");

        app.set_auto_print(true);
        app.tick_gallery(t0 + gallery::SCAN_EVERY * 2);
        assert_eq!(app.gallery.entries.len(), 2, "the look back on lists it");
        assert!(rx.try_recv().is_err(), "but only takes note: it was already there");
        assert!(app.gallery.queue.is_empty() && app.gallery.auto_printed == 0);
        app.tick_gallery(t0 + gallery::SCAN_EVERY * 3);
        assert!(rx.try_recv().is_err(), "settled, still never printed: the reset is what marks it seen here");

        // Dropped only now, with the watcher on, it is a real arrival and prints once.
        write_png(&dir.join("fresh.png"));
        app.tick_gallery(t0 + gallery::SCAN_EVERY * 4);
        assert!(rx.try_recv().is_err(), "first sight");
        app.tick_gallery(t0 + gallery::SCAN_EVERY * 5);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))), "the fresh one prints");
        assert_eq!(app.gallery.auto_printed, 1);
        assert!(rx.try_recv().is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_put_away_window_keeps_the_gallery_folder_unwalked_until_it_is_back() {
        // `window_active` is written by the shell (`main::on_focus` -> `set_window_focused`);
        // here the test drives the field the way the focus callback does. Image tab and
        // drawer stay open the whole time: only the window going away stops the walks.
        let (mut app, _rx, dir) = gallery_app("window-away", false, true);
        write_png(&dir.join("old.png"));
        let t0 = Instant::now();
        app.mode = Mode::Image;
        app.drawer_open = true;
        assert_eq!(app.tick_gallery(t0), Some(gallery::SCAN_EVERY));
        assert_eq!(app.gallery.scan_count, 1);
        write_png(&dir.join("new.png"));
        app.window_active = false;
        assert!(app.tick_gallery(t0 + gallery::SCAN_EVERY).is_none(), "window away: no look scheduled");
        assert!(app.tick_gallery(t0 + gallery::SCAN_EVERY * 2).is_none());
        assert_eq!(app.gallery.scan_count, 1, "the folder was not walked while the window was away");
        assert_eq!(app.gallery.entries.len(), 1, "nor listed what arrived meanwhile");
        // Back inside the interval since the last walk (t0 + 1.5 s < SCAN_EVERY after t0):
        // only the forced return look can explain the scan and the new listing.
        app.window_active = true;
        let back = t0 + gallery::SCAN_EVERY - std::time::Duration::from_millis(500);
        assert_eq!(app.tick_gallery(back), Some(gallery::SCAN_EVERY));
        assert_eq!(app.gallery.scan_count, 2, "the window coming back rescans at once");
        assert_eq!(app.gallery.entries.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_dropped_picture_is_shown_ready_to_print_never_printed_by_itself() {
        let (mut app, mut rx, dir) = gallery_app("drop", false, false);
        let pic = dir.join("dropped.png");
        write_png(&pic);
        app.drop_files(&[dir.join("notes.txt"), pic.clone()]);
        assert_eq!(app.mode, Mode::Image);
        assert_eq!(app.source.as_ref().map(|s| s.name.as_str()), Some("dropped.png"));
        assert!(rx.try_recv().is_err(), "a drop only shows the picture");

        app.drop_files(&[dir.join("only.txt")]);
        assert!(app.error.as_deref().is_some_and(|e| e.contains("not a picture")));

        app.link = Link::Online("p".into());
        app.drop_files(&[pic]);
        assert!(rx.try_recv().is_err(), "even connected, a drop waits for Print");
        assert_eq!(app.source.as_ref().map(|s| s.name.as_str()), Some("dropped.png"));
        assert!(app.status.contains("Print"), "the status says what to do next: {}", app.status);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn flames_burn_while_printing_then_give_way_to_smoke_that_clears() {
        let mut app = App { fx_on: true, printing: Printing::Running { progress: 0.5 }, clock: 10.0, ..App::default() };
        assert!(app.flame() > 0.5 && app.smoke() > 0.0 && app.smoke() < 0.5, "printing: flames and a light haze");
        app.printing = Printing::Done { at: 10.0 };
        app.clock = 10.5;
        assert!(app.flame() > 0.0 && app.smoke() > 0.4, "just finished: the flames are dying and smoke is rising");
        app.clock = 12.0;
        assert_eq!(app.flame(), 0.0);
        assert!(app.smoke() > 0.7, "later: no flames, only smoke");
        app.clock = 15.5;
        assert!(app.smoke() > 0.0 && app.smoke() < 0.15, "the smoke is nearly gone");
        app.clock = 16.5;
        assert_eq!(app.smoke(), 0.0);
        app.composed = Ok(Bitmap::blank(5));
        assert_eq!(app.tick_interval(), Some(FRAME_FLOAT), "and only the ambient tick remains (aurora/bob, with a ticket on the paper)");
        app.fx_on = false;
        app.clock = 11.5;
        assert_eq!(app.smoke(), 0.0, "no effects, no smoke");
    }

    #[test]
    fn moving_a_slider_does_not_rescale_the_picture_again() {
        let mut app = App::default();
        app.source = Some(render::Source::from_image("t", image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(64, 48, image::Rgba([90, 90, 90, 255])))));
        app.mode = Mode::Image;
        app.refresh();
        let first = app.prepared.as_ref().map(|(_, _, _, _, p)| p.identity());
        assert!(first.is_some());
        app.pic_opts.brightness = 0.4;
        app.pic_opts.contrast = -0.3;
        app.refresh();
        assert_eq!(app.prepared.as_ref().map(|(_, _, _, _, p)| p.identity()), first, "same scaled picture: only the tone changed");
        app.pic_opts.rotate = 1;
        app.refresh();
        assert_ne!(app.prepared.as_ref().map(|(_, _, _, _, p)| p.identity()), first, "a rotation needs a new one");
    }

    #[test]
    fn pasting_a_png_shows_it_on_the_image_tab_and_draws_a_picture() {
        let img = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(64, 48, image::Rgba([30, 60, 90, 255])));
        let png = png_bytes(&img);
        let mut app = App::default();
        app.paste_picture(&png);
        let source = app.source.as_ref().expect("the pasted picture is kept");
        assert_eq!(source.name, "Clipboard");
        assert_eq!(app.mode, Mode::Image);
        assert_eq!(app.error, None);
        let bitmap = app.compose().expect("a picture draws");
        assert_eq!(bitmap.width, protocol::WIDTH_DOTS);
        assert!(bitmap.height > 0);
    }

    #[test]
    fn a_bad_paste_reports_an_error_and_keeps_the_old_picture() {
        let old = render::Source::from_image("old", image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(64, 48, image::Rgba([255, 255, 255, 255]))));
        let id = old.id;
        let mut app = App { source: Some(old), ..App::default() };
        app.paste_picture(b"not a png at all");
        assert!(app.error.is_some(), "the failure is shown");
        assert_eq!(app.source.as_ref().map(|s| s.id), Some(id), "the earlier picture is untouched");
        assert_eq!(app.mode, Mode::Text, "and we stay on the same tab");
    }

    /// A white sheet dithers to no ink, so any ink in the bitmap comes from the pictogram.
    fn blank_picture() -> render::Source {
        render::Source::from_image("t", image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(64, 48, image::Rgba([255, 255, 255, 255]))))
    }

    #[test]
    fn a_pictogram_lands_on_a_pocket_picture_in_both_compose_and_refresh() {
        let mut plain = App { mode: Mode::Image, source: Some(blank_picture()), ..App::default() };
        let composed_plain = plain.compose().expect("a picture draws");
        plain.refresh();
        let refreshed_plain = plain.composed.clone().expect("a picture draws");
        let mut marked = App { mode: Mode::Image, source: Some(blank_picture()), ..App::default() };
        marked.add_icon("star-fill");
        assert_ne!(marked.compose().expect("a picture draws"), composed_plain, "compose carries the pictogram");
        marked.refresh();
        assert_ne!(marked.composed.expect("a picture draws"), refreshed_plain, "refresh and print carry it too");
    }

    #[test]
    fn a_label_picture_still_takes_no_pictogram() {
        let label = || App { mode: Mode::Image, preferred_kind: Some(protocol::Kind::Label), source: Some(blank_picture()), ..App::default() };
        let mut plain = label();
        let composed_plain = plain.compose().expect("a label draws");
        plain.refresh();
        let refreshed_plain = plain.composed.clone().expect("a label draws");
        let mut marked = label();
        marked.add_icon("star-fill");
        assert_eq!(marked.compose().expect("a label draws"), composed_plain, "compose ignores the pictogram");
        marked.refresh();
        assert_eq!(marked.composed.expect("a label draws"), refreshed_plain, "and so does refresh");
    }

    #[test]
    fn the_label_cache_keeps_the_scaled_picture_between_identical_crops() {
        // 300×120, left half black, right half white: moving the 30:14 window selects other pixels.
        let mut rgba = image::RgbaImage::from_pixel(300, 120, image::Rgba([255, 255, 255, 255]));
        for y in 0..120 {
            for x in 0..150 {
                rgba.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
            }
        }
        let mut app = App::default();
        app.preferred_kind = Some(protocol::Kind::Label);
        app.mode = Mode::Image;
        app.pic_opts.crop = Some(render::Crop::centered(30.0 / 14.0));
        app.source = Some(render::Source::from_image("t", image::DynamicImage::ImageRgba8(rgba)));
        let cached = |app: &App| app.label_prepared.as_ref().map(|(_, _, _, _, _, p)| p.identity());
        let first = app.compose_image().expect("a label draws");
        let scaled = cached(&app);
        assert!(scaled.is_some(), "the scaled label is kept");
        let second = app.compose_image().expect("a label draws");
        assert_eq!(first, second, "the same crop gives the same label");
        assert_eq!(cached(&app), scaled, "and does not rescale again");
        // Brightness and contrast are cheap: they must not throw the scaled label away.
        app.pic_opts.brightness = 0.3;
        app.pic_opts.contrast = -0.2;
        app.compose_image().expect("a label draws");
        assert_eq!(cached(&app), scaled, "only the tone changed");
        // A moved window is another scale, and another part of the picture.
        app.pic_opts.crop = Some(render::Crop { aspect: 30.0 / 14.0, x: 0.1, y: 0.5 });
        let moved = app.compose_image().expect("a label draws");
        assert_ne!(cached(&app), scaled, "a moved window needs a new scale");
        assert_ne!(moved, first, "and selects other pixels");
    }

    #[test]
    fn a_short_press_on_a_thumbnail_picks_it_and_a_pull_onto_the_preview_shows_it() {
        let (mut app, mut rx, dir) = gallery_app("dnd", false, true);
        let pic = dir.join("dog.png");
        write_png(&pic);

        app.drag_start(pic.clone());
        app.drag_move(1.0, 2.0);
        app.drag_end(false);
        assert_eq!(app.gallery.selected.as_deref(), Some(pic.as_path()), "a click picks it");
        assert!(rx.try_recv().is_err(), "and does not print");

        app.drag_start(pic.clone());
        app.drag_move(120.0, 40.0);
        app.over_stage = false;
        app.drag_end(false);
        assert!(rx.try_recv().is_err(), "let go away from the printer: nothing happens");

        app.drag_start(pic.clone());
        app.drag_move(300.0, 10.0);
        app.over_stage = true;
        app.drag_end(true);
        assert!(rx.try_recv().is_err(), "a cancelled drag (Escape) prints nothing");

        app.drag_start(pic.clone());
        app.drag_move(300.0, 10.0);
        app.over_stage = true;
        app.drag_end(false);
        assert!(rx.try_recv().is_err(), "let go over the printer: it is shown, not printed");
        assert_eq!(app.source.as_ref().map(|s| s.name.as_str()), Some("dog.png"));
        assert!(app.status.contains("Print"), "the status says what to do next: {}", app.status);
        assert!(app.drag.is_none() && !app.over_stage && app.pointer.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn printing_repeats_the_job_for_each_copy() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App { cmd: Some(tx), link: Link::Online("p".into()), copies: 3, ..App::default() };
        app.text = TextEdit::new("hi");
        app.refresh();
        app.print();
        let Some(Cmd::Print(job)) = rx.try_recv().ok() else { panic!("no job sent") };
        let activations = job.iter().filter(|c| c.as_slice() == [0x10, 0xFF, 0xF1, 0x03]).count();
        assert_eq!(activations, 3);
        assert!(app.printing.is_busy());
    }

    #[test]
    fn cropped_preview_keeps_clickable_regions() {
        let mut app = App::default();
        app.text = TextEdit::new("line\n".repeat(400));
        app.refresh();
        println!("CROPTEST height={} cropped={} crop={} regions={}", app.composed.as_ref().unwrap().height, app.preview_cropped, app.preview_crop, app.regions.len());
        assert!(app.preview_cropped, "long ticket is cropped for the preview");
        assert!(!app.regions.is_empty(), "cropped tail still has in-place regions");
        for r in &app.regions {
            assert!(r.y1 <= 8000, "region outside the visible tail: {r:?}");
        }
    }

    #[test]
    fn preview_raster_capped_leaves_a_short_raster_untouched() {
        // Below the cap the raster is handed over as made: normal tickets preview
        // dot-for-dot exactly as before.
        let rgba: Vec<u8> = (0..4 * 3 * 4).map(|i| (i * 7 % 256) as u8).collect();
        let (w, h, out) = preview_raster_capped(4, 3, rgba.clone());
        assert_eq!((w, h), (4, 3));
        assert_eq!(out, rgba);
    }

    #[test]
    fn preview_raster_capped_bounds_a_tall_raster_by_block_averaging() {
        // 6 x 9000 at a 4096-row cap: factor 3 by height, so 2 x 3000 out. Channel 0
        // counts down the rows and channel 1 across, so the first block (rows and
        // columns 0, 1, 2) averages to 1 in both.
        let (w, h) = (6usize, 9000usize);
        let mut rgba = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                rgba.extend_from_slice(&[(y % 256) as u8, x as u8, 7, 255]);
            }
        }
        let (out_w, out_h, out) = preview_raster_capped(w as u32, h as u32, rgba);
        assert_eq!((out_w, out_h), (2, 3000));
        assert!(out_h <= MAX_PREVIEW_RASTER_ROWS);
        assert_eq!(out.len(), 2 * 3000 * 4);
        assert_eq!(&out[..4], &[1, 1, 7, 255], "the first 3x3 block is averaged, not sampled");
    }

    #[test]
    fn a_very_tall_ticket_previews_at_a_bounded_raster_size() {
        // The 400-line ticket crops to the 8000-row tail, whose 464 x 8012 raster used
        // to retain about 19.8 MB of mip chain. Capped at 4096 rows (factor 2 here) the
        // retained top level is 232 x 4006 x 4 bytes; the stage element restores the
        // displayed size from the aspect ratio, and the print still reads `composed`.
        let mut app = App { images: Some(ImageCache::new(std::sync::Arc::new(|| {}))), ..App::default() };
        app.text = TextEdit::new("line\n".repeat(400));
        app.refresh();
        let composed_top = render::preview_height(app.composed.as_ref().unwrap());
        assert!(composed_top > MAX_PREVIEW_ROWS, "the fixture ticket really is extreme");
        let image = app.preview.as_ref().expect("a preview picture");
        let size = image.wait().expect("the preview decodes");
        assert_eq!(size, [232, 4006], "8012 rows capped by a factor of 2, width halved to match");
        let top_bytes = size[0] as usize * size[1] as usize * 4;
        assert!(top_bytes <= 4_000_000, "retained top level {top_bytes} bytes was 14.9 MB uncapped");
    }

    #[test]
    fn a_short_ticket_previews_at_full_raster_width() {
        let mut app = App { images: Some(ImageCache::new(std::sync::Arc::new(|| {}))), ..App::default() };
        app.text = TextEdit::new("hi");
        app.refresh();
        let expected_h = render::preview_height(app.composed.as_ref().unwrap()) as u32;
        let image = app.preview.as_ref().expect("a preview picture");
        assert_eq!(
            image.wait().ok(),
            Some([render::PREVIEW_WIDTH as u32, expected_h]),
            "a normal ticket keeps its dot-for-dot raster"
        );
    }

    #[test]
    fn scan_printers_sends_a_scan_without_dropping_the_link() {
        let (mut app, mut rx) = online_app();
        app.scan_printers();
        assert!(matches!(rx.try_recv(), Ok(Cmd::Scan)), "a scan is asked for");
        assert!(rx.try_recv().is_err(), "nothing else is sent");
        assert!(matches!(app.link, Link::Online(_)), "the current link stays up");
        assert!(app.scanning, "a scan is running");
    }

    #[test]
    fn a_discovered_list_ends_the_scan() {
        let mut app = App { scanning: true, ..App::default() };
        app.apply(Event::Discovered(Vec::new()));
        assert!(!app.scanning, "the scan is over");
        app.scanning = true;
        app.apply(Event::Error("scan failed".into()));
        assert!(!app.scanning, "an error ends the scan too");
    }

    #[test]
    fn each_theme_keeps_its_own_body_and_nothing_rides_along() {
        let mut app = App::default();
        app.set_theme(Theme::Receipt);
        app.text.replace_text("Coffee 2.50\nCroissant 1.80");
        app.refresh();
        app.set_theme(Theme::Wanted);
        assert_eq!(
            app.text.display().0,
            Theme::Wanted.sample(),
            "Wanted shows its own example, not the receipt's list"
        );
        app.set_theme(Theme::Receipt);
        assert_eq!(
            app.text.display().0,
            "Coffee 2.50\nCroissant 1.80",
            "the receipt keeps what was written on it"
        );
        app.set_theme(Theme::Plain);
        assert_eq!(app.text.display().0, "", "Plain's body is its sample");
    }

    #[test]
    fn reset_writing_closes_the_box_clears_the_form_and_restores_the_sample() {
        let mut app = App::default();
        app.set_theme(Theme::Receipt);
        app.edit_for("store").replace_text("MY SHOP");
        app.text.replace_text("Coffee 2.50");
        app.edit_region("body");
        assert_eq!(app.editing.as_deref(), Some("body"), "a box is open");
        app.reset_writing();
        assert!(app.editing.is_none(), "the open box is closed");
        assert!(app.theme_edits.is_empty(), "every field's box is cleared");
        assert!(
            app.theme_bodies.get(Theme::Receipt.id()).is_none(),
            "nothing is left on this theme"
        );
        assert_eq!(
            app.text.display().0,
            Theme::Receipt.sample(),
            "the body is the theme's example again"
        );
        assert!(app.dirty, "the reset asks for a redraw");
    }

    /// Compose a Plain ticket with a fixed body and the given text settings. No printer is
    /// connected and `space_after` stays at zero, so `composed` is exactly the text bitmap — the
    /// same one the print path sends (see `refresh`, which reads it from the themed drawing).
    fn plain_ticket(body: &str, opts: TextOpts) -> Bitmap {
        let mut app = App::default();
        app.text = TextEdit::new(body);
        app.text_opts = opts;
        app.refresh();
        app.composed.expect("a Plain ticket composes")
    }

    #[test]
    fn text_options_change_the_composed_ticket() {
        const BODY: &str = "Hello, ticket!";
        let base = TextOpts::default(); // px 32, Sans, Left, invert false
        let baseline = plain_ticket(BODY, base);

        // px 32 -> 48 grows the glyphs, so the composed ticket is taller.
        let big = plain_ticket(BODY, TextOpts { px: 48.0, ..base });
        assert!(big.height > baseline.height, "px 48 makes the ticket taller than px 32 ({} > {})", big.height, baseline.height);

        // Sans -> Mono redraws the same words with different pixels.
        let mono = plain_ticket(BODY, TextOpts { font: FontChoice::Mono, ..base });
        assert_ne!(mono.data, baseline.data, "a different font draws a different bitmap");

        // invert swaps ink and paper: every used pixel is complemented, in both halves.
        let inverted = plain_ticket(BODY, TextOpts { invert: true, ..base });
        assert_eq!((inverted.width, inverted.height), (baseline.width, baseline.height));
        for y in 0..baseline.height {
            for x in 0..baseline.width {
                assert_eq!(inverted.get(x, y), !baseline.get(x, y), "invert swaps pixel ({x},{y})");
            }
        }
        let dark = |b: &Bitmap| b.data.iter().map(|byte| byte.count_ones() as usize).sum::<usize>();
        let dark_above_half = |b: &Bitmap| {
            let half = b.height / 2;
            (0..half).flat_map(|y| (0..b.width).map(move |x| (x, y))).filter(|&(x, y)| b.get(x, y)).count()
        };
        let dark_below_half = |b: &Bitmap| {
            let half = b.height / 2;
            (half..b.height).flat_map(|y| (0..b.width).map(move |x| (x, y))).filter(|&(x, y)| b.get(x, y)).count()
        };
        assert!(dark(&inverted) > dark(&baseline), "invert darkens the paper, not just the letters");
        assert!(dark_above_half(&inverted) > dark_above_half(&baseline), "the top half is no longer mostly paper");
        assert!(dark_below_half(&inverted) > dark_below_half(&baseline), "and the bottom half gains ink too");

        // Left -> Center -> Right slides the ink rightwards, measured by its horizontal centroid.
        let centroid = |b: &Bitmap| {
            let (mut sx, mut n) = (0u128, 0u128);
            for y in 0..b.height {
                for x in 0..b.width {
                    if b.get(x, y) {
                        sx += x as u128;
                        n += 1;
                    }
                }
            }
            sx as f64 / n as f64
        };
        let center = plain_ticket(BODY, TextOpts { align: render::Align::Center, ..base });
        let right = plain_ticket(BODY, TextOpts { align: render::Align::Right, ..base });
        assert!(centroid(&baseline) < centroid(&center), "Center is right of Left");
        assert!(centroid(&center) < centroid(&right), "Right is right of Center");
    }

    #[test]
    fn each_theme_draws_its_own_body() {
        const BODY: &str = "Coffee 2.50\nCroissant 1.80\nTotal 4.30";
        let mut app = App::default();
        let mut seen: Vec<(Theme, Bitmap)> = Vec::new();
        for theme in [Theme::Plain, Theme::Receipt, Theme::Fine, Theme::Fridge] {
            app.theme = theme;
            app.text = TextEdit::new(BODY);
            app.refresh();
            let drawn = app.composed.clone().expect("each theme composes");
            for (other, before) in &seen {
                assert_ne!(&drawn, before, "{theme:?} and {other:?} must not draw the same ticket");
            }
            seen.push((theme, drawn));
        }
        // Switching back reproduces the first ticket byte-for-byte: nothing written or drawn on
        // one theme travelled into another.
        app.theme = Theme::Plain;
        app.text = TextEdit::new(BODY);
        app.refresh();
        assert_eq!(app.composed.as_ref().unwrap(), &seen[0].1, "Plain again is bit-identical");
    }

    #[test]
    fn reset_writing_restores_the_sample() {
        const EDITED: &str = "Nothing like the sample 99.99";
        let mut app = App::default();
        app.set_theme(Theme::Receipt);
        app.refresh();
        let baseline = app.composed.clone().expect("Receipt's untouched sample composes");

        app.text = TextEdit::new(EDITED);
        app.edit_for("store").replace_text("AN ALTERED SHOP");
        app.refresh();
        assert_ne!(app.composed.as_ref().unwrap(), &baseline, "editing the body and a field changes the ticket");

        app.reset_writing();
        app.refresh();
        assert_eq!(app.composed.as_ref().unwrap(), &baseline, "reset returns to the sample byte-for-byte");
    }

    #[test]
    fn space_after_adds_blank_rows() {
        let mut app = App::default();
        app.text = TextEdit::new("A short ticket");
        app.refresh();
        let before = app.composed.clone().expect("a real Plain ticket");

        let mm = 3u8;
        let added = mm as usize * render::DOTS_PER_MM;
        assert!(added > 0, "the test asks for some blank paper");
        app.space_after = mm;
        app.refresh();
        let after = app.composed.clone().expect("the ticket with blank paper below");

        assert_eq!(after.height, before.height + added, "exactly mm × DOTS_PER_MM rows are added");
        assert_eq!(after.width, before.width, "the width does not change");
        assert_eq!(&after.data[..before.data.len()], before.data.as_slice(), "the original ticket rows are untouched");
        assert!(after.data[before.data.len()..].iter().all(|b| *b == 0), "the appended rows are blank");
    }

    #[test]
    fn theme_switch_does_not_leak_a_pictogram_placement() {
        // "A label ticket never receives a placement" is covered by its own test above.
        const BODY: &str = "A note for the fridge";
        let mut app = App::default();
        app.text = TextEdit::new(BODY);
        let plain_bare = app.compose().unwrap();
        app.add_icon("star-fill");
        let plain_with = app.compose().unwrap();
        assert!(added_ink(&plain_bare, &plain_with, ICON_DEFAULT_X, ICON_DEFAULT_Y) > 0, "icon drawn on Plain");

        // The placement lives on the app, not on the theme: it survives a switch to Fine.
        app.set_theme(Theme::Fine);
        app.text = TextEdit::new(BODY);
        app.refresh();
        let fine_with = app.composed.clone().unwrap();
        assert_eq!(app.placements.len(), 1, "set_theme does not drop the placement");

        let mut fine_app = App::default();
        fine_app.theme = Theme::Fine;
        fine_app.text = TextEdit::new(BODY);
        fine_app.refresh();
        let fine_bare = fine_app.composed.unwrap();
        assert_ne!(&fine_with, &fine_bare, "the placement is still drawn on the new theme");
        let x = ICON_DEFAULT_X.clamp(0, fine_bare.width.saturating_sub(ICON_DOTS as usize) as i32);
        let y = ICON_DEFAULT_Y.min(fine_bare.height.saturating_sub(ICON_DOTS as usize) as i32);
        assert!(added_ink(&fine_bare, &fine_with, x, y) > 0, "icon ink lands in its box on Fine too");

        // And it is still there on the way back, byte for byte.
        app.set_theme(Theme::Plain);
        app.text = TextEdit::new(BODY);
        app.refresh();
        assert_eq!(app.placements.len(), 1, "and it survives the switch back");
        assert_eq!(app.composed.as_ref().unwrap(), &plain_with, "Plain is bit-identical with the icon");
    }

    #[test]
    fn switch_mode_closes_the_open_popover_only_when_the_mode_changes() {
        let mut app = App::default();
        app.active_popover = Some(Popover::ImageMore);
        app.switch_mode(Mode::Image);
        assert_eq!(app.mode, Mode::Image);
        assert_eq!(app.active_popover, None, "changing tab closes the popover");

        app.active_popover = Some(Popover::ImageMore);
        app.switch_mode(Mode::Image);
        assert_eq!(app.active_popover, Some(Popover::ImageMore), "pressing the lit tab leaves the popover alone");
    }

    #[test]
    fn toggle_zoom_actual_flips_and_asks_for_a_redraw() {
        let mut app = App::default();
        assert!(!app.zoom_actual, "actual size is off at startup");
        app.dirty = false;
        app.toggle_zoom_actual();
        assert!(app.zoom_actual);
        assert!(app.dirty, "the toggle touches");
        app.dirty = false;
        app.toggle_zoom_actual();
        assert!(!app.zoom_actual);
        assert!(app.dirty);
    }

    #[test]
    fn encode_preview_png_writes_a_png_of_the_composed_ticket() {
        let mut app = App::default();
        assert!(app.encode_preview_png().is_err(), "nothing composed yet, nothing to encode");
        app.text = TextEdit::new("hello");
        app.refresh();
        let png = app.encode_preview_png().expect("a composed ticket encodes");
        assert_eq!(&png[..4], &[0x89, b'P', b'N', b'G'], "the PNG signature");
        assert!(png.len() > 8, "the header is followed by chunks");
    }

    #[test]
    fn switch_to_target_themes_opens_the_drawer_on_the_first_label_theme() {
        let first_label = Theme::BUILTIN
            .into_iter()
            .find(|t| t.target() == render::Target::Label)
            .expect("a built-in label theme");
        let mut app = App::default();
        app.mode = Mode::Codes;
        app.drawer_open = false;
        app.active_popover = Some(Popover::Printers);
        app.dirty = false;
        app.switch_to_target_themes(true);
        assert_eq!(app.mode, Mode::Text);
        assert!(app.drawer_open);
        assert_eq!(app.active_popover, None);
        assert_eq!(app.theme, first_label);
        assert_eq!(app.theme.target(), render::Target::Label);
        assert!(app.dirty, "picking the theme touches, through set_theme");
    }

    #[test]
    fn switch_to_target_themes_false_opens_the_drawer_on_plain() {
        let mut app = App::default();
        app.set_theme(Theme::Receipt);
        app.mode = Mode::Image;
        app.drawer_open = false;
        app.active_popover = Some(Popover::App);
        app.switch_to_target_themes(false);
        assert_eq!(app.mode, Mode::Text);
        assert!(app.drawer_open);
        assert_eq!(app.active_popover, None);
        assert_eq!(app.theme, Theme::Plain);
    }

    #[test]
    fn collapse_and_expand_all_families_fold_and_unfold_every_family() {
        let mut app = App::default();
        // In-memory checks only: collapse/expand now persist, and this test must not write
        // the real settings.txt (review mode drops the write, the set still folds).
        app.review_mode = true;
        app.collapsed_families.clear(); // start unfolded, whatever the restored settings say
        assert!(app.collapsed_families.is_empty());
        app.dirty = false;
        app.collapse_all_families();
        let all: std::collections::BTreeSet<render::Family> = render::Family::ALL.into_iter().collect();
        assert_eq!(app.collapsed_families, all, "every family is folded");
        assert!(app.dirty, "collapsing touches");
        app.dirty = false;
        app.expand_all_families();
        assert!(app.collapsed_families.is_empty(), "every family is unfolded again");
        assert!(app.dirty, "expanding touches");
    }

    /// Captures the real `settings.txt` and puts it back on drop — even when an assertion
    /// panics — under the lock every settings-touching test shares, so parallel tests neither
    /// read this test's half-written file nor lose their own settings to it.
    struct SettingsGuard {
        _lock: std::sync::MutexGuard<'static, ()>,
        original: settings::Settings,
    }

    impl SettingsGuard {
        fn new() -> Self {
            let lock = settings::SETTINGS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            Self { _lock: lock, original: settings::load() }
        }

        /// Write `s` straight to the file, bypassing the review gate: a test setting up (or
        /// restoring) a known file must land even if a parallel test has armed the gate.
        fn write(&self, s: &settings::Settings) {
            if let Some(path) = settings::path() {
                settings::save_to(&path, s);
            }
        }
    }

    impl Drop for SettingsGuard {
        fn drop(&mut self) {
            self.write(&self.original);
        }
    }

    #[test]
    fn drawer_and_collapsed_families_round_trip_through_settings() {
        let guard = SettingsGuard::new();
        let mut app = App::default();
        app.review_mode = false;
        // A known starting file, whatever this machine's real settings hold today: close the
        // drawer and unfold everything through the methods themselves.
        app.drawer_open = false;
        app.collapsed_families.clear();
        app.close_drawer();
        app.expand_all_families();
        assert_eq!(settings::load().drawer_open, Some(false), "closing the drawer persists it");
        assert!(settings::load().collapsed_families.is_empty(), "expanding all persists an empty list");

        app.toggle_drawer();
        assert_eq!(settings::load().drawer_open, Some(true), "opening the drawer persists it");

        // Fold Retro before Shops: the file still lists Shops first (Family::ALL order), so
        // the on-disk order is stable whatever the user clicked first.
        app.toggle_family_collapse(render::Family::Retro);
        app.toggle_family_collapse(render::Family::Shop);
        assert_eq!(settings::load().collapsed_families, ["shops", "retro"], "folded families persist as slugs in ALL order");
        app.toggle_family_collapse(render::Family::Shop);
        assert_eq!(settings::load().collapsed_families, ["retro"], "unfolding one family persists the rest");

        app.collapse_all_families();
        assert_eq!(
            settings::load().collapsed_families,
            ["shops", "travel", "old-world", "papers", "forms", "retro", "labels", "my-themes"],
            "every family persists, in ALL order"
        );

        // A fresh App (the next run) restores both from the file.
        let restored = App::default();
        assert!(restored.drawer_open, "the drawer comes back open");
        let all: std::collections::BTreeSet<render::Family> = render::Family::ALL.into_iter().collect();
        assert_eq!(restored.collapsed_families, all, "every family comes back folded");

        app.expand_all_families();
        assert!(settings::load().collapsed_families.is_empty(), "expanding all persists an empty list");
        app.close_drawer();
        let restored = App::default();
        assert!(!restored.drawer_open, "the drawer comes back shut");
        assert!(restored.collapsed_families.is_empty(), "no family comes back folded");

        // Unknown (and duplicated) slugs in a hand-edited file are ignored on restore.
        let mut hand_edited = settings::load();
        hand_edited.drawer_open = Some(true);
        hand_edited.collapsed_families = vec!["shops".into(), "no-such-family".into(), "shops".into(), "retro".into()];
        guard.write(&hand_edited);
        let restored = App::default();
        assert!(restored.drawer_open, "the hand-edited drawer flag restores");
        let shops_retro: std::collections::BTreeSet<render::Family> = [render::Family::Shop, render::Family::Retro].into_iter().collect();
        assert_eq!(restored.collapsed_families, shops_retro, "only the known slugs fold, duplicates harmless");
    }

    #[test]
    fn drawer_and_family_changes_do_not_write_settings_in_review_mode() {
        let guard = SettingsGuard::new();
        let mut baseline = settings::load();
        baseline.drawer_open = Some(false);
        baseline.collapsed_families = vec!["shops".into()];
        guard.write(&baseline);

        let mut app = App::default();
        app.review_mode = true;
        app.drawer_open = false;
        app.collapsed_families.clear();
        app.toggle_drawer();
        app.close_drawer();
        app.toggle_drawer();
        app.toggle_family_collapse(render::Family::Retro);
        app.expand_all_families();
        app.toggle_family_collapse(render::Family::Shop);
        app.collapse_all_families();
        assert!(app.drawer_open, "review clicks still move the in-memory drawer");
        assert_eq!(app.collapsed_families.len(), render::Family::ALL.len(), "and fold every family in memory");

        let after = settings::load();
        assert_eq!(after.drawer_open, Some(false), "review mode left the drawer flag alone");
        assert_eq!(after.collapsed_families, ["shops"], "review mode left the folded families alone");
    }
