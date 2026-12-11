fn emit_rust_single_fn(func: &JsFuncIr) -> String {
    let mut s = format!(
        "#[allow(unused_variables, unused_mut, unused_assignments, unreachable_code)]\nfn __ping_js_fn_env_{}(__parent: Option<std::sync::Arc<std::sync::Mutex<__PingJsEnv>>>, __this: StateValue, args: &[StateValue]) -> (StateValue, StateValue) {{\n    let Some(_call_depth_guard) = __PingCallDepthGuard::enter() else {{ return (StateValue::Null, __this); }};\n    let mut __init_vars: std::collections::BTreeMap<String, StateValue> = std::collections::BTreeMap::new();\n    __init_vars.insert(\"arguments\".to_string(), StateValue::Array(args.to_vec()));\n",
        func.id
    );
    for (k, v) in &func.captures {
        if k == "arguments" {
            continue;
        }
        s.push_str(&format!(
            "    __init_vars.insert({k:?}.to_string(), {});\n",
            emit_js_expr_rust(&JsExpr::Lit(v.clone()))
        ));
    }
    s.push_str("    if !matches!(__this, StateValue::Null) { __init_vars.insert(\"this\".to_string(), __this); }\n");
    s.push_str("    let __env = std::sync::Arc::new(std::sync::Mutex::new(__PingJsEnv { vars: __init_vars, parent: __parent }));\n");
    s.push_str("    let _scope_guard = __PingScopeEnvGuard::enter(&__env);\n");
    for (idx, param) in func.params.iter().enumerate() {
        let get_expr = format!("args.get({idx}).cloned().unwrap_or(StateValue::Null)");
        let val_expr = if let Some(def) = &param.default {
            let def_rs = emit_js_expr_rust(def);
            format!(
                "{{ let __a = {get_expr}; if matches!(__a, StateValue::Null) {{ {def_rs} }} else {{ __a }} }}"
            )
        } else {
            get_expr
        };
        s.push_str(&emit_bind_pattern_rust(&param.pattern, &val_expr));
    }
    if let Some(rest_name) = &func.rest_param {
        let n = func.params.len();
        s.push_str(&format!(
            "    __ping_js_decl(&__env, {rest_name:?}, StateValue::Array(if args.len() > {n} {{ args[{n}..].to_vec() }} else {{ Vec::new() }}));\n"
        ));
    }
    s.push_str("    let __arg0_orig = args.first().cloned().unwrap_or(StateValue::Null);\n    let (__body_res, __body_this_out) = (|| -> (StateValue, StateValue) {\n");
    for stmt in &func.body {
        s.push_str(&emit_js_stmt_rust(stmt, 2, false));
    }
    s.push_str("        (StateValue::Null, __ping_js_get(&__env, \"this\"))\n    })();\n");
    if let Some(p0) = func.params.first().and_then(|p| match &p.pattern {
        JsPattern::Ident(n) => Some(n.as_str()),
        _ => None,
    }) {
        s.push_str(&format!(
            "    if matches!(&__arg0_orig, StateValue::Object(_) | StateValue::Array(_)) {{\n        let __a0_now = __ping_js_get(&__env, {p0:?});\n        __ping_js_set_arg0_wb(if __a0_now != __arg0_orig {{ Some(__a0_now) }} else {{ None }});\n    }} else {{\n        __ping_js_set_arg0_wb(None);\n    }}\n"
        ));
    } else {
        s.push_str("    __ping_js_set_arg0_wb(None);\n");
    }
    if func.is_async {
        s.push_str("    let __final_p = if let Some(__err) = pingnative_runtime::browser::aot_take_thrown() {\n        pingnative_runtime::browser::aot_promise_reject(&__err)\n    } else {\n        pingnative_runtime::browser::aot_promise_resolve(&__body_res)\n    };\n");
        s.push_str("    (__final_p, __body_this_out)\n");
    } else {
        s.push_str("    (__body_res, __body_this_out)\n");
    }
    s.push_str(&format!(
        "}}\n#[allow(dead_code, unused_variables)]\nfn __ping_js_fn_this_{}(__this: StateValue, args: &[StateValue]) -> (StateValue, StateValue) {{\n    __ping_js_fn_env_{}(None, __this, args)\n}}\n#[allow(dead_code, unused_variables)]\nfn __ping_js_fn_{}(args: &[StateValue]) -> StateValue {{\n    __ping_js_fn_env_{}(None, StateValue::Null, args).0\n}}\n",
        func.id, func.id, func.id, func.id
    ));
    s
}

fn emit_bind_pattern_rust(pat: &JsPattern, val_expr: &str) -> String {
    match pat {
        JsPattern::Ident(name) => {
            format!(
                "    {{ let __pat_v = {val_expr}; __ping_js_decl(&__env, {name:?}, __pat_v); }}\n"
            )
        }
        JsPattern::Object(fields, rest) => {
            let mut out = format!("    {{\n        let __pat_v = {val_expr};\n");
            let mut omitted_keys = Vec::new();
            for (k, sub, def) in fields {
                omitted_keys.push(k.as_str());
                let def_rs = def
                    .as_ref()
                    .map(emit_js_expr_rust)
                    .unwrap_or_else(|| "StateValue::Null".into());
                let val_bind = format!(
                    "{{ let mut __fv = __pat_v.get_prop({k:?}); if matches!(__fv, StateValue::Null) {{ __fv = {def_rs}; }} __fv }}"
                );
                out.push_str(&emit_bind_pattern_rust(sub, &val_bind));
            }
            if let Some(rname) = rest {
                let omitted_arr = omitted_keys
                    .iter()
                    .map(|k| format!("{k:?}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                out.push_str(&format!(
                    "        let mut __rem = std::collections::BTreeMap::new();\n        let __omit = [{omitted_arr}];\n        if let StateValue::Object(ref __om) = __pat_v {{\n            for (__ok, __ov) in __om {{\n                if !__ok.starts_with(\"__\") && !__omit.contains(&__ok.as_str()) {{\n                    __rem.insert(__ok.clone(), __ov.clone());\n                }}\n            }}\n        }}\n        __ping_js_decl(&__env, {rname:?}, StateValue::Object(__rem));\n"
                ));
            }
            out.push_str("    }\n");
            out
        }
        JsPattern::Array(items, rest) => {
            let mut out = format!("    {{\n        let __pat_v = {val_expr};\n        let __slice = __pat_v.items();\n");
            for (i, (opt_sub, def)) in items.iter().enumerate() {
                if let Some(sub) = opt_sub {
                    let def_rs = def
                        .as_ref()
                        .map(emit_js_expr_rust)
                        .unwrap_or_else(|| "StateValue::Null".into());
                    let val_bind = format!(
                        "{{ let mut __av = __slice.get({i}).cloned().unwrap_or(StateValue::Null); if matches!(__av, StateValue::Null) {{ __av = {def_rs}; }} __av }}"
                    );
                    out.push_str(&emit_bind_pattern_rust(sub, &val_bind));
                }
            }
            if let Some(rname) = rest {
                let n = items.len();
                out.push_str(&format!(
                    "        __ping_js_decl(&__env, {rname:?}, StateValue::Array(if __slice.len() > {n} {{ __slice[{n}..].to_vec() }} else {{ Vec::new() }}));\n"
                ));
            }
            out.push_str("    }\n");
            out
        }
    }
}

fn emit_js_stmt_rust(stmt: &JsStmt, indent: usize, in_loop: bool) -> String {
    let pad = "    ".repeat(indent);
    match stmt {
        JsStmt::VarDecl { pattern, init, .. } => {
            let rhs = emit_js_expr_rust(init);
            emit_bind_pattern_rust(pattern, &rhs)
        }
        JsStmt::Assign { target, op, value } => {
            let rhs = emit_js_expr_rust(value);
            let op_sym = match op {
                JsAssignOp::Set => "=",
                JsAssignOp::Add => "+",
                JsAssignOp::Sub => "-",
                JsAssignOp::Mul => "*",
                JsAssignOp::Div => "/",
                JsAssignOp::Mod => "%",
                JsAssignOp::BitOr => "|",
                JsAssignOp::BitAnd => "&",
                JsAssignOp::BitXor => "^",
                JsAssignOp::NullishAssign => "??",
                JsAssignOp::OrAssign => "||",
                JsAssignOp::AndAssign => "&&",
            };
            match target {
                JsAssignTarget::Var(name) => {
                    if *op == JsAssignOp::Set {
                        format!(
                            "{pad}{{ let __v = {rhs}; __ping_js_set(&__env, {name:?}, __v); }}\n"
                        )
                    } else {
                        format!(
                            "{pad}{{ let __c = __ping_js_get(&__env, {name:?}); let __n = __ping_js_binop({op_sym:?}, &__c, &({rhs})); __ping_js_set(&__env, {name:?}, __n); }}\n"
                        )
                    }
                }
                JsAssignTarget::Prop { object, prop } => {
                    let nv_rs = if *op == JsAssignOp::Set {
                        rhs
                    } else {
                        format!(
                            "__ping_js_binop({op_sym:?}, &pingnative_runtime::browser::aot_browser_prop(&__co, {prop:?}).unwrap_or_else(|| __co.get_prop({prop:?})), &({rhs}))"
                        )
                    };
                    format!(
                        "{pad}{{ let __co = __ping_js_get(&__env, {object:?}); let __nv = {nv_rs}; if !pingnative_runtime::browser::aot_browser_set_prop(&__co, {prop:?}, &__nv) {{ __ping_js_set(&__env, {object:?}, __co.with_prop({prop:?}, __nv)); }} }}\n"
                    )
                }
                JsAssignTarget::Index { object, index } => {
                    let idx_rs = emit_js_expr_rust(index);
                    format!(
                        "{pad}{{ let __co = __ping_js_get(&__env, {object:?}); let __iv = {idx_rs}; let __rv = {rhs}; let __next = match __co {{ StateValue::Object(mut m) => {{ m.insert(__iv.display(), __rv); StateValue::Object(m) }} StateValue::Array(mut a) => {{ let ii = __iv.as_i64().max(0) as usize; while a.len() <= ii {{ a.push(StateValue::Null); }} a[ii] = __rv; StateValue::Array(a) }} other => other }}; __ping_js_set(&__env, {object:?}, __next); }}\n"
                    )
                }
                JsAssignTarget::Chain { root, segments } => {
                    let mut chain_rs = format!("{pad}{{ let __co = __ping_js_get(&__env, {root:?}); let __rv = {rhs}; let _ = (&__co, &__rv); ");
                    if segments.len() == 2 {
                        let (s0, s1) = (&segments[0], &segments[1]);
                        if let (JsPathSeg::Prop(p0), JsPathSeg::Index(ix1)) = (s0, s1) {
                            let ix_rs = emit_js_expr_rust(ix1);
                            return format!(
                                "{pad}{{ let mut __co = __ping_js_get(&__env, {root:?}); let __iv = {ix_rs}; let __rv = {rhs}; let __sub = match __co.get_prop({p0:?}) {{ StateValue::Object(mut m) => {{ m.insert(__iv.display(), __rv); StateValue::Object(m) }} StateValue::Array(mut a) => {{ let ii = __iv.as_i64().max(0) as usize; while a.len() <= ii {{ a.push(StateValue::Null); }} a[ii] = __rv; StateValue::Array(a) }} other => other }}; __ping_js_set(&__env, {root:?}, __co.with_prop({p0:?}, __sub)); }}\n"
                            );
                        }
                        if let (JsPathSeg::Prop(p0), JsPathSeg::Prop(p1)) = (s0, s1) {
                            let val_code = if *op == JsAssignOp::Set {
                                "__rv".to_string()
                            } else {
                                format!(
                                    "__ping_js_binop({op_sym:?}, &pingnative_runtime::browser::aot_browser_prop(&__parent, {p1:?}).unwrap_or_else(|| __parent.get_prop({p1:?})), &__rv)"
                                )
                            };
                            return format!(
                                "{pad}{{ let __co = __ping_js_get(&__env, {root:?}); let __rv = {rhs}; let __parent = pingnative_runtime::browser::aot_browser_prop(&__co, {p0:?}).unwrap_or_else(|| __co.get_prop({p0:?})); let __nv = {val_code}; if !pingnative_runtime::browser::aot_browser_set_prop(&__parent, {p1:?}, &__nv) {{ let __sub = __parent.with_prop({p1:?}, __nv); __ping_js_set(&__env, {root:?}, __co.with_prop({p0:?}, __sub)); }} }}\n"
                            );
                        }
                    }
                    chain_rs.push_str("}\n");
                    chain_rs
                }
            }
        }
        JsStmt::Block(inner) => {
            let mut s = String::new();
            for st in inner {
                s.push_str(&emit_js_stmt_rust(st, indent, in_loop));
            }
            s
        }
        JsStmt::Expr(e) => format!("{pad}let _ = {};\n", emit_js_expr_rust(e)),
        JsStmt::If {
            cond,
            then_body,
            else_body,
        } => {
            let mut s = format!("{pad}if ({}).as_bool() {{\n", emit_js_expr_rust(cond));
            for st in then_body {
                s.push_str(&emit_js_stmt_rust(st, indent + 1, in_loop));
            }
            if !else_body.is_empty() {
                s.push_str(&format!("{pad}}} else {{\n"));
                for st in else_body {
                    s.push_str(&emit_js_stmt_rust(st, indent + 1, in_loop));
                }
            }
            s.push_str(&format!("{pad}}}\n"));
            s
        }
        JsStmt::While { cond, body } => {
            let mut s = format!(
                "{pad}'__pn_loop: while ({}).as_bool() {{\n",
                emit_js_expr_rust(cond)
            );
            for st in body {
                s.push_str(&emit_js_stmt_rust(st, indent + 1, true));
            }
            s.push_str(&format!("{pad}}}\n"));
            s
        }
        JsStmt::For {
            init,
            cond,
            step,
            body,
        } => {
            let mut s = format!("{pad}{{\n");
            if let Some(i) = init {
                s.push_str(&emit_js_stmt_rust(i, indent + 1, in_loop));
            }
            if let Some(c) = cond {
                s.push_str(&format!(
                    "{pad}    '__pn_loop: while ({}).as_bool() {{\n",
                    emit_js_expr_rust(c)
                ));
            } else {
                s.push_str(&format!("{pad}    '__pn_loop: loop {{\n"));
            }
            for st in body {
                s.push_str(&emit_js_stmt_rust(st, indent + 2, true));
            }
            if let Some(st) = step {
                s.push_str(&emit_js_stmt_rust(st, indent + 2, true));
            }
            s.push_str(&format!("{pad}    }}\n{pad}}}\n"));
            s
        }
        JsStmt::ForOf {
            binding,
            iterable,
            body,
        } => {
            let mut s = format!(
                "{pad}{{\n{pad}    let __iter_v = {};\n{pad}    let __iter_items: Vec<StateValue> = match &__iter_v {{ StateValue::Text(t) => t.chars().map(|c| StateValue::Text(c.to_string())).collect(), _ => __iter_v.items().to_vec() }};\n{pad}    '__pn_loop: for __item in __iter_items {{\n",
                emit_js_expr_rust(iterable)
            );
            s.push_str(&emit_bind_pattern_rust(binding, "__item"));
            for st in body {
                s.push_str(&emit_js_stmt_rust(st, indent + 2, true));
            }
            s.push_str(&format!("{pad}    }}\n{pad}}}\n"));
            s
        }
        JsStmt::ForIn { binding, obj, body } => {
            let mut s = format!(
                "{pad}{{\n{pad}    let __obj_keys: Vec<StateValue> = match {} {{ StateValue::Object(m) => m.keys().filter(|k| !k.starts_with(\"__\")).map(|k| StateValue::Text(k.clone())).collect(), StateValue::Array(a) => (0..a.len()).map(|i| StateValue::Text(i.to_string())).collect(), _ => Vec::new() }};\n{pad}    '__pn_loop: for __item in __obj_keys {{\n",
                emit_js_expr_rust(obj)
            );
            s.push_str(&emit_bind_pattern_rust(binding, "__item"));
            for st in body {
                s.push_str(&emit_js_stmt_rust(st, indent + 2, true));
            }
            s.push_str(&format!("{pad}    }}\n{pad}}}\n"));
            s
        }
        JsStmt::Switch {
            discriminant,
            cases,
        } => {
            let mut s = format!(
                "{pad}{{\n{pad}    let __disc = {};\n",
                emit_js_expr_rust(discriminant)
            );
            let mut first = true;
            let mut default_stmts = None;
            for (cv, stmts) in cases {
                if let Some(ce) = cv {
                    let kw = if first { "if" } else { "} else if" };
                    first = false;
                    s.push_str(&format!(
                        "{pad}    {kw} __disc == ({}) {{\n",
                        emit_js_expr_rust(ce)
                    ));
                    for st in stmts {
                        if !matches!(st, JsStmt::Break(_)) {
                            s.push_str(&emit_js_stmt_rust(st, indent + 2, in_loop));
                        }
                    }
                } else {
                    default_stmts = Some(stmts);
                }
            }
            if let Some(dstmts) = default_stmts {
                if first {
                    s.push_str(&format!("{pad}    {{\n"));
                } else {
                    s.push_str(&format!("{pad}    }} else {{\n"));
                }
                for st in dstmts {
                    if !matches!(st, JsStmt::Break(_)) {
                        s.push_str(&emit_js_stmt_rust(st, indent + 2, in_loop));
                    }
                }
                s.push_str(&format!("{pad}    }}\n"));
            } else if !first {
                s.push_str(&format!("{pad}    }}\n"));
            }
            s.push_str(&format!("{pad}}}\n"));
            s
        }
        JsStmt::TryCatch {
            try_body,
            catch_var,
            catch_body,
            finally_body,
        } => {
            let mut s = format!("{pad}'__pn_try: {{\n");
            for st in try_body {
                s.push_str(&emit_js_stmt_rust(st, indent + 1, in_loop));
                s.push_str(&format!(
                    "{pad}    if pingnative_runtime::browser::aot_has_thrown() {{ break '__pn_try; }}\n"
                ));
            }
            s.push_str(&format!("{pad}}}\n"));
            if !catch_body.is_empty() || catch_var.is_some() {
                s.push_str(&format!(
                    "{pad}if let Some(__caught) = pingnative_runtime::browser::aot_take_thrown() {{\n{pad}    '__pn_catch: {{\n"
                ));
                if let Some(cv) = catch_var {
                    s.push_str(&format!(
                        "{pad}        __ping_js_decl(&__env, {cv:?}, __caught);\n"
                    ));
                }
                for st in catch_body {
                    s.push_str(&emit_js_stmt_rust(st, indent + 2, in_loop));
                    s.push_str(&format!(
                        "{pad}        if pingnative_runtime::browser::aot_has_thrown() {{ break '__pn_catch; }}\n"
                    ));
                }
                s.push_str(&format!("{pad}    }}\n{pad}}}\n"));
            }
            if !finally_body.is_empty() {
                s.push_str(&format!(
                    "{pad}{{\n{pad}    let __saved_throw = pingnative_runtime::browser::aot_take_thrown();\n"
                ));
                for st in finally_body {
                    s.push_str(&emit_js_stmt_rust(st, indent + 1, in_loop));
                }
                s.push_str(&format!(
                    "{pad}    if !pingnative_runtime::browser::aot_has_thrown() {{ if let Some(__st_err) = __saved_throw {{ pingnative_runtime::browser::aot_set_thrown(__st_err); }} }}\n{pad}}}\n"
                ));
            }
            s
        }
        JsStmt::Throw(err_expr) => {
            let ers = emit_js_expr_rust(err_expr);
            format!(
                "{pad}{{ let __te = {ers}; pingnative_runtime::browser::aot_set_thrown(__te); return (StateValue::Null, __ping_js_get(&__env, \"this\")); }}\n"
            )
        }
        JsStmt::Return(opt) => match opt {
            Some(e) => format!(
                "{pad}{{ let __ret = {}; return (__ret, __ping_js_get(&__env, \"this\")); }}\n",
                emit_js_expr_rust(e)
            ),
            None => format!("{pad}return (StateValue::Null, __ping_js_get(&__env, \"this\"));\n"),
        },
        JsStmt::DoWhile { body, cond } => {
            let mut s = format!("{pad}'__pn_loop: loop {{\n");
            for st in body {
                s.push_str(&emit_js_stmt_rust(st, indent + 1, true));
            }
            s.push_str(&format!(
                "{pad}    if !({}).as_bool() {{ break '__pn_loop; }}\n{pad}}}\n",
                emit_js_expr_rust(cond)
            ));
            s
        }
        JsStmt::Labeled { stmt, .. } => emit_js_stmt_rust(stmt, indent, in_loop),
        JsStmt::FnDecl { .. } => String::new(),
        JsStmt::Break(_) => {
            if in_loop {
                format!("{pad}break '__pn_loop;\n")
            } else {
                String::new()
            }
        }
        JsStmt::Continue(_) => {
            if in_loop {
                format!("{pad}continue '__pn_loop;\n")
            } else {
                String::new()
            }
        }
    }
}

fn is_unsupported_dom_aot_api(name: &str) -> bool {
    matches!(name, "alert" | "confirm" | "prompt")
}

fn emit_unsupported_aot_error(name: &str) -> String {
    let message = format!("PING-E1301: `{name}` is not yet implemented for native AOT lowering");
    format!("{{ compile_error!({message:?}); StateValue::Null }}")
}

fn emit_js_args_vec_rust(args: &[JsExpr]) -> String {
    if !args.iter().any(|a| matches!(a, JsExpr::Spread(_))) {
        let arg_list: Vec<String> = args.iter().map(emit_js_expr_rust).collect();
        return format!("[{}]", arg_list.join(", "));
    }
    let mut s = String::from("{ let mut __sp_args: Vec<StateValue> = Vec::new(); ");
    for a in args {
        if let JsExpr::Spread(inner) = a {
            s.push_str(&format!(
                "__sp_args.extend_from_slice(({}).items()); ",
                emit_js_expr_rust(inner)
            ));
        } else {
            s.push_str(&format!("__sp_args.push({}); ", emit_js_expr_rust(a)));
        }
    }
    s.push_str("__sp_args }");
    s
}

fn emit_js_expr_rust(expr: &JsExpr) -> String {
    match expr {
        JsExpr::Undefined => "StateValue::Null".into(),
        JsExpr::BigInt(raw) => format!("StateValue::Text({:?}.to_string())", format!("{raw}n")),
        JsExpr::Lit(v) => match v {
            StateValue::Null => "StateValue::Null".into(),
            StateValue::Bool(b) => format!("StateValue::Bool({b})"),
            StateValue::Int(i) => format!("StateValue::Int({i})"),
            StateValue::Float(f) => format!("StateValue::Float({f:?}_f64)"),
            StateValue::Text(t) => format!("StateValue::Text({t:?}.to_string())"),
            StateValue::Array(arr) => format!(
                "StateValue::Array(vec![{}])",
                arr.iter()
                    .map(|x| emit_js_expr_rust(&JsExpr::Lit(x.clone())))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            StateValue::Object(m) => {
                let mut s = String::from("{ let mut __m = std::collections::BTreeMap::new(); ");
                for (k, val) in m {
                    s.push_str(&format!(
                        "__m.insert({k:?}.to_string(), {}); ",
                        emit_js_expr_rust(&JsExpr::Lit(val.clone()))
                    ));
                }

                s.push_str("StateValue::Object(__m) }");
                s
            }
        },
        JsExpr::Regex { pattern, flags } => format!(
            "{{ let mut __m = std::collections::BTreeMap::new(); __m.insert(\"__rx_pat\".into(), StateValue::Text({pattern:?}.into())); __m.insert(\"__rx_flags\".into(), StateValue::Text({flags:?}.into())); StateValue::Object(__m) }}"
        ),
        JsExpr::Var(name) => match name.as_str() {
            "innerWidth" => "__ping_js_try_get(&__env, \"innerWidth\").unwrap_or_else(pingnative_runtime::browser::aot_window_inner_width)".into(),
            "innerHeight" => "__ping_js_try_get(&__env, \"innerHeight\").unwrap_or_else(pingnative_runtime::browser::aot_window_inner_height)".into(),
            "devicePixelRatio" => "__ping_js_try_get(&__env, \"devicePixelRatio\").unwrap_or_else(pingnative_runtime::browser::aot_window_device_pixel_ratio)".into(),
            "document" => "__ping_js_try_get(&__env, \"document\").unwrap_or_else(pingnative_runtime::browser::aot_document_handle)".into(),
            _ => format!("__ping_js_get(&__env, {name:?})"),
        },
        JsExpr::FnRef(id) => format!(
            "{{ if let Some(__rn) = __ping_js_fn_name({id}).and_then(|__n| __ping_js_try_get_local(&__env, __n)) {{ __rn }} else {{ __ping_js_mk_cl({id}, &__env) }} }}"
        ),
        JsExpr::PostfixUpdate { var, inc } => {
            let delta = if *inc { "1" } else { "-1" };
            format!(
                "{{ let __old = __ping_js_get(&__env, {var:?}).as_i64(); __ping_js_set(&__env, {var:?}, StateValue::Int(__old + ({delta}))); StateValue::Int(__old) }}"
            )
        }
        JsExpr::UnaryNot(inner) => format!("StateValue::Bool(!({}).as_bool())", emit_js_expr_rust(inner)),
        JsExpr::UnaryNeg(inner) => format!(
            "{{ let __u = {}; if let Some(__ms) = pingnative_runtime::web_apis::is_js_date_object(&__u) {{ StateValue::Int(-__ms) }} else {{ StateValue::Int(-__u.as_i64()) }} }}",
            emit_js_expr_rust(inner)
        ),
        JsExpr::UnaryPlus(inner) => format!(
            "{{ let __u = {}; if let Some(__ms) = pingnative_runtime::web_apis::is_js_date_object(&__u) {{ StateValue::Int(__ms) }} else {{ StateValue::Int(__u.as_i64()) }} }}",
            emit_js_expr_rust(inner)
        ),
        JsExpr::UnaryBitNot(inner) => format!(
            "StateValue::Int((!(({}).as_i64() as i32)) as i64)",
            emit_js_expr_rust(inner)
        ),
        JsExpr::Assign { target, op, value } => {
            let rhs = emit_js_expr_rust(value);
            let op_sym = match op {
                JsAssignOp::Set => "=",
                JsAssignOp::Add => "+",
                JsAssignOp::Sub => "-",
                JsAssignOp::Mul => "*",
                JsAssignOp::Div => "/",
                JsAssignOp::Mod => "%",
                JsAssignOp::BitOr => "|",
                JsAssignOp::BitAnd => "&",
                JsAssignOp::BitXor => "^",
                JsAssignOp::NullishAssign => "??",
                JsAssignOp::OrAssign => "||",
                JsAssignOp::AndAssign => "&&",
            };
            match target.as_ref() {
                JsExpr::Var(v) => {
                    if *op == JsAssignOp::Set {
                        format!("{{ let __rv = {rhs}; __ping_js_set(&__env, {v:?}, __rv.clone()); __rv }}")
                    } else {
                        format!("{{ let __c = __ping_js_get(&__env, {v:?}); let __nv = __ping_js_binop({op_sym:?}, &__c, &({rhs})); __ping_js_set(&__env, {v:?}, __nv.clone()); __nv }}")
                    }
                }
                JsExpr::Prop { target: inner, prop } => {
                    if let JsExpr::Var(obj) = inner.as_ref() {
                        if *op == JsAssignOp::Set {
                            format!("{{ let __co = __ping_js_get(&__env, {obj:?}); let __rv = {rhs}; if !pingnative_runtime::browser::aot_browser_set_prop(&__co, {prop:?}, &__rv) {{ __ping_js_set(&__env, {obj:?}, __co.with_prop({prop:?}, __rv.clone())); }} __rv }}")
                        } else {
                            format!("{{ let __co = __ping_js_get(&__env, {obj:?}); let __cur = pingnative_runtime::browser::aot_browser_prop(&__co, {prop:?}).unwrap_or_else(|| __co.get_prop({prop:?})); let __nv = __ping_js_binop({op_sym:?}, &__cur, &({rhs})); if !pingnative_runtime::browser::aot_browser_set_prop(&__co, {prop:?}, &__nv) {{ __ping_js_set(&__env, {obj:?}, __co.with_prop({prop:?}, __nv.clone())); }} __nv }}")
                        }
                    } else if let JsExpr::Prop { target: inner2, prop: p0 } = inner.as_ref() {
                        if let JsExpr::Var(obj) = inner2.as_ref() {
                            format!("{{ let __co = __ping_js_get(&__env, {obj:?}); let __parent = pingnative_runtime::browser::aot_browser_prop(&__co, {p0:?}).unwrap_or_else(|| __co.get_prop({p0:?})); let __rv = {rhs}; if !pingnative_runtime::browser::aot_browser_set_nested_prop(&__co, &[{p0:?}, {prop:?}], &__rv) {{ __ping_js_set(&__env, {obj:?}, __co.with_prop({p0:?}, __parent.with_prop({prop:?}, __rv.clone()))); }} __rv }}")
                        } else {
                            format!("{{ let __parent = {}; let __rv = {rhs}; let _ = pingnative_runtime::browser::aot_browser_set_prop(&__parent, {prop:?}, &__rv); __rv }}", emit_js_expr_rust(inner))
                        }
                    } else {
                        format!("{{ let __parent = {}; let __rv = {rhs}; let _ = pingnative_runtime::browser::aot_browser_set_prop(&__parent, {prop:?}, &__rv); __rv }}", emit_js_expr_rust(inner))
                    }
                }
                JsExpr::Index { target: inner, index } => {
                    let idx_rs = emit_js_expr_rust(index);
                    if let JsExpr::Var(obj) = inner.as_ref() {
                        format!("{{ let __co = __ping_js_get(&__env, {obj:?}); let __iv = {idx_rs}; let __rv = {rhs}; let __rv_c = __rv.clone(); let __next = match __co {{ StateValue::Object(mut m) => {{ m.insert(__iv.display(), __rv_c); StateValue::Object(m) }} StateValue::Array(mut a) => {{ let ii = __iv.as_i64().max(0) as usize; while a.len() <= ii {{ a.push(StateValue::Null); }} a[ii] = __rv_c; StateValue::Array(a) }} other => other }}; __ping_js_set(&__env, {obj:?}, __next); __rv }}")
                    } else {
                        rhs
                    }
                }
                _ => rhs,
            }
        }
        JsExpr::UnaryTypeof(inner) => format!(
            "{{ let __tv = {}; match &__tv {{ StateValue::Text(t) if t.starts_with({FN_TAG_PREFIX:?}) || t.starts_with(\"__pn_fn:\") || t.starts_with(\"__pn_builtin:\") || t.starts_with(\"__pn_ev__:\") || t.starts_with(\"__pn_react_set:\") => StateValue::Text(\"function\".into()), StateValue::Object(m) if m.contains_key(\"__pn_callable\") => StateValue::Text(\"function\".into()), _ => StateValue::Text(pingnative_runtime::web_apis::js_typeof(&__tv).into()) }} }}",
            emit_js_expr_rust(inner)
        ),
        JsExpr::UnaryDelete(inner) => format!("{{ let _ = {}; StateValue::Bool(true) }}", emit_js_expr_rust(inner)),
        JsExpr::UnaryAwait(inner) => format!(
            "pingnative_runtime::browser::aot_await_promise({})",
            emit_js_expr_rust(inner)
        ),
        JsExpr::Spread(inner) => emit_js_expr_rust(inner),
        JsExpr::Seq(items) => {
            let mut s = String::from("{ let mut __sq = StateValue::Null; ");
            for item in items {
                s.push_str(&format!("__sq = {}; ", emit_js_expr_rust(item)));
            }
            s.push_str("__sq }");
            s
        }
        JsExpr::Binary { op, left, right } => {
            let lr = emit_js_expr_rust(left);
            let rr = emit_js_expr_rust(right);
            match op {
                JsBinOp::And => format!("{{ let __l = {lr}; if !__l.as_bool() {{ __l }} else {{ {rr} }} }}"),
                JsBinOp::Or => format!("{{ let __l = {lr}; if __l.as_bool() {{ __l }} else {{ {rr} }} }}"),
                JsBinOp::Nullish => format!("{{ let __l = {lr}; if matches!(__l, StateValue::Null) {{ {rr} }} else {{ __l }} }}"),
                JsBinOp::InstanceOf => {
                    if let JsExpr::Var(cname) = right.as_ref() {
                        format!(
                            "StateValue::Bool(__ping_js_instanceof(&({lr}), &StateValue::Null, Some({cname:?})))"
                        )
                    } else {
                        format!("StateValue::Bool(__ping_js_instanceof(&({lr}), &({rr}), None))")
                    }
                }
                JsBinOp::In => format!("StateValue::Bool(matches!({rr}, StateValue::Object(m) if m.contains_key(&({lr}).display())))"),
                _ => {
                    let sym = match op {
                        JsBinOp::Add => "+",
                        JsBinOp::Sub => "-",
                        JsBinOp::Mul => "*",
                        JsBinOp::Div => "/",
                        JsBinOp::Mod => "%",
                        JsBinOp::Eq | JsBinOp::StrictEq => "==",
                        JsBinOp::NotEq | JsBinOp::StrictNotEq => "!=",
                        JsBinOp::Lt => "<",
                        JsBinOp::LtEq => "<=",
                        JsBinOp::Gt => ">",
                        JsBinOp::GtEq => ">=",
                        JsBinOp::BitAnd => "&",
                        JsBinOp::BitOr => "|",
                        JsBinOp::BitXor => "^",
                        _ => "+",
                    };
                    format!("__ping_js_binop({sym:?}, &({lr}), &({rr}))")
                }
            }
        }
        JsExpr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => format!(
            "if ({}).as_bool() {{ {} }} else {{ {} }}",
            emit_js_expr_rust(cond),
            emit_js_expr_rust(then_expr),
            emit_js_expr_rust(else_expr)
        ),
        JsExpr::Array(items) => {
            let mut s = String::from("{ let mut __a = Vec::new(); ");
            for item in items {
                match item {
                    JsArrayItem::Val(e) => s.push_str(&format!("__a.push({}); ", emit_js_expr_rust(e))),
                    JsArrayItem::Spread(e) => s.push_str(&format!(
                        "__a.extend_from_slice(({}).items()); ",
                        emit_js_expr_rust(e)
                    )),
                    JsArrayItem::Hole => s.push_str("__a.push(StateValue::Null); "),
                }
            }
            s.push_str("StateValue::Array(__a) }");
            s
        }
        JsExpr::Object(entries) => {
            let mut s = String::from("{ let mut __o = StateValue::Object(std::collections::BTreeMap::new()); ");
            for entry in entries {
                match entry {
                    JsObjItem::Prop { key, val } => s.push_str(&format!(
                        "__o = __o.with_prop({key:?}, {}); ",
                        emit_js_expr_rust(val)
                    )),
                    JsObjItem::Computed { key, val } => s.push_str(&format!(
                        "__o = __o.with_prop(&({}).display(), {}); ",
                        emit_js_expr_rust(key),
                        emit_js_expr_rust(val)
                    )),
                    JsObjItem::Spread(e) => s.push_str(&format!(
                        "__o = __o.merge_object(&({})); ",
                        emit_js_expr_rust(e)
                    )),
                }
            }
            s.push_str("__o }");
            s
        }
        JsExpr::Template(segs) => {
            let mut s = String::from("{ let mut __t = String::new(); ");
            for seg in segs {
                match seg {
                    JsTemplateSeg::Lit(l) => s.push_str(&format!("__t.push_str({l:?}); ")),
                    JsTemplateSeg::Expr(e) => s.push_str(&format!(
                        "__t.push_str(&({}).display()); ",
                        emit_js_expr_rust(e)
                    )),
                }
            }
            s.push_str("StateValue::Text(__t) }");
            s
        }
        JsExpr::Prop { target, prop } => {
            if let JsExpr::Var(ns) = target.as_ref() {
                if ns == "crypto" && matches!(prop.as_str(), "randomUUID" | "getRandomValues") {
                    return format!("StateValue::Text(\"__pn_builtin:crypto.{prop}\".to_string())");
                }
                if ns == "performance" && prop == "now" {
                    return "StateValue::Text(\"__pn_builtin:performance.now\".into())".into();
                }
                if ns == "Promise"
                    && matches!(prop.as_str(), "resolve" | "reject" | "all" | "race" | "allSettled")
                {
                    return format!("StateValue::Text(\"__pn_builtin:Promise.{prop}\".into())");
                }
                if ns == "Symbol" {
                    return format!("StateValue::Text(\"__pn_sym:{prop}\".into())");
                }
                if ns == "Object" {
                    if prop == "prototype" {
                        return "{ let mut __p = std::collections::BTreeMap::new(); __p.insert(\"__pn_proto\".into(), StateValue::Text(\"Object\".into())); __p.insert(\"hasOwnProperty\".into(), StateValue::Text(\"__pn_builtin:Object.hasOwnProperty\".into())); __p.insert(\"toString\".into(), StateValue::Text(\"__pn_builtin:Object.toString\".into())); __p.insert(\"valueOf\".into(), StateValue::Text(\"__pn_builtin:Object.valueOf\".into())); StateValue::Object(__p) }".into();
                    }
                    if matches!(prop.as_str(), "keys" | "values" | "entries" | "assign" | "hasOwn" | "freeze" | "getPrototypeOf" | "fromEntries") {
                        return format!("StateValue::Text(\"__pn_builtin:Object.{prop}\".into())");
                    }
                }
                if matches!(ns.as_str(), "window" | "globalThis") {
                    match prop.as_str() {
                        "innerWidth" => return "pingnative_runtime::browser::aot_window_inner_width()".into(),
                        "innerHeight" => return "pingnative_runtime::browser::aot_window_inner_height()".into(),
                        "devicePixelRatio" => return "pingnative_runtime::browser::aot_window_device_pixel_ratio()".into(),
                        "document" => return "pingnative_runtime::browser::aot_document_handle()".into(),
                        other if is_unsupported_dom_aot_api(other) => {
                            return emit_unsupported_aot_error(other);
                        }
                        _ => {}
                    }
                }
                if ns == "document" {
                    if matches!(prop.as_str(), "body" | "documentElement" | "head" | "activeElement" | "nodeType" | "nodeName") {
                        return format!("pingnative_runtime::browser::aot_document_prop({prop:?})");
                    }
                    if is_unsupported_dom_aot_api(prop) {
                        return emit_unsupported_aot_error(prop);
                    }
                }
            }
            if prop == "length" {
                format!(
                    "{{ let __p = {}; if let Some(__bv) = pingnative_runtime::browser::aot_browser_prop(&__p, \"length\") {{ __bv }} else {{ StateValue::Int(match &__p {{ StateValue::Text(s) => s.chars().count() as i64, StateValue::Array(a) => a.len() as i64, _ => __p.get_prop(\"length\").as_i64() }}) }} }}",
                    emit_js_expr_rust(target)
                )
            } else if matches!(prop.as_str(), "hasOwnProperty" | "propertyIsEnumerable") {
                format!(
                    "{{ let __p = {}; let __pv = pingnative_runtime::browser::aot_browser_prop(&__p, {prop:?}).unwrap_or_else(|| __p.get_prop({prop:?})); if matches!(__pv, StateValue::Null) && matches!(__p, StateValue::Object(_)) {{ StateValue::Text(format!(\"__pn_builtin:Object.{prop}\")) }} else {{ __pv }} }}",
                    emit_js_expr_rust(target)
                )
            } else {
                format!(
                    "{{ let __p = {}; pingnative_runtime::browser::aot_browser_prop(&__p, {prop:?}).unwrap_or_else(|| __p.get_prop({prop:?})) }}",
                    emit_js_expr_rust(target)
                )
            }
        }
        JsExpr::Index { target, index } => format!(
            "{{ let __t = {}; let __i = {}; match __i {{ StateValue::Text(k) => __t.get_prop(&k), other => __t.get_index(other.as_i64().max(0) as usize) }} }}",
            emit_js_expr_rust(target),
            emit_js_expr_rust(index)
        ),
        JsExpr::OptionalProp { target, prop } => format!(
            "{{ let __t = {}; if matches!(__t, StateValue::Null) {{ StateValue::Null }} else {{ __t.get_prop({prop:?}) }} }}",
            emit_js_expr_rust(target)
        ),
        JsExpr::OptionalIndex { target, index } => format!(
            "{{ let __t = {}; if matches!(__t, StateValue::Null) {{ StateValue::Null }} else {{ let __i = {}; match __i {{ StateValue::Text(k) => __t.get_prop(&k), other => __t.get_index(other.as_i64().max(0) as usize) }} }} }}",
            emit_js_expr_rust(target),
            emit_js_expr_rust(index)
        ),
        JsExpr::OptionalChain { root, .. } => format!(
            "{{ let _ = {}; StateValue::Null }}",
            emit_js_expr_rust(root)
        ),
        JsExpr::New { class_name, args } => {
            if class_name == "RegExp" {
                let p = args.first().map(emit_js_expr_rust).unwrap_or_else(|| "StateValue::Null".into());
                let f = args.get(1).map(emit_js_expr_rust).unwrap_or_else(|| "StateValue::Null".into());
                format!(
                    "{{ let mut __m = std::collections::BTreeMap::new(); __m.insert(\"__rx_pat\".into(), StateValue::Text(({p}).display())); __m.insert(\"__rx_flags\".into(), StateValue::Text(({f}).display())); StateValue::Object(__m) }}"
                )
            } else if class_name == "Date" {
                let arg_list: Vec<String> = args.iter().map(emit_js_expr_rust).collect();
                format!("pingnative_runtime::web_apis::js_date_new(&[{}])", arg_list.join(", "))
            } else if class_name == "ResizeObserver" {
                let cb = args
                    .first()
                    .map(emit_js_expr_rust)
                    .unwrap_or_else(|| "StateValue::Null".into());
                format!("pingnative_runtime::browser::aot_new_resize_observer(&({cb}))")
            } else if class_name == "IntersectionObserver" {
                let cb = args
                    .first()
                    .map(emit_js_expr_rust)
                    .unwrap_or_else(|| "StateValue::Null".into());
                let opts = args
                    .get(1)
                    .map(emit_js_expr_rust)
                    .unwrap_or_else(|| "StateValue::Null".into());
                format!("pingnative_runtime::browser::aot_new_intersection_observer(&({cb}), &({opts}))")
            } else if class_name == "MutationObserver" {
                let cb = args
                    .first()
                    .map(emit_js_expr_rust)
                    .unwrap_or_else(|| "StateValue::Null".into());
                format!("pingnative_runtime::browser::aot_new_mutation_observer(&({cb}))")
            } else if class_name == "Promise" {
                let exec = args
                    .first()
                    .map(emit_js_expr_rust)
                    .unwrap_or_else(|| "StateValue::Null".into());
                format!("pingnative_runtime::browser::aot_promise_new(&({exec}))")
            } else if class_name == "CSSStyleSheet" {
                "pingnative_runtime::browser::aot_new_css_stylesheet()".into()
            } else if matches!(
                class_name.as_str(),
                "Event"
                    | "CustomEvent"
                    | "KeyboardEvent"
                    | "MouseEvent"
                    | "PointerEvent"
                    | "TouchEvent"
                    | "FocusEvent"
                    | "InputEvent"
            ) {
                let ev_t = args
                    .first()
                    .map(emit_js_expr_rust)
                    .unwrap_or_else(|| "StateValue::Null".into());
                let ev_i = args
                    .get(1)
                    .map(emit_js_expr_rust)
                    .unwrap_or_else(|| "StateValue::Null".into());
                format!(
                    "pingnative_runtime::browser::aot_new_dom_event({class_name:?}, &({ev_t}), &({ev_i}))"
                )
            } else if is_unsupported_dom_aot_api(class_name) {
                emit_unsupported_aot_error(class_name)
            } else if matches!(class_name.as_str(), "Map" | "WeakMap") {
                if let Some(a0) = args.first() {
                    let a0_r = emit_js_expr_rust(a0);
                    format!(
                        "{{ let mut __mm = std::collections::BTreeMap::new(); for __pair in ({a0_r}).items() {{ let __pi = __pair.items(); if !__pi.is_empty() {{ let __k = __pi[0].display(); let __v = __pi.get(1).cloned().unwrap_or(StateValue::Null); __mm.insert(__k, __v); }} }} let mut __obj = std::collections::BTreeMap::new(); __obj.insert(\"__type\".into(), StateValue::Text(\"Map\".into())); __obj.insert(\"__map\".into(), StateValue::Object(__mm)); StateValue::Object(__obj) }}"
                    )
                } else {
                    "{ let mut __obj = std::collections::BTreeMap::new(); __obj.insert(\"__type\".into(), StateValue::Text(\"Map\".into())); __obj.insert(\"__map\".into(), StateValue::Object(std::collections::BTreeMap::new())); StateValue::Object(__obj) }".into()
                }
            } else if matches!(class_name.as_str(), "Set" | "WeakSet") {
                if let Some(a0) = args.first() {
                    let a0_r = emit_js_expr_rust(a0);
                    format!(
                        "{{ let mut __uniq = Vec::new(); for __it in ({a0_r}).items() {{ if !__uniq.contains(__it) {{ __uniq.push(__it.clone()); }} }} let mut __obj = std::collections::BTreeMap::new(); __obj.insert(\"__type\".into(), StateValue::Text(\"Set\".into())); __obj.insert(\"__items\".into(), StateValue::Array(__uniq)); StateValue::Object(__obj) }}"
                    )
                } else {
                    "{ let mut __obj = std::collections::BTreeMap::new(); __obj.insert(\"__type\".into(), StateValue::Text(\"Set\".into())); __obj.insert(\"__items\".into(), StateValue::Array(Vec::new())); StateValue::Object(__obj) }".into()
                }
            } else if class_name == "Uint8Array" {
                let n = args.first().map(emit_js_expr_rust).unwrap_or_else(|| "StateValue::Int(0)".into());
                format!("StateValue::Array(vec![StateValue::Int(0); ({n}).as_i64().clamp(0, 65_536) as usize])")
            } else if class_name == "Array" {
                if args.is_empty() {
                    "StateValue::Array(Vec::new())".into()
                } else if args.len() == 1 {
                    let a0 = emit_js_expr_rust(&args[0]);
                    format!(
                        "{{ let __a0 = {a0}; if matches!(__a0, StateValue::Int(_) | StateValue::Float(_)) {{ StateValue::Array(vec![StateValue::Null; __a0.as_i64().clamp(0, 65_536) as usize]) }} else {{ StateValue::Array(vec![__a0]) }} }}"
                    )
                } else {
                    let arg_list: Vec<String> = args.iter().map(emit_js_expr_rust).collect();
                    format!("StateValue::Array(vec![{}])", arg_list.join(", "))
                }
            } else {
                let arg_list: Vec<String> = args.iter().map(emit_js_expr_rust).collect();
                let args_arr = format!("[{}]", arg_list.join(", "));
                format!(
                    "{{ let mut __inst = std::collections::BTreeMap::new(); __inst.insert(\"__cls\".into(), StateValue::Text({class_name:?}.into())); let __obj = StateValue::Object(__inst); if let Some(__cid) = __ping_js_lookup_ctor({class_name:?}) {{ let (__ret, __ut) = __ping_js_dispatch_this_fn(__cid, __obj, &{args_arr}); if matches!(__ret, StateValue::Object(_)) {{ __ret }} else {{ __ut }} }} else {{ __obj }} }}"
                )
            }
        }
        JsExpr::NewExpr { callee, args } => {
            if let JsExpr::Var(name) = callee.as_ref() {
                if name == "ResizeObserver" {
                    let cb = args
                        .first()
                        .map(emit_js_expr_rust)
                        .unwrap_or_else(|| "StateValue::Null".into());
                    return format!("pingnative_runtime::browser::aot_new_resize_observer(&({cb}))");
                }
                if name == "IntersectionObserver" {
                    let cb = args
                        .first()
                        .map(emit_js_expr_rust)
                        .unwrap_or_else(|| "StateValue::Null".into());
                    let opts = args
                        .get(1)
                        .map(emit_js_expr_rust)
                        .unwrap_or_else(|| "StateValue::Null".into());
                    return format!(
                        "pingnative_runtime::browser::aot_new_intersection_observer(&({cb}), &({opts}))"
                    );
                }
                if name == "MutationObserver" {
                    let cb = args
                        .first()
                        .map(emit_js_expr_rust)
                        .unwrap_or_else(|| "StateValue::Null".into());
                    return format!("pingnative_runtime::browser::aot_new_mutation_observer(&({cb}))");
                }
                if name == "Promise" {
                    let exec = args
                        .first()
                        .map(emit_js_expr_rust)
                        .unwrap_or_else(|| "StateValue::Null".into());
                    return format!("pingnative_runtime::browser::aot_promise_new(&({exec}))");
                }
                if name == "CSSStyleSheet" {
                    return "pingnative_runtime::browser::aot_new_css_stylesheet()".into();
                }
                if matches!(name.as_str(), "Map" | "WeakMap") {
                    return if let Some(a0) = args.first() {
                        let a0_r = emit_js_expr_rust(a0);
                        format!(
                            "{{ let mut __mm = std::collections::BTreeMap::new(); for __pair in ({a0_r}).items() {{ let __pi = __pair.items(); if !__pi.is_empty() {{ let __k = __pi[0].display(); let __v = __pi.get(1).cloned().unwrap_or(StateValue::Null); __mm.insert(__k, __v); }} }} let mut __obj = std::collections::BTreeMap::new(); __obj.insert(\"__type\".into(), StateValue::Text(\"Map\".into())); __obj.insert(\"__map\".into(), StateValue::Object(__mm)); StateValue::Object(__obj) }}"
                        )
                    } else {
                        "{ let mut __obj = std::collections::BTreeMap::new(); __obj.insert(\"__type\".into(), StateValue::Text(\"Map\".into())); __obj.insert(\"__map\".into(), StateValue::Object(std::collections::BTreeMap::new())); StateValue::Object(__obj) }".into()
                    };
                }
                if matches!(name.as_str(), "Set" | "WeakSet") {
                    return if let Some(a0) = args.first() {
                        let a0_r = emit_js_expr_rust(a0);
                        format!(
                            "{{ let mut __uniq = Vec::new(); for __it in ({a0_r}).items() {{ if !__uniq.contains(__it) {{ __uniq.push(__it.clone()); }} }} let mut __obj = std::collections::BTreeMap::new(); __obj.insert(\"__type\".into(), StateValue::Text(\"Set\".into())); __obj.insert(\"__items\".into(), StateValue::Array(__uniq)); StateValue::Object(__obj) }}"
                        )
                    } else {
                        "{ let mut __obj = std::collections::BTreeMap::new(); __obj.insert(\"__type\".into(), StateValue::Text(\"Set\".into())); __obj.insert(\"__items\".into(), StateValue::Array(Vec::new())); StateValue::Object(__obj) }".into()
                    };
                }
                if matches!(
                    name.as_str(),
                    "Event"
                        | "CustomEvent"
                        | "KeyboardEvent"
                        | "MouseEvent"
                        | "PointerEvent"
                        | "TouchEvent"
                        | "FocusEvent"
                        | "InputEvent"
                ) {
                    let ev_t = args
                        .first()
                        .map(emit_js_expr_rust)
                        .unwrap_or_else(|| "StateValue::Null".into());
                    let ev_i = args
                        .get(1)
                        .map(emit_js_expr_rust)
                        .unwrap_or_else(|| "StateValue::Null".into());
                    return format!(
                        "pingnative_runtime::browser::aot_new_dom_event({name:?}, &({ev_t}), &({ev_i}))"
                    );
                }
                if is_unsupported_dom_aot_api(name) {
                    return emit_unsupported_aot_error(name);
                }
            }
            let ce = emit_js_expr_rust(callee);
            let arg_list: Vec<String> = args.iter().map(emit_js_expr_rust).collect();
            let args_arr = format!("[{}]", arg_list.join(", "));
            format!(
                "{{ let __cv = {ce}; if matches!(&__cv, StateValue::Text(t) if t == \"__pn_builtin:Date\") {{ pingnative_runtime::web_apis::js_date_new(&{args_arr}) }} else {{ StateValue::Object(std::collections::BTreeMap::new()) }} }}"
            )
        }
        JsExpr::Call { callee, args } => {
            let args_arr = emit_js_args_vec_rust(args);
            let arg0_wb_stmt = match args.first() {
                Some(JsExpr::Var(vn)) => format!(
                    "if let Some(__wb0) = __ping_js_take_arg0_wb() {{ __ping_js_set(&__env, {vn:?}, __wb0); }}"
                ),
                Some(JsExpr::Prop { target: inner, prop: p0 }) => {
                    if let JsExpr::Var(vn) = inner.as_ref() {
                        format!(
                            "if let Some(__wb0) = __ping_js_take_arg0_wb() {{ let __cur0 = __ping_js_get(&__env, {vn:?}); __ping_js_set(&__env, {vn:?}, __cur0.with_prop({p0:?}, __wb0)); }}"
                        )
                    } else {
                        "let _ = __ping_js_take_arg0_wb();".into()
                    }
                }
                _ => "let _ = __ping_js_take_arg0_wb();".into(),
            };
            match callee.as_ref() {
                JsExpr::FnRef(id) => format!(
                    "{{ let __fr = if let Some(__rn) = __ping_js_fn_name({id}).and_then(|__n| __ping_js_try_get_local(&__env, __n)) {{ __ping_js_invoke_val(__rn, StateValue::Null, &{args_arr}) }} else {{ __ping_js_fn_{id}(&{args_arr}) }}; {arg0_wb_stmt} __fr }}"
                ),
                JsExpr::Var(name) => {
                    match name.as_str() {
                        "Object" => {
                            let a0 = args
                                .first()
                                .map(emit_js_expr_rust)
                                .unwrap_or_else(|| "StateValue::Null".into());
                            return format!(
                                "{{ let __ov = {a0}; match __ov {{ StateValue::Object(_) | StateValue::Array(_) => __ov, _ => StateValue::Object(std::collections::BTreeMap::new()) }} }}"
                            );
                        }
                        "Array" => {
                            if args.len() == 1 {
                                let a0 = emit_js_expr_rust(&args[0]);
                                return format!(
                                    "{{ let __av = {a0}; if matches!(__av, StateValue::Int(_) | StateValue::Float(_)) {{ StateValue::Array(vec![StateValue::Null; __av.as_i64().clamp(0, 65_536) as usize]) }} else {{ StateValue::Array(vec![__av]) }} }}"
                                );
                            }
                            return format!("StateValue::Array({args_arr}.to_vec())");
                        }
                        "String" => {
                            let a0 = args
                                .first()
                                .map(emit_js_expr_rust)
                                .unwrap_or_else(|| "StateValue::Null".into());
                            return format!("StateValue::Text(({a0}).display())");
                        }
                        "Number" => {
                            let a0 = args
                                .first()
                                .map(emit_js_expr_rust)
                                .unwrap_or_else(|| "StateValue::Int(0)".into());
                            return format!(
                                "{{ let __n = {a0}; if matches!(__n, StateValue::Int(_) | StateValue::Float(_)) {{ __n }} else if let Some(ms) = pingnative_runtime::web_apis::is_js_date_object(&__n) {{ StateValue::Int(ms) }} else {{ StateValue::Float(__n.as_f64()) }} }}"
                            );
                        }
                        "Boolean" => {
                            let a0 = args
                                .first()
                                .map(emit_js_expr_rust)
                                .unwrap_or_else(|| "StateValue::Bool(false)".into());
                            return format!("StateValue::Bool(({a0}).as_bool())");
                        }
                        "parseInt" => {
                            let a0 = args
                                .first()
                                .map(emit_js_expr_rust)
                                .unwrap_or_else(|| "StateValue::Null".into());
                            return format!(
                                "StateValue::Int(({a0}).display().trim().parse::<i64>().unwrap_or_else(|_| ({a0}).as_i64()))"
                            );
                        }
                        "parseFloat" => {
                            let a0 = args
                                .first()
                                .map(emit_js_expr_rust)
                                .unwrap_or_else(|| "StateValue::Null".into());
                            return format!(
                                "StateValue::Float(({a0}).display().trim().parse::<f64>().unwrap_or_else(|_| ({a0}).as_f64()))"
                            );
                        }
                        "requestAnimationFrame" => {
                            let cb = args
                                .first()
                                .map(emit_js_expr_rust)
                                .unwrap_or_else(|| "StateValue::Null".into());
                            return format!(
                                "pingnative_runtime::browser::aot_request_animation_frame(&({cb}))"
                            );
                        }
                        "cancelAnimationFrame" => {
                            let id = args
                                .first()
                                .map(emit_js_expr_rust)
                                .unwrap_or_else(|| "StateValue::Null".into());
                            return format!(
                                "pingnative_runtime::browser::aot_cancel_animation_frame(&({id}))"
                            );
                        }
                        "matchMedia" => {
                            let q = args
                                .first()
                                .map(emit_js_expr_rust)
                                .unwrap_or_else(|| "StateValue::Null".into());
                            return format!("pingnative_runtime::browser::aot_match_media(&({q}))");
                        }
                        "getComputedStyle" => {
                            let t = args
                                .first()
                                .map(emit_js_expr_rust)
                                .unwrap_or_else(|| "StateValue::Null".into());
                            return format!(
                                "pingnative_runtime::browser::aot_get_computed_style(&({t}))"
                            );
                        }
                        "getSelection" => {
                            return "pingnative_runtime::browser::aot_get_selection()".into();
                        }
                        "queueMicrotask" => {
                            let cb = args
                                .first()
                                .map(emit_js_expr_rust)
                                .unwrap_or_else(|| "StateValue::Null".into());
                            return format!(
                                "{{ pingnative_runtime::browser::aot_queue_microtask(&({cb})); StateValue::Null }}"
                            );
                        }
                        "setTimeout" => {
                            let cb = args
                                .first()
                                .map(emit_js_expr_rust)
                                .unwrap_or_else(|| "StateValue::Null".into());
                            let ms = args
                                .get(1)
                                .map(emit_js_expr_rust)
                                .unwrap_or_else(|| "StateValue::Int(0)".into());
                            let extra_args: Vec<String> =
                                args.iter().skip(2).map(emit_js_expr_rust).collect();
                            return format!(
                                "StateValue::Int(pingnative_runtime::browser::aot_set_timeout(&({cb}), ({ms}).as_f64(), &[{}]))",
                                extra_args.join(", ")
                            );
                        }
                        "clearTimeout" | "clearInterval" => {
                            let tid = args
                                .first()
                                .map(emit_js_expr_rust)
                                .unwrap_or_else(|| "StateValue::Int(0)".into());
                            return format!(
                                "{{ pingnative_runtime::browser::aot_clear_timeout(({tid}).as_i64()); StateValue::Null }}"
                            );
                        }
                        "createPortal" => {
                            let ch = args
                                .first()
                                .map(emit_js_expr_rust)
                                .unwrap_or_else(|| "StateValue::Null".into());
                            let tgt = args
                                .get(1)
                                .map(emit_js_expr_rust)
                                .unwrap_or_else(|| "StateValue::Null".into());
                            return format!("__ping_js_make_portal({ch}, {tgt})");
                        }
                        other if is_unsupported_dom_aot_api(other) => {
                            return emit_unsupported_aot_error(other);
                        }
                        _ => {}
                    }
                    format!(
                        "{{ let __f = __ping_js_get(&__env, {name:?}); let __cr = __ping_js_invoke_val(__f, StateValue::Null, &{args_arr}); {arg0_wb_stmt} __cr }}"
                    )
                }
                JsExpr::Prop { target, prop } => {
                    if let JsExpr::Var(ns) = target.as_ref() {
                        if ns == "performance" && prop == "now" {
                            return "pingnative_runtime::browser::aot_performance_now()".into();
                        }
                        if matches!(ns.as_str(), "window" | "globalThis") {
                            match prop.as_str() {
                                "requestAnimationFrame" => {
                                    let cb = args
                                        .first()
                                        .map(emit_js_expr_rust)
                                        .unwrap_or_else(|| "StateValue::Null".into());
                                    return format!(
                                        "pingnative_runtime::browser::aot_request_animation_frame(&({cb}))"
                                    );
                                }
                                "cancelAnimationFrame" => {
                                    let id = args
                                        .first()
                                        .map(emit_js_expr_rust)
                                        .unwrap_or_else(|| "StateValue::Null".into());
                                    return format!(
                                        "pingnative_runtime::browser::aot_cancel_animation_frame(&({id}))"
                                    );
                                }
                                "matchMedia" => {
                                    let q = args
                                        .first()
                                        .map(emit_js_expr_rust)
                                        .unwrap_or_else(|| "StateValue::Null".into());
                                    return format!(
                                        "pingnative_runtime::browser::aot_match_media(&({q}))"
                                    );
                                }
                                "getComputedStyle" => {
                                    let t = args
                                        .first()
                                        .map(emit_js_expr_rust)
                                        .unwrap_or_else(|| "StateValue::Null".into());
                                    return format!(
                                        "pingnative_runtime::browser::aot_get_computed_style(&({t}))"
                                    );
                                }
                                "getSelection" => {
                                    return "pingnative_runtime::browser::aot_get_selection()".into();
                                }
                                other if is_unsupported_dom_aot_api(other) => {
                                    return emit_unsupported_aot_error(other);
                                }
                                _ => {}
                            }
                        }
                        if ns == "document" {
                            match prop.as_str() {
                                "createElement" => {
                                    let a0 = args.first().map(emit_js_expr_rust).unwrap_or_else(|| "StateValue::Null".into());
                                    return format!("pingnative_runtime::browser::aot_document_create_element(&({a0}))");
                                }
                                "createElementNS" => {
                                    let a0 = args.first().map(emit_js_expr_rust).unwrap_or_else(|| "StateValue::Null".into());
                                    let a1 = args.get(1).map(emit_js_expr_rust).unwrap_or_else(|| "StateValue::Null".into());
                                    return format!("pingnative_runtime::browser::aot_document_create_element_ns(&({a0}), &({a1}))");
                                }
                                "createTextNode" => {
                                    let a0 = args.first().map(emit_js_expr_rust).unwrap_or_else(|| "StateValue::Null".into());
                                    return format!("pingnative_runtime::browser::aot_document_create_text_node(&({a0}))");
                                }
                                "createDocumentFragment" => {
                                    return "pingnative_runtime::browser::aot_document_create_fragment()".into();
                                }
                                "getElementById" => {
                                    let a0 = args.first().map(emit_js_expr_rust).unwrap_or_else(|| "StateValue::Null".into());
                                    return format!("pingnative_runtime::browser::aot_document_get_element_by_id(&({a0}))");
                                }
                                "querySelector" => {
                                    let a0 = args.first().map(emit_js_expr_rust).unwrap_or_else(|| "StateValue::Null".into());
                                    return format!("pingnative_runtime::browser::aot_query_selector(&pingnative_runtime::browser::aot_document_handle(), &({a0}))");
                                }
                                "querySelectorAll" => {
                                    let a0 = args.first().map(emit_js_expr_rust).unwrap_or_else(|| "StateValue::Null".into());
                                    return format!("pingnative_runtime::browser::aot_query_selector_all(&pingnative_runtime::browser::aot_document_handle(), &({a0}))");
                                }
                                "getSelection" => {
                                    return "pingnative_runtime::browser::aot_get_selection()".into();
                                }
                                other if is_unsupported_dom_aot_api(other) => {
                                    return emit_unsupported_aot_error(other);
                                }
                                _ => {}
                            }
                        }
                        if matches!(ns.as_str(), "React" | "ReactDOM") && prop == "createPortal" {
                            let ch = args
                                .first()
                                .map(emit_js_expr_rust)
                                .unwrap_or_else(|| "StateValue::Null".into());
                            let tgt = args
                                .get(1)
                                .map(emit_js_expr_rust)
                                .unwrap_or_else(|| "StateValue::Null".into());
                            return format!("__ping_js_make_portal({ch}, {tgt})");
                        }
                        match ns.as_str() {
                            "Math" => return format!("pingnative_runtime::web_apis::js_math_call({prop:?}, &{args_arr})"),
                            "Object" if prop == "defineProperty" => {
                                let tgt_wb = match args.first() {
                                    Some(JsExpr::Var(vn)) => format!("__ping_js_set(&__env, {vn:?}, __res.clone());"),
                                    Some(JsExpr::Prop { target: inner, prop: p0 }) => {
                                        if let JsExpr::Var(vn) = inner.as_ref() {
                                            format!("let __co = __ping_js_get(&__env, {vn:?}); __ping_js_set(&__env, {vn:?}, __co.with_prop({p0:?}, __res.clone()));")
                                        } else {
                                            String::new()
                                        }
                                    }
                                    _ => String::new(),
                                };
                                return format!("{{ let __oa = {args_arr}; let __res = if __oa.len() >= 3 {{ pingnative_runtime::browser::aot_fn_define_property(&__oa[0], &__oa[1].display(), &__oa[2]).unwrap_or_else(|| pingnative_runtime::web_apis::js_object_call(\"defineProperty\", &__oa)) }} else {{ pingnative_runtime::web_apis::js_object_call(\"defineProperty\", &__oa) }}; {tgt_wb} __res }}");
                            }
                            "Object" if matches!(prop.as_str(), "assign" | "defineProperties" | "setPrototypeOf") => {
                                let tgt_wb = match args.first() {
                                    Some(JsExpr::Var(vn)) => format!("__ping_js_set(&__env, {vn:?}, __res.clone());"),
                                    Some(JsExpr::Prop { target: inner, prop: p0 }) => {
                                        if let JsExpr::Var(vn) = inner.as_ref() {
                                            format!("let __co = __ping_js_get(&__env, {vn:?}); __ping_js_set(&__env, {vn:?}, __co.with_prop({p0:?}, __res.clone()));")
                                        } else {
                                            String::new()
                                        }
                                    }
                                    _ => String::new(),
                                };
                                return format!("{{ let __oa = {args_arr}; let __res = pingnative_runtime::web_apis::js_object_call({prop:?}, &__oa); {tgt_wb} __res }}");
                            }
                            "Object" => return format!("pingnative_runtime::web_apis::js_object_call({prop:?}, &{args_arr})"),
                            "JSON" if prop == "parse" => {
                                let a0 = args.first().map(emit_js_expr_rust).unwrap_or_else(|| "StateValue::Null".into());
                                return format!("pingnative_runtime::json::parse_json(&({a0}).display()).unwrap_or(StateValue::Null)");
                            }
                            "JSON" if prop == "stringify" => {
                                let a0 = args.first().map(emit_js_expr_rust).unwrap_or_else(|| "StateValue::Null".into());
                                return format!("StateValue::Text(pingnative_runtime::json::stringify_json(&({a0})))");
                            }
                            "Promise" if prop == "resolve" => {
                                let a0 = args.first().map(emit_js_expr_rust).unwrap_or_else(|| "StateValue::Null".into());
                                return format!("pingnative_runtime::browser::aot_promise_resolve(&({a0}))");
                            }
                            "Promise" if prop == "reject" => {
                                let a0 = args.first().map(emit_js_expr_rust).unwrap_or_else(|| "StateValue::Null".into());
                                return format!("pingnative_runtime::browser::aot_promise_reject(&({a0}))");
                            }
                            "Promise" if prop == "all" => {
                                let a0 = args.first().map(emit_js_expr_rust).unwrap_or_else(|| "StateValue::Array(Vec::new())".into());
                                return format!("pingnative_runtime::browser::aot_promise_all(&({a0}))");
                            }
                            "Promise" if prop == "race" => {
                                let a0 = args.first().map(emit_js_expr_rust).unwrap_or_else(|| "StateValue::Array(Vec::new())".into());
                                return format!("pingnative_runtime::browser::aot_promise_race(&({a0}))");
                            }
                            "Promise" if prop == "allSettled" => {
                                let a0 = args.first().map(emit_js_expr_rust).unwrap_or_else(|| "StateValue::Array(Vec::new())".into());
                                return format!("pingnative_runtime::browser::aot_promise_all_settled(&({a0}))");
                            }
                            "Array" if prop == "from" => return format!("pingnative_runtime::web_apis::js_array_from({args_arr}.first().unwrap_or(&StateValue::Null))"),
                            "crypto" if prop == "randomUUID" => return "StateValue::Text(pingnative_runtime::web_apis::random_uuid_v4())".into(),
                            "crypto" if prop == "getRandomValues" => {
                                let tgt0 = args.first().map(emit_js_expr_rust).unwrap_or_else(|| "StateValue::Int(16)".into());
                                if let Some(JsExpr::Var(vn)) = args.first() {
                                    return format!("{{ let __f = pingnative_runtime::web_apis::js_crypto_get_random_values(&({tgt0})); __ping_js_set(&__env, {vn:?}, __f.clone()); __f }}");
                                }
                                return format!("pingnative_runtime::web_apis::js_crypto_get_random_values(&({tgt0}))");
                            }
                            "Date" if prop == "now" => return "StateValue::Int(pingnative_runtime::web_apis::js_date_now_ms())".into(),
                            "Date" if prop == "parse" => {
                                let a0 = args.first().map(emit_js_expr_rust).unwrap_or_else(|| "StateValue::Null".into());
                                return format!("pingnative_runtime::web_apis::js_date_parse_ms(&({a0}).display()).map(StateValue::Int).unwrap_or(StateValue::Null)");
                            }
                            "Date" if prop == "UTC" => return format!("StateValue::Int(pingnative_runtime::web_apis::js_date_utc_ms(&{args_arr}))"),
                            "Symbol" if prop == "for" => {
                                let a0 = args.first().map(emit_js_expr_rust).unwrap_or_else(|| "StateValue::Null".into());
                                return format!("StateValue::Text(format!(\"__pn_sym:{{}}\", ({a0}).display()))");
                            }
                            _ => {}
                        }
                    }
                    let recv = emit_js_expr_rust(target);
                    let mut_writeback = if let JsExpr::Var(vn) = target.as_ref() {
                        format!("if let Some(__nd) = __du {{ __ping_js_set(&__env, {vn:?}, __nd); }}")
                    } else if let JsExpr::Prop { target: obj_t, prop: obj_p } = target.as_ref() {
                        if let JsExpr::Var(obj_vn) = obj_t.as_ref() {
                            format!("if let Some(__nd) = __du {{ let __cur_o = __ping_js_get(&__env, {obj_vn:?}); __ping_js_set(&__env, {obj_vn:?}, __cur_o.with_prop({obj_p:?}, __nd)); }}")
                        } else {
                            String::new()
                        }
                    } else {
                        String::new()
                    };
                    format!(
                        "{{ let __r = {recv}; let __args = {args_arr}; let (__res, __du) = __ping_js_call_method(__r, {prop:?}, &__args); {mut_writeback} __res }}"
                    )
                }
                _ => "StateValue::Null".into(),
            }
        }
        JsExpr::Yield { .. } => "StateValue::Null".into(),
    }
}

/// Evaluates built-in extra Lodash runtime functions for parity across adapters and `js_aot`.
pub fn eval_extended_lodash(method: &str, args: &[StateValue]) -> Option<StateValue> {
    let a0 = args.first()?;
    Some(match method {
        "uniq" => lodash_uniq(a0),
        "compact" => lodash_compact(a0),
        "flatten" => lodash_flatten(a0),
        "chunk" => lodash_chunk(a0, args.get(1).map(StateValue::as_i64).unwrap_or(1)),
        "capitalize" => StateValue::Text(lodash_capitalize(&a0.display())),
        "camelCase" => StateValue::Text(lodash_camel_case(&a0.display())),
        "kebabCase" => StateValue::Text(lodash_kebab_case(&a0.display())),
        "snakeCase" => StateValue::Text(lodash_snake_case(&a0.display())),
        "truncate" => StateValue::Text(lodash_truncate(
            &a0.display(),
            args.get(1).map(StateValue::as_i64).unwrap_or(30).max(0) as usize,
        )),
        "pick" => lodash_pick(a0, args.get(1).unwrap_or(&StateValue::Null)),
        "omit" => lodash_omit(a0, args.get(1).unwrap_or(&StateValue::Null)),
        "groupBy" => lodash_group_by(
            a0,
            &args.get(1).map(StateValue::display).unwrap_or_default(),
        ),
        "sortBy" => lodash_sort_by(
            a0,
            &args.get(1).map(StateValue::display).unwrap_or_default(),
        ),
        "get" => lodash_get(
            a0,
            &args.get(1).map(StateValue::display).unwrap_or_default(),
            args.get(2).cloned().unwrap_or(StateValue::Null),
        ),
        _ => return None,
    })
}

#[cfg(test)]
mod loop_control_tests {
    use super::*;

    #[test]
    fn loop_control_inside_try_targets_the_enclosing_loop() {
        let stmt = JsStmt::While {
            cond: JsExpr::Lit(StateValue::Bool(true)),
            body: vec![JsStmt::TryCatch {
                try_body: vec![JsStmt::Continue(None), JsStmt::Break(None)],
                catch_var: None,
                catch_body: Vec::new(),
                finally_body: Vec::new(),
            }],
        };

        let rust = emit_js_stmt_rust(&stmt, 0, false);
        assert!(rust.contains("'__pn_loop: while"));
        assert!(rust.contains("continue '__pn_loop;"));
        assert!(rust.contains("break '__pn_loop;"));
    }
}
