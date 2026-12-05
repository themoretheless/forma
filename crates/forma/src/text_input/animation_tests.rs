use super::*;
#[test]
fn ui_hit_and_keys_keep_extended_grapheme_clusters_atomic() {
    for cluster in ["e\u{301}", "👍🏽", "👨‍👩‍👧‍👦", "🇬🇪", "1\u{fe0f}\u{20e3}"]
    {
        let value = format!("A{cluster}B");
        let end = 1 + cluster.len();
        let mut editor = Editor::new(
            Input {
                value: value.clone(),
                bounds: [0., 0., 500., 30.],
                ..Input::default()
            },
            vec![],
        )
        .unwrap();
        for x in -10..500 {
            editor.hit(x as f32 * 0.5, 15., false);
            assert!(
                [0, 1, end, value.len()].contains(&editor.model.caret()),
                "hit split {cluster}"
            );
        }
        editor.model.set_selection(end, end).unwrap();
        assert!(editor.key("ArrowLeft", true, false));
        assert_eq!(editor.model.selected_text(), cluster);
        editor.key("Backspace", false, false);
        assert_eq!(editor.model.value(), "AB");
        editor.key("z", false, true);
        assert_eq!(editor.model.value(), value);
        editor.model.set_selection(1, 1).unwrap();
        editor.key("Delete", false, false);
        assert_eq!(editor.model.value(), "AB");
    }
}
#[test]
fn ui_insert_joined_cluster_and_partial_replacement_keep_fades_valid() {
    let mut editor = Editor::new(
        Input {
            value: "\u{301}R".into(),
            ..Input::default()
        },
        vec![],
    )
    .unwrap();
    editor.model.home(false);
    editor.insert("e");
    assert_eq!(editor.model.caret(), 3);
    editor.content(true);
    editor.model.set_selection(1, 3).unwrap();
    editor.insert("X");
    assert_eq!(editor.model.value(), "XR");
    assert_eq!(editor.model.caret(), 1);
    editor.content(true);
    editor.tick(100.);
    editor.content(true);
}
#[test]
fn readonly_blocks_existing_undo_history_without_discarding_it() {
    let mut e = Editor::new(
        Input {
            value: "seed".into(),
            ..Input::default()
        },
        vec![],
    )
    .unwrap();
    e.insert("!");
    let edited = e.model.value().to_owned();
    e.spec.read_only = true;
    e.key("z", false, true);
    e.key("y", false, true);
    e.insert("blocked");
    e.set_preedit("blocked");
    assert_eq!(e.model.value(), edited);
    assert!(e.preedit.is_empty());
    e.spec.read_only = false;
    e.key("z", false, true);
    assert_eq!(e.model.value(), "seed");
}
#[test]
fn command_deletion_targets_logical_line_edges_and_undo_is_atomic() {
    for forward in [false, true] {
        let mut e = Editor::new(
            Input {
                value: "one\r\ntwo three\r\nlast".into(),
                multiline: true,
                ..Input::default()
            },
            vec![],
        )
        .unwrap();
        e.model.set_selection(9, 9).unwrap();
        e.set_preedit("pending");
        assert!(e.key(if forward { "Delete" } else { "Backspace" }, false, true));
        assert!(e.preedit.is_empty());
        assert_eq!(
            e.model.value(),
            if forward {
                "one\r\ntwo \r\nlast"
            } else {
                "one\r\nthree\r\nlast"
            }
        );
        e.key("z", false, true);
        assert_eq!(e.model.value(), "one\r\ntwo three\r\nlast");
        assert_eq!(e.model.caret(), 9);
    }
}
#[test]
fn vertical_navigation_retains_desired_column_across_short_rows() {
    let mut e = Editor::new(
        Input {
            value: "abcdefgh\nx\nabcdefgh".into(),
            multiline: true,
            bounds: [0., 0., 300., 100.],
            ..Input::default()
        },
        vec![],
    )
    .unwrap();
    e.model.set_selection(7, 7).unwrap();
    e.key("ArrowDown", false, false);
    assert_eq!(e.model.caret(), 10);
    e.key("ArrowDown", false, false);
    assert_eq!(
        e.model.caret(),
        18,
        "return to original column after short row"
    );
    assert!(!e.key("Shift", true, false));
    e.key("ArrowUp", true, false);
    assert!(!e.key("Shift", true, false));
    e.key("ArrowUp", true, false);
    assert_eq!(e.model.caret(), 7);
    assert_eq!(e.model.anchor(), 18);
    e.key("ArrowRight", false, false);
    e.key("ArrowUp", false, false);
    e.key("ArrowUp", false, false);
    assert_eq!(
        e.model.caret(),
        7,
        "horizontal collapse resets desired column"
    );
    e.hit(0., 1., false);
    e.key("ArrowDown", false, false);
    e.key("ArrowDown", false, false);
    assert_eq!(e.model.caret(), 11, "pointer resets desired column");
    e.model.set_selection(7, 7).unwrap();
    e.preferred_x = None;
    e.key("ArrowDown", false, false);
    e.content(true);
    e.content(false);
    e.content(true);
    assert!(
        e.preferred_x.is_none(),
        "focus transition resets desired column"
    );
}
#[test]
fn multiline_crlf_and_lf_have_identical_visible_content_and_selection_geometry() {
    for selected in [false, true] {
        let mut crlf = Editor::new(
            Input {
                value: "first\r\nlast".into(),
                multiline: true,
                bounds: [0., 0., 200., 80.],
                ..Input::default()
            },
            vec![],
        )
        .unwrap();
        let mut lf = Editor::new(
            Input {
                value: "first\nlast".into(),
                multiline: true,
                bounds: [0., 0., 200., 80.],
                ..Input::default()
            },
            vec![],
        )
        .unwrap();
        crlf.reduced_motion(true);
        lf.reduced_motion(true);
        if selected {
            crlf.model.select_all();
            lf.model.select_all();
        }
        assert_eq!(crlf.content(true), lf.content(true), "selected={selected}");
        assert_eq!(crlf.caret_rect(), lf.caret_rect());
        assert_eq!(
            crlf.model.value(),
            "first\r\nlast",
            "render must preserve bytes"
        );
    }
}
#[test]
fn multiline_hit_and_vertical_keys_do_not_land_inside_crlf() {
    let mut e = Editor::new(
        Input {
            value: "first\r\nlast".into(),
            multiline: true,
            bounds: [0., 0., 500., 100.],
            ..Input::default()
        },
        vec![],
    )
    .unwrap();
    e.hit(1000., 1., false);
    assert_eq!(e.model.caret(), 5, "first row right edge");
    e.hit(1000., 30., false);
    assert_eq!(e.model.caret(), 11, "last row right edge");
    e.key("ArrowUp", false, false);
    assert_ne!(e.model.caret(), 6);
    e.hit(1000., 1., false);
    e.key("ArrowDown", true, false);
    assert_eq!(e.model.selected_text(), "\r\nlast");
    for row in [1., 30.] {
        for x in -10..1000 {
            e.hit(x as f32, row, false);
            assert_ne!(e.model.caret(), 6, "CRLF interior at x{x} row{row}");
        }
    }
}
#[test]
fn multiline_end_never_splits_crlf_and_shift_deletion_preserves_line_break() {
    let value = "e\u{301}\r\nnext";
    let mut e = Editor::new(
        Input {
            value: value.into(),
            multiline: true,
            ..Input::default()
        },
        vec![],
    )
    .unwrap();
    e.model.home(false);
    assert!(e.key("End", false, false));
    assert_eq!(e.model.caret(), "e\u{301}".len());
    e.model.home(false);
    assert!(e.key("End", true, false));
    assert_eq!(e.model.selected_text(), "e\u{301}");
    e.key("Backspace", false, false);
    assert_eq!(e.model.value(), "\r\nnext");
    e.key("z", false, true);
    assert_eq!(e.model.value(), value);
    e.model.set_selection(4, 4).unwrap(); // interior scalar boundary between CR and LF
    e.key("End", false, false);
    assert_eq!(e.model.caret(), 3);
    e.model.end(false);
    e.key("Home", false, false);
    assert_eq!(e.model.caret(), 5);
    e.key("End", false, false);
    assert_eq!(e.model.caret(), value.len());
}
#[test]
fn explicit_editor_keys_cancel_marked_text_without_recording_it_in_history() {
    let mut e = Editor::new(
        Input {
            value: "one two".into(),
            ..Input::default()
        },
        vec![],
    )
    .unwrap();
    e.insert("!");
    let committed = e.model.value().to_owned();
    e.set_preedit("未確定");
    assert!(!e.key("unknown", false, false));
    assert_eq!(e.preedit, "未確定");
    assert!(e.key("z", false, true));
    assert!(e.preedit.is_empty());
    assert_eq!(e.model.value(), "one two");
    assert!(e.key("z", true, true));
    assert_eq!(e.model.value(), committed);
    assert!(e.preedit.is_empty());
    for key in [
        "ArrowLeft",
        "ArrowRight",
        "Home",
        "End",
        "Backspace",
        "Delete",
    ] {
        e.set_preedit("未確定");
        assert!(e.key(key, false, false));
        assert!(e.preedit.is_empty(), "{key}");
    }
    for key in ["ArrowLeft", "ArrowRight", "Backspace", "Delete"] {
        e.set_preedit("未確定");
        assert!(e.word_key(key, false));
        assert!(e.preedit.is_empty(), "word {key}");
    }
    assert!(!e.model.value().contains("未確定"));
}
#[test]
fn idle_content_is_clean_and_quantized_caret_changes_are_never_skipped() {
    let mut e = Editor::new(Input::default(), vec![]).unwrap();
    assert!(e.needs_content(false));
    e.content(false);
    e.tick(16.);
    assert!(!e.needs_content(false));
    assert!(e.needs_content(true));
    let mut cached = e.content(true);
    for _ in 0..1100 {
        e.tick(1.);
        if e.needs_content(true) {
            cached = e.content(true);
        }
        assert_eq!(cached, e.clone().content(true));
    }
    e.set_preedit("я");
    assert!(e.needs_content(true));
    e.content(true);
    e.set_preedit("я");
    assert!(!e.needs_content(true));
    e.set_preedit("");
    assert!(e.needs_content(true));
    e.content(true);
    e.reduced_motion(true);
    assert!(e.needs_content(true));
    e.content(true);
    e.tick(300.);
    assert!(!e.needs_content(true));
    assert!(e.needs_content(false));
}
#[test]
fn multiline_hit_clamps_rows_and_retains_unicode_byte_boundaries() {
    let spec = Input {
        value: "A\nБ🙂\n".into(),
        multiline: true,
        ..Input::default()
    };
    let mut e = Editor::new(spec, vec![]).unwrap();
    e.hit(-10., 30., false);
    assert_eq!(e.model.caret(), 2);
    e.hit(1000., 30., false);
    assert_eq!(e.model.caret(), 8);
    e.hit(1000., 10000., false);
    assert_eq!(e.model.caret(), 9);
    e.hit(-10., -10., true);
    assert_eq!(e.model.caret(), 0);
    assert_eq!(e.model.anchor(), 9);
}
#[test]
fn caret_is_smooth_resets_and_stops_without_focus() {
    let mut e = Editor::new(Input::default(), vec![]).unwrap();
    e.content(true);
    assert!(e.is_animating());
    assert_eq!(e.caret_alpha(), 1.);
    e.tick(275.);
    assert!((e.caret_alpha() - 0.5).abs() < 0.001);
    e.tick(275.);
    assert!(e.caret_alpha() < 0.001);
    e.insert("я");
    assert_eq!(e.caret_alpha(), 1.);
    e.tick(220.);
    e.content(false);
    assert!(!e.is_animating());
    e.content(true);
    e.reduced_motion(true);
    assert!(!e.is_animating());
    assert_eq!(e.caret_alpha(), 1.);
}
#[test]
fn new_unicode_runs_fade_independently_and_replacement_keeps_valid_offsets() {
    let mut e = Editor::new(Input::default(), vec![]).unwrap();
    e.insert("я");
    e.tick(110.);
    e.insert("🙂");
    let content = e.content(true);
    let runs: Vec<_> = content
        .iter()
        .filter_map(|c| {
            if let Content::Text { text, .. } = c {
                Some((text.text.as_str(), text.color[3]))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(runs, vec![("я", 128), ("🙂", 0)]);
    assert_eq!(e.model.value(), "я🙂");
    e.model.set_selection(0, 2).unwrap();
    e.insert("abc");
    e.content(true);
    assert_eq!(e.model.value(), "abc🙂");
    e.tick(220.);
    assert!(e.fades.is_empty());
    e.reduced_motion(true);
    e.insert("Z");
    assert!(e.fades.is_empty());
}
#[test]
fn soft_wrapped_lines_and_dictionary_word_movement_work_together() {
    let mut e = Editor::new(
        Input {
            value: "你好世界 Hello world from Forma".into(),
            multiline: true,
            bounds: [0., 0., 90., 80.],
            ..Input::default()
        },
        vec![],
    )
    .unwrap();
    let lines = e.soft_wrapped_lines();
    assert!(lines.len() >= 2);
    e.hit_soft_wrapped(1., e.line_height() * 1.5, false);
    assert_eq!(e.model.caret(), lines[1].byte_range.start);
    e.model.home(false);
    assert!(e.word_key("ArrowRight", false));
    assert_eq!(
        e.model.caret(),
        "你好".len(),
        "dictionary groups CJK compound 你好"
    );
    assert!(e.word_key("ArrowRight", false));
    assert_eq!(
        e.model.caret(),
        "你好世界".len(),
        "dictionary groups CJK compound 世界"
    );
    assert!(e.word_key("Backspace", false));
    assert!(e.model.value().starts_with("你好 Hello"));
    assert!(e.model.undo());
    assert_eq!(e.model.value(), "你好世界 Hello world from Forma");

    // Verify multiline + wrap: true renders multiple visual Content::Text rows and routes vertical ArrowDown/Up
    let mut wrapped_ed = Editor::new(
        Input {
            value: "Hello world from Forma soft wrapped editor".into(),
            multiline: true,
            wrap: true,
            bounds: [0., 0., 90., 80.],
            ..Input::default()
        },
        vec![],
    )
    .unwrap();
    let primitives = wrapped_ed.content(true);
    let text_rows: Vec<_> = primitives
        .iter()
        .filter(|c| matches!(c, Content::Text { .. }))
        .collect();
    assert!(
        text_rows.len() >= 2,
        "expected >= 2 visual wrapped rows in Editor::content, got {}",
        text_rows.len()
    );
    wrapped_ed.model.home(false);
    assert!(wrapped_ed.key("ArrowDown", false, false));
    assert!(
        wrapped_ed.model.caret() > 0,
        "ArrowDown in wrapped multiline editor moves caret to second soft line"
    );
}

#[test]
fn offscreen_editor_rows_are_culled_while_preserving_caret_selection_and_scroll() {
    let text = (0..100)
        .map(|i| format!("Row {i:03}"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut e = Editor::new(
        Input {
            value: text,
            multiline: true,
            bounds: [0., 10., 180., 48.], // 24px line height => at most ~3 rows intersect [10, 58]
            ..Input::default()
        },
        vec![],
    )
    .unwrap();
    e.reduced_motion(true);
    // Caret at end (row 99) scrolls offset[1] to bottom; only visible rows emit Content::Text.
    let primitives = e.content(true);
    let visible_texts: Vec<&str> = primitives
        .iter()
        .filter_map(|c| match c {
            Content::Text { text, .. } => Some(text.text.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        visible_texts.len() <= 4 && visible_texts.contains(&"Row 099"),
        "expected culled visible rows near bottom, got {visible_texts:?}"
    );
}

#[test]
fn a_hebrew_line_is_edited_from_right_to_left() {
    let value = "שלום עולם";
    let mut e = Editor::new(
        Input {
            value: value.into(),
            bounds: [10., 0., 300., 30.],
            ..Input::default()
        },
        vec![],
    )
    .unwrap();
    e.reduced_motion(true);
    let total = crate::text::measure_line(value, e.spec.font_size)[0];
    let left = e.caret_rect()[0];
    assert_eq!(
        e.model.caret(),
        value.len(),
        "a new editor has its caret at the end"
    );
    // The end of a right-to-left line is its left edge, the start its right edge.
    e.hit(10. + total + 40., 15., false);
    assert_eq!(e.model.caret(), 0);
    let right = e.caret_rect()[0];
    assert!((right - left - total).abs() < 0.5, "{left} {right} {total}");
    e.hit(10. - 5., 15., false);
    assert_eq!(e.model.caret(), value.len());

    // A click on the leftmost letter's left half lands after the last letter, not after the first.
    e.hit(10. + 1., 15., false);
    assert_eq!(e.model.caret(), value.len());

    // Selecting the first word highlights the right part of the line.
    e.model.set_selection(0, "שלום".len()).unwrap();
    let word = crate::text::measure_line("שלום", e.spec.font_size)[0];
    let highlight = e
        .content(true)
        .into_iter()
        .find_map(|content| match content {
            Content::Shape {
                points,
                color: [222, 106, 25, 90],
            } => Some([points[0][0], points[1][0]]),
            _ => None,
        })
        .expect("a selection rectangle");
    assert!((highlight[1] - highlight[0] - word).abs() < 0.5);
    assert!((highlight[1] - (10. + total)).abs() < 0.5, "{highlight:?}");
}

#[test]
fn arrows_move_the_caret_the_way_it_looks_on_a_right_to_left_line() {
    let value = "abאבגcd\nxy";
    let mut e = Editor::new(
        Input {
            value: value.into(),
            multiline: true,
            bounds: [0., 0., 300., 80.],
            ..Input::default()
        },
        vec![],
    )
    .unwrap();
    e.reduced_motion(true);
    e.model.set_selection(0, 0).unwrap();
    // Rightward from the start: every press moves the caret right and no stop repeats.
    let mut stops = vec![0];
    let mut x = e.caret_rect()[0];
    for _ in 0..7 {
        e.key("ArrowRight", false, false);
        let next = e.caret_rect();
        if next[1] > 0. {
            break;
        }
        assert!(next[0] > x, "{stops:?}");
        x = next[0];
        stops.push(e.model.caret());
    }
    // a, b, then the Hebrew letters from the left end of their run: after ב, after א, then c, d.
    assert_eq!(stops, [0, 1, 2, 6, 4, 9, 10]);
    assert_eq!(
        e.model.caret(),
        value.find('x').unwrap(),
        "past the end: the next line"
    );

    // And back the same way, ending on the stop after the whole run.
    let mut back = vec![];
    for _ in 0..8 {
        e.key("ArrowLeft", false, false);
        back.push(e.model.caret());
    }
    assert_eq!(back, [10, 9, 4, 6, 8, 1, 0, 0]);

    // Shift keeps the anchor.
    e.model.set_selection(2, 2).unwrap();
    e.key("ArrowRight", true, false);
    assert_eq!((e.model.anchor(), e.model.caret()), (2, 6));

    // A line without such letters moves as before.
    e.model.set_selection(value.len(), value.len()).unwrap();
    e.key("ArrowLeft", false, false);
    assert_eq!(e.model.caret(), value.len() - 1);
}

#[test]
fn a_click_in_a_wrapped_hebrew_field_lands_where_the_caret_is_drawn() {
    let value = "שלום עולם שלום עולם שלום עולם";
    let mut e = Editor::new(
        Input {
            value: value.into(),
            multiline: true,
            wrap: true,
            bounds: [0., 0., 120., 120.],
            ..Input::default()
        },
        vec![],
    )
    .unwrap();
    e.reduced_motion(true);
    let rows = crate::text::wrap_text_ranges(value, e.spec.font_size, 120.);
    assert!(rows.len() > 1, "the text wraps");
    // Every caret stop is found again by a click at the place it is drawn.
    let mut checked = 0;
    for (offset, _) in value.char_indices() {
        e.model.set_selection(offset, offset).unwrap();
        let caret = e.caret_rect();
        e.hit(caret[0], caret[1] + caret[3] * 0.5, false);
        // The end of one row and the start of the next are one offset drawn on the later row.
        let drawn = e.caret_rect();
        assert_eq!(
            [drawn[0], drawn[1]],
            [caret[0], caret[1]],
            "offset {offset}"
        );
        checked += 1;
    }
    assert!(checked > 20);
    // The start of the first row is at the right edge of its letters; the space the row ends
    // with stays to the right of them, as trailing space does.
    e.model.set_selection(0, 0).unwrap();
    let first = e.caret_rect();
    assert!(first[0] > 60., "{first:?}");
    e.model.set_selection(value.len(), value.len()).unwrap();
    e.hit(first[0] + 1., first[1] + first[3] * 0.5, false);
    assert_eq!(e.model.caret(), 0);
}

#[test]
fn code_editor_mode_highlights_tokens_aligns_gutter_hits_and_scrolls_on_wheel() {
    let source = "// @rush/1\nparam hole = 38mm range 10mm..100mm\nsun = gear(teeth: 32, herringbone: true)\nshow [sun]\n";
    let mut e = Editor::new(
        Input {
            value: source.into(),
            multiline: true,
            wrap: false,
            font_size: 12.5,
            font_family: crate::text::FontFamily::Mono,
            line_numbers: true,
            syntax: crate::template::SyntaxMode::Code,
            bounds: [10., 20., 400., 120.],
            color: [0xe8, 0xe6, 0xe3, 255],
            ..Input::default()
        },
        vec![],
    )
    .unwrap();
    e.reduced_motion(true);
    let content = e.content(true);
    let mut colors = Vec::new();
    for item in &content {
        if let Content::Text { text, .. } = item {
            assert_eq!(text.family, crate::text::FontFamily::Mono);
            colors.push((text.text.clone(), text.color));
        }
    }
    assert!(
        colors
            .iter()
            .any(|(t, c)| t.starts_with("// @rush/1") && *c == [0x7c, 0x77, 0x6f, 255])
    );
    assert!(
        colors
            .iter()
            .any(|(t, c)| t == "param" && *c == [0x7a, 0xb8, 0xf5, 255])
    );
    assert!(
        colors
            .iter()
            .any(|(t, c)| t == "38mm" && *c == [0x9f, 0xd0, 0xa8, 255])
    );
    assert!(
        colors
            .iter()
            .any(|(t, c)| t == "gear" && *c == [0xe6, 0xc0, 0x7b, 255])
    );
    assert!(
        colors
            .iter()
            .any(|(t, c)| t == "teeth" && *c == [0xeb, 0xb0, 0x67, 255])
    );
    assert!(
        colors
            .iter()
            .any(|(t, c)| t == "5" && *c == [172, 166, 157, 255])
    );

    // Every character offset on line 2 maps cleanly back via hit-testing with gutter active
    let line2_start = source.find("param").unwrap();
    let line2_end = source[line2_start..].find('\n').unwrap() + line2_start;
    for offset in line2_start..=line2_end {
        e.model.set_selection(offset, offset).unwrap();
        let caret = e.caret_rect();
        e.hit(caret[0], caret[1] + caret[3] * 0.5, false);
        assert_eq!(
            e.model.caret(),
            offset,
            "mono gutter hit mismatch at {offset}"
        );
    }

    e.spec.bounds[3] = 50.;
    assert!(e.scroll_by(0., 20.));
    assert!((e.offset[1] - 20.).abs() < 0.1);
}

#[test]
fn code_editor_mode_renders_typed_characters_immediately_without_token_blink() {
    let mut e = Editor::new(
        Input {
            value: "вапвпп".into(),
            multiline: true,
            wrap: false,
            font_size: 12.5,
            font_family: crate::text::FontFamily::Mono,
            line_numbers: true,
            syntax: crate::template::SyntaxMode::Code,
            bounds: [0., 0., 400., 120.],
            color: [0xe8, 0xe6, 0xe3, 255],
            ..Input::default()
        },
        vec![],
    )
    .unwrap();
    // Even with reduced_motion = false (default), typing into a code editor must not
    // zero out the alpha of the whole token/line on insertion.
    for ch in ["в", "а", "п"] {
        e.insert(ch);
        let content = e.content(true);
        let typed = content
            .iter()
            .find_map(|item| match item {
                Content::Text { text, .. } if text.text.starts_with("вап") => Some(text),
                _ => None,
            })
            .expect("typed line text run");
        assert_eq!(typed.color[3], 255, "code token blinked on insert of {ch}");
    }
    assert!(e.fades.is_empty());
}

#[test]
fn wrapped_code_editor_numbers_logical_lines_at_their_first_visual_row() {
    let first = "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda";
    let mut e = Editor::new(
        Input {
            value: format!("{first}\nomega"),
            multiline: true,
            wrap: true,
            font_size: 12.,
            font_family: crate::text::FontFamily::Mono,
            line_numbers: true,
            bounds: [0., 0., 160., 400.],
            ..Input::default()
        },
        vec![],
    )
    .unwrap();
    e.reduced_motion(true);
    e.model
        .set_selection(first.len() + 2, first.len() + 2)
        .unwrap();
    let content = e.content(true);
    let y_of = |wanted: &str| {
        content.iter().find_map(|item| match item {
            Content::Text { text, bounds } if text.text == wanted => Some(bounds[1]),
            _ => None,
        })
    };
    let omega = y_of("omega").expect("second logical line is painted");
    assert!(
        omega > e.line_height() * 1.5,
        "first line must wrap: {omega}"
    );
    assert_eq!(
        y_of("2"),
        Some(omega),
        "number 2 stands on the row of its line"
    );
    assert_eq!(y_of("1"), Some(0.));
    assert!(
        content
            .iter()
            .all(|item| !matches!(item, Content::Text { text, .. } if text.text == "3")),
        "wrapped continuation rows get no number of their own"
    );
    let active = content.iter().find_map(|item| match item {
        Content::Text { text, .. } if text.text == "2" => Some(text.color),
        _ => None,
    });
    assert_eq!(
        active,
        Some([172, 166, 157, 255]),
        "caret line number is highlighted"
    );
}
