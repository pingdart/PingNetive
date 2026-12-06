//! Executes compiled `ComponentIr` directly on `PingRuntime` for fast `dev desktop` preview.

use pingnative_runtime::{EventId, NativeApp, RenderNode, StateStore, StateValue};

use crate::ir::{BinOp, ComponentIr, ExprIr, HandlerActionIr, JsxNodeIr, TextSegmentIr};

pub struct IrNativeApp {
    pub ir: ComponentIr,
}

impl IrNativeApp {
    pub fn new(ir: ComponentIr) -> Self {
        Self { ir }
    }

    /// Renders the compiled component tree while binding `<Link href="...">` navigation events
    /// and optionally highlighting the currently active nav item.
    pub fn render_with_navigation(
        &self,
        state: &StateStore,
        route_paths: &[String],
        active_route: Option<&str>,
    ) -> RenderNode {
        build_render_node(&self.ir.root, state, Some((route_paths, active_route)))
    }
}

impl NativeApp for IrNativeApp {
    fn init_state(&self, state: &mut StateStore) {
        for hook in &self.ir.states {
            let init_val = match &hook.initial_expr {
                Some(expr) => eval_expr(expr, state),
                None => hook.initial.clone(),
            };
            state.init_slot(hook.slot, init_val);
        }
    }

    fn render(&self, state: &StateStore) -> RenderNode {
        build_render_node(&self.ir.root, state, None)
    }

    fn dispatch(&mut self, event: EventId, state: &mut StateStore) {
        if let Some(handler) = self.ir.events.iter().find(|e| e.id == event.0) {
            exec_actions(&handler.actions, state);
        }
    }
}

fn exec_actions(actions: &[HandlerActionIr], state: &mut StateStore) {
    for action in actions {
        match action {
            HandlerActionIr::SetState { slot, value } => {
                let next_val = eval_expr(value, state);
                state.set(*slot, next_val);
            }
            HandlerActionIr::StorSet { key, value } => {
                let k = eval_expr(key, state).display();
                let v = eval_expr(value, state);
                state.stor_set(&k, v);
            }
            HandlerActionIr::StorRemove { key } => {
                let k = eval_expr(key, state).display();
                state.stor_remove(&k);
            }
            HandlerActionIr::StorClear => state.stor_clear(),
            HandlerActionIr::NativeCall {
                module,
                method,
                arg,
            } => {
                let a = eval_expr(arg, state).display();
                state.native_call(module, method, &a);
            }
            HandlerActionIr::NativeAsyncToSlot {
                module,
                method,
                arg,
                target_slot,
                reject_event,
            } => {
                let a = eval_expr(arg, state).display();
                state.native_call_async_with_catch(module, method, &a, *target_slot, *reject_event);
            }
            HandlerActionIr::If {
                cond,
                then_actions,
                else_actions,
            } => {
                if eval_expr(cond, state).as_bool() {
                    exec_actions(then_actions, state);
                } else {
                    exec_actions(else_actions, state);
                }
            }
        }
    }
}

fn build_render_node(
    ir: &JsxNodeIr,
    state: &StateStore,
    nav: Option<(&[String], Option<&str>)>,
) -> RenderNode {
    let mut class_name = if ir.class_segments.is_empty() {
        ir.class_name.clone()
    } else {
        let mut out = String::new();
        for seg in &ir.class_segments {
            match seg {
                TextSegmentIr::Literal(s) => out.push_str(s),
                TextSegmentIr::Expr(e) => out.push_str(&eval_expr(e, state).display()),
            }
        }
        out
    };
    let mut nav_event: Option<EventId> = None;
    if let (Some(href), Some((routes, active_route_opt))) = (&ir.navigate_to, nav) {
        if let Some(idx) = routes.iter().position(|p| p == href) {
            nav_event = Some(EventId(9000 + idx as u32));
        }
        // Apply active pill styling on leaf nav `<Link>` nodes when active_route is provided.
        if let Some(active_route) = active_route_opt {
            if ir.children.is_empty() {
                if href == active_route {
                    if !class_name.contains("bg-") {
                        class_name.push_str(" bg-blue-600");
                    }
                    if !class_name.contains("text-white") {
                        class_name.push_str(" text-white");
                    }
                    if !class_name.contains("font-bold") && !class_name.contains("font-semibold") {
                        class_name.push_str(" font-semibold");
                    }
                } else if !class_name.contains("text-") {
                    class_name.push_str(" text-slate-600");
                }
            }
        }
    }

    let mut node = RenderNode::element(ir.id, &ir.tag, &class_name);
    if !ir.text_segments.is_empty() {
        let mut out = String::new();
        for seg in &ir.text_segments {
            match seg {
                TextSegmentIr::Literal(s) => out.push_str(s),
                TextSegmentIr::Expr(e) => out.push_str(&eval_expr(e, state).display()),
            }
        }
        node = node.with_text(out);
    }
    if let Some(ev) = nav_event.or(ir.on_click.map(EventId)) {
        node = node.with_on_click(ev);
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
    let children = ir
        .children
        .iter()
        .filter(|c| {
            c.condition
                .as_ref()
                .map(|cond| eval_expr(cond, state).as_bool())
                .unwrap_or(true)
        })
        .map(|c| build_render_node(c, state, nav))
        .collect();
    node.with_children(children)
}

pub fn eval_expr(expr: &ExprIr, state: &StateStore) -> StateValue {
    match expr {
        ExprIr::Literal(v) => v.clone(),
        ExprIr::StateRef(slot) => state.get(*slot).clone(),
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
        ExprIr::UnaryNot(inner) => StateValue::Bool(!eval_expr(inner, state).as_bool()),
        ExprIr::UnaryNeg(inner) => match eval_expr(inner, state) {
            StateValue::Int(i) => StateValue::Int(-i),
            StateValue::Float(f) => StateValue::Float(-f),
            other => StateValue::Int(-other.as_i64()),
        },
        ExprIr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            if eval_expr(cond, state).as_bool() {
                eval_expr(then_expr, state)
            } else {
                eval_expr(else_expr, state)
            }
        }
        ExprIr::StorGet { key, default } => {
            let k = eval_expr(key, state).display();
            let d = eval_expr(default, state);
            state.stor_get(&k, d)
        }
        ExprIr::StorHas { key } => {
            let k = eval_expr(key, state).display();
            StateValue::Bool(state.stor_has(&k))
        }
        ExprIr::NativeAvailable { module } => StateValue::Bool(state.native_available(module)),
        ExprIr::NativeCall {
            module,
            method,
            arg,
        } => {
            let a = eval_expr(arg, state).display();
            state.native_query(module, method, &a)
        }
        ExprIr::StrLen(inner) => {
            StateValue::Int(eval_expr(inner, state).display().chars().count() as i64)
        }
        ExprIr::EventValue => state.event_value(),
        ExprIr::Binary { op, left, right } => {
            if *op == BinOp::And {
                let l = eval_expr(left, state);
                if !l.as_bool() {
                    return StateValue::Bool(false);
                }
                return StateValue::Bool(eval_expr(right, state).as_bool());
            }
            if *op == BinOp::Or {
                let l = eval_expr(left, state);
                if l.as_bool() {
                    return StateValue::Bool(true);
                }
                return StateValue::Bool(eval_expr(right, state).as_bool());
            }
            let l = eval_expr(left, state);
            let r = eval_expr(right, state);
            if *op == BinOp::Eq {
                return StateValue::Bool(l == r);
            }
            if *op == BinOp::NotEq {
                return StateValue::Bool(l != r);
            }
            if matches!(op, BinOp::Lt | BinOp::LtEq | BinOp::Gt | BinOp::GtEq) {
                let ai = l.as_i64();
                let bi = r.as_i64();
                return StateValue::Bool(match op {
                    BinOp::Lt => ai < bi,
                    BinOp::LtEq => ai <= bi,
                    BinOp::Gt => ai > bi,
                    BinOp::GtEq => ai >= bi,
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
