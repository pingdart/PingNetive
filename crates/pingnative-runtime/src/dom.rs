//! Native Document, Element, CSS Selector & MutationObserver Model (`Phase 13.7`)
//!
//! Zero-WebView native DOM tree backed by `pingnative_css` computed properties and
//! batched `MutationObserver` records.

use std::collections::{BTreeMap, HashSet};

use pingnative_css::{
    apply_css_declaration, compute_specificity, eval_css_media, parse_tag_with_classes,
    resolve_css_vars, CssRule, CssSpecificity, CssStyleSheet, PseudoState, Style,
};

use crate::StateValue;

pub const DOC_ID: i64 = 0;
pub const HTML_ID: i64 = 1;
pub const BODY_ID: i64 = 2;
pub const HEAD_ID: i64 = 3;
pub const ROOT_ID: i64 = 4;

#[derive(Debug, Clone, PartialEq)]
pub struct DomListener {
    pub callback: StateValue,
    pub capture: bool,
    pub once: bool,
    pub passive: bool,
}

pub fn parse_listener_options(opts: Option<&StateValue>) -> (bool, bool, bool) {
    match opts {
        Some(StateValue::Bool(b)) => (*b, false, false),
        Some(StateValue::Object(m)) => (
            m.get("capture").is_some_and(StateValue::as_bool),
            m.get("once").is_some_and(StateValue::as_bool),
            m.get("passive").is_some_and(StateValue::as_bool),
        ),
        _ => (false, false, false),
    }
}

#[derive(Debug, Clone)]
pub struct DomNode {
    pub id: i64,
    pub node_type: u8, // 1 Element, 3 Text, 9 Document, 11 DocumentFragment
    pub tag: String,
    pub namespace: Option<String>,
    pub dom_id_attr: Option<String>,
    pub class_list: Vec<String>,
    pub attributes: BTreeMap<String, String>,
    pub inline_style: BTreeMap<String, String>,
    pub text_content: Option<String>,
    pub parent: Option<i64>,
    pub children: Vec<i64>,
    pub listeners: BTreeMap<String, Vec<DomListener>>,
    pub scroll_left: f64,
    pub scroll_top: f64,
}

impl DomNode {
    fn element(id: i64, tag: &str, namespace: Option<String>, parent: Option<i64>) -> Self {
        Self {
            id,
            node_type: 1,
            tag: tag.to_ascii_lowercase(),
            namespace,
            dom_id_attr: None,
            class_list: Vec::new(),
            attributes: BTreeMap::new(),
            inline_style: BTreeMap::new(),
            text_content: None,
            parent,
            children: Vec::new(),
            listeners: BTreeMap::new(),
            scroll_left: 0.0,
            scroll_top: 0.0,
        }
    }

    pub fn node_name(&self) -> String {
        match self.node_type {
            3 => "#text".to_string(),
            9 => "#document".to_string(),
            11 => "#document-fragment".to_string(),
            _ => self.tag.to_ascii_uppercase(),
        }
    }

    pub fn computed_style_props(&self, rect: Option<(f64, f64)>) -> BTreeMap<String, String> {
        let cls = self.class_list.join(" ");
        let parsed: Style = parse_tag_with_classes(&self.tag, &cls);
        let mut props = crate::browser::style_to_computed_props(
            &self.tag,
            &parsed,
            rect.map(|r| r.0),
            rect.map(|r| r.1),
        );
        for (k, v) in &self.inline_style {
            props.insert(k.clone(), v.clone());
        }
        props
    }
}

#[derive(Debug, Clone)]
pub enum DomMutationKind {
    ChildList {
        added: Vec<i64>,
        removed: Vec<i64>,
        prev_sibling: Option<i64>,
        next_sibling: Option<i64>,
    },
    Attributes {
        attr_name: String,
        old_value: Option<String>,
    },
    CharacterData {
        old_value: Option<String>,
    },
}

#[derive(Debug, Clone)]
pub struct DomMutationEvent {
    pub target_id: i64,
    pub kind: DomMutationKind,
}

pub struct DomTree {
    nodes: BTreeMap<i64, DomNode>,
    next_id: i64,
    focused_id: Option<i64>,
    hovered_id: Option<i64>,
    active_id: Option<i64>,
    stylesheets: BTreeMap<i64, CssStyleSheet>,
    style_node_sheets: BTreeMap<i64, i64>,
    adopted_stylesheets: Vec<i64>,
    next_sheet_id: i64,
}

impl std::fmt::Debug for DomTree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DomTree")
            .field("node_count", &self.nodes.len())
            .field("focused_id", &self.focused_id)
            .finish()
    }
}

impl Default for DomTree {
    fn default() -> Self {
        Self::new()
    }
}

impl DomTree {
    pub fn new() -> Self {
        let mut nodes = BTreeMap::new();
        let mut doc = DomNode {
            id: DOC_ID,
            node_type: 9,
            tag: "#document".into(),
            namespace: None,
            dom_id_attr: None,
            class_list: Vec::new(),
            attributes: BTreeMap::new(),
            inline_style: BTreeMap::new(),
            text_content: None,
            parent: None,
            children: vec![HTML_ID],
            listeners: BTreeMap::new(),
            scroll_left: 0.0,
            scroll_top: 0.0,
        };
        doc.parent = None;
        let mut html = DomNode::element(HTML_ID, "html", None, Some(DOC_ID));
        html.children = vec![HEAD_ID, BODY_ID];
        let head = DomNode::element(HEAD_ID, "head", None, Some(HTML_ID));
        let mut body = DomNode::element(BODY_ID, "body", None, Some(HTML_ID));
        body.children = vec![ROOT_ID];
        let mut root = DomNode::element(ROOT_ID, "div", None, Some(BODY_ID));
        root.dom_id_attr = Some("root".into());
        root.attributes.insert("id".into(), "root".into());
        nodes.insert(DOC_ID, doc);
        nodes.insert(HTML_ID, html);
        nodes.insert(HEAD_ID, head);
        nodes.insert(BODY_ID, body);
        nodes.insert(ROOT_ID, root);
        Self {
            nodes,
            next_id: ROOT_ID + 1,
            focused_id: None,
            hovered_id: None,
            active_id: None,
            stylesheets: BTreeMap::new(),
            style_node_sheets: BTreeMap::new(),
            adopted_stylesheets: Vec::new(),
            next_sheet_id: 1,
        }
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn node(&self, id: i64) -> Option<&DomNode> {
        self.nodes.get(&id)
    }

    pub fn clear_event_listeners(&mut self, id: i64) {
        if let Some(node) = self.nodes.get_mut(&id) {
            node.listeners.clear();
        }
    }

    pub fn focused_id(&self) -> Option<i64> {
        self.focused_id
    }

    pub fn active_element_id(&self) -> i64 {
        self.focused_id
            .filter(|id| self.is_connected(*id))
            .unwrap_or(BODY_ID)
    }

    pub fn handle(&self, id: i64) -> StateValue {
        let Some(n) = self.nodes.get(&id) else {
            return StateValue::Null;
        };
        let mut m = BTreeMap::new();
        let ty = match n.node_type {
            3 => "Text",
            9 => "Document",
            11 => "DocumentFragment",
            _ => "Element",
        };
        m.insert("__type".into(), StateValue::Text(ty.into()));
        m.insert("__el_id".into(), StateValue::Int(id));
        m.insert("nodeType".into(), StateValue::Int(n.node_type as i64));
        m.insert("nodeName".into(), StateValue::Text(n.node_name()));
        if n.node_type == 1 {
            m.insert("tagName".into(), StateValue::Text(n.node_name()));
            m.insert("tag".into(), StateValue::Text(n.tag.clone()));
            m.insert(
                "id".into(),
                StateValue::Text(n.dom_id_attr.clone().unwrap_or_default()),
            );
            m.insert("className".into(), StateValue::Text(n.class_list.join(" ")));
        }
        StateValue::Object(m)
    }

    pub fn create_element(&mut self, tag: &str, namespace: Option<&str>) -> i64 {
        let id = self.next_id;
        self.next_id += 1;
        let node = DomNode::element(id, tag.trim(), namespace.map(str::to_string), None);
        self.nodes.insert(id, node);
        id
    }

    pub fn create_text_node(&mut self, data: &str) -> i64 {
        let id = self.next_id;
        self.next_id += 1;
        self.nodes.insert(
            id,
            DomNode {
                id,
                node_type: 3,
                tag: "#text".into(),
                namespace: None,
                dom_id_attr: None,
                class_list: Vec::new(),
                attributes: BTreeMap::new(),
                inline_style: BTreeMap::new(),
                text_content: Some(data.to_string()),
                parent: None,
                children: Vec::new(),
                listeners: BTreeMap::new(),
                scroll_left: 0.0,
                scroll_top: 0.0,
            },
        );
        id
    }

    pub fn create_document_fragment(&mut self) -> i64 {
        let id = self.next_id;
        self.next_id += 1;
        self.nodes.insert(
            id,
            DomNode {
                id,
                node_type: 11,
                tag: "#document-fragment".into(),
                namespace: None,
                dom_id_attr: None,
                class_list: Vec::new(),
                attributes: BTreeMap::new(),
                inline_style: BTreeMap::new(),
                text_content: None,
                parent: None,
                children: Vec::new(),
                listeners: BTreeMap::new(),
                scroll_left: 0.0,
                scroll_top: 0.0,
            },
        );
        id
    }

    pub fn is_connected(&self, id: i64) -> bool {
        let mut cur = Some(id);
        let mut hops = 0usize;
        while let Some(nid) = cur {
            if nid == DOC_ID || nid == HTML_ID {
                return true;
            }
            if hops > 4096 {
                return false;
            }
            hops += 1;
            cur = self.nodes.get(&nid).and_then(|n| n.parent);
        }
        false
    }

    pub fn contains(&self, root_id: i64, target_id: i64) -> bool {
        if !self.nodes.contains_key(&root_id) || !self.nodes.contains_key(&target_id) {
            return false;
        }
        let mut cur = Some(target_id);
        let mut hops = 0usize;
        while let Some(nid) = cur {
            if nid == root_id {
                return true;
            }
            if hops > 4096 {
                return false;
            }
            hops += 1;
            cur = self.nodes.get(&nid).and_then(|n| n.parent);
        }
        false
    }

    pub fn ancestor_chain(&self, id: i64) -> Vec<i64> {
        let mut out = Vec::new();
        let mut cur = Some(id);
        let mut hops = 0usize;
        while let Some(nid) = cur {
            out.push(nid);
            if hops > 4096 {
                break;
            }
            hops += 1;
            cur = self.nodes.get(&nid).and_then(|n| n.parent);
        }
        out
    }

    pub fn insert_before(
        &mut self,
        parent_id: i64,
        child_id: i64,
        ref_id: Option<i64>,
    ) -> Result<Vec<DomMutationEvent>, String> {
        if !self.nodes.contains_key(&parent_id) || !self.nodes.contains_key(&child_id) {
            return Err("DOM node not found".into());
        }
        if self.contains(child_id, parent_id) {
            return Err("HierarchyRequestError: cannot insert ancestor into descendant".into());
        }
        let mut events = Vec::new();
        let child_is_frag = self.nodes.get(&child_id).is_some_and(|n| n.node_type == 11);
        let items_to_insert: Vec<i64> = if child_is_frag {
            let frag_children = self
                .nodes
                .get_mut(&child_id)
                .map(|n| std::mem::take(&mut n.children))
                .unwrap_or_default();
            for fc in &frag_children {
                if let Some(fcn) = self.nodes.get_mut(fc) {
                    fcn.parent = None;
                }
            }
            frag_children
        } else {
            vec![child_id]
        };

        if items_to_insert.is_empty() {
            return Ok(events);
        }

        // Detach each moved node from any prior parent first.
        for &cid in &items_to_insert {
            let prev_parent = self.nodes.get(&cid).and_then(|n| n.parent);
            if let Some(pp) = prev_parent {
                if let Some(ev) = self.detach_child_inner(pp, cid) {
                    events.push(ev);
                }
            }
        }

        let (prev_sibling, next_sibling) = {
            let parent = self
                .nodes
                .get_mut(&parent_id)
                .ok_or_else(|| "Parent not found".to_string())?;
            let insert_idx = if let Some(rid) = ref_id {
                parent
                    .children
                    .iter()
                    .position(|c| *c == rid)
                    .ok_or_else(|| "NotFoundError: reference node is not a child".to_string())?
            } else {
                parent.children.len()
            };
            let prev_s = insert_idx
                .checked_sub(1)
                .and_then(|i| parent.children.get(i).copied());
            let next_s = parent.children.get(insert_idx).copied();
            parent
                .children
                .splice(insert_idx..insert_idx, items_to_insert.iter().copied());
            (prev_s, next_s)
        };

        for &cid in &items_to_insert {
            if let Some(cn) = self.nodes.get_mut(&cid) {
                cn.parent = Some(parent_id);
            }
        }

        events.push(DomMutationEvent {
            target_id: parent_id,
            kind: DomMutationKind::ChildList {
                added: items_to_insert,
                removed: Vec::new(),
                prev_sibling,
                next_sibling,
            },
        });
        self.sync_style_element_if_needed(parent_id);
        Ok(events)
    }

    pub fn append_child(
        &mut self,
        parent_id: i64,
        child_id: i64,
    ) -> Result<Vec<DomMutationEvent>, String> {
        self.insert_before(parent_id, child_id, None)
    }

    fn detach_child_inner(&mut self, parent_id: i64, child_id: i64) -> Option<DomMutationEvent> {
        let parent = self.nodes.get_mut(&parent_id)?;
        let pos = parent.children.iter().position(|c| *c == child_id)?;
        let prev_sibling = pos
            .checked_sub(1)
            .and_then(|i| parent.children.get(i).copied());
        let next_sibling = parent.children.get(pos + 1).copied();
        parent.children.remove(pos);
        if let Some(cn) = self.nodes.get_mut(&child_id) {
            cn.parent = None;
        }
        Some(DomMutationEvent {
            target_id: parent_id,
            kind: DomMutationKind::ChildList {
                added: Vec::new(),
                removed: vec![child_id],
                prev_sibling,
                next_sibling,
            },
        })
    }

    pub fn remove_child(
        &mut self,
        parent_id: i64,
        child_id: i64,
    ) -> Result<Vec<DomMutationEvent>, String> {
        match self.detach_child_inner(parent_id, child_id) {
            Some(ev) => {
                self.sync_style_element_if_needed(parent_id);
                Ok(vec![ev])
            }
            None => Err("NotFoundError: node is not a child of parent".into()),
        }
    }

    pub fn remove_node(&mut self, id: i64) -> Vec<DomMutationEvent> {
        if self.focused_id == Some(id) {
            self.focused_id = None;
        }
        if self.hovered_id == Some(id) {
            self.hovered_id = None;
        }
        if self.active_id == Some(id) {
            self.active_id = None;
        }
        let Some(pid) = self.nodes.get(&id).and_then(|n| n.parent) else {
            return Vec::new();
        };
        let out: Vec<DomMutationEvent> = self.detach_child_inner(pid, id).into_iter().collect();
        self.sync_style_element_if_needed(pid);
        out
    }

    /// Recursively frees detached nodes & listeners when requested during cleanup/GC
    /// (never deletes built-in document/html/head/body/root nodes 0..=4).
    pub fn prune_disconnected_node(&mut self, id: i64) {
        if id <= ROOT_ID || self.is_connected(id) {
            return;
        }
        if let Some(sid) = self.style_node_sheets.remove(&id) {
            self.stylesheets.remove(&sid);
        }
        let children = self
            .nodes
            .get(&id)
            .map(|n| n.children.clone())
            .unwrap_or_default();
        self.nodes.remove(&id);
        for c in children {
            self.prune_disconnected_node(c);
        }
    }

    pub fn set_attribute(&mut self, id: i64, name: &str, value: &str) -> Option<DomMutationEvent> {
        let n = self.nodes.get_mut(&id)?;
        let old_value = n.attributes.insert(name.to_string(), value.to_string());
        if name == "id" {
            n.dom_id_attr = if value.is_empty() {
                None
            } else {
                Some(value.to_string())
            };
        } else if name == "class" {
            n.class_list = value
                .split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>();
        } else if name == "style" {
            n.inline_style.clear();
            for decl in value.split(';') {
                if let Some((k, v)) = decl.split_once(':') {
                    let key = normalize_css_prop(k.trim());
                    let val = v.trim();
                    if !key.is_empty() && !val.is_empty() {
                        n.inline_style.insert(key, val.to_string());
                    }
                }
            }
        }
        Some(DomMutationEvent {
            target_id: id,
            kind: DomMutationKind::Attributes {
                attr_name: name.to_string(),
                old_value,
            },
        })
    }

    pub fn get_attribute(&self, id: i64, name: &str) -> Option<String> {
        self.nodes.get(&id)?.attributes.get(name).cloned()
    }

    pub fn has_attribute(&self, id: i64, name: &str) -> bool {
        self.nodes
            .get(&id)
            .is_some_and(|n| n.attributes.contains_key(name))
    }

    pub fn remove_attribute(&mut self, id: i64, name: &str) -> Option<DomMutationEvent> {
        let n = self.nodes.get_mut(&id)?;
        let old_value = n.attributes.remove(name)?;
        if name == "id" {
            n.dom_id_attr = None;
        } else if name == "class" {
            n.class_list.clear();
        } else if name == "style" {
            n.inline_style.clear();
        }
        Some(DomMutationEvent {
            target_id: id,
            kind: DomMutationKind::Attributes {
                attr_name: name.to_string(),
                old_value: Some(old_value),
            },
        })
    }

    pub fn class_list_op(
        &mut self,
        id: i64,
        method: &str,
        args: &[StateValue],
    ) -> (StateValue, Option<DomMutationEvent>) {
        let Some(n) = self.nodes.get_mut(&id) else {
            return (StateValue::Null, None);
        };
        let old_attr = n.attributes.get("class").cloned();
        let mut mutated = false;
        let ret = match method {
            "contains" => {
                let tok = args.first().map(StateValue::display).unwrap_or_default();
                StateValue::Bool(n.class_list.iter().any(|c| c == &tok))
            }
            "add" => {
                for a in args {
                    for tok in a.display().split_whitespace() {
                        if !tok.is_empty() && !n.class_list.iter().any(|c| c == tok) {
                            n.class_list.push(tok.to_string());
                            mutated = true;
                        }
                    }
                }
                StateValue::Null
            }
            "remove" => {
                for a in args {
                    for tok in a.display().split_whitespace() {
                        let before = n.class_list.len();
                        n.class_list.retain(|c| c != tok);
                        if n.class_list.len() != before {
                            mutated = true;
                        }
                    }
                }
                StateValue::Null
            }
            "toggle" => {
                let tok = args.first().map(StateValue::display).unwrap_or_default();
                let force = args.get(1).and_then(|v| match v {
                    StateValue::Bool(b) => Some(*b),
                    StateValue::Null => None,
                    other => Some(other.as_bool()),
                });
                if tok.is_empty() {
                    StateValue::Bool(false)
                } else {
                    let exists = n.class_list.iter().any(|c| c == &tok);
                    let want = force.unwrap_or(!exists);
                    if want && !exists {
                        n.class_list.push(tok);
                        mutated = true;
                    } else if !want && exists {
                        n.class_list.retain(|c| c != &tok);
                        mutated = true;
                    }
                    StateValue::Bool(want)
                }
            }
            "replace" => {
                let old_c = args.first().map(StateValue::display).unwrap_or_default();
                let new_c = args.get(1).map(StateValue::display).unwrap_or_default();
                if let Some(pos) = n.class_list.iter().position(|c| c == &old_c) {
                    if !new_c.is_empty() {
                        n.class_list[pos] = new_c;
                        mutated = true;
                    }
                    StateValue::Bool(true)
                } else {
                    StateValue::Bool(false)
                }
            }
            "item" => {
                let idx = args.first().map(StateValue::as_i64).unwrap_or(-1);
                if idx >= 0 {
                    n.class_list
                        .get(idx as usize)
                        .cloned()
                        .map(StateValue::Text)
                        .unwrap_or(StateValue::Null)
                } else {
                    StateValue::Null
                }
            }
            "toString" => StateValue::Text(n.class_list.join(" ")),
            _ => StateValue::Null,
        };
        let ev = if mutated {
            let joined = n.class_list.join(" ");
            n.attributes.insert("class".into(), joined);
            Some(DomMutationEvent {
                target_id: id,
                kind: DomMutationKind::Attributes {
                    attr_name: "class".into(),
                    old_value: old_attr,
                },
            })
        } else {
            None
        };
        (ret, ev)
    }

    pub fn style_set(&mut self, id: i64, prop: &str, value: &str) -> Option<DomMutationEvent> {
        let n = self.nodes.get_mut(&id)?;
        let old_attr = n.attributes.get("style").cloned();
        let norm = normalize_css_prop(prop);
        if value.trim().is_empty() {
            n.inline_style.remove(&norm);
        } else {
            n.inline_style.insert(norm, value.trim().to_string());
        }
        let serialized = serialize_inline_style(&n.inline_style);
        if serialized.is_empty() {
            n.attributes.remove("style");
        } else {
            n.attributes.insert("style".into(), serialized);
        }
        Some(DomMutationEvent {
            target_id: id,
            kind: DomMutationKind::Attributes {
                attr_name: "style".into(),
                old_value: old_attr,
            },
        })
    }

    pub fn style_remove(&mut self, id: i64, prop: &str) -> Option<DomMutationEvent> {
        let n = self.nodes.get_mut(&id)?;
        let old_attr = n.attributes.get("style").cloned();
        let norm = normalize_css_prop(prop);
        let removed = n.inline_style.remove(&norm)?;
        let serialized = serialize_inline_style(&n.inline_style);
        if serialized.is_empty() {
            n.attributes.remove("style");
        } else {
            n.attributes.insert("style".into(), serialized);
        }
        Some(DomMutationEvent {
            target_id: id,
            kind: DomMutationKind::Attributes {
                attr_name: "style".into(),
                old_value: old_attr.or(Some(removed)),
            },
        })
    }

    pub fn style_get(&self, id: i64, prop: &str) -> String {
        let Some(n) = self.nodes.get(&id) else {
            return String::new();
        };
        let norm = normalize_css_prop(prop);
        n.inline_style
            .get(&norm)
            .cloned()
            .or_else(|| n.inline_style.get(prop).cloned())
            .unwrap_or_default()
    }

    pub fn set_text_content(&mut self, id: i64, text: &str) -> Vec<DomMutationEvent> {
        let Some(nt) = self.nodes.get(&id).map(|n| n.node_type) else {
            return Vec::new();
        };
        if nt == 3 {
            let parent_id = self.nodes.get(&id).and_then(|n| n.parent);
            let old = {
                let Some(n) = self.nodes.get_mut(&id) else {
                    return Vec::new();
                };
                n.text_content.replace(text.to_string())
            };
            if let Some(pid) = parent_id {
                self.sync_style_element_if_needed(pid);
            }
            return vec![DomMutationEvent {
                target_id: id,
                kind: DomMutationKind::CharacterData { old_value: old },
            }];
        }
        let removed = self
            .nodes
            .get_mut(&id)
            .map(|n| std::mem::take(&mut n.children))
            .unwrap_or_default();
        for rc in &removed {
            if let Some(cn) = self.nodes.get_mut(rc) {
                cn.parent = None;
            }
        }
        let mut added = Vec::new();
        if !text.is_empty() {
            let tid = self.create_text_node(text);
            if let Some(tn) = self.nodes.get_mut(&tid) {
                tn.parent = Some(id);
            }
            if let Some(p) = self.nodes.get_mut(&id) {
                p.children.push(tid);
            }
            added.push(tid);
        }
        self.sync_style_element_if_needed(id);
        vec![DomMutationEvent {
            target_id: id,
            kind: DomMutationKind::ChildList {
                added,
                removed,
                prev_sibling: None,
                next_sibling: None,
            },
        }]
    }

    pub fn get_text_content(&self, id: i64) -> String {
        let Some(n) = self.nodes.get(&id) else {
            return String::new();
        };
        if n.node_type == 3 {
            return n.text_content.clone().unwrap_or_default();
        }
        let mut out = String::new();
        for &cid in &n.children {
            out.push_str(&self.get_text_content(cid));
        }
        out
    }

    pub fn focus(&mut self, id: i64) -> bool {
        if self.nodes.contains_key(&id) && self.is_connected(id) {
            self.focused_id = Some(id);
            true
        } else {
            false
        }
    }

    pub fn blur(&mut self, id: i64) -> bool {
        if self.focused_id == Some(id) {
            self.focused_id = None;
            true
        } else {
            false
        }
    }

    pub fn set_hover(&mut self, id: Option<i64>) {
        self.hovered_id = id.filter(|nid| self.nodes.contains_key(nid));
    }

    pub fn set_active(&mut self, id: Option<i64>) {
        self.active_id = id.filter(|nid| self.nodes.contains_key(nid));
    }

    pub fn hovered_id(&self) -> Option<i64> {
        self.hovered_id
    }

    pub fn active_id(&self) -> Option<i64> {
        self.active_id
    }

    pub fn pseudo_state_for(&self, id: i64) -> PseudoState {
        let disabled = self
            .nodes
            .get(&id)
            .is_some_and(|n| n.attributes.contains_key("disabled"));
        PseudoState {
            hover: self.hovered_id == Some(id),
            focus: self.focused_id == Some(id),
            active: self.active_id == Some(id),
            disabled,
        }
    }

    pub fn add_event_listener(&mut self, id: i64, event: &str, cb: StateValue) {
        self.add_event_listener_opts(id, event, cb, false, false, false);
    }

    pub fn add_event_listener_opts(
        &mut self,
        id: i64,
        event: &str,
        cb: StateValue,
        capture: bool,
        once: bool,
        passive: bool,
    ) {
        if let Some(n) = self.nodes.get_mut(&id) {
            let list = n.listeners.entry(event.to_string()).or_default();
            if !list
                .iter()
                .any(|item| item.capture == capture && item.callback == cb)
            {
                list.push(DomListener {
                    callback: cb,
                    capture,
                    once,
                    passive,
                });
            }
        }
    }

    pub fn remove_event_listener(&mut self, id: i64, event: &str, cb: &StateValue) {
        self.remove_event_listener_opts(id, event, cb, false);
    }

    pub fn remove_event_listener_opts(
        &mut self,
        id: i64,
        event: &str,
        cb: &StateValue,
        capture: bool,
    ) {
        if let Some(n) = self.nodes.get_mut(&id) {
            if let Some(list) = n.listeners.get_mut(event) {
                list.retain(|x| !(x.capture == capture && &x.callback == cb));
                if list.is_empty() {
                    n.listeners.remove(event);
                }
            }
        }
    }

    pub fn listeners_for(&self, id: i64, event: &str, capture: bool) -> Vec<DomListener> {
        self.nodes
            .get(&id)
            .and_then(|n| n.listeners.get(event))
            .map(|list| {
                list.iter()
                    .filter(|l| l.capture == capture)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn collect_live_fn_ids(&self, out: &mut HashSet<usize>) {
        for n in self.nodes.values() {
            for listeners in n.listeners.values() {
                for l in listeners {
                    crate::browser::collect_fn_ids_from_value(&l.callback, out);
                }
            }
        }
    }

    pub fn create_stylesheet(&mut self) -> i64 {
        let sid = self.next_sheet_id;
        self.next_sheet_id += 1;
        self.stylesheets.insert(sid, CssStyleSheet::new(sid));
        sid
    }

    pub fn ensure_style_element_sheet(&mut self, style_el_id: i64) -> Option<i64> {
        if !self
            .nodes
            .get(&style_el_id)
            .is_some_and(|n| n.tag == "style")
        {
            return None;
        }
        if let Some(&sid) = self.style_node_sheets.get(&style_el_id) {
            return Some(sid);
        }
        let sid = self.create_stylesheet();
        let css = self.get_text_content(style_el_id);
        if !css.trim().is_empty() {
            if let Some(sheet) = self.stylesheets.get_mut(&sid) {
                sheet.replace_sync(&css);
            }
        }
        self.style_node_sheets.insert(style_el_id, sid);
        Some(sid)
    }

    fn sync_style_element_if_needed(&mut self, node_id: i64) {
        let target_style_id = self
            .nodes
            .get(&node_id)
            .and_then(|n| {
                if n.tag == "style" {
                    Some(n.id)
                } else {
                    n.parent
                }
            })
            .filter(|pid| self.nodes.get(pid).is_some_and(|pn| pn.tag == "style"));
        if let Some(style_id) = target_style_id {
            let sid = match self.style_node_sheets.get(&style_id).copied() {
                Some(existing) => existing,
                None => {
                    let created = self.create_stylesheet();
                    self.style_node_sheets.insert(style_id, created);
                    created
                }
            };
            let css = self.get_text_content(style_id);
            if !css.trim().is_empty() {
                if let Some(sheet) = self.stylesheets.get_mut(&sid) {
                    sheet.replace_sync(&css);
                }
            }
        }
    }

    pub fn stylesheet(&self, sheet_id: i64) -> Option<&CssStyleSheet> {
        self.stylesheets.get(&sheet_id)
    }

    pub fn stylesheet_mut(&mut self, sheet_id: i64) -> Option<&mut CssStyleSheet> {
        self.stylesheets.get_mut(&sheet_id)
    }

    pub fn set_adopted_stylesheets(&mut self, sheet_ids: Vec<i64>) {
        self.adopted_stylesheets = sheet_ids
            .into_iter()
            .filter(|id| self.stylesheets.contains_key(id))
            .collect();
    }

    pub fn adopted_stylesheets(&self) -> &[i64] {
        &self.adopted_stylesheets
    }

    pub fn active_stylesheet_ids(&self) -> Vec<i64> {
        let mut out = Vec::new();
        let mut stack = vec![HTML_ID];
        while let Some(nid) = stack.pop() {
            if let Some(n) = self.nodes.get(&nid) {
                if n.node_type == 1 && n.tag == "style" {
                    if let Some(&sid) = self.style_node_sheets.get(&nid) {
                        if !self.stylesheets.get(&sid).is_some_and(|s| s.disabled) {
                            out.push(sid);
                        }
                    }
                }
                for &cid in n.children.iter().rev() {
                    stack.push(cid);
                }
            }
        }
        for &sid in &self.adopted_stylesheets {
            if !out.contains(&sid) && !self.stylesheets.get(&sid).is_some_and(|s| s.disabled) {
                out.push(sid);
            }
        }
        out
    }

    pub fn resolve_node_css(
        &self,
        id: i64,
        vp_w: f32,
        vp_h: f32,
        prefers_dark: bool,
        prefers_reduced_motion: bool,
    ) -> (Style, BTreeMap<String, String>) {
        let mut chain = self.ancestor_chain(id);
        chain.reverse();
        let active_sids = self.active_stylesheet_ids();
        let mut inherited_vars: BTreeMap<String, String> = BTreeMap::new();
        let mut current_style = Style::default();

        for nid in chain {
            let Some(node) = self.nodes.get(&nid) else {
                continue;
            };
            if node.node_type != 1 {
                continue;
            }
            let cls = node.class_list.join(" ");
            let mut node_style = parse_tag_with_classes(&node.tag, &cls).resolve_for_viewport(vp_w);
            if nid != HTML_ID {
                node_style = node_style.inherit_from(&current_style);
            }

            let pseudo = self.pseudo_state_for(nid);
            let mut matched: Vec<(CssSpecificity, usize, u64, &CssRule)> = Vec::new();
            for (sheet_idx, sid) in active_sids.iter().enumerate() {
                let Some(sheet) = self.stylesheets.get(sid) else {
                    continue;
                };
                for rule in &sheet.rules {
                    if let Some(ref mq) = rule.media_query {
                        if !eval_css_media(mq, vp_w, vp_h, prefers_dark, prefers_reduced_motion) {
                            continue;
                        }
                    }
                    if self.matches_complex_selector_with_pseudo(
                        nid,
                        &rule.selector_text,
                        Some(pseudo),
                    ) {
                        matched.push((
                            compute_specificity(&rule.selector_text),
                            sheet_idx,
                            rule.order,
                            rule,
                        ));
                    }
                }
            }
            matched.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));

            // Pass 1: collect custom properties (--*) from normal rules, then inline style, then !important rules
            for (_, _, _, rule) in &matched {
                for decl in &rule.declarations {
                    if !decl.important && decl.property.starts_with("--") {
                        let resolved = resolve_css_vars(&decl.value, &inherited_vars);
                        inherited_vars.insert(decl.property.clone(), resolved);
                    }
                }
            }
            for (k, v) in &node.inline_style {
                if k.starts_with("--") {
                    let resolved = resolve_css_vars(v, &inherited_vars);
                    inherited_vars.insert(k.clone(), resolved);
                }
            }
            for (_, _, _, rule) in &matched {
                for decl in &rule.declarations {
                    if decl.important && decl.property.starts_with("--") {
                        let resolved = resolve_css_vars(&decl.value, &inherited_vars);
                        inherited_vars.insert(decl.property.clone(), resolved);
                    }
                }
            }

            // Pass 2: apply normal rule declarations -> inline style -> !important declarations
            for (_, _, _, rule) in &matched {
                for decl in &rule.declarations {
                    if !decl.important && !decl.property.starts_with("--") {
                        apply_css_declaration(
                            &mut node_style,
                            &decl.property,
                            &decl.value,
                            &inherited_vars,
                        );
                    }
                }
            }
            for (k, v) in &node.inline_style {
                if !k.starts_with("--") {
                    apply_css_declaration(&mut node_style, k, v, &inherited_vars);
                }
            }
            for (_, _, _, rule) in &matched {
                for decl in &rule.declarations {
                    if decl.important && !decl.property.starts_with("--") {
                        apply_css_declaration(
                            &mut node_style,
                            &decl.property,
                            &decl.value,
                            &inherited_vars,
                        );
                    }
                }
            }

            current_style = node_style;
        }
        (current_style, inherited_vars)
    }

    pub fn computed_style_props_full(
        &self,
        id: i64,
        rect: Option<(f64, f64)>,
        vp_w: f32,
        vp_h: f32,
        prefers_dark: bool,
        prefers_reduced_motion: bool,
    ) -> BTreeMap<String, String> {
        let Some(node) = self.nodes.get(&id) else {
            return BTreeMap::new();
        };
        let (resolved_style, vars) =
            self.resolve_node_css(id, vp_w, vp_h, prefers_dark, prefers_reduced_motion);
        let mut props = crate::browser::style_to_computed_props(
            &node.tag,
            &resolved_style,
            rect.map(|r| r.0),
            rect.map(|r| r.1),
        );
        for (vk, vv) in vars {
            props.insert(vk, vv);
        }
        for (k, v) in &node.inline_style {
            let val = resolve_css_vars(v, &props);
            props.insert(k.clone(), val);
        }
        props
    }

    pub fn get_element_by_id(&self, dom_id: &str) -> Option<i64> {
        let mut stack = vec![HTML_ID];
        while let Some(nid) = stack.pop() {
            if let Some(n) = self.nodes.get(&nid) {
                if n.node_type == 1 && n.dom_id_attr.as_deref() == Some(dom_id) {
                    return Some(nid);
                }
                for &cid in n.children.iter().rev() {
                    stack.push(cid);
                }
            }
        }
        None
    }

    pub fn set_scroll(&mut self, id: i64, left: Option<f64>, top: Option<f64>) {
        if let Some(node) = self.nodes.get_mut(&id) {
            if let Some(l) = left {
                node.scroll_left = l.max(0.0);
            }
            if let Some(t) = top {
                node.scroll_top = t.max(0.0);
            }
        }
    }

    pub fn offset_parent_of(&self, id: i64) -> Option<i64> {
        if matches!(id, DOC_ID | HTML_ID | BODY_ID) || !self.is_connected(id) {
            return None;
        }
        let node = self.nodes.get(&id)?;
        let disp = node.inline_style.get("display").map(String::as_str);
        let pos = node.inline_style.get("position").map(String::as_str);
        if disp == Some("none") || pos == Some("fixed") {
            return None;
        }
        let mut cur = node.parent;
        while let Some(aid) = cur {
            if aid == BODY_ID {
                return Some(BODY_ID);
            }
            if aid == HTML_ID || aid == DOC_ID {
                return None;
            }
            if let Some(anc) = self.nodes.get(&aid) {
                let anc_pos = anc.inline_style.get("position").map(String::as_str);
                let anc_tr = anc.inline_style.get("transform").map(String::as_str);
                let is_positioned = anc_pos.is_some_and(|p| p != "static")
                    || anc.class_list.iter().any(|c| {
                        matches!(c.as_str(), "relative" | "absolute" | "fixed" | "sticky")
                    })
                    || anc_tr.is_some_and(|t| t != "none");
                if is_positioned {
                    return Some(aid);
                }
                cur = anc.parent;
            } else {
                break;
            }
        }
        None
    }

    pub fn matches_selector(&self, id: i64, selector: &str) -> bool {
        let s = selector.trim();
        if s.is_empty() {
            return false;
        }
        if s == ":popover-open" {
            return self.nodes.get(&id).is_some_and(|n| {
                n.attributes
                    .get("data-popover-open")
                    .is_some_and(|v| v == "true")
            });
        }
        if s == ":modal" {
            return self
                .nodes
                .get(&id)
                .is_some_and(|n| n.attributes.get("aria-modal").is_some_and(|v| v == "true"));
        }
        s.split(',')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .any(|part| self.matches_complex_selector(id, part))
    }

    pub fn query_selector(&self, scope_id: i64, selector: &str) -> Option<i64> {
        self.query_selector_all(scope_id, selector)
            .into_iter()
            .next()
    }

    pub fn query_selector_all(&self, scope_id: i64, selector: &str) -> Vec<i64> {
        let selectors: Vec<&str> = selector
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if selectors.is_empty() {
            return Vec::new();
        }
        let root = if scope_id == DOC_ID {
            HTML_ID
        } else {
            scope_id
        };
        let mut candidates = Vec::new();
        let mut stack = vec![root];
        while let Some(nid) = stack.pop() {
            if let Some(n) = self.nodes.get(&nid) {
                if n.node_type == 1 && (scope_id == DOC_ID || nid != scope_id) {
                    candidates.push(nid);
                }
                for &cid in n.children.iter().rev() {
                    stack.push(cid);
                }
            }
        }
        let mut out = Vec::new();
        for cid in candidates {
            if selectors
                .iter()
                .any(|sel| self.matches_complex_selector(cid, sel))
            {
                out.push(cid);
            }
        }
        out
    }

    fn matches_complex_selector(&self, id: i64, selector: &str) -> bool {
        self.matches_complex_selector_with_pseudo(id, selector, None)
    }

    fn matches_complex_selector_with_pseudo(
        &self,
        id: i64,
        selector: &str,
        pseudo_override: Option<PseudoState>,
    ) -> bool {
        let tokens = tokenize_selector(selector);
        let Some((last_comb, last_comp)) = tokens.last() else {
            return false;
        };
        let _ = last_comb;
        if !self.matches_compound_selector_inner(id, last_comp, pseudo_override) {
            return false;
        }
        if tokens.len() == 1 {
            return true;
        }
        self.match_selector_chain_inner(
            id,
            &tokens[..tokens.len() - 1],
            tokens.last().unwrap().0,
            pseudo_override,
        )
    }

    fn match_selector_chain_inner(
        &self,
        child_id: i64,
        rest: &[(bool, String)],
        direct_child: bool,
        pseudo_override: Option<PseudoState>,
    ) -> bool {
        let Some((comb, comp)) = rest.last() else {
            return true;
        };
        if direct_child {
            let Some(pid) = self.nodes.get(&child_id).and_then(|n| n.parent) else {
                return false;
            };
            if self.matches_compound_selector_inner(pid, comp, pseudo_override) {
                return self.match_selector_chain_inner(
                    pid,
                    &rest[..rest.len() - 1],
                    *comb,
                    pseudo_override,
                );
            }
            return false;
        }
        let mut cur = self.nodes.get(&child_id).and_then(|n| n.parent);
        while let Some(pid) = cur {
            if self.matches_compound_selector_inner(pid, comp, pseudo_override)
                && self.match_selector_chain_inner(
                    pid,
                    &rest[..rest.len() - 1],
                    *comb,
                    pseudo_override,
                )
            {
                return true;
            }
            cur = self.nodes.get(&pid).and_then(|n| n.parent);
        }
        false
    }

    fn matches_compound_selector_inner(
        &self,
        id: i64,
        comp: &str,
        pseudo_override: Option<PseudoState>,
    ) -> bool {
        let Some(node) = self.nodes.get(&id) else {
            return false;
        };
        if node.node_type != 1 {
            return false;
        }
        let pseudo = pseudo_override.unwrap_or_else(|| self.pseudo_state_for(id));
        let chars: Vec<char> = comp.chars().collect();
        let mut i = 0;
        let len = chars.len();
        while i < len {
            match chars[i] {
                '*' => {
                    i += 1;
                }
                '#' => {
                    i += 1;
                    let start = i;
                    while i < len && !matches!(chars[i], '.' | '#' | '[' | ':') {
                        i += 1;
                    }
                    let want: String = chars[start..i].iter().collect();
                    if node.dom_id_attr.as_deref() != Some(want.as_str()) {
                        return false;
                    }
                }
                '.' => {
                    i += 1;
                    let start = i;
                    while i < len && !matches!(chars[i], '.' | '#' | '[' | ':') {
                        i += 1;
                    }
                    let want: String = chars[start..i].iter().collect();
                    if !node.class_list.iter().any(|c| c == &want) {
                        return false;
                    }
                }
                '[' => {
                    i += 1;
                    let start = i;
                    while i < len && chars[i] != ']' {
                        i += 1;
                    }
                    let inner: String = chars[start..i].iter().collect();
                    if i < len {
                        i += 1;
                    }
                    if let Some((attr_k, attr_v)) = inner.split_once("*=") {
                        let k = attr_k.trim();
                        let v = attr_v.trim().trim_matches('"').trim_matches('\'');
                        if !node.attributes.get(k).is_some_and(|av| av.contains(v)) {
                            return false;
                        }
                    } else if let Some((attr_k, attr_v)) = inner.split_once("^=") {
                        let k = attr_k.trim();
                        let v = attr_v.trim().trim_matches('"').trim_matches('\'');
                        if !node.attributes.get(k).is_some_and(|av| av.starts_with(v)) {
                            return false;
                        }
                    } else if let Some((attr_k, attr_v)) = inner.split_once("$=") {
                        let k = attr_k.trim();
                        let v = attr_v.trim().trim_matches('"').trim_matches('\'');
                        if !node.attributes.get(k).is_some_and(|av| av.ends_with(v)) {
                            return false;
                        }
                    } else if let Some((attr_k, attr_v)) = inner.split_once("~=") {
                        let k = attr_k.trim();
                        let v = attr_v.trim().trim_matches('"').trim_matches('\'');
                        if !node
                            .attributes
                            .get(k)
                            .is_some_and(|av| av.split_whitespace().any(|w| w == v))
                        {
                            return false;
                        }
                    } else if let Some((attr_k, attr_v)) = inner.split_once('=') {
                        let k = attr_k.trim();
                        let v = attr_v.trim().trim_matches('"').trim_matches('\'');
                        if node.attributes.get(k).map(String::as_str) != Some(v) {
                            return false;
                        }
                    } else if !node.attributes.contains_key(inner.trim()) {
                        return false;
                    }
                }
                ':' => {
                    let is_pseudo_el = i + 1 < len && chars[i + 1] == ':';
                    i += if is_pseudo_el { 2 } else { 1 };
                    let start = i;
                    while i < len && !matches!(chars[i], '.' | '#' | '[' | ':' | '(') {
                        i += 1;
                    }
                    let pname: String = chars[start..i].iter().collect();
                    let mut parg: Option<String> = None;
                    if i < len && chars[i] == '(' {
                        i += 1;
                        let mut depth = 1usize;
                        let arg_start = i;
                        while i < len && depth > 0 {
                            if chars[i] == '(' {
                                depth += 1;
                            } else if chars[i] == ')' {
                                depth -= 1;
                            }
                            i += 1;
                        }
                        let arg_end = if depth == 0 { i - 1 } else { i };
                        parg = Some(chars[arg_start..arg_end].iter().collect());
                    }
                    if is_pseudo_el {
                        continue;
                    }
                    let ok = match pname.as_str() {
                        "root" => id == HTML_ID,
                        "hover" => pseudo.hover,
                        "focus" | "focus-visible" => pseudo.focus,
                        "focus-within" => self.focused_id.is_some_and(|fid| self.contains(id, fid)),
                        "active" => pseudo.active,
                        "disabled" => pseudo.disabled,
                        "enabled" => !pseudo.disabled,
                        "first-child" => {
                            node.parent
                                .and_then(|pid| self.nodes.get(&pid))
                                .and_then(|p| p.children.first().copied())
                                == Some(id)
                        }
                        "last-child" => {
                            node.parent
                                .and_then(|pid| self.nodes.get(&pid))
                                .and_then(|p| p.children.last().copied())
                                == Some(id)
                        }
                        "not" => parg.is_none_or(|sub| {
                            !self.matches_compound_selector_inner(id, sub.trim(), Some(pseudo))
                        }),
                        "where" | "is" => parg.is_none_or(|sub| {
                            sub.split(',').any(|s| {
                                self.matches_compound_selector_inner(id, s.trim(), Some(pseudo))
                            })
                        }),
                        _ => false,
                    };
                    if !ok {
                        return false;
                    }
                }
                _ => {
                    let start = i;
                    while i < len && !matches!(chars[i], '.' | '#' | '[' | ':') {
                        i += 1;
                    }
                    let tag: String = chars[start..i].iter().collect();
                    if node.tag != tag.to_ascii_lowercase() {
                        return false;
                    }
                }
            }
        }
        true
    }
}

fn tokenize_selector(sel: &str) -> Vec<(bool, String)> {
    let mut out = Vec::new();
    let mut next_direct = false;
    let spaced = sel.replace('>', " > ");
    for part in spaced.split_whitespace() {
        if part == ">" {
            next_direct = true;
        } else {
            out.push((next_direct, part.to_string()));
            next_direct = false;
        }
    }
    out
}

pub fn normalize_css_prop(prop: &str) -> String {
    if prop.starts_with("--") {
        prop.to_string()
    } else if prop.contains('-') {
        let mut out = String::with_capacity(prop.len());
        let mut upper = false;
        for ch in prop.chars() {
            if ch == '-' {
                upper = true;
            } else if upper {
                for uc in ch.to_uppercase() {
                    out.push(uc);
                }
                upper = false;
            } else {
                out.push(ch);
            }
        }
        out
    } else {
        prop.to_string()
    }
}

fn serialize_inline_style(map: &BTreeMap<String, String>) -> String {
    map.iter()
        .map(|(k, v)| {
            if k.starts_with("--") {
                format!("{k}: {v}")
            } else {
                format!("{}: {v}", camel_to_kebab(k))
            }
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn camel_to_kebab(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for ch in s.chars() {
        if ch.is_ascii_uppercase() {
            out.push('-');
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// MutationObserver Engine (P0-002)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct MutationObserveOptions {
    pub child_list: bool,
    pub attributes: bool,
    pub character_data: bool,
    pub subtree: bool,
    pub attribute_old_value: bool,
    pub character_data_old_value: bool,
    pub attribute_filter: Option<Vec<String>>,
}

#[derive(Debug, Clone)]
struct MutationRegistration {
    target_id: i64,
    options: MutationObserveOptions,
}

#[derive(Debug, Clone)]
pub struct MutationObserverState {
    pub cb: StateValue,
    registrations: Vec<MutationRegistration>,
    pending_records: Vec<StateValue>,
    batch_scheduled: bool,
}

#[derive(Debug, Default)]
pub struct MutationObserverEngine {
    observers: BTreeMap<i64, MutationObserverState>,
}

impl MutationObserverEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn observer_count(&self) -> usize {
        self.observers
            .values()
            .filter(|o| !o.registrations.is_empty())
            .count()
    }

    pub fn create(&mut self, obs_id: i64, cb: StateValue) {
        self.observers.insert(
            obs_id,
            MutationObserverState {
                cb,
                registrations: Vec::new(),
                pending_records: Vec::new(),
                batch_scheduled: false,
            },
        );
    }

    pub fn observe(
        &mut self,
        obs_id: i64,
        target_id: i64,
        options: &StateValue,
    ) -> Result<(), String> {
        let child_list = options.get_prop("childList").as_bool();
        let attr_old = options.get_prop("attributeOldValue").as_bool();
        let char_old = options.get_prop("characterDataOldValue").as_bool();
        let filter = match options.get_prop("attributeFilter") {
            StateValue::Array(items) => {
                Some(items.iter().map(StateValue::display).collect::<Vec<_>>())
            }
            _ => None,
        };
        let attributes = match options.get_prop("attributes") {
            StateValue::Bool(b) => b,
            _ => attr_old || filter.is_some(),
        };
        let character_data = match options.get_prop("characterData") {
            StateValue::Bool(b) => b,
            _ => char_old,
        };
        let subtree = options.get_prop("subtree").as_bool();
        if !child_list && !attributes && !character_data {
            return Err(
                "TypeError: MutationObserver.observe requires at least one of childList, attributes, or characterData".into(),
            );
        }
        let parsed = MutationObserveOptions {
            child_list,
            attributes,
            character_data,
            subtree,
            attribute_old_value: attr_old,
            character_data_old_value: char_old,
            attribute_filter: filter,
        };
        if let Some(obs) = self.observers.get_mut(&obs_id) {
            if let Some(existing) = obs
                .registrations
                .iter_mut()
                .find(|r| r.target_id == target_id)
            {
                existing.options = parsed;
            } else {
                obs.registrations.push(MutationRegistration {
                    target_id,
                    options: parsed,
                });
            }
        }
        Ok(())
    }

    pub fn disconnect(&mut self, obs_id: i64) {
        if let Some(obs) = self.observers.get_mut(&obs_id) {
            obs.registrations.clear();
            obs.pending_records.clear();
            obs.batch_scheduled = false;
        }
    }

    pub fn take_records(&mut self, obs_id: i64) -> Vec<StateValue> {
        if let Some(obs) = self.observers.get_mut(&obs_id) {
            obs.batch_scheduled = false;
            std::mem::take(&mut obs.pending_records)
        } else {
            Vec::new()
        }
    }

    pub fn record_event(&mut self, tree: &DomTree, ev: &DomMutationEvent) -> Vec<i64> {
        if self.observers.is_empty() {
            return Vec::new();
        }
        let ancestors = tree.ancestor_chain(ev.target_id);
        let mut to_schedule = Vec::new();
        for (&obs_id, obs) in &mut self.observers {
            if obs.registrations.is_empty() {
                continue;
            }
            let mut matched = false;
            let mut want_attr_old = false;
            let mut want_char_old = false;
            for reg in &obs.registrations {
                let target_match = if reg.target_id == ev.target_id {
                    true
                } else {
                    reg.options.subtree && ancestors.contains(&reg.target_id)
                };
                if !target_match {
                    continue;
                }
                match &ev.kind {
                    DomMutationKind::ChildList { .. } if reg.options.child_list => {
                        matched = true;
                    }
                    DomMutationKind::Attributes { attr_name, .. } if reg.options.attributes => {
                        let pass_filter = reg
                            .options
                            .attribute_filter
                            .as_ref()
                            .is_none_or(|f| f.iter().any(|x| x == attr_name));
                        if pass_filter {
                            matched = true;
                            if reg.options.attribute_old_value {
                                want_attr_old = true;
                            }
                        }
                    }
                    DomMutationKind::CharacterData { .. } if reg.options.character_data => {
                        matched = true;
                        if reg.options.character_data_old_value {
                            want_char_old = true;
                        }
                    }
                    _ => {}
                }
            }
            if matched {
                let rec = build_mutation_record_val(tree, ev, want_attr_old, want_char_old);
                obs.pending_records.push(rec);
                if !obs.batch_scheduled {
                    obs.batch_scheduled = true;
                    to_schedule.push(obs_id);
                }
            }
        }
        to_schedule
    }

    pub fn take_scheduled_batch(&mut self, obs_id: i64) -> Option<(StateValue, Vec<StateValue>)> {
        let obs = self.observers.get_mut(&obs_id)?;
        obs.batch_scheduled = false;
        if obs.pending_records.is_empty() || obs.registrations.is_empty() {
            obs.pending_records.clear();
            return None;
        }
        let records = std::mem::take(&mut obs.pending_records);
        Some((obs.cb.clone(), records))
    }

    pub fn collect_live_fn_ids(&self, out: &mut HashSet<usize>) {
        for obs in self.observers.values() {
            if !obs.registrations.is_empty() || !obs.pending_records.is_empty() {
                crate::browser::collect_fn_ids_from_value(&obs.cb, out);
            }
        }
    }
}

fn build_mutation_record_val(
    tree: &DomTree,
    ev: &DomMutationEvent,
    want_attr_old: bool,
    want_char_old: bool,
) -> StateValue {
    let mut m = BTreeMap::new();
    m.insert("__type".into(), StateValue::Text("MutationRecord".into()));
    m.insert("target".into(), tree.handle(ev.target_id));
    match &ev.kind {
        DomMutationKind::ChildList {
            added,
            removed,
            prev_sibling,
            next_sibling,
        } => {
            m.insert("type".into(), StateValue::Text("childList".into()));
            m.insert(
                "addedNodes".into(),
                StateValue::Array(added.iter().map(|id| tree.handle(*id)).collect()),
            );
            m.insert(
                "removedNodes".into(),
                StateValue::Array(removed.iter().map(|id| tree.handle(*id)).collect()),
            );
            m.insert(
                "previousSibling".into(),
                prev_sibling
                    .map(|id| tree.handle(id))
                    .unwrap_or(StateValue::Null),
            );
            m.insert(
                "nextSibling".into(),
                next_sibling
                    .map(|id| tree.handle(id))
                    .unwrap_or(StateValue::Null),
            );
            m.insert("attributeName".into(), StateValue::Null);
            m.insert("oldValue".into(), StateValue::Null);
        }
        DomMutationKind::Attributes {
            attr_name,
            old_value,
        } => {
            m.insert("type".into(), StateValue::Text("attributes".into()));
            m.insert("addedNodes".into(), StateValue::Array(Vec::new()));
            m.insert("removedNodes".into(), StateValue::Array(Vec::new()));
            m.insert("attributeName".into(), StateValue::Text(attr_name.clone()));
            m.insert(
                "oldValue".into(),
                if want_attr_old {
                    old_value
                        .clone()
                        .map(StateValue::Text)
                        .unwrap_or(StateValue::Null)
                } else {
                    StateValue::Null
                },
            );
        }
        DomMutationKind::CharacterData { old_value } => {
            m.insert("type".into(), StateValue::Text("characterData".into()));
            m.insert("addedNodes".into(), StateValue::Array(Vec::new()));
            m.insert("removedNodes".into(), StateValue::Array(Vec::new()));
            m.insert("attributeName".into(), StateValue::Null);
            m.insert(
                "oldValue".into(),
                if want_char_old {
                    old_value
                        .clone()
                        .map(StateValue::Text)
                        .unwrap_or(StateValue::Null)
                } else {
                    StateValue::Null
                },
            );
        }
    }
    StateValue::Object(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dom_tree_hierarchy_selectors_and_mutation_observer_semantics() {
        let mut tree = DomTree::new();
        let mut mo = MutationObserverEngine::new();
        let card = tree.create_element("div", None);
        assert!(!tree.is_connected(card));

        mo.create(1, StateValue::Text("__pn_fn:1".into()));
        mo.observe(
            1,
            BODY_ID,
            &StateValue::Object(BTreeMap::from([
                ("childList".into(), StateValue::Bool(true)),
                ("attributes".into(), StateValue::Bool(true)),
                ("attributeOldValue".into(), StateValue::Bool(true)),
                ("subtree".into(), StateValue::Bool(true)),
            ])),
        )
        .unwrap();

        for ev in tree.append_child(BODY_ID, card).unwrap() {
            mo.record_event(&tree, &ev);
        }
        assert!(tree.is_connected(card));
        assert!(tree.contains(BODY_ID, card));
        assert!(tree.contains(card, card));

        if let Some(ev) = tree.set_attribute(card, "id", "hero") {
            mo.record_event(&tree, &ev);
        }
        let (_, ev2) = tree.class_list_op(card, "add", &[StateValue::Text("open active".into())]);
        if let Some(ev) = ev2 {
            mo.record_event(&tree, &ev);
        }
        if let Some(ev) = tree.style_set(card, "width", "240px") {
            mo.record_event(&tree, &ev);
        }

        assert_eq!(tree.get_element_by_id("hero"), Some(card));
        assert_eq!(
            tree.query_selector(DOC_ID, "body > div#hero.open"),
            Some(card)
        );
        assert_eq!(tree.style_get(card, "width"), "240px");

        let recs = mo.take_records(1);
        assert_eq!(recs.len(), 4);
        assert_eq!(
            recs[0].get_prop("type"),
            StateValue::Text("childList".into())
        );
        assert_eq!(
            recs[1].get_prop("attributeName"),
            StateValue::Text("id".into())
        );
        assert_eq!(
            recs[2].get_prop("attributeName"),
            StateValue::Text("class".into())
        );
        assert_eq!(
            recs[3].get_prop("attributeName"),
            StateValue::Text("style".into())
        );
        assert!(mo.take_scheduled_batch(1).is_none());

        assert!(tree.focus(card));
        assert_eq!(tree.active_element_id(), card);
        tree.blur(card);
        assert_eq!(tree.active_element_id(), BODY_ID);
    }

    #[test]
    fn stylesheet_cascade_pseudo_state_and_custom_property_inheritance() {
        let mut tree = DomTree::new();
        let style_el = tree.create_element("style", None);
        let sheet_id = tree.ensure_style_element_sheet(style_el).unwrap();
        let card = tree.create_element("div", None);
        tree.set_attribute(card, "class", "card primary");
        tree.append_child(HEAD_ID, style_el).unwrap();
        tree.append_child(ROOT_ID, card).unwrap();

        let sheet = tree.stylesheet_mut(sheet_id).unwrap();
        sheet
            .insert_rule(":root { --theme-bg: #10b981; --theme-fg: #ffffff; }", None)
            .unwrap();
        sheet
            .insert_rule(".card { color: var(--theme-fg); padding: 12px; }", None)
            .unwrap();
        sheet
            .insert_rule(".card:hover { background-color: var(--theme-bg); }", None)
            .unwrap();
        sheet
            .insert_rule(
                "@media (min-width: 768px) { .card.primary { border-radius: 8px; } }",
                None,
            )
            .unwrap();

        let (base_style, vars) = tree.resolve_node_css(card, 1024.0, 768.0, false, false);
        assert_eq!(vars.get("--theme-bg").map(String::as_str), Some("#10b981"));
        assert_eq!(base_style.padding.top, 12.0);
        assert_eq!(base_style.border_radius, 8.0);
        assert_eq!(base_style.background_color, None);

        tree.set_hover(Some(card));
        let (hover_style, _) = tree.resolve_node_css(card, 1024.0, 768.0, false, false);
        assert_eq!(
            hover_style.background_color,
            Some(pingnative_css::Color::rgb(16, 185, 129))
        );
    }
}
