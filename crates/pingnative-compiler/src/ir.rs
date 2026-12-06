//! Intermediate Representation (IR) for AOT-compilable TSX components.

use pingnative_runtime::{StateValue, SystemBarStyle};

#[derive(Debug, Clone, PartialEq)]
pub enum ExprIr {
    Literal(StateValue),
    StateRef(usize),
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
    EventValue,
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
pub enum HandlerActionIr {
    SetState {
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
        reject_event: Option<u32>,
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
pub struct JsxNodeIr {
    pub id: u32,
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
    pub condition: Option<ExprIr>,
    pub system_bar: Option<SystemBarStyle>,
    pub text_segments: Vec<TextSegmentIr>,
    pub children: Vec<JsxNodeIr>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ComponentIr {
    pub name: String,
    pub states: Vec<StateHookIr>,
    pub events: Vec<EventHandlerIr>,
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
                reject_event: Some(ev),
                ..
            } => {
                *ev += event_offset;
            }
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
    for child in &mut node.children {
        offset_node_events(child, event_offset);
    }
}

fn offset_node_slots(node: &mut JsxNodeIr, offset: usize) {
    if let Some(slot) = &mut node.input_slot {
        *slot += offset;
    }
    if let Some(cond) = &mut node.condition {
        offset_expr_slots(cond, offset);
    }
    for seg in &mut node.class_segments {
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
            HandlerActionIr::SetState { slot, value } => {
                *slot += offset;
                offset_expr_slots(value, offset);
            }
            HandlerActionIr::StorSet { key, value } => {
                offset_expr_slots(key, offset);
                offset_expr_slots(value, offset);
            }
            HandlerActionIr::StorRemove { key } => offset_expr_slots(key, offset),
            HandlerActionIr::StorClear => {}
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

fn offset_expr_slots(expr: &mut ExprIr, offset: usize) {
    match expr {
        ExprIr::Literal(_) | ExprIr::OsProp(_) => {}
        ExprIr::StateRef(slot) => *slot += offset,
        ExprIr::UnaryNot(inner) | ExprIr::UnaryNeg(inner) => offset_expr_slots(inner, offset),
        ExprIr::Binary { left, right, .. } => {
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
        ExprIr::NativeAvailable { .. } | ExprIr::EventValue => {}
        ExprIr::NativeCall { arg, .. } | ExprIr::StrLen(arg) => offset_expr_slots(arg, offset),
    }
}
