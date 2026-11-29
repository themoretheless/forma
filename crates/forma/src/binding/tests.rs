use super::*;

fn node(
    kind: &str,
    explicit_id: Option<f64>,
    children: Vec<crate::form_document::Node>,
) -> crate::form_document::Node {
    let mut props = crate::form_document::Properties::new();
    if let Some(id) = explicit_id {
        props.insert("__node".into(), crate::form_document::Value::Number(id));
    }
    crate::form_document::Node {
        kind: kind.into(),
        props,
        children,
        action: None,
    }
}

#[test]
fn control_overrides_reach_one_node_per_id_and_the_last_in_post_order_wins() {
    // Preorder ids: root 0, a 1, a1 2, b 3. `late` claims id 1 explicitly and comes later
    // in post-order than `a`, so it is the node an override for id 1 must land on.
    let mut root = node(
        "root",
        None,
        vec![
            node("a", None, vec![node("a1", None, vec![])]),
            node("b", None, vec![]),
            node("late", Some(1.), vec![]),
        ],
    );
    let winners = override_targets(&root);
    let mut visited = Vec::new();
    let mut chosen = Vec::new();
    for_each_node_post_order(&mut root, &mut 0, &mut 0, &mut |id, position, node| {
        visited.push((node.kind.to_string(), id, position));
        if winners.get(&id) == Some(&position) {
            chosen.push((id, node.kind.to_string()));
        }
    });
    assert_eq!(
        visited,
        [
            ("a1".to_owned(), 2, 0),
            ("a".to_owned(), 1, 1),
            ("b".to_owned(), 3, 2),
            ("late".to_owned(), 1, 3),
            ("root".to_owned(), 0, 4),
        ]
    );
    chosen.sort();
    assert_eq!(
        chosen,
        [
            (0, "root".to_owned()),
            (1, "late".to_owned()),
            (2, "a1".to_owned()),
            (3, "b".to_owned())
        ]
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn svet_bindings_drive_runtime_and_release_retained_control() {
    let mut form = Form::new(
            "component Demo { Frame { width:100; height:60; Button { width:80; height:40; } } }",
            "component Button { Rectangle { ContentInput { width:80; height:30; value:'seed'; } PointerArea { clicked -> events.clicked(); } } }",
        ).unwrap();
    let control = form.add_control(0, Context::new(Rc::new(()))).unwrap();
    let property = Property::new("first".to_string());
    control.bind_value(property.clone());
    form.set_svet_bindings(true);
    form.sync().unwrap();
    assert_eq!(form.runtime().text_value(0), "first");
    assert_eq!(form.svet_binding_telemetry().unwrap().nodes, 2);
    property.set("second".into());
    property.set("third".into());
    let binding = control
        .state
        .bindings
        .borrow()
        .get(&Target::Value)
        .unwrap()
        .clone();
    assert!(!binding.dirty(), "only graph drain may dirty this binding");
    form.sync().unwrap();
    assert_eq!(form.runtime().text_value(0), "third");
    form.update(|runtime| {
        runtime.focus_control(0);
        runtime.text_insert("!");
    })
    .unwrap();
    assert_eq!(property.get(), form.runtime().text_value(0));
    assert!(property.get().contains('!'));
    property.set("pending".into());
    form.set_svet_bindings(false);
    form.sync().unwrap();
    assert_eq!(form.runtime().text_value(0), "pending");
    form.set_svet_bindings(true);
    drop(binding);
    property.set("stale".into());
    let replacement = Property::new("replacement".to_string());
    control.bind_value(replacement.clone());
    assert_eq!(form.svet_binding_telemetry().unwrap().nodes, 2);
    form.sync().unwrap();
    assert_eq!(form.runtime().text_value(0), "replacement");
    property.set("retired".into());
    assert!(!form.is_dirty());
    let wake = form.wake.clone();
    drop(form);
    assert!(wake.native.borrow().graph.is_none());
    assert!(wake.native.borrow().fields.is_empty());
    assert!(replacement.0.listeners.borrow().is_empty());
    drop(control);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn svet_scheduler_deduplicates_and_isolates_forms() {
    let wake = Rc::new(Wake::default());
    let property = Property::new(0);
    let field = Field::explicit(property.clone(), wake.clone());
    wake.native.borrow_mut().enable(true);
    field.0.dirty.set(false);
    for value in 1..100 {
        property.set(value);
    }
    assert!(!field.0.dirty.get());
    assert_eq!(wake.native.borrow_mut().drain(), 1);
    assert!(field.0.dirty.get());
    field.0.dirty.set(false);
    property.set(100);
    assert_eq!(wake.native.borrow_mut().drain(), 1);
    let other = Rc::new(Wake::default());
    let other_field = Field::explicit(Property::new(0), other.clone());
    other.native.borrow_mut().enable(true);
    other_field.0.dirty.set(false);
    property.set(101);
    assert_eq!(other.native.borrow_mut().drain(), 0);
    drop(field);
    assert_eq!(wake.native.borrow_mut().drain(), 0);
    assert_eq!(
        wake.native
            .borrow()
            .graph
            .as_ref()
            .unwrap()
            .telemetry()
            .nodes,
        0
    );
    assert!(!other_field.0.dirty.get());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn svet_context_replacement_and_reentrant_wake_preserve_latest_value() {
    struct Model {
        value: Property<i32>,
    }
    let first = Rc::new(Model {
        value: Property::new(1),
    });
    let second = Rc::new(Model {
        value: Property::new(2),
    });
    let context = Context::new(first.clone());
    let wake = Rc::new(Wake::default());
    let field = Field::path(&context, |model| model.value.clone(), wake.clone());
    wake.native.borrow_mut().enable(true);
    field.0.dirty.set(false);
    wake.pending.set(false);
    let weak = Rc::downgrade(&wake);
    let property = first.value.clone();
    *wake.callback.borrow_mut() = Some(Rc::new(move || {
        // Arbitrary host notification must run outside the graph RefCell borrow.
        assert_eq!(
            weak.upgrade()
                .unwrap()
                .native
                .borrow()
                .graph
                .as_ref()
                .unwrap()
                .telemetry()
                .nodes,
            2
        );
        property.set(3);
    }));
    first.value.set(4);
    assert_eq!(wake.native.borrow_mut().drain(), 1);
    assert_eq!(field.get(), Some(3));
    context.set(second.clone());
    assert_eq!(wake.native.borrow_mut().drain(), 1);
    assert_eq!(field.get(), Some(2));
    field.0.dirty.set(false);
    first.value.set(10);
    assert_eq!(wake.native.borrow_mut().drain(), 0);
    assert!(!field.0.dirty.get());
    second.value.set(20);
    assert_eq!(wake.native.borrow_mut().drain(), 1);
    assert_eq!(field.get(), Some(20));
}

#[test]
fn property_notifications_allow_reentrant_writes_and_disconnect_on_drop() {
    let property = Property::new(0);
    let observed = Rc::new(RefCell::new(Vec::new()));
    let values = observed.clone();
    let subscription = property.subscribe(move |value| values.borrow_mut().push(value));
    assert!(!property.set(0));
    assert!(property.set(1));
    drop(subscription);
    property.set(2);
    assert_eq!(*observed.borrow(), vec![1]);

    let weak = Rc::downgrade(&property.0);
    let listener = property.subscribe(move |value| {
        if value == 3 {
            Property(weak.upgrade().unwrap()).set(4);
        }
    });
    property.set(3);
    assert_eq!(property.get(), 4);
    drop(listener);
}

#[test]
fn inherited_context_tracks_replacements_while_overridden_and_releases_sources() {
    struct Model;
    let first = Rc::new(Model);
    let second = Rc::new(Model);
    let local = Rc::new(Model);
    let first_weak = Rc::downgrade(&first);
    let second_weak = Rc::downgrade(&second);
    let root = Context::new(first.clone());
    let child = Context::child(&root);
    child.set(local.clone());
    root.set(second.clone());
    assert!(Rc::ptr_eq(&child.get().unwrap(), &local));
    child.inherit();
    assert!(Rc::ptr_eq(&child.get().unwrap(), &second));
    drop(first);
    assert!(first_weak.upgrade().is_none());
    drop(second);
    drop(root);
    drop(child);
    assert!(second_weak.upgrade().is_none());
}

#[test]
fn failed_batch_binding_write_leaves_earlier_properties_and_collections_unchanged() {
    let tpl = "component Button { Rectangle { ContentInput { width:200; height:30; value:'0'; } PointerArea { clicked -> events.clicked(); } } }";
    let templates = format!(
        "FORMA-TEMPLATES-1\n{}\n{tpl}{}\n{tpl}{}\n{tpl}",
        tpl.len(),
        tpl.len(),
        tpl.len()
    );
    let mut form = Form::new(
        "component Demo { Frame { width:220; height:140; Button { width:200; height:36; } Button { y:44; width:200; height:36; } Button { y:88; width:200; height:36; } } }",
        &templates,
    )
    .unwrap();
    let title = Property::new("initial-title".to_string());
    let count = Property::new(10_i32);
    let rows = Property::new(vec!["row0".to_string()]);

    let c0 = form.add_control(0, Context::new(Rc::new(()))).unwrap();
    c0.bind_value(title.clone());

    let c1 = form.add_control(1, Context::new(Rc::new(()))).unwrap();
    c1.bind_range(count.clone());

    let row_ctx = Context::new(Rc::new(rows.clone()));
    let c2 = form.add_control(2, row_ctx.clone()).unwrap();
    c2.bind_collection_context(
        "value",
        &[],
        "row",
        &row_ctx,
        |p| p.clone(),
        |item, _, val| {
            *item = val.text()?;
            Ok(())
        },
    );

    form.sync().unwrap();

    // Mutate string input 0 AND overflow i32 range input 1 in the same `update` batch.
    let err = form
        .update(|runtime| {
            runtime
                .set_binding_value(0, "should-rollback", true)
                .unwrap();
            runtime
                .set_binding_value(1, "9999999999999999999", true)
                .unwrap();
            runtime.set_binding_value(2, "mutated-row", true).unwrap();
        })
        .unwrap_err();
    assert!(
        err.contains("cannot be represented") || err.contains("Collection binding"),
        "unexpected error: {err}"
    );
    // Neither `title`, `count`, nor `rows` may have committed partial mutations!
    assert_eq!(title.get(), "initial-title");
    assert_eq!(count.get(), 10);
    assert_eq!(rows.get(), vec!["row0".to_string()]);
}

#[test]
fn double_clicking_selected_target_keeps_control_selected() {
    struct RadioModel {
        selected: Property<bool>,
    }
    let mut form = Form::new(
        "component Demo { Frame { width:160; height:80; Button { width:120; height:36; } } }",
        "component Button { Rectangle { PointerArea { clicked -> events.clicked(); } } }",
    )
    .unwrap();
    let model = Rc::new(RadioModel {
        selected: Property::new(false),
    });
    let ctx = Context::new(model.clone());
    let ctrl = form.add_control(0, ctx).unwrap();
    ctrl.bind_selected_path(|m| m.selected.clone());
    form.sync().unwrap();

    // Two activations in a single update batch (`clicks == 2`) must still select `Target::Selected`.
    form.update(|runtime| {
        runtime.activate_control(0);
        runtime.activate_control(0);
    })
    .unwrap();
    assert!(model.selected.get());
}

#[test]
fn a_typed_slider_writes_its_own_scale_to_the_model() {
    let mut form = Form::new(
        "component Demo { Frame { width:220; height:60; Button { width:200; height:36; } } }",
        "component Button { Rectangle { RangeInput { value: 0.5; min: 0; max: 100; Minimum {} Maximum {} } PointerArea { clicked -> events.clicked(); } } }",
    )
    .unwrap();
    let level = Property::new(50_f64);
    let control = form.add_control(0, Context::new(Rc::new(()))).unwrap();
    control.bind_range(level.clone());
    form.sync().unwrap();
    form.update(|runtime| {
        assert!(runtime.focus_control(0));
        assert!(runtime.range_key("End"));
    })
    .unwrap();
    assert_eq!(level.get(), 100., "the end of a 0..100 scale is 100, not 1");
}

#[test]
fn a_document_slider_reads_and_writes_the_model_on_its_scale() {
    struct Vm {
        level: Property<f64>,
    }
    let files = std::collections::BTreeMap::from([(
        "App.ui".to_owned(),
        "component App { Column { width: 260; height: 80; Slider { key: 'level'; min: 0; max: 100; value: 0; } } }".to_owned(),
    )]);
    let document =
        crate::form_document::Document::from_ui_files(&files, "App.ui", &Default::default())
            .unwrap();
    let mut form = Form::from_document(document).unwrap();
    let vm = Rc::new(Vm {
        level: Property::new(25.),
    });
    // A document form ties each control to the node it overrides, as generated forms do: the
    // Slider is node 1.
    form.bind_node(0, 1);
    let control = form.add_control(0, Context::new(vm.clone())).unwrap();
    control.bind_range_path(|vm: &Vm| vm.level.clone(), true);
    form.sync().unwrap();
    assert_eq!(
        form.runtime().range_value(0),
        0.25,
        "25 of 0..100 is a quarter"
    );
    form.update(|runtime| {
        assert!(runtime.focus_control(0));
        assert!(runtime.range_key("End"));
    })
    .unwrap();
    assert_eq!(vm.level.get(), 100.);
    form.sync().unwrap();
    assert_eq!(
        form.runtime().range_value(0),
        1.,
        "and the end reads back as the end"
    );
}

#[test]
fn a_typed_radio_group_writes_the_chosen_value() {
    struct Vm {
        choice: Property<String>,
    }
    let files = std::collections::BTreeMap::from([
        (
            "Choice.ui".to_owned(),
            "component Choice { width: 100; height: 30; checked: false; Rectangle { background: props.checked ? #ffffff : #202020; PointerArea { clicked -> events.clicked(); } } }".to_owned(),
        ),
        (
            "App.ui".to_owned(),
            "component App { Column { width: 200; height: 100; Choice { key: 'a'; } Choice { key: 'b'; } } }".to_owned(),
        ),
    ]);
    let document =
        crate::form_document::Document::from_ui_files(&files, "App.ui", &Default::default())
            .unwrap();
    let mut form = Form::from_document(document).unwrap();
    let vm = Rc::new(Vm {
        choice: Property::new("a".to_owned()),
    });
    let text = |s: &str| crate::form_document::Value::Text(s.into());
    for (control, node, value) in [(0, 1, "a"), (1, 2, "b")] {
        form.bind_node(control, node);
        form.add_control(control, Context::new(vm.clone()))
            .unwrap()
            .bind_group_path(|vm: &Vm| vm.choice.clone(), text(value));
    }
    form.sync().unwrap();
    let painted = |form: &Form| {
        let runtime = form.runtime();
        let mut pixels = vec![0; 200 * 100 * 4];
        runtime.paint_rgba(&mut pixels, 200, 100, 1., true).unwrap();
        pixels
    };
    let before = painted(&form);
    let click = |form: &mut Form, index: usize| {
        form.update(|runtime| runtime.activate_control(index))
            .unwrap();
        form.sync().unwrap();
    };
    click(&mut form, 1);
    assert_eq!(vm.choice.get(), "b");
    assert_ne!(
        painted(&form),
        before,
        "the check moves to the second choice"
    );
    click(&mut form, 0);
    assert_eq!(vm.choice.get(), "a");
    assert_eq!(painted(&form), before, "and back");
}

#[test]
fn a_refused_binding_write_leaves_every_control_as_it_was() {
    let mut form = Form::new(
        "component Demo { Frame { width:200; height:100; \
         Button { x:0; y:0; width:80; height:30; } Button { x:0; y:40; width:80; height:30; } } }",
        "component Button { Rectangle { Text { text:'orig'; } } }",
    )
    .unwrap();
    let first = form.add_control(0, Context::new(Rc::new(()))).unwrap();
    let second = form.add_control(1, Context::new(Rc::new(()))).unwrap();
    first.bind_text(Property::new("CHANGED".to_string()));
    // The second control has no editor, so its value binding is refused.
    second.bind_value(Property::new("x".to_string()));
    let revision = form.runtime().visual_revision();
    for _ in 0..2 {
        let error = form.sync().unwrap_err();
        assert!(error.contains("no editable value"), "{error}");
        assert_eq!(form.runtime().control_label(0), "orig");
        assert_eq!(form.runtime().visual_revision(), revision);
    }
}

#[test]
fn a_refused_binding_write_after_a_document_rebuild_keeps_the_old_scene() {
    struct Vm {
        text: Property<String>,
        off: Property<bool>,
    }
    let files = std::collections::BTreeMap::from([
        (
            "Tap.ui".to_owned(),
            "component Tap { width: 80; height: 30; value: ''; disabled: false; Rectangle { background: #202020; \
             PointerArea { clicked -> events.clicked(); } } }"
                .to_owned(),
        ),
        (
            "App.ui".to_owned(),
            "component App { state title: String = 'a'; Column { width: 260; height: 80; \
             Tap { key: 'first'; } Tap { key: 'second'; } } }"
                .to_owned(),
        ),
    ]);
    let document =
        crate::form_document::Document::from_ui_files(&files, "App.ui", &Default::default())
            .unwrap();
    let mut form = Form::from_document(document).unwrap();
    form.sync().unwrap();
    assert!(!form.runtime().control_disabled(0));
    let vm = Rc::new(Vm {
        text: Property::new("x".into()),
        off: Property::new(true),
    });
    // The first Tap (node 1) is disabled by its binding; the second (node 2) gets a text value
    // although it has no editor, so that write is refused.
    form.bind_node(0, 1);
    form.bind_node(1, 2);
    form.add_control(0, Context::new(vm.clone()))
        .unwrap()
        .bind_disabled_path(|vm: &Vm| vm.off.clone());
    form.add_control(1, Context::new(vm.clone()))
        .unwrap()
        .bind_value_path(|vm: &Vm| vm.text.clone(), true);
    for _ in 0..2 {
        let error = form.sync().unwrap_err();
        assert!(error.contains("no editable value"), "{error}");
        assert!(
            !form.runtime().control_disabled(0),
            "the old scene stays: nothing of the refused sync is applied"
        );
    }
}
