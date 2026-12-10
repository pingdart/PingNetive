//! Intermediate Representation (IR) for AOT-compilable TSX components.

use pingnative_runtime::{StateValue, SystemBarStyle, VirtualKind};

#[derive(Debug, Clone, PartialEq)]
pub enum ArrayItemIr {
    Value(ExprIr),
    Spread(ExprIr),
}

#[derive(Debug, Clone, PartialEq)]
pub enum ObjectEntryIr {
    Prop(String, ExprIr),
    Spread(ExprIr),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArrayMethodKind {
    Map,
    Filter,
    Find,
    Some,
    Every,
    Reduce,
    Includes,
    Join,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StringMethodKind {
    Trim,
    ToLowerCase,
    ToUpperCase,
    Includes,
    StartsWith,
    Split,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LodashOpKind {
    Uniq,
    Compact,
    Flatten,
    Chunk,
    Capitalize,
    Clamp,
    CamelCase,
    KebabCase,
    SnakeCase,
    Truncate,
    Pick,
    Omit,
    GroupBy,
    SortBy,
    Get,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouterPropKind {
    Pathname,
    Param(String),
    SearchParam(String),
    CanGoBack,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExprIr {
    Literal(StateValue),
    StateRef(usize),
    RefGet(usize),
    LocalVar(String),
    OsProp(String),
    UnaryNot(Box<ExprIr>),
    UnaryNeg(Box<ExprIr>),
    Binary {
        op: BinOp,
        left: Box<ExprIr>,
        right: Box<ExprIr>,
    },
    Ternary {
        cond: Box<ExprIr>,
        then_expr: Box<ExprIr>,
        else_expr: Box<ExprIr>,
    },
    Nullish {
        left: Box<ExprIr>,
        right: Box<ExprIr>,
    },
    StorGet {
        key: Box<ExprIr>,
        default: Box<ExprIr>,
    },
    StorHas {
        key: Box<ExprIr>,
    },
    NativeAvailable {
        module: String,
    },
    NativeCall {
        module: String,
        method: String,
        arg: Box<ExprIr>,
    },
    StrLen(Box<ExprIr>),
    ArrayLit(Vec<ArrayItemIr>),
    ObjectLit(Vec<ObjectEntryIr>),
    PropAccess {
        target: Box<ExprIr>,
        prop: String,
    },
    IndexAccess {
        target: Box<ExprIr>,
        index: Box<ExprIr>,
    },
    ArrayMethod {
        target: Box<ExprIr>,
        kind: ArrayMethodKind,
        item_var: String,
        index_var: Option<String>,
        acc_var: Option<String>,
        body: Box<ExprIr>,
        initial: Option<Box<ExprIr>>,
    },
    StringMethod {
        target: Box<ExprIr>,
        kind: StringMethodKind,
        args: Vec<ExprIr>,
    },
    Template(Vec<TextSegmentIr>),
    JsonParse(Box<ExprIr>),
    JsonStringify(Box<ExprIr>),
    LodashOp {
        op: LodashOpKind,
        arg: Box<ExprIr>,
        extra: Vec<ExprIr>,
    },
    ZodSafeParse {
        schema_json: String,
        value: Box<ExprIr>,
        unwrap_data: bool,
    },
    UrlProp {
        url: Box<ExprIr>,
        prop: String,
        query_key: Option<String>,
    },
    RandomUuid,
    RouterProp(RouterPropKind),
    EventValue,
    UnaryTypeof(Box<ExprIr>),
    JsBuiltinCall {
        name: String,
        args: Vec<ExprIr>,
    },
    DateMethod {
        target: Box<ExprIr>,
        method: String,
        args: Vec<ExprIr>,
    },
    JsModuleCall {
        fn_id: usize,
        args: Vec<ExprIr>,
    },
    JsMethodCall {
        target: Box<ExprIr>,
        method: String,
        args: Vec<ExprIr>,
    },
    WindowObj,
    DocumentObj,
    InstanceofError(Box<ExprIr>),
    RegexReplace {
        target: Box<ExprIr>,
        pattern: String,
        flags: String,
        replacement: Box<ExprIr>,
    },
    RazorpayNew {
        options: Box<ExprIr>,
        handler_event: Option<(u32, Option<usize>)>,
        ondismiss_event: Option<u32>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    And,
    Or,
    Eq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StateHookIr {
    pub slot: usize,
    pub var_name: String,
    pub setter_name: String,
    pub initial: StateValue,
    pub initial_expr: Option<ExprIr>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RefHookIr {
    pub slot: usize,
    pub var_name: String,
    pub initial: StateValue,
    pub initial_expr: Option<ExprIr>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EffectIr {
    pub slot: usize,
    pub deps: Option<Vec<ExprIr>>,
    pub actions: Vec<HandlerActionIr>,
    pub cleanup: Vec<HandlerActionIr>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum HandlerActionIr {
    SetState {
        slot: usize,
        value: ExprIr,
    },
    UpdateState {
        slot: usize,
        prev_var: String,
        value: ExprIr,
    },
    PushArrayState {
        slot: usize,
        item: ExprIr,
    },
    SetRef {
        slot: usize,
        value: ExprIr,
    },
    StorSet {
        key: ExprIr,
        value: ExprIr,
    },
    StorRemove {
        key: ExprIr,
    },
    StorClear,
    NativeCall {
        module: String,
        method: String,
        arg: ExprIr,
    },
    NativeAsyncToSlot {
        module: String,
        method: String,
        arg: ExprIr,
        target_slot: usize,
        resolve_event: Option<u32>,
        reject_event: Option<u32>,
    },
    DispatchEvent(u32),
    NavPush(ExprIr),
    NavReplace(ExprIr),
    NavBack,
    EvalExpr(ExprIr),
    Return,
    BrowserSetProp {
        target: ExprIr,
        path: Vec<String>,
        value: ExprIr,
    },
    CheckoutOn {
        target: ExprIr,
        event_name: String,
        callback_event: u32,
        param_slot: Option<usize>,
    },
    If {
        cond: ExprIr,
        then_actions: Vec<HandlerActionIr>,
        else_actions: Vec<HandlerActionIr>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct EventHandlerIr {
    pub id: u32,
    pub actions: Vec<HandlerActionIr>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TextSegmentIr {
    Literal(String),
    Expr(ExprIr),
}

#[derive(Debug, Clone, PartialEq)]
pub struct JsxRepeatIr {
    pub items: ExprIr,
    pub item_var: String,
    pub index_var: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct JsxVirtualIr {
    pub kind: VirtualKind,
    pub data_expr: ExprIr,
    pub item_var: String,
    pub index_var: Option<String>,
    pub render_item: Box<JsxNodeIr>,
    pub key_extractor: Option<ExprIr>,
    pub estimated_item_size: f32,
    pub overscan: usize,
    pub horizontal: bool,
    pub columns: usize,
    pub gap: f32,
    pub end_reached_threshold: f32,
    pub on_end_reached: Option<u32>,
    pub section_var: Option<String>,
    pub render_section_header: Option<Box<JsxNodeIr>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortalMetaIr {
    pub kind: String,
    pub layer: i32,
    pub trap_focus: bool,
    pub close_on_escape: bool,
    pub close_on_outside_click: bool,
    pub on_dismiss: Option<u32>,
}

impl Default for PortalMetaIr {
    fn default() -> Self {
        Self {
            kind: "portal".into(),
            layer: 50,
            trap_focus: true,
            close_on_escape: true,
            close_on_outside_click: true,
            on_dismiss: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct JsxNodeIr {
    pub id: u32,
    pub dom_id: Option<String>,
    pub key_expr: Option<ExprIr>,
    pub tag: String,
    pub class_name: String,
    pub class_segments: Vec<TextSegmentIr>,
    pub on_click: Option<u32>,
    pub input_slot: Option<usize>,
    pub on_change: Option<u32>,
    pub on_submit: Option<u32>,
    pub is_password: bool,
    pub placeholder: Option<String>,
    pub navigate_to: Option<String>,
    pub navigate_href: Vec<TextSegmentIr>,
    pub image_src: Vec<TextSegmentIr>,
    pub svg_markup: Option<String>,
    pub condition: Option<ExprIr>,
    pub repeat: Option<JsxRepeatIr>,
    pub system_bar: Option<SystemBarStyle>,
    pub portal: Option<PortalMetaIr>,
    pub virtual_list: Option<JsxVirtualIr>,
    pub text_segments: Vec<TextSegmentIr>,
    pub children: Vec<JsxNodeIr>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JsSemanticsMode {
    #[default]
    Legacy,
    Heap,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ComponentIr {
    pub name: String,
    pub js_semantics: JsSemanticsMode,
    pub states: Vec<StateHookIr>,
    pub refs: Vec<RefHookIr>,
    pub effects: Vec<EffectIr>,
    pub events: Vec<EventHandlerIr>,
    pub js_bundle: crate::js_aot::JsAotBundle,
    pub root: JsxNodeIr,
}

impl ComponentIr {
    /// Returns a copy with all reactive state slot indices shifted by `offset`
    /// so multiple compiled routes/components can share a single `StateStore` safely.
    pub fn with_slot_offset(&self, offset: usize) -> Self {
        if offset == 0 {
            return self.clone();
        }
        let mut cloned = self.clone();
        for hook in &mut cloned.states {
            hook.slot += offset;
            if let Some(expr) = &mut hook.initial_expr {
                offset_expr_slots(expr, offset);
            }
        }
        for r in &mut cloned.refs {
            r.slot += offset;
            if let Some(expr) = &mut r.initial_expr {
                offset_expr_slots(expr, offset);
            }
        }
        for eff in &mut cloned.effects {
            eff.slot += offset;
            if let Some(deps) = &mut eff.deps {
                for dep in deps {
                    offset_expr_slots(dep, offset);
                }
            }
            offset_actions_slots(&mut eff.actions, offset);
            offset_actions_slots(&mut eff.cleanup, offset);
        }
        for ev in &mut cloned.events {
            offset_actions_slots(&mut ev.actions, offset);
        }
        offset_node_slots(&mut cloned.root, offset);
        cloned
    }

    /// Returns a copy with all event handler IDs shifted by `event_offset`
    /// so independent components (e.g. Navbar + active Page) can share a dispatch bus.
    pub fn with_event_offset(&self, event_offset: u32) -> Self {
        if event_offset == 0 {
            return self.clone();
        }
        let mut cloned = self.clone();
        for eff in &mut cloned.effects {
            offset_actions_events(&mut eff.actions, event_offset);
            offset_actions_events(&mut eff.cleanup, event_offset);
        }
        for ev in &mut cloned.events {
            ev.id += event_offset;
            offset_actions_events(&mut ev.actions, event_offset);
        }
        offset_node_events(&mut cloned.root, event_offset);
        cloned
    }
}

fn offset_actions_events(actions: &mut [HandlerActionIr], event_offset: u32) {
    for action in actions {
        match action {
            HandlerActionIr::NativeAsyncToSlot {
                resolve_event,
                reject_event,
                ..
            } => {
                if let Some(ev) = resolve_event {
                    *ev += event_offset;
                }
                if let Some(ev) = reject_event {
                    *ev += event_offset;
                }
            }
            HandlerActionIr::DispatchEvent(ev) => *ev += event_offset,
            HandlerActionIr::CheckoutOn { callback_event, .. } => *callback_event += event_offset,
            HandlerActionIr::If {
                then_actions,
                else_actions,
                ..
            } => {
                offset_actions_events(then_actions, event_offset);
                offset_actions_events(else_actions, event_offset);
            }
            _ => {}
        }
    }
}

fn offset_node_events(node: &mut JsxNodeIr, event_offset: u32) {
    if let Some(ev) = &mut node.on_click {
        *ev += event_offset;
    }
    if let Some(ev) = &mut node.on_change {
        *ev += event_offset;
    }
    if let Some(ev) = &mut node.on_submit {
        *ev += event_offset;
    }
    if let Some(p) = &mut node.portal {
        if let Some(ev) = &mut p.on_dismiss {
            *ev += event_offset;
        }
    }
    if let Some(v) = &mut node.virtual_list {
        if let Some(ev) = &mut v.on_end_reached {
            *ev += event_offset;
        }
        offset_node_events(&mut v.render_item, event_offset);
        if let Some(hdr) = &mut v.render_section_header {
            offset_node_events(hdr, event_offset);
        }
    }
    for child in &mut node.children {
        offset_node_events(child, event_offset);
    }
}

fn offset_node_slots(node: &mut JsxNodeIr, offset: usize) {
    if let Some(v) = &mut node.virtual_list {
        offset_expr_slots(&mut v.data_expr, offset);
        if let Some(k) = &mut v.key_extractor {
            offset_expr_slots(k, offset);
        }
        offset_node_slots(&mut v.render_item, offset);
        if let Some(hdr) = &mut v.render_section_header {
            offset_node_slots(hdr, offset);
        }
    }
    if let Some(slot) = &mut node.input_slot {
        *slot += offset;
    }
    if let Some(key) = &mut node.key_expr {
        offset_expr_slots(key, offset);
    }
    if let Some(cond) = &mut node.condition {
        offset_expr_slots(cond, offset);
    }
    if let Some(rep) = &mut node.repeat {
        offset_expr_slots(&mut rep.items, offset);
    }
    for seg in &mut node.class_segments {
        if let TextSegmentIr::Expr(e) = seg {
            offset_expr_slots(e, offset);
        }
    }
    for seg in &mut node.navigate_href {
        if let TextSegmentIr::Expr(e) = seg {
            offset_expr_slots(e, offset);
        }
    }
    for seg in &mut node.image_src {
        if let TextSegmentIr::Expr(e) = seg {
            offset_expr_slots(e, offset);
        }
    }
    for seg in &mut node.text_segments {
        if let TextSegmentIr::Expr(e) = seg {
            offset_expr_slots(e, offset);
        }
    }
    for child in &mut node.children {
        offset_node_slots(child, offset);
    }
}

fn offset_actions_slots(actions: &mut [HandlerActionIr], offset: usize) {
    for action in actions {
        match action {
            HandlerActionIr::SetState { slot, value }
            | HandlerActionIr::UpdateState { slot, value, .. } => {
                *slot += offset;
                offset_expr_slots(value, offset);
            }
            HandlerActionIr::PushArrayState { slot, item } => {
                *slot += offset;
                offset_expr_slots(item, offset);
            }
            HandlerActionIr::SetRef { slot, value } => {
                *slot += offset;
                offset_expr_slots(value, offset);
            }
            HandlerActionIr::StorSet { key, value } => {
                offset_expr_slots(key, offset);
                offset_expr_slots(value, offset);
            }
            HandlerActionIr::StorRemove { key } => offset_expr_slots(key, offset),
            HandlerActionIr::StorClear
            | HandlerActionIr::DispatchEvent(_)
            | HandlerActionIr::NavBack => {}
            HandlerActionIr::NavPush(expr) | HandlerActionIr::NavReplace(expr) => {
                offset_expr_slots(expr, offset);
            }
            HandlerActionIr::EvalExpr(expr) => {
                offset_expr_slots(expr, offset);
            }
            HandlerActionIr::Return => {}
            HandlerActionIr::BrowserSetProp { target, value, .. } => {
                offset_expr_slots(target, offset);
                offset_expr_slots(value, offset);
            }
            HandlerActionIr::CheckoutOn {
                target, param_slot, ..
            } => {
                offset_expr_slots(target, offset);
                if let Some(s) = param_slot {
                    *s += offset;
                }
            }
            HandlerActionIr::NativeCall { arg, .. } => offset_expr_slots(arg, offset),
            HandlerActionIr::NativeAsyncToSlot {
                arg, target_slot, ..
            } => {
                *target_slot += offset;
                offset_expr_slots(arg, offset);
            }
            HandlerActionIr::If {
                cond,
                then_actions,
                else_actions,
            } => {
                offset_expr_slots(cond, offset);
                offset_actions_slots(then_actions, offset);
                offset_actions_slots(else_actions, offset);
            }
        }
    }
}

pub fn offset_expr_slots(expr: &mut ExprIr, offset: usize) {
    if offset == 0 {
        return;
    }
    match expr {
        ExprIr::Literal(_)
        | ExprIr::LocalVar(_)
        | ExprIr::OsProp(_)
        | ExprIr::NativeAvailable { .. }
        | ExprIr::RouterProp(_)
        | ExprIr::RandomUuid
        | ExprIr::EventValue
        | ExprIr::WindowObj
        | ExprIr::DocumentObj => {}
        ExprIr::InstanceofError(inner) => offset_expr_slots(inner, offset),
        ExprIr::RegexReplace {
            target,
            replacement,
            ..
        } => {
            offset_expr_slots(target, offset);
            offset_expr_slots(replacement, offset);
        }
        ExprIr::RazorpayNew {
            options,
            handler_event,
            ..
        } => {
            offset_expr_slots(options, offset);
            if let Some((_, Some(s))) = handler_event {
                *s += offset;
            }
        }
        ExprIr::StateRef(slot) | ExprIr::RefGet(slot) => *slot += offset,
        ExprIr::UnaryNot(inner)
        | ExprIr::UnaryNeg(inner)
        | ExprIr::StrLen(inner)
        | ExprIr::JsonParse(inner)
        | ExprIr::JsonStringify(inner)
        | ExprIr::ZodSafeParse { value: inner, .. }
        | ExprIr::UrlProp { url: inner, .. } => offset_expr_slots(inner, offset),
        ExprIr::LodashOp { arg, extra, .. } => {
            offset_expr_slots(arg, offset);
            for e in extra {
                offset_expr_slots(e, offset);
            }
        }
        ExprIr::Binary { left, right, .. } | ExprIr::Nullish { left, right } => {
            offset_expr_slots(left, offset);
            offset_expr_slots(right, offset);
        }
        ExprIr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            offset_expr_slots(cond, offset);
            offset_expr_slots(then_expr, offset);
            offset_expr_slots(else_expr, offset);
        }
        ExprIr::StorGet { key, default } => {
            offset_expr_slots(key, offset);
            offset_expr_slots(default, offset);
        }
        ExprIr::StorHas { key } => offset_expr_slots(key, offset),
        ExprIr::NativeCall { arg, .. } => offset_expr_slots(arg, offset),
        ExprIr::ArrayLit(items) => {
            for item in items {
                match item {
                    ArrayItemIr::Value(e) | ArrayItemIr::Spread(e) => offset_expr_slots(e, offset),
                }
            }
        }
        ExprIr::ObjectLit(entries) => {
            for entry in entries {
                match entry {
                    ObjectEntryIr::Prop(_, e) | ObjectEntryIr::Spread(e) => {
                        offset_expr_slots(e, offset);
                    }
                }
            }
        }
        ExprIr::PropAccess { target, .. } => offset_expr_slots(target, offset),
        ExprIr::IndexAccess { target, index } => {
            offset_expr_slots(target, offset);
            offset_expr_slots(index, offset);
        }
        ExprIr::ArrayMethod {
            target,
            body,
            initial,
            ..
        } => {
            offset_expr_slots(target, offset);
            offset_expr_slots(body, offset);
            if let Some(init) = initial {
                offset_expr_slots(init, offset);
            }
        }
        ExprIr::StringMethod { target, args, .. } => {
            offset_expr_slots(target, offset);
            for a in args {
                offset_expr_slots(a, offset);
            }
        }
        ExprIr::Template(segs) => {
            for seg in segs {
                if let TextSegmentIr::Expr(e) = seg {
                    offset_expr_slots(e, offset);
                }
            }
        }
        ExprIr::UnaryTypeof(inner) => offset_expr_slots(inner, offset),
        ExprIr::JsBuiltinCall { args, .. } | ExprIr::JsModuleCall { args, .. } => {
            for a in args {
                offset_expr_slots(a, offset);
            }
        }
        ExprIr::DateMethod { target, args, .. } | ExprIr::JsMethodCall { target, args, .. } => {
            offset_expr_slots(target, offset);
            for a in args {
                offset_expr_slots(a, offset);
            }
        }
    }
}
