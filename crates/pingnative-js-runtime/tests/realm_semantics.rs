//! Behavioural tests for the M2 object heap, written against the public API only.
//!
//! Expected values are the ECMA-262 results, checked against Node by `object_differential.rs`
//! for the cases that have a Node equivalent.

use pingnative_js_runtime::*;

fn key(s: &str) -> PropKey {
    PropKey::named(s)
}

fn num(n: f64) -> JsValue {
    JsValue::Number(n)
}

fn text(s: &str) -> JsValue {
    JsValue::string(s)
}

fn as_number(v: &JsValue) -> f64 {
    match v {
        JsValue::Number(n) => *n,
        other => panic!("expected a number, got {other:?}"),
    }
}

fn obj(v: &JsValue) -> ObjectId {
    match v {
        JsValue::Object(id) => *id,
        other => panic!("expected an object, got {other:?}"),
    }
}

/// The `name` of a thrown error object.
fn error_name(realm: &mut Realm, abrupt: &Abrupt) -> String {
    let Abrupt::Throw(v) = abrupt else {
        panic!("expected a JavaScript exception, got {abrupt:?}");
    };
    let name = realm.get(obj(v), &key("name")).unwrap();
    match name {
        JsValue::String(s) => s.to_string_lossy(),
        other => panic!("error name is not a string: {other:?}"),
    }
}

fn error_code(realm: &mut Realm, abrupt: &Abrupt) -> Option<String> {
    let Abrupt::Throw(v) = abrupt else {
        return None;
    };
    match realm.get(obj(v), &key("code")).unwrap() {
        JsValue::String(s) => Some(s.to_string_lossy()),
        _ => None,
    }
}

fn keys_as_text(realm: &Realm, id: ObjectId) -> Vec<String> {
    realm
        .enumerable_own_keys(id)
        .unwrap()
        .iter()
        .map(PropKey::display)
        .collect()
}

// ---- identity and shared mutation ------------------------------------------------------------

#[test]
fn aliases_share_one_object_and_mutation_is_visible_through_both() {
    let mut realm = Realm::new();
    let original = realm.new_object().unwrap();
    realm
        .put(original, key("name"), text("PingNative"))
        .unwrap();
    realm.put(original, key("count"), num(1.0)).unwrap();

    let alias = original; // `const alias = original`
    realm.put(alias, key("count"), num(10.0)).unwrap();

    assert_eq!(
        as_number(&realm.get(original, &key("count")).unwrap()),
        10.0
    );
    assert!(strict_equals(
        &JsValue::Object(original),
        &JsValue::Object(alias)
    ));
    assert!(same_value(
        &JsValue::Object(original),
        &JsValue::Object(alias)
    ));
}

#[test]
fn objects_with_identical_content_are_distinct() {
    let mut realm = Realm::new();
    let a = realm.new_object().unwrap();
    let b = realm.new_object().unwrap();
    realm.put(a, key("id"), num(1.0)).unwrap();
    realm.put(b, key("id"), num(1.0)).unwrap();
    assert!(!strict_equals(&JsValue::Object(a), &JsValue::Object(b)));
    assert!(!same_value_zero(&JsValue::Object(a), &JsValue::Object(b)));
}

#[test]
fn nested_references_are_shared_not_copied() {
    let mut realm = Realm::new();
    let outer = realm.new_object().unwrap();
    let list = realm.new_array_from(vec![num(1.0)]).unwrap();
    realm
        .put(outer, key("list"), JsValue::Object(list))
        .unwrap();

    let same_list = obj(&realm.get(outer, &key("list")).unwrap());
    realm.array_push(same_list, &[num(2.0)]).unwrap();

    assert_eq!(
        realm.array_length(list).unwrap(),
        2,
        "push through a nested reference is visible"
    );
    assert_eq!(same_list, list);
}

#[test]
fn circular_references_are_representable() {
    let mut realm = Realm::new();
    let a = realm.new_object().unwrap();
    realm.put(a, key("name"), text("n")).unwrap();
    realm.put(a, key("self"), JsValue::Object(a)).unwrap();

    let first_hop = obj(&realm.get(a, &key("self")).unwrap());
    let reached = obj(&realm.get(first_hop, &key("self")).unwrap());
    assert_eq!(reached, a);
    assert!(matches!(
        realm.get(reached, &key("name")).unwrap(),
        JsValue::String(_)
    ));

    let b = realm.new_object().unwrap();
    realm.put(a, key("peer"), JsValue::Object(b)).unwrap();
    realm.put(b, key("peer"), JsValue::Object(a)).unwrap();
    let mut refs = Vec::new();
    realm.heap().get(a).unwrap().trace(&mut |r| refs.push(r));
    assert!(
        refs.contains(&a) && refs.contains(&b),
        "a cycle is just a pair of edges"
    );
}

#[test]
fn a_missing_property_is_undefined_and_distinct_from_null() {
    let mut realm = Realm::new();
    let o = realm.new_object().unwrap();
    realm.put(o, key("n"), JsValue::Null).unwrap();
    assert!(matches!(realm.get(o, &key("n")).unwrap(), JsValue::Null));
    assert!(matches!(
        realm.get(o, &key("missing")).unwrap(),
        JsValue::Undefined
    ));
    assert!(realm.has_own_property(o, &key("n")).unwrap());
    assert!(!realm.has_own_property(o, &key("missing")).unwrap());
}

// ---- property ordering, deletion and enumeration -----------------------------------------------

#[test]
fn keys_enumerate_integers_ascending_then_strings_then_symbols() {
    let mut realm = Realm::new();
    let o = realm.new_object().unwrap();
    let s0 = realm.new_symbol(Some(JsString::new("s0")));
    for k in ["b", "a", "10", "2"] {
        realm.put(o, key(k), num(1.0)).unwrap();
    }
    realm.put(o, PropKey::Symbol(s0), num(1.0)).unwrap();
    realm.put(o, key("01"), num(1.0)).unwrap();

    assert_eq!(keys_as_text(&realm, o), ["2", "10", "b", "a", "01"]);
    let all = realm.own_keys(o).unwrap();
    assert_eq!(
        all.last(),
        Some(&PropKey::Symbol(s0)),
        "symbols come last and are not in Object.keys"
    );
}

#[test]
fn deleting_and_reinserting_moves_a_key_to_the_end() {
    let mut realm = Realm::new();
    let o = realm.new_object().unwrap();
    for k in ["a", "b", "c"] {
        realm.put(o, key(k), num(0.0)).unwrap();
    }
    assert!(realm.delete(o, &key("a")).unwrap());
    assert!(
        realm.delete(o, &key("a")).unwrap(),
        "deleting an absent key is true"
    );
    realm.put(o, key("a"), num(1.0)).unwrap();
    assert_eq!(keys_as_text(&realm, o), ["b", "c", "a"]);
    realm.put(o, key("b"), num(9.0)).unwrap();
    assert_eq!(
        keys_as_text(&realm, o),
        ["b", "c", "a"],
        "assigning an existing key keeps its position"
    );
}

#[test]
fn numeric_and_string_forms_of_an_index_are_the_same_key() {
    let mut realm = Realm::new();
    let o = realm.new_object().unwrap();
    realm.put(o, PropKey::from_number(1.0), text("x")).unwrap();
    assert!(matches!(
        realm.get(o, &key("1")).unwrap(),
        JsValue::String(_)
    ));
    realm.put(o, key("1.5"), text("y")).unwrap();
    assert!(realm
        .has_own_property(o, &PropKey::from_number(1.5))
        .unwrap());
}

// ---- descriptors ------------------------------------------------------------------------------

#[test]
fn a_non_writable_property_rejects_assignment() {
    let mut realm = Realm::new();
    let o = realm.new_object().unwrap();
    realm
        .define_property_strict(
            o,
            key("k"),
            PropertyDescriptor {
                value: Some(num(1.0)),
                writable: Some(false),
                enumerable: Some(true),
                configurable: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(!realm.set(o, key("k"), num(2.0)).unwrap());
    let err = realm.put(o, key("k"), num(2.0)).unwrap_err();
    assert_eq!(error_name(&mut realm, &err), "TypeError");
    assert_eq!(as_number(&realm.get(o, &key("k")).unwrap()), 1.0);
}

#[test]
fn a_non_configurable_property_cannot_be_deleted_or_redefined() {
    let mut realm = Realm::new();
    let o = realm.new_object().unwrap();
    realm
        .define_own_property(
            o,
            key("k"),
            PropertyDescriptor {
                value: Some(num(1.0)),
                writable: Some(true),
                enumerable: Some(true),
                configurable: Some(false),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(!realm.delete(o, &key("k")).unwrap());
    let err = realm.delete_strict(o, &key("k")).unwrap_err();
    assert_eq!(error_name(&mut realm, &err), "TypeError");
    // Allowed on a non-configurable property: changing the value of a writable data property.
    assert!(realm
        .define_own_property(
            o,
            key("k"),
            PropertyDescriptor {
                value: Some(num(5.0)),
                ..Default::default()
            }
        )
        .unwrap());
    // Not allowed: making it configurable, changing enumerability, switching to an accessor.
    for bad in [
        PropertyDescriptor {
            configurable: Some(true),
            ..Default::default()
        },
        PropertyDescriptor {
            enumerable: Some(false),
            ..Default::default()
        },
        PropertyDescriptor {
            get: Some(None),
            ..Default::default()
        },
    ] {
        assert!(!realm.define_own_property(o, key("k"), bad).unwrap());
    }
    assert_eq!(as_number(&realm.get(o, &key("k")).unwrap()), 5.0);
}

#[test]
fn non_enumerable_properties_are_hidden_from_keys_but_present() {
    let mut realm = Realm::new();
    let o = realm.new_object().unwrap();
    realm
        .define_own_property(
            o,
            key("hidden"),
            PropertyDescriptor {
                value: Some(num(1.0)),
                writable: Some(true),
                enumerable: Some(false),
                configurable: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    realm.put(o, key("shown"), num(2.0)).unwrap();
    assert_eq!(keys_as_text(&realm, o), ["shown"]);
    assert_eq!(realm.own_keys(o).unwrap().len(), 2);
    let d = realm
        .get_own_descriptor(o, &key("hidden"))
        .unwrap()
        .unwrap();
    assert_eq!(
        (d.enumerable, d.writable, d.configurable),
        (Some(false), Some(true), Some(true))
    );
}

#[test]
fn an_invalid_mixed_descriptor_is_a_type_error() {
    let mut realm = Realm::new();
    let o = realm.new_object().unwrap();
    let err = realm
        .define_own_property(
            o,
            key("k"),
            PropertyDescriptor {
                value: Some(num(1.0)),
                get: Some(None),
                ..Default::default()
            },
        )
        .unwrap_err();
    assert_eq!(error_name(&mut realm, &err), "TypeError");
}

// ---- prototypes -------------------------------------------------------------------------------

#[test]
fn reads_walk_the_prototype_chain_and_writes_shadow() {
    let mut realm = Realm::new();
    let base = realm.new_object().unwrap();
    let derived = realm.new_object_with_prototype(Some(base)).unwrap();
    realm.put(base, key("shared"), num(1.0)).unwrap();

    assert_eq!(as_number(&realm.get(derived, &key("shared")).unwrap()), 1.0);
    assert!(realm.has_property(derived, &key("shared")).unwrap());
    assert!(!realm.has_own_property(derived, &key("shared")).unwrap());

    realm.put(derived, key("shared"), num(2.0)).unwrap();
    assert_eq!(as_number(&realm.get(derived, &key("shared")).unwrap()), 2.0);
    assert_eq!(
        as_number(&realm.get(base, &key("shared")).unwrap()),
        1.0,
        "the prototype is untouched"
    );
}

#[test]
fn an_inherited_non_writable_property_blocks_assignment() {
    let mut realm = Realm::new();
    let base = realm.new_object().unwrap();
    realm
        .define_own_property(
            base,
            key("locked"),
            PropertyDescriptor {
                value: Some(num(1.0)),
                writable: Some(false),
                enumerable: Some(true),
                configurable: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    let derived = realm.new_object_with_prototype(Some(base)).unwrap();
    assert!(!realm.set(derived, key("locked"), num(2.0)).unwrap());
    assert!(!realm.has_own_property(derived, &key("locked")).unwrap());
}

#[test]
fn prototype_cycles_and_non_extensible_changes_are_rejected() {
    let mut realm = Realm::new();
    let a = realm.new_object().unwrap();
    let b = realm.new_object_with_prototype(Some(a)).unwrap();
    assert!(
        !realm.set_prototype_of(a, Some(b)).unwrap(),
        "a -> b -> a would be a cycle"
    );
    assert!(!realm.set_prototype_of(a, Some(a)).unwrap());
    realm.prevent_extensions(b).unwrap();
    assert!(!realm.set_prototype_of(b, None).unwrap());
    assert!(
        realm.set_prototype_of(b, Some(a)).unwrap(),
        "setting the current prototype is allowed"
    );
}

#[test]
fn prevent_extensions_blocks_new_properties_only() {
    let mut realm = Realm::new();
    let o = realm.new_object().unwrap();
    realm.put(o, key("a"), num(1.0)).unwrap();
    realm.prevent_extensions(o).unwrap();
    assert!(!realm.is_extensible(o).unwrap());
    assert!(!realm.set(o, key("b"), num(2.0)).unwrap());
    let err = realm.put(o, key("b"), num(2.0)).unwrap_err();
    assert_eq!(error_name(&mut realm, &err), "TypeError");
    realm.put(o, key("a"), num(3.0)).unwrap();
    assert!(realm.delete(o, &key("a")).unwrap());
}

#[test]
fn an_array_cannot_take_a_prototype_with_indexed_properties() {
    let mut realm = Realm::new();
    let arr = realm.new_array().unwrap();
    let proto = realm.new_object().unwrap();
    realm.put(proto, key("0"), text("x")).unwrap();
    let err = realm.set_prototype_of(arr, Some(proto)).unwrap_err();
    assert!(
        matches!(err, Abrupt::Unsupported(_)),
        "reported, not silently mishandled"
    );
}

// ---- arrays -----------------------------------------------------------------------------------

#[test]
fn holes_are_distinct_from_undefined() {
    let mut realm = Realm::new();
    let a = realm.new_array().unwrap();
    realm.put(a, PropKey::Index(0), JsValue::Undefined).unwrap();
    realm.put(a, PropKey::Index(2), num(1.0)).unwrap();

    assert_eq!(realm.array_length(a).unwrap(), 3);
    assert!(matches!(
        realm.array_element(a, 0).unwrap(),
        Some(JsValue::Undefined)
    ));
    assert!(
        realm.array_element(a, 1).unwrap().is_none(),
        "index 1 is a hole"
    );
    assert!(realm.has_own_property(a, &PropKey::Index(0)).unwrap());
    assert!(!realm.has_own_property(a, &PropKey::Index(1)).unwrap());
    assert_eq!(
        keys_as_text(&realm, a),
        ["0", "2"],
        "enumeration skips holes but keeps undefined elements"
    );
    assert!(matches!(
        realm.get(a, &PropKey::Index(1)).unwrap(),
        JsValue::Undefined
    ));
}

#[test]
fn length_tracks_writes_and_truncation_deletes_elements() {
    let mut realm = Realm::new();
    let a = realm
        .new_array_from(vec![num(1.0), num(2.0), num(3.0)])
        .unwrap();
    realm.put(a, PropKey::Index(5), num(9.0)).unwrap();
    assert_eq!(realm.array_length(a).unwrap(), 6);
    realm.array_set_length(a, &num(2.0)).unwrap();
    assert_eq!(realm.array_length(a).unwrap(), 2);
    assert!(realm.array_element(a, 2).unwrap().is_none());
    realm.array_set_length(a, &num(4.0)).unwrap();
    assert!(
        realm.array_element(a, 3).unwrap().is_none(),
        "growing length creates holes, not undefined"
    );
    assert_eq!(
        realm.get(a, &key("length")).unwrap().to_number_primitive(),
        Ok(4.0)
    );
    assert_eq!(
        realm
            .own_keys(a)
            .unwrap()
            .iter()
            .map(PropKey::display)
            .collect::<Vec<_>>(),
        ["0", "1", "length"]
    );
}

#[test]
fn an_invalid_length_is_a_range_error() {
    let mut realm = Realm::new();
    let a = realm.new_array().unwrap();
    for bad in [
        num(-1.0),
        num(1.5),
        num(f64::NAN),
        num(4294967296.0),
        text("abc"),
        JsValue::Undefined,
    ] {
        let err = realm.array_set_length(a, &bad).unwrap_err();
        assert_eq!(error_name(&mut realm, &err), "RangeError");
    }
    realm.array_set_length(a, &text("3")).unwrap();
    assert_eq!(
        realm.array_length(a).unwrap(),
        3,
        "a numeric string is a valid length"
    );
    realm.array_set_length(a, &num(4294967295.0)).unwrap();
    assert_eq!(realm.array_length(a).unwrap(), u32::MAX);
}

#[test]
fn push_pop_shift_unshift() {
    let mut realm = Realm::new();
    let a = realm.new_array().unwrap();
    assert_eq!(realm.array_push(a, &[num(1.0), num(2.0)]).unwrap(), 2.0);
    assert_eq!(realm.array_unshift(a, &[num(0.0), num(0.5)]).unwrap(), 4.0);
    // [0, 0.5, 1, 2]
    assert_eq!(as_number(&realm.array_shift(a).unwrap()), 0.0);
    assert_eq!(as_number(&realm.array_pop(a).unwrap()), 2.0);
    assert_eq!(realm.array_length(a).unwrap(), 2);
    assert_eq!(as_number(&realm.array_element(a, 0).unwrap().unwrap()), 0.5);
    assert_eq!(as_number(&realm.array_element(a, 1).unwrap().unwrap()), 1.0);

    let empty = realm.new_array().unwrap();
    assert!(matches!(
        realm.array_pop(empty).unwrap(),
        JsValue::Undefined
    ));
    assert!(matches!(
        realm.array_shift(empty).unwrap(),
        JsValue::Undefined
    ));
    assert_eq!(realm.array_length(empty).unwrap(), 0);
}

#[test]
fn shift_and_unshift_move_holes_with_their_neighbours() {
    let mut realm = Realm::new();
    let a = realm.new_array().unwrap();
    realm.put(a, PropKey::Index(0), num(10.0)).unwrap();
    realm.put(a, PropKey::Index(3), num(40.0)).unwrap();
    // [10, <hole>, <hole>, 40]
    realm.array_shift(a).unwrap();
    assert_eq!(realm.array_length(a).unwrap(), 3);
    assert_eq!(
        keys_as_text(&realm, a),
        ["2"],
        "the element moved from 3 to 2; indices 0 and 1 are holes"
    );
    realm.array_unshift(a, &[num(1.0)]).unwrap();
    assert_eq!(keys_as_text(&realm, a), ["0", "3"]);
    assert_eq!(realm.array_length(a).unwrap(), 4);
}

#[test]
fn a_distant_write_switches_to_sparse_storage_without_allocating_the_gap() {
    let mut realm = Realm::new();
    let a = realm.new_array().unwrap();
    realm.put(a, PropKey::Index(0), num(1.0)).unwrap();
    let before = realm.stats().bytes_in_use;
    realm.put(a, PropKey::Index(2_000_000), num(2.0)).unwrap();
    let grown = realm.stats().bytes_in_use.saturating_sub(before);
    assert!(realm.array_is_sparse(a).unwrap());
    assert_eq!(realm.array_length(a).unwrap(), 2_000_001);
    assert!(
        grown < 1024,
        "sparse write must not allocate the gap (charged {grown} bytes)"
    );
    assert_eq!(keys_as_text(&realm, a), ["0", "2000000"]);
    realm.array_set_length(a, &num(10.0)).unwrap();
    assert_eq!(keys_as_text(&realm, a), ["0"]);
    // The maximum valid index.
    realm
        .put(a, PropKey::Index(PropKey::MAX_INDEX), num(3.0))
        .unwrap();
    assert_eq!(realm.array_length(a).unwrap(), u32::MAX);
}

#[test]
fn array_elements_with_unusual_attributes_are_reported_unsupported() {
    let mut realm = Realm::new();
    let a = realm.new_array_from(vec![num(1.0)]).unwrap();
    let err = realm
        .define_own_property(
            a,
            PropKey::Index(0),
            PropertyDescriptor {
                writable: Some(false),
                ..Default::default()
            },
        )
        .unwrap_err();
    assert!(matches!(err, Abrupt::Unsupported(_)));
    // Defining a *new* element with only a value would create a non-writable one in JavaScript.
    let err = realm
        .define_own_property(
            a,
            PropKey::Index(1),
            PropertyDescriptor {
                value: Some(num(2.0)),
                ..Default::default()
            },
        )
        .unwrap_err();
    assert!(matches!(err, Abrupt::Unsupported(_)));
}

#[test]
fn shifting_a_non_extensible_array_follows_the_specification_algorithm() {
    // Expected values come from Node:
    //   "use strict"; const a = [10, , 30]; Object.preventExtensions(a); a.shift()
    //   -> TypeError; Object.keys(a) = ["2"]; a.length = 3   (index 0 was deleted before the throw)
    let mut realm = Realm::new();
    let a = realm.new_array().unwrap();
    realm.put(a, PropKey::Index(0), num(10.0)).unwrap();
    realm.put(a, PropKey::Index(2), num(30.0)).unwrap();
    realm.prevent_extensions(a).unwrap();
    let err = realm.array_shift(a).unwrap_err();
    assert_eq!(error_name(&mut realm, &err), "TypeError");
    assert_eq!(keys_as_text(&realm, a), ["2"]);
    assert_eq!(realm.array_length(a).unwrap(), 3);

    // Without holes nothing needs to be created, so it succeeds (Node: 10, ["0","1"], 2).
    let b = realm
        .new_array_from(vec![num(10.0), num(20.0), num(30.0)])
        .unwrap();
    realm.prevent_extensions(b).unwrap();
    assert_eq!(as_number(&realm.array_shift(b).unwrap()), 10.0);
    assert_eq!(keys_as_text(&realm, b), ["0", "1"]);
    assert_eq!(realm.array_length(b).unwrap(), 2);
}

#[test]
fn a_non_extensible_array_rejects_new_elements() {
    let mut realm = Realm::new();
    let a = realm.new_array_from(vec![num(1.0)]).unwrap();
    realm.prevent_extensions(a).unwrap();
    let err = realm.array_push(a, &[num(2.0)]).unwrap_err();
    assert_eq!(error_name(&mut realm, &err), "TypeError");
    assert!(!realm.set(a, PropKey::Index(5), num(1.0)).unwrap());
    realm.put(a, PropKey::Index(0), num(9.0)).unwrap();
    assert_eq!(as_number(&realm.array_pop(a).unwrap()), 9.0);
}

// ---- functions and closures ---------------------------------------------------------------------

const CODE_COUNTER: CodeId = CodeId(1);
const CODE_FORTY_TWO: CodeId = CodeId(2);
const CODE_STORE_V: CodeId = CodeId(3);
const CODE_RECURSE: CodeId = CodeId(4);
const CODE_READ_X: CodeId = CodeId(5);

fn dispatch(realm: &mut Realm, call: &CallContext<'_>) -> JsResult<JsValue> {
    match call.code {
        CODE_COUNTER => {
            let env = call.env.expect("counter closes over a scope");
            let n = as_number(&realm.scope_get(env, 0, 0)?);
            realm.scope_set(env, 0, 0, num(n + 1.0))?;
            Ok(num(n + 1.0))
        }
        CODE_FORTY_TWO => Ok(num(42.0)),
        CODE_STORE_V => {
            if let JsValue::Object(this) = call.this {
                realm.put(
                    *this,
                    key("_v"),
                    call.args.first().cloned().unwrap_or(JsValue::Undefined),
                )?;
            }
            Ok(JsValue::Undefined)
        }
        CODE_RECURSE => realm.call(&JsValue::Object(call.function), JsValue::Undefined, &[]),
        CODE_READ_X => match call.this {
            JsValue::Object(this) => realm.get(*this, &key("x")),
            _ => Ok(JsValue::Undefined),
        },
        other => panic!("unknown code {other:?}"),
    }
}

fn function(realm: &mut Realm, code: CodeId, env: Option<ObjectId>) -> ObjectId {
    realm
        .new_function(FunctionSpec {
            code,
            env,
            name: JsString::empty(),
            length: 0,
            kind: FunctionKind::Arrow,
        })
        .unwrap()
}

#[test]
fn function_identity_aliases_and_properties() {
    let mut realm = Realm::new();
    let f = function(&mut realm, CODE_FORTY_TWO, None);
    let g = function(&mut realm, CODE_FORTY_TWO, None);
    let alias = f;
    assert!(strict_equals(&JsValue::Object(f), &JsValue::Object(alias)));
    assert!(
        !strict_equals(&JsValue::Object(f), &JsValue::Object(g)),
        "same code, different functions"
    );
    assert_eq!(realm.type_of(&JsValue::Object(f)).unwrap(), "function");
    let plain = realm.new_object().unwrap();
    assert_eq!(realm.type_of(&JsValue::Object(plain)).unwrap(), "object");

    realm.put(f, key("tag"), text("t")).unwrap();
    assert!(
        matches!(realm.get(alias, &key("tag")).unwrap(), JsValue::String(_)),
        "properties are shared through aliases"
    );
    assert!(matches!(
        realm.get(g, &key("tag")).unwrap(),
        JsValue::Undefined
    ));

    assert_eq!(
        keys_as_text(&realm, f),
        ["tag"],
        "length and name are not enumerable"
    );
    let own: Vec<String> = realm
        .own_keys(f)
        .unwrap()
        .iter()
        .map(PropKey::display)
        .collect();
    assert_eq!(own, ["length", "name", "tag"]);
    assert!(
        !realm.set(f, key("length"), num(5.0)).unwrap(),
        "length is not writable"
    );
}

#[test]
fn closures_share_captured_mutable_bindings_by_reference() {
    let mut realm = Realm::new();
    realm.set_dispatcher(dispatch);
    let scope = realm.new_scope(None, 1).unwrap();
    realm.scope_initialize(scope, 0, num(0.0)).unwrap();
    let a = function(&mut realm, CODE_COUNTER, Some(scope));
    let b = function(&mut realm, CODE_COUNTER, Some(scope));

    assert_eq!(
        as_number(
            &realm
                .call(&JsValue::Object(a), JsValue::Undefined, &[])
                .unwrap()
        ),
        1.0
    );
    assert_eq!(
        as_number(
            &realm
                .call(&JsValue::Object(b), JsValue::Undefined, &[])
                .unwrap()
        ),
        2.0
    );
    assert_eq!(
        as_number(
            &realm
                .call(&JsValue::Object(a), JsValue::Undefined, &[])
                .unwrap()
        ),
        3.0
    );
    assert_eq!(as_number(&realm.scope_get(scope, 0, 0).unwrap()), 3.0);

    let other = realm.new_scope(None, 1).unwrap();
    realm.scope_initialize(other, 0, num(100.0)).unwrap();
    let c = function(&mut realm, CODE_COUNTER, Some(other));
    assert_eq!(
        as_number(
            &realm
                .call(&JsValue::Object(c), JsValue::Undefined, &[])
                .unwrap()
        ),
        101.0
    );
    assert_eq!(
        as_number(&realm.scope_get(scope, 0, 0).unwrap()),
        3.0,
        "separate scopes stay separate"
    );
}

#[test]
fn nested_scopes_resolve_by_depth_and_enforce_the_temporal_dead_zone() {
    let mut realm = Realm::new();
    let outer = realm.new_scope(None, 1).unwrap();
    let inner = realm.new_scope(Some(outer), 1).unwrap();
    realm.scope_initialize(outer, 0, num(7.0)).unwrap();
    assert_eq!(as_number(&realm.scope_get(inner, 1, 0).unwrap()), 7.0);
    realm.scope_set(inner, 1, 0, num(8.0)).unwrap();
    assert_eq!(as_number(&realm.scope_get(outer, 0, 0).unwrap()), 8.0);

    let err = realm.scope_get(inner, 0, 0).unwrap_err();
    assert_eq!(error_name(&mut realm, &err), "ReferenceError");
    let err = realm.scope_set(inner, 0, 0, num(1.0)).unwrap_err();
    assert_eq!(error_name(&mut realm, &err), "ReferenceError");
    realm.scope_initialize(inner, 0, num(1.0)).unwrap();
    assert_eq!(as_number(&realm.scope_get(inner, 0, 0).unwrap()), 1.0);
    assert!(
        matches!(realm.scope_get(inner, 5, 0), Err(Abrupt::Unsupported(_))),
        "a bad depth is reported, not undefined"
    );
}

#[test]
fn accessors_run_native_getters_and_setters_with_the_right_receiver() {
    let mut realm = Realm::new();
    realm.set_dispatcher(dispatch);
    let getter = function(&mut realm, CODE_FORTY_TWO, None);
    let setter = function(&mut realm, CODE_STORE_V, None);
    let o = realm.new_object().unwrap();
    realm
        .define_own_property(
            o,
            key("p"),
            PropertyDescriptor {
                get: Some(Some(getter)),
                set: Some(Some(setter)),
                enumerable: Some(true),
                configurable: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(as_number(&realm.get(o, &key("p")).unwrap()), 42.0);
    realm.put(o, key("p"), num(5.0)).unwrap();
    assert_eq!(
        as_number(&realm.get(o, &key("_v")).unwrap()),
        5.0,
        "the setter ran with this = o"
    );

    let derived = realm.new_object_with_prototype(Some(o)).unwrap();
    realm.put(derived, key("p"), num(6.0)).unwrap();
    assert_eq!(
        as_number(&realm.get(derived, &key("_v")).unwrap()),
        6.0,
        "inherited setter receives the derived object"
    );
    assert!(
        realm.has_own_property(o, &key("p")).unwrap(),
        "the accessor stays on the prototype"
    );

    let read_x = function(&mut realm, CODE_READ_X, None);
    let reader = realm.new_object().unwrap();
    realm
        .define_own_property(
            reader,
            key("x2"),
            PropertyDescriptor {
                get: Some(Some(read_x)),
                enumerable: Some(true),
                configurable: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    realm.put(reader, key("x"), num(11.0)).unwrap();
    assert_eq!(
        as_number(&realm.get(reader, &key("x2")).unwrap()),
        11.0,
        "a getter sees this = the receiver"
    );

    let get_only = realm.new_object().unwrap();
    realm
        .define_own_property(
            get_only,
            key("p"),
            PropertyDescriptor {
                get: Some(Some(getter)),
                enumerable: Some(true),
                configurable: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(
        !realm.set(get_only, key("p"), num(1.0)).unwrap(),
        "no setter: assignment is rejected"
    );
}

#[test]
fn calling_a_non_function_or_without_a_dispatcher_is_explicit() {
    let mut realm = Realm::new();
    let o = realm.new_object().unwrap();
    let err = realm
        .call(&JsValue::Object(o), JsValue::Undefined, &[])
        .unwrap_err();
    assert_eq!(error_name(&mut realm, &err), "TypeError");
    let err = realm.call(&num(1.0), JsValue::Undefined, &[]).unwrap_err();
    assert_eq!(error_name(&mut realm, &err), "TypeError");

    let f = function(&mut realm, CODE_FORTY_TWO, None);
    let err = realm
        .call(&JsValue::Object(f), JsValue::Undefined, &[])
        .unwrap_err();
    assert!(
        matches!(err, Abrupt::Unsupported(_)),
        "no dispatcher registered: never a silent undefined"
    );
}

#[test]
fn runaway_recursion_throws_a_range_error_with_a_code() {
    let mut realm = Realm::with_config(RealmConfig {
        max_call_depth: 50,
        ..Default::default()
    });
    realm.set_dispatcher(dispatch);
    let f = function(&mut realm, CODE_RECURSE, None);
    let err = realm
        .call(&JsValue::Object(f), JsValue::Undefined, &[])
        .unwrap_err();
    assert_eq!(error_name(&mut realm, &err), "RangeError");
    assert_eq!(
        error_code(&mut realm, &err).as_deref(),
        Some(codes::CALL_DEPTH)
    );
    assert_eq!(realm.call_depth(), 0, "the depth counter unwinds");
}

// ---- errors: five separate channels -----------------------------------------------------------

#[test]
fn stale_handles_are_engine_errors_that_javascript_cannot_catch() {
    let mut realm = Realm::new();
    let o = realm.new_object().unwrap();
    realm.free_object(o).unwrap();
    let err = realm.get(o, &key("x")).unwrap_err();
    assert!(matches!(err, Abrupt::InvalidHandle(HeapError::Stale(_))));
    assert!(!err.is_catchable());
    assert!(matches!(
        realm.into_exception(err),
        Err(Abrupt::InvalidHandle(_))
    ));
}

#[test]
fn unsupported_and_memory_limit_become_coded_exceptions_on_request() {
    let mut realm = Realm::new();
    let u = Abrupt::unsupported("something PingNative does not do");
    let thrown = realm.into_exception(u).unwrap();
    let id = obj(&thrown);
    assert_eq!(
        realm
            .get(id, &key("code"))
            .unwrap()
            .to_string_primitive()
            .unwrap()
            .to_string_lossy(),
        codes::UNSUPPORTED_OPERATION
    );
    assert_eq!(
        realm
            .get(id, &key("name"))
            .unwrap()
            .to_string_primitive()
            .unwrap()
            .to_string_lossy(),
        "TypeError"
    );

    let m = Abrupt::MemoryLimit(MemoryLimit {
        kind: LimitKind::Bytes,
        limit: 1,
        in_use: 1,
        requested: 1,
    });
    let thrown = realm.into_exception(m).unwrap();
    let id = obj(&thrown);
    assert_eq!(
        realm
            .get(id, &key("code"))
            .unwrap()
            .to_string_primitive()
            .unwrap()
            .to_string_lossy(),
        codes::MEMORY_LIMIT
    );
    assert_eq!(
        realm
            .get(id, &key("name"))
            .unwrap()
            .to_string_primitive()
            .unwrap()
            .to_string_lossy(),
        "RangeError"
    );
}

#[test]
fn loose_equality_with_an_object_is_reported_unsupported_not_guessed() {
    let mut realm = Realm::new();
    let o = realm.new_object().unwrap();
    let r = loose_equals(&mut realm, &JsValue::Object(o), &num(1.0));
    assert!(matches!(r, Err(Abrupt::Unsupported(_))));
    // Object versus object and null/undefined need no coercion.
    let p = realm.new_object().unwrap();
    assert!(!loose_equals(&mut realm, &JsValue::Object(o), &JsValue::Object(p)).unwrap());
    assert!(loose_equals(&mut realm, &JsValue::Object(o), &JsValue::Object(o)).unwrap());
    assert!(!loose_equals(&mut realm, &JsValue::Object(o), &JsValue::Null).unwrap());
}

#[test]
fn the_object_limit_refuses_allocation_with_a_memory_limit_error() {
    let intrinsics = Realm::new().stats().live_objects;
    let mut realm = Realm::with_config(RealmConfig {
        limits: Limits {
            max_objects: intrinsics + 3,
            max_bytes: usize::MAX,
        },
        ..Default::default()
    });
    let mut scope = realm.root_scope();
    for _ in 0..3 {
        let o = scope.realm().new_object().unwrap();
        scope.root_object(o);
    }
    let err = scope.realm().new_object().unwrap_err();
    assert!(matches!(
        err,
        Abrupt::MemoryLimit(MemoryLimit {
            kind: LimitKind::Objects,
            ..
        })
    ));
    assert_eq!(
        scope.realm().stats().live_objects,
        intrinsics + 3,
        "the failed allocation changed nothing"
    );
}

#[test]
fn the_byte_limit_stops_growth_and_leaves_the_object_unchanged() {
    let base = Realm::new().stats().bytes_in_use;
    let mut realm = Realm::with_config(RealmConfig {
        limits: Limits {
            max_objects: usize::MAX,
            max_bytes: base + 4096,
        },
        ..Default::default()
    });
    let a = realm.new_array().unwrap();
    let mut pushed = 0u32;
    let err = loop {
        match realm.array_push(a, &[num(f64::from(pushed))]) {
            Ok(_) => pushed += 1,
            Err(e) => break e,
        }
        assert!(pushed < 10_000, "the limit never triggered");
    };
    assert!(matches!(
        err,
        Abrupt::MemoryLimit(MemoryLimit {
            kind: LimitKind::Bytes,
            ..
        })
    ));
    assert_eq!(
        realm.array_length(a).unwrap(),
        pushed,
        "a refused push does not change the array"
    );
    assert!(
        pushed > 100,
        "a 4 KiB budget should hold a few hundred 16-byte slots"
    );
    assert!(realm.stats().bytes_in_use <= base + 4096);
}

#[test]
fn property_growth_is_charged_against_the_byte_limit() {
    let base = Realm::new().stats().bytes_in_use;
    let mut realm = Realm::with_config(RealmConfig {
        limits: Limits {
            max_objects: usize::MAX,
            max_bytes: base + 4096,
        },
        ..Default::default()
    });
    let o = realm.new_object().unwrap();
    let mut added = 0;
    let err = loop {
        match realm.put(o, key(&format!("k{added}")), num(1.0)) {
            Ok(()) => added += 1,
            Err(e) => break e,
        }
        assert!(added < 10_000, "the limit never triggered");
    };
    assert!(matches!(
        err,
        Abrupt::MemoryLimit(MemoryLimit {
            kind: LimitKind::Bytes,
            ..
        })
    ));
    assert!(
        added > 10,
        "a 4 KiB budget should hold more than a few properties (held {added})"
    );
    assert_eq!(
        realm.enumerable_own_keys(o).unwrap().len(),
        added,
        "the refused property was not added"
    );
    assert!(realm.stats().bytes_in_use <= base + 4096);
}

#[test]
fn freeing_returns_bytes_and_a_reused_slot_does_not_alias_the_old_handle() {
    let mut realm = Realm::new();
    let before = realm.stats();
    let o = realm.new_object().unwrap();
    realm.put(o, key("a"), num(1.0)).unwrap();
    let grown = realm.stats().bytes_in_use;
    assert!(grown > before.bytes_in_use);
    realm.free_object(o).unwrap();
    assert_eq!(realm.stats().object_bytes, before.object_bytes);

    let fresh = realm.new_object().unwrap();
    assert_eq!(fresh.index(), o.index());
    assert_ne!(fresh, o);
    assert!(
        realm.get(o, &key("a")).is_err(),
        "the stale handle cannot read the new object"
    );
    assert!(matches!(
        realm.get(fresh, &key("a")).unwrap(),
        JsValue::Undefined
    ));
}

// ---- tracing (preparation for M3) ---------------------------------------------------------------

#[test]
fn trace_reports_every_reference_an_object_holds() {
    let mut realm = Realm::new();
    let proto = realm.new_object().unwrap();
    let o = realm.new_object_with_prototype(Some(proto)).unwrap();
    let in_prop = realm.new_object().unwrap();
    let in_array = realm.new_object().unwrap();
    let getter = function(&mut realm, CODE_FORTY_TWO, None);
    let arr = realm
        .new_array_from(vec![JsValue::Object(in_array), num(1.0)])
        .unwrap();
    realm.put(o, key("p"), JsValue::Object(in_prop)).unwrap();
    realm.put(o, key("arr"), JsValue::Object(arr)).unwrap();
    realm
        .define_own_property(
            o,
            key("acc"),
            PropertyDescriptor {
                get: Some(Some(getter)),
                enumerable: Some(true),
                configurable: Some(true),
                ..Default::default()
            },
        )
        .unwrap();

    let refs_of = |realm: &Realm, id: ObjectId| {
        let mut v = Vec::new();
        realm.heap().get(id).unwrap().trace(&mut |r| v.push(r));
        v
    };
    let refs = refs_of(&realm, o);
    for expected in [proto, in_prop, arr, getter] {
        assert!(refs.contains(&expected), "missing {expected:?}");
    }
    assert!(
        !refs.contains(&in_array),
        "an object does not report its grandchildren"
    );
    assert_eq!(
        refs_of(&realm, arr),
        vec![realm.intrinsics().array_prototype, in_array]
    );

    let scope = realm.new_scope(None, 1).unwrap();
    let inner = realm.new_scope(Some(scope), 1).unwrap();
    realm
        .scope_initialize(inner, 0, JsValue::Object(in_prop))
        .unwrap();
    let f = function(&mut realm, CODE_COUNTER, Some(inner));
    assert!(refs_of(&realm, inner).contains(&scope) && refs_of(&realm, inner).contains(&in_prop));
    assert!(refs_of(&realm, f).contains(&inner));
}
