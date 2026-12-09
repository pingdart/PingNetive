//! Executes compiled `ComponentIr` directly on `PingRuntime` for fast `dev desktop` preview and tests.

use std::collections::BTreeMap;

use pingnative_runtime::{
    EventId, NativeApp, RenderNode, StateStore, StateValue, VirtualItemBuilder, VirtualKind,
    VirtualSpec,
};

use crate::ir::{
    ArrayItemIr, ArrayMethodKind, BinOp, ComponentIr, ExprIr, HandlerActionIr, JsxNodeIr,
    LodashOpKind, ObjectEntryIr, RouterPropKind, StringMethodKind, TextSegmentIr,
};

pub struct IrNativeApp {
    pub ir: ComponentIr,
    hook_slots: crate::js_aot::HookSlotStore,
}

impl IrNativeApp {
    pub fn new(ir: ComponentIr) -> Self {
        Self {
            ir,
            hook_slots: std::sync::Arc::new(std::sync::Mutex::new(BTreeMap::new())),
        }
    }

    /// Renders the compiled component tree while binding `<Link href="...">` navigation events
    /// and optionally highlighting the currently active nav item.
    pub fn render_with_navigation(
        &self,
        state: &StateStore,
        route_paths: &[String],
        active_route: Option<&str>,
    ) -> RenderNode {
        let mut env = EvalEnv::with_bundle(&self.ir.js_bundle, Some(self.hook_slots.clone()));
        build_render_node(
            &self.ir.root,
            state,
            &mut env,
            Some((route_paths, active_route)),
            None,
        )
    }
}

#[derive(Default)]
struct EvalEnv {
    bindings: Vec<(String, StateValue)>,
    js_bundle: Option<std::sync::Arc<crate::js_aot::JsAotBundle>>,
    hook_slots: Option<crate::js_aot::HookSlotStore>,
}

impl EvalEnv {
    fn with_bundle(
        bundle: &crate::js_aot::JsAotBundle,
        hook_slots: Option<crate::js_aot::HookSlotStore>,
    ) -> Self {
        Self {
            bindings: Vec::new(),
            js_bundle: Some(std::sync::Arc::new(bundle.clone())),
            hook_slots,
        }
    }

    fn get(&self, name: &str) -> Option<&StateValue> {
        self.bindings
            .iter()
            .rev()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v)
    }

    fn push(&mut self, name: impl Into<String>, val: StateValue) {
        self.bindings.push((name.into(), val));
    }

    fn pop(&mut self) {
        self.bindings.pop();
    }
}

impl NativeApp for IrNativeApp {
    fn init_state(&self, state: &mut StateStore) {
        let mut env = EvalEnv::with_bundle(&self.ir.js_bundle, Some(self.hook_slots.clone()));
        for r in &self.ir.refs {
            let init_val = match &r.initial_expr {
                Some(expr) => eval_expr_env(expr, state, &mut env),
                None => r.initial.clone(),
            };
            state.init_ref(r.slot, init_val);
        }
        for hook in &self.ir.states {
            let init_val = match &hook.initial_expr {
                Some(expr) => eval_expr_env(expr, state, &mut env),
                None => hook.initial.clone(),
            };
            state.init_slot(hook.slot, init_val);
        }
    }

    fn render(&self, state: &StateStore) -> RenderNode {
        let mut env = EvalEnv::with_bundle(&self.ir.js_bundle, Some(self.hook_slots.clone()));
        build_render_node(&self.ir.root, state, &mut env, None, None)
    }

    fn dispatch(&mut self, event: EventId, state: &mut StateStore) {
        if let Some(actions) = self
            .ir
            .events
            .iter()
            .find(|e| e.id == event.0)
            .map(|e| e.actions.clone())
        {
            let mut env = EvalEnv::with_bundle(&self.ir.js_bundle, Some(self.hook_slots.clone()));
            exec_actions(&actions, state, &mut env);
        }
    }

    fn sync_effects(&mut self, state: &mut StateStore) {
        let mut env = EvalEnv::with_bundle(&self.ir.js_bundle, Some(self.hook_slots.clone()));
        for eff in &self.ir.effects {
            let evaluated_deps = eff.deps.as_ref().map(|list| {
                list.iter()
                    .map(|d| eval_expr_env(d, state, &mut env))
                    .collect::<Vec<_>>()
            });
            let already_mounted = evaluated_deps.is_some();
            if state.should_run_effect(eff.slot, evaluated_deps.as_deref()) {
                if already_mounted && !eff.cleanup.is_empty() {
                    // Only re-run previous cleanup if deps actually changed after initial mount.
                }
                exec_actions(&eff.actions, state, &mut env);
            }
        }
    }

    fn unmount_effects(&mut self, state: &mut StateStore) {
        let mut env = EvalEnv::with_bundle(&self.ir.js_bundle, Some(self.hook_slots.clone()));
        for eff in &self.ir.effects {
            if state.mark_effect_unmounted(eff.slot) && !eff.cleanup.is_empty() {
                exec_actions(&eff.cleanup, state, &mut env);
            }
        }
    }
}

fn exec_actions(actions: &[HandlerActionIr], state: &mut StateStore, env: &mut EvalEnv) -> bool {
    for action in actions {
        match action {
            HandlerActionIr::SetState { slot, value } => {
                let next_val = eval_expr_env(value, state, env);
                state.set(*slot, next_val);
            }
            HandlerActionIr::UpdateState {
                slot,
                prev_var,
                value,
            } => {
                let prev = state.get(*slot).clone();
                env.push(prev_var.clone(), prev);
                let next_val = eval_expr_env(value, state, env);
                env.pop();
                state.set(*slot, next_val);
            }
            HandlerActionIr::PushArrayState { slot, item } => {
                let next_item = eval_expr_env(item, state, env);
                let updated = state.get(*slot).push_item(next_item);
                state.set(*slot, updated);
            }
            HandlerActionIr::SetRef { slot, value } => {
                let next_val = eval_expr_env(value, state, env);
                state.set_ref(*slot, next_val);
            }
            HandlerActionIr::StorSet { key, value } => {
                let k = eval_expr_env(key, state, env).display();
                let v = eval_expr_env(value, state, env);
                state.stor_set(&k, v);
            }
            HandlerActionIr::StorRemove { key } => {
                let k = eval_expr_env(key, state, env).display();
                state.stor_remove(&k);
            }
            HandlerActionIr::StorClear => state.stor_clear(),
            HandlerActionIr::NativeCall {
                module,
                method,
                arg,
            } => {
                let a = eval_expr_env(arg, state, env).display();
                state.native_call(module, method, &a);
            }
            HandlerActionIr::NativeAsyncToSlot {
                module,
                method,
                arg,
                target_slot,
                resolve_event,
                reject_event,
            } => {
                let a = eval_expr_env(arg, state, env).display();
                state.native_call_async_chained(
                    module,
                    method,
                    &a,
                    *target_slot,
                    *resolve_event,
                    *reject_event,
                );
            }
            HandlerActionIr::DispatchEvent(ev) => {
                state.native.push_deferred_event(*ev);
            }
            HandlerActionIr::NavPush(url) => {
                let u = eval_expr_env(url, state, env).display();
                state.nav_push(u);
            }
            HandlerActionIr::NavReplace(url) => {
                let u = eval_expr_env(url, state, env).display();
                state.nav_replace(u);
            }
            HandlerActionIr::NavBack => {
                state.nav_back();
            }
            HandlerActionIr::EvalExpr(expr) => {
                let _ = eval_expr_env(expr, state, env);
                state.mark_dirty();
            }
            HandlerActionIr::Return => {
                return true;
            }
            HandlerActionIr::BrowserSetProp {
                target,
                path,
                value,
            } => {
                let tgt = eval_expr_env(target, state, env);
                let val = eval_expr_env(value, state, env);
                let path_refs: Vec<&str> = path.iter().map(String::as_str).collect();
                pingnative_runtime::browser::aot_browser_set_nested_prop(&tgt, &path_refs, &val);
                state.mark_dirty();
            }
            HandlerActionIr::CheckoutOn {
                target,
                event_name,
                callback_event,
                param_slot,
            } => {
                let tgt = eval_expr_env(target, state, env);
                pingnative_runtime::browser::aot_checkout_on(
                    &tgt,
                    event_name,
                    *callback_event,
                    *param_slot,
                );
            }
            HandlerActionIr::If {
                cond,
                then_actions,
                else_actions,
            } => {
                if eval_expr_env(cond, state, env).as_bool() {
                    if exec_actions(then_actions, state, env) {
                        return true;
                    }
                } else if exec_actions(else_actions, state, env) {
                    return true;
                }
            }
        }
    }
    false
}

fn eval_segments(segs: &[TextSegmentIr], state: &StateStore, env: &mut EvalEnv) -> String {
    let mut out = String::new();
    for seg in segs {
        match seg {
            TextSegmentIr::Literal(s) => out.push_str(s),
            TextSegmentIr::Expr(e) => out.push_str(&eval_expr_env(e, state, env).display()),
        }
    }
    out
}

fn build_render_node(
    ir: &JsxNodeIr,
    state: &StateStore,
    env: &mut EvalEnv,
    nav: Option<(&[String], Option<&str>)>,
    repeat_idx: Option<usize>,
) -> RenderNode {
    let mut class_name = if ir.class_segments.is_empty() {
        ir.class_name.clone()
    } else {
        eval_segments(&ir.class_segments, state, env)
    };

    let resolved_href = if !ir.navigate_href.is_empty() {
        Some(eval_segments(&ir.navigate_href, state, env))
    } else {
        ir.navigate_to.clone()
    };

    let mut nav_event: Option<EventId> = None;
    let mut on_click_nav: Option<String> = None;
    if let Some(href) = &resolved_href {
        if let Some((routes, active_route_opt)) = nav {
            if let Some(idx) = routes.iter().position(|p| p == href) {
                nav_event = Some(EventId(9000 + idx as u32));
            }
            if let Some(active_route) = active_route_opt {
                if ir.children.is_empty() {
                    if href == active_route {
                        if !class_name.contains("bg-") {
                            class_name.push_str(" bg-blue-600");
                        }
                        if !class_name.contains("text-white") {
                            class_name.push_str(" text-white");
                        }
                        if !class_name.contains("font-bold")
                            && !class_name.contains("font-semibold")
                        {
                            class_name.push_str(" font-semibold");
                        }
                    } else if !class_name.contains("text-") {
                        class_name.push_str(" text-slate-600");
                    }
                }
            }
        }
        on_click_nav = Some(href.clone());
    }

    let node_id = match repeat_idx {
        Some(idx) => ir.id.saturating_mul(1000).saturating_add(idx as u32 + 1),
        None => ir.id,
    };

    let tag = if ir.portal.is_some() {
        "portal"
    } else {
        &ir.tag
    };
    let mut node = RenderNode::element(node_id, tag, &class_name);
    if let Some(did) = &ir.dom_id {
        node = node.with_dom_id(did.clone());
    }
    if let Some(p) = &ir.portal {
        node = node.with_portal(pingnative_runtime::PortalSpec {
            container_id: None,
            kind: p.kind.clone(),
            layer: p.layer,
            trap_focus: p.trap_focus,
            close_on_escape: p.close_on_escape,
            close_on_outside_click: p.close_on_outside_click,
            on_dismiss: p.on_dismiss.map(EventId),
        });
    }
    if let Some(kexpr) = &ir.key_expr {
        node = node.with_key(eval_expr_env(kexpr, state, env).display());
    }
    if !ir.image_src.is_empty() {
        let src = eval_segments(&ir.image_src, state, env);
        if !src.is_empty() {
            node = node.with_image_src(src);
        }
    }
    if let Some(svg) = &ir.svg_markup {
        node = node.with_svg_markup(svg.clone());
    }
    if ir.text_segments.len() == 1 {
        if let TextSegmentIr::Expr(ref expr) = ir.text_segments[0] {
            let val = eval_expr_env(expr, state, env);
            node = node.with_vnode_or_text(node_id, val);
        } else {
            node = node.with_text(eval_segments(&ir.text_segments, state, env));
        }
    } else if !ir.text_segments.is_empty() {
        node = node.with_text(eval_segments(&ir.text_segments, state, env));
    }
    if let Some(ev) = nav_event.or(ir.on_click.map(EventId)) {
        node = node.with_on_click(ev);
    }
    if let Some(href) = on_click_nav {
        node = node.with_on_click_nav(href);
    }
    if let Some(slot) = ir.input_slot {
        node = node.with_input_slot(slot);
    }
    if let Some(ev) = ir.on_change.map(EventId) {
        node = node.with_on_change(ev);
    }
    if let Some(ev) = ir.on_submit.map(EventId) {
        node = node.with_on_submit(ev);
    }
    if ir.is_password {
        node = node.with_password(true);
    }
    if let Some(ph) = &ir.placeholder {
        node = node.with_placeholder(ph);
    }
    if let Some(bar) = &ir.system_bar {
        node = node.with_system_bar(bar.clone());
    }

    if let Some(virt) = &ir.virtual_list {
        use std::hash::{Hash, Hasher};
        let raw_data = eval_expr_env(&virt.data_expr, state, env);
        let mut items = Vec::new();
        let mut sec_meta = Vec::new();
        let mut sec_objs = Vec::new();
        if virt.kind == VirtualKind::SectionList {
            for sec in raw_data.items() {
                let start = items.len();
                let sec_items = sec.get_prop("data");
                let title = sec.get_prop("title").display();
                let cnt = sec_items.items().len();
                items.extend_from_slice(sec_items.items());
                sec_meta.push((title, start, cnt));
                sec_objs.push(sec.clone());
            }
        } else {
            items.extend_from_slice(raw_data.items());
        }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        items.len().hash(&mut h);
        for sample in items.iter().take(4).chain(items.iter().rev().take(4)) {
            sample.display().hash(&mut h);
        }
        let total_count = items.len();

        struct InterpVirtualBuilder {
            virt: crate::ir::JsxVirtualIr,
            items: Vec<StateValue>,
            sections: Vec<StateValue>,
            state: StateStore,
            nav_routes: Vec<String>,
            active_route: Option<String>,
        }
        impl VirtualItemBuilder for InterpVirtualBuilder {
            fn render_item(&self, index: usize) -> RenderNode {
                let mut local_env = EvalEnv::default();
                let item = self.items.get(index).cloned().unwrap_or(StateValue::Null);
                local_env.push(self.virt.item_var.clone(), item);
                if let Some(iv) = &self.virt.index_var {
                    local_env.push(iv.clone(), StateValue::Int(index as i64));
                }
                let nav_opt = if self.nav_routes.is_empty() {
                    None
                } else {
                    Some((self.nav_routes.as_slice(), self.active_route.as_deref()))
                };
                build_render_node(
                    &self.virt.render_item,
                    &self.state,
                    &mut local_env,
                    nav_opt,
                    Some(index),
                )
            }

            fn item_key(&self, index: usize) -> String {
                if let Some(kexpr) = &self.virt.key_extractor {
                    let mut local_env = EvalEnv::default();
                    let item = self.items.get(index).cloned().unwrap_or(StateValue::Null);
                    local_env.push(self.virt.item_var.clone(), item);
                    if let Some(iv) = &self.virt.index_var {
                        local_env.push(iv.clone(), StateValue::Int(index as i64));
                    }
                    eval_expr_env(kexpr, &self.state, &mut local_env).display()
                } else {
                    index.to_string()
                }
            }

            fn section_header(&self, section_idx: usize, title: &str) -> RenderNode {
                if let Some(hdr) = &self.virt.render_section_header {
                    let mut local_env = EvalEnv::default();
                    let s_var = self
                        .virt
                        .section_var
                        .clone()
                        .unwrap_or_else(|| "section".into());
                    let s_val = self
                        .sections
                        .get(section_idx)
                        .cloned()
                        .unwrap_or(StateValue::Null);
                    local_env.push(s_var, s_val);
                    return build_render_node(hdr, &self.state, &mut local_env, None, None);
                }
                RenderNode::element(
                    900_000 + section_idx as u32,
                    "div",
                    "px-3 py-2 bg-slate-100 text-xs font-bold text-slate-700",
                )
                .with_text(title)
            }
        }

        let nav_routes = nav.map(|(r, _)| r.to_vec()).unwrap_or_default();
        let active_route = nav.and_then(|(_, a)| a.map(str::to_string));
        node = node.with_virtual(VirtualSpec {
            kind: virt.kind,
            total_count,
            estimated_item_size: virt.estimated_item_size,
            overscan: virt.overscan,
            horizontal: virt.horizontal,
            columns: virt.columns,
            gap: virt.gap,
            end_reached_threshold: virt.end_reached_threshold,
            on_end_reached: virt.on_end_reached.map(EventId),
            scroll_id: node_id,
            builder_sig: h.finish(),
            sections: sec_meta,
            builder: std::sync::Arc::new(InterpVirtualBuilder {
                virt: virt.clone(),
                items,
                sections: sec_objs,
                state: state.snapshot_for_render(),
                nav_routes,
                active_route,
            }),
        });
    }

    let mut children = Vec::new();
    for c in &ir.children {
        if let Some(cond) = &c.condition {
            if !eval_expr_env(cond, state, env).as_bool() {
                continue;
            }
        }
        if let Some(rep) = &c.repeat {
            let arr_val = eval_expr_env(&rep.items, state, env);
            for (idx, item) in arr_val.items().iter().enumerate() {
                env.push(rep.item_var.clone(), item.clone());
                if let Some(idx_var) = &rep.index_var {
                    env.push(idx_var.clone(), StateValue::Int(idx as i64));
                }
                for inner in &c.children {
                    if let Some(cond) = &inner.condition {
                        if !eval_expr_env(cond, state, env).as_bool() {
                            continue;
                        }
                    }
                    children.push(build_render_node(inner, state, env, nav, Some(idx)));
                }
                if rep.index_var.is_some() {
                    env.pop();
                }
                env.pop();
            }
        } else {
            children.push(build_render_node(c, state, env, nav, repeat_idx));
        }
    }
    node.with_children(children)
}

pub fn eval_expr(expr: &ExprIr, state: &StateStore) -> StateValue {
    let mut env = EvalEnv::default();
    eval_expr_env(expr, state, &mut env)
}

fn eval_expr_env(expr: &ExprIr, state: &StateStore, env: &mut EvalEnv) -> StateValue {
    match expr {
        ExprIr::Literal(v) => v.clone(),
        ExprIr::StateRef(slot) => state.get(*slot).clone(),
        ExprIr::RefGet(slot) => state.get_ref(*slot),
        ExprIr::LocalVar(name) => env.get(name).cloned().unwrap_or(StateValue::Null),
        ExprIr::OsProp(field) => {
            if let Some(n) = state.os.number_prop(field) {
                StateValue::Int(n.round() as i64)
            } else if let Some(b) = state.os.bool_prop(field) {
                StateValue::Bool(b)
            } else if let Some(s) = state.os.string_prop(field) {
                StateValue::Text(s)
            } else {
                StateValue::Bool(false)
            }
        }
        ExprIr::RouterProp(kind) => match kind {
            RouterPropKind::Pathname => StateValue::Text(state.current_pathname().to_string()),
            RouterPropKind::Param(k) => StateValue::Text(state.nav_param(k)),
            RouterPropKind::SearchParam(k) => StateValue::Text(state.search_param(k)),
            RouterPropKind::CanGoBack => StateValue::Bool(state.nav_history.len() > 1),
        },
        ExprIr::UnaryNot(inner) => StateValue::Bool(!eval_expr_env(inner, state, env).as_bool()),
        ExprIr::UnaryNeg(inner) => match eval_expr_env(inner, state, env) {
            StateValue::Int(i) => StateValue::Int(-i),
            StateValue::Float(f) => StateValue::Float(-f),
            other => StateValue::Int(-other.as_i64()),
        },
        ExprIr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            if eval_expr_env(cond, state, env).as_bool() {
                eval_expr_env(then_expr, state, env)
            } else {
                eval_expr_env(else_expr, state, env)
            }
        }
        ExprIr::Nullish { left, right } => {
            let lv = eval_expr_env(left, state, env);
            if matches!(lv, StateValue::Null) {
                eval_expr_env(right, state, env)
            } else {
                lv
            }
        }
        ExprIr::StorGet { key, default } => {
            let k = eval_expr_env(key, state, env).display();
            let d = eval_expr_env(default, state, env);
            state.stor_get(&k, d)
        }
        ExprIr::StorHas { key } => {
            let k = eval_expr_env(key, state, env).display();
            StateValue::Bool(state.stor_has(&k))
        }
        ExprIr::NativeAvailable { module } => StateValue::Bool(state.native_available(module)),
        ExprIr::NativeCall {
            module,
            method,
            arg,
        } => {
            let a = eval_expr_env(arg, state, env).display();
            state.native_query(module, method, &a)
        }
        ExprIr::StrLen(inner) => StateValue::Int(eval_expr_env(inner, state, env).len() as i64),
        ExprIr::ArrayLit(items) => {
            let mut out = Vec::new();
            for item in items {
                match item {
                    ArrayItemIr::Value(e) => out.push(eval_expr_env(e, state, env)),
                    ArrayItemIr::Spread(e) => {
                        let v = eval_expr_env(e, state, env);
                        if let StateValue::Array(arr) = v {
                            out.extend(arr);
                        }
                    }
                }
            }
            StateValue::Array(out)
        }
        ExprIr::ObjectLit(entries) => {
            let mut map = BTreeMap::new();
            for entry in entries {
                match entry {
                    ObjectEntryIr::Prop(k, e) => {
                        map.insert(k.clone(), eval_expr_env(e, state, env));
                    }
                    ObjectEntryIr::Spread(e) => {
                        if let StateValue::Object(other) = eval_expr_env(e, state, env) {
                            for (k, v) in other {
                                map.insert(k, v);
                            }
                        }
                    }
                }
            }
            StateValue::Object(map)
        }
        ExprIr::PropAccess { target, prop } => {
            let tgt = eval_expr_env(target, state, env);
            pingnative_runtime::browser::aot_browser_prop(&tgt, prop)
                .unwrap_or_else(|| tgt.get_prop(prop))
        }
        ExprIr::IndexAccess { target, index } => {
            let tgt = eval_expr_env(target, state, env);
            let idx = eval_expr_env(index, state, env);
            match idx {
                StateValue::Text(key) => tgt.get_prop(&key),
                other => {
                    let i = other.as_i64();
                    if i < 0 {
                        StateValue::Null
                    } else {
                        tgt.get_index(i as usize)
                    }
                }
            }
        }
        ExprIr::ArrayMethod {
            target,
            kind,
            item_var,
            index_var,
            acc_var,
            body,
            initial,
        } => {
            let arr_val = eval_expr_env(target, state, env);
            let items = arr_val.items();
            match kind {
                ArrayMethodKind::Includes => {
                    let needle = eval_expr_env(body, state, env);
                    StateValue::Bool(items.contains(&needle))
                }
                ArrayMethodKind::Join => {
                    let sep = eval_expr_env(body, state, env).display();
                    let parts: Vec<String> = items.iter().map(StateValue::display).collect();
                    StateValue::Text(parts.join(&sep))
                }
                ArrayMethodKind::Map => {
                    let mut out = Vec::with_capacity(items.len());
                    for (idx, item) in items.iter().enumerate() {
                        env.push(item_var.clone(), item.clone());
                        if let Some(iv) = index_var {
                            env.push(iv.clone(), StateValue::Int(idx as i64));
                        }
                        out.push(eval_expr_env(body, state, env));
                        if index_var.is_some() {
                            env.pop();
                        }
                        env.pop();
                    }
                    StateValue::Array(out)
                }
                ArrayMethodKind::Filter => {
                    let mut out = Vec::new();
                    for (idx, item) in items.iter().enumerate() {
                        env.push(item_var.clone(), item.clone());
                        if let Some(iv) = index_var {
                            env.push(iv.clone(), StateValue::Int(idx as i64));
                        }
                        if eval_expr_env(body, state, env).as_bool() {
                            out.push(item.clone());
                        }
                        if index_var.is_some() {
                            env.pop();
                        }
                        env.pop();
                    }
                    StateValue::Array(out)
                }
                ArrayMethodKind::Find => {
                    for (idx, item) in items.iter().enumerate() {
                        env.push(item_var.clone(), item.clone());
                        if let Some(iv) = index_var {
                            env.push(iv.clone(), StateValue::Int(idx as i64));
                        }
                        let matched = eval_expr_env(body, state, env).as_bool();
                        if index_var.is_some() {
                            env.pop();
                        }
                        env.pop();
                        if matched {
                            return item.clone();
                        }
                    }
                    StateValue::Null
                }
                ArrayMethodKind::Some => {
                    for (idx, item) in items.iter().enumerate() {
                        env.push(item_var.clone(), item.clone());
                        if let Some(iv) = index_var {
                            env.push(iv.clone(), StateValue::Int(idx as i64));
                        }
                        let matched = eval_expr_env(body, state, env).as_bool();
                        if index_var.is_some() {
                            env.pop();
                        }
                        env.pop();
                        if matched {
                            return StateValue::Bool(true);
                        }
                    }
                    StateValue::Bool(false)
                }
                ArrayMethodKind::Every => {
                    for (idx, item) in items.iter().enumerate() {
                        env.push(item_var.clone(), item.clone());
                        if let Some(iv) = index_var {
                            env.push(iv.clone(), StateValue::Int(idx as i64));
                        }
                        let matched = eval_expr_env(body, state, env).as_bool();
                        if index_var.is_some() {
                            env.pop();
                        }
                        env.pop();
                        if !matched {
                            return StateValue::Bool(false);
                        }
                    }
                    StateValue::Bool(true)
                }
                ArrayMethodKind::Reduce => {
                    let mut acc = initial
                        .as_ref()
                        .map(|i| eval_expr_env(i, state, env))
                        .unwrap_or_else(|| items.first().cloned().unwrap_or(StateValue::Null));
                    let start_idx = if initial.is_some() { 0 } else { 1 };
                    let acc_name = acc_var.as_deref().unwrap_or("acc");
                    for (idx, item) in items.iter().enumerate().skip(start_idx) {
                        env.push(acc_name.to_string(), acc);
                        env.push(item_var.clone(), item.clone());
                        if let Some(iv) = index_var {
                            env.push(iv.clone(), StateValue::Int(idx as i64));
                        }
                        acc = eval_expr_env(body, state, env);
                        if index_var.is_some() {
                            env.pop();
                        }
                        env.pop();
                        env.pop();
                    }
                    acc
                }
            }
        }
        ExprIr::StringMethod { target, kind, args } => {
            let raw = eval_expr_env(target, state, env).display();
            match kind {
                StringMethodKind::Trim => StateValue::Text(raw.trim().to_string()),
                StringMethodKind::ToLowerCase => StateValue::Text(raw.to_lowercase()),
                StringMethodKind::ToUpperCase => StateValue::Text(raw.to_uppercase()),
                StringMethodKind::Includes => {
                    let needle = args
                        .first()
                        .map(|a| eval_expr_env(a, state, env).display())
                        .unwrap_or_default();
                    StateValue::Bool(raw.contains(&needle))
                }
                StringMethodKind::StartsWith => {
                    let prefix = args
                        .first()
                        .map(|a| eval_expr_env(a, state, env).display())
                        .unwrap_or_default();
                    StateValue::Bool(raw.starts_with(&prefix))
                }
                StringMethodKind::Split => {
                    let sep = args
                        .first()
                        .map(|a| eval_expr_env(a, state, env).display())
                        .unwrap_or_default();
                    let parts = raw
                        .split(&sep)
                        .map(|s| StateValue::Text(s.to_string()))
                        .collect();
                    StateValue::Array(parts)
                }
            }
        }
        ExprIr::Template(segs) => StateValue::Text(eval_segments(segs, state, env)),
        ExprIr::JsonParse(inner) => {
            let s = eval_expr_env(inner, state, env).display();
            StateValue::parse_json(&s).unwrap_or(StateValue::Null)
        }
        ExprIr::JsonStringify(inner) => {
            StateValue::Text(eval_expr_env(inner, state, env).to_json())
        }
        ExprIr::LodashOp { op, arg, extra } => {
            let val = eval_expr_env(arg, state, env);
            match op {
                LodashOpKind::Uniq => pingnative_runtime::web_apis::lodash_uniq(&val),
                LodashOpKind::Compact => pingnative_runtime::web_apis::lodash_compact(&val),
                LodashOpKind::Flatten => pingnative_runtime::web_apis::lodash_flatten(&val),
                LodashOpKind::Chunk => {
                    let sz = extra
                        .first()
                        .map(|e| eval_expr_env(e, state, env).as_i64())
                        .unwrap_or(1);
                    pingnative_runtime::web_apis::lodash_chunk(&val, sz)
                }
                LodashOpKind::Capitalize => StateValue::Text(
                    pingnative_runtime::web_apis::lodash_capitalize(&val.display()),
                ),
                LodashOpKind::Clamp => {
                    let lo = extra
                        .first()
                        .map(|e| eval_expr_env(e, state, env).as_i64())
                        .unwrap_or(0);
                    let hi = extra
                        .get(1)
                        .map(|e| eval_expr_env(e, state, env).as_i64())
                        .unwrap_or(0);
                    StateValue::Int(val.as_i64().clamp(lo, hi))
                }
                LodashOpKind::CamelCase => StateValue::Text(
                    pingnative_runtime::web_apis::lodash_camel_case(&val.display()),
                ),
                LodashOpKind::KebabCase => StateValue::Text(
                    pingnative_runtime::web_apis::lodash_kebab_case(&val.display()),
                ),
                LodashOpKind::SnakeCase => StateValue::Text(
                    pingnative_runtime::web_apis::lodash_snake_case(&val.display()),
                ),
                LodashOpKind::Truncate => {
                    let max_len = extra
                        .first()
                        .map(|e| eval_expr_env(e, state, env).as_i64().max(0) as usize)
                        .unwrap_or(30);
                    StateValue::Text(pingnative_runtime::web_apis::lodash_truncate(
                        &val.display(),
                        max_len,
                    ))
                }
                LodashOpKind::Pick => {
                    let keys = extra
                        .first()
                        .map(|e| eval_expr_env(e, state, env))
                        .unwrap_or(StateValue::Null);
                    pingnative_runtime::web_apis::lodash_pick(&val, &keys)
                }
                LodashOpKind::Omit => {
                    let keys = extra
                        .first()
                        .map(|e| eval_expr_env(e, state, env))
                        .unwrap_or(StateValue::Null);
                    pingnative_runtime::web_apis::lodash_omit(&val, &keys)
                }
                LodashOpKind::GroupBy => {
                    let key = extra
                        .first()
                        .map(|e| eval_expr_env(e, state, env).display())
                        .unwrap_or_default();
                    pingnative_runtime::web_apis::lodash_group_by(&val, &key)
                }
                LodashOpKind::SortBy => {
                    let key = extra
                        .first()
                        .map(|e| eval_expr_env(e, state, env).display())
                        .unwrap_or_default();
                    pingnative_runtime::web_apis::lodash_sort_by(&val, &key)
                }
                LodashOpKind::Get => {
                    let path = extra
                        .first()
                        .map(|e| eval_expr_env(e, state, env).display())
                        .unwrap_or_default();
                    let def = extra
                        .get(1)
                        .map(|e| eval_expr_env(e, state, env))
                        .unwrap_or(StateValue::Null);
                    pingnative_runtime::web_apis::lodash_get(&val, &path, def)
                }
            }
        }
        ExprIr::ZodSafeParse {
            schema_json,
            value,
            unwrap_data,
        } => {
            let val = eval_expr_env(value, state, env);
            let res = pingnative_runtime::web_apis::zod_safe_parse_json_spec(schema_json, &val);
            if *unwrap_data {
                res.get_prop("data")
            } else {
                res
            }
        }
        ExprIr::UrlProp {
            url,
            prop,
            query_key,
        } => {
            let u = eval_expr_env(url, state, env).display();
            let Ok(parsed) = pingnative_runtime::web_apis::WebUrl::parse(&u) else {
                return StateValue::Null;
            };
            if prop == "searchParams" {
                parsed
                    .search_params()
                    .get(query_key.as_deref().unwrap_or(""))
                    .map(|v| StateValue::Text(v.to_string()))
                    .unwrap_or(StateValue::Null)
            } else {
                StateValue::Text(match prop.as_str() {
                    "hostname" => parsed.hostname,
                    "protocol" => parsed.protocol,
                    "port" => parsed.port,
                    "host" => parsed.host,
                    "origin" => parsed.origin,
                    "pathname" => parsed.pathname,
                    "search" => parsed.search,
                    "hash" => parsed.hash,
                    _ => parsed.href,
                })
            }
        }
        ExprIr::RandomUuid => StateValue::Text(pingnative_runtime::web_apis::random_uuid_v4()),
        ExprIr::EventValue => state.event_value(),
        ExprIr::UnaryTypeof(inner) => {
            let v = eval_expr_env(inner, state, env);
            if matches!(
                &v,
                StateValue::Text(t)
                    if t.starts_with("__ping_fn__:")
                        || t.starts_with("__pn_fn:")
                        || t.starts_with("__pn_builtin:")
                        || t.starts_with("__pn_ev__:")
                        || t.starts_with("__pn_react_set:")
            ) || matches!(&v, StateValue::Object(m) if m.contains_key("__pn_callable"))
            {
                StateValue::Text("function".into())
            } else {
                StateValue::Text(pingnative_runtime::web_apis::js_typeof(&v).into())
            }
        }
        ExprIr::JsBuiltinCall { name, args } => {
            let eval_args: Vec<StateValue> =
                args.iter().map(|a| eval_expr_env(a, state, env)).collect();
            match name.as_str() {
                "String" => StateValue::Text(
                    eval_args
                        .first()
                        .map(StateValue::display)
                        .unwrap_or_default(),
                ),
                "Number" => eval_args
                    .first()
                    .map(|v| {
                        if let Some(ms) = pingnative_runtime::web_apis::is_js_date_object(v) {
                            StateValue::Int(ms)
                        } else if matches!(v, StateValue::Int(_) | StateValue::Float(_)) {
                            v.clone()
                        } else {
                            v.display()
                                .trim()
                                .parse::<f64>()
                                .map(|f| {
                                    if f.fract() == 0.0 {
                                        StateValue::Int(f as i64)
                                    } else {
                                        StateValue::Float(f)
                                    }
                                })
                                .unwrap_or(StateValue::Int(0))
                        }
                    })
                    .unwrap_or(StateValue::Int(0)),
                "Boolean" => StateValue::Bool(eval_args.first().is_some_and(StateValue::as_bool)),
                "Array.isArray" => {
                    StateValue::Bool(matches!(eval_args.first(), Some(StateValue::Array(_))))
                }
                "Date.new" => pingnative_runtime::web_apis::js_date_new(&eval_args),
                "Date.now" => StateValue::Int(pingnative_runtime::web_apis::js_date_now_ms()),
                "Date.parse" => pingnative_runtime::web_apis::js_date_parse_ms(
                    &eval_args
                        .first()
                        .map(StateValue::display)
                        .unwrap_or_default(),
                )
                .map(StateValue::Int)
                .unwrap_or(StateValue::Null),
                "Date.UTC" => {
                    StateValue::Int(pingnative_runtime::web_apis::js_date_utc_ms(&eval_args))
                }
                "Promise.new" => pingnative_runtime::browser::aot_promise_new(
                    eval_args.first().unwrap_or(&StateValue::Null),
                ),
                "Promise.resolve" => pingnative_runtime::browser::aot_promise_resolve(
                    eval_args.first().unwrap_or(&StateValue::Null),
                ),
                "Promise.reject" => pingnative_runtime::browser::aot_promise_reject(
                    eval_args.first().unwrap_or(&StateValue::Null),
                ),
                "Promise.all" => pingnative_runtime::browser::aot_promise_all(
                    eval_args.first().unwrap_or(&StateValue::Null),
                ),
                "Promise.race" => pingnative_runtime::browser::aot_promise_race(
                    eval_args.first().unwrap_or(&StateValue::Null),
                ),
                "Promise.allSettled" => pingnative_runtime::browser::aot_promise_all_settled(
                    eval_args.first().unwrap_or(&StateValue::Null),
                ),
                "queueMicrotask" => {
                    pingnative_runtime::browser::aot_queue_microtask(
                        eval_args.first().unwrap_or(&StateValue::Null),
                    );
                    StateValue::Null
                }
                "setTimeout" => StateValue::Int(pingnative_runtime::browser::aot_set_timeout(
                    eval_args.first().unwrap_or(&StateValue::Null),
                    eval_args.get(1).map(StateValue::as_f64).unwrap_or(0.0),
                    eval_args.get(2..).unwrap_or(&[]),
                )),
                "clearTimeout" => {
                    pingnative_runtime::browser::aot_clear_timeout(
                        eval_args.first().map(StateValue::as_i64).unwrap_or(0),
                    );
                    StateValue::Null
                }
                other if other.starts_with("Math.") => {
                    pingnative_runtime::web_apis::js_math_call(&other["Math.".len()..], &eval_args)
                }
                other if other.starts_with("Object.") => {
                    pingnative_runtime::web_apis::js_object_call(
                        &other["Object.".len()..],
                        &eval_args,
                    )
                }
                _ => StateValue::Null,
            }
        }
        ExprIr::DateMethod {
            target,
            method,
            args,
        } => {
            let t = eval_expr_env(target, state, env);
            let eval_args: Vec<StateValue> =
                args.iter().map(|a| eval_expr_env(a, state, env)).collect();
            pingnative_runtime::web_apis::js_date_call(&t, method, &eval_args).0
        }
        ExprIr::JsModuleCall { fn_id, args } => {
            let eval_args: Vec<StateValue> =
                args.iter().map(|a| eval_expr_env(a, state, env)).collect();
            if let Some(bundle) = &env.js_bundle {
                crate::js_aot::eval_compiled_js_fn_with_hooks(
                    bundle,
                    *fn_id,
                    &eval_args,
                    env.hook_slots.as_ref(),
                )
            } else {
                StateValue::Null
            }
        }
        ExprIr::JsMethodCall {
            target,
            method,
            args,
        } => {
            let recv = eval_expr_env(target, state, env);
            let eval_args: Vec<StateValue> =
                args.iter().map(|a| eval_expr_env(a, state, env)).collect();
            if recv.get_prop("__type").display() == "Response" && method == "json" {
                let data = recv.get_prop("data");
                if !matches!(data, StateValue::Null) {
                    return data;
                }
                return pingnative_runtime::json::parse_json(&recv.get_prop("body").display())
                    .unwrap_or(StateValue::Null);
            }
            if let Some(bres) =
                pingnative_runtime::browser::aot_browser_method(&recv, method, &eval_args)
            {
                return bres;
            }
            if let Some(bundle) = &env.js_bundle {
                crate::js_aot::eval_compiled_js_method_with_hooks(
                    bundle,
                    &recv,
                    method,
                    &eval_args,
                    env.hook_slots.as_ref(),
                )
            } else {
                StateValue::Null
            }
        }
        ExprIr::WindowObj => pingnative_runtime::browser::aot_window_handle(),
        ExprIr::DocumentObj => pingnative_runtime::browser::aot_document_handle(),
        ExprIr::InstanceofError(inner) => {
            let v = eval_expr_env(inner, state, env);
            StateValue::Bool(
                v.get_prop("__type").display() == "Error"
                    || (matches!(v, StateValue::Text(ref s) if !s.is_empty())),
            )
        }
        ExprIr::RegexReplace {
            target,
            pattern,
            flags,
            replacement,
        } => {
            let t = eval_expr_env(target, state, env).display();
            let repl = eval_expr_env(replacement, state, env).display();
            StateValue::Text(pingnative_runtime::web_apis::js_regex_replace(
                &t, pattern, flags, &repl,
            ))
        }
        ExprIr::RazorpayNew {
            options,
            handler_event,
            ondismiss_event,
        } => {
            let opts = eval_expr_env(options, state, env);
            pingnative_runtime::browser::aot_checkout_new(
                &opts,
                handler_event.map(|(e, _)| e),
                handler_event.and_then(|(_, s)| s),
                *ondismiss_event,
            )
        }
        ExprIr::Binary { op, left, right } => {
            if *op == BinOp::And {
                let l = eval_expr_env(left, state, env);
                if !l.as_bool() {
                    return StateValue::Bool(false);
                }
                return StateValue::Bool(eval_expr_env(right, state, env).as_bool());
            }
            if *op == BinOp::Or {
                let l = eval_expr_env(left, state, env);
                if l.as_bool() {
                    return l;
                }
                return eval_expr_env(right, state, env);
            }
            let l = eval_expr_env(left, state, env);
            let r = eval_expr_env(right, state, env);
            if *op == BinOp::Eq {
                return StateValue::Bool(l == r);
            }
            if *op == BinOp::NotEq {
                return StateValue::Bool(l != r);
            }
            if matches!(op, BinOp::Lt | BinOp::LtEq | BinOp::Gt | BinOp::GtEq) {
                let af = l.as_f64();
                let bf = r.as_f64();
                return StateValue::Bool(match op {
                    BinOp::Lt => af < bf,
                    BinOp::LtEq => af <= bf,
                    BinOp::Gt => af > bf,
                    BinOp::GtEq => af >= bf,
                    _ => false,
                });
            }
            match (op, l, r) {
                (BinOp::Add, StateValue::Text(a), b) => {
                    StateValue::Text(format!("{a}{}", b.display()))
                }
                (BinOp::Add, a, StateValue::Text(b)) => {
                    StateValue::Text(format!("{}{b}", a.display()))
                }
                (BinOp::Add, StateValue::Float(a), StateValue::Float(b)) => {
                    StateValue::Float(a + b)
                }
                (BinOp::Sub, StateValue::Float(a), StateValue::Float(b)) => {
                    StateValue::Float(a - b)
                }
                (BinOp::Mul, StateValue::Float(a), StateValue::Float(b)) => {
                    StateValue::Float(a * b)
                }
                (BinOp::Div, StateValue::Float(a), StateValue::Float(b)) => {
                    StateValue::Float(if b != 0.0 { a / b } else { 0.0 })
                }
                (op, a, b) => {
                    let ai = a.as_i64();
                    let bi = b.as_i64();
                    let res = match op {
                        BinOp::Add => ai + bi,
                        BinOp::Sub => ai - bi,
                        BinOp::Mul => ai * bi,
                        BinOp::Div => {
                            if bi != 0 {
                                ai / bi
                            } else {
                                0
                            }
                        }
                        BinOp::Mod => {
                            if bi != 0 {
                                ai % bi
                            } else {
                                0
                            }
                        }
                        BinOp::And
                        | BinOp::Or
                        | BinOp::Eq
                        | BinOp::NotEq
                        | BinOp::Lt
                        | BinOp::LtEq
                        | BinOp::Gt
                        | BinOp::GtEq => 0,
                    };
                    StateValue::Int(res)
                }
            }
        }
    }
}
