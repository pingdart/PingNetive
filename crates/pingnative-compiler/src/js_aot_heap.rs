// M5.1: Primitive AOT code generation targeting `pingnative_js_runtime`.
// This module is included from `js_aot.rs` so `JsAotBundle`, `JsCompiledFn`,
// `JsStmt`, `JsExpr`, `JsBinOp`, `JsPattern`, etc. are directly in scope.

pub fn emit_rust_js_bundle_heap(bundle: &JsAotBundle) -> Result<String, String> {
    let mut out = String::from(
        r#"// --- PingNative Heap Semantics Runtime Bridge (M5.1) ---
struct __PingNoObjCoercion;
impl pingnative_js_runtime::equality::ObjectCoercion for __PingNoObjCoercion {
    type Error = String;
    fn to_primitive(
        &mut self,
        _object: pingnative_js_runtime::ObjectId,
        _hint: pingnative_js_runtime::value::PrimitiveHint,
    ) -> Result<pingnative_js_runtime::JsValue, Self::Error> {
        Err("PING-E1310: Object-to-primitive coercion in `==` requires M5.2 object heap integration".to_string())
    }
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
            Err("PING-E1310: Object handle cannot cross StateValue boundary in M5.1".to_string())
        }
    }
}

#[allow(dead_code)]
fn __ping_heap_typeof(v: &pingnative_js_runtime::JsValue) -> Result<&'static str, String> {
    v.type_of_primitive().ok_or_else(|| {
        "PING-E1310: typeof on Object handle requires M5.2 object heap integration".to_string()
    })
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
        other => Err(format!("PING-E1310: unsupported binary operator `{other}` in heap M5.1")),
    }
}

#[allow(dead_code)]
fn __ping_heap_join_array(
    items: &[pingnative_js_runtime::JsValue],
    sep: &pingnative_js_runtime::JsValue,
) -> Result<pingnative_js_runtime::JsValue, String> {
    let sep_str = match sep {
        pingnative_js_runtime::JsValue::Undefined => pingnative_js_runtime::JsString::new(","),
        other => __ping_heap_to_string(other)?,
    };
    let mut acc = pingnative_js_runtime::JsString::empty();
    for (idx, item) in items.iter().enumerate() {
        if idx > 0 {
            acc = acc.concat(&sep_str);
        }
        match item {
            pingnative_js_runtime::JsValue::Undefined | pingnative_js_runtime::JsValue::Null => {}
            other => {
                acc = acc.concat(&__ping_heap_to_string(other)?);
            }
        }
    }
    Ok(pingnative_js_runtime::JsValue::String(acc))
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
        other => Err(format!("PING-E1310: unsupported string method `.{other}()` in heap M5.1")),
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
        "#[allow(dead_code, unused_variables)]\nfn __ping_js_dispatch_this_fn(packed: usize, this_val: StateValue, args: &[StateValue]) -> (StateValue, StateValue) {\n    let id = packed & 0xF_FFFF;\n    let h_args: Vec<pingnative_js_runtime::JsValue> = args.iter().map(__ping_heap_from_state).collect();\n    let res = match id {\n",
    );
    for func in &bundle.functions {
        out.push_str(&format!(
            "        {id} => __ping_js_heap_fn_{id}(&h_args),\n",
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
        "#[allow(unused_variables, unused_mut, unused_assignments, unreachable_code)]\nfn __ping_js_heap_fn_{}(args: &[pingnative_js_runtime::JsValue]) -> Result<pingnative_js_runtime::JsValue, String> {{\n    let mut __vars: std::collections::BTreeMap<String, pingnative_js_runtime::JsValue> = std::collections::BTreeMap::new();\n",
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
                    "PING-E1310: destructuring parameters are not supported in heap M5.1"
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
        "#[allow(dead_code, unused_variables)]\nfn __ping_js_fn_{}(args: &[StateValue]) -> StateValue {{\n    let h_args: Vec<pingnative_js_runtime::JsValue> = args.iter().map(__ping_heap_from_state).collect();\n    match __ping_js_heap_fn_{}(&h_args) {{\n        Ok(v) => __ping_heap_to_state(v).unwrap_or_else(|e| panic!(\"{{e}}\")),\n        Err(e) => panic!(\"{{e}}\"),\n    }}\n}}\n",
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
            "PING-E1310: Array/Object literal captures require M5.2 object heap integration"
                .to_string(),
        ),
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
                        "PING-E1310: destructuring declarations require M5.2+ integration"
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
            let name = match target {
                JsAssignTarget::Var(n) => n,
                _ => {
                    return Err(
                        "PING-E1310: property/index assignment requires M5.2 object heap integration"
                            .to_string(),
                    )
                }
            };
            let val_code = emit_heap_expr(value)?;
            match op {
                JsAssignOp::Set => Ok(format!(
                    "{pad}{{ let __v = {val_code}; __vars.insert({name:?}.to_string(), __v); }}\n"
                )),
                other => {
                    let sym = match other {
                        JsAssignOp::Add => "+",
                        JsAssignOp::Sub => "-",
                        JsAssignOp::Mul => "*",
                        JsAssignOp::Div => "/",
                        JsAssignOp::Mod => "%",
                        JsAssignOp::BitOr => "|",
                        JsAssignOp::BitAnd => "&",
                        JsAssignOp::BitXor => "^",
                        JsAssignOp::Set => unreachable!(),
                    };
                    Ok(format!(
                        "{pad}{{ let __cur = __vars.get({name:?}).cloned().unwrap_or(pingnative_js_runtime::JsValue::Undefined); let __rhs = {val_code}; let __next = __ping_heap_binop({sym:?}, &__cur, &__rhs)?; __vars.insert({name:?}.to_string(), __next); }}\n"
                    ))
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
            "PING-E1310: statement form requires M5.2+/M5.6 integration in heap mode".to_string(),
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
                "pingnative_js_runtime::JsValue::string(__ping_heap_typeof(&({inner}))?)"
            ))
        }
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
                    JsBinOp::InstanceOf | JsBinOp::In => {
                        return Err(
                            "PING-E1310: `instanceof`/`in` requires M5.2 object heap integration"
                                .to_string(),
                        )
                    }
                    JsBinOp::And | JsBinOp::Or | JsBinOp::Nullish => unreachable!(),
                };
                let l = emit_heap_expr(left)?;
                let r = emit_heap_expr(right)?;
                Ok(format!("__ping_heap_binop({sym:?}, &({l}), &({r}))?"))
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
        JsExpr::Prop { target, prop } if prop == "length" => {
            let t = emit_heap_expr(target)?;
            Ok(format!(
                "pingnative_js_runtime::JsValue::Number(__ping_heap_to_string(&({t}))?.len() as f64)"
            ))
        }
        JsExpr::Call { callee, args } => emit_heap_call(callee, args),
        JsExpr::PostfixUpdate { var, inc } => {
            let delta = if *inc { 1.0_f64 } else { -1.0_f64 };
            Ok(format!(
                "{{ let __old = __vars.get({var:?}).cloned().unwrap_or(pingnative_js_runtime::JsValue::Undefined); let __num = __ping_heap_to_number(&__old)?; __vars.insert({var:?}.to_string(), pingnative_js_runtime::JsValue::Number(__num + {delta:?}_f64)); pingnative_js_runtime::JsValue::Number(__num) }}"
            ))
        }
        JsExpr::Assign { target, op, value } => {
            let name = match target.as_ref() {
                JsExpr::Var(n) => n,
                _ => {
                    return Err(
                        "PING-E1310: non-variable assignment requires M5.2 object heap integration"
                            .to_string(),
                    )
                }
            };
            let v = emit_heap_expr(value)?;
            match op {
                JsAssignOp::Set => Ok(format!(
                    "{{ let __v = {v}; __vars.insert({name:?}.to_string(), __v.clone()); __v }}"
                )),
                other => {
                    let sym = match other {
                        JsAssignOp::Add => "+",
                        JsAssignOp::Sub => "-",
                        JsAssignOp::Mul => "*",
                        JsAssignOp::Div => "/",
                        JsAssignOp::Mod => "%",
                        JsAssignOp::BitOr => "|",
                        JsAssignOp::BitAnd => "&",
                        JsAssignOp::BitXor => "^",
                        JsAssignOp::Set => unreachable!(),
                    };
                    Ok(format!(
                        "{{ let __cur = __vars.get({name:?}).cloned().unwrap_or(pingnative_js_runtime::JsValue::Undefined); let __rhs = {v}; let __next = __ping_heap_binop({sym:?}, &__cur, &__rhs)?; __vars.insert({name:?}.to_string(), __next.clone()); __next }}"
                    ))
                }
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
        | JsExpr::Array(_)
        | JsExpr::Object(_)
        | JsExpr::Prop { .. }
        | JsExpr::Index { .. }
        | JsExpr::New { .. }
        | JsExpr::NewExpr { .. }
        | JsExpr::Spread(_) => Err(format!(
            "PING-E1310: expression `{expr:?}` requires M5.2+ heap integration"
        )),
    }
}

fn emit_heap_call(callee: &JsExpr, args: &[JsExpr]) -> Result<String, String> {
    let arg_codes: Vec<String> = args.iter().map(emit_heap_expr).collect::<Result<_, _>>()?;
    match callee {
        JsExpr::FnRef(id) => Ok(format!(
            "__ping_js_heap_fn_{id}(&[{}])?",
            arg_codes.join(", ")
        )),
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
            JsExpr::Array(items) if prop == "join" => {
                let mut item_codes = Vec::with_capacity(items.len());
                for item in items {
                    match item {
                        JsArrayItem::Val(v) => item_codes.push(emit_heap_expr(v)?),
                        JsArrayItem::Spread(_) => {
                            return Err(
                                "PING-E1310: spread in array join requires M5.2 object heap"
                                    .to_string(),
                            )
                        }
                    }
                }
                let sep = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                Ok(format!(
                    "__ping_heap_join_array(&[{}], &({sep}))?",
                    item_codes.join(", ")
                ))
            }
            _ => {
                let recv = emit_heap_expr(target)?;
                Ok(format!(
                    "__ping_heap_string_method(&({recv}), {prop:?}, &[{}])?",
                    arg_codes.join(", ")
                ))
            }
        },
        _ => Err("PING-E1310: dynamic callee requires M5.3 function integration".to_string()),
    }
}
