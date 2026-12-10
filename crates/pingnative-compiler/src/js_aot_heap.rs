// M5.1 + M5.2: Primitive, Object, and Array AOT code generation targeting `pingnative_js_runtime`.
// This module is included from `js_aot.rs` so `JsAotBundle`, `JsFuncIr`,
// `JsStmt`, `JsExpr`, `JsBinOp`, `JsPattern`, etc. are directly in scope.

pub fn emit_rust_js_bundle_heap(bundle: &JsAotBundle) -> Result<String, String> {
    let mut out = String::from(
        r#"// --- PingNative Heap Semantics Runtime Bridge (M5.1 + M5.2) ---
struct __PingNoObjCoercion;
impl pingnative_js_runtime::equality::ObjectCoercion for __PingNoObjCoercion {
    type Error = String;
    fn to_primitive(
        &mut self,
        _object: pingnative_js_runtime::ObjectId,
        _hint: pingnative_js_runtime::value::PrimitiveHint,
    ) -> Result<pingnative_js_runtime::JsValue, Self::Error> {
        Err("PING-E1310: Object-to-primitive coercion in `==` requires M5.3+ valueOf/toString".to_string())
    }
}

#[allow(dead_code)]
fn __ping_new_heap_realm() -> pingnative_js_runtime::Realm {
    let mut realm = pingnative_js_runtime::Realm::new();
    // M5.2: Keep automatic GC suppressed until M5.5 full root tracking is complete.
    let mut cfg = realm.gc_config();
    cfg.auto_collect = false;
    realm.set_gc_config(cfg);
    realm
}

#[allow(dead_code)]
fn __ping_heap_from_state(v: &StateValue) -> pingnative_js_runtime::JsValue {
    match v {
        StateValue::Null => pingnative_js_runtime::JsValue::Null,
        StateValue::Bool(b) => pingnative_js_runtime::JsValue::Bool(*b),
        StateValue::Int(i) => pingnative_js_runtime::JsValue::Number(*i as f64),
        StateValue::Float(f) => pingnative_js_runtime::JsValue::Number(*f),
        StateValue::Text(s) => pingnative_js_runtime::JsValue::string(s),
        StateValue::Array(_) | StateValue::Object(_) => pingnative_js_runtime::JsValue::Undefined,
    }
}

#[allow(dead_code)]
fn __ping_heap_to_state(v: pingnative_js_runtime::JsValue) -> Result<StateValue, String> {
    match v {
        pingnative_js_runtime::JsValue::Undefined | pingnative_js_runtime::JsValue::Null => {
            Ok(StateValue::Null)
        }
        pingnative_js_runtime::JsValue::Bool(b) => Ok(StateValue::Bool(b)),
        pingnative_js_runtime::JsValue::Number(n) => {
            if n.is_finite()
                && n.fract() == 0.0
                && n >= (i64::MIN as f64)
                && n <= (i64::MAX as f64)
                && !(n == 0.0 && n.is_sign_negative())
            {
                Ok(StateValue::Int(n as i64))
            } else {
                Ok(StateValue::Float(n))
            }
        }
        pingnative_js_runtime::JsValue::String(s) => Ok(StateValue::Text(s.to_string_lossy())),
        pingnative_js_runtime::JsValue::Symbol(_) => {
            Err("PING-E1310: Symbol value cannot cross StateValue boundary".to_string())
        }
        pingnative_js_runtime::JsValue::Object(_) => {
            Err("PING-E1310: Object handle cannot cross StateValue boundary".to_string())
        }
    }
}

#[allow(dead_code)]
fn __ping_heap_typeof(
    realm: &pingnative_js_runtime::Realm,
    v: &pingnative_js_runtime::JsValue,
) -> Result<&'static str, String> {
    realm.type_of(v).map_err(|e| format!("PING-E1310: {e:?}"))
}

#[allow(dead_code)]
fn __ping_heap_to_number(v: &pingnative_js_runtime::JsValue) -> Result<f64, String> {
    v.to_number_primitive().map_err(|e| format!("PING-E1310: {e:?}"))
}

#[allow(dead_code)]
fn __ping_heap_to_string(
    v: &pingnative_js_runtime::JsValue,
) -> Result<pingnative_js_runtime::JsString, String> {
    v.to_string_primitive().map_err(|e| format!("PING-E1310: {e:?}"))
}

#[allow(dead_code)]
fn __ping_heap_to_prop_key(
    v: &pingnative_js_runtime::JsValue,
) -> Result<pingnative_js_runtime::property::PropKey, String> {
    use pingnative_js_runtime::property::PropKey;
    use pingnative_js_runtime::JsValue;
    match v {
        JsValue::Number(n) => Ok(PropKey::from_number(*n)),
        JsValue::String(s) => Ok(PropKey::from_js_string(s)),
        JsValue::Symbol(sym) => Ok(PropKey::Symbol(*sym)),
        JsValue::Undefined | JsValue::Null | JsValue::Bool(_) => {
            Ok(PropKey::from_js_string(&__ping_heap_to_string(v)?))
        }
        JsValue::Object(_) => Err("PING-E1310: Object as property key requires ToPrimitive (M5.3+)".to_string()),
    }
}

#[allow(dead_code)]
fn __ping_heap_prop_key_to_js(k: &pingnative_js_runtime::property::PropKey) -> pingnative_js_runtime::JsValue {
    use pingnative_js_runtime::property::PropKey;
    use pingnative_js_runtime::JsValue;
    match k {
        PropKey::Index(i) => JsValue::string(&i.to_string()),
        PropKey::String(s) => JsValue::String(s.clone()),
        PropKey::Symbol(sym) => JsValue::Symbol(*sym),
    }
}

#[allow(dead_code)]
fn __ping_heap_get_prop(
    realm: &mut pingnative_js_runtime::Realm,
    target: &pingnative_js_runtime::JsValue,
    prop: &str,
) -> Result<pingnative_js_runtime::JsValue, String> {
    use pingnative_js_runtime::property::PropKey;
    use pingnative_js_runtime::JsValue;
    match target {
        JsValue::Object(id) => realm
            .get(*id, &PropKey::named(prop))
            .map_err(|e| format!("PING-E1310: {e:?}")),
        JsValue::String(s) if prop == "length" => Ok(JsValue::Number(s.len() as f64)),
        JsValue::Null | JsValue::Undefined => {
            Err(format!("PING-E1310: TypeError: Cannot read properties of null/undefined (reading '{prop}')"))
        }
        _ => Ok(JsValue::Undefined),
    }
}

#[allow(dead_code)]
fn __ping_heap_get_index(
    realm: &mut pingnative_js_runtime::Realm,
    target: &pingnative_js_runtime::JsValue,
    index: &pingnative_js_runtime::JsValue,
) -> Result<pingnative_js_runtime::JsValue, String> {
    use pingnative_js_runtime::JsValue;
    match target {
        JsValue::Object(id) => {
            let pk = __ping_heap_to_prop_key(index)?;
            realm.get(*id, &pk).map_err(|e| format!("PING-E1310: {e:?}"))
        }
        JsValue::String(s) => {
            let idx = __ping_heap_to_number(index)?;
            if idx.is_finite() && idx.fract() == 0.0 && idx >= 0.0 {
                let ui = idx as usize;
                if let Some(u) = s.code_unit_at(ui) {
                    return Ok(JsValue::String(pingnative_js_runtime::JsString::from_code_units(&[u])));
                }
            }
            Ok(JsValue::Undefined)
        }
        JsValue::Null | JsValue::Undefined => {
            Err("PING-E1310: TypeError: Cannot read properties of null/undefined".to_string())
        }
        _ => Ok(JsValue::Undefined),
    }
}

#[allow(dead_code)]
fn __ping_heap_set_prop(
    realm: &mut pingnative_js_runtime::Realm,
    target: &pingnative_js_runtime::JsValue,
    prop: &str,
    val: pingnative_js_runtime::JsValue,
) -> Result<pingnative_js_runtime::JsValue, String> {
    use pingnative_js_runtime::property::PropKey;
    use pingnative_js_runtime::JsValue;
    match target {
        JsValue::Object(id) => {
            realm
                .set(*id, PropKey::named(prop), val.clone())
                .map_err(|e| format!("PING-E1310: {e:?}"))?;
            Ok(val)
        }
        _ => Err(format!("PING-E1310: TypeError: Cannot set property '{prop}' of non-object")),
    }
}

#[allow(dead_code)]
fn __ping_heap_set_index(
    realm: &mut pingnative_js_runtime::Realm,
    target: &pingnative_js_runtime::JsValue,
    index: &pingnative_js_runtime::JsValue,
    val: pingnative_js_runtime::JsValue,
) -> Result<pingnative_js_runtime::JsValue, String> {
    use pingnative_js_runtime::JsValue;
    match target {
        JsValue::Object(id) => {
            let pk = __ping_heap_to_prop_key(index)?;
            realm
                .set(*id, pk, val.clone())
                .map_err(|e| format!("PING-E1310: {e:?}"))?;
            Ok(val)
        }
        _ => Err("PING-E1310: TypeError: Cannot set index of non-object".to_string()),
    }
}

#[allow(dead_code)]
fn __ping_heap_delete_prop(
    realm: &mut pingnative_js_runtime::Realm,
    target: &pingnative_js_runtime::JsValue,
    pk: &pingnative_js_runtime::property::PropKey,
) -> Result<pingnative_js_runtime::JsValue, String> {
    use pingnative_js_runtime::property::PropKey;
    use pingnative_js_runtime::JsValue;
    match target {
        JsValue::Object(id) => {
            let deleted = if realm.is_array(*id).unwrap_or(false) {
                if let PropKey::Index(idx) = pk {
                    realm.array_delete(*id, *idx).map_err(|e| format!("PING-E1310: {e:?}"))?
                } else {
                    realm.delete(*id, pk).map_err(|e| format!("PING-E1310: {e:?}"))?
                }
            } else {
                realm.delete(*id, pk).map_err(|e| format!("PING-E1310: {e:?}"))?
            };
            Ok(JsValue::Bool(deleted))
        }
        _ => Ok(JsValue::Bool(true)),
    }
}

#[allow(dead_code)]
fn __ping_heap_spread_obj(
    realm: &mut pingnative_js_runtime::Realm,
    dst: pingnative_js_runtime::ObjectId,
    src: &pingnative_js_runtime::JsValue,
) -> Result<(), String> {
    use pingnative_js_runtime::JsValue;
    match src {
        JsValue::Undefined | JsValue::Null => Ok(()),
        JsValue::Object(src_id) => {
            let keys = realm
                .enumerable_own_keys(*src_id)
                .map_err(|e| format!("PING-E1310: {e:?}"))?;
            for k in keys {
                let v = realm.get(*src_id, &k).map_err(|e| format!("PING-E1310: {e:?}"))?;
                realm
                    .create_data_property(dst, k, v)
                    .map_err(|e| format!("PING-E1310: {e:?}"))?;
            }
            Ok(())
        }
        _ => Err("PING-E1310: object spread on non-object requires M5.3+".to_string()),
    }
}

#[allow(dead_code)]
fn __ping_heap_spread_arr(
    realm: &mut pingnative_js_runtime::Realm,
    dst: pingnative_js_runtime::ObjectId,
    idx: &mut u32,
    src: &pingnative_js_runtime::JsValue,
) -> Result<(), String> {
    use pingnative_js_runtime::property::PropKey;
    use pingnative_js_runtime::JsValue;
    match src {
        JsValue::Object(src_id) if realm.is_array(*src_id).unwrap_or(false) => {
            let len = realm.array_length(*src_id).map_err(|e| format!("PING-E1310: {e:?}"))?;
            for i in 0..len {
                let v = realm
                    .get(*src_id, &PropKey::Index(i))
                    .map_err(|e| format!("PING-E1310: {e:?}"))?;
                realm
                    .set(dst, PropKey::Index(*idx), v)
                    .map_err(|e| format!("PING-E1310: {e:?}"))?;
                *idx += 1;
            }
            Ok(())
        }
        JsValue::String(s) => {
            for cp in s.code_points() {
                if let Some(sub) = pingnative_js_runtime::JsString::from_code_point(cp) {
                    realm
                        .set(dst, PropKey::Index(*idx), JsValue::String(sub))
                        .map_err(|e| format!("PING-E1310: {e:?}"))?;
                    *idx += 1;
                }
            }
            Ok(())
        }
        _ => Err("PING-E1310: array spread requires array or string in M5.2".to_string()),
    }
}

#[allow(dead_code)]
fn __ping_heap_add(
    l: &pingnative_js_runtime::JsValue,
    r: &pingnative_js_runtime::JsValue,
) -> Result<pingnative_js_runtime::JsValue, String> {
    if matches!(l, pingnative_js_runtime::JsValue::String(_))
        || matches!(r, pingnative_js_runtime::JsValue::String(_))
    {
        let ls = __ping_heap_to_string(l)?;
        let rs = __ping_heap_to_string(r)?;
        Ok(pingnative_js_runtime::JsValue::String(ls.concat(&rs)))
    } else {
        Ok(pingnative_js_runtime::JsValue::Number(
            __ping_heap_to_number(l)? + __ping_heap_to_number(r)?,
        ))
    }
}

#[allow(dead_code)]
fn __ping_heap_cmp_lt(
    l: &pingnative_js_runtime::JsValue,
    r: &pingnative_js_runtime::JsValue,
) -> Result<(bool, bool, bool), String> {
    if let (
        pingnative_js_runtime::JsValue::String(ls),
        pingnative_js_runtime::JsValue::String(rs),
    ) = (l, r)
    {
        let ord = ls.code_units().cmp(rs.code_units());
        Ok((ord == std::cmp::Ordering::Less, ord == std::cmp::Ordering::Equal, false))
    } else {
        let ln = __ping_heap_to_number(l)?;
        let rn = __ping_heap_to_number(r)?;
        if ln.is_nan() || rn.is_nan() {
            Ok((false, false, true))
        } else {
            Ok((ln < rn, ln == rn, false))
        }
    }
}

#[allow(dead_code)]
fn __ping_heap_binop(
    realm: &pingnative_js_runtime::Realm,
    op: &str,
    l: &pingnative_js_runtime::JsValue,
    r: &pingnative_js_runtime::JsValue,
) -> Result<pingnative_js_runtime::JsValue, String> {
    use pingnative_js_runtime::{equality, number, JsValue};
    match op {
        "===" => Ok(JsValue::Bool(equality::strict_equals(l, r))),
        "!==" => Ok(JsValue::Bool(!equality::strict_equals(l, r))),
        "==" => Ok(JsValue::Bool(equality::loose_equals(&mut __PingNoObjCoercion, l, r)?)),
        "!=" => Ok(JsValue::Bool(!equality::loose_equals(&mut __PingNoObjCoercion, l, r)?)),
        "in" => match r {
            JsValue::Object(id) => {
                let pk = __ping_heap_to_prop_key(l)?;
                Ok(JsValue::Bool(
                    realm
                        .has_property(*id, &pk)
                        .map_err(|e| format!("PING-E1310: {e:?}"))?,
                ))
            }
            _ => Err("PING-E1310: TypeError: Cannot use 'in' operator on non-object".to_string()),
        },
        "+" => __ping_heap_add(l, r),
        "-" => Ok(JsValue::Number(__ping_heap_to_number(l)? - __ping_heap_to_number(r)?)),
        "*" => Ok(JsValue::Number(__ping_heap_to_number(l)? * __ping_heap_to_number(r)?)),
        "/" => Ok(JsValue::Number(__ping_heap_to_number(l)? / __ping_heap_to_number(r)?)),
        "%" => Ok(JsValue::Number(number::remainder(
            __ping_heap_to_number(l)?,
            __ping_heap_to_number(r)?,
        ))),
        "**" => Ok(JsValue::Number(number::exponentiate(
            __ping_heap_to_number(l)?,
            __ping_heap_to_number(r)?,
        ))),
        "<" => {
            let (lt, _, nan) = __ping_heap_cmp_lt(l, r)?;
            Ok(JsValue::Bool(!nan && lt))
        }
        "<=" => {
            let (lt, eq, nan) = __ping_heap_cmp_lt(l, r)?;
            Ok(JsValue::Bool(!nan && (lt || eq)))
        }
        ">" => {
            let (lt, eq, nan) = __ping_heap_cmp_lt(l, r)?;
            Ok(JsValue::Bool(!nan && !lt && !eq))
        }
        ">=" => {
            let (lt, _, nan) = __ping_heap_cmp_lt(l, r)?;
            Ok(JsValue::Bool(!nan && !lt))
        }
        "&" => Ok(JsValue::Number(
            (number::to_int32(__ping_heap_to_number(l)?) & number::to_int32(__ping_heap_to_number(r)?)) as f64,
        )),
        "|" => Ok(JsValue::Number(
            (number::to_int32(__ping_heap_to_number(l)?) | number::to_int32(__ping_heap_to_number(r)?)) as f64,
        )),
        "^" => Ok(JsValue::Number(
            (number::to_int32(__ping_heap_to_number(l)?) ^ number::to_int32(__ping_heap_to_number(r)?)) as f64,
        )),
        "<<" => {
            let shift = number::to_uint32(__ping_heap_to_number(r)?) & 0x1f;
            Ok(JsValue::Number(
                number::to_int32(__ping_heap_to_number(l)?).wrapping_shl(shift) as f64,
            ))
        }
        ">>" => {
            let shift = number::to_uint32(__ping_heap_to_number(r)?) & 0x1f;
            Ok(JsValue::Number(
                number::to_int32(__ping_heap_to_number(l)?).wrapping_shr(shift) as f64,
            ))
        }
        ">>>" => {
            let shift = number::to_uint32(__ping_heap_to_number(r)?) & 0x1f;
            Ok(JsValue::Number(
                number::to_uint32(__ping_heap_to_number(l)?).wrapping_shr(shift) as f64,
            ))
        }
        other => Err(format!("PING-E1310: unsupported binary operator `{other}` in heap M5.2")),
    }
}

#[allow(dead_code)]
fn __ping_heap_join_array_id(
    realm: &mut pingnative_js_runtime::Realm,
    id: pingnative_js_runtime::ObjectId,
    sep: &pingnative_js_runtime::JsValue,
) -> Result<pingnative_js_runtime::JsValue, String> {
    use pingnative_js_runtime::property::PropKey;
    use pingnative_js_runtime::JsValue;
    let sep_str = match sep {
        JsValue::Undefined => pingnative_js_runtime::JsString::new(","),
        other => __ping_heap_to_string(other)?,
    };
    let len = realm
        .get(id, &PropKey::named("length"))
        .map_err(|e| format!("PING-E1310: {e:?}"))?;
    let len_n = __ping_heap_to_number(&len)?;
    let len_u = if len_n.is_finite() && len_n > 0.0 {
        len_n as u32
    } else {
        0
    };
    let mut acc = pingnative_js_runtime::JsString::empty();
    for i in 0..len_u {
        if i > 0 {
            acc = acc.concat(&sep_str);
        }
        let item = realm
            .get(id, &PropKey::Index(i))
            .map_err(|e| format!("PING-E1310: {e:?}"))?;
        match item {
            JsValue::Undefined | JsValue::Null => {}
            other => {
                acc = acc.concat(&__ping_heap_to_string(&other)?);
            }
        }
    }
    Ok(JsValue::String(acc))
}

#[allow(dead_code)]
fn __ping_heap_method_call(
    realm: &mut pingnative_js_runtime::Realm,
    recv: &pingnative_js_runtime::JsValue,
    method: &str,
    args: &[pingnative_js_runtime::JsValue],
) -> Result<pingnative_js_runtime::JsValue, String> {
    use pingnative_js_runtime::property::PropKey;
    use pingnative_js_runtime::{equality, JsValue};
    if let JsValue::Object(id) = recv {
        if method == "hasOwnProperty" {
            let pk = match args.first() {
                Some(v) => __ping_heap_to_prop_key(v)?,
                None => PropKey::named("undefined"),
            };
            return Ok(JsValue::Bool(
                realm
                    .has_own_property(*id, &pk)
                    .map_err(|e| format!("PING-E1310: {e:?}"))?,
            ));
        }
        if realm.is_array(*id).unwrap_or(false) {
            match method {
                "push" => {
                    let n = realm
                        .array_push(*id, args)
                        .map_err(|e| format!("PING-E1310: {e:?}"))?;
                    return Ok(JsValue::Number(n));
                }
                "pop" => {
                    return realm
                        .array_pop(*id)
                        .map_err(|e| format!("PING-E1310: {e:?}"));
                }
                "shift" => {
                    return realm
                        .array_shift(*id)
                        .map_err(|e| format!("PING-E1310: {e:?}"));
                }
                "unshift" => {
                    let n = realm
                        .array_unshift(*id, args)
                        .map_err(|e| format!("PING-E1310: {e:?}"))?;
                    return Ok(JsValue::Number(n));
                }
                "join" => {
                    let sep = args.first().unwrap_or(&JsValue::Undefined);
                    return __ping_heap_join_array_id(realm, *id, sep);
                }
                "slice" => {
                    let len = realm.array_length(*id).map_err(|e| format!("PING-E1310: {e:?}"))? as i64;
                    let norm = |idx: f64, l: i64| -> i64 {
                        if idx.is_nan() {
                            0
                        } else if idx < 0.0 {
                            (l + (idx.trunc() as i64)).max(0)
                        } else {
                            (idx.trunc() as i64).min(l)
                        }
                    };
                    let start = match args.first() {
                        Some(v) if !matches!(v, JsValue::Undefined) => norm(__ping_heap_to_number(v)?, len),
                        _ => 0,
                    };
                    let end = match args.get(1) {
                        Some(v) if !matches!(v, JsValue::Undefined) => norm(__ping_heap_to_number(v)?, len),
                        _ => len,
                    };
                    let out_id = realm.new_array().map_err(|e| format!("PING-E1310: {e:?}"))?;
                    let count = (end - start).max(0) as u32;
                    for offset in 0..count {
                        let src_i = (start as u32) + offset;
                        if let Some(v) = realm
                            .array_element(*id, src_i)
                            .map_err(|e| format!("PING-E1310: {e:?}"))?
                        {
                            realm
                                .set(out_id, PropKey::Index(offset), v)
                                .map_err(|e| format!("PING-E1310: {e:?}"))?;
                        }
                    }
                    realm
                        .array_set_length_u32(out_id, count)
                        .map_err(|e| format!("PING-E1310: {e:?}"))?;
                    return Ok(JsValue::Object(out_id));
                }
                "concat" => {
                    let out_id = realm.new_array().map_err(|e| format!("PING-E1310: {e:?}"))?;
                    let mut out_idx: u32 = 0;
                    let push_arr = |realm: &mut pingnative_js_runtime::Realm,
                                    src: pingnative_js_runtime::ObjectId,
                                    out_idx: &mut u32|
                     -> Result<(), String> {
                        let l = realm.array_length(src).map_err(|e| format!("PING-E1310: {e:?}"))?;
                        for i in 0..l {
                            if let Some(v) = realm
                                .array_element(src, i)
                                .map_err(|e| format!("PING-E1310: {e:?}"))?
                            {
                                realm
                                    .set(out_id, PropKey::Index(*out_idx), v)
                                    .map_err(|e| format!("PING-E1310: {e:?}"))?;
                            }
                            *out_idx += 1;
                        }
                        Ok(())
                    };
                    push_arr(realm, *id, &mut out_idx)?;
                    for a in args {
                        match a {
                            JsValue::Object(oid) if realm.is_array(*oid).unwrap_or(false) => {
                                push_arr(realm, *oid, &mut out_idx)?;
                            }
                            other => {
                                realm
                                    .set(out_id, PropKey::Index(out_idx), other.clone())
                                    .map_err(|e| format!("PING-E1310: {e:?}"))?;
                                out_idx += 1;
                            }
                        }
                    }
                    realm
                        .array_set_length_u32(out_id, out_idx)
                        .map_err(|e| format!("PING-E1310: {e:?}"))?;
                    return Ok(JsValue::Object(out_id));
                }
                "indexOf" | "includes" => {
                    let len = realm.array_length(*id).map_err(|e| format!("PING-E1310: {e:?}"))? as i64;
                    let target = args.first().unwrap_or(&JsValue::Undefined);
                    let from_n = match args.get(1) {
                        Some(v) if !matches!(v, JsValue::Undefined) => __ping_heap_to_number(v)?.trunc() as i64,
                        _ => 0,
                    };
                    let start = if from_n < 0 { (len + from_n).max(0) } else { from_n } as u32;
                    for i in start..(len as u32) {
                        if let Some(v) = realm
                            .array_element(*id, i)
                            .map_err(|e| format!("PING-E1310: {e:?}"))?
                        {
                            let matched = if method == "includes" {
                                equality::same_value_zero(&v, target)
                            } else {
                                equality::strict_equals(&v, target)
                            };
                            if matched {
                                return Ok(if method == "includes" {
                                    JsValue::Bool(true)
                                } else {
                                    JsValue::Number(i as f64)
                                });
                            }
                        }
                    }
                    return Ok(if method == "includes" {
                        JsValue::Bool(false)
                    } else {
                        JsValue::Number(-1.0)
                    });
                }
                _ => {}
            }
        }
        return Err(format!("PING-E1310: unsupported object/array method `.{method}()` in heap M5.2"));
    }
    __ping_heap_string_method(recv, method, args)
}

#[allow(dead_code)]
fn __ping_heap_string_method(
    recv: &pingnative_js_runtime::JsValue,
    method: &str,
    args: &[pingnative_js_runtime::JsValue],
) -> Result<pingnative_js_runtime::JsValue, String> {
    use pingnative_js_runtime::JsValue;
    let s = __ping_heap_to_string(recv)?;
    match method {
        "charCodeAt" => {
            let idx = match args.first() {
                Some(v) => __ping_heap_to_number(v)?,
                None => 0.0,
            };
            Ok(JsValue::Number(s.char_code_at(idx)))
        }
        "codePointAt" => {
            let idx = match args.first() {
                Some(v) => __ping_heap_to_number(v)?,
                None => 0.0,
            };
            match s.code_point_at(idx) {
                Some(cp) => Ok(JsValue::Number(cp as f64)),
                None => Ok(JsValue::Undefined),
            }
        }
        "charAt" => {
            let idx = match args.first() {
                Some(v) => __ping_heap_to_number(v)?,
                None => 0.0,
            };
            Ok(JsValue::String(s.char_at(idx)))
        }
        "slice" => {
            let start = match args.first() {
                Some(v) if !matches!(v, JsValue::Undefined) => __ping_heap_to_number(v)?,
                _ => 0.0,
            };
            let end = match args.get(1) {
                Some(v) if !matches!(v, JsValue::Undefined) => Some(__ping_heap_to_number(v)?),
                _ => None,
            };
            Ok(JsValue::String(s.slice(start, end)))
        }
        "substring" => {
            let start = match args.first() {
                Some(v) if !matches!(v, JsValue::Undefined) => __ping_heap_to_number(v)?,
                _ => 0.0,
            };
            let end = match args.get(1) {
                Some(v) if !matches!(v, JsValue::Undefined) => Some(__ping_heap_to_number(v)?),
                _ => None,
            };
            Ok(JsValue::String(s.substring(start, end)))
        }
        "indexOf" => {
            let search = match args.first() {
                Some(v) => __ping_heap_to_string(v)?,
                None => pingnative_js_runtime::JsString::new("undefined"),
            };
            let from = match args.get(1) {
                Some(v) if !matches!(v, JsValue::Undefined) => __ping_heap_to_number(v)?,
                _ => 0.0,
            };
            let res = match s.index_of(&search, from) {
                Some(i) => i as f64,
                None => -1.0,
            };
            Ok(JsValue::Number(res))
        }
        "lastIndexOf" => {
            let search = match args.first() {
                Some(v) => __ping_heap_to_string(v)?,
                None => pingnative_js_runtime::JsString::new("undefined"),
            };
            let from = match args.get(1) {
                Some(v) if !matches!(v, JsValue::Undefined) => __ping_heap_to_number(v)?,
                _ => f64::INFINITY,
            };
            let res = match s.last_index_of(&search, from) {
                Some(i) => i as f64,
                None => -1.0,
            };
            Ok(JsValue::Number(res))
        }
        "includes" => {
            let search = match args.first() {
                Some(v) => __ping_heap_to_string(v)?,
                None => pingnative_js_runtime::JsString::new("undefined"),
            };
            let from = match args.get(1) {
                Some(v) if !matches!(v, JsValue::Undefined) => __ping_heap_to_number(v)?,
                _ => 0.0,
            };
            Ok(JsValue::Bool(s.includes(&search, from)))
        }
        "startsWith" => {
            let search = match args.first() {
                Some(v) => __ping_heap_to_string(v)?,
                None => pingnative_js_runtime::JsString::new("undefined"),
            };
            let pos = match args.get(1) {
                Some(v) if !matches!(v, JsValue::Undefined) => __ping_heap_to_number(v)?,
                _ => 0.0,
            };
            Ok(JsValue::Bool(s.starts_with(&search, pos)))
        }
        "endsWith" => {
            let search = match args.first() {
                Some(v) => __ping_heap_to_string(v)?,
                None => pingnative_js_runtime::JsString::new("undefined"),
            };
            let end_pos = match args.get(1) {
                Some(v) if !matches!(v, JsValue::Undefined) => Some(__ping_heap_to_number(v)?),
                _ => None,
            };
            Ok(JsValue::Bool(s.ends_with(&search, end_pos)))
        }
        "trim" => Ok(JsValue::String(s.trim())),
        "trimStart" => Ok(JsValue::String(s.trim_start())),
        "trimEnd" => Ok(JsValue::String(s.trim_end())),
        "toLowerCase" => Ok(JsValue::String(pingnative_js_runtime::JsString::new(
            &s.to_string_lossy().to_lowercase(),
        ))),
        "toUpperCase" => Ok(JsValue::String(pingnative_js_runtime::JsString::new(
            &s.to_string_lossy().to_uppercase(),
        ))),
        other => Err(format!("PING-E1310: unsupported string method `.{other}()` in heap M5.2")),
    }
}

#[allow(dead_code)]
fn __ping_js_reconcile_vnode(v: StateValue, _key: &str, _idx: usize) -> StateValue {
    v
}
#[allow(dead_code)]
fn __ping_js_lookup_method(_cls: &str, _method: &str) -> Option<usize> {
    None
}
#[allow(dead_code)]
fn __ping_js_invoke_val(_callee: StateValue, _this_val: StateValue, _args: &[StateValue]) -> StateValue {
    panic!("PING-E1310: dynamic value invocation requires M5.3 function objects")
}
"#,
    );

    for func in &bundle.functions {
        out.push_str(&emit_heap_single_fn(func)?);
    }

    out.push_str(
        "#[allow(dead_code, unused_variables)]\nfn __ping_js_dispatch_this_fn(packed: usize, this_val: StateValue, args: &[StateValue]) -> (StateValue, StateValue) {\n    let id = packed & 0xF_FFFF;\n    let mut __realm = __ping_new_heap_realm();\n    let h_args: Vec<pingnative_js_runtime::JsValue> = args.iter().map(__ping_heap_from_state).collect();\n    let res = match id {\n",
    );
    for func in &bundle.functions {
        out.push_str(&format!(
            "        {id} => __ping_js_heap_fn_{id}(&mut __realm, &h_args),\n",
            id = func.id
        ));
    }
    out.push_str(
        "        other => Err(format!(\"PING-E1310: unknown function id {other} in heap dispatch\")),\n    };\n    match res {\n        Ok(v) => (__ping_heap_to_state(v).unwrap_or_else(|e| panic!(\"{e}\")), this_val),\n        Err(e) => panic!(\"{e}\"),\n    }\n}\n",
    );
    out.push_str(
        "#[allow(dead_code, unused_variables)]\nfn __ping_js_dispatch_fn(id: usize, args: &[StateValue]) -> StateValue {\n    __ping_js_dispatch_this_fn(id, StateValue::Null, args).0\n}\n",
    );

    Ok(out)
}

fn emit_heap_single_fn(func: &JsFuncIr) -> Result<String, String> {
    let mut s = format!(
        "#[allow(unused_variables, unused_mut, unused_assignments, unreachable_code)]\nfn __ping_js_heap_fn_{}(__realm: &mut pingnative_js_runtime::Realm, args: &[pingnative_js_runtime::JsValue]) -> Result<pingnative_js_runtime::JsValue, String> {{\n    let mut __vars: std::collections::BTreeMap<String, pingnative_js_runtime::JsValue> = std::collections::BTreeMap::new();\n",
        func.id
    );
    for (k, v) in &func.captures {
        if k == "arguments" {
            continue;
        }
        let val_code = emit_heap_state_lit(v)?;
        s.push_str(&format!("    __vars.insert({k:?}.to_string(), {val_code});\n"));
    }
    for (idx, param) in func.params.iter().enumerate() {
        let name = match &param.pattern {
            JsPattern::Ident(n) => n.clone(),
            _ => {
                return Err(
                    "PING-E1310: destructuring parameters require M5.3+ integration"
                        .to_string(),
                )
            }
        };
        let default_code = match &param.default {
            Some(def) => emit_heap_expr(def)?,
            None => "pingnative_js_runtime::JsValue::Undefined".to_string(),
        };
        s.push_str(&format!(
            "    {{ let __pv = args.get({idx}).cloned().unwrap_or(pingnative_js_runtime::JsValue::Undefined); let __pv = if matches!(__pv, pingnative_js_runtime::JsValue::Undefined) {{ {default_code} }} else {{ __pv }}; __vars.insert({name:?}.to_string(), __pv); }}\n"
        ));
    }
    for stmt in &func.body {
        s.push_str(&emit_heap_stmt(stmt, 1)?);
    }
    s.push_str("    Ok(pingnative_js_runtime::JsValue::Undefined)\n}\n");
    s.push_str(&format!(
        "#[allow(dead_code, unused_variables)]\nfn __ping_js_fn_{}(args: &[StateValue]) -> StateValue {{\n    let mut __realm = __ping_new_heap_realm();\n    let h_args: Vec<pingnative_js_runtime::JsValue> = args.iter().map(__ping_heap_from_state).collect();\n    match __ping_js_heap_fn_{}(&mut __realm, &h_args) {{\n        Ok(v) => __ping_heap_to_state(v).unwrap_or_else(|e| panic!(\"{{e}}\")),\n        Err(e) => panic!(\"{{e}}\"),\n    }}\n}}\n",
        func.id, func.id
    ));
    Ok(s)
}

fn emit_heap_state_lit(v: &StateValue) -> Result<String, String> {
    match v {
        StateValue::Null => Ok("pingnative_js_runtime::JsValue::Null".to_string()),
        StateValue::Bool(b) => Ok(format!("pingnative_js_runtime::JsValue::Bool({b})")),
        StateValue::Int(i) => Ok(format!(
            "pingnative_js_runtime::JsValue::Number({} as f64)",
            i
        )),
        StateValue::Float(f) => {
            if f.is_nan() {
                Ok("pingnative_js_runtime::JsValue::Number(f64::NAN)".to_string())
            } else if *f == f64::INFINITY {
                Ok("pingnative_js_runtime::JsValue::Number(f64::INFINITY)".to_string())
            } else if *f == f64::NEG_INFINITY {
                Ok("pingnative_js_runtime::JsValue::Number(f64::NEG_INFINITY)".to_string())
            } else {
                Ok(format!("pingnative_js_runtime::JsValue::Number({f:?}_f64)"))
            }
        }
        StateValue::Text(t) => Ok(format!("pingnative_js_runtime::JsValue::string({t:?})")),
        StateValue::Array(_) | StateValue::Object(_) => Err(
            "PING-E1310: Array/Object literal captures require M5.3 closure integration"
                .to_string(),
        ),
    }
}

fn assign_op_sym(op: JsAssignOp) -> Option<&'static str> {
    match op {
        JsAssignOp::Set => None,
        JsAssignOp::Add => Some("+"),
        JsAssignOp::Sub => Some("-"),
        JsAssignOp::Mul => Some("*"),
        JsAssignOp::Div => Some("/"),
        JsAssignOp::Mod => Some("%"),
        JsAssignOp::BitOr => Some("|"),
        JsAssignOp::BitAnd => Some("&"),
        JsAssignOp::BitXor => Some("^"),
    }
}

fn emit_heap_stmt(stmt: &JsStmt, indent: usize) -> Result<String, String> {
    let pad = "    ".repeat(indent);
    match stmt {
        JsStmt::VarDecl { pattern, init } => {
            let name = match pattern {
                JsPattern::Ident(n) => n,
                _ => {
                    return Err(
                        "PING-E1310: destructuring declarations require M5.3+ integration"
                            .to_string(),
                    )
                }
            };
            let init_code = emit_heap_expr(init)?;
            Ok(format!(
                "{pad}{{ let __v = {init_code}; __vars.insert({name:?}.to_string(), __v); }}\n"
            ))
        }
        JsStmt::Assign { target, op, value } => {
            let val_code = emit_heap_expr(value)?;
            match target {
                JsAssignTarget::Var(name) => match assign_op_sym(*op) {
                    None => Ok(format!(
                        "{pad}{{ let __v = {val_code}; __vars.insert({name:?}.to_string(), __v); }}\n"
                    )),
                    Some(sym) => Ok(format!(
                        "{pad}{{ let __cur = __vars.get({name:?}).cloned().unwrap_or(pingnative_js_runtime::JsValue::Undefined); let __rhs = {val_code}; let __next = __ping_heap_binop(__realm, {sym:?}, &__cur, &__rhs)?; __vars.insert({name:?}.to_string(), __next); }}\n"
                    )),
                },
                JsAssignTarget::Prop { object, prop } => {
                    let obj_expr = format!("__vars.get({object:?}).cloned().unwrap_or(pingnative_js_runtime::JsValue::Undefined)");
                    match assign_op_sym(*op) {
                        None => Ok(format!(
                            "{pad}{{ let __t = {obj_expr}; let __v = {val_code}; __ping_heap_set_prop(__realm, &__t, {prop:?}, __v)?; }}\n"
                        )),
                        Some(sym) => Ok(format!(
                            "{pad}{{ let __t = {obj_expr}; let __cur = __ping_heap_get_prop(__realm, &__t, {prop:?})?; let __rhs = {val_code}; let __next = __ping_heap_binop(__realm, {sym:?}, &__cur, &__rhs)?; __ping_heap_set_prop(__realm, &__t, {prop:?}, __next)?; }}\n"
                        )),
                    }
                }
                JsAssignTarget::Index { object, index } => {
                    let obj_expr = format!("__vars.get({object:?}).cloned().unwrap_or(pingnative_js_runtime::JsValue::Undefined)");
                    let idx_code = emit_heap_expr(index)?;
                    match assign_op_sym(*op) {
                        None => Ok(format!(
                            "{pad}{{ let __t = {obj_expr}; let __i = {idx_code}; let __v = {val_code}; __ping_heap_set_index(__realm, &__t, &__i, __v)?; }}\n"
                        )),
                        Some(sym) => Ok(format!(
                            "{pad}{{ let __t = {obj_expr}; let __i = {idx_code}; let __cur = __ping_heap_get_index(__realm, &__t, &__i)?; let __rhs = {val_code}; let __next = __ping_heap_binop(__realm, {sym:?}, &__cur, &__rhs)?; __ping_heap_set_index(__realm, &__t, &__i, __next)?; }}\n"
                        )),
                    }
                }
                JsAssignTarget::Chain { root, segments } => {
                    if segments.is_empty() {
                        return Err("PING-E1310: empty assignment chain".to_string());
                    }
                    let mut s = format!(
                        "{pad}{{ let mut __t = __vars.get({root:?}).cloned().unwrap_or(pingnative_js_runtime::JsValue::Undefined);\n"
                    );
                    for seg in &segments[..segments.len() - 1] {
                        match seg {
                            JsPathSeg::Prop(p) => s.push_str(&format!(
                                "{pad}    __t = __ping_heap_get_prop(__realm, &__t, {p:?})?;\n"
                            )),
                            JsPathSeg::Index(idx) => {
                                let ic = emit_heap_expr(idx)?;
                                s.push_str(&format!(
                                    "{pad}    {{ let __i = {ic}; __t = __ping_heap_get_index(__realm, &__t, &__i)?; }}\n"
                                ));
                            }
                        }
                    }
                    match segments.last().unwrap() {
                        JsPathSeg::Prop(p) => match assign_op_sym(*op) {
                            None => s.push_str(&format!(
                                "{pad}    let __v = {val_code}; __ping_heap_set_prop(__realm, &__t, {p:?}, __v)?; }}\n"
                            )),
                            Some(sym) => s.push_str(&format!(
                                "{pad}    let __cur = __ping_heap_get_prop(__realm, &__t, {p:?})?; let __rhs = {val_code}; let __next = __ping_heap_binop(__realm, {sym:?}, &__cur, &__rhs)?; __ping_heap_set_prop(__realm, &__t, {p:?}, __next)?; }}\n"
                            )),
                        },
                        JsPathSeg::Index(idx) => {
                            let ic = emit_heap_expr(idx)?;
                            match assign_op_sym(*op) {
                                None => s.push_str(&format!(
                                    "{pad}    let __i = {ic}; let __v = {val_code}; __ping_heap_set_index(__realm, &__t, &__i, __v)?; }}\n"
                                )),
                                Some(sym) => s.push_str(&format!(
                                    "{pad}    let __i = {ic}; let __cur = __ping_heap_get_index(__realm, &__t, &__i)?; let __rhs = {val_code}; let __next = __ping_heap_binop(__realm, {sym:?}, &__cur, &__rhs)?; __ping_heap_set_index(__realm, &__t, &__i, __next)?; }}\n"
                                )),
                            }
                        }
                    }
                    Ok(s)
                }
            }
        }
        JsStmt::Expr(e) => {
            let e_code = emit_heap_expr(e)?;
            Ok(format!("{pad}let _ = {e_code};\n"))
        }
        JsStmt::Return(Some(e)) => {
            let e_code = emit_heap_expr(e)?;
            Ok(format!("{pad}return Ok({e_code});\n"))
        }
        JsStmt::Return(None) => Ok(format!(
            "{pad}return Ok(pingnative_js_runtime::JsValue::Undefined);\n"
        )),
        JsStmt::If {
            cond,
            then_body,
            else_body,
        } => {
            let c_code = emit_heap_expr(cond)?;
            let mut s = format!("{pad}if ({c_code}).to_boolean() {{\n");
            for st in then_body {
                s.push_str(&emit_heap_stmt(st, indent + 1)?);
            }
            if else_body.is_empty() {
                s.push_str(&format!("{pad}}}\n"));
            } else {
                s.push_str(&format!("{pad}}} else {{\n"));
                for st in else_body {
                    s.push_str(&emit_heap_stmt(st, indent + 1)?);
                }
                s.push_str(&format!("{pad}}}\n"));
            }
            Ok(s)
        }
        JsStmt::While { cond, body } => {
            let c_code = emit_heap_expr(cond)?;
            let mut s = format!("{pad}while ({c_code}).to_boolean() {{\n");
            for st in body {
                s.push_str(&emit_heap_stmt(st, indent + 1)?);
            }
            s.push_str(&format!("{pad}}}\n"));
            Ok(s)
        }
        JsStmt::For {
            init,
            cond,
            step,
            body,
        } => {
            let mut s = format!("{pad}{{\n");
            if let Some(i) = init {
                s.push_str(&emit_heap_stmt(i, indent + 1)?);
            }
            let c_code = match cond {
                Some(c) => format!("({}).to_boolean()", emit_heap_expr(c)?),
                None => "true".to_string(),
            };
            s.push_str(&format!("{pad}    loop {{\n{pad}        if !({c_code}) {{ break; }}\n"));
            for st in body {
                s.push_str(&emit_heap_stmt(st, indent + 2)?);
            }
            if let Some(st) = step {
                s.push_str(&emit_heap_stmt(st, indent + 2)?);
            }
            s.push_str(&format!("{pad}    }}\n{pad}}}\n"));
            Ok(s)
        }
        JsStmt::Block(body) => {
            let mut s = format!("{pad}{{\n");
            for st in body {
                s.push_str(&emit_heap_stmt(st, indent + 1)?);
            }
            s.push_str(&format!("{pad}}}\n"));
            Ok(s)
        }
        JsStmt::Break => Ok(format!("{pad}break;\n")),
        JsStmt::Continue => Ok(format!("{pad}continue;\n")),
        JsStmt::ForOf { .. }
        | JsStmt::ForIn { .. }
        | JsStmt::Switch { .. }
        | JsStmt::TryCatch { .. }
        | JsStmt::Throw(_) => Err(
            "PING-E1310: statement form requires M5.3+/M5.6 integration in heap mode".to_string(),
        ),
    }
}

fn emit_heap_expr(expr: &JsExpr) -> Result<String, String> {
    match expr {
        JsExpr::Undefined => Ok("pingnative_js_runtime::JsValue::Undefined".to_string()),
        JsExpr::Lit(v) => emit_heap_state_lit(v),
        JsExpr::Var(name) => match name.as_str() {
            "undefined" => Ok("pingnative_js_runtime::JsValue::Undefined".to_string()),
            "NaN" => Ok("pingnative_js_runtime::JsValue::Number(f64::NAN)".to_string()),
            "Infinity" => Ok("pingnative_js_runtime::JsValue::Number(f64::INFINITY)".to_string()),
            _ => Ok(format!(
                "__vars.get({name:?}).cloned().unwrap_or(pingnative_js_runtime::JsValue::Undefined)"
            )),
        },
        JsExpr::UnaryNot(e) => {
            let inner = emit_heap_expr(e)?;
            Ok(format!(
                "pingnative_js_runtime::JsValue::Bool(!({inner}).to_boolean())"
            ))
        }
        JsExpr::UnaryNeg(e) => {
            let inner = emit_heap_expr(e)?;
            Ok(format!(
                "pingnative_js_runtime::JsValue::Number(-__ping_heap_to_number(&({inner}))?)"
            ))
        }
        JsExpr::UnaryPlus(e) => {
            let inner = emit_heap_expr(e)?;
            Ok(format!(
                "pingnative_js_runtime::JsValue::Number(__ping_heap_to_number(&({inner}))?)"
            ))
        }
        JsExpr::UnaryTypeof(e) => {
            let inner = emit_heap_expr(e)?;
            Ok(format!(
                "{{ let __v = {inner}; pingnative_js_runtime::JsValue::string(__ping_heap_typeof(__realm, &__v)?) }}"
            ))
        }
        JsExpr::UnaryDelete(e) => match e.as_ref() {
            JsExpr::Prop { target, prop } => {
                let t = emit_heap_expr(target)?;
                Ok(format!(
                    "{{ let __t = {t}; __ping_heap_delete_prop(__realm, &__t, &pingnative_js_runtime::property::PropKey::named({prop:?}))? }}"
                ))
            }
            JsExpr::Index { target, index } => {
                let t = emit_heap_expr(target)?;
                let i = emit_heap_expr(index)?;
                Ok(format!(
                    "{{ let __t = {t}; let __i = {i}; let __pk = __ping_heap_to_prop_key(&__i)?; __ping_heap_delete_prop(__realm, &__t, &__pk)? }}"
                ))
            }
            _ => {
                let inner = emit_heap_expr(e)?;
                Ok(format!("{{ let _ = {inner}; pingnative_js_runtime::JsValue::Bool(true) }}"))
            }
        },
        JsExpr::UnaryBitNot(e) => {
            let inner = emit_heap_expr(e)?;
            Ok(format!(
                "pingnative_js_runtime::JsValue::Number((!pingnative_js_runtime::number::to_int32(__ping_heap_to_number(&({inner}))?)) as f64)"
            ))
        }
        JsExpr::Binary { op, left, right } => match op {
            JsBinOp::And => {
                let l = emit_heap_expr(left)?;
                let r = emit_heap_expr(right)?;
                Ok(format!(
                    "{{ let __l = {l}; if __l.to_boolean() {{ {r} }} else {{ __l }} }}"
                ))
            }
            JsBinOp::Or => {
                let l = emit_heap_expr(left)?;
                let r = emit_heap_expr(right)?;
                Ok(format!(
                    "{{ let __l = {l}; if __l.to_boolean() {{ __l }} else {{ {r} }} }}"
                ))
            }
            JsBinOp::Nullish => {
                let l = emit_heap_expr(left)?;
                let r = emit_heap_expr(right)?;
                Ok(format!(
                    "{{ let __l = {l}; if __l.is_nullish() {{ {r} }} else {{ __l }} }}"
                ))
            }
            _ => {
                let sym = match op {
                    JsBinOp::Add => "+",
                    JsBinOp::Sub => "-",
                    JsBinOp::Mul => "*",
                    JsBinOp::Div => "/",
                    JsBinOp::Mod => "%",
                    JsBinOp::Pow => "**",
                    JsBinOp::Eq => "==",
                    JsBinOp::NotEq => "!=",
                    JsBinOp::StrictEq => "===",
                    JsBinOp::StrictNotEq => "!==",
                    JsBinOp::Lt => "<",
                    JsBinOp::LtEq => "<=",
                    JsBinOp::Gt => ">",
                    JsBinOp::GtEq => ">=",
                    JsBinOp::BitAnd => "&",
                    JsBinOp::BitOr => "|",
                    JsBinOp::BitXor => "^",
                    JsBinOp::Shl => "<<",
                    JsBinOp::Shr => ">>",
                    JsBinOp::Ushr => ">>>",
                    JsBinOp::In => "in",
                    JsBinOp::InstanceOf => {
                        return Err(
                            "PING-E1310: `instanceof` requires M5.3 constructor/prototype integration"
                                .to_string(),
                        )
                    }
                    JsBinOp::And | JsBinOp::Or | JsBinOp::Nullish => unreachable!(),
                };
                let l = emit_heap_expr(left)?;
                let r = emit_heap_expr(right)?;
                Ok(format!("{{ let __l = {l}; let __r = {r}; __ping_heap_binop(__realm, {sym:?}, &__l, &__r)? }}"))
            }
        },
        JsExpr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            let c = emit_heap_expr(cond)?;
            let t = emit_heap_expr(then_expr)?;
            let f = emit_heap_expr(else_expr)?;
            Ok(format!("if ({c}).to_boolean() {{ {t} }} else {{ {f} }}"))
        }
        JsExpr::Template(segs) => {
            let mut s = String::from("{ let mut __t = pingnative_js_runtime::JsString::empty(); ");
            for seg in segs {
                match seg {
                    JsTemplateSeg::Lit(lit) => {
                        s.push_str(&format!(
                            "__t = __t.concat(&pingnative_js_runtime::JsString::new({lit:?})); "
                        ));
                    }
                    JsTemplateSeg::Expr(e) => {
                        let ec = emit_heap_expr(e)?;
                        s.push_str(&format!("__t = __t.concat(&__ping_heap_to_string(&({ec}))?); "));
                    }
                }
            }
            s.push_str("pingnative_js_runtime::JsValue::String(__t) }");
            Ok(s)
        }
        JsExpr::Object(entries) => {
            let mut s = String::from("{ let __obj = __realm.new_object().map_err(|e| format!(\"PING-E1310: {e:?}\"))?; ");
            for entry in entries {
                match entry {
                    JsObjItem::Prop { key, val } => {
                        let vc = emit_heap_expr(val)?;
                        s.push_str(&format!(
                            "let __v = {vc}; __realm.set(__obj, pingnative_js_runtime::property::PropKey::named({key:?}), __v).map_err(|e| format!(\"PING-E1310: {{e:?}}\"))?; "
                        ));
                    }
                    JsObjItem::Computed { key, val } => {
                        let kc = emit_heap_expr(key)?;
                        let vc = emit_heap_expr(val)?;
                        s.push_str(&format!(
                            "let __k = {kc}; let __pk = __ping_heap_to_prop_key(&__k)?; let __v = {vc}; __realm.set(__obj, __pk, __v).map_err(|e| format!(\"PING-E1310: {{e:?}}\"))?; "
                        ));
                    }
                    JsObjItem::Spread(expr) => {
                        let sc = emit_heap_expr(expr)?;
                        s.push_str(&format!(
                            "let __src = {sc}; __ping_heap_spread_obj(__realm, __obj, &__src)?; "
                        ));
                    }
                }
            }
            s.push_str("pingnative_js_runtime::JsValue::Object(__obj) }");
            Ok(s)
        }
        JsExpr::Array(items) => {
            let mut s = String::from("{ let __arr = __realm.new_array().map_err(|e| format!(\"PING-E1310: {e:?}\"))?; let mut __idx: u32 = 0; ");
            for item in items {
                match item {
                    JsArrayItem::Val(e) => {
                        let vc = emit_heap_expr(e)?;
                        s.push_str(&format!(
                            "let __v = {vc}; __realm.set(__arr, pingnative_js_runtime::property::PropKey::Index(__idx), __v).map_err(|e| format!(\"PING-E1310: {{e:?}}\"))?; __idx += 1; "
                        ));
                    }
                    JsArrayItem::Hole => {
                        s.push_str("__idx += 1; ");
                    }
                    JsArrayItem::Spread(e) => {
                        let sc = emit_heap_expr(e)?;
                        s.push_str(&format!(
                            "let __src = {sc}; __ping_heap_spread_arr(__realm, __arr, &mut __idx, &__src)?; "
                        ));
                    }
                }
            }
            s.push_str("__realm.array_set_length_u32(__arr, __idx).map_err(|e| format!(\"PING-E1310: {e:?}\"))?; pingnative_js_runtime::JsValue::Object(__arr) }");
            Ok(s)
        }
        JsExpr::Prop { target, prop } => {
            let t = emit_heap_expr(target)?;
            Ok(format!("{{ let __t = {t}; __ping_heap_get_prop(__realm, &__t, {prop:?})? }}"))
        }
        JsExpr::Index { target, index } => {
            let t = emit_heap_expr(target)?;
            let i = emit_heap_expr(index)?;
            Ok(format!("{{ let __t = {t}; let __i = {i}; __ping_heap_get_index(__realm, &__t, &__i)? }}"))
        }
        JsExpr::Call { callee, args } => emit_heap_call(callee, args),
        JsExpr::PostfixUpdate { var, inc } => {
            let delta = if *inc { 1.0_f64 } else { -1.0_f64 };
            Ok(format!(
                "{{ let __old = __vars.get({var:?}).cloned().unwrap_or(pingnative_js_runtime::JsValue::Undefined); let __num = __ping_heap_to_number(&__old)?; __vars.insert({var:?}.to_string(), pingnative_js_runtime::JsValue::Number(__num + {delta:?}_f64)); pingnative_js_runtime::JsValue::Number(__num) }}"
            ))
        }
        JsExpr::Assign { target, op, value } => {
            let v = emit_heap_expr(value)?;
            match target.as_ref() {
                JsExpr::Var(name) => match assign_op_sym(*op) {
                    None => Ok(format!(
                        "{{ let __v = {v}; __vars.insert({name:?}.to_string(), __v.clone()); __v }}"
                    )),
                    Some(sym) => Ok(format!(
                        "{{ let __cur = __vars.get({name:?}).cloned().unwrap_or(pingnative_js_runtime::JsValue::Undefined); let __rhs = {v}; let __next = __ping_heap_binop(__realm, {sym:?}, &__cur, &__rhs)?; __vars.insert({name:?}.to_string(), __next.clone()); __next }}"
                    )),
                },
                JsExpr::Prop { target: obj, prop } => {
                    let oc = emit_heap_expr(obj)?;
                    match assign_op_sym(*op) {
                        None => Ok(format!(
                            "{{ let __t = {oc}; let __v = {v}; __ping_heap_set_prop(__realm, &__t, {prop:?}, __v)? }}"
                        )),
                        Some(sym) => Ok(format!(
                            "{{ let __t = {oc}; let __cur = __ping_heap_get_prop(__realm, &__t, {prop:?})?; let __rhs = {v}; let __next = __ping_heap_binop(__realm, {sym:?}, &__cur, &__rhs)?; __ping_heap_set_prop(__realm, &__t, {prop:?}, __next)? }}"
                        )),
                    }
                }
                JsExpr::Index { target: obj, index } => {
                    let oc = emit_heap_expr(obj)?;
                    let ic = emit_heap_expr(index)?;
                    match assign_op_sym(*op) {
                        None => Ok(format!(
                            "{{ let __t = {oc}; let __i = {ic}; let __v = {v}; __ping_heap_set_index(__realm, &__t, &__i, __v)? }}"
                        )),
                        Some(sym) => Ok(format!(
                            "{{ let __t = {oc}; let __i = {ic}; let __cur = __ping_heap_get_index(__realm, &__t, &__i)?; let __rhs = {v}; let __next = __ping_heap_binop(__realm, {sym:?}, &__cur, &__rhs)?; __ping_heap_set_index(__realm, &__t, &__i, __next)? }}"
                        )),
                    }
                }
                _ => Err("PING-E1310: invalid assignment target in heap M5.2".to_string()),
            }
        }
        JsExpr::Seq(items) => {
            if items.is_empty() {
                Ok("pingnative_js_runtime::JsValue::Undefined".to_string())
            } else {
                let mut s = String::from("{ ");
                for (i, item) in items.iter().enumerate() {
                    let c = emit_heap_expr(item)?;
                    if i + 1 == items.len() {
                        s.push_str(&c);
                    } else {
                        s.push_str(&format!("let _ = {c}; "));
                    }
                }
                s.push_str(" }");
                Ok(s)
            }
        }
        JsExpr::Regex { .. }
        | JsExpr::FnRef(_)
        | JsExpr::UnaryAwait(_)
        | JsExpr::New { .. }
        | JsExpr::NewExpr { .. }
        | JsExpr::Spread(_) => Err(format!(
            "PING-E1310: expression `{expr:?}` requires M5.3+ heap integration"
        )),
    }
}

fn emit_heap_call(callee: &JsExpr, args: &[JsExpr]) -> Result<String, String> {
    let arg_codes: Vec<String> = args.iter().map(emit_heap_expr).collect::<Result<_, _>>()?;
    match callee {
        JsExpr::FnRef(id) => {
            let mut s = String::from("{ ");
            let mut names = Vec::with_capacity(arg_codes.len());
            for (idx, ac) in arg_codes.iter().enumerate() {
                s.push_str(&format!("let __a{idx} = {ac}; "));
                names.push(format!("__a{idx}"));
            }
            s.push_str(&format!("__ping_js_heap_fn_{id}(__realm, &[{}])? }}", names.join(", ")));
            Ok(s)
        }
        JsExpr::Var(name) => match name.as_str() {
            "String" => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                Ok(format!(
                    "pingnative_js_runtime::JsValue::String(__ping_heap_to_string(&({a}))?)"
                ))
            }
            "Number" => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Number(0.0)".to_string());
                Ok(format!(
                    "pingnative_js_runtime::JsValue::Number(__ping_heap_to_number(&({a}))?)"
                ))
            }
            "Boolean" => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                Ok(format!(
                    "pingnative_js_runtime::JsValue::Bool(({a}).to_boolean())"
                ))
            }
            "isNaN" => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                Ok(format!(
                    "pingnative_js_runtime::JsValue::Bool(__ping_heap_to_number(&({a}))?.is_nan())"
                ))
            }
            _ => Err(format!(
                "PING-E1310: dynamic/free call `{name}()` requires M5.3 function integration"
            )),
        },
        JsExpr::Prop { target, prop } => match target.as_ref() {
            JsExpr::Var(obj) if obj == "Object" && prop == "is" => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                let b = arg_codes
                    .get(1)
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                Ok(format!(
                    "pingnative_js_runtime::JsValue::Bool(pingnative_js_runtime::equality::same_value(&({a}), &({b})))"
                ))
            }
            JsExpr::Var(obj) if obj == "Object" && (prop == "keys" || prop == "values" || prop == "entries") => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                let mode = prop.as_str();
                Ok(format!(
                    "{{ let __o = {a}; match __o {{ pingnative_js_runtime::JsValue::Object(__id) => {{ let __ks = __realm.enumerable_own_keys(__id).map_err(|e| format!(\"PING-E1310: {{e:?}}\"))?; let mut __vals = Vec::with_capacity(__ks.len()); for __k in __ks {{ match {mode:?} {{ \"keys\" => __vals.push(__ping_heap_prop_key_to_js(&__k)), \"values\" => __vals.push(__realm.get(__id, &__k).map_err(|e| format!(\"PING-E1310: {{e:?}}\"))?), _ => {{ let __v = __realm.get(__id, &__k).map_err(|e| format!(\"PING-E1310: {{e:?}}\"))?; let __pair = __realm.new_array_from(vec![__ping_heap_prop_key_to_js(&__k), __v]).map_err(|e| format!(\"PING-E1310: {{e:?}}\"))?; __vals.push(pingnative_js_runtime::JsValue::Object(__pair)); }} }} }} let __arr = __realm.new_array_from(__vals).map_err(|e| format!(\"PING-E1310: {{e:?}}\"))?; pingnative_js_runtime::JsValue::Object(__arr) }}, _ => return Err(\"PING-E1310: Object.keys/values/entries on non-object requires M5.3+\".to_string()) }} }}"
                ))
            }
            JsExpr::Var(obj) if obj == "Object" && prop == "assign" => {
                if arg_codes.is_empty() {
                    return Err("PING-E1310: Object.assign() requires a target object".to_string());
                }
                let mut s = format!("{{ let __dst_v = {}; let __dst = match __dst_v {{ pingnative_js_runtime::JsValue::Object(__id) => __id, _ => return Err(\"PING-E1310: Object.assign target must be object\".to_string()) }}; ", arg_codes[0]);
                for src_c in &arg_codes[1..] {
                    s.push_str(&format!("let __src = {src_c}; __ping_heap_spread_obj(__realm, __dst, &__src)?; "));
                }
                s.push_str("pingnative_js_runtime::JsValue::Object(__dst) }");
                Ok(s)
            }
            JsExpr::Var(obj) if obj == "Array" && prop == "isArray" => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                Ok(format!(
                    "pingnative_js_runtime::JsValue::Bool(matches!({a}, pingnative_js_runtime::JsValue::Object(__id) if __realm.is_array(__id).unwrap_or(false)))"
                ))
            }
            JsExpr::Var(obj) if obj == "Number" && prop == "isNaN" => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                Ok(format!(
                    "pingnative_js_runtime::JsValue::Bool(matches!({a}, pingnative_js_runtime::JsValue::Number(n) if n.is_nan()))"
                ))
            }
            JsExpr::Var(obj) if obj == "Number" && prop == "isFinite" => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                Ok(format!(
                    "pingnative_js_runtime::JsValue::Bool(matches!({a}, pingnative_js_runtime::JsValue::Number(n) if n.is_finite()))"
                ))
            }
            _ => {
                let recv = emit_heap_expr(target)?;
                let mut s = format!("{{ let __recv = {recv}; ");
                let mut names = Vec::with_capacity(arg_codes.len());
                for (idx, ac) in arg_codes.iter().enumerate() {
                    s.push_str(&format!("let __a{idx} = {ac}; "));
                    names.push(format!("__a{idx}"));
                }
                s.push_str(&format!(
                    "__ping_heap_method_call(__realm, &__recv, {prop:?}, &[{}])? }}",
                    names.join(", ")
                ));
                Ok(s)
            }
        },
        _ => Err("PING-E1310: dynamic callee requires M5.3 function integration".to_string()),
    }
}
