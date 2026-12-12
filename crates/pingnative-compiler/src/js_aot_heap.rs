// M5.1 + M5.2 + M5.3: Primitive, Object, Array, Function, and Closure AOT code generation
// targeting `pingnative_js_runtime`.
// This module is included from `js_aot.rs` so `JsAotBundle`, `JsFuncIr`,
// `JsStmt`, `JsExpr`, `JsBinOp`, `JsPattern`, etc. are directly in scope.

#[derive(Clone, Debug)]
struct HeapScopeFrame {
    slots: BTreeMap<String, usize>,
    fn_decls: Vec<(String, usize)>,
    hoisted_fn_ids: HashMap<usize, usize>,
}

impl HeapScopeFrame {
    fn new() -> Self {
        Self {
            slots: BTreeMap::new(),
            fn_decls: Vec::new(),
            hoisted_fn_ids: HashMap::new(),
        }
    }

    fn alloc_slot(&mut self, name: &str) -> usize {
        if let Some(&s) = self.slots.get(name) {
            s
        } else {
            let s = self.slots.len();
            self.slots.insert(name.to_string(), s);
            s
        }
    }
}

#[derive(Clone, Debug)]
struct HeapScopeChain {
    frames: Vec<HeapScopeFrame>,
    classes: std::sync::Arc<BTreeMap<String, JsClassDef>>,
    super_class: Option<String>,
    live_globals: std::sync::Arc<HashSet<String>>,
}

impl HeapScopeChain {
    fn resolve_var(&self, name: &str) -> Option<(usize, usize)> {
        for (depth, frame) in self.frames.iter().rev().enumerate() {
            if let Some(&slot) = frame.slots.get(name) {
                return Some((depth, slot));
            }
        }
        None
    }

    fn resolve_hoisted_fn(&self, fn_id: usize) -> Option<(usize, usize)> {
        for (depth, frame) in self.frames.iter().rev().enumerate() {
            if let Some(&slot) = frame.hoisted_fn_ids.get(&fn_id) {
                return Some((depth, slot));
            }
        }
        None
    }
}

fn collect_scope_decls_shallow(stmts: &[JsStmt], frame: &mut HeapScopeFrame) {
    for st in stmts {
        match st {
            JsStmt::VarDecl {
                pattern,
                is_var: false,
                ..
            } => collect_pattern_names(pattern, frame),
            JsStmt::FnDecl { name, fn_id } => {
                let slot = frame.alloc_slot(name);
                frame.fn_decls.push((name.clone(), *fn_id));
                frame.hoisted_fn_ids.insert(*fn_id, slot);
            }
            _ => {}
        }
    }
}

fn collect_var_decls_recursive(stmts: &[JsStmt], frame: &mut HeapScopeFrame, out_vars: &mut Vec<String>) {
    for st in stmts {
        match st {
            JsStmt::VarDecl {
                pattern,
                is_var: true,
                ..
            } => {
                let before = frame.slots.len();
                collect_pattern_names(pattern, frame);
                if frame.slots.len() > before {
                    for (k, &idx) in &frame.slots {
                        if idx >= before && !out_vars.contains(k) {
                            out_vars.push(k.clone());
                        }
                    }
                }
            }
            JsStmt::If {
                then_body,
                else_body,
                ..
            } => {
                collect_var_decls_recursive(then_body, frame, out_vars);
                collect_var_decls_recursive(else_body, frame, out_vars);
            }
            JsStmt::While { body, .. }
            | JsStmt::DoWhile { body, .. }
            | JsStmt::Block(body)
            | JsStmt::ForOf { body, .. }
            | JsStmt::ForIn { body, .. } => {
                collect_var_decls_recursive(body, frame, out_vars);
            }
            JsStmt::Labeled { stmt, .. } => {
                collect_var_decls_recursive(std::slice::from_ref(stmt.as_ref()), frame, out_vars);
            }
            JsStmt::For { init, body, .. } => {
                if let Some(i) = init {
                    collect_var_decls_recursive(std::slice::from_ref(i.as_ref()), frame, out_vars);
                }
                collect_var_decls_recursive(body, frame, out_vars);
            }
            _ => {}
        }
    }
}

fn collect_pattern_names(pat: &JsPattern, frame: &mut HeapScopeFrame) {
    match pat {
        JsPattern::Ident(n) => {
            frame.alloc_slot(n);
        }
        JsPattern::Object(fields, rest) => {
            for (_, p, _) in fields {
                collect_pattern_names(p, frame);
            }
            if let Some(r) = rest {
                frame.alloc_slot(r);
            }
        }
        JsPattern::Array(elems, rest) => {
            for (p, _) in elems {
                if let Some(sub) = p {
                    collect_pattern_names(sub, frame);
                }
            }
            if let Some(r) = rest {
                frame.alloc_slot(r);
            }
        }
    }
}

fn collect_assigned_vars_stmts(stmts: &[JsStmt], out: &mut HashSet<String>) {
    for st in stmts {
        match st {
            JsStmt::Assign {
                target: JsAssignTarget::Var(v),
                ..
            } => {
                out.insert(v.clone());
            }
            JsStmt::If { then_body, else_body, .. } => {
                collect_assigned_vars_stmts(then_body, out);
                collect_assigned_vars_stmts(else_body, out);
            }
            JsStmt::While { body, .. }
            | JsStmt::DoWhile { body, .. }
            | JsStmt::For { body, .. }
            | JsStmt::ForOf { body, .. }
            | JsStmt::ForIn { body, .. }
            | JsStmt::Block(body) => collect_assigned_vars_stmts(body, out),
            JsStmt::Labeled { stmt, .. } => {
                collect_assigned_vars_stmts(std::slice::from_ref(stmt.as_ref()), out);
            }
            JsStmt::Switch { cases, .. } => {
                for (_, b) in cases {
                    collect_assigned_vars_stmts(b, out);
                }
            }
            JsStmt::TryCatch { try_body, catch_body, finally_body, .. } => {
                collect_assigned_vars_stmts(try_body, out);
                collect_assigned_vars_stmts(catch_body, out);
                collect_assigned_vars_stmts(finally_body, out);
            }
            _ => {}
        }
    }
}

fn build_fn_parent_chains(bundle: &JsAotBundle) -> HashMap<usize, HeapScopeChain> {
    let mut assigned = HashSet::new();
    let mut captured = HashSet::new();
    for func in &bundle.functions {
        collect_assigned_vars_stmts(&func.body, &mut assigned);
        for (k, _) in &func.captures {
            if k != "arguments" {
                captured.insert(k.clone());
            }
        }
    }
    let live_globals: std::sync::Arc<HashSet<String>> = std::sync::Arc::new(
        captured.intersection(&assigned).cloned().collect(),
    );
    let mut parents: HashMap<usize, HeapScopeChain> = HashMap::new();
    let mut visited: HashSet<usize> = HashSet::new();
    let mut queue: std::collections::VecDeque<usize> = std::collections::VecDeque::new();

    let empty_classes = std::sync::Arc::new(bundle.classes.clone());

    // Nested arrow functions are pushed onto the bundle while parsing their
    // enclosing function, so inner functions can have lower ids than their
    // lexical parents. Seeding the queue with every function would then emit a
    // child before its parent chain exists (leaving captured variables
    // unresolved). Instead, first record which functions are referenced by
    // another function and start the traversal from the roots. Any function not
    // reached this way (for example a pure reference cycle) is seeded afterwards
    // so nothing is dropped.
    let mut referenced: HashSet<usize> = HashSet::new();
    for func in &bundle.functions {
        let dummy = HeapScopeChain {
            frames: Vec::new(),
            classes: empty_classes.clone(),
            super_class: None,
            live_globals: live_globals.clone(),
        };
        let mut tmp_parents: HashMap<usize, HeapScopeChain> = HashMap::new();
        let mut tmp_queue: std::collections::VecDeque<usize> = std::collections::VecDeque::new();
        scan_stmts_for_children(&func.body, &dummy, &mut tmp_parents, &mut tmp_queue);
        referenced.extend(tmp_parents.keys().copied());
    }
    for func in bundle.functions.iter().rev() {
        if !referenced.contains(&func.id) {
            queue.push_back(func.id);
        }
    }

    for pass in 0..2 {
        if pass == 1 {
            for func in &bundle.functions {
                if !visited.contains(&func.id) {
                    queue.push_back(func.id);
                }
            }
        }
        while let Some(fid) = queue.pop_front() {
            if !visited.insert(fid) {
                continue;
            }
            let Some(func) = bundle.functions.iter().find(|f| f.id == fid) else {
                continue;
            };
            let mut chain = parents
                .get(&fid)
                .cloned()
                .unwrap_or_else(|| HeapScopeChain {
                    frames: Vec::new(),
                    classes: empty_classes.clone(),
                    super_class: None,
                    live_globals: live_globals.clone(),
                });
            let fn_frame = make_fn_scope_frame(func, &live_globals);
            chain.frames.push(fn_frame);
            scan_stmts_for_children(&func.body, &chain, &mut parents, &mut queue);
        }
    }
    parents
}

fn make_fn_scope_frame(func: &JsFuncIr, live_globals: &HashSet<String>) -> HeapScopeFrame {
    let mut frame = HeapScopeFrame::new();
    if !func.is_arrow {
        frame.alloc_slot("this");
    }
    frame.alloc_slot("arguments");
    for (k, _) in &func.captures {
        if k != "arguments" && !live_globals.contains(k) {
            frame.alloc_slot(k);
        }
    }
    for param in &func.params {
        collect_pattern_names(&param.pattern, &mut frame);
    }
    if let Some(rest) = &func.rest_param {
        frame.alloc_slot(rest);
    }
    collect_scope_decls_shallow(&func.body, &mut frame);
    let mut dummy_vars = Vec::new();
    collect_var_decls_recursive(&func.body, &mut frame, &mut dummy_vars);
    frame
}

fn scan_stmts_for_children(
    stmts: &[JsStmt],
    chain: &HeapScopeChain,
    parents: &mut HashMap<usize, HeapScopeChain>,
    queue: &mut std::collections::VecDeque<usize>,
) {
    for st in stmts {
        match st {
            JsStmt::VarDecl { init, .. } => {
                scan_expr_for_children(init, chain, parents, queue);
            }
            JsStmt::Assign { target, value, .. } => {
                match target {
                    JsAssignTarget::Index { index, .. } => {
                        scan_expr_for_children(index, chain, parents, queue);
                    }
                    JsAssignTarget::Chain { segments, .. } => {
                        for seg in segments {
                            if let JsPathSeg::Index(idx) = seg {
                                scan_expr_for_children(idx, chain, parents, queue);
                            }
                        }
                    }
                    JsAssignTarget::Var(_) | JsAssignTarget::Prop { .. } => {}
                }
                scan_expr_for_children(value, chain, parents, queue);
            }
            JsStmt::Expr(e) | JsStmt::Throw(e) => {
                scan_expr_for_children(e, chain, parents, queue);
            }
            JsStmt::Return(Some(e)) => scan_expr_for_children(e, chain, parents, queue),
            JsStmt::Return(None) | JsStmt::Break(_) | JsStmt::Continue(_) => {}
            JsStmt::FnDecl { fn_id, .. } => {
                parents.entry(*fn_id).or_insert_with(|| chain.clone());
                queue.push_back(*fn_id);
            }
            JsStmt::If {
                cond,
                then_body,
                else_body,
            } => {
                scan_expr_for_children(cond, chain, parents, queue);
                scan_block_for_children(then_body, chain, parents, queue);
                scan_block_for_children(else_body, chain, parents, queue);
            }
            JsStmt::While { cond, body } | JsStmt::DoWhile { body, cond } => {
                scan_expr_for_children(cond, chain, parents, queue);
                scan_block_for_children(body, chain, parents, queue);
            }
            JsStmt::Labeled { stmt, .. } => {
                scan_stmts_for_children(std::slice::from_ref(stmt.as_ref()), chain, parents, queue);
            }
            JsStmt::For {
                init,
                cond,
                step,
                body,
            } => {
                let mut loop_frame = HeapScopeFrame::new();
                if let Some(i) = init {
                    collect_scope_decls_shallow(std::slice::from_ref(i.as_ref()), &mut loop_frame);
                }
                let mut loop_chain = chain.clone();
                if !loop_frame.slots.is_empty() {
                    loop_chain.frames.push(loop_frame);
                }
                if let Some(i) = init {
                    scan_stmts_for_children(
                        std::slice::from_ref(i.as_ref()),
                        &loop_chain,
                        parents,
                        queue,
                    );
                }
                if let Some(c) = cond {
                    scan_expr_for_children(c, &loop_chain, parents, queue);
                }
                if let Some(st) = step {
                    scan_stmts_for_children(
                        std::slice::from_ref(st.as_ref()),
                        &loop_chain,
                        parents,
                        queue,
                    );
                }
                scan_block_for_children(body, &loop_chain, parents, queue);
            }
            JsStmt::Block(body) => {
                scan_block_for_children(body, chain, parents, queue);
            }
            JsStmt::ForOf {
                binding,
                iterable,
                body,
            } => {
                scan_expr_for_children(iterable, chain, parents, queue);
                let mut iter_frame = HeapScopeFrame::new();
                collect_pattern_names(binding, &mut iter_frame);
                collect_scope_decls_shallow(body, &mut iter_frame);
                let mut iter_chain = chain.clone();
                iter_chain.frames.push(iter_frame);
                scan_stmts_for_children(body, &iter_chain, parents, queue);
            }
            JsStmt::ForIn {
                binding,
                obj,
                body,
            } => {
                scan_expr_for_children(obj, chain, parents, queue);
                let mut iter_frame = HeapScopeFrame::new();
                collect_pattern_names(binding, &mut iter_frame);
                collect_scope_decls_shallow(body, &mut iter_frame);
                let mut iter_chain = chain.clone();
                iter_chain.frames.push(iter_frame);
                scan_stmts_for_children(body, &iter_chain, parents, queue);
            }
            JsStmt::Switch { discriminant, cases } => {
                scan_expr_for_children(discriminant, chain, parents, queue);
                for (c, stmts) in cases {
                    if let Some(ce) = c {
                        scan_expr_for_children(ce, chain, parents, queue);
                    }
                    scan_block_for_children(stmts, chain, parents, queue);
                }
            }
            JsStmt::TryCatch {
                try_body,
                catch_body,
                finally_body,
                ..
            } => {
                scan_block_for_children(try_body, chain, parents, queue);
                scan_block_for_children(catch_body, chain, parents, queue);
                scan_block_for_children(finally_body, chain, parents, queue);
            }
        }
    }
}

fn scan_block_for_children(
    body: &[JsStmt],
    chain: &HeapScopeChain,
    parents: &mut HashMap<usize, HeapScopeChain>,
    queue: &mut std::collections::VecDeque<usize>,
) {
    let mut frame = HeapScopeFrame::new();
    collect_scope_decls_shallow(body, &mut frame);
    if frame.slots.is_empty() {
        scan_stmts_for_children(body, chain, parents, queue);
    } else {
        let mut child_chain = chain.clone();
        child_chain.frames.push(frame);
        scan_stmts_for_children(body, &child_chain, parents, queue);
    }
}

fn scan_expr_for_children(
    expr: &JsExpr,
    chain: &HeapScopeChain,
    parents: &mut HashMap<usize, HeapScopeChain>,
    queue: &mut std::collections::VecDeque<usize>,
) {
    match expr {
        JsExpr::FnRef(fid) => {
            parents.entry(*fid).or_insert_with(|| chain.clone());
            queue.push_back(*fid);
        }
        JsExpr::UnaryNot(e)
        | JsExpr::UnaryNeg(e)
        | JsExpr::UnaryPlus(e)
        | JsExpr::UnaryTypeof(e)
        | JsExpr::UnaryDelete(e)
        | JsExpr::UnaryAwait(e)
        | JsExpr::UnaryBitNot(e)
        | JsExpr::Spread(e) => scan_expr_for_children(e, chain, parents, queue),
        JsExpr::Binary { left, right, .. } => {
            scan_expr_for_children(left, chain, parents, queue);
            scan_expr_for_children(right, chain, parents, queue);
        }
        JsExpr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            scan_expr_for_children(cond, chain, parents, queue);
            scan_expr_for_children(then_expr, chain, parents, queue);
            scan_expr_for_children(else_expr, chain, parents, queue);
        }
        JsExpr::Array(items) => {
            for item in items {
                match item {
                    JsArrayItem::Val(e) | JsArrayItem::Spread(e) => {
                        scan_expr_for_children(e, chain, parents, queue);
                    }
                    JsArrayItem::Hole => {}
                }
            }
        }
        JsExpr::Object(entries) => {
            for entry in entries {
                match entry {
                    JsObjItem::Prop { val, .. } | JsObjItem::Spread(val) => {
                        scan_expr_for_children(val, chain, parents, queue);
                    }
                    JsObjItem::Computed { key, val } => {
                        scan_expr_for_children(key, chain, parents, queue);
                        scan_expr_for_children(val, chain, parents, queue);
                    }
                }
            }
        }
        JsExpr::Template(segs) => {
            for seg in segs {
                if let JsTemplateSeg::Expr(e) = seg {
                    scan_expr_for_children(e, chain, parents, queue);
                }
            }
        }
        JsExpr::Prop { target, .. } | JsExpr::OptionalProp { target, .. } => {
            scan_expr_for_children(target, chain, parents, queue)
        }
        JsExpr::Index { target, index } | JsExpr::OptionalIndex { target, index } => {
            scan_expr_for_children(target, chain, parents, queue);
            scan_expr_for_children(index, chain, parents, queue);
        }
        JsExpr::OptionalChain { root, steps } => {
            scan_expr_for_children(root, chain, parents, queue);
            for st in steps {
                match st {
                    JsOptStep::Prop { .. } => {}
                    JsOptStep::Index { index, .. } => {
                        scan_expr_for_children(index, chain, parents, queue);
                    }
                    JsOptStep::Call { args, .. } => {
                        for a in args {
                            scan_expr_for_children(a, chain, parents, queue);
                        }
                    }
                }
            }
        }
        JsExpr::Call { callee, args } | JsExpr::NewExpr { callee, args } => {
            scan_expr_for_children(callee, chain, parents, queue);
            for a in args {
                scan_expr_for_children(a, chain, parents, queue);
            }
        }
        JsExpr::New { args, .. } => {
            for a in args {
                scan_expr_for_children(a, chain, parents, queue);
            }
        }
        JsExpr::Assign { target, value, .. } => {
            scan_expr_for_children(target, chain, parents, queue);
            scan_expr_for_children(value, chain, parents, queue);
        }
        JsExpr::Seq(items) => {
            for it in items {
                scan_expr_for_children(it, chain, parents, queue);
            }
        }
        JsExpr::Yield { value, .. } => {
            if let Some(e) = value {
                scan_expr_for_children(e, chain, parents, queue);
            }
        }
        JsExpr::Undefined
        | JsExpr::Lit(_)
        | JsExpr::BigInt(_)
        | JsExpr::Regex { .. }
        | JsExpr::Var(_)
        | JsExpr::PostfixUpdate { .. } => {}
    }
}

pub fn emit_rust_js_bundle_heap(bundle: &JsAotBundle) -> Result<String, String> {
    let parent_chains = build_fn_parent_chains(bundle);
    let mut out = String::from(
        r#"// --- PingNative Heap Semantics Runtime Bridge (M5.1 + M5.2 + M5.3) ---
struct __PingRealmObjCoercion<'a>(&'a mut pingnative_js_runtime::Realm);
impl<'a> pingnative_js_runtime::equality::ObjectCoercion for __PingRealmObjCoercion<'a> {
    type Error = pingnative_js_runtime::Abrupt;
    fn to_primitive(
        &mut self,
        object: pingnative_js_runtime::ObjectId,
        hint: pingnative_js_runtime::value::PrimitiveHint,
    ) -> Result<pingnative_js_runtime::JsValue, Self::Error> {
        __ping_heap_to_primitive_obj(self.0, object, hint)
    }
}

#[allow(dead_code)]
fn __ping_heap_to_primitive_obj(
    realm: &mut pingnative_js_runtime::Realm,
    object: pingnative_js_runtime::ObjectId,
    hint: pingnative_js_runtime::value::PrimitiveHint,
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {
    use pingnative_js_runtime::{property::PropKey, value::PrimitiveHint, JsString, JsValue};
    let tp_sym = realm.intrinsics().to_primitive_symbol;
    let exotic = realm.get(object, &PropKey::Symbol(tp_sym))?;
    if !matches!(exotic, JsValue::Undefined | JsValue::Null) {
        if !realm.is_callable(&exotic)? {
            return Err(realm.throw_type_error("@@toPrimitive is not a function"));
        }
        let hint_str = match hint {
            PrimitiveHint::Default => "default",
            PrimitiveHint::Number => "number",
            PrimitiveHint::String => "string",
        };
        let res = realm.call(&exotic, JsValue::Object(object), &[JsValue::string(hint_str)])?;
        if res.is_object() {
            return Err(realm.throw_type_error("Cannot convert object to primitive value"));
        }
        return Ok(res);
    }
    let order = match hint {
        PrimitiveHint::String => ["toString", "valueOf"],
        PrimitiveHint::Default | PrimitiveHint::Number => ["valueOf", "toString"],
    };
    for mname in order {
        let m = realm.get(object, &PropKey::named(mname))?;
        if realm.is_callable(&m)? {
            let res = realm.call(&m, JsValue::Object(object), &[])?;
            if !res.is_object() {
                return Ok(res);
            }
        }
    }
    let is_arr = realm.heap().get(object).map(|o| o.is_array()).unwrap_or(false);
    if is_arr {
        let len = realm.array_length(object).unwrap_or(0);
        let mut parts = Vec::with_capacity(len as usize);
        for i in 0..len {
            let elem = realm.get(object, &PropKey::Index(i))?;
            match elem {
                JsValue::Undefined | JsValue::Null => parts.push(String::new()),
                JsValue::Object(sub) => {
                    let sub_prim = __ping_heap_to_primitive_obj(realm, sub, PrimitiveHint::String)?;
                    parts.push(__ping_heap_to_string(&sub_prim)?.to_string_lossy());
                }
                other => parts.push(__ping_heap_to_string(&other)?.to_string_lossy()),
            }
        }
        return Ok(JsValue::String(JsString::new(&parts.join(","))));
    }
    // Check if object inherits from Object.prototype; Object.create(null) has no default toString/valueOf.
    let obj_proto = realm.intrinsics().object_prototype;
    let mut cur = realm.get_prototype_of(object)?;
    let mut has_obj_proto = false;
    while let Some(p) = cur {
        if p == obj_proto {
            has_obj_proto = true;
            break;
        }
        cur = realm.get_prototype_of(p)?;
    }
    if has_obj_proto {
        Ok(JsValue::String(JsString::new("[object Object]")))
    } else {
        Err(realm.throw_type_error("Cannot convert object to primitive value"))
    }
}

#[allow(dead_code)]
fn __ping_heap_to_primitive(
    realm: &mut pingnative_js_runtime::Realm,
    v: &pingnative_js_runtime::JsValue,
    hint: pingnative_js_runtime::value::PrimitiveHint,
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {
    match v {
        pingnative_js_runtime::JsValue::Object(id) => __ping_heap_to_primitive_obj(realm, *id, hint),
        other => Ok(other.clone()),
    }
}

#[allow(dead_code)]
fn __ping_heap_to_number_realm(
    realm: &mut pingnative_js_runtime::Realm,
    v: &pingnative_js_runtime::JsValue,
) -> pingnative_js_runtime::JsResult<f64> {
    let prim = __ping_heap_to_primitive(realm, v, pingnative_js_runtime::value::PrimitiveHint::Number)?;
    __ping_heap_to_number(&prim)
}

#[allow(dead_code)]
fn __ping_heap_to_string_realm(
    realm: &mut pingnative_js_runtime::Realm,
    v: &pingnative_js_runtime::JsValue,
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsString> {
    let prim = __ping_heap_to_primitive(realm, v, pingnative_js_runtime::value::PrimitiveHint::String)?;
    __ping_heap_to_string(&prim)
}

#[inline]
fn __ping_err(msg: impl Into<String>) -> pingnative_js_runtime::Abrupt {
    pingnative_js_runtime::Abrupt::unsupported(msg.into())
}

#[allow(dead_code)]
fn __ping_fmt_abrupt(e: &pingnative_js_runtime::Abrupt) -> String {
    format!("PING-E1310: {e:?}")
}

#[allow(dead_code)]
fn __ping_new_heap_realm() -> pingnative_js_runtime::Realm {
    let mut realm = pingnative_js_runtime::Realm::new();
    // M5.3: Keep automatic GC suppressed until M5.5 full root tracking is complete.
    let mut cfg = realm.gc_config();
    cfg.auto_collect = false;
    realm.set_gc_config(cfg);
    realm.set_dispatcher(__ping_heap_dispatch);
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
        pingnative_js_runtime::JsValue::BigInt(n) => Ok(StateValue::Text(format!("{n}n"))),
        pingnative_js_runtime::JsValue::Symbol(_) => {
            Err("PING-E1310: Symbol value cannot cross StateValue boundary".to_string())
        }
        pingnative_js_runtime::JsValue::Object(_) => {
            Err("PING-E1310: Object/Function handle cannot cross StateValue boundary".to_string())
        }
    }
}

#[allow(dead_code)]
fn __ping_heap_typeof(
    realm: &pingnative_js_runtime::Realm,
    v: &pingnative_js_runtime::JsValue,
) -> pingnative_js_runtime::JsResult<&'static str> {
    realm.type_of(v)
}

#[allow(dead_code)]
fn __ping_heap_to_number(v: &pingnative_js_runtime::JsValue) -> pingnative_js_runtime::JsResult<f64> {
    v.to_number_primitive().map_err(|e| __ping_err(format!("PING-E1310: {e:?}")))
}

#[allow(dead_code)]
fn __ping_heap_to_string(
    v: &pingnative_js_runtime::JsValue,
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsString> {
    v.to_string_primitive().map_err(|e| __ping_err(format!("PING-E1310: {e:?}")))
}

#[allow(dead_code)]
fn __ping_heap_to_prop_key(
    v: &pingnative_js_runtime::JsValue,
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::property::PropKey> {
    use pingnative_js_runtime::property::PropKey;
    use pingnative_js_runtime::JsValue;
    match v {
        JsValue::Number(n) => Ok(PropKey::from_number(*n)),
        JsValue::String(s) => Ok(PropKey::from_js_string(s)),
        JsValue::Symbol(sym) => Ok(PropKey::Symbol(*sym)),
        JsValue::Undefined | JsValue::Null | JsValue::Bool(_) | JsValue::BigInt(_) => {
            Ok(PropKey::from_js_string(&__ping_heap_to_string(v)?))
        }
        JsValue::Object(_) => Err(__ping_err("PING-E1310: Object as property key requires ToPrimitive")),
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
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {
    use pingnative_js_runtime::property::PropKey;
    use pingnative_js_runtime::JsValue;
    match target {
        JsValue::Object(id) => {
            if prop == "size" {
                match realm.heap().get(*id)?.kind() {
                    pingnative_js_runtime::object::ObjectKind::Map(_) => {
                        return Ok(JsValue::Number(realm.map_size(*id)? as f64));
                    }
                    pingnative_js_runtime::object::ObjectKind::Set(_) => {
                        return Ok(JsValue::Number(realm.set_size(*id)? as f64));
                    }
                    _ => {}
                }
            }
            realm.get(*id, &PropKey::named(prop))
        }
        JsValue::String(s) if prop == "length" => Ok(JsValue::Number(s.len() as f64)),
        JsValue::Null | JsValue::Undefined => Err(realm.throw_type_error(&format!(
            "Cannot read properties of null/undefined (reading '{prop}')"
        ))),
        _ => Ok(JsValue::Undefined),
    }
}

#[allow(dead_code)]
fn __ping_heap_get_index(
    realm: &mut pingnative_js_runtime::Realm,
    target: &pingnative_js_runtime::JsValue,
    index: &pingnative_js_runtime::JsValue,
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {
    use pingnative_js_runtime::JsValue;
    match target {
        JsValue::Object(id) => {
            let pk = __ping_heap_to_prop_key(index)?;
            realm.get(*id, &pk)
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
            Err(realm.throw_type_error("Cannot read properties of null/undefined"))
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
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {
    use pingnative_js_runtime::property::PropKey;
    use pingnative_js_runtime::JsValue;
    match target {
        JsValue::Object(id) => {
            realm.set(*id, PropKey::named(prop), val.clone())?;
            Ok(val)
        }
        _ => Err(realm.throw_type_error(&format!(
            "Cannot set property '{prop}' of non-object"
        ))),
    }
}

#[allow(dead_code)]
fn __ping_heap_set_index(
    realm: &mut pingnative_js_runtime::Realm,
    target: &pingnative_js_runtime::JsValue,
    index: &pingnative_js_runtime::JsValue,
    val: pingnative_js_runtime::JsValue,
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {
    use pingnative_js_runtime::JsValue;
    match target {
        JsValue::Object(id) => {
            let pk = __ping_heap_to_prop_key(index)?;
            realm.set(*id, pk, val.clone())?;
            Ok(val)
        }
        _ => Err(realm.throw_type_error("Cannot set index of non-object")),
    }
}

#[allow(dead_code)]
fn __ping_heap_delete_prop(
    realm: &mut pingnative_js_runtime::Realm,
    target: &pingnative_js_runtime::JsValue,
    pk: &pingnative_js_runtime::property::PropKey,
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {
    use pingnative_js_runtime::property::PropKey;
    use pingnative_js_runtime::JsValue;
    match target {
        JsValue::Object(id) => {
            let deleted = if realm.is_array(*id).unwrap_or(false) {
                if let PropKey::Index(idx) = pk {
                    realm.array_delete(*id, *idx)?
                } else {
                    realm.delete(*id, pk)?
                }
            } else {
                realm.delete(*id, pk)?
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
) -> pingnative_js_runtime::JsResult<()> {
    use pingnative_js_runtime::JsValue;
    match src {
        JsValue::Undefined | JsValue::Null => Ok(()),
        JsValue::Object(src_id) => {
            let keys = realm.enumerable_own_keys(*src_id)?;
            for k in keys {
                let v = realm.get(*src_id, &k)?;
                realm.create_data_property(dst, k, v)?;
            }
            Ok(())
        }
        _ => Err(__ping_err("PING-E1310: object spread on non-object requires M5.4+")),
    }
}

#[allow(dead_code)]
fn __ping_heap_for_in_keys(
    realm: &pingnative_js_runtime::Realm,
    v: &pingnative_js_runtime::JsValue,
) -> pingnative_js_runtime::JsResult<Vec<pingnative_js_runtime::JsValue>> {
    use pingnative_js_runtime::{JsString, JsValue};
    match v {
        JsValue::Object(id) => {
            let mut seen = std::collections::HashSet::new();
            let mut out = Vec::new();
            let mut cur = Some(*id);
            while let Some(oid) = cur {
                let keys = realm.enumerable_own_keys(oid)?;
                for k in keys {
                    let s_opt = match k {
                        pingnative_js_runtime::property::PropKey::Index(i) => {
                            Some(JsString::new(&i.to_string()))
                        }
                        pingnative_js_runtime::property::PropKey::String(s) => Some(s),
                        pingnative_js_runtime::property::PropKey::Symbol(_) => None,
                    };
                    if let Some(js_str) = s_opt {
                        if seen.insert(js_str.clone()) {
                            out.push(JsValue::String(js_str));
                        }
                    }
                }
                cur = realm.get_prototype_of(oid)?;
            }
            Ok(out)
        }
        JsValue::String(s) => {
            let len = s.len();
            Ok((0..len)
                .map(|i| JsValue::String(JsString::new(&i.to_string())))
                .collect())
        }
        _ => Ok(Vec::new()),
    }
}

#[allow(dead_code)]
fn __ping_heap_open_iter(
    realm: &mut pingnative_js_runtime::Realm,
    iterable: &pingnative_js_runtime::JsValue,
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::ObjectId> {
    use pingnative_js_runtime::object::ObjectKind;
    use pingnative_js_runtime::property::PropKey;
    use pingnative_js_runtime::JsValue;
    match iterable {
        JsValue::Object(id) => match realm.heap().get(*id)?.kind() {
            ObjectKind::Map(_) => realm.map_entries(*id),
            ObjectKind::Set(_) => realm.set_values(*id),
            ObjectKind::Iterator(_) => Ok(*id),
            ObjectKind::Array(_) => realm.array_values(*id),
            _ => {
                if let Ok(next_fn) = realm.get(*id, &PropKey::named("next")) {
                    if let JsValue::Object(nfid) = next_fn {
                        if realm.heap().get(nfid).map(|o| o.is_callable()).unwrap_or(false) {
                            return Ok(*id);
                        }
                    }
                }
                Err(realm.throw_type_error("Object is not iterable"))
            }
        },
        JsValue::String(s) => {
            let mut chars = Vec::new();
            for cp in s.code_points() {
                if let Some(sub) = pingnative_js_runtime::JsString::from_code_point(cp) {
                    chars.push(JsValue::String(sub));
                }
            }
            let arr = realm.new_array_from(chars)?;
            realm.array_values(arr)
        }
        _ => Err(realm.throw_type_error("Value is not iterable")),
    }
}

#[allow(dead_code)]
fn __ping_heap_iter_next_val(
    realm: &mut pingnative_js_runtime::Realm,
    iter_id: pingnative_js_runtime::ObjectId,
) -> pingnative_js_runtime::JsResult<(pingnative_js_runtime::JsValue, bool)> {
    use pingnative_js_runtime::object::ObjectKind;
    use pingnative_js_runtime::property::PropKey;
    use pingnative_js_runtime::JsValue;
    if matches!(realm.heap().get(iter_id)?.kind(), ObjectKind::Iterator(_)) {
        return realm.iterator_next(iter_id);
    }
    let next_fn = realm.get(iter_id, &PropKey::named("next"))?;
    let res = realm.call(&next_fn, JsValue::Object(iter_id), &[])?;
    let JsValue::Object(robj) = res else {
        return Err(realm.throw_type_error("Iterator result is not an object"));
    };
    let done = realm.get(robj, &PropKey::named("done"))?.to_boolean();
    let val = if done {
        JsValue::Undefined
    } else {
        realm.get(robj, &PropKey::named("value"))?
    };
    Ok((val, done))
}

#[allow(dead_code)]
fn __ping_heap_spread_arr(
    realm: &mut pingnative_js_runtime::Realm,
    dst: pingnative_js_runtime::ObjectId,
    idx: &mut u32,
    src: &pingnative_js_runtime::JsValue,
) -> pingnative_js_runtime::JsResult<()> {
    use pingnative_js_runtime::property::PropKey;
    let iter = __ping_heap_open_iter(realm, src)?;
    loop {
        let (v, done) = __ping_heap_iter_next_val(realm, iter)?;
        if done {
            break;
        }
        realm.set(dst, PropKey::Index(*idx), v)?;
        *idx += 1;
    }
    Ok(())
}

#[allow(dead_code)]
fn __ping_heap_add(
    realm: &mut pingnative_js_runtime::Realm,
    l: &pingnative_js_runtime::JsValue,
    r: &pingnative_js_runtime::JsValue,
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {
    use pingnative_js_runtime::{value::PrimitiveHint, JsValue};
    let lp = __ping_heap_to_primitive(realm, l, PrimitiveHint::Default)?;
    let rp = __ping_heap_to_primitive(realm, r, PrimitiveHint::Default)?;
    if matches!(lp, JsValue::String(_)) || matches!(rp, JsValue::String(_)) {
        let ls = __ping_heap_to_string(&lp)?;
        let rs = __ping_heap_to_string(&rp)?;
        Ok(JsValue::String(ls.concat(&rs)))
    } else if let (JsValue::BigInt(a), JsValue::BigInt(b)) = (&lp, &rp) {
        Ok(JsValue::BigInt(a.add(b)))
    } else if matches!(lp, JsValue::BigInt(_)) || matches!(rp, JsValue::BigInt(_)) {
        Err(realm.throw_type_error(
            "Cannot mix BigInt and other types, use explicit conversions",
        ))
    } else {
        Ok(JsValue::Number(
            __ping_heap_to_number(&lp)? + __ping_heap_to_number(&rp)?,
        ))
    }
}

#[allow(dead_code)]
fn __ping_heap_cmp_lt(
    realm: &mut pingnative_js_runtime::Realm,
    l: &pingnative_js_runtime::JsValue,
    r: &pingnative_js_runtime::JsValue,
) -> pingnative_js_runtime::JsResult<(bool, bool, bool)> {
    use pingnative_js_runtime::{value::PrimitiveHint, JsValue};
    let lp = __ping_heap_to_primitive(realm, l, PrimitiveHint::Number)?;
    let rp = __ping_heap_to_primitive(realm, r, PrimitiveHint::Number)?;
    match (&lp, &rp) {
        (JsValue::String(ls), JsValue::String(rs)) => {
            let ord = ls.code_units().cmp(rs.code_units());
            Ok((ord == std::cmp::Ordering::Less, ord == std::cmp::Ordering::Equal, false))
        }
        (JsValue::BigInt(a), JsValue::BigInt(b)) => {
            let ord = a.cmp(b);
            Ok((ord == std::cmp::Ordering::Less, ord == std::cmp::Ordering::Equal, false))
        }
        (JsValue::BigInt(a), JsValue::Number(b)) => Ok(a.cmp_f64(*b)),
        (JsValue::Number(a), JsValue::BigInt(b)) => {
            let (lt, eq, nan) = b.cmp_f64(*a);
            if nan {
                Ok((false, false, true))
            } else {
                Ok((!lt && !eq, eq, false))
            }
        }
        _ => {
            let ln = __ping_heap_to_number(&lp)?;
            let rn = __ping_heap_to_number(&rp)?;
            if ln.is_nan() || rn.is_nan() {
                Ok((false, false, true))
            } else {
                Ok((ln < rn, ln == rn, false))
            }
        }
    }
}

#[allow(dead_code)]
fn __ping_heap_binop(
    realm: &mut pingnative_js_runtime::Realm,
    op: &str,
    l: &pingnative_js_runtime::JsValue,
    r: &pingnative_js_runtime::JsValue,
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {
    use pingnative_js_runtime::{equality, number, JsValue};
    match op {
        "===" => Ok(JsValue::Bool(equality::strict_equals(l, r))),
        "!==" => Ok(JsValue::Bool(!equality::strict_equals(l, r))),
        "==" => {
            let mut coercion = __PingRealmObjCoercion(realm);
            Ok(JsValue::Bool(equality::loose_equals(&mut coercion, l, r)?))
        }
        "!=" => {
            let mut coercion = __PingRealmObjCoercion(realm);
            Ok(JsValue::Bool(!equality::loose_equals(&mut coercion, l, r)?))
        }
        "in" => match r {
            JsValue::Object(id) => {
                let pk = __ping_heap_to_prop_key(l)?;
                Ok(JsValue::Bool(realm.has_property_mut(*id, &pk)?))
            }
            _ => Err(__ping_err("PING-E1310: TypeError: Cannot use 'in' operator on non-object")),
        },
        "+" => __ping_heap_add(realm, l, r),
        "-" => {
            let lp = __ping_heap_to_primitive(realm, l, pingnative_js_runtime::value::PrimitiveHint::Number)?;
            let rp = __ping_heap_to_primitive(realm, r, pingnative_js_runtime::value::PrimitiveHint::Number)?;
            match (&lp, &rp) {
                (JsValue::BigInt(a), JsValue::BigInt(b)) => Ok(JsValue::BigInt(a.sub(b))),
                (JsValue::BigInt(_), _) | (_, JsValue::BigInt(_)) => Err(realm.throw_type_error(
                    "Cannot mix BigInt and other types, use explicit conversions",
                )),
                _ => Ok(JsValue::Number(__ping_heap_to_number(&lp)? - __ping_heap_to_number(&rp)?)),
            }
        }
        "*" => {
            let lp = __ping_heap_to_primitive(realm, l, pingnative_js_runtime::value::PrimitiveHint::Number)?;
            let rp = __ping_heap_to_primitive(realm, r, pingnative_js_runtime::value::PrimitiveHint::Number)?;
            match (&lp, &rp) {
                (JsValue::BigInt(a), JsValue::BigInt(b)) => Ok(JsValue::BigInt(a.mul(b))),
                (JsValue::BigInt(_), _) | (_, JsValue::BigInt(_)) => Err(realm.throw_type_error(
                    "Cannot mix BigInt and other types, use explicit conversions",
                )),
                _ => Ok(JsValue::Number(__ping_heap_to_number(&lp)? * __ping_heap_to_number(&rp)?)),
            }
        }
        "/" => {
            let lp = __ping_heap_to_primitive(realm, l, pingnative_js_runtime::value::PrimitiveHint::Number)?;
            let rp = __ping_heap_to_primitive(realm, r, pingnative_js_runtime::value::PrimitiveHint::Number)?;
            match (&lp, &rp) {
                (JsValue::BigInt(a), JsValue::BigInt(b)) => a
                    .div(b)
                    .map(JsValue::BigInt)
                    .ok_or_else(|| realm.throw_range_error("Division by zero")),
                (JsValue::BigInt(_), _) | (_, JsValue::BigInt(_)) => Err(realm.throw_type_error(
                    "Cannot mix BigInt and other types, use explicit conversions",
                )),
                _ => Ok(JsValue::Number(__ping_heap_to_number(&lp)? / __ping_heap_to_number(&rp)?)),
            }
        }
        "%" => match (l, r) {
            (JsValue::BigInt(a), JsValue::BigInt(b)) => a
                .rem(b)
                .map(JsValue::BigInt)
                .ok_or_else(|| __ping_err("PING-E1310: RangeError: Division by zero")),
            (JsValue::BigInt(_), _) | (_, JsValue::BigInt(_)) => Err(__ping_err(
                "PING-E1310: TypeError: Cannot mix BigInt and other types, use explicit conversions",
            )),
            _ => Ok(JsValue::Number(number::remainder(
                __ping_heap_to_number(l)?,
                __ping_heap_to_number(r)?,
            ))),
        },
        "**" => match (l, r) {
            (JsValue::BigInt(a), JsValue::BigInt(b)) => {
                let exp = b.to_u32_exp().ok_or_else(|| {
                    __ping_err("PING-E1310: RangeError: BigInt exponent must be non-negative")
                })?;
                Ok(JsValue::BigInt(a.pow(exp)))
            }
            (JsValue::BigInt(_), _) | (_, JsValue::BigInt(_)) => Err(__ping_err(
                "PING-E1310: TypeError: Cannot mix BigInt and other types, use explicit conversions",
            )),
            _ => Ok(JsValue::Number(number::exponentiate(
                __ping_heap_to_number(l)?,
                __ping_heap_to_number(r)?,
            ))),
        },
        "<" => {
            let (lt, _, nan) = __ping_heap_cmp_lt(realm, l, r)?;
            Ok(JsValue::Bool(!nan && lt))
        }
        "<=" => {
            let (lt, eq, nan) = __ping_heap_cmp_lt(realm, l, r)?;
            Ok(JsValue::Bool(!nan && (lt || eq)))
        }
        ">" => {
            let (lt, eq, nan) = __ping_heap_cmp_lt(realm, l, r)?;
            Ok(JsValue::Bool(!nan && !lt && !eq))
        }
        ">=" => {
            let (lt, _, nan) = __ping_heap_cmp_lt(realm, l, r)?;
            Ok(JsValue::Bool(!nan && !lt))
        }
        "&" => match (l, r) {
            (JsValue::BigInt(a), JsValue::BigInt(b)) => Ok(JsValue::BigInt(a.bitand(b))),
            (JsValue::BigInt(_), _) | (_, JsValue::BigInt(_)) => Err(__ping_err(
                "PING-E1310: TypeError: Cannot mix BigInt and other types, use explicit conversions",
            )),
            _ => Ok(JsValue::Number(
                (number::to_int32(__ping_heap_to_number(l)?) & number::to_int32(__ping_heap_to_number(r)?)) as f64,
            )),
        },
        "|" => match (l, r) {
            (JsValue::BigInt(a), JsValue::BigInt(b)) => Ok(JsValue::BigInt(a.bitor(b))),
            (JsValue::BigInt(_), _) | (_, JsValue::BigInt(_)) => Err(__ping_err(
                "PING-E1310: TypeError: Cannot mix BigInt and other types, use explicit conversions",
            )),
            _ => Ok(JsValue::Number(
                (number::to_int32(__ping_heap_to_number(l)?) | number::to_int32(__ping_heap_to_number(r)?)) as f64,
            )),
        },
        "^" => match (l, r) {
            (JsValue::BigInt(a), JsValue::BigInt(b)) => Ok(JsValue::BigInt(a.bitxor(b))),
            (JsValue::BigInt(_), _) | (_, JsValue::BigInt(_)) => Err(__ping_err(
                "PING-E1310: TypeError: Cannot mix BigInt and other types, use explicit conversions",
            )),
            _ => Ok(JsValue::Number(
                (number::to_int32(__ping_heap_to_number(l)?) ^ number::to_int32(__ping_heap_to_number(r)?)) as f64,
            )),
        },
        "<<" => match (l, r) {
            (JsValue::BigInt(a), JsValue::BigInt(b)) => {
                if let Some(sh) = b.to_u32_exp() {
                    Ok(JsValue::BigInt(a.shl(sh)))
                } else {
                    let sh = b.neg().to_u32_exp().ok_or_else(|| {
                        __ping_err("PING-E1310: RangeError: BigInt shift count out of range")
                    })?;
                    Ok(JsValue::BigInt(a.shr(sh)))
                }
            }
            (JsValue::BigInt(_), _) | (_, JsValue::BigInt(_)) => Err(__ping_err(
                "PING-E1310: TypeError: Cannot mix BigInt and other types, use explicit conversions",
            )),
            _ => {
                let shift = number::to_uint32(__ping_heap_to_number(r)?) & 0x1f;
                Ok(JsValue::Number(
                    number::to_int32(__ping_heap_to_number(l)?).wrapping_shl(shift) as f64,
                ))
            }
        },
        ">>" => match (l, r) {
            (JsValue::BigInt(a), JsValue::BigInt(b)) => {
                if let Some(sh) = b.to_u32_exp() {
                    Ok(JsValue::BigInt(a.shr(sh)))
                } else {
                    let sh = b.neg().to_u32_exp().ok_or_else(|| {
                        __ping_err("PING-E1310: RangeError: BigInt shift count out of range")
                    })?;
                    Ok(JsValue::BigInt(a.shl(sh)))
                }
            }
            (JsValue::BigInt(_), _) | (_, JsValue::BigInt(_)) => Err(__ping_err(
                "PING-E1310: TypeError: Cannot mix BigInt and other types, use explicit conversions",
            )),
            _ => {
                let shift = number::to_uint32(__ping_heap_to_number(r)?) & 0x1f;
                Ok(JsValue::Number(
                    number::to_int32(__ping_heap_to_number(l)?).wrapping_shr(shift) as f64,
                ))
            }
        },
        ">>>" => {
            if matches!(l, JsValue::BigInt(_)) || matches!(r, JsValue::BigInt(_)) {
                return Err(__ping_err(
                    "PING-E1310: TypeError: BigInts have no unsigned right shift, use >> instead",
                ));
            }
            let shift = number::to_uint32(__ping_heap_to_number(r)?) & 0x1f;
            Ok(JsValue::Number(
                number::to_uint32(__ping_heap_to_number(l)?).wrapping_shr(shift) as f64,
            ))
        }
        other => Err(__ping_err(format!("PING-E1310: unsupported binary operator `{other}`"))),
    }
}

#[allow(dead_code)]
fn __ping_heap_join_array_id(
    realm: &mut pingnative_js_runtime::Realm,
    id: pingnative_js_runtime::ObjectId,
    sep: &pingnative_js_runtime::JsValue,
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {
    use pingnative_js_runtime::property::PropKey;
    use pingnative_js_runtime::JsValue;
    let sep_str = match sep {
        JsValue::Undefined => pingnative_js_runtime::JsString::new(","),
        other => __ping_heap_to_string(other)?,
    };
    let len = realm.get(id, &PropKey::named("length"))?;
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
        let item = realm.get(id, &PropKey::Index(i))?;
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
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {
    use pingnative_js_runtime::functions::FunctionSpec;
    use pingnative_js_runtime::object::{CodeId, FunctionKind};
    use pingnative_js_runtime::property::PropKey;
    use pingnative_js_runtime::{equality, JsValue};
    if let JsValue::Object(id) = recv {
        let prop_val = realm.get(*id, &PropKey::named(method))?;
        if realm.is_callable(&prop_val)? {
            return realm.call(&prop_val, recv.clone(), args);
        }
        if realm.is_callable(recv)? {
            match method {
                "call" => {
                    let this_arg = args.first().cloned().unwrap_or(JsValue::Undefined);
                    let rest = if args.len() > 1 { &args[1..] } else { &[] };
                    return realm.call(recv, this_arg, rest);
                }
                "apply" => {
                    let this_arg = args.first().cloned().unwrap_or(JsValue::Undefined);
                    let mut unpacked = Vec::new();
                    if let Some(JsValue::Object(arr_id)) = args.get(1) {
                        let len = realm.array_length(*arr_id)?;
                        for i in 0..len {
                            unpacked.push(realm.get(*arr_id, &PropKey::Index(i))?);
                        }
                    }
                    return realm.call(recv, this_arg, &unpacked);
                }
                "bind" => {
                    let this_arg = args.first().cloned().unwrap_or(JsValue::Undefined);
                    let bound_args = if args.len() > 1 {
                        args[1..].to_vec()
                    } else {
                        Vec::new()
                    };
                    let bscope = realm.new_scope(None, 3)?;
                    realm.scope_initialize(bscope, 0, recv.clone())?;
                    realm.scope_initialize(bscope, 1, this_arg)?;
                    let barr = realm.new_array_from(bound_args)?;
                    realm.scope_initialize(bscope, 2, JsValue::Object(barr))?;
                    let orig_name = realm.get(*id, &PropKey::named("name"))?;
                    let orig_len = realm.get(*id, &PropKey::named("length"))?;
                    let bname = format!("bound {}", __ping_heap_to_string(&orig_name)?.to_string_lossy());
                    let blen = (__ping_heap_to_number(&orig_len).unwrap_or(0.0) as u32)
                        .saturating_sub(args.len().saturating_sub(1) as u32);
                    let bfn = realm.new_function(FunctionSpec {
                        code: CodeId(u32::MAX),
                        env: Some(bscope),
                        name: pingnative_js_runtime::JsString::new(&bname),
                        length: blen,
                        kind: FunctionKind::Normal,
                    })?;
                    return Ok(JsValue::Object(bfn));
                }
                _ => {}
            }
        }
        if method == "hasOwnProperty" {
            let pk = match args.first() {
                Some(v) => __ping_heap_to_prop_key(v)?,
                None => PropKey::named("undefined"),
            };
            return Ok(JsValue::Bool(realm.has_own_property(*id, &pk)?));
        }
        match realm.heap().get(*id)?.kind() {
            pingnative_js_runtime::object::ObjectKind::Map(_) => match method {
                "set" => {
                    let k = args.first().cloned().unwrap_or(JsValue::Undefined);
                    let v = args.get(1).cloned().unwrap_or(JsValue::Undefined);
                    let out = realm.map_set(*id, k, v)?;
                    return Ok(JsValue::Object(out));
                }
                "get" => {
                    let k = args.first().unwrap_or(&JsValue::Undefined);
                    return realm.map_get(*id, k);
                }
                "has" => {
                    let k = args.first().unwrap_or(&JsValue::Undefined);
                    return Ok(JsValue::Bool(realm.map_has(*id, k)?));
                }
                "delete" => {
                    let k = args.first().unwrap_or(&JsValue::Undefined);
                    return Ok(JsValue::Bool(realm.map_delete(*id, k)?));
                }
                "clear" => {
                    realm.map_clear(*id)?;
                    return Ok(JsValue::Undefined);
                }
                "keys" => return Ok(JsValue::Object(realm.map_keys(*id)?)),
                "values" => return Ok(JsValue::Object(realm.map_values(*id)?)),
                "entries" => return Ok(JsValue::Object(realm.map_entries(*id)?)),
                "forEach" => {
                    let cb = args.first().unwrap_or(&JsValue::Undefined);
                    let this_arg = args.get(1).cloned().unwrap_or(JsValue::Undefined);
                    realm.map_for_each(*id, cb, this_arg)?;
                    return Ok(JsValue::Undefined);
                }
                _ => {}
            },
            pingnative_js_runtime::object::ObjectKind::Set(_) => match method {
                "add" => {
                    let v = args.first().cloned().unwrap_or(JsValue::Undefined);
                    let out = realm.set_add(*id, v)?;
                    return Ok(JsValue::Object(out));
                }
                "has" => {
                    let v = args.first().unwrap_or(&JsValue::Undefined);
                    return Ok(JsValue::Bool(realm.set_has(*id, v)?));
                }
                "delete" => {
                    let v = args.first().unwrap_or(&JsValue::Undefined);
                    return Ok(JsValue::Bool(realm.set_delete(*id, v)?));
                }
                "clear" => {
                    realm.set_clear(*id)?;
                    return Ok(JsValue::Undefined);
                }
                "keys" => return Ok(JsValue::Object(realm.set_keys(*id)?)),
                "values" => return Ok(JsValue::Object(realm.set_values(*id)?)),
                "entries" => return Ok(JsValue::Object(realm.set_entries(*id)?)),
                "forEach" => {
                    let cb = args.first().unwrap_or(&JsValue::Undefined);
                    let this_arg = args.get(1).cloned().unwrap_or(JsValue::Undefined);
                    realm.set_for_each(*id, cb, this_arg)?;
                    return Ok(JsValue::Undefined);
                }
                "union"
                | "intersection"
                | "difference"
                | "symmetricDifference"
                | "isSubsetOf"
                | "isSupersetOf"
                | "isDisjointFrom" => {
                    return Err(realm.set_unsupported_method(method));
                }
                _ => {}
            },
            pingnative_js_runtime::object::ObjectKind::WeakMap(_) => match method {
                "set" => {
                    let k = args.first().cloned().unwrap_or(JsValue::Undefined);
                    let v = args.get(1).cloned().unwrap_or(JsValue::Undefined);
                    let out = realm.weak_map_set(*id, k, v)?;
                    return Ok(JsValue::Object(out));
                }
                "get" => {
                    let k = args.first().unwrap_or(&JsValue::Undefined);
                    return realm.weak_map_get(*id, k);
                }
                "has" => {
                    let k = args.first().unwrap_or(&JsValue::Undefined);
                    return Ok(JsValue::Bool(realm.weak_map_has(*id, k)?));
                }
                "delete" => {
                    let k = args.first().unwrap_or(&JsValue::Undefined);
                    return Ok(JsValue::Bool(realm.weak_map_delete(*id, k)?));
                }
                _ => {}
            },
            pingnative_js_runtime::object::ObjectKind::WeakSet(_) => match method {
                "add" => {
                    let v = args.first().cloned().unwrap_or(JsValue::Undefined);
                    let out = realm.weak_set_add(*id, v)?;
                    return Ok(JsValue::Object(out));
                }
                "has" => {
                    let v = args.first().unwrap_or(&JsValue::Undefined);
                    return Ok(JsValue::Bool(realm.weak_set_has(*id, v)?));
                }
                "delete" => {
                    let v = args.first().unwrap_or(&JsValue::Undefined);
                    return Ok(JsValue::Bool(realm.weak_set_delete(*id, v)?));
                }
                _ => {}
            },
            pingnative_js_runtime::object::ObjectKind::Iterator(_) => {
                if method == "next" {
                    let res_id = realm.iterator_next_result(*id)?;
                    return Ok(JsValue::Object(res_id));
                }
            }
            _ => {}
        }
        if realm.is_array(*id).unwrap_or(false) {
            match method {
                "push" => return Ok(JsValue::Number(realm.array_push(*id, args)?)),
                "pop" => return realm.array_pop(*id),
                "shift" => return realm.array_shift(*id),
                "unshift" => return Ok(JsValue::Number(realm.array_unshift(*id, args)?)),
                "join" => {
                    let sep = args.first().unwrap_or(&JsValue::Undefined);
                    return __ping_heap_join_array_id(realm, *id, sep);
                }
                "slice" => {
                    let len = realm.array_length(*id)? as i64;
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
                    let out_id = realm.new_array()?;
                    let count = (end - start).max(0) as u32;
                    for offset in 0..count {
                        let src_i = (start as u32) + offset;
                        if let Some(v) = realm.array_element(*id, src_i)? {
                            realm.set(out_id, PropKey::Index(offset), v)?;
                        }
                    }
                    realm.array_set_length_u32(out_id, count)?;
                    return Ok(JsValue::Object(out_id));
                }
                "concat" => {
                    let out_id = realm.new_array()?;
                    let mut out_idx: u32 = 0;
                    let push_arr = |realm: &mut pingnative_js_runtime::Realm,
                                    src: pingnative_js_runtime::ObjectId,
                                    out_idx: &mut u32|
                     -> pingnative_js_runtime::JsResult<()> {
                        let l = realm.array_length(src)?;
                        for i in 0..l {
                            if let Some(v) = realm.array_element(src, i)? {
                                realm.set(out_id, PropKey::Index(*out_idx), v)?;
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
                                realm.set(out_id, PropKey::Index(out_idx), other.clone())?;
                                out_idx += 1;
                            }
                        }
                    }
                    realm.array_set_length_u32(out_id, out_idx)?;
                    return Ok(JsValue::Object(out_id));
                }
                "indexOf" | "includes" => {
                    let len = realm.array_length(*id)? as i64;
                    let target = args.first().unwrap_or(&JsValue::Undefined);
                    let from_n = match args.get(1) {
                        Some(v) if !matches!(v, JsValue::Undefined) => __ping_heap_to_number(v)?.trunc() as i64,
                        _ => 0,
                    };
                    let start = if from_n < 0 { (len + from_n).max(0) } else { from_n } as u32;
                    for i in start..(len as u32) {
                        if let Some(v) = realm.array_element(*id, i)? {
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
                "values" => return Ok(JsValue::Object(realm.array_values(*id)?)),
                "forEach" | "map" | "filter" | "find" | "findIndex" | "some" | "every" => {
                    let cb = args.first().ok_or_else(|| realm.throw_type_error("Callback is not a function"))?;
                    if !realm.is_callable(cb)? {
                        return Err(realm.throw_type_error("Callback is not a function"));
                    }
                    let this_arg = args.get(1).cloned().unwrap_or(JsValue::Undefined);
                    let len = realm.array_length(*id)?;
                    if method == "map" {
                        let out_arr = realm.new_array()?;
                        for i in 0..len {
                            let Some(v) = realm.array_element(*id, i)? else {
                                continue;
                            };
                            let res = realm.call(cb, this_arg.clone(), &[v.clone(), JsValue::Number(i as f64), JsValue::Object(*id)])?;
                            realm.set(out_arr, PropKey::Index(i), res)?;
                        }
                        realm.array_set_length_u32(out_arr, len)?;
                        return Ok(JsValue::Object(out_arr));
                    }
                    let mut mapped = Vec::new();
                    for i in 0..len {
                        let Some(v) = realm.array_element(*id, i)? else {
                            continue;
                        };
                        let res = realm.call(cb, this_arg.clone(), &[v.clone(), JsValue::Number(i as f64), JsValue::Object(*id)])?;
                        match method {
                            "forEach" => {}
                            "filter" => {
                                if res.to_boolean() {
                                    mapped.push(v);
                                }
                            }
                            "find" => {
                                if res.to_boolean() {
                                    return Ok(v);
                                }
                            }
                            "findIndex" => {
                                if res.to_boolean() {
                                    return Ok(JsValue::Number(i as f64));
                                }
                            }
                            "some" => {
                                if res.to_boolean() {
                                    return Ok(JsValue::Bool(true));
                                }
                            }
                            "every" => {
                                if !res.to_boolean() {
                                    return Ok(JsValue::Bool(false));
                                }
                            }
                            _ => unreachable!(),
                        }
                    }
                    return match method {
                        "forEach" => Ok(JsValue::Undefined),
                        "filter" => Ok(JsValue::Object(realm.new_array_from(mapped)?)),
                        "find" => Ok(JsValue::Undefined),
                        "findIndex" => Ok(JsValue::Number(-1.0)),
                        "some" => Ok(JsValue::Bool(false)),
                        "every" => Ok(JsValue::Bool(true)),
                        _ => unreachable!(),
                    };
                }
                "splice" => {
                    let len = realm.array_length(*id)? as isize;
                    let raw_start = args
                        .first()
                        .map(|v| __ping_heap_to_number(v))
                        .transpose()?
                        .unwrap_or(0.0);
                    let start = if raw_start.is_nan() {
                        0
                    } else if raw_start < 0.0 {
                        (len + (raw_start.trunc() as isize)).max(0)
                    } else {
                        (raw_start.trunc() as isize).min(len)
                    } as usize;
                    let del_count = if args.len() < 2 {
                        (len as usize).saturating_sub(start)
                    } else {
                        let dc = __ping_heap_to_number(&args[1])?;
                        if dc.is_nan() || dc <= 0.0 {
                            0
                        } else {
                            (dc.trunc() as usize).min((len as usize).saturating_sub(start))
                        }
                    };
                    let insert = if args.len() > 2 { &args[2..] } else { &[] };
                    let mut all_elems = Vec::with_capacity(len as usize);
                    for i in 0..(len as u32) {
                        all_elems.push(realm.array_element(*id, i)?);
                    }
                    let mut removed_vals = Vec::with_capacity(del_count);
                    for i in start..(start + del_count) {
                        removed_vals.push(all_elems[i].clone().unwrap_or(JsValue::Undefined));
                    }
                    let removed_arr = realm.new_array_from(removed_vals)?;
                    let mut updated: Vec<Option<JsValue>> = Vec::with_capacity(
                        (len as usize) - del_count + insert.len(),
                    );
                    updated.extend_from_slice(&all_elems[..start]);
                    for v in insert {
                        updated.push(Some(v.clone()));
                    }
                    updated.extend_from_slice(&all_elems[(start + del_count)..]);
                    let new_len = updated.len() as u32;
                    realm.array_set_length_u32(*id, 0)?;
                    for (idx, opt_v) in updated.into_iter().enumerate() {
                        if let Some(v) = opt_v {
                            realm.set(*id, PropKey::Index(idx as u32), v)?;
                        }
                    }
                    realm.array_set_length_u32(*id, new_len)?;
                    return Ok(JsValue::Object(removed_arr));
                }
                "reduce" => {
                    let cb = args.first().ok_or_else(|| realm.throw_type_error("Callback is not a function"))?;
                    if !realm.is_callable(cb)? {
                        return Err(realm.throw_type_error("Callback is not a function"));
                    }
                    let len = realm.array_length(*id)?;
                    let mut start_idx = 0u32;
                    let mut acc = if args.len() >= 2 {
                        args[1].clone()
                    } else {
                        let mut found = None;
                        while start_idx < len {
                            if let Some(v) = realm.array_element(*id, start_idx)? {
                                found = Some(v);
                                start_idx += 1;
                                break;
                            }
                            start_idx += 1;
                        }
                        found.ok_or_else(|| realm.throw_type_error("Reduce of empty array with no initial value"))?
                    };
                    for i in start_idx..len {
                        let Some(v) = realm.array_element(*id, i)? else {
                            continue;
                        };
                        acc = realm.call(cb, JsValue::Undefined, &[acc, v, JsValue::Number(i as f64), JsValue::Object(*id)])?;
                    }
                    return Ok(acc);
                }
                "sort" => {
                    let cmp = args.first().filter(|v| !matches!(v, JsValue::Undefined));
                    if let Some(c) = cmp {
                        if !realm.is_callable(c)? {
                            return Err(realm.throw_type_error("The comparison function must be either a function or undefined"));
                        }
                    }
                    let len = realm.array_length(*id)?;
                    let mut present = Vec::new();
                    let mut undefs = 0u32;
                    for i in 0..len {
                        if let Some(v) = realm.array_element(*id, i)? {
                            if matches!(v, JsValue::Undefined) {
                                undefs += 1;
                            } else {
                                present.push(v);
                            }
                        }
                    }
                    // Insertion sort so comparator errors propagate cleanly via Result
                    for i in 1..present.len() {
                        let mut j = i;
                        while j > 0 {
                            let ord_neg = if let Some(c) = cmp {
                                let d = realm.call(c, JsValue::Undefined, &[present[j - 1].clone(), present[j].clone()])?;
                                let n = __ping_heap_to_number(&d)?;
                                n > 0.0
                            } else {
                                let sa = __ping_heap_to_string(&present[j - 1])?;
                                let sb = __ping_heap_to_string(&present[j])?;
                                sa.code_units().cmp(sb.code_units()) == std::cmp::Ordering::Greater
                            };
                            if ord_neg {
                                present.swap(j - 1, j);
                                j -= 1;
                            } else {
                                break;
                            }
                        }
                    }
                    let mut write_idx = 0u32;
                    for v in present {
                        realm.set(*id, PropKey::Index(write_idx), v)?;
                        write_idx += 1;
                    }
                    for _ in 0..undefs {
                        realm.set(*id, PropKey::Index(write_idx), JsValue::Undefined)?;
                        write_idx += 1;
                    }
                    for i in write_idx..len {
                        realm.array_delete(*id, i)?;
                    }
                    return Ok(JsValue::Object(*id));
                }
                "reverse" => {
                    let len = realm.array_length(*id)?;
                    let mut vals = Vec::with_capacity(len as usize);
                    for i in 0..len {
                        vals.push(realm.array_element(*id, i)?);
                    }
                    for i in 0..len {
                        match vals[(len - 1 - i) as usize].clone() {
                            Some(v) => { realm.set(*id, PropKey::Index(i), v)?; }
                            None => { realm.array_delete(*id, i)?; }
                        }
                    }
                    return Ok(JsValue::Object(*id));
                }
                _ => {}
            }
        }
        if let Ok(JsValue::String(pat)) = realm.get(*id, &PropKey::named("__rx_pat")) {
            let flags = match realm.get(*id, &PropKey::named("__rx_flags")) {
                Ok(JsValue::String(f)) => f.to_string_lossy(),
                _ => String::new(),
            };
            if method == "test" {
                let input = match args.first() {
                    Some(v) => __ping_heap_to_string(v)?.to_string_lossy(),
                    None => "undefined".to_string(),
                };
                return Ok(JsValue::Bool(
                    pingnative_runtime::web_apis::js_regex_test(
                        &pat.to_string_lossy(),
                        &flags,
                        &input,
                    ),
                ));
            }
        }
        if let Ok(JsValue::Number(ms)) = realm.get(*id, &PropKey::named("__date_ms")) {
            let dv = pingnative_runtime::web_apis::make_js_date_object(ms as i64);
            let (ret, _) = pingnative_runtime::web_apis::js_date_call(&dv, method, &[]);
            return match ret {
                StateValue::Int(n) => Ok(JsValue::Number(n as f64)),
                StateValue::Float(f) => Ok(JsValue::Number(f)),
                StateValue::Text(t) => Ok(JsValue::string(&t)),
                StateValue::Bool(b) => Ok(JsValue::Bool(b)),
                StateValue::Null => Ok(JsValue::Undefined),
                _ => Ok(JsValue::Undefined),
            };
        }
        if let Ok(JsValue::String(st)) = realm.get(*id, &PropKey::named("__pn_promise_state")) {
            let _ = st;
            if method == "then" {
                let on_ful = args.first().cloned().unwrap_or(JsValue::Undefined);
                let on_rej = args.get(1).cloned().unwrap_or(JsValue::Undefined);
                return __ping_heap_promise_then(realm, JsValue::Object(*id), on_ful, on_rej);
            }
            if method == "catch" {
                let on_rej = args.first().cloned().unwrap_or(JsValue::Undefined);
                return __ping_heap_promise_then(realm, JsValue::Object(*id), JsValue::Undefined, on_rej);
            }
        }
        return Err(realm.throw_type_error(&format!(
            "Property '{method}' is not a function"
        )));
    }
    __ping_heap_string_method(realm, recv, method, args)
}

#[allow(dead_code)]
fn __ping_heap_string_method(
    realm: &mut pingnative_js_runtime::Realm,
    recv: &pingnative_js_runtime::JsValue,
    method: &str,
    args: &[pingnative_js_runtime::JsValue],
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {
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
        "split" => {
            let sep = match args.first() {
                Some(v) if !matches!(v, JsValue::Undefined) => Some(__ping_heap_to_string(v)?),
                _ => None,
            };
            let limit = match args.get(1) {
                Some(v) if !matches!(v, JsValue::Undefined) => __ping_heap_to_number(v)?,
                _ => u32::MAX as f64,
            };
            let parts = match sep {
                Some(sep) => s.split(&sep, limit),
                // `split(undefined)` is the same as `split()`, but the limit is
                // still applied: ToUint32(NaN) and a non-positive limit give [].
                None => {
                    if limit.is_nan() || limit <= 0.0 {
                        Vec::new()
                    } else {
                        vec![s.clone()]
                    }
                }
            };
            let vals = parts
                .into_iter()
                .map(JsValue::String)
                .collect::<Vec<_>>();
            Ok(JsValue::Object(realm.new_array_from(vals)?))
        }
        "replace" => {
            let search = match args.first() {
                Some(v) => __ping_heap_to_string(v)?,
                None => pingnative_js_runtime::JsString::new("undefined"),
            };
            let replacement = match args.get(1) {
                Some(v) => __ping_heap_to_string(v)?,
                None => pingnative_js_runtime::JsString::new("undefined"),
            };
            Ok(JsValue::String(s.replace_first(&search, &replacement)))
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
        other => Err(realm.throw_type_error(&format!("Method `.{other}()` is not a function"))),
    }
}

#[allow(dead_code)]
fn __ping_heap_json_esc(s: &str, out: &mut String) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

#[allow(dead_code)]
fn __ping_heap_json_stringify_inner(
    realm: &mut pingnative_js_runtime::Realm,
    val: &pingnative_js_runtime::JsValue,
    seen: &mut std::collections::HashSet<pingnative_js_runtime::ObjectId>,
    out: &mut String,
) -> pingnative_js_runtime::JsResult<bool> {
    use pingnative_js_runtime::{number, property::PropKey, JsValue};
    match val {
        JsValue::Undefined | JsValue::Symbol(_) => Ok(false),
        JsValue::BigInt(_) => {
            Err(realm.throw_type_error("Do not know how to serialize a BigInt"))
        }
        JsValue::Null => {
            out.push_str("null");
            Ok(true)
        }
        JsValue::Bool(b) => {
            out.push_str(if *b { "true" } else { "false" });
            Ok(true)
        }
        JsValue::Number(n) => {
            if n.is_finite() {
                out.push_str(&number::number_to_string(*n));
            } else {
                out.push_str("null");
            }
            Ok(true)
        }
        JsValue::String(s) => {
            __ping_heap_json_esc(&s.to_string_lossy(), out);
            Ok(true)
        }
        JsValue::Object(id) => {
            if realm.is_callable(val)? {
                return Ok(false);
            }
            if !seen.insert(*id) {
                return Err(realm.throw_type_error("Converting circular structure to JSON"));
            }
            if realm.is_array(*id).unwrap_or(false) {
                let len = realm.array_length(*id)?;
                out.push('[');
                for i in 0..len {
                    if i > 0 {
                        out.push(',');
                    }
                    let elem = realm.get(*id, &PropKey::Index(i))?;
                    if !__ping_heap_json_stringify_inner(realm, &elem, seen, out)? {
                        out.push_str("null");
                    }
                }
                out.push(']');
            } else {
                let keys = realm.enumerable_own_keys(*id)?;
                out.push('{');
                let mut first = true;
                for k in keys {
                    let k_str = match &k {
                        PropKey::Index(i) => i.to_string(),
                        PropKey::String(s) => s.to_string_lossy(),
                        PropKey::Symbol(_) => continue,
                    };
                    let v = realm.get(*id, &k)?;
                    let mut tmp = String::new();
                    if __ping_heap_json_stringify_inner(realm, &v, seen, &mut tmp)? {
                        if !first {
                            out.push(',');
                        }
                        first = false;
                        __ping_heap_json_esc(&k_str, out);
                        out.push(':');
                        out.push_str(&tmp);
                    }
                }
                out.push('}');
            }
            seen.remove(id);
            Ok(true)
        }
    }
}

#[allow(dead_code)]
fn __ping_heap_json_stringify(
    realm: &mut pingnative_js_runtime::Realm,
    val: &pingnative_js_runtime::JsValue,
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {
    let mut seen = std::collections::HashSet::new();
    let mut out = String::new();
    if __ping_heap_json_stringify_inner(realm, val, &mut seen, &mut out)? {
        Ok(pingnative_js_runtime::JsValue::string(&out))
    } else {
        Ok(pingnative_js_runtime::JsValue::Undefined)
    }
}

#[allow(dead_code)]
fn __ping_heap_json_parse_val(
    realm: &mut pingnative_js_runtime::Realm,
    bytes: &[u8],
    pos: &mut usize,
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {
    use pingnative_js_runtime::{property::PropKey, JsValue};
    let skip_ws = |b: &[u8], p: &mut usize| {
        while *p < b.len() && matches!(b[*p], b' ' | b'\t' | b'\n' | b'\r') {
            *p += 1;
        }
    };
    let parse_str = |b: &[u8], p: &mut usize, realm: &mut pingnative_js_runtime::Realm| -> pingnative_js_runtime::JsResult<String> {
        if *p >= b.len() || b[*p] != b'"' {
            return Err(realm.throw_error(pingnative_js_runtime::ErrorKind::SyntaxError, "Unexpected token in JSON"));
        }
        *p += 1;
        let mut s = String::new();
        while *p < b.len() {
            let c = b[*p];
            if c == b'"' {
                *p += 1;
                return Ok(s);
            }
            if c == b'\\' {
                *p += 1;
                if *p >= b.len() {
                    return Err(realm.throw_error(pingnative_js_runtime::ErrorKind::SyntaxError, "Unterminated escape in JSON"));
                }
                match b[*p] {
                    b'"' => { s.push('"'); *p += 1; }
                    b'\\' => { s.push('\\'); *p += 1; }
                    b'/' => { s.push('/'); *p += 1; }
                    b'b' => { s.push('\x08'); *p += 1; }
                    b'f' => { s.push('\x0c'); *p += 1; }
                    b'n' => { s.push('\n'); *p += 1; }
                    b'r' => { s.push('\r'); *p += 1; }
                    b't' => { s.push('\t'); *p += 1; }
                    b'u' if *p + 4 < b.len() => {
                        let hex = std::str::from_utf8(&b[*p + 1..*p + 5]).unwrap_or("");
                        let cp = u32::from_str_radix(hex, 16).map_err(|_| realm.throw_error(pingnative_js_runtime::ErrorKind::SyntaxError, "Invalid \\u escape in JSON"))?;
                        if let Some(ch) = char::from_u32(cp) {
                            s.push(ch);
                        }
                        *p += 5;
                    }
                    _ => return Err(realm.throw_error(pingnative_js_runtime::ErrorKind::SyntaxError, "Invalid escape in JSON")),
                }
            } else {
                let rest = std::str::from_utf8(&b[*p..]).map_err(|_| realm.throw_error(pingnative_js_runtime::ErrorKind::SyntaxError, "Invalid UTF-8 in JSON"))?;
                let ch = rest.chars().next().unwrap();
                s.push(ch);
                *p += ch.len_utf8();
            }
        }
        Err(realm.throw_error(pingnative_js_runtime::ErrorKind::SyntaxError, "Unterminated string in JSON"))
    };
    skip_ws(bytes, pos);
    if *pos >= bytes.len() {
        return Err(realm.throw_error(pingnative_js_runtime::ErrorKind::SyntaxError, "Unexpected end of JSON input"));
    }
    match bytes[*pos] {
        b'n' if bytes[*pos..].starts_with(b"null") => { *pos += 4; Ok(JsValue::Null) }
        b't' if bytes[*pos..].starts_with(b"true") => { *pos += 4; Ok(JsValue::Bool(true)) }
        b'f' if bytes[*pos..].starts_with(b"false") => { *pos += 5; Ok(JsValue::Bool(false)) }
        b'"' => Ok(JsValue::string(&parse_str(bytes, pos, realm)?)),
        b'[' => {
            *pos += 1;
            let arr = realm.new_array()?;
            skip_ws(bytes, pos);
            let mut idx = 0u32;
            if *pos < bytes.len() && bytes[*pos] == b']' {
                *pos += 1;
                return Ok(JsValue::Object(arr));
            }
            loop {
                let v = __ping_heap_json_parse_val(realm, bytes, pos)?;
                realm.set(arr, PropKey::Index(idx), v)?;
                idx += 1;
                skip_ws(bytes, pos);
                if *pos < bytes.len() && bytes[*pos] == b',' {
                    *pos += 1;
                    continue;
                }
                if *pos < bytes.len() && bytes[*pos] == b']' {
                    *pos += 1;
                    return Ok(JsValue::Object(arr));
                }
                return Err(realm.throw_error(pingnative_js_runtime::ErrorKind::SyntaxError, "Expected ',' or ']' in JSON array"));
            }
        }
        b'{' => {
            *pos += 1;
            let obj = realm.new_object()?;
            skip_ws(bytes, pos);
            if *pos < bytes.len() && bytes[*pos] == b'}' {
                *pos += 1;
                return Ok(JsValue::Object(obj));
            }
            loop {
                skip_ws(bytes, pos);
                let key = parse_str(bytes, pos, realm)?;
                skip_ws(bytes, pos);
                if *pos >= bytes.len() || bytes[*pos] != b':' {
                    return Err(realm.throw_error(pingnative_js_runtime::ErrorKind::SyntaxError, "Expected ':' in JSON object"));
                }
                *pos += 1;
                let v = __ping_heap_json_parse_val(realm, bytes, pos)?;
                realm.create_data_property(obj, PropKey::named(&key), v)?;
                skip_ws(bytes, pos);
                if *pos < bytes.len() && bytes[*pos] == b',' {
                    *pos += 1;
                    continue;
                }
                if *pos < bytes.len() && bytes[*pos] == b'}' {
                    *pos += 1;
                    return Ok(JsValue::Object(obj));
                }
                return Err(realm.throw_error(pingnative_js_runtime::ErrorKind::SyntaxError, "Expected ',' or '}' in JSON object"));
            }
        }
        b'-' | b'0'..=b'9' => {
            let start = *pos;
            while *pos < bytes.len() && matches!(bytes[*pos], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
                *pos += 1;
            }
            let txt = std::str::from_utf8(&bytes[start..*pos]).unwrap_or("");
            let n = txt.parse::<f64>().map_err(|_| realm.throw_error(pingnative_js_runtime::ErrorKind::SyntaxError, "Invalid number in JSON"))?;
            Ok(JsValue::Number(n))
        }
        _ => Err(realm.throw_error(pingnative_js_runtime::ErrorKind::SyntaxError, "Unexpected token in JSON")),
    }
}

#[allow(dead_code)]
fn __ping_heap_json_parse(
    realm: &mut pingnative_js_runtime::Realm,
    arg: &pingnative_js_runtime::JsValue,
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {
    let s = __ping_heap_to_string(arg)?.to_string_lossy();
    let mut pos = 0;
    __ping_heap_json_parse_val(realm, s.as_bytes(), &mut pos)
}

#[allow(dead_code)]
fn __ping_heap_console_log(
    realm: &mut pingnative_js_runtime::Realm,
    args: &[pingnative_js_runtime::JsValue],
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {
    let mut parts = Vec::with_capacity(args.len());
    for a in args {
        match a {
            pingnative_js_runtime::JsValue::String(s) => parts.push(s.to_string_lossy()),
            pingnative_js_runtime::JsValue::BigInt(n) => parts.push(format!("{n}n")),
            pingnative_js_runtime::JsValue::Symbol(_) => parts.push("Symbol()".to_string()),
            // `String(-0)` is `"0"`, but the console formatting used by the reference
            // runner (Node's `console.log`) renders negative zero distinctly.
            pingnative_js_runtime::JsValue::Number(n) if *n == 0.0 && n.is_sign_negative() => {
                parts.push("-0".to_string())
            }
            pingnative_js_runtime::JsValue::Object(_) => {
                match __ping_heap_json_stringify(realm, a)? {
                    pingnative_js_runtime::JsValue::String(js) => parts.push(js.to_string_lossy()),
                    _ => parts.push("[object Object]".to_string()),
                }
            }
            other => parts.push(__ping_heap_to_string(other)?.to_string_lossy()),
        }
    }
    println!("{}", parts.join(" "));
    Ok(pingnative_js_runtime::JsValue::Undefined)
}

enum __PingHeapMicrotask {
    JsReaction {
        cb: pingnative_js_runtime::JsValue,
        arg: pingnative_js_runtime::JsValue,
        is_rej: bool,
        child_p: pingnative_js_runtime::JsValue,
    },
    RustCont(Box<dyn FnOnce(&mut pingnative_js_runtime::Realm, pingnative_js_runtime::JsValue) -> pingnative_js_runtime::JsResult<()>>),
}

std::thread_local! {
    static __PING_HEAP_MICROTASKS: std::cell::RefCell<std::collections::VecDeque<__PingHeapMicrotask>> =
        const { std::cell::RefCell::new(std::collections::VecDeque::new()) };
    static __PING_HEAP_CONT_MAP: std::cell::RefCell<std::collections::HashMap<u64, Vec<Box<dyn FnOnce(&mut pingnative_js_runtime::Realm, pingnative_js_runtime::JsValue) -> pingnative_js_runtime::JsResult<()>>>>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
    static __PING_HEAP_NEXT_CONT_ID: std::cell::Cell<u64> = const { std::cell::Cell::new(1) };
}

#[allow(dead_code)]
fn __ping_heap_promise_new(
    realm: &mut pingnative_js_runtime::Realm,
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {
    use pingnative_js_runtime::{property::PropKey, JsValue};
    let p = realm.new_object()?;
    let thens = realm.new_array()?;
    realm.set(p, PropKey::named("__pn_promise_state"), JsValue::string("pending"))?;
    realm.set(p, PropKey::named("__pn_promise_val"), JsValue::Undefined)?;
    realm.set(p, PropKey::named("__pn_promise_thens"), JsValue::Object(thens))?;
    let cid = __PING_HEAP_NEXT_CONT_ID.with(|c| {
        let v = c.get();
        c.set(v + 1);
        v
    });
    realm.set(p, PropKey::named("__pn_promise_cid"), JsValue::Number(cid as f64))?;
    Ok(JsValue::Object(p))
}

#[allow(dead_code)]
fn __ping_heap_promise_settle(
    realm: &mut pingnative_js_runtime::Realm,
    p_val: &pingnative_js_runtime::JsValue,
    state: &str,
    val: pingnative_js_runtime::JsValue,
) -> pingnative_js_runtime::JsResult<()> {
    use pingnative_js_runtime::{property::PropKey, JsValue};
    let JsValue::Object(p) = *p_val else {
        return Ok(());
    };
    if let Ok(JsValue::String(cur)) = realm.get(p, &PropKey::named("__pn_promise_state")) {
        if cur.to_string_lossy() != "pending" {
            return Ok(());
        }
    }
    realm.set(p, PropKey::named("__pn_promise_state"), JsValue::string(state))?;
    realm.set(p, PropKey::named("__pn_promise_val"), val.clone())?;
    let is_rej = state == "rejected";
    if !is_rej {
        if let Ok(JsValue::Number(cid_f)) = realm.get(p, &PropKey::named("__pn_promise_cid")) {
            let cid = cid_f as u64;
            let conts = __PING_HEAP_CONT_MAP.with(|m| m.borrow_mut().remove(&cid));
            if let Some(list) = conts {
                for cont in list {
                    let v_clone = val.clone();
                    __PING_HEAP_MICROTASKS.with(|q| {
                        q.borrow_mut().push_back(__PingHeapMicrotask::RustCont(Box::new(move |r, _| cont(r, v_clone))));
                    });
                }
            }
        }
    }
    if let Ok(JsValue::Object(thens)) = realm.get(p, &PropKey::named("__pn_promise_thens")) {
        let len = realm.array_length(thens)?;
        for i in 0..len {
            if let Ok(JsValue::Object(pair)) = realm.get(thens, &PropKey::Index(i)) {
                let on_ful = realm.get(pair, &PropKey::Index(0))?;
                let on_rej = realm.get(pair, &PropKey::Index(1))?;
                let child_p = realm.get(pair, &PropKey::Index(2))?;
                let cb = if is_rej { on_rej } else { on_ful };
                let arg = val.clone();
                __PING_HEAP_MICROTASKS.with(|q| {
                    q.borrow_mut().push_back(__PingHeapMicrotask::JsReaction {
                        cb,
                        arg,
                        is_rej,
                        child_p,
                    });
                });
            }
        }
        realm.array_set_length_u32(thens, 0)?;
    }
    Ok(())
}

#[allow(dead_code)]
fn __ping_heap_promise_resolve(
    realm: &mut pingnative_js_runtime::Realm,
    val: pingnative_js_runtime::JsValue,
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {
    use pingnative_js_runtime::{property::PropKey, JsValue};
    if let JsValue::Object(id) = val {
        // Only genuine promise objects are passed through. A plain object that
        // simply lacks the marker must be wrapped, otherwise `Promise.resolve`
        // and `.then` incorrectly treat it as an already-settled promise.
        if matches!(
            realm.get(id, &PropKey::named("__pn_promise_state")),
            Ok(JsValue::String(_))
        ) {
            return Ok(JsValue::Object(id));
        }
    }
    let p = __ping_heap_promise_new(realm)?;
    __ping_heap_promise_settle(realm, &p, "fulfilled", val)?;
    Ok(p)
}

#[allow(dead_code)]
fn __ping_heap_promise_reject(
    realm: &mut pingnative_js_runtime::Realm,
    err: pingnative_js_runtime::JsValue,
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {
    let p = __ping_heap_promise_new(realm)?;
    __ping_heap_promise_settle(realm, &p, "rejected", err)?;
    Ok(p)
}

#[allow(dead_code)]
fn __ping_heap_promise_then_cont(
    realm: &mut pingnative_js_runtime::Realm,
    p_val: pingnative_js_runtime::JsValue,
    cont: Box<dyn FnOnce(&mut pingnative_js_runtime::Realm, pingnative_js_runtime::JsValue) -> pingnative_js_runtime::JsResult<()>>,
) -> pingnative_js_runtime::JsResult<()> {
    use pingnative_js_runtime::{property::PropKey, JsValue};
    let p_obj = __ping_heap_promise_resolve(realm, p_val)?;
    let JsValue::Object(p) = p_obj else {
        return Ok(());
    };
    let st = match realm.get(p, &PropKey::named("__pn_promise_state"))? {
        JsValue::String(s) => s.to_string_lossy(),
        _ => "pending".to_string(),
    };
    if st == "fulfilled" {
        let val = realm.get(p, &PropKey::named("__pn_promise_val"))?;
        __PING_HEAP_MICROTASKS.with(|q| {
            q.borrow_mut().push_back(__PingHeapMicrotask::RustCont(Box::new(move |r, _| cont(r, val))));
        });
    } else if st == "pending" {
        if let Ok(JsValue::Number(cid_f)) = realm.get(p, &PropKey::named("__pn_promise_cid")) {
            let cid = cid_f as u64;
            __PING_HEAP_CONT_MAP.with(|m| {
                m.borrow_mut().entry(cid).or_default().push(cont);
            });
        }
    }
    Ok(())
}

#[allow(dead_code)]
fn __ping_heap_promise_then(
    realm: &mut pingnative_js_runtime::Realm,
    p_val: pingnative_js_runtime::JsValue,
    on_ful: pingnative_js_runtime::JsValue,
    on_rej: pingnative_js_runtime::JsValue,
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {
    use pingnative_js_runtime::{property::PropKey, JsValue};
    let child_p = __ping_heap_promise_new(realm)?;
    let JsValue::Object(p) = p_val else {
        return Ok(child_p);
    };
    let st = match realm.get(p, &PropKey::named("__pn_promise_state"))? {
        JsValue::String(s) => s.to_string_lossy(),
        _ => "pending".to_string(),
    };
    if st == "fulfilled" || st == "rejected" {
        let is_rej = st == "rejected";
        let arg = realm.get(p, &PropKey::named("__pn_promise_val"))?;
        let cb = if is_rej { on_rej } else { on_ful };
        let cp = child_p.clone();
        __PING_HEAP_MICROTASKS.with(|q| {
            q.borrow_mut().push_back(__PingHeapMicrotask::JsReaction {
                cb,
                arg,
                is_rej,
                child_p: cp,
            });
        });
    } else if let Ok(JsValue::Object(thens)) = realm.get(p, &PropKey::named("__pn_promise_thens")) {
        let pair = realm.new_array_from(vec![on_ful, on_rej, child_p.clone()])?;
        let len = realm.array_length(thens)?;
        realm.set(thens, PropKey::Index(len), JsValue::Object(pair))?;
    }
    Ok(child_p)
}

#[allow(dead_code)]
fn __ping_heap_promise_all(
    realm: &mut pingnative_js_runtime::Realm,
    iterable: &pingnative_js_runtime::JsValue,
) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {
    use pingnative_js_runtime::{property::PropKey, JsValue};
    let iter = __ping_heap_open_iter(realm, iterable)?;
    let mut items = Vec::new();
    loop {
        let (v, done) = realm.iterator_next(iter)?;
        if done {
            break;
        }
        items.push(v);
    }
    let out_p = __ping_heap_promise_new(realm)?;
    if items.is_empty() {
        let arr = realm.new_array()?;
        __ping_heap_promise_settle(realm, &out_p, "fulfilled", JsValue::Object(arr))?;
        return Ok(out_p);
    }
    let total = items.len();
    let results_arr = realm.new_array_from(vec![JsValue::Undefined; total])?;
    let remaining = std::rc::Rc::new(std::cell::Cell::new(total));
    for (idx, item) in items.into_iter().enumerate() {
        let p_item = __ping_heap_promise_resolve(realm, item)?;
        let out_c = out_p.clone();
        let rem_c = remaining.clone();
        __ping_heap_promise_then_cont(
            realm,
            p_item,
            Box::new(move |r, val| {
                r.set(results_arr, PropKey::Index(idx as u32), val)?;
                let left = rem_c.get().saturating_sub(1);
                rem_c.set(left);
                if left == 0 {
                    __ping_heap_promise_settle(r, &out_c, "fulfilled", JsValue::Object(results_arr))?;
                }
                Ok(())
            }),
        )?;
    }
    Ok(out_p)
}

#[allow(dead_code)]
fn __ping_heap_drain_microtasks(
    realm: &mut pingnative_js_runtime::Realm,
) -> pingnative_js_runtime::JsResult<()> {
    use pingnative_js_runtime::JsValue;
    loop {
        let next = __PING_HEAP_MICROTASKS.with(|q| q.borrow_mut().pop_front());
        let Some(task) = next else {
            break;
        };
        match task {
            __PingHeapMicrotask::RustCont(f) => {
                f(realm, JsValue::Undefined)?;
            }
            __PingHeapMicrotask::JsReaction { cb, arg, is_rej, child_p } => {
                if realm.is_callable(&cb)? {
                    match realm.call(&cb, JsValue::Undefined, &[arg]) {
                        Ok(res) => __ping_heap_promise_settle(realm, &child_p, "fulfilled", res)?,
                        Err(pingnative_js_runtime::Abrupt::Throw(e)) => {
                            __ping_heap_promise_settle(realm, &child_p, "rejected", e)?
                        }
                        Err(other) => return Err(other),
                    }
                } else {
                    let state = if is_rej { "rejected" } else { "fulfilled" };
                    __ping_heap_promise_settle(realm, &child_p, state, arg)?;
                }
            }
        }
    }
    Ok(())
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
    panic!("PING-E1310: dynamic StateValue invocation is invalid in heap mode")
}
"#,
    );

    // Emit function specs metadata table for new_function
    out.push_str("#[allow(dead_code)]\nfn __ping_heap_new_fn_obj(realm: &mut pingnative_js_runtime::Realm, fn_id: usize, env: Option<pingnative_js_runtime::ObjectId>) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {\n    use pingnative_js_runtime::functions::FunctionSpec;\n    use pingnative_js_runtime::object::{CodeId, FunctionKind};\n    let (name, length, kind) = match fn_id {\n");
    for func in &bundle.functions {
        let kind_str = if func.is_arrow {
            "FunctionKind::Arrow"
        } else {
            "FunctionKind::Normal"
        };
        let fn_name = if func.name == "<anon>" || func.name == "<lambda>" {
            ""
        } else {
            func.name.as_str()
        };
        out.push_str(&format!(
            "        {} => ({:?}, {}, {}),\n",
            func.id,
            fn_name,
            func.params.len() as u32,
            kind_str
        ));
    }
    out.push_str(
        "        other => return Err(__ping_err(format!(\"PING-E1310: unknown fn id {other}\"))),\n    };\n    let id = realm.new_function(FunctionSpec {\n        code: CodeId(fn_id as u32),\n        env,\n        name: pingnative_js_runtime::JsString::new(name),\n        length,\n        kind,\n    })?;\n    Ok(pingnative_js_runtime::JsValue::Object(id))\n}\n",
    );

    // Emit NativeDispatch
    out.push_str(
        "#[allow(dead_code, unused_variables)]\nfn __ping_heap_dispatch(__realm: &mut pingnative_js_runtime::Realm, __ctx: &pingnative_js_runtime::functions::CallContext<'_>) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {\n    if __ctx.code.0 == u32::MAX {\n        let __bs = __ctx.env.ok_or_else(|| __ping_err(\"PING-E1310: missing bound env\"))?;\n        let __target = __realm.scope_get(__bs, 0, 0)?;\n        let __bthis = __realm.scope_get(__bs, 0, 1)?;\n        let __barr = __realm.scope_get(__bs, 0, 2)?;\n        let mut __merged = Vec::new();\n        if let pingnative_js_runtime::JsValue::Object(__aid) = __barr {\n            let __blen = __realm.array_length(__aid)?;\n            for __i in 0..__blen {\n                __merged.push(__realm.get(__aid, &pingnative_js_runtime::property::PropKey::Index(__i))?);\n            }\n        }\n        __merged.extend_from_slice(__ctx.args);\n        return __realm.call(&__target, __bthis, &__merged);\n    }\n    if (__ctx.code.0 & 0x8000_0000) != 0 {\n        let __gs = __ctx.env.ok_or_else(|| __ping_err(\"PING-E1310: missing gen env\"))?;\n        let pingnative_js_runtime::JsValue::Object(__gen_id) = __realm.scope_get(__gs, 0, 0)? else {\n            return Err(__ping_err(\"PING-E1310: invalid generator object\"));\n        };\n        let __sent = __ctx.args.first().cloned().unwrap_or(pingnative_js_runtime::JsValue::Undefined);\n        return match (__ctx.code.0 & 0x3FFF_FFFF) as usize {\n",
    );
    for func in &bundle.functions {
        if func.is_generator {
            out.push_str(&format!(
                "            {id} => __ping_js_heap_gen_step_{id}(__realm, __gen_id, __sent),\n",
                id = func.id
            ));
        }
    }
    out.push_str(
        "            other => Err(__ping_err(format!(\"PING-E1310: unknown generator id {other}\"))),\n        };\n    }\n    if (__ctx.code.0 & 0x4000_0000) != 0 {\n        let __gs = __ctx.env.ok_or_else(|| __ping_err(\"PING-E1310: missing gen env\"))?;\n        let pingnative_js_runtime::JsValue::Object(__gen_id) = __realm.scope_get(__gs, 0, 0)? else {\n            return Err(__ping_err(\"PING-E1310: invalid generator object\"));\n        };\n        __realm.set(__gen_id, pingnative_js_runtime::property::PropKey::named(\"__pn_gen_done\"), pingnative_js_runtime::JsValue::Bool(true))?;\n        let __rv = __ctx.args.first().cloned().unwrap_or(pingnative_js_runtime::JsValue::Undefined);\n        let __res = __realm.new_object()?;\n        __realm.set(__res, pingnative_js_runtime::property::PropKey::named(\"value\"), __rv)?;\n        __realm.set(__res, pingnative_js_runtime::property::PropKey::named(\"done\"), pingnative_js_runtime::JsValue::Bool(true))?;\n        return Ok(pingnative_js_runtime::JsValue::Object(__res));\n    }\n    match __ctx.code.0 as usize {\n",
    );
    for func in &bundle.functions {
        out.push_str(&format!(
            "        {id} => __ping_js_heap_fn_{id}(__realm, __ctx.env, __ctx.this, __ctx.args),\n",
            id = func.id
        ));
    }
    out.push_str(
        "        other => Err(__ping_err(format!(\"PING-E1310: unknown CodeId {other}\"))),\n    }\n}\n",
    );

    let empty_classes = std::sync::Arc::new(bundle.classes.clone());
    let live_globals_for_roots: std::sync::Arc<HashSet<String>> = {
        let mut assigned = HashSet::new();
        let mut captured = HashSet::new();
        for func in &bundle.functions {
            collect_assigned_vars_stmts(&func.body, &mut assigned);
            for (k, _) in &func.captures {
                if k != "arguments" {
                    captured.insert(k.clone());
                }
            }
        }
        std::sync::Arc::new(captured.intersection(&assigned).cloned().collect())
    };
    for func in &bundle.functions {
        let base_chain = parent_chains
            .get(&func.id)
            .cloned()
            .unwrap_or_else(|| HeapScopeChain {
                frames: Vec::new(),
                classes: empty_classes.clone(),
                super_class: None,
                live_globals: live_globals_for_roots.clone(),
            });
        out.push_str(&emit_heap_single_fn(func, &base_chain)?);
    }

    out.push_str(
        "#[allow(dead_code, unused_variables)]\nfn __ping_js_dispatch_this_fn(packed: usize, this_val: StateValue, args: &[StateValue]) -> (StateValue, StateValue) {\n    let id = packed & 0xF_FFFF;\n    let mut __realm = __ping_new_heap_realm();\n    let h_this = __ping_heap_from_state(&this_val);\n    let h_args: Vec<pingnative_js_runtime::JsValue> = args.iter().map(__ping_heap_from_state).collect();\n    let res = match id {\n",
    );
    for func in &bundle.functions {
        out.push_str(&format!(
            "        {id} => __ping_js_heap_fn_{id}(&mut __realm, None, &h_this, &h_args),\n",
            id = func.id
        ));
    }
    out.push_str(
        "        other => Err(__ping_err(format!(\"PING-E1310: unknown function id {other} in heap dispatch\"))),\n    };\n    match res {\n        Ok(v) => (__ping_heap_to_state(v).unwrap_or_else(|e| panic!(\"{e}\")), this_val),\n        Err(e) => panic!(\"{}\", __ping_fmt_abrupt(&e)),\n    }\n}\n",
    );
    out.push_str(
        "#[allow(dead_code, unused_variables)]\nfn __ping_js_dispatch_fn(id: usize, args: &[StateValue]) -> StateValue {\n    __ping_js_dispatch_this_fn(id, StateValue::Null, args).0\n}\n",
    );

    Ok(out)
}

fn emit_heap_single_fn(func: &JsFuncIr, parent_chain: &HeapScopeChain) -> Result<String, String> {
    let fn_frame = make_fn_scope_frame(func, &parent_chain.live_globals);
    let mut chain = parent_chain.clone();
    if let Some((cls_name, _)) = func.name.split_once('.') {
        if let Some(cdef) = chain.classes.get(cls_name) {
            chain.super_class = cdef.parent.clone();
        }
    }
    chain.frames.push(fn_frame.clone());

    let mut s = format!(
        "#[allow(unused_variables, unused_mut, unused_assignments, unreachable_code)]\nfn __ping_js_heap_fn_{}(__realm: &mut pingnative_js_runtime::Realm, __parent_env: Option<pingnative_js_runtime::ObjectId>, __this: &pingnative_js_runtime::JsValue, args: &[pingnative_js_runtime::JsValue]) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {{\n    let __scope = __realm.new_scope(__parent_env, {})?;\n",
        func.id,
        fn_frame.slots.len()
    );
    if !func.is_arrow {
        let this_slot = fn_frame.slots["this"];
        s.push_str(&format!(
            "    __realm.scope_initialize(__scope, {this_slot}, __this.clone())?;\n"
        ));
    }
    {
        let args_slot = fn_frame.slots["arguments"];
        s.push_str(&format!(
            "    {{ let __a = __realm.new_array_from(args.to_vec())?; __realm.scope_initialize(__scope, {args_slot}, pingnative_js_runtime::JsValue::Object(__a))?; }}\n"
        ));
    }
    for (k, v) in &func.captures {
        if k == "arguments" {
            continue;
        }
        let val_code = emit_heap_state_lit(v)?;
        if chain.live_globals.contains(k) {
            let live_key = format!("__pn_live_{k}");
            s.push_str(&format!(
                "    {{ let __g = __realm.intrinsics().module_env; if !__realm.has_property(__g, &pingnative_js_runtime::property::PropKey::named({live_key:?}))? {{ let __cap = {val_code}; __realm.set(__g, pingnative_js_runtime::property::PropKey::named({live_key:?}), __cap)?; }} }}\n"
            ));
        } else {
            let slot = fn_frame.slots[k];
            s.push_str(&format!(
                "    {{ let __cap = {val_code}; __realm.scope_initialize(__scope, {slot}, __cap)?; }}\n"
            ));
        }
    }
    for (idx, param) in func.params.iter().enumerate() {
        let default_code = match &param.default {
            Some(def) => emit_heap_expr(def, &chain)?,
            None => "pingnative_js_runtime::JsValue::Undefined".to_string(),
        };
        // Bind every parameter shape through the shared pattern binder. This
        // covers identifiers, object patterns and array patterns (including
        // nested defaults) without duplicating the destructuring logic.
        s.push_str(&format!(
            "    {{ let mut __pv = args.get({idx}).cloned().unwrap_or(pingnative_js_runtime::JsValue::Undefined); if matches!(__pv, pingnative_js_runtime::JsValue::Undefined) {{ __pv = {default_code}; }}\n"
        ));
        s.push_str(&emit_heap_bind_pattern(
            &param.pattern,
            "__pv",
            &chain,
            true,
            "        ",
        )?);
        s.push_str("    }\n");
    }
    if let Some(rest) = &func.rest_param {
        let slot = fn_frame.slots[rest];
        let start_idx = func.params.len();
        s.push_str(&format!(
            "    {{ let __rest_slice = if args.len() > {start_idx} {{ args[{start_idx}..].to_vec() }} else {{ Vec::new() }}; let __rarr = __realm.new_array_from(__rest_slice)?; __realm.scope_initialize(__scope, {slot}, pingnative_js_runtime::JsValue::Object(__rarr))?; }}\n"
        ));
    }
    for (fname, fid) in &fn_frame.fn_decls {
        let slot = fn_frame.slots[fname];
        s.push_str(&format!(
            "    {{ let __fv = __ping_heap_new_fn_obj(__realm, {fid}, Some(__scope))?; __realm.scope_initialize(__scope, {slot}, __fv)?; }}\n"
        ));
    }
    let mut hoisted_vars = Vec::new();
    let mut dummy_f = HeapScopeFrame::new();
    collect_var_decls_recursive(&func.body, &mut dummy_f, &mut hoisted_vars);
    for vname in &hoisted_vars {
        if let Some(&slot) = fn_frame.slots.get(vname) {
            s.push_str(&format!(
                "    __realm.scope_initialize(__scope, {slot}, pingnative_js_runtime::JsValue::Undefined)?;\n"
            ));
        }
    }
    if func.is_generator {
        let fid = func.id;
        s.push_str(&format!(
            "    let __gen = __realm.new_object()?;\n\
             \x20   __realm.set(__gen, pingnative_js_runtime::property::PropKey::named(\"__pn_gen_pc\"), pingnative_js_runtime::JsValue::Number(0.0))?;\n\
             \x20   __realm.set(__gen, pingnative_js_runtime::property::PropKey::named(\"__pn_gen_done\"), pingnative_js_runtime::JsValue::Bool(false))?;\n\
             \x20   __realm.set(__gen, pingnative_js_runtime::property::PropKey::named(\"__pn_gen_scope\"), pingnative_js_runtime::JsValue::Object(__scope))?;\n\
             \x20   let __gen_env = __realm.new_scope(None, 1)?;\n\
             \x20   __realm.scope_initialize(__gen_env, 0, pingnative_js_runtime::JsValue::Object(__gen))?;\n\
             \x20   let __next_id = __realm.new_function(pingnative_js_runtime::functions::FunctionSpec {{ code: pingnative_js_runtime::object::CodeId(0x8000_0000 | {fid}), env: Some(__gen_env), name: pingnative_js_runtime::JsString::new(\"next\"), length: 1, kind: pingnative_js_runtime::object::FunctionKind::Normal }})?;\n\
             \x20   let __ret_id = __realm.new_function(pingnative_js_runtime::functions::FunctionSpec {{ code: pingnative_js_runtime::object::CodeId(0x4000_0000 | {fid}), env: Some(__gen_env), name: pingnative_js_runtime::JsString::new(\"return\"), length: 1, kind: pingnative_js_runtime::object::FunctionKind::Normal }})?;\n\
             \x20   __realm.set(__gen, pingnative_js_runtime::property::PropKey::named(\"next\"), pingnative_js_runtime::JsValue::Object(__next_id))?;\n\
             \x20   __realm.set(__gen, pingnative_js_runtime::property::PropKey::named(\"return\"), pingnative_js_runtime::JsValue::Object(__ret_id))?;\n\
             \x20   Ok(pingnative_js_runtime::JsValue::Object(__gen))\n}}\n"
        ));
        s.push_str(&emit_heap_generator_step_fn(func, &chain)?);
        return Ok(s);
    }
    if func.is_async {
        let await_pos = func.body.iter().position(|st| {
            matches!(
                st,
                JsStmt::VarDecl { init: JsExpr::UnaryAwait(_), .. }
                    | JsStmt::Expr(JsExpr::UnaryAwait(_))
            )
        });
        if let Some(pos) = await_pos {
            for stmt in &func.body[..pos] {
                s.push_str(&emit_heap_stmt(stmt, &chain, 1)?);
            }
            let (bind_pat_opt, awaited_expr) = match &func.body[pos] {
                JsStmt::VarDecl { pattern, init: JsExpr::UnaryAwait(e), .. } => {
                    (Some(pattern.clone()), e.as_ref())
                }
                JsStmt::Expr(JsExpr::UnaryAwait(e)) => (None, e.as_ref()),
                _ => unreachable!(),
            };
            let awaited_code = emit_heap_expr(awaited_expr, &chain)?;
            s.push_str(&format!(
                "    let __awaited_p = {awaited_code};\n    let __async_out_p = __ping_heap_promise_new(__realm)?;\n    let __async_ret_p = __async_out_p.clone();\n"
            ));
            let mut cont_body = String::new();
            cont_body.push_str(
                "        let __cont_res: pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> = (|| -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {\n",
            );
            if let Some(pat) = &bind_pat_opt {
                cont_body.push_str(&emit_heap_bind_pattern(pat, "__await_val", &chain, true, "            ")?);
            }
            for stmt in &func.body[(pos + 1)..] {
                cont_body.push_str(&emit_heap_stmt(stmt, &chain, 3)?);
            }
            cont_body.push_str(
                "            Ok(pingnative_js_runtime::JsValue::Undefined)\n        })();\n        match __cont_res {\n            Ok(__rv) => __ping_heap_promise_settle(__realm, &__async_ret_p, \"fulfilled\", __rv)?,\n            Err(pingnative_js_runtime::Abrupt::Throw(__e)) => __ping_heap_promise_settle(__realm, &__async_ret_p, \"rejected\", __e)?,\n            Err(__other) => return Err(__other),\n        }\n        Ok(())\n",
            );
            s.push_str(&format!(
                "    __ping_heap_promise_then_cont(__realm, __awaited_p, Box::new(move |__realm, __await_val| {{\n{cont_body}    }}))?;\n    Ok(__async_out_p)\n}}\n"
            ));
        } else {
            s.push_str(
                "    let __sync_res: pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> = (|| -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {\n",
            );
            for stmt in &func.body {
                s.push_str(&emit_heap_stmt(stmt, &chain, 2)?);
            }
            s.push_str(
                "        Ok(pingnative_js_runtime::JsValue::Undefined)\n    })();\n    match __sync_res {\n        Ok(__rv) => __ping_heap_promise_resolve(__realm, __rv),\n        Err(pingnative_js_runtime::Abrupt::Throw(__e)) => __ping_heap_promise_reject(__realm, __e),\n        Err(__other) => Err(__other),\n    }\n}\n",
            );
        }
    } else {
        for stmt in &func.body {
            s.push_str(&emit_heap_stmt(stmt, &chain, 1)?);
        }
        s.push_str("    Ok(pingnative_js_runtime::JsValue::Undefined)\n}\n");
    }
    s.push_str(&format!(
        "#[allow(dead_code, unused_variables)]\nfn __ping_js_fn_{}(args: &[StateValue]) -> StateValue {{\n    let mut __realm = __ping_new_heap_realm();\n    let h_args: Vec<pingnative_js_runtime::JsValue> = args.iter().map(__ping_heap_from_state).collect();\n    match __ping_js_heap_fn_{}(&mut __realm, None, &pingnative_js_runtime::JsValue::Undefined, &h_args) {{\n        Ok(v) => {{ __ping_heap_drain_microtasks(&mut __realm).unwrap_or_else(|e| panic!(\"{{}}\", __ping_fmt_abrupt(&e))); __ping_heap_to_state(v).unwrap_or_else(|e| panic!(\"{{e}}\")) }}\n        Err(e) => panic!(\"{{}}\", __ping_fmt_abrupt(&e)),\n    }}\n}}\n",
        func.id, func.id
    ));
    Ok(s)
}

fn emit_heap_state_lit(v: &StateValue) -> Result<String, String> {
    match v {
        StateValue::Null => Ok("pingnative_js_runtime::JsValue::Null".to_string()),
        StateValue::Bool(b) => Ok(format!("pingnative_js_runtime::JsValue::Bool({b})")),
        StateValue::Int(i) => Ok(format!(
            "pingnative_js_runtime::JsValue::Number({i}_i64 as f64)",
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
        StateValue::Text(t) => {
            if let Some(fid_str) = t.strip_prefix("__ping_fn__:") {
                if let Ok(fid) = fid_str.parse::<usize>() {
                    return Ok(format!("__ping_heap_new_fn_obj(__realm, {fid}, None)?"));
                }
            }
            Ok(format!("pingnative_js_runtime::JsValue::string({t:?})"))
        }
        StateValue::Array(items) => {
            let mut parts = Vec::with_capacity(items.len());
            for item in items {
                parts.push(emit_heap_state_lit(item)?);
            }
            Ok(format!(
                "pingnative_js_runtime::JsValue::Object(__realm.new_array_from(vec![{}])?)",
                parts.join(", ")
            ))
        }
        StateValue::Object(map) => {
            let mut s = String::from("{ let __cobj = __realm.new_object()?; ");
            for (k, val) in map {
                let vc = emit_heap_state_lit(val)?;
                s.push_str(&format!(
                    "let __cv = {vc}; __realm.set(__cobj, pingnative_js_runtime::property::PropKey::named({k:?}), __cv)?; "
                ));
            }
            s.push_str("pingnative_js_runtime::JsValue::Object(__cobj) }");
            Ok(s)
        }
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
        JsAssignOp::NullishAssign | JsAssignOp::OrAssign | JsAssignOp::AndAssign => None,
    }
}

fn emit_scope_read(chain: &HeapScopeChain, name: &str) -> Result<String, String> {
    if let Some((depth, slot)) = chain.resolve_var(name) {
        return Ok(format!("__realm.scope_get(__scope, {depth}, {slot})?"));
    }
    if chain.live_globals.contains(name) {
        let live_key = format!("__pn_live_{name}");
        return Ok(format!(
            "__realm.get(__realm.intrinsics().module_env, &pingnative_js_runtime::property::PropKey::named({live_key:?}))?"
        ));
    }
    match name {
        "undefined" => Ok("pingnative_js_runtime::JsValue::Undefined".to_string()),
        "NaN" => Ok("pingnative_js_runtime::JsValue::Number(f64::NAN)".to_string()),
        "Infinity" => Ok("pingnative_js_runtime::JsValue::Number(f64::INFINITY)".to_string()),
        "this" => Ok("pingnative_js_runtime::JsValue::Undefined".to_string()),
        "Error" | "TypeError" | "RangeError" | "ReferenceError" | "SyntaxError" => Ok(format!(
            "{{ let __ctor = __realm.new_object()?; __realm.set(__ctor, pingnative_js_runtime::property::PropKey::named(\"name\"), pingnative_js_runtime::JsValue::string({name:?}))?; pingnative_js_runtime::JsValue::Object(__ctor) }}"
        )),
        "Number" => Ok("{ let __num = __realm.new_object()?; \
            for (__k, __v) in [(\"NaN\", f64::NAN), (\"MAX_VALUE\", f64::MAX), (\"MIN_VALUE\", 5e-324_f64), (\"MAX_SAFE_INTEGER\", 9007199254740991.0_f64), (\"MIN_SAFE_INTEGER\", -9007199254740991.0_f64), (\"POSITIVE_INFINITY\", f64::INFINITY), (\"NEGATIVE_INFINITY\", f64::NEG_INFINITY), (\"EPSILON\", f64::EPSILON)] { \
                __realm.define_own_property(__num, pingnative_js_runtime::property::PropKey::named(__k), pingnative_js_runtime::property::PropertyDescriptor { value: Some(pingnative_js_runtime::JsValue::Number(__v)), writable: Some(false), enumerable: Some(false), configurable: Some(false), get: None, set: None })?; \
            } \
            pingnative_js_runtime::JsValue::Object(__num) }".to_string()),
        _ => Err(format!(
            "PING-E1310: ReferenceError: `{name}` is not defined in heap mode"
        )),
    }
}

fn emit_scope_write(chain: &HeapScopeChain, name: &str, val_var: &str) -> Result<String, String> {
    if let Some((depth, slot)) = chain.resolve_var(name) {
        Ok(format!(
            "__realm.scope_set(__scope, {depth}, {slot}, {val_var})?;"
        ))
    } else if chain.live_globals.contains(name) {
        let live_key = format!("__pn_live_{name}");
        Ok(format!(
            "{{ let __g = __realm.intrinsics().module_env; __realm.set(__g, pingnative_js_runtime::property::PropKey::named({live_key:?}), {val_var})?; }}"
        ))
    } else {
        Err(format!(
            "PING-E1310: ReferenceError: `{name}` is not defined for assignment"
        ))
    }
}

fn emit_heap_block_ctx(
    stmts: &[JsStmt],
    chain: &HeapScopeChain,
    indent: usize,
    switch_break: Option<&str>,
    return_as_opt: bool,
) -> Result<String, String> {
    let pad = "    ".repeat(indent);
    let mut frame = HeapScopeFrame::new();
    collect_scope_decls_shallow(stmts, &mut frame);
    if frame.slots.is_empty() {
        let mut s = format!("{pad}{{\n");
        for st in stmts {
            s.push_str(&emit_heap_stmt_ctx(st, chain, indent + 1, None, switch_break, return_as_opt)?);
        }
        s.push_str(&format!("{pad}}}\n"));
        Ok(s)
    } else {
        let mut child_chain = chain.clone();
        child_chain.frames.push(frame.clone());
        let mut s = format!(
            "{pad}{{\n{pad}    let __scope = __realm.new_scope(Some(__scope), {})?;\n",
            frame.slots.len()
        );
        for (fname, fid) in &frame.fn_decls {
            let slot = frame.slots[fname];
            s.push_str(&format!(
                "{pad}    {{ let __fv = __ping_heap_new_fn_obj(__realm, {fid}, Some(__scope))?; __realm.scope_initialize(__scope, {slot}, __fv)?; }}\n"
            ));
        }
        for st in stmts {
            s.push_str(&emit_heap_stmt_ctx(st, &child_chain, indent + 1, None, switch_break, return_as_opt)?);
        }
        s.push_str(&format!("{pad}}}\n"));
        Ok(s)
    }
}

fn emit_heap_bind_pattern(
    pat: &JsPattern,
    val_var: &str,
    chain: &HeapScopeChain,
    is_decl: bool,
    pad: &str,
) -> Result<String, String> {
    match pat {
        JsPattern::Ident(name) => {
            let (depth, slot) = chain.resolve_var(name).ok_or_else(|| {
                format!("PING-E1310: internal scope error for binding `{name}`")
            })?;
            if depth == 0 && is_decl {
                Ok(format!(
                    "{pad}__realm.scope_initialize(__scope, {slot}, {val_var}.clone())?;\n"
                ))
            } else {
                Ok(format!(
                    "{pad}__realm.scope_set(__scope, {depth}, {slot}, {val_var}.clone())?;\n"
                ))
            }
        }
        JsPattern::Array(elems, rest) => {
            let mut s = String::new();
            for (idx, (sub_opt, def_opt)) in elems.iter().enumerate() {
                if let Some(sub) = sub_opt {
                    let item_var = format!("__arr_item_{idx}");
                    s.push_str(&format!(
                        "{pad}let mut {item_var} = __ping_heap_get_index(__realm, &{val_var}, &pingnative_js_runtime::JsValue::Number({idx} as f64))?;\n"
                    ));
                    if let Some(def) = def_opt {
                        let dc = emit_heap_expr(def, chain)?;
                        s.push_str(&format!(
                            "{pad}if matches!({item_var}, pingnative_js_runtime::JsValue::Undefined) {{ {item_var} = {dc}; }}\n"
                        ));
                    }
                    s.push_str(&emit_heap_bind_pattern(sub, &item_var, chain, is_decl, pad)?);
                }
            }
            if let Some(rest_name) = rest {
                let start = elems.len();
                let r_var = "__arr_rest";
                s.push_str(&format!(
                    "{pad}let {r_var} = __ping_heap_method_call(__realm, &{val_var}, \"slice\", &[pingnative_js_runtime::JsValue::Number({start} as f64)])?;\n"
                ));
                s.push_str(&emit_heap_bind_pattern(
                    &JsPattern::Ident(rest_name.clone()),
                    r_var,
                    chain,
                    is_decl,
                    pad,
                )?);
            }
            Ok(s)
        }
        JsPattern::Object(fields, rest) => {
            let mut s = String::new();
            for (idx, (key, sub, def_opt)) in fields.iter().enumerate() {
                let field_var = format!("__obj_field_{idx}");
                s.push_str(&format!(
                    "{pad}let mut {field_var} = __ping_heap_get_prop(__realm, &{val_var}, {key:?})?;\n"
                ));
                if let Some(def) = def_opt {
                    let dc = emit_heap_expr(def, chain)?;
                    s.push_str(&format!(
                        "{pad}if matches!({field_var}, pingnative_js_runtime::JsValue::Undefined) {{ {field_var} = {dc}; }}\n"
                    ));
                }
                s.push_str(&emit_heap_bind_pattern(sub, &field_var, chain, is_decl, pad)?);
            }
            if let Some(rest_name) = rest {
                let excluded: Vec<String> = fields.iter().map(|(k, _, _)| format!("{k:?}")).collect();
                s.push_str(&format!(
                    "{pad}let __obj_rest = match &{val_var} {{ pingnative_js_runtime::JsValue::Object(__oid) => {{ let __dst = __realm.new_object()?; let __ks = __realm.enumerable_own_keys(*__oid)?; let __ex: &[&str] = &[{}]; for __k in __ks {{ let __ks_str = match &__k {{ pingnative_js_runtime::property::PropKey::Index(i) => i.to_string(), pingnative_js_runtime::property::PropKey::String(st) => st.to_string_lossy(), pingnative_js_runtime::property::PropKey::Symbol(_) => continue }}; if !__ex.contains(&__ks_str.as_str()) {{ let __kv = __realm.get(*__oid, &__k)?; __realm.create_data_property(__dst, __k, __kv)?; }} }} pingnative_js_runtime::JsValue::Object(__dst) }}, _ => return Err(__ping_err(\"PING-E1310: cannot rest-destructure non-object\")) }};\n",
                    excluded.join(", ")
                ));
                s.push_str(&emit_heap_bind_pattern(
                    &JsPattern::Ident(rest_name.clone()),
                    "__obj_rest",
                    chain,
                    is_decl,
                    pad,
                )?);
            }
            Ok(s)
        }
    }
}

fn emit_heap_stmt(stmt: &JsStmt, chain: &HeapScopeChain, indent: usize) -> Result<String, String> {
    emit_heap_stmt_ctx(stmt, chain, indent, None, None, false)
}

fn emit_heap_stmt_ctx(
    stmt: &JsStmt,
    chain: &HeapScopeChain,
    indent: usize,
    label: Option<&str>,
    switch_break: Option<&str>,
    return_as_opt: bool,
) -> Result<String, String> {
    let pad = "    ".repeat(indent);
    let lbl_prefix = label
        .map(|l| format!("'__lbl_{l}: "))
        .unwrap_or_default();
    match stmt {
        JsStmt::Labeled { label: lbl, stmt } => {
            emit_heap_stmt_ctx(stmt, chain, indent, Some(lbl.as_str()), switch_break, return_as_opt)
        }
        JsStmt::FnDecl { .. } => Ok(String::new()),
        JsStmt::VarDecl { pattern, init, is_var } => {
            let init_code = emit_heap_expr(init, chain)?;
            let bind_code = emit_heap_bind_pattern(pattern, "__v", chain, !*is_var, &format!("{pad}    "))?;
            Ok(format!("{pad}{{\n{pad}    let __v = {init_code};\n{bind_code}{pad}}}\n"))
        }
        JsStmt::Assign { target, op, value } => {
            let val_code = emit_heap_expr(value, chain)?;
            match target {
                JsAssignTarget::Var(name)
                    if matches!(
                        op,
                        JsAssignOp::NullishAssign | JsAssignOp::OrAssign | JsAssignOp::AndAssign
                    ) =>
                {
                    let r = emit_scope_read(chain, name)?;
                    let w = emit_scope_write(chain, name, "__next")?;
                    let cond = match op {
                        JsAssignOp::NullishAssign => {
                            "matches!(__cur, pingnative_js_runtime::JsValue::Undefined | pingnative_js_runtime::JsValue::Null)"
                        }
                        JsAssignOp::OrAssign => "!__cur.to_boolean()",
                        JsAssignOp::AndAssign => "__cur.to_boolean()",
                        _ => unreachable!(),
                    };
                    Ok(format!(
                        "{pad}{{ let __cur = {r}; if {cond} {{ let __next = {val_code}; {w} }} }}\n"
                    ))
                }
                JsAssignTarget::Var(name) => match assign_op_sym(*op) {
                    None => {
                        let w = emit_scope_write(chain, name, "__v")?;
                        Ok(format!("{pad}{{ let __v = {val_code}; {w} }}\n"))
                    }
                    Some(sym) => {
                        let r = emit_scope_read(chain, name)?;
                        let w = emit_scope_write(chain, name, "__next")?;
                        Ok(format!(
                            "{pad}{{ let __cur = {r}; let __rhs = {val_code}; let __next = __ping_heap_binop(__realm, {sym:?}, &__cur, &__rhs)?; {w} }}\n"
                        ))
                    }
                },
                JsAssignTarget::Prop { object, prop }
                    if matches!(
                        op,
                        JsAssignOp::NullishAssign | JsAssignOp::OrAssign | JsAssignOp::AndAssign
                    ) =>
                {
                    let obj_read = emit_scope_read(chain, object)?;
                    let cond = match op {
                        JsAssignOp::NullishAssign => {
                            "matches!(__cur, pingnative_js_runtime::JsValue::Undefined | pingnative_js_runtime::JsValue::Null)"
                        }
                        JsAssignOp::OrAssign => "!__cur.to_boolean()",
                        JsAssignOp::AndAssign => "__cur.to_boolean()",
                        _ => unreachable!(),
                    };
                    Ok(format!(
                        "{pad}{{ let __t = {obj_read}; let __cur = __ping_heap_get_prop(__realm, &__t, {prop:?})?; if {cond} {{ let __next = {val_code}; __ping_heap_set_prop(__realm, &__t, {prop:?}, __next)?; }} }}\n"
                    ))
                }
                JsAssignTarget::Prop { object, prop } => {
                    let obj_read = emit_scope_read(chain, object)?;
                    match assign_op_sym(*op) {
                        None => Ok(format!(
                            "{pad}{{ let __t = {obj_read}; let __v = {val_code}; __ping_heap_set_prop(__realm, &__t, {prop:?}, __v)?; }}\n"
                        )),
                        Some(sym) => Ok(format!(
                            "{pad}{{ let __t = {obj_read}; let __cur = __ping_heap_get_prop(__realm, &__t, {prop:?})?; let __rhs = {val_code}; let __next = __ping_heap_binop(__realm, {sym:?}, &__cur, &__rhs)?; __ping_heap_set_prop(__realm, &__t, {prop:?}, __next)?; }}\n"
                        )),
                    }
                }
                JsAssignTarget::Index { object, index }
                    if matches!(
                        op,
                        JsAssignOp::NullishAssign | JsAssignOp::OrAssign | JsAssignOp::AndAssign
                    ) =>
                {
                    let obj_read = emit_scope_read(chain, object)?;
                    let idx_code = emit_heap_expr(index, chain)?;
                    let cond = match op {
                        JsAssignOp::NullishAssign => {
                            "matches!(__cur, pingnative_js_runtime::JsValue::Undefined | pingnative_js_runtime::JsValue::Null)"
                        }
                        JsAssignOp::OrAssign => "!__cur.to_boolean()",
                        JsAssignOp::AndAssign => "__cur.to_boolean()",
                        _ => unreachable!(),
                    };
                    Ok(format!(
                        "{pad}{{ let __t = {obj_read}; let __i = {idx_code}; let __cur = __ping_heap_get_index(__realm, &__t, &__i)?; if {cond} {{ let __next = {val_code}; __ping_heap_set_index(__realm, &__t, &__i, __next)?; }} }}\n"
                    ))
                }
                JsAssignTarget::Index { object, index } => {
                    let obj_read = emit_scope_read(chain, object)?;
                    let idx_code = emit_heap_expr(index, chain)?;
                    match assign_op_sym(*op) {
                        None => Ok(format!(
                            "{pad}{{ let __t = {obj_read}; let __i = {idx_code}; let __v = {val_code}; __ping_heap_set_index(__realm, &__t, &__i, __v)?; }}\n"
                        )),
                        Some(sym) => Ok(format!(
                            "{pad}{{ let __t = {obj_read}; let __i = {idx_code}; let __cur = __ping_heap_get_index(__realm, &__t, &__i)?; let __rhs = {val_code}; let __next = __ping_heap_binop(__realm, {sym:?}, &__cur, &__rhs)?; __ping_heap_set_index(__realm, &__t, &__i, __next)?; }}\n"
                        )),
                    }
                }
                JsAssignTarget::Chain { root, segments } => {
                    if segments.is_empty() {
                        return Err("PING-E1310: empty assignment chain".to_string());
                    }
                    let root_read = emit_scope_read(chain, root)?;
                    let mut s = format!("{pad}{{ let mut __t = {root_read};\n");
                    for seg in &segments[..segments.len() - 1] {
                        match seg {
                            JsPathSeg::Prop(p) => s.push_str(&format!(
                                "{pad}    __t = __ping_heap_get_prop(__realm, &__t, {p:?})?;\n"
                            )),
                            JsPathSeg::Index(idx) => {
                                let ic = emit_heap_expr(idx, chain)?;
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
                            let ic = emit_heap_expr(idx, chain)?;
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
            let e_code = emit_heap_expr(e, chain)?;
            Ok(format!("{pad}let _ = {e_code};\n"))
        }
        JsStmt::Return(Some(e)) => {
            let e_code = emit_heap_expr(e, chain)?;
            if return_as_opt {
                Ok(format!("{pad}{{ let __rv = {e_code}; return Ok(Some(__rv)); }}\n"))
            } else {
                Ok(format!("{pad}{{ let __rv = {e_code}; return Ok(__rv); }}\n"))
            }
        }
        JsStmt::Return(None) => {
            if return_as_opt {
                Ok(format!(
                    "{pad}return Ok(Some(pingnative_js_runtime::JsValue::Undefined));\n"
                ))
            } else {
                Ok(format!(
                    "{pad}return Ok(pingnative_js_runtime::JsValue::Undefined);\n"
                ))
            }
        }
        JsStmt::If {
            cond,
            then_body,
            else_body,
        } => {
            let c_code = emit_heap_expr(cond, chain)?;
            let mut s = format!("{pad}if ({c_code}).to_boolean() {{\n");
            s.push_str(&emit_heap_block_ctx(then_body, chain, indent + 1, switch_break, return_as_opt)?);
            if else_body.is_empty() {
                s.push_str(&format!("{pad}}}\n"));
            } else {
                s.push_str(&format!("{pad}}} else {{\n"));
                s.push_str(&emit_heap_block_ctx(else_body, chain, indent + 1, switch_break, return_as_opt)?);
                s.push_str(&format!("{pad}}}\n"));
            }
            Ok(s)
        }
        JsStmt::While { cond, body } => {
            let c_code = emit_heap_expr(cond, chain)?;
            let mut s = format!("{pad}{lbl_prefix}while ({c_code}).to_boolean() {{\n");
            s.push_str(&emit_heap_block_ctx(body, chain, indent + 1, None, return_as_opt)?);
            s.push_str(&format!("{pad}}}\n"));
            Ok(s)
        }
        JsStmt::DoWhile { body, cond } => {
            let c_code = emit_heap_expr(cond, chain)?;
            let mut s = format!("{pad}{lbl_prefix}loop {{\n");
            s.push_str(&emit_heap_block_ctx(body, chain, indent + 1, None, return_as_opt)?);
            s.push_str(&format!(
                "{pad}    if !({c_code}).to_boolean() {{ break; }}\n{pad}}}\n"
            ));
            Ok(s)
        }
        JsStmt::For {
            init,
            cond,
            step,
            body,
        } => {
            let mut loop_frame = HeapScopeFrame::new();
            if let Some(i) = init {
                collect_scope_decls_shallow(std::slice::from_ref(i.as_ref()), &mut loop_frame);
            }
            let has_let_init = !loop_frame.slots.is_empty();
            let num_loop_slots = loop_frame.slots.len();
            let mut s = format!("{pad}{{\n");
            let loop_chain = if !has_let_init {
                chain.clone()
            } else {
                s.push_str(&format!(
                    "{pad}    let __loop_parent_scope = __scope;\n{pad}    let __scope = __realm.new_scope(Some(__loop_parent_scope), {num_loop_slots})?;\n"
                ));
                let mut c = chain.clone();
                c.frames.push(loop_frame);
                c
            };
            if let Some(i) = init {
                s.push_str(&emit_heap_stmt(i, &loop_chain, indent + 1)?);
            }
            let c_code = match cond {
                Some(c) => format!("({}).to_boolean()", emit_heap_expr(c, &loop_chain)?),
                None => "true".to_string(),
            };
            s.push_str(&format!("{pad}    let mut __first_iter = true;\n"));
            s.push_str(&format!("{pad}    {lbl_prefix}loop {{\n"));
            if let Some(st) = step {
                s.push_str(&format!(
                    "{pad}        if __first_iter {{ __first_iter = false; }} else {{\n"
                ));
                s.push_str(&emit_heap_stmt(st, &loop_chain, indent + 3)?);
                s.push_str(&format!("{pad}        }}\n"));
            } else {
                s.push_str(&format!("{pad}        __first_iter = false;\n"));
            }
            s.push_str(&format!("{pad}        if !({c_code}) {{ break; }}\n"));
            if has_let_init {
                s.push_str(&format!(
                    "{pad}        {{\n{pad}            let __outer_loop_scope = __scope;\n{pad}            let __scope = __realm.new_scope(Some(__loop_parent_scope), {num_loop_slots})?;\n"
                ));
                for slot_idx in 0..num_loop_slots {
                    s.push_str(&format!(
                        "{pad}            {{ let __lv = __realm.scope_get(__outer_loop_scope, 0, {slot_idx})?; __realm.scope_initialize(__scope, {slot_idx}, __lv)?; }}\n"
                    ));
                }
                s.push_str(&emit_heap_block_ctx(body, &loop_chain, indent + 3, None, return_as_opt)?);
                for slot_idx in 0..num_loop_slots {
                    s.push_str(&format!(
                        "{pad}            {{ let __lv = __realm.scope_get(__scope, 0, {slot_idx})?; __realm.scope_set(__outer_loop_scope, 0, {slot_idx}, __lv)?; }}\n"
                    ));
                }
                s.push_str(&format!("{pad}        }}\n"));
            } else {
                s.push_str(&emit_heap_block_ctx(body, &loop_chain, indent + 2, None, return_as_opt)?);
            }
            s.push_str(&format!("{pad}    }}\n{pad}}}\n"));
            Ok(s)
        }
        JsStmt::ForOf {
            binding,
            iterable,
            body,
        } => {
            let iter_code = emit_heap_expr(iterable, chain)?;
            let mut iter_frame = HeapScopeFrame::new();
            collect_pattern_names(binding, &mut iter_frame);
            collect_scope_decls_shallow(body, &mut iter_frame);
            let mut iter_chain = chain.clone();
            iter_chain.frames.push(iter_frame.clone());
            let mut s = format!(
                "{pad}{{\n{pad}    let __iterable_v = {iter_code};\n{pad}    let __iter_id = __ping_heap_open_iter(__realm, &__iterable_v)?;\n{pad}    {lbl_prefix}loop {{\n{pad}        let (__iter_item, __iter_done) = __ping_heap_iter_next_val(__realm, __iter_id)?;\n{pad}        if __iter_done {{ break; }}\n{pad}        let __scope = __realm.new_scope(Some(__scope), {})?;\n",
                iter_frame.slots.len()
            );
            for (fname, fid) in &iter_frame.fn_decls {
                let slot = iter_frame.slots[fname];
                s.push_str(&format!(
                    "{pad}        {{ let __fv = __ping_heap_new_fn_obj(__realm, {fid}, Some(__scope))?; __realm.scope_initialize(__scope, {slot}, __fv)?; }}\n"
                ));
            }
            s.push_str(&emit_heap_bind_pattern(
                binding,
                "__iter_item",
                &iter_chain,
                true,
                &format!("{pad}        "),
            )?);
            for st in body {
                s.push_str(&emit_heap_stmt_ctx(st, &iter_chain, indent + 2, None, None, return_as_opt)?);
            }
            s.push_str(&format!("{pad}    }}\n{pad}}}\n"));
            Ok(s)
        }
        JsStmt::ForIn {
            binding,
            obj,
            body,
        } => {
            let obj_code = emit_heap_expr(obj, chain)?;
            let mut iter_frame = HeapScopeFrame::new();
            collect_pattern_names(binding, &mut iter_frame);
            collect_scope_decls_shallow(body, &mut iter_frame);
            let mut iter_chain = chain.clone();
            iter_chain.frames.push(iter_frame.clone());
            let mut s = format!(
                "{pad}{{\n{pad}    let __for_in_obj = {obj_code};\n{pad}    let __for_in_keys = __ping_heap_for_in_keys(__realm, &__for_in_obj)?;\n{pad}    {lbl_prefix}for __for_in_item in __for_in_keys {{\n{pad}        let __scope = __realm.new_scope(Some(__scope), {})?;\n",
                iter_frame.slots.len()
            );
            for (fname, fid) in &iter_frame.fn_decls {
                let slot = iter_frame.slots[fname];
                s.push_str(&format!(
                    "{pad}        {{ let __fv = __ping_heap_new_fn_obj(__realm, {fid}, Some(__scope))?; __realm.scope_initialize(__scope, {slot}, __fv)?; }}\n"
                ));
            }
            s.push_str(&emit_heap_bind_pattern(
                binding,
                "__for_in_item",
                &iter_chain,
                true,
                &format!("{pad}        "),
            )?);
            for st in body {
                s.push_str(&emit_heap_stmt_ctx(st, &iter_chain, indent + 2, None, None, return_as_opt)?);
            }
            s.push_str(&format!("{pad}    }}\n{pad}}}\n"));
            Ok(s)
        }
        JsStmt::Switch { discriminant, cases } => {
            let disc_code = emit_heap_expr(discriminant, chain)?;
            let mut s = format!(
                "{pad}{{\n{pad}    let __sw_disc = {disc_code};\n{pad}    let mut __sw_idx: Option<usize> = None;\n{pad}    let mut __sw_def: Option<usize> = None;\n"
            );
            for (idx, (case_opt, _)) in cases.iter().enumerate() {
                match case_opt {
                    Some(ce) => {
                        let ce_code = emit_heap_expr(ce, chain)?;
                        s.push_str(&format!(
                            "{pad}    if __sw_idx.is_none() {{ let __cv = {ce_code}; if pingnative_js_runtime::equality::strict_equals(&__sw_disc, &__cv) {{ __sw_idx = Some({idx}); }} }}\n"
                        ));
                    }
                    None => {
                        s.push_str(&format!("{pad}    if __sw_def.is_none() {{ __sw_def = Some({idx}); }}\n"));
                    }
                }
            }
            s.push_str(&format!(
                "{pad}    if __sw_idx.is_none() {{ __sw_idx = __sw_def; }}\n{pad}    {lbl_prefix}'__sw_blk: {{\n{pad}        let mut __sw_fall = false;\n"
            ));
            for (idx, (_, stmts)) in cases.iter().enumerate() {
                s.push_str(&format!(
                    "{pad}        if __sw_fall || __sw_idx == Some({idx}) {{\n{pad}            __sw_fall = true;\n"
                ));
                for st in stmts {
                    s.push_str(&emit_heap_stmt_ctx(st, chain, indent + 3, None, Some("'__sw_blk"), return_as_opt)?);
                }
                s.push_str(&format!("{pad}        }}\n"));
            }
            s.push_str(&format!("{pad}    }}\n{pad}}}\n"));
            Ok(s)
        }
        JsStmt::Block(body) => emit_heap_block_ctx(body, chain, indent, switch_break, return_as_opt),
        JsStmt::Break(None) => {
            if let Some(sw) = switch_break {
                Ok(format!("{pad}break {sw};\n"))
            } else {
                Ok(format!("{pad}break;\n"))
            }
        }
        JsStmt::Break(Some(lbl)) => Ok(format!("{pad}break '__lbl_{lbl};\n")),
        JsStmt::Continue(None) => Ok(format!("{pad}continue;\n")),
        JsStmt::Continue(Some(lbl)) => Ok(format!("{pad}continue '__lbl_{lbl};\n")),
        JsStmt::Throw(e) => {
            let e_code = emit_heap_expr(e, chain)?;
            Ok(format!(
                "{pad}{{ let __tv = {e_code}; return Err(pingnative_js_runtime::Abrupt::Throw(__tv)); }}\n"
            ))
        }
        JsStmt::TryCatch {
            try_body,
            catch_var,
            catch_body,
            finally_body,
        } => {
            let mut s = format!("{pad}{{\n");
            s.push_str(&format!(
                "{pad}    let mut __try_out: pingnative_js_runtime::JsResult<Option<pingnative_js_runtime::JsValue>> = (|| -> pingnative_js_runtime::JsResult<Option<pingnative_js_runtime::JsValue>> {{\n"
            ));
            s.push_str(&emit_heap_block_ctx(try_body, chain, indent + 2, None, true)?);
            s.push_str(&format!("{pad}        Ok(None)\n{pad}    }})();\n"));
            if catch_var.is_some() || !catch_body.is_empty() {
                s.push_str(&format!(
                    "{pad}    __try_out = match __try_out {{\n{pad}        Err(pingnative_js_runtime::Abrupt::Throw(__caught)) => {{\n{pad}            (|| -> pingnative_js_runtime::JsResult<Option<pingnative_js_runtime::JsValue>> {{\n"
                ));
                if let Some(cv) = catch_var {
                    let mut catch_frame = HeapScopeFrame::new();
                    catch_frame.alloc_slot(cv);
                    let mut catch_chain = chain.clone();
                    catch_chain.frames.push(catch_frame);
                    s.push_str(&format!(
                        "{pad}                let __scope = __realm.new_scope(Some(__scope), 1)?;\n{pad}                __realm.scope_initialize(__scope, 0, __caught)?;\n"
                    ));
                    s.push_str(&emit_heap_block_ctx(catch_body, &catch_chain, indent + 4, None, true)?);
                } else {
                    s.push_str(&emit_heap_block_ctx(catch_body, chain, indent + 4, None, true)?);
                }
                s.push_str(&format!(
                    "{pad}                Ok(None)\n{pad}            }})()\n{pad}        }}\n{pad}        __other => __other,\n{pad}    }};\n"
                ));
            }
            if !finally_body.is_empty() {
                s.push_str(&format!(
                    "{pad}    let __fin_out: pingnative_js_runtime::JsResult<Option<pingnative_js_runtime::JsValue>> = (|| -> pingnative_js_runtime::JsResult<Option<pingnative_js_runtime::JsValue>> {{\n"
                ));
                s.push_str(&emit_heap_block_ctx(finally_body, chain, indent + 2, None, true)?);
                s.push_str(&format!("{pad}        Ok(None)\n{pad}    }})();\n"));
                let ret_ok = if return_as_opt { "return Ok(Some(__rv))" } else { "return Ok(__rv)" };
                s.push_str(&format!(
                    "{pad}    match __fin_out {{\n{pad}        Ok(Some(__rv)) => {ret_ok},\n{pad}        Err(__fe) => return Err(__fe),\n{pad}        Ok(None) => {{}}\n{pad}    }}\n"
                ));
            }
            let ret_ok = if return_as_opt { "return Ok(Some(__rv))" } else { "return Ok(__rv)" };
            s.push_str(&format!(
                "{pad}    match __try_out {{\n{pad}        Ok(Some(__rv)) => {ret_ok},\n{pad}        Err(__te) => return Err(__te),\n{pad}        Ok(None) => {{}}\n{pad}    }}\n{pad}}}\n"
            ));
            Ok(s)
        }
    }
}

fn emit_heap_expr(expr: &JsExpr, chain: &HeapScopeChain) -> Result<String, String> {
    match expr {
        JsExpr::Undefined => Ok("pingnative_js_runtime::JsValue::Undefined".to_string()),
        JsExpr::Lit(v) => emit_heap_state_lit(v),
        JsExpr::BigInt(raw) => {
            if let Some(val) = raw
                .strip_prefix("0x")
                .and_then(|h| i64::from_str_radix(h, 16).ok())
                .or_else(|| raw.parse::<i64>().ok())
            {
                Ok(format!(
                    "pingnative_js_runtime::JsValue::BigInt(pingnative_js_runtime::JsBigInt::from_i64({val}_i64))"
                ))
            } else {
                Ok(format!(
                    "pingnative_js_runtime::JsValue::BigInt(pingnative_js_runtime::JsBigInt::from_js_str({raw:?}).ok_or_else(|| __ping_err(\"PING-E1310: SyntaxError: Invalid BigInt literal\"))?)"
                ))
            }
        }
        JsExpr::Var(name) => emit_scope_read(chain, name),
        JsExpr::FnRef(fid) => {
            if let Some((depth, slot)) = chain.resolve_hoisted_fn(*fid) {
                Ok(format!("__realm.scope_get(__scope, {depth}, {slot})?"))
            } else {
                Ok(format!(
                    "__ping_heap_new_fn_obj(__realm, {fid}, Some(__scope))?"
                ))
            }
        }
        JsExpr::UnaryNot(e) => {
            let inner = emit_heap_expr(e, chain)?;
            Ok(format!(
                "pingnative_js_runtime::JsValue::Bool(!({inner}).to_boolean())"
            ))
        }
        JsExpr::UnaryNeg(e) => {
            let inner = emit_heap_expr(e, chain)?;
            Ok(format!(
                "{{ let __u = {inner}; match __u {{ pingnative_js_runtime::JsValue::BigInt(n) => pingnative_js_runtime::JsValue::BigInt(n.neg()), ref __o => pingnative_js_runtime::JsValue::Number(-__ping_heap_to_number_realm(__realm, __o)?) }} }}"
            ))
        }
        JsExpr::UnaryPlus(e) => {
            let inner = emit_heap_expr(e, chain)?;
            Ok(format!(
                "{{ let __u = {inner}; pingnative_js_runtime::JsValue::Number(__ping_heap_to_number_realm(__realm, &__u)?) }}"
            ))
        }
        JsExpr::UnaryTypeof(e) => {
            let inner = emit_heap_expr(e, chain)?;
            Ok(format!(
                "{{ let __v = {inner}; pingnative_js_runtime::JsValue::string(__ping_heap_typeof(__realm, &__v)?) }}"
            ))
        }
        JsExpr::UnaryDelete(e) => match e.as_ref() {
            JsExpr::Prop { target, prop } => {
                let t = emit_heap_expr(target, chain)?;
                Ok(format!(
                    "{{ let __t = {t}; __ping_heap_delete_prop(__realm, &__t, &pingnative_js_runtime::property::PropKey::named({prop:?}))? }}"
                ))
            }
            JsExpr::Index { target, index } => {
                let t = emit_heap_expr(target, chain)?;
                let i = emit_heap_expr(index, chain)?;
                Ok(format!(
                    "{{ let __t = {t}; let __i = {i}; let __pk = __ping_heap_to_prop_key(&__i)?; __ping_heap_delete_prop(__realm, &__t, &__pk)? }}"
                ))
            }
            _ => {
                let inner = emit_heap_expr(e, chain)?;
                Ok(format!(
                    "{{ let _ = {inner}; pingnative_js_runtime::JsValue::Bool(true) }}"
                ))
            }
        },
        JsExpr::UnaryBitNot(e) => {
            let inner = emit_heap_expr(e, chain)?;
            Ok(format!(
                "{{ let __u = {inner}; pingnative_js_runtime::JsValue::Number((!pingnative_js_runtime::number::to_int32(__ping_heap_to_number_realm(__realm, &__u)?)) as f64) }}"
            ))
        }
        JsExpr::Binary { op, left, right } => match op {
            JsBinOp::And => {
                let l = emit_heap_expr(left, chain)?;
                let r = emit_heap_expr(right, chain)?;
                Ok(format!(
                    "{{ let __l = {l}; if __l.to_boolean() {{ {r} }} else {{ __l }} }}"
                ))
            }
            JsBinOp::Or => {
                let l = emit_heap_expr(left, chain)?;
                let r = emit_heap_expr(right, chain)?;
                Ok(format!(
                    "{{ let __l = {l}; if __l.to_boolean() {{ __l }} else {{ {r} }} }}"
                ))
            }
            JsBinOp::Nullish => {
                let l = emit_heap_expr(left, chain)?;
                let r = emit_heap_expr(right, chain)?;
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
                        if let JsExpr::Var(cls_name) = right.as_ref() {
                            if chain.classes.contains_key(cls_name) {
                                let l = emit_heap_expr(left, chain)?;
                                let needle = format!("|{cls_name}|");
                                return Ok(format!(
                                    "{{ let __l = {l}; pingnative_js_runtime::JsValue::Bool(match __l {{ pingnative_js_runtime::JsValue::Object(__id) => matches!(__realm.get(__id, &pingnative_js_runtime::property::PropKey::named(\"__pn_class_chain\")), Ok(pingnative_js_runtime::JsValue::String(__s)) if __s.to_string_lossy().contains({needle:?})), _ => false }}) }}"
                                ));
                            }
                        }
                        return Err(
                            "PING-E1310: `instanceof` requires a known class or constructor in heap mode"
                                .to_string(),
                        );
                    }
                    JsBinOp::And | JsBinOp::Or | JsBinOp::Nullish => unreachable!(),
                };
                let l = emit_heap_expr(left, chain)?;
                let r = emit_heap_expr(right, chain)?;
                Ok(format!(
                    "{{ let __l = {l}; let __r = {r}; __ping_heap_binop(__realm, {sym:?}, &__l, &__r)? }}"
                ))
            }
        },
        JsExpr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            let c = emit_heap_expr(cond, chain)?;
            let t = emit_heap_expr(then_expr, chain)?;
            let f = emit_heap_expr(else_expr, chain)?;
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
                        let ec = emit_heap_expr(e, chain)?;
                        s.push_str(&format!(
                            "__t = __t.concat(&__ping_heap_to_string(&({ec}))?); "
                        ));
                    }
                }
            }
            s.push_str("pingnative_js_runtime::JsValue::String(__t) }");
            Ok(s)
        }
        JsExpr::Object(entries) => {
            let mut s = String::from("{ let __obj = __realm.new_object()?; ");
            for entry in entries {
                match entry {
                    JsObjItem::Prop { key, val } => {
                        let vc = emit_heap_expr(val, chain)?;
                        s.push_str(&format!(
                            "let __v = {vc}; __realm.set(__obj, pingnative_js_runtime::property::PropKey::named({key:?}), __v)?; "
                        ));
                    }
                    JsObjItem::Computed { key, val } => {
                        let kc = emit_heap_expr(key, chain)?;
                        let vc = emit_heap_expr(val, chain)?;
                        s.push_str(&format!(
                            "let __k = {kc}; let __pk = __ping_heap_to_prop_key(&__k)?; let __v = {vc}; __realm.set(__obj, __pk, __v)?; "
                        ));
                    }
                    JsObjItem::Spread(expr) => {
                        let sc = emit_heap_expr(expr, chain)?;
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
            let mut s = String::from("{ let __arr = __realm.new_array()?; let mut __idx: u32 = 0; ");
            for item in items {
                match item {
                    JsArrayItem::Val(e) => {
                        let vc = emit_heap_expr(e, chain)?;
                        s.push_str(&format!(
                            "let __v = {vc}; __realm.set(__arr, pingnative_js_runtime::property::PropKey::Index(__idx), __v)?; __idx += 1; "
                        ));
                    }
                    JsArrayItem::Hole => {
                        s.push_str("__idx += 1; ");
                    }
                    JsArrayItem::Spread(e) => {
                        let sc = emit_heap_expr(e, chain)?;
                        s.push_str(&format!(
                            "let __src = {sc}; __ping_heap_spread_arr(__realm, __arr, &mut __idx, &__src)?; "
                        ));
                    }
                }
            }
            s.push_str("__realm.array_set_length_u32(__arr, __idx)?; pingnative_js_runtime::JsValue::Object(__arr) }");
            Ok(s)
        }
        JsExpr::Prop { target, prop } => {
            if let JsExpr::Var(obj) = target.as_ref() {
                if obj == "super" {
                    let mut cur_cls = chain.super_class.as_deref();
                    while let Some(cname) = cur_cls {
                        if let Some(cdef) = chain.classes.get(cname) {
                            if let Some(&gid) = cdef.getters.get(prop) {
                                let this_read = emit_scope_read(chain, "this")?;
                                return Ok(format!(
                                    "{{ let __tv = {this_read}; __ping_js_heap_fn_{gid}(__realm, None, &__tv, &[])? }}"
                                ));
                            }
                            if let Some(&mid) = cdef.methods.get(prop) {
                                return Ok(format!("__ping_heap_new_fn_obj(__realm, {mid}, None)?"));
                            }
                            cur_cls = cdef.parent.as_deref();
                        } else {
                            break;
                        }
                    }
                    return Ok("pingnative_js_runtime::JsValue::Undefined".to_string());
                }
                if chain.resolve_var(obj).is_none() {
                    match (obj.as_str(), prop.as_str()) {
                        ("Symbol", "toPrimitive") => {
                            return Ok("pingnative_js_runtime::JsValue::Symbol(__realm.intrinsics().to_primitive_symbol)".to_string());
                        }
                        ("Number", "MAX_SAFE_INTEGER") => {
                            return Ok("pingnative_js_runtime::JsValue::Number(9007199254740991.0_f64)".to_string());
                        }
                        ("Number", "MIN_SAFE_INTEGER") => {
                            return Ok("pingnative_js_runtime::JsValue::Number(-9007199254740991.0_f64)".to_string());
                        }
                        ("Number", "MAX_VALUE") => {
                            return Ok("pingnative_js_runtime::JsValue::Number(f64::MAX)".to_string());
                        }
                        ("Number", "MIN_VALUE") => {
                            return Ok("pingnative_js_runtime::JsValue::Number(5e-324_f64)".to_string());
                        }
                        ("Number", "NaN") => {
                            return Ok("pingnative_js_runtime::JsValue::Number(f64::NAN)".to_string());
                        }
                        ("Number", "POSITIVE_INFINITY") => {
                            return Ok("pingnative_js_runtime::JsValue::Number(f64::INFINITY)".to_string());
                        }
                        ("Number", "NEGATIVE_INFINITY") => {
                            return Ok("pingnative_js_runtime::JsValue::Number(f64::NEG_INFINITY)".to_string());
                        }
                        ("Math", "PI") => {
                            return Ok("pingnative_js_runtime::JsValue::Number(std::f64::consts::PI)".to_string());
                        }
                        ("Math", "E") => {
                            return Ok("pingnative_js_runtime::JsValue::Number(std::f64::consts::E)".to_string());
                        }
                        _ => {}
                    }
                }
            }
            let t = emit_heap_expr(target, chain)?;
            Ok(format!(
                "{{ let __t = {t}; __ping_heap_get_prop(__realm, &__t, {prop:?})? }}"
            ))
        }
        JsExpr::Index { target, index } => {
            let t = emit_heap_expr(target, chain)?;
            let i = emit_heap_expr(index, chain)?;
            Ok(format!(
                "{{ let __t = {t}; let __i = {i}; __ping_heap_get_index(__realm, &__t, &__i)? }}"
            ))
        }
        JsExpr::OptionalProp { target, prop } => {
            let t = emit_heap_expr(target, chain)?;
            Ok(format!(
                "{{ let __t = {t}; if matches!(__t, pingnative_js_runtime::JsValue::Undefined | pingnative_js_runtime::JsValue::Null) {{ pingnative_js_runtime::JsValue::Undefined }} else {{ __ping_heap_get_prop(__realm, &__t, {prop:?})? }} }}"
            ))
        }
        JsExpr::OptionalIndex { target, index } => {
            let t = emit_heap_expr(target, chain)?;
            let i = emit_heap_expr(index, chain)?;
            Ok(format!(
                "{{ let __t = {t}; if matches!(__t, pingnative_js_runtime::JsValue::Undefined | pingnative_js_runtime::JsValue::Null) {{ pingnative_js_runtime::JsValue::Undefined }} else {{ let __i = {i}; __ping_heap_get_index(__realm, &__t, &__i)? }} }}"
            ))
        }
        JsExpr::OptionalChain { root, steps } => {
            let root_code = emit_heap_expr(root, chain)?;
            let mut s = format!(
                "{{ let mut __cur = {root_code}; let mut __recv = pingnative_js_runtime::JsValue::Undefined; '__opt_chain: {{ "
            );
            for st in steps {
                match st {
                    JsOptStep::Prop { prop, optional } => {
                        if *optional {
                            s.push_str("if matches!(__cur, pingnative_js_runtime::JsValue::Undefined | pingnative_js_runtime::JsValue::Null) { __cur = pingnative_js_runtime::JsValue::Undefined; break '__opt_chain; } ");
                        }
                        s.push_str(&format!(
                            "__recv = __cur; __cur = __ping_heap_get_prop(__realm, &__recv, {prop:?})?; "
                        ));
                    }
                    JsOptStep::Index { index, optional } => {
                        if *optional {
                            s.push_str("if matches!(__cur, pingnative_js_runtime::JsValue::Undefined | pingnative_js_runtime::JsValue::Null) { __cur = pingnative_js_runtime::JsValue::Undefined; break '__opt_chain; } ");
                        }
                        let idx_code = emit_heap_expr(index, chain)?;
                        s.push_str(&format!(
                            "let __idx = {idx_code}; __recv = __cur; __cur = __ping_heap_get_index(__realm, &__recv, &__idx)?; "
                        ));
                    }
                    JsOptStep::Call { args, optional } => {
                        if *optional {
                            s.push_str("if matches!(__cur, pingnative_js_runtime::JsValue::Undefined | pingnative_js_runtime::JsValue::Null) { __cur = pingnative_js_runtime::JsValue::Undefined; break '__opt_chain; } ");
                        }
                        let mut anames = Vec::with_capacity(args.len());
                        for (i, a) in args.iter().enumerate() {
                            let ac = emit_heap_expr(a, chain)?;
                            s.push_str(&format!("let __oa{i} = {ac}; "));
                            anames.push(format!("__oa{i}"));
                        }
                        s.push_str(&format!(
                            "__cur = __realm.call(&__cur, __recv, &[{}])?; __recv = pingnative_js_runtime::JsValue::Undefined; ",
                            anames.join(", ")
                        ));
                    }
                }
            }
            s.push_str("} __cur }");
            Ok(s)
        }
        JsExpr::Call { callee, args } => emit_heap_call(callee, args, chain),
        JsExpr::PostfixUpdate { var, inc } => {
            let delta = if *inc { 1.0_f64 } else { -1.0_f64 };
            let r = emit_scope_read(chain, var)?;
            let w = emit_scope_write(chain, var, &format!("pingnative_js_runtime::JsValue::Number(__num + {delta:?}_f64)"))?;
            Ok(format!(
                "{{ let __old = {r}; let __num = __ping_heap_to_number(&__old)?; {w} pingnative_js_runtime::JsValue::Number(__num) }}"
            ))
        }
        JsExpr::Assign { target, op, value } => {
            let v = emit_heap_expr(value, chain)?;
            match target.as_ref() {
                JsExpr::Var(name)
                    if matches!(
                        op,
                        JsAssignOp::NullishAssign | JsAssignOp::OrAssign | JsAssignOp::AndAssign
                    ) =>
                {
                    let r = emit_scope_read(chain, name)?;
                    let w = emit_scope_write(chain, name, "__next.clone()")?;
                    let cond = match op {
                        JsAssignOp::NullishAssign => {
                            "matches!(__cur, pingnative_js_runtime::JsValue::Undefined | pingnative_js_runtime::JsValue::Null)"
                        }
                        JsAssignOp::OrAssign => "!__cur.to_boolean()",
                        JsAssignOp::AndAssign => "__cur.to_boolean()",
                        _ => unreachable!(),
                    };
                    Ok(format!(
                        "{{ let __cur = {r}; if {cond} {{ let __next = {v}; {w} __next }} else {{ __cur }} }}"
                    ))
                }
                JsExpr::Var(name) => match assign_op_sym(*op) {
                    None => {
                        let w = emit_scope_write(chain, name, "__v.clone()")?;
                        Ok(format!("{{ let __v = {v}; {w} __v }}"))
                    }
                    Some(sym) => {
                        let r = emit_scope_read(chain, name)?;
                        let w = emit_scope_write(chain, name, "__next.clone()")?;
                        Ok(format!(
                            "{{ let __cur = {r}; let __rhs = {v}; let __next = __ping_heap_binop(__realm, {sym:?}, &__cur, &__rhs)?; {w} __next }}"
                        ))
                    }
                },
                JsExpr::Prop { target: obj, prop }
                    if matches!(
                        op,
                        JsAssignOp::NullishAssign | JsAssignOp::OrAssign | JsAssignOp::AndAssign
                    ) =>
                {
                    let oc = emit_heap_expr(obj, chain)?;
                    let cond = match op {
                        JsAssignOp::NullishAssign => {
                            "matches!(__cur, pingnative_js_runtime::JsValue::Undefined | pingnative_js_runtime::JsValue::Null)"
                        }
                        JsAssignOp::OrAssign => "!__cur.to_boolean()",
                        JsAssignOp::AndAssign => "__cur.to_boolean()",
                        _ => unreachable!(),
                    };
                    Ok(format!(
                        "{{ let __t = {oc}; let __cur = __ping_heap_get_prop(__realm, &__t, {prop:?})?; if {cond} {{ let __next = {v}; __ping_heap_set_prop(__realm, &__t, {prop:?}, __next)? }} else {{ __cur }} }}"
                    ))
                }
                JsExpr::Prop { target: obj, prop } => {
                    let oc = emit_heap_expr(obj, chain)?;
                    match assign_op_sym(*op) {
                        None => Ok(format!(
                            "{{ let __t = {oc}; let __v = {v}; __ping_heap_set_prop(__realm, &__t, {prop:?}, __v)? }}"
                        )),
                        Some(sym) => Ok(format!(
                            "{{ let __t = {oc}; let __cur = __ping_heap_get_prop(__realm, &__t, {prop:?})?; let __rhs = {v}; let __next = __ping_heap_binop(__realm, {sym:?}, &__cur, &__rhs)?; __ping_heap_set_prop(__realm, &__t, {prop:?}, __next)? }}"
                        )),
                    }
                }
                JsExpr::Index { target: obj, index }
                    if matches!(
                        op,
                        JsAssignOp::NullishAssign | JsAssignOp::OrAssign | JsAssignOp::AndAssign
                    ) =>
                {
                    let oc = emit_heap_expr(obj, chain)?;
                    let ic = emit_heap_expr(index, chain)?;
                    let cond = match op {
                        JsAssignOp::NullishAssign => {
                            "matches!(__cur, pingnative_js_runtime::JsValue::Undefined | pingnative_js_runtime::JsValue::Null)"
                        }
                        JsAssignOp::OrAssign => "!__cur.to_boolean()",
                        JsAssignOp::AndAssign => "__cur.to_boolean()",
                        _ => unreachable!(),
                    };
                    Ok(format!(
                        "{{ let __t = {oc}; let __i = {ic}; let __cur = __ping_heap_get_index(__realm, &__t, &__i)?; if {cond} {{ let __next = {v}; __ping_heap_set_index(__realm, &__t, &__i, __next)? }} else {{ __cur }} }}"
                    ))
                }
                JsExpr::Index { target: obj, index } => {
                    let oc = emit_heap_expr(obj, chain)?;
                    let ic = emit_heap_expr(index, chain)?;
                    match assign_op_sym(*op) {
                        None => Ok(format!(
                            "{{ let __t = {oc}; let __i = {ic}; let __v = {v}; __ping_heap_set_index(__realm, &__t, &__i, __v)? }}"
                        )),
                        Some(sym) => Ok(format!(
                            "{{ let __t = {oc}; let __i = {ic}; let __cur = __ping_heap_get_index(__realm, &__t, &__i)?; let __rhs = {v}; let __next = __ping_heap_binop(__realm, {sym:?}, &__cur, &__rhs)?; __ping_heap_set_index(__realm, &__t, &__i, __next)? }}"
                        )),
                    }
                }
                _ => Err("PING-E1310: invalid assignment target in heap M5.3".to_string()),
            }
        }
        JsExpr::Seq(items) => {
            if items.is_empty() {
                Ok("pingnative_js_runtime::JsValue::Undefined".to_string())
            } else {
                let mut s = String::from("{ ");
                for (i, item) in items.iter().enumerate() {
                    let c = emit_heap_expr(item, chain)?;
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
        JsExpr::New { class_name, args } => {
            let arg0 = match args.first() {
                Some(a) => emit_heap_expr(a, chain)?,
                None => "pingnative_js_runtime::JsValue::Undefined".to_string(),
            };
            match class_name.as_str() {
                "Error" | "TypeError" | "RangeError" | "ReferenceError" | "SyntaxError" => {
                    let kind_expr = match class_name.as_str() {
                        "TypeError" => "pingnative_js_runtime::ErrorKind::TypeError",
                        "RangeError" => "pingnative_js_runtime::ErrorKind::RangeError",
                        "ReferenceError" => "pingnative_js_runtime::ErrorKind::ReferenceError",
                        "SyntaxError" => "pingnative_js_runtime::ErrorKind::SyntaxError",
                        _ => "pingnative_js_runtime::ErrorKind::Error",
                    };
                    Ok(format!(
                        "{{ let __a0 = {arg0}; let __msg = match __a0 {{ pingnative_js_runtime::JsValue::Undefined => String::new(), ref __v => __ping_heap_to_string(__v)?.to_string_lossy() }}; match __realm.throw_error({kind_expr}, &__msg) {{ pingnative_js_runtime::Abrupt::Throw(__eo) => __eo, _ => pingnative_js_runtime::JsValue::Undefined }} }}"
                    ))
                }
                "Array" => {
                    if args.is_empty() {
                        Ok("pingnative_js_runtime::JsValue::Object(__realm.new_array()?)".to_string())
                    } else if args.len() == 1 {
                        Ok(format!(
                            "{{ let __a0 = {arg0}; match __a0 {{ \
                                pingnative_js_runtime::JsValue::Number(__n) => {{ \
                                    if !__n.is_finite() || __n < 0.0 || __n.fract() != 0.0 || __n > (u32::MAX as f64) {{ \
                                        return Err(__realm.throw_range_error(\"Invalid array length\")); \
                                    }} \
                                    let __arr = __realm.new_array()?; \
                                    __realm.array_set_length_u32(__arr, __n as u32)?; \
                                    pingnative_js_runtime::JsValue::Object(__arr) \
                                }} \
                                __other => pingnative_js_runtime::JsValue::Object(__realm.new_array_from(vec![__other])?), \
                            }} }}"
                        ))
                    } else {
                        let arg_codes: Vec<String> = args
                            .iter()
                            .map(|a| emit_heap_expr(a, chain))
                            .collect::<Result<_, _>>()?;
                        Ok(format!(
                            "pingnative_js_runtime::JsValue::Object(__realm.new_array_from(vec![{}])?)",
                            arg_codes.join(", ")
                        ))
                    }
                }
                "Map" => {
                    if args.is_empty() {
                        Ok("pingnative_js_runtime::JsValue::Object(__realm.new_map()?)".to_string())
                    } else {
                        Ok(format!(
                            "{{ let __a0 = {arg0}; pingnative_js_runtime::JsValue::Object(__realm.new_map_from_iterable(&__a0)?) }}"
                        ))
                    }
                }
                "Set" => {
                    if args.is_empty() {
                        Ok("pingnative_js_runtime::JsValue::Object(__realm.new_set()?)".to_string())
                    } else {
                        Ok(format!(
                            "{{ let __a0 = {arg0}; pingnative_js_runtime::JsValue::Object(__realm.new_set_from_iterable(&__a0)?) }}"
                        ))
                    }
                }
                "WeakMap" => {
                    if args.is_empty() {
                        Ok("pingnative_js_runtime::JsValue::Object(__realm.new_weak_map()?)".to_string())
                    } else {
                        Ok(format!(
                            "{{ let __a0 = {arg0}; pingnative_js_runtime::JsValue::Object(__realm.new_weak_map_from_iterable(&__a0)?) }}"
                        ))
                    }
                }
                "WeakSet" => {
                    if args.is_empty() {
                        Ok("pingnative_js_runtime::JsValue::Object(__realm.new_weak_set()?)".to_string())
                    } else {
                        Ok(format!(
                            "{{ let __a0 = {arg0}; pingnative_js_runtime::JsValue::Object(__realm.new_weak_set_from_iterable(&__a0)?) }}"
                        ))
                    }
                }
                "Proxy" => {
                    let arg1 = match args.get(1) {
                        Some(a) => emit_heap_expr(a, chain)?,
                        None => "pingnative_js_runtime::JsValue::Undefined".to_string(),
                    };
                    Ok(format!(
                        "{{ let __t = {arg0}; let __h = {arg1}; match (__t, __h) {{ (pingnative_js_runtime::JsValue::Object(__tid), pingnative_js_runtime::JsValue::Object(__hid)) => pingnative_js_runtime::JsValue::Object(__realm.new_proxy(__tid, __hid)?), _ => return Err(__realm.throw_type_error(\"Cannot create proxy with a non-object as target or handler\")) }} }}"
                    ))
                }
                "Date" => {
                    if args.is_empty() {
                        Ok("{{ let __ms = pingnative_runtime::web_apis::js_date_now_ms() as f64; let __d = __realm.new_object()?; __realm.set(__d, pingnative_js_runtime::property::PropKey::named(\"__date_ms\"), pingnative_js_runtime::JsValue::Number(__ms))?; pingnative_js_runtime::JsValue::Object(__d) }}".to_string())
                    } else {
                        Ok(format!(
                            "{{ let __a0 = {arg0}; let __ms = match __a0 {{ \
                                pingnative_js_runtime::JsValue::Number(n) => n, \
                                pingnative_js_runtime::JsValue::String(s) => pingnative_runtime::web_apis::js_date_parse_ms(&s.to_string_lossy()).map(|v| v as f64).unwrap_or(f64::NAN), \
                                _ => f64::NAN, \
                            }}; let __d = __realm.new_object()?; __realm.set(__d, pingnative_js_runtime::property::PropKey::named(\"__date_ms\"), pingnative_js_runtime::JsValue::Number(__ms))?; pingnative_js_runtime::JsValue::Object(__d) }}"
                        ))
                    }
                }
                "Uint8Array" => {
                    if args.is_empty() {
                        Ok("pingnative_js_runtime::JsValue::Object(__realm.new_array()?)".to_string())
                    } else {
                        Ok(format!(
                            "{{ let __a0 = {arg0}; let __elems = match __a0 {{ \
                                pingnative_js_runtime::JsValue::Number(n) => vec![pingnative_js_runtime::JsValue::Number(0.0); (n.max(0.0) as usize)], \
                                ref __it => {{ \
                                    let __iter = __ping_heap_open_iter(__realm, __it)?; \
                                    let mut __v = Vec::new(); \
                                    loop {{ \
                                        let (__item, __done) = __realm.iterator_next(__iter)?; \
                                        if __done {{ break; }} \
                                        let __n = __ping_heap_to_number(&__item)?; \
                                        let __b = (pingnative_js_runtime::number::to_int32(__n) as u8) as f64; \
                                        __v.push(pingnative_js_runtime::JsValue::Number(__b)); \
                                    }} \
                                    __v \
                                }} \
                            }}; pingnative_js_runtime::JsValue::Object(__realm.new_array_from(__elems)?) }}"
                        ))
                    }
                }
                other => {
                    if chain.classes.contains_key(other) {
                        let mut ancestors = Vec::new();
                        let mut cur = Some(other.to_string());
                        while let Some(cname) = cur {
                            if let Some(cdef) = chain.classes.get(&cname) {
                                ancestors.push((cname.clone(), cdef.clone()));
                                cur = cdef.parent.clone();
                            } else {
                                break;
                            }
                        }
                        let chain_str = format!(
                            "|{}|",
                            ancestors
                                .iter()
                                .map(|(n, _)| n.as_str())
                                .collect::<Vec<_>>()
                                .join("|")
                        );
                        let mut s = format!(
                            "{{ let __inst = __realm.new_object()?; __realm.define_own_property(__inst, pingnative_js_runtime::property::PropKey::named(\"__pn_class_chain\"), pingnative_js_runtime::property::PropertyDescriptor {{ value: Some(pingnative_js_runtime::JsValue::string({chain_str:?})), writable: Some(false), enumerable: Some(false), configurable: Some(false), get: None, set: None }})?; "
                        );
                        for (_, cdef) in ancestors.iter().rev() {
                            for (mname, mid) in &cdef.methods {
                                s.push_str(&format!(
                                    "let __mf = __ping_heap_new_fn_obj(__realm, {mid}, None)?; __realm.define_own_property(__inst, pingnative_js_runtime::property::PropKey::named({mname:?}), pingnative_js_runtime::property::PropertyDescriptor {{ value: Some(__mf), writable: Some(true), enumerable: Some(false), configurable: Some(true), get: None, set: None }})?; "
                                ));
                            }
                            let mut acc_names: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
                            for k in cdef.getters.keys() {
                                acc_names.insert(k.as_str());
                            }
                            for k in cdef.setters.keys() {
                                acc_names.insert(k.as_str());
                            }
                            for aname in acc_names {
                                let g_code = if let Some(&gid) = cdef.getters.get(aname) {
                                    format!("Some(match __ping_heap_new_fn_obj(__realm, {gid}, None)? {{ pingnative_js_runtime::JsValue::Object(__fid) => __fid, _ => unreachable!() }})")
                                } else {
                                    "None".to_string()
                                };
                                let s_code = if let Some(&sid) = cdef.setters.get(aname) {
                                    format!("Some(match __ping_heap_new_fn_obj(__realm, {sid}, None)? {{ pingnative_js_runtime::JsValue::Object(__fid) => __fid, _ => unreachable!() }})")
                                } else {
                                    "None".to_string()
                                };
                                s.push_str(&format!(
                                    "let __g = {g_code}; let __s = {s_code}; __realm.define_own_property(__inst, pingnative_js_runtime::property::PropKey::named({aname:?}), pingnative_js_runtime::property::PropertyDescriptor {{ value: None, writable: None, enumerable: Some(false), configurable: Some(true), get: Some(__g), set: Some(__s) }})?; "
                                ));
                            }
                        }
                        // Instance field initializers run with `this` bound to the new
                        // object. A dedicated child scope keeps `this` from shadowing
                        // the enclosing function's `this` during emission.
                        let has_fields = ancestors.iter().any(|(_, c)| !c.fields.is_empty());
                        if has_fields {
                            s.push_str("{ let __fscope = __realm.new_scope(Some(__scope), 1)?; __realm.scope_initialize(__fscope, 0, pingnative_js_runtime::JsValue::Object(__inst))?; let __scope = __fscope; ");
                            let mut field_chain = chain.clone();
                            let mut field_frame = HeapScopeFrame::new();
                            field_frame.alloc_slot("this");
                            field_chain.frames.push(field_frame);
                            for (_, cdef) in ancestors.iter().rev() {
                                for (fname, fexpr) in &cdef.fields {
                                    let fc = emit_heap_expr(fexpr, &field_chain)?;
                                    s.push_str(&format!(
                                        "let __fv = {fc}; __ping_heap_set_prop(__realm, &pingnative_js_runtime::JsValue::Object(__inst), {fname:?}, __fv)?; "
                                    ));
                                }
                            }
                            s.push_str("} ");
                        }
                        if let Some(ctor_id) = ancestors.first().and_then(|(_, c)| c.ctor_fn) {
                            let mut arg_names = Vec::with_capacity(args.len());
                            for (i, a) in args.iter().enumerate() {
                                let ac = emit_heap_expr(a, chain)?;
                                s.push_str(&format!("let __ca{i} = {ac}; "));
                                arg_names.push(format!("__ca{i}"));
                            }
                            s.push_str(&format!(
                                "let __this_inst = pingnative_js_runtime::JsValue::Object(__inst); let __cret = __ping_js_heap_fn_{ctor_id}(__realm, None, &__this_inst, &[{}])?; if matches!(__cret, pingnative_js_runtime::JsValue::Object(_)) {{ __cret }} else {{ __this_inst }} }}",
                                arg_names.join(", ")
                            ));
                        } else {
                            s.push_str("pingnative_js_runtime::JsValue::Object(__inst) }");
                        }
                        return Ok(s);
                    }
                    Err(format!(
                        "PING-E1310: `new {other}()` is not yet supported in heap mode"
                    ))
                }
            }
        }
        JsExpr::Regex { pattern, flags } => Ok(format!(
            "{{ let __rx = __realm.new_object()?; __realm.set(__rx, pingnative_js_runtime::property::PropKey::named(\"__rx_pat\"), pingnative_js_runtime::JsValue::string({pattern:?}))?; __realm.set(__rx, pingnative_js_runtime::property::PropKey::named(\"__rx_flags\"), pingnative_js_runtime::JsValue::string({flags:?}))?; pingnative_js_runtime::JsValue::Object(__rx) }}"
        )),
        JsExpr::NewExpr { callee, args } => {
            let callee_code = emit_heap_expr(callee, chain)?;
            let arg_codes: Vec<String> = args
                .iter()
                .map(|a| emit_heap_expr(a, chain))
                .collect::<Result<_, _>>()?;
            let args_vec = if arg_codes.is_empty() {
                "Vec::new()".to_string()
            } else {
                format!("vec![{}]", arg_codes.join(", "))
            };
            Ok(format!(
                "{{ let __callee = {callee_code}; let __args = {args_vec}; let __inst = pingnative_js_runtime::JsValue::Object(__realm.new_object()?); let __ret = __realm.call(&__callee, __inst.clone(), &__args)?; match __ret {{ pingnative_js_runtime::JsValue::Object(_) => __ret, _ => __inst }} }}"
            ))
        }
        JsExpr::UnaryAwait(_)
        | JsExpr::Yield { .. }
        | JsExpr::Spread(_) => Err(format!(
            "PING-E1310: expression `{expr:?}` requires M5.6+ heap integration"
        )),
    }
}

fn emit_heap_call(
    callee: &JsExpr,
    args: &[JsExpr],
    chain: &HeapScopeChain,
) -> Result<String, String> {
    let arg_codes: Vec<String> = args
        .iter()
        .map(|a| emit_heap_expr(a, chain))
        .collect::<Result<_, _>>()?;
    match callee {
        JsExpr::Var(name) if chain.resolve_var(name).is_none() => match name.as_str() {
            "String" => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                Ok(format!(
                    "{{ let __a = {a}; pingnative_js_runtime::JsValue::String(__ping_heap_to_string_realm(__realm, &__a)?) }}"
                ))
            }
            "Number" => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Number(0.0)".to_string());
                Ok(format!(
                    "{{ let __a = {a}; pingnative_js_runtime::JsValue::Number(__ping_heap_to_number_realm(__realm, &__a)?) }}"
                ))
            }
            "Array" => {
                if arg_codes.is_empty() {
                    Ok("pingnative_js_runtime::JsValue::Object(__realm.new_array()?)".to_string())
                } else if arg_codes.len() == 1 {
                    let a0 = &arg_codes[0];
                    Ok(format!(
                        "{{ let __a0 = {a0}; match __a0 {{ \
                            pingnative_js_runtime::JsValue::Number(__n) => {{ \
                                if !__n.is_finite() || __n < 0.0 || __n.fract() != 0.0 || __n > (u32::MAX as f64) {{ \
                                    return Err(__realm.throw_range_error(\"Invalid array length\")); \
                                }} \
                                let __arr = __realm.new_array()?; \
                                __realm.array_set_length_u32(__arr, __n as u32)?; \
                                pingnative_js_runtime::JsValue::Object(__arr) \
                            }} \
                            __other => pingnative_js_runtime::JsValue::Object(__realm.new_array_from(vec![__other])?), \
                        }} }}"
                    ))
                } else {
                    Ok(format!(
                        "pingnative_js_runtime::JsValue::Object(__realm.new_array_from(vec![{}])?)",
                        arg_codes.join(", ")
                    ))
                }
            }
            "Boolean" => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                Ok(format!(
                    "{{ let __a = {a}; pingnative_js_runtime::JsValue::Bool(__a.to_boolean()) }}"
                ))
            }
            "isNaN" => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                Ok(format!(
                    "{{ let __a = {a}; pingnative_js_runtime::JsValue::Bool(__ping_heap_to_number(&__a)?.is_nan()) }}"
                ))
            }
            "Symbol" => {
                if let Some(a) = arg_codes.first() {
                    Ok(format!(
                        "{{ let __a = {a}; let __desc = match __a {{ pingnative_js_runtime::JsValue::Undefined => None, ref __v => Some(__ping_heap_to_string(__v)?) }}; pingnative_js_runtime::JsValue::Symbol(__realm.new_symbol(__desc)) }}"
                    ))
                } else {
                    Ok("pingnative_js_runtime::JsValue::Symbol(__realm.new_symbol(None))".to_string())
                }
            }
            "BigInt" => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                Ok(format!(
                    "{{ let __a = {a}; let __bi = match __a {{ \
                        pingnative_js_runtime::JsValue::BigInt(n) => n, \
                        pingnative_js_runtime::JsValue::Bool(b) => pingnative_js_runtime::JsBigInt::from_i64(if b {{ 1 }} else {{ 0 }}), \
                        pingnative_js_runtime::JsValue::Number(n) => {{ \
                            if !n.is_finite() || n.fract() != 0.0 {{ return Err(__ping_err(\"PING-E1310: RangeError: Cannot convert non-integer Number to BigInt\")); }} \
                            pingnative_js_runtime::JsBigInt::from_i128(n as i128) \
                        }}, \
                        pingnative_js_runtime::JsValue::String(s) => {{ \
                            pingnative_js_runtime::JsBigInt::from_js_str(&s.to_string_lossy()).ok_or_else(|| __ping_err(\"PING-E1310: SyntaxError: Cannot convert string to BigInt\"))? \
                        }}, \
                        _ => return Err(__ping_err(\"PING-E1310: TypeError: Cannot convert value to BigInt\")), \
                    }}; pingnative_js_runtime::JsValue::BigInt(__bi) }}"
                ))
            }
            "super" => {
                if let Some(super_cls) = chain.super_class.as_deref() {
                    let mut cur_cls = Some(super_cls);
                    let mut ctor_id_opt = None;
                    while let Some(cname) = cur_cls {
                        if let Some(cdef) = chain.classes.get(cname) {
                            if let Some(cid) = cdef.ctor_fn {
                                ctor_id_opt = Some(cid);
                                break;
                            }
                            cur_cls = cdef.parent.as_deref();
                        } else {
                            break;
                        }
                    }
                    let this_read = emit_scope_read(chain, "this")?;
                    if let Some(cid) = ctor_id_opt {
                        let mut s = format!("{{ let __tv = {this_read}; ");
                        let mut names = Vec::with_capacity(arg_codes.len());
                        for (i, ac) in arg_codes.iter().enumerate() {
                            s.push_str(&format!("let __sa{i} = {ac}; "));
                            names.push(format!("__sa{i}"));
                        }
                        s.push_str(&format!(
                            "__ping_js_heap_fn_{cid}(__realm, None, &__tv, &[{}])? }}",
                            names.join(", ")
                        ));
                        return Ok(s);
                    }
                    return Ok(this_read);
                }
                Err("PING-E1310: `super()` used outside derived class".to_string())
            }
            _ => Err(format!(
                "PING-E1310: ReferenceError: `{name}` is not defined"
            )),
        },
        JsExpr::Prop { target, prop } => match target.as_ref() {
            JsExpr::Var(obj) if obj == "Object" && prop == "create" && chain.resolve_var(obj).is_none() => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                Ok(format!(
                    "{{ let __p = {a}; let __proto = match __p {{ pingnative_js_runtime::JsValue::Object(__id) => Some(__id), pingnative_js_runtime::JsValue::Null => None, _ => return Err(__ping_err(\"PING-E1310: TypeError: Object prototype may only be an Object or null\")) }}; let __obj = __realm.new_object_with_prototype(__proto)?; pingnative_js_runtime::JsValue::Object(__obj) }}"
                ))
            }
            JsExpr::Var(obj) if obj == "Object" && prop == "is" && chain.resolve_var(obj).is_none() => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                let b = arg_codes
                    .get(1)
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                Ok(format!(
                    "{{ let __a = {a}; let __b = {b}; pingnative_js_runtime::JsValue::Bool(pingnative_js_runtime::equality::same_value(&__a, &__b)) }}"
                ))
            }
            JsExpr::Var(obj)
                if obj == "Object"
                    && (prop == "keys" || prop == "values" || prop == "entries")
                    && chain.resolve_var(obj).is_none() =>
            {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                let mode = prop.as_str();
                Ok(format!(
                    "{{ let __o = {a}; match __o {{ pingnative_js_runtime::JsValue::Object(__id) => {{ let __ks = __realm.enumerable_own_keys(__id)?; let mut __vals = Vec::with_capacity(__ks.len()); for __k in __ks {{ match {mode:?} {{ \"keys\" => __vals.push(__ping_heap_prop_key_to_js(&__k)), \"values\" => __vals.push(__realm.get(__id, &__k)?), _ => {{ let __v = __realm.get(__id, &__k)?; let __pair = __realm.new_array_from(vec![__ping_heap_prop_key_to_js(&__k), __v])?; __vals.push(pingnative_js_runtime::JsValue::Object(__pair)); }} }} }} let __arr = __realm.new_array_from(__vals)?; pingnative_js_runtime::JsValue::Object(__arr) }}, _ => return Err(__ping_err(\"PING-E1310: Object.keys/values/entries on non-object\")) }} }}"
                ))
            }
            JsExpr::Var(obj) if obj == "Object" && prop == "assign" && chain.resolve_var(obj).is_none() => {
                if arg_codes.is_empty() {
                    return Err("PING-E1310: Object.assign() requires a target object".to_string());
                }
                let mut s = format!(
                    "{{ let __dst_v = {}; let __dst = match __dst_v {{ pingnative_js_runtime::JsValue::Object(__id) => __id, _ => return Err(__ping_err(\"PING-E1310: Object.assign target must be object\")) }}; ",
                    arg_codes[0]
                );
                for src_c in &arg_codes[1..] {
                    s.push_str(&format!(
                        "let __src = {src_c}; __ping_heap_spread_obj(__realm, __dst, &__src)?; "
                    ));
                }
                s.push_str("pingnative_js_runtime::JsValue::Object(__dst) }");
                Ok(s)
            }
            JsExpr::Var(obj) if obj == "Array" && prop == "isArray" && chain.resolve_var(obj).is_none() => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                Ok(format!(
                    "{{ let __a = {a}; pingnative_js_runtime::JsValue::Bool(matches!(__a, pingnative_js_runtime::JsValue::Object(__id) if __realm.is_array(__id).unwrap_or(false))) }}"
                ))
            }
            JsExpr::Var(obj) if obj == "Array" && prop == "from" && chain.resolve_var(obj).is_none() => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                Ok(format!(
                    "{{ let __a = {a}; let __iter = __ping_heap_open_iter(__realm, &__a)?; let mut __elems = Vec::new(); loop {{ let (__item, __done) = __realm.iterator_next(__iter)?; if __done {{ break; }} __elems.push(__item); }} pingnative_js_runtime::JsValue::Object(__realm.new_array_from(__elems)?) }}"
                ))
            }
            JsExpr::Var(obj) if obj == "Number" && prop == "isNaN" && chain.resolve_var(obj).is_none() => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                Ok(format!(
                    "{{ let __a = {a}; pingnative_js_runtime::JsValue::Bool(matches!(__a, pingnative_js_runtime::JsValue::Number(n) if n.is_nan())) }}"
                ))
            }
            JsExpr::Var(obj) if obj == "Number" && prop == "isFinite" && chain.resolve_var(obj).is_none() => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                Ok(format!(
                    "{{ let __a = {a}; pingnative_js_runtime::JsValue::Bool(matches!(__a, pingnative_js_runtime::JsValue::Number(n) if n.is_finite())) }}"
                ))
            }
            JsExpr::Var(obj) if obj == "JSON" && prop == "stringify" && chain.resolve_var(obj).is_none() => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                Ok(format!(
                    "{{ let __a = {a}; __ping_heap_json_stringify(__realm, &__a)? }}"
                ))
            }
            JsExpr::Var(obj) if obj == "JSON" && prop == "parse" && chain.resolve_var(obj).is_none() => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                Ok(format!(
                    "{{ let __a = {a}; __ping_heap_json_parse(__realm, &__a)? }}"
                ))
            }
            JsExpr::Var(obj) if obj == "console" && (prop == "log" || prop == "warn" || prop == "error") && chain.resolve_var(obj).is_none() => {
                let mut s = String::from("{ ");
                let mut names = Vec::with_capacity(arg_codes.len());
                for (idx, ac) in arg_codes.iter().enumerate() {
                    s.push_str(&format!("let __a{idx} = {ac}; "));
                    names.push(format!("__a{idx}"));
                }
                s.push_str(&format!("__ping_heap_console_log(__realm, &[{}])? }}", names.join(", ")));
                Ok(s)
            }
            JsExpr::Var(obj) if obj == "Promise" && chain.resolve_var(obj).is_none() => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                match prop.as_str() {
                    "resolve" => Ok(format!(
                        "{{ let __a = {a}; __ping_heap_promise_resolve(__realm, __a)? }}"
                    )),
                    "reject" => Ok(format!(
                        "{{ let __a = {a}; __ping_heap_promise_reject(__realm, __a)? }}"
                    )),
                    "all" => Ok(format!(
                        "{{ let __a = {a}; __ping_heap_promise_all(__realm, &__a)? }}"
                    )),
                    other => Err(format!("PING-E1310: Promise.{other}() is not yet supported in heap mode")),
                }
            }
            JsExpr::Var(obj) if obj == "Symbol" && chain.resolve_var(obj).is_none() => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                match prop.as_str() {
                    "for" => Ok(format!(
                        "{{ let __a = {a}; let __k = __ping_heap_to_string(&__a)?; pingnative_js_runtime::JsValue::Symbol(__realm.symbol_for(__k)) }}"
                    )),
                    "keyFor" => Ok(format!(
                        "{{ let __a = {a}; match __a {{ pingnative_js_runtime::JsValue::Symbol(__s) => match __realm.symbol_key_for(__s) {{ Some(__k) => pingnative_js_runtime::JsValue::String(__k.clone()), None => pingnative_js_runtime::JsValue::Undefined }}, _ => return Err(__ping_err(\"PING-E1310: TypeError: Symbol.keyFor requires a symbol\")) }} }}"
                    )),
                    other => Err(format!("PING-E1310: Symbol.{other}() is not yet supported in heap mode")),
                }
            }
            JsExpr::Var(obj) if obj == "Reflect" && chain.resolve_var(obj).is_none() => {
                let a0 = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                let a1 = arg_codes
                    .get(1)
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                let a2 = arg_codes
                    .get(2)
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                let a3 = arg_codes
                    .get(3)
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                match prop.as_str() {
                    "get" => {
                        let has_recv = arg_codes.len() >= 3;
                        Ok(format!(
                            "{{ let __t = {a0}; let __k = {a1}; let __r = {a2}; match __t {{ pingnative_js_runtime::JsValue::Object(__tid) => {{ let __pk = __ping_heap_to_prop_key(&__k)?; let __recv = if {has_recv} {{ __r }} else {{ pingnative_js_runtime::JsValue::Object(__tid) }}; __realm.get_with_receiver(__tid, &__pk, __recv)? }}, _ => return Err(__realm.throw_type_error(\"Reflect.get called on non-object\")) }} }}"
                        ))
                    }
                    "set" => {
                        let has_recv = arg_codes.len() >= 4;
                        Ok(format!(
                            "{{ let __t = {a0}; let __k = {a1}; let __v = {a2}; let __r = {a3}; match __t {{ pingnative_js_runtime::JsValue::Object(__tid) => {{ let __pk = __ping_heap_to_prop_key(&__k)?; let __recv = if {has_recv} {{ __r }} else {{ pingnative_js_runtime::JsValue::Object(__tid) }}; pingnative_js_runtime::JsValue::Bool(__realm.set_with_receiver(__tid, __pk, __v, __recv)?) }}, _ => return Err(__realm.throw_type_error(\"Reflect.set called on non-object\")) }} }}"
                        ))
                    }
                    "has" => Ok(format!(
                        "{{ let __t = {a0}; let __k = {a1}; match __t {{ pingnative_js_runtime::JsValue::Object(__tid) => {{ let __pk = __ping_heap_to_prop_key(&__k)?; pingnative_js_runtime::JsValue::Bool(__realm.has_property_mut(__tid, &__pk)?) }}, _ => return Err(__realm.throw_type_error(\"Reflect.has called on non-object\")) }} }}"
                    )),
                    "deleteProperty" => Ok(format!(
                        "{{ let __t = {a0}; let __k = {a1}; match __t {{ pingnative_js_runtime::JsValue::Object(__tid) => {{ let __pk = __ping_heap_to_prop_key(&__k)?; pingnative_js_runtime::JsValue::Bool(__realm.delete(__tid, &__pk)?) }}, _ => return Err(__realm.throw_type_error(\"Reflect.deleteProperty called on non-object\")) }} }}"
                    )),
                    "apply" => Ok(format!(
                        "{{ let __fn = {a0}; let __this = {a1}; let __args_val = {a2}; let mut __vec = Vec::new(); if let pingnative_js_runtime::JsValue::Object(__aid) = __args_val {{ let __len = __realm.array_length(__aid)?; for __i in 0..__len {{ __vec.push(__realm.get(__aid, &pingnative_js_runtime::property::PropKey::Index(__i))?); }} }} __realm.call(&__fn, __this, &__vec)? }}"
                    )),
                    "ownKeys" => Ok(format!(
                        "{{ let __t = {a0}; match __t {{ pingnative_js_runtime::JsValue::Object(__tid) => {{ let __ks = __realm.own_keys(__tid)?; let __vals: Vec<_> = __ks.into_iter().map(|k| match k {{ pingnative_js_runtime::property::PropKey::String(s) => pingnative_js_runtime::JsValue::String(s), pingnative_js_runtime::property::PropKey::Index(i) => pingnative_js_runtime::JsValue::string(&i.to_string()), pingnative_js_runtime::property::PropKey::Symbol(s) => pingnative_js_runtime::JsValue::Symbol(s) }}).collect(); pingnative_js_runtime::JsValue::Object(__realm.new_array_from(__vals)?) }}, _ => return Err(__realm.throw_type_error(\"Reflect.ownKeys called on non-object\")) }} }}"
                    )),
                    other => Err(format!("PING-E1310: Reflect.{other}() is not yet supported in heap mode")),
                }
            }
            JsExpr::Var(obj) if obj == "Math" && chain.resolve_var(obj).is_none() => {
                let a = arg_codes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                let b = arg_codes
                    .get(1)
                    .cloned()
                    .unwrap_or_else(|| "pingnative_js_runtime::JsValue::Undefined".to_string());
                match prop.as_str() {
                    "abs" => Ok(format!("{{ let __a = {a}; pingnative_js_runtime::JsValue::Number(__ping_heap_to_number(&__a)?.abs()) }}")),
                    "floor" => Ok(format!("{{ let __a = {a}; pingnative_js_runtime::JsValue::Number(__ping_heap_to_number(&__a)?.floor()) }}")),
                    "ceil" => Ok(format!("{{ let __a = {a}; pingnative_js_runtime::JsValue::Number(__ping_heap_to_number(&__a)?.ceil()) }}")),
                    "round" => Ok(format!(
                        "{{ let __a = {a}; let __x = __ping_heap_to_number(&__a)?; let __r = if __x.is_nan() || __x.is_infinite() || __x == 0.0 {{ __x }} else if __x >= -0.5 && __x < 0.0 {{ -0.0 }} else if __x > 0.0 && __x < 0.5 {{ 0.0 }} else {{ (__x + 0.5).floor() }}; pingnative_js_runtime::JsValue::Number(__r) }}"
                    )),
                    "trunc" => Ok(format!("{{ let __a = {a}; pingnative_js_runtime::JsValue::Number(__ping_heap_to_number(&__a)?.trunc()) }}")),
                    "sqrt" => Ok(format!("{{ let __a = {a}; pingnative_js_runtime::JsValue::Number(__ping_heap_to_number(&__a)?.sqrt()) }}")),
                    "pow" => Ok(format!("{{ let __a = {a}; let __b = {b}; pingnative_js_runtime::JsValue::Number(pingnative_js_runtime::number::exponentiate(__ping_heap_to_number(&__a)?, __ping_heap_to_number(&__b)?)) }}")),
                    "max" | "min" => {
                        let is_max = prop == "max";
                        let mut s = String::from("{ let mut __best = ");
                        s.push_str(if is_max { "f64::NEG_INFINITY" } else { "f64::INFINITY" });
                        s.push_str("; ");
                        for ac in &arg_codes {
                            s.push_str(&format!(
                                "let __x = __ping_heap_to_number(&({ac}))?; if __x.is_nan() || __best.is_nan() {{ __best = f64::NAN; }} else if {} {{ __best = __x; }} ",
                                if is_max { "__x > __best" } else { "__x < __best" }
                            ));
                        }
                        s.push_str("pingnative_js_runtime::JsValue::Number(__best) }");
                        Ok(s)
                    }
                    other => Err(format!("PING-E1310: Math.{other}() is not yet supported in heap mode")),
                }
            }
            JsExpr::Var(obj) if obj == "super" => {
                let mut cur_cls = chain.super_class.as_deref();
                let mut method_id_opt = None;
                while let Some(cname) = cur_cls {
                    if let Some(cdef) = chain.classes.get(cname) {
                        if let Some(&mid) = cdef.methods.get(prop) {
                            method_id_opt = Some(mid);
                            break;
                        }
                        cur_cls = cdef.parent.as_deref();
                    } else {
                        break;
                    }
                }
                let mid = method_id_opt.ok_or_else(|| {
                    format!("PING-E1310: TypeError: super.{prop} is not a function")
                })?;
                let this_read = emit_scope_read(chain, "this")?;
                let mut s = format!("{{ let __tv = {this_read}; ");
                let mut names = Vec::with_capacity(arg_codes.len());
                for (idx, ac) in arg_codes.iter().enumerate() {
                    s.push_str(&format!("let __sa{idx} = {ac}; "));
                    names.push(format!("__sa{idx}"));
                }
                s.push_str(&format!(
                    "__ping_js_heap_fn_{mid}(__realm, None, &__tv, &[{}])? }}",
                    names.join(", ")
                ));
                Ok(s)
            }
            _ => {
                let recv = emit_heap_expr(target, chain)?;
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
        _ => {
            let callee_code = emit_heap_expr(callee, chain)?;
            let mut s = format!("{{ let __callee = {callee_code}; ");
            let mut names = Vec::with_capacity(arg_codes.len());
            for (idx, ac) in arg_codes.iter().enumerate() {
                s.push_str(&format!("let __a{idx} = {ac}; "));
                names.push(format!("__a{idx}"));
            }
            s.push_str(&format!(
                "__realm.call(&__callee, pingnative_js_runtime::JsValue::Undefined, &[{}])? }}",
                names.join(", ")
            ));
            Ok(s)
        }
    }
}

fn expr_contains_yield(expr: &JsExpr) -> bool {
    match expr {
        JsExpr::Yield { .. } => true,
        JsExpr::UnaryNot(e)
        | JsExpr::UnaryNeg(e)
        | JsExpr::UnaryPlus(e)
        | JsExpr::UnaryTypeof(e)
        | JsExpr::UnaryDelete(e)
        | JsExpr::UnaryAwait(e)
        | JsExpr::UnaryBitNot(e)
        | JsExpr::Spread(e) => expr_contains_yield(e),
        JsExpr::Binary { left, right, .. } => expr_contains_yield(left) || expr_contains_yield(right),
        JsExpr::Assign { target, value, .. } => expr_contains_yield(target) || expr_contains_yield(value),
        JsExpr::Ternary { cond, then_expr, else_expr } => {
            expr_contains_yield(cond) || expr_contains_yield(then_expr) || expr_contains_yield(else_expr)
        }
        JsExpr::Prop { target, .. } => expr_contains_yield(target),
        JsExpr::Index { target, index } => expr_contains_yield(target) || expr_contains_yield(index),
        JsExpr::Call { callee, args } | JsExpr::NewExpr { callee, args } => {
            expr_contains_yield(callee) || args.iter().any(expr_contains_yield)
        }
        JsExpr::New { args, .. } | JsExpr::Seq(args) => {
            args.iter().any(expr_contains_yield)
        }
        JsExpr::Array(items) => items.iter().any(|it| match it {
            JsArrayItem::Val(e) | JsArrayItem::Spread(e) => expr_contains_yield(e),
            JsArrayItem::Hole => false,
        }),
        JsExpr::Object(items) => items.iter().any(|it| match it {
            JsObjItem::Prop { val, .. } | JsObjItem::Spread(val) => expr_contains_yield(val),
            JsObjItem::Computed { key, val } => expr_contains_yield(key) || expr_contains_yield(val),
        }),
        JsExpr::Template(parts) => parts.iter().any(|p| match p {
            JsTemplateSeg::Expr(e) => expr_contains_yield(e),
            JsTemplateSeg::Lit(_) => false,
        }),
        JsExpr::OptionalChain { root, steps } => {
            expr_contains_yield(root)
                || steps.iter().any(|st| match st {
                    JsOptStep::Prop { .. } => false,
                    JsOptStep::Index { index, .. } => expr_contains_yield(index),
                    JsOptStep::Call { args, .. } => args.iter().any(expr_contains_yield),
                })
        }
        _ => false,
    }
}

fn stmt_contains_yield(stmt: &JsStmt) -> bool {
    match stmt {
        JsStmt::VarDecl { init, .. } => expr_contains_yield(init),
        JsStmt::Assign { target, value, .. } => {
            let t_has = match target {
                JsAssignTarget::Var(_) | JsAssignTarget::Prop { .. } => false,
                JsAssignTarget::Index { index, .. } => expr_contains_yield(index),
                JsAssignTarget::Chain { segments, .. } => segments.iter().any(|sg| match sg {
                    JsPathSeg::Prop(_) => false,
                    JsPathSeg::Index(e) => expr_contains_yield(e),
                }),
            };
            t_has || expr_contains_yield(value)
        }
        JsStmt::Expr(e) => expr_contains_yield(e),
        JsStmt::If { cond, then_body, else_body } => {
            expr_contains_yield(cond)
                || then_body.iter().any(stmt_contains_yield)
                || else_body.iter().any(stmt_contains_yield)
        }
        JsStmt::While { cond, body } | JsStmt::DoWhile { body, cond } => {
            expr_contains_yield(cond) || body.iter().any(stmt_contains_yield)
        }
        JsStmt::Labeled { stmt, .. } => stmt_contains_yield(stmt),
        JsStmt::For { init, cond, step, body } => {
            init.as_ref().is_some_and(|s| stmt_contains_yield(s))
                || cond.as_ref().is_some_and(expr_contains_yield)
                || step.as_ref().is_some_and(|s| stmt_contains_yield(s))
                || body.iter().any(stmt_contains_yield)
        }
        JsStmt::ForOf { iterable, body, .. } => {
            expr_contains_yield(iterable) || body.iter().any(stmt_contains_yield)
        }
        JsStmt::ForIn { obj, body, .. } => {
            expr_contains_yield(obj) || body.iter().any(stmt_contains_yield)
        }
        JsStmt::Switch { discriminant, cases } => {
            expr_contains_yield(discriminant) || cases.iter().any(|(_, b)| b.iter().any(stmt_contains_yield))
        }
        JsStmt::TryCatch { try_body, catch_body, finally_body, .. } => {
            try_body.iter().any(stmt_contains_yield)
                || catch_body.iter().any(stmt_contains_yield)
                || finally_body.iter().any(stmt_contains_yield)
        }
        JsStmt::Block(b) => b.iter().any(stmt_contains_yield),
        JsStmt::Return(Some(e)) | JsStmt::Throw(e) => expr_contains_yield(e),
        JsStmt::Return(None) | JsStmt::Break(_) | JsStmt::Continue(_) | JsStmt::FnDecl { .. } => false,
    }
}

struct GenBuilder {
    blocks: Vec<String>,
}

impl GenBuilder {
    fn new() -> Self {
        Self { blocks: Vec::new() }
    }

    fn alloc_block(&mut self) -> usize {
        let id = self.blocks.len();
        self.blocks.push(String::new());
        id
    }

    fn emit_seq(
        &mut self,
        stmts: &[JsStmt],
        chain: &HeapScopeChain,
        entry_pc: usize,
        exit_pc: usize,
        break_pc: Option<usize>,
        continue_pc: Option<usize>,
    ) -> Result<(), String> {
        if stmts.is_empty() {
            self.blocks[entry_pc] = format!("__pc = {exit_pc}; continue;");
            return Ok(());
        }
        let mut cur_pc = entry_pc;
        for (i, st) in stmts.iter().enumerate() {
            let next_pc = if i + 1 == stmts.len() {
                exit_pc
            } else {
                self.alloc_block()
            };
            self.emit_stmt(st, chain, cur_pc, next_pc, break_pc, continue_pc)?;
            cur_pc = next_pc;
        }
        Ok(())
    }

    fn emit_yield_value(
        &mut self,
        val_opt: Option<&JsExpr>,
        chain: &HeapScopeChain,
        cur_pc: usize,
        resume_pc: usize,
    ) -> Result<(), String> {
        let y_code = match val_opt {
            Some(e) => emit_heap_expr(e, chain)?,
            None => "pingnative_js_runtime::JsValue::Undefined".to_string(),
        };
        self.blocks[cur_pc] = format!(
            "let __yv = {y_code};\n\
             __realm.set(__gen_id, pingnative_js_runtime::property::PropKey::named(\"__pn_gen_cur_scope\"), pingnative_js_runtime::JsValue::Object(__scope))?;\n\
             __realm.set(__gen_id, pingnative_js_runtime::property::PropKey::named(\"__pn_gen_pc\"), pingnative_js_runtime::JsValue::Number({resume_pc} as f64))?;\n\
             let __res = __realm.new_object()?;\n\
             __realm.set(__res, pingnative_js_runtime::property::PropKey::named(\"value\"), __yv)?;\n\
             __realm.set(__res, pingnative_js_runtime::property::PropKey::named(\"done\"), pingnative_js_runtime::JsValue::Bool(false))?;\n\
             return Ok(pingnative_js_runtime::JsValue::Object(__res));"
        );
        Ok(())
    }

    fn emit_stmt(
        &mut self,
        stmt: &JsStmt,
        chain: &HeapScopeChain,
        cur_pc: usize,
        next_pc: usize,
        break_pc: Option<usize>,
        continue_pc: Option<usize>,
    ) -> Result<(), String> {
        if !stmt_contains_yield(stmt) {
            match stmt {
                JsStmt::Return(opt) => {
                    let r_code = match opt {
                        Some(e) => emit_heap_expr(e, chain)?,
                        None => "pingnative_js_runtime::JsValue::Undefined".to_string(),
                    };
                    self.blocks[cur_pc] = format!(
                        "let __rv = {r_code};\n\
                         __realm.set(__gen_id, pingnative_js_runtime::property::PropKey::named(\"__pn_gen_done\"), pingnative_js_runtime::JsValue::Bool(true))?;\n\
                         let __res = __realm.new_object()?;\n\
                         __realm.set(__res, pingnative_js_runtime::property::PropKey::named(\"value\"), __rv)?;\n\
                         __realm.set(__res, pingnative_js_runtime::property::PropKey::named(\"done\"), pingnative_js_runtime::JsValue::Bool(true))?;\n\
                         return Ok(pingnative_js_runtime::JsValue::Object(__res));"
                    );
                }
                JsStmt::Break(None) if break_pc.is_some() => {
                    self.blocks[cur_pc] = format!("__pc = {}; continue;", break_pc.unwrap());
                }
                JsStmt::Continue(None) if continue_pc.is_some() => {
                    self.blocks[cur_pc] = format!("__pc = {}; continue;", continue_pc.unwrap());
                }
                _ => {
                    let code = emit_heap_stmt(stmt, chain, 0)?;
                    self.blocks[cur_pc] = format!("{code}\n__pc = {next_pc}; continue;");
                }
            }
            return Ok(());
        }

        match stmt {
            JsStmt::Block(stmts) => {
                self.emit_seq(stmts, chain, cur_pc, next_pc, break_pc, continue_pc)
            }
            JsStmt::Expr(JsExpr::Yield { value, delegate: false }) => {
                self.emit_yield_value(value.as_deref(), chain, cur_pc, next_pc)
            }
            JsStmt::Expr(JsExpr::Yield { value: Some(iter_e), delegate: true }) => {
                let iter_code = emit_heap_expr(iter_e, chain)?;
                let loop_pc = self.alloc_block();
                let key = format!("__pn_gen_sub_{cur_pc}");
                self.blocks[cur_pc] = format!(
                    "let __sub_it_v = {iter_code};\n\
                     let __sub_it = __ping_heap_open_iter(__realm, &__sub_it_v)?;\n\
                     __realm.set(__gen_id, pingnative_js_runtime::property::PropKey::named({key:?}), pingnative_js_runtime::JsValue::Object(__sub_it))?;\n\
                     __pc = {loop_pc}; continue;"
                );
                self.blocks[loop_pc] = format!(
                    "let pingnative_js_runtime::JsValue::Object(__sub_it) = __realm.get(__gen_id, &pingnative_js_runtime::property::PropKey::named({key:?}))? else {{ __pc = {next_pc}; continue; }};\n\
                     let (__sv, __sdone) = __ping_heap_iter_next_val(__realm, __sub_it)?;\n\
                     if __sdone {{ __pc = {next_pc}; continue; }}\n\
                     __realm.set(__gen_id, pingnative_js_runtime::property::PropKey::named(\"__pn_gen_pc\"), pingnative_js_runtime::JsValue::Number({loop_pc} as f64))?;\n\
                     let __res = __realm.new_object()?;\n\
                     __realm.set(__res, pingnative_js_runtime::property::PropKey::named(\"value\"), __sv)?;\n\
                     __realm.set(__res, pingnative_js_runtime::property::PropKey::named(\"done\"), pingnative_js_runtime::JsValue::Bool(false))?;\n\
                     return Ok(pingnative_js_runtime::JsValue::Object(__res));"
                );
                Ok(())
            }
            JsStmt::VarDecl { pattern, init: JsExpr::Yield { value, delegate: false }, .. } => {
                let assign_pc = self.alloc_block();
                self.emit_yield_value(value.as_deref(), chain, cur_pc, assign_pc)?;
                let bind = emit_heap_bind_pattern(pattern, "__sent_val", chain, true, "")?;
                self.blocks[assign_pc] = format!("{bind}\n__pc = {next_pc}; continue;");
                Ok(())
            }
            JsStmt::Assign { target, op: JsAssignOp::Set, value: JsExpr::Yield { value, delegate: false } } => {
                let assign_pc = self.alloc_block();
                self.emit_yield_value(value.as_deref(), chain, cur_pc, assign_pc)?;
                let write = match target {
                    JsAssignTarget::Var(v) => emit_scope_write(chain, v, "__sent_val")?,
                    JsAssignTarget::Prop { object, prop } => {
                        let o_code = emit_scope_read(chain, object)?;
                        format!("{{ let __o = {o_code}; __ping_heap_set_prop(__realm, &__o, {prop:?}, __sent_val)?; }}")
                    }
                    JsAssignTarget::Index { object, index } => {
                        let o_code = emit_scope_read(chain, object)?;
                        let i_code = emit_heap_expr(index, chain)?;
                        format!("{{ let __o = {o_code}; let __i = {i_code}; __ping_heap_set_index(__realm, &__o, &__i, __sent_val)?; }}")
                    }
                    JsAssignTarget::Chain { .. } => {
                        return Err("PING-E1310: chained assignment to yield is not yet supported".into());
                    }
                };
                self.blocks[assign_pc] = format!("{write}\n__pc = {next_pc}; continue;");
                Ok(())
            }
            JsStmt::If { cond, then_body, else_body } => {
                let cond_code = emit_heap_expr(cond, chain)?;
                let then_pc = self.alloc_block();
                let else_pc = if else_body.is_empty() { next_pc } else { self.alloc_block() };
                self.blocks[cur_pc] = format!(
                    "if ({cond_code}).to_boolean() {{ __pc = {then_pc}; continue; }} else {{ __pc = {else_pc}; continue; }}"
                );
                self.emit_seq(then_body, chain, then_pc, next_pc, break_pc, continue_pc)?;
                if !else_body.is_empty() {
                    self.emit_seq(else_body, chain, else_pc, next_pc, break_pc, continue_pc)?;
                }
                Ok(())
            }
            JsStmt::While { cond, body } => {
                let body_pc = self.alloc_block();
                let cond_code = emit_heap_expr(cond, chain)?;
                self.blocks[cur_pc] = format!(
                    "if ({cond_code}).to_boolean() {{ __pc = {body_pc}; continue; }} else {{ __pc = {next_pc}; continue; }}"
                );
                self.emit_seq(body, chain, body_pc, cur_pc, Some(next_pc), Some(cur_pc))
            }
            JsStmt::For { init, cond, step, body } => {
                let mut for_frame = HeapScopeFrame::new();
                if let Some(init_s) = init {
                    collect_scope_decls_shallow(std::slice::from_ref(init_s.as_ref()), &mut for_frame);
                }
                collect_scope_decls_shallow(body, &mut for_frame);
                let mut for_chain = chain.clone();
                let scope_key = format!("__pn_gen_forscope_{cur_pc}");
                let init_pc = if for_frame.slots.is_empty() {
                    cur_pc
                } else {
                    for_chain.frames.push(for_frame.clone());
                    let ipc = self.alloc_block();
                    self.blocks[cur_pc] = format!(
                        "let __for_scope = __realm.new_scope(Some(__scope), {})?;\n\
                         __scope = __for_scope;\n\
                         __realm.set(__gen_id, pingnative_js_runtime::property::PropKey::named({scope_key:?}), pingnative_js_runtime::JsValue::Object(__for_scope))?;\n\
                         __pc = {ipc}; continue;",
                        for_frame.slots.len()
                    );
                    ipc
                };
                let head_pc = self.alloc_block();
                let body_pc = self.alloc_block();
                let step_pc = if step.is_some() { self.alloc_block() } else { head_pc };
                let scope_bind = if for_frame.slots.is_empty() {
                    String::new()
                } else {
                    format!(
                        "if let pingnative_js_runtime::JsValue::Object(__fs) = __realm.get(__gen_id, &pingnative_js_runtime::property::PropKey::named({scope_key:?}))? {{ __scope = __fs; }}\n"
                    )
                };
                if let Some(init_s) = init {
                    let sub_init_pc = self.alloc_block();
                    self.blocks[init_pc] = format!("{scope_bind}__pc = {sub_init_pc}; continue;");
                    self.emit_stmt(init_s, &for_chain, sub_init_pc, head_pc, break_pc, continue_pc)?;
                } else {
                    self.blocks[init_pc] = format!("__pc = {head_pc}; continue;");
                }
                if let Some(c) = cond {
                    let cond_code = emit_heap_expr(c, &for_chain)?;
                    self.blocks[head_pc] = format!(
                        "{scope_bind}if ({cond_code}).to_boolean() {{ __pc = {body_pc}; continue; }} else {{ __pc = {next_pc}; continue; }}"
                    );
                } else {
                    self.blocks[head_pc] = format!("__pc = {body_pc}; continue;");
                }
                let sub_body_pc = self.alloc_block();
                self.blocks[body_pc] = format!("{scope_bind}__pc = {sub_body_pc}; continue;");
                self.emit_seq(body, &for_chain, sub_body_pc, step_pc, Some(next_pc), Some(step_pc))?;
                if let Some(step_s) = step {
                    let sub_step_pc = self.alloc_block();
                    self.blocks[step_pc] = format!("{scope_bind}__pc = {sub_step_pc}; continue;");
                    self.emit_stmt(step_s, &for_chain, sub_step_pc, head_pc, Some(next_pc), Some(head_pc))?;
                }
                Ok(())
            }
            JsStmt::ForOf { binding, iterable, body } => {
                let iter_code = emit_heap_expr(iterable, chain)?;
                let head_pc = self.alloc_block();
                let body_pc = self.alloc_block();
                let key = format!("__pn_gen_forof_{cur_pc}");
                self.blocks[cur_pc] = format!(
                    "let __fo_it_v = {iter_code};\n\
                     let __fo_it = __ping_heap_open_iter(__realm, &__fo_it_v)?;\n\
                     __realm.set(__gen_id, pingnative_js_runtime::property::PropKey::named({key:?}), pingnative_js_runtime::JsValue::Object(__fo_it))?;\n\
                     __pc = {head_pc}; continue;"
                );
                let mut iter_frame = HeapScopeFrame::new();
                collect_pattern_names(binding, &mut iter_frame);
                collect_scope_decls_shallow(body, &mut iter_frame);
                let mut iter_chain = chain.clone();
                iter_chain.frames.push(iter_frame.clone());
                let bind = emit_heap_bind_pattern(binding, "__fo_item", &iter_chain, true, "")?;
                let scope_key = format!("__pn_gen_foscope_{cur_pc}");
                self.blocks[head_pc] = format!(
                    "let pingnative_js_runtime::JsValue::Object(__fo_it) = __realm.get(__gen_id, &pingnative_js_runtime::property::PropKey::named({key:?}))? else {{ __pc = {next_pc}; continue; }};\n\
                     let (__fo_item, __fo_done) = __ping_heap_iter_next_val(__realm, __fo_it)?;\n\
                     if __fo_done {{ __pc = {next_pc}; continue; }}\n\
                     let __sub_scope = __realm.new_scope(Some(__scope), {})?;\n\
                     {{ let __scope = __sub_scope; {bind} }}\n\
                     __realm.set(__gen_id, pingnative_js_runtime::property::PropKey::named({scope_key:?}), pingnative_js_runtime::JsValue::Object(__sub_scope))?;\n\
                     __pc = {body_pc}; continue;",
                    iter_frame.slots.len()
                );
                let sub_body_pc = self.alloc_block();
                self.blocks[body_pc] = format!(
                    "let pingnative_js_runtime::JsValue::Object(__scope) = __realm.get(__gen_id, &pingnative_js_runtime::property::PropKey::named({scope_key:?}))? else {{ __pc = {head_pc}; continue; }};\n\
                     __pc = {sub_body_pc}; continue;"
                );
                self.emit_seq(body, &iter_chain, sub_body_pc, head_pc, Some(next_pc), Some(head_pc))
            }
            other => Err(format!("PING-E1310: yield inside `{other:?}` is not yet supported")),
        }
    }
}

fn emit_heap_generator_step_fn(func: &JsFuncIr, chain: &HeapScopeChain) -> Result<String, String> {
    let mut builder = GenBuilder::new();
    let entry_pc = builder.alloc_block();
    let done_pc = builder.alloc_block();
    builder.blocks[done_pc] = "\
        __realm.set(__gen_id, pingnative_js_runtime::property::PropKey::named(\"__pn_gen_done\"), pingnative_js_runtime::JsValue::Bool(true))?;\n\
        let __res = __realm.new_object()?;\n\
        __realm.set(__res, pingnative_js_runtime::property::PropKey::named(\"value\"), pingnative_js_runtime::JsValue::Undefined)?;\n\
        __realm.set(__res, pingnative_js_runtime::property::PropKey::named(\"done\"), pingnative_js_runtime::JsValue::Bool(true))?;\n\
        return Ok(pingnative_js_runtime::JsValue::Object(__res));".to_string();
    builder.emit_seq(&func.body, chain, entry_pc, done_pc, None, None)?;

    let mut out = format!(
        "#[allow(unused_variables, unused_mut, unused_assignments, unreachable_code)]\n\
         fn __ping_js_heap_gen_step_{}(__realm: &mut pingnative_js_runtime::Realm, __gen_id: pingnative_js_runtime::ObjectId, __sent_val: pingnative_js_runtime::JsValue) -> pingnative_js_runtime::JsResult<pingnative_js_runtime::JsValue> {{\n\
             if __realm.get(__gen_id, &pingnative_js_runtime::property::PropKey::named(\"__pn_gen_done\"))?.to_boolean() {{\n\
                 let __res = __realm.new_object()?;\n\
                 __realm.set(__res, pingnative_js_runtime::property::PropKey::named(\"value\"), pingnative_js_runtime::JsValue::Undefined)?;\n\
                 __realm.set(__res, pingnative_js_runtime::property::PropKey::named(\"done\"), pingnative_js_runtime::JsValue::Bool(true))?;\n\
                 return Ok(pingnative_js_runtime::JsValue::Object(__res));\n\
             }}\n\
             let mut __scope = match __realm.get(__gen_id, &pingnative_js_runtime::property::PropKey::named(\"__pn_gen_cur_scope\"))? {{\n\
                 pingnative_js_runtime::JsValue::Object(__cs) => __cs,\n\
                 _ => match __realm.get(__gen_id, &pingnative_js_runtime::property::PropKey::named(\"__pn_gen_scope\"))? {{\n\
                     pingnative_js_runtime::JsValue::Object(__s) => __s,\n\
                     _ => return Err(__ping_err(\"PING-E1310: missing generator scope\")),\n\
                 }},\n\
             }};\n\
             let mut __pc = match __realm.get(__gen_id, &pingnative_js_runtime::property::PropKey::named(\"__pn_gen_pc\"))? {{\n\
                 pingnative_js_runtime::JsValue::Number(n) => n as usize,\n\
                 _ => 0,\n\
             }};\n\
             loop {{\n\
                 match __pc {{\n",
        func.id
    );
    for (pc, blk) in builder.blocks.iter().enumerate() {
        out.push_str(&format!("            {pc} => {{\n{blk}\n            }}\n"));
    }
    out.push_str(
        "            _ => { __pc = 1; continue; }\n\
                 }\n\
             }\n\
         }\n",
    );
    Ok(out)
}
