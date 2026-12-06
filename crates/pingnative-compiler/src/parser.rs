//! Recursive-descent TypeScript/TSX parser lowering into `ComponentIr`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use pingnative_css::parse_color;
use pingnative_runtime::{
    eval_compile_time_bool, eval_compile_time_string, is_compile_time_unavailable, CompileTarget,
    IconStyle, StateValue, SystemBarStyle,
};

use crate::ir::{
    BinOp, ComponentIr, EventHandlerIr, ExprIr, HandlerActionIr, JsxNodeIr, StateHookIr,
    TextSegmentIr,
};
use crate::lexer::{tokenize, CompileError, Token, TokenKind};

pub fn compile_tsx(src: &str) -> Result<ComponentIr, CompileError> {
    compile_tsx_impl(src, None, None)
}

pub fn compile_tsx_for_target(
    src: &str,
    target: CompileTarget,
) -> Result<ComponentIr, CompileError> {
    let mut ir = compile_tsx_impl(src, Some(target), None)?;
    optimize_ir_for_target(&mut ir, target);
    Ok(ir)
}

pub fn compile_tsx_file(entry_file: &Path) -> Result<ComponentIr, CompileError> {
    let src = fs::read_to_string(entry_file).map_err(|e| CompileError {
        code: "PING-E0003".into(),
        file: Some(entry_file.display().to_string()),
        message: format!("Failed to read `{}`: {e}", entry_file.display()),
        line: 1,
        col: 1,
    })?;
    compile_tsx_impl(&src, None, Some(entry_file))
}

pub fn compile_tsx_file_for_target(
    entry_file: &Path,
    target: CompileTarget,
) -> Result<ComponentIr, CompileError> {
    let src = fs::read_to_string(entry_file).map_err(|e| CompileError {
        code: "PING-E0003".into(),
        file: Some(entry_file.display().to_string()),
        message: format!("Failed to read `{}`: {e}", entry_file.display()),
        line: 1,
        col: 1,
    })?;
    let mut ir = compile_tsx_impl(&src, Some(target), Some(entry_file))?;
    optimize_ir_for_target(&mut ir, target);
    Ok(ir)
}

#[derive(Debug, Clone)]
struct LoadedComponent {
    name: String,
    params: Vec<String>,
    src: String,
    tokens: Vec<Token>,
    body_start: usize,
}

#[derive(Debug, Clone)]
enum HookAction {
    Literal(String, StateValue),
    BoolTrue(String),
    Expr(String, ExprIr),
}

#[derive(Debug, Clone)]
struct LoadedHook {
    states: Vec<(String, String, StateValue)>,
    derived: HashMap<String, ExprIr>,
    object_props: HashMap<String, HashMap<String, ExprIr>>,
    actions: HashMap<String, Vec<HookAction>>,
}

#[derive(Default)]
struct LoadedImports {
    array_consts: HashMap<String, Vec<HashMap<String, StateValue>>>,
    components: HashMap<String, LoadedComponent>,
    hooks: HashMap<String, LoadedHook>,
    visited: HashSet<PathBuf>,
}

fn compile_tsx_impl(
    src: &str,
    target: Option<CompileTarget>,
    entry_file: Option<&Path>,
) -> Result<ComponentIr, CompileError> {
    let mut imports = LoadedImports::default();
    if let Some(path) = entry_file {
        load_relative_imports_recursive(path, src, &mut imports);
    }

    let mut tokens = tokenize(src)?;
    let file_path = entry_file.map(|p| p.display().to_string());
    for tok in &mut tokens {
        let _ = tok;
    }
    let mut parser = Parser {
        src,
        tokens,
        pos: 0,
        file_path: file_path.clone(),
        target,
        os_aliases: HashMap::new(),
        native_aliases: HashMap::new(),
        array_consts: imports.array_consts,
        item_bindings: HashMap::new(),
        derived_exprs: HashMap::new(),
        object_props: HashMap::new(),
        local_handlers: HashMap::new(),
        imported_components: imports.components,
        imported_hooks: imports.hooks,
        active_form_submit: None,
        event_param: None,
        states: Vec::new(),
        events: Vec::new(),
        next_node_id: 1,
        next_event_id: 1,
    };
    parser.parse_module().map_err(|mut e| {
        if e.file.is_none() {
            e.file = file_path;
        }
        e
    })
}

struct Parser<'a> {
    src: &'a str,
    tokens: Vec<Token>,
    pos: usize,
    file_path: Option<String>,
    target: Option<CompileTarget>,
    os_aliases: HashMap<String, String>,
    native_aliases: HashMap<String, String>,
    array_consts: HashMap<String, Vec<HashMap<String, StateValue>>>,
    item_bindings: HashMap<String, HashMap<String, StateValue>>,
    derived_exprs: HashMap<String, ExprIr>,
    object_props: HashMap<String, HashMap<String, ExprIr>>,
    local_handlers: HashMap<String, Vec<HandlerActionIr>>,
    imported_components: HashMap<String, LoadedComponent>,
    imported_hooks: HashMap<String, LoadedHook>,
    active_form_submit: Option<u32>,
    event_param: Option<String>,
    states: Vec<StateHookIr>,
    events: Vec<EventHandlerIr>,
    next_node_id: u32,
    next_event_id: u32,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> &Token {
        &self.tokens[self.pos.min(self.tokens.len() - 1)]
    }

    fn peek_n(&self, offset: usize) -> &Token {
        &self.tokens[(self.pos + offset).min(self.tokens.len() - 1)]
    }

    fn bump(&mut self) -> Token {
        let tok = self.peek().clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    fn err(&self, msg: impl Into<String>) -> CompileError {
        self.err_code("PING-E1000", msg)
    }

    fn err_code(&self, code: &str, msg: impl Into<String>) -> CompileError {
        let t = self.peek();
        CompileError {
            code: code.to_string(),
            file: self.file_path.clone(),
            message: msg.into(),
            line: t.line,
            col: t.col,
        }
    }

    fn check_unsupported_syntax(&self) -> Result<(), CompileError> {
        let TokenKind::Ident(kw) = &self.peek().kind else {
            return Ok(());
        };
        match kw.as_str() {
            "try" | "catch" | "finally" | "throw" => Err(self.err_code(
                "PING-E1001",
                format!("Unsupported syntax: `{kw}` (structured exception handling is not yet supported in Native AOT)"),
            )),
            "switch" => Err(self.err_code(
                "PING-E1002",
                "Unsupported syntax: `switch` statement (use `if / else if / else`)",
            )),
            "for" | "while" | "do" => Err(self.err_code(
                "PING-E1003",
                format!("Unsupported syntax: `{kw}` loop (use constant array `.map()` for lists)"),
            )),
            "useEffect" | "useRef" | "useContext" | "useReducer" | "useMemo" | "useCallback" => {
                Err(self.err_code(
                    "PING-E1004",
                    format!("Unsupported React hook `{kw}` in Native AOT"),
                ))
            }
            "class" | "yield" => Err(self.err_code(
                "PING-E1007",
                format!("Unsupported syntax: `{kw}` in Native AOT"),
            )),
            _ => Ok(()),
        }
    }

    fn is_ident(&self, expected: &str) -> bool {
        matches!(&self.peek().kind, TokenKind::Ident(s) if s == expected)
    }

    fn eat_ident(&mut self, expected: &str) -> bool {
        if self.is_ident(expected) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn expect_ident(&mut self) -> Result<String, CompileError> {
        match self.bump().kind {
            TokenKind::Ident(s) => Ok(s),
            _ => Err(self.err("Expected identifier")),
        }
    }

    fn expect_kind(&mut self, expected: &TokenKind) -> Result<(), CompileError> {
        if &self.peek().kind == expected {
            self.bump();
            Ok(())
        } else {
            Err(self.err(format!("Expected token {expected:?}")))
        }
    }

    fn parse_module(&mut self) -> Result<ComponentIr, CompileError> {
        // Skip leading imports/types/metadata, capture array constants, and locate component function.
        while !matches!(self.peek().kind, TokenKind::Eof) {
            if self.eat_ident("import") {
                self.skip_statement();
                continue;
            }
            if self.eat_ident("type") || self.eat_ident("interface") {
                self.skip_statement();
                continue;
            }
            if self.is_ident("export") {
                if matches!(
                    &self.peek_n(1).kind,
                    TokenKind::Ident(k) if k == "default" || k == "function"
                ) {
                    break;
                }
                self.bump(); // export
                if self.eat_ident("const") {
                    self.try_parse_array_const();
                } else {
                    self.skip_statement();
                }
                continue;
            }
            if self.eat_ident("const") {
                self.try_parse_array_const();
                continue;
            }
            if self.is_ident("function") {
                break;
            }
            self.bump();
        }

        let _ = self.eat_ident("export");
        let _ = self.eat_ident("default");
        if !self.eat_ident("function") {
            return Err(self.err("Expected `export default function ComponentName()`"));
        }

        let name = self.expect_ident()?;
        self.expect_kind(&TokenKind::LParen)?;
        self.skip_balanced(TokenKind::LParen, TokenKind::RParen)?;
        if self.peek().kind == TokenKind::Colon {
            self.bump();
            while self.peek().kind != TokenKind::LBrace && self.peek().kind != TokenKind::Eof {
                self.bump();
            }
        }
        self.expect_kind(&TokenKind::LBrace)?;

        let mut root: Option<JsxNodeIr> = None;
        while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
            self.check_unsupported_syntax()?;
            if self.peek().kind == TokenKind::Semicolon {
                self.bump();
                continue;
            }
            if self.eat_ident("type") || self.eat_ident("interface") {
                self.skip_statement();
                continue;
            }
            if self.eat_ident("const") || self.eat_ident("let") {
                if self.peek().kind == TokenKind::LBracket {
                    self.parse_use_state_decl()?;
                } else if self.peek().kind == TokenKind::LBrace {
                    self.try_parse_os_or_hook_destructure();
                } else if self.is_arrow_handler_decl() {
                    self.try_parse_local_handler()?;
                } else {
                    self.try_parse_local_const_expr();
                }
            } else if self.eat_ident("function") {
                self.try_parse_local_handler()?;
            } else if self.is_ident("async")
                && matches!(&self.peek_n(1).kind, TokenKind::Ident(f) if f == "function")
            {
                self.bump();
                self.bump();
                self.try_parse_local_handler()?;
            } else if self.eat_ident("if") {
                self.parse_if_statement(&mut root)?;
            } else if self.eat_ident("return") {
                let has_paren = self.peek().kind == TokenKind::LParen;
                if has_paren {
                    self.bump();
                }
                let parsed = self.parse_jsx_element()?;
                if root.is_none() {
                    root = Some(parsed);
                }
                if has_paren {
                    self.expect_kind(&TokenKind::RParen)?;
                }
                if self.peek().kind == TokenKind::Semicolon {
                    self.bump();
                }
            } else {
                let desc = match &self.peek().kind {
                    TokenKind::Ident(id) => format!("`{id}`"),
                    other => format!("{other:?}"),
                };
                return Err(self.err_code(
                    "PING-E1006",
                    format!("Unsupported statement {desc} inside component body"),
                ));
            }
        }

        let root = root.ok_or_else(|| self.err("Component has no JSX `return` statement"))?;
        Ok(ComponentIr {
            name,
            states: self.states.clone(),
            events: self.events.clone(),
            root,
        })
    }

    fn skip_statement(&mut self) {
        let mut brace_depth = 0usize;
        while self.peek().kind != TokenKind::Eof {
            match self.peek().kind {
                TokenKind::LBrace => {
                    brace_depth += 1;
                    self.bump();
                }
                TokenKind::RBrace => {
                    if brace_depth == 0 {
                        break;
                    }
                    brace_depth -= 1;
                    self.bump();
                    if brace_depth == 0 {
                        break;
                    }
                }
                TokenKind::Semicolon if brace_depth == 0 => {
                    self.bump();
                    break;
                }
                _ => {
                    self.bump();
                }
            }
        }
    }

    fn skip_balanced(&mut self, open: TokenKind, close: TokenKind) -> Result<(), CompileError> {
        let mut depth = 1usize;
        while depth > 0 {
            if self.peek().kind == TokenKind::Eof {
                return Err(self.err("Unexpected EOF while scanning balanced delimiters"));
            }
            let k = self.bump().kind;
            if k == open {
                depth += 1;
            } else if k == close {
                depth -= 1;
            }
        }
        Ok(())
    }

    fn parse_use_state_decl(&mut self) -> Result<(), CompileError> {
        self.expect_kind(&TokenKind::LBracket)?;
        let var_name = self.expect_ident()?;
        self.expect_kind(&TokenKind::Comma)?;
        let setter_name = self.expect_ident()?;
        self.expect_kind(&TokenKind::RBracket)?;
        self.expect_kind(&TokenKind::Equal)?;

        if !self.eat_ident("useState") {
            return Err(self.err("Only `useState(...)` destructuring is supported in v0.1"));
        }

        // Optional generic type parameter: `useState<number>(0)` or `useState<string | null>(null)`
        let mut is_string_hint = false;
        if self.peek().kind == TokenKind::LAngle {
            self.bump();
            let mut depth = 1usize;
            while depth > 0 && self.peek().kind != TokenKind::Eof {
                match &self.bump().kind {
                    TokenKind::LAngle => depth += 1,
                    TokenKind::RAngle => depth -= 1,
                    TokenKind::Ident(id) if id == "string" => is_string_hint = true,
                    _ => {}
                }
            }
        }

        self.expect_kind(&TokenKind::LParen)?;
        let (initial, initial_expr) = self.parse_state_init_value(is_string_hint)?;
        self.expect_kind(&TokenKind::RParen)?;
        if self.peek().kind == TokenKind::Semicolon {
            self.bump();
        }

        let slot = self.states.len();
        self.states.push(StateHookIr {
            slot,
            var_name,
            setter_name,
            initial,
            initial_expr,
        });
        Ok(())
    }

    fn parse_state_init_value(
        &mut self,
        is_string_hint: bool,
    ) -> Result<(StateValue, Option<ExprIr>), CompileError> {
        if let TokenKind::Ident(arr) = &self.peek().kind {
            if self.peek_n(1).kind == TokenKind::LBracket {
                let arr_name = arr.clone();
                let saved = self.pos;
                self.bump(); // ident
                self.bump(); // [
                if let TokenKind::Number(idx_f, false) = self.peek().kind {
                    let idx = idx_f as usize;
                    self.bump();
                    if self.peek().kind == TokenKind::RBracket
                        && self.peek_n(1).kind == TokenKind::Dot
                    {
                        self.bump(); // ]
                        self.bump(); // .
                        if let TokenKind::Ident(field) = self.peek().kind.clone() {
                            self.bump();
                            if let Some(val) = self
                                .array_consts
                                .get(&arr_name)
                                .and_then(|list| list.get(idx))
                                .and_then(|obj| obj.get(&field))
                            {
                                return Ok((val.clone(), None));
                            }
                        }
                    }
                }
                self.pos = saved;
            }
        }
        if self.is_ident("null") || self.is_ident("undefined") {
            self.bump();
            let val = if is_string_hint {
                StateValue::Text(String::new())
            } else {
                StateValue::Bool(false)
            };
            return Ok((val, None));
        }
        let saved = self.pos;
        if let Ok(expr) = self.parse_expr() {
            match &expr {
                ExprIr::Literal(lit) => return Ok((lit.clone(), None)),
                ExprIr::StorGet { default, .. } => {
                    let fallback = match default.as_ref() {
                        ExprIr::Literal(lit) => lit.clone(),
                        _ if is_string_hint => StateValue::Text(String::new()),
                        _ => StateValue::Text(String::new()),
                    };
                    return Ok((fallback, Some(expr)));
                }
                ExprIr::StorHas { .. } => {
                    return Ok((StateValue::Bool(false), Some(expr)));
                }
                _ => {
                    if let Some(val) = self.target.and_then(|t| eval_const_value(&expr, t)) {
                        return Ok((val, None));
                    }
                    let fallback = if is_string_hint {
                        StateValue::Text(String::new())
                    } else {
                        StateValue::Int(0)
                    };
                    return Ok((fallback, Some(expr)));
                }
            }
        }
        self.pos = saved;
        self.parse_literal_value().map(|v| (v, None))
    }

    fn parse_literal_value(&mut self) -> Result<StateValue, CompileError> {
        let negative = if self.peek().kind == TokenKind::Minus {
            self.bump();
            true
        } else {
            false
        };
        match self.bump().kind {
            TokenKind::Number(n, is_float) => {
                let v = if negative { -n } else { n };
                if is_float {
                    Ok(StateValue::Float(v))
                } else {
                    Ok(StateValue::Int(v as i64))
                }
            }
            TokenKind::StringLit(s) => Ok(StateValue::Text(s)),
            TokenKind::Ident(id) if id == "true" => Ok(StateValue::Bool(true)),
            TokenKind::Ident(id) if id == "false" => Ok(StateValue::Bool(false)),
            TokenKind::Ident(id) if id == "null" || id == "undefined" => {
                Ok(StateValue::Bool(false))
            }
            _ => Err(self.err("Expected literal initial value in `useState`")),
        }
    }

    fn parse_jsx_attr_name(&mut self) -> Result<String, CompileError> {
        let mut name = self.expect_ident()?;
        while self.peek().kind == TokenKind::Minus {
            self.bump();
            let part = self.expect_ident()?;
            name.push('-');
            name.push_str(&part);
        }
        Ok(name)
    }

    fn eval_template_literal(&self, raw_src_slice: &str) -> Option<String> {
        let inner = raw_src_slice.strip_prefix('`')?.strip_suffix('`')?;
        let mut out = String::new();
        let bytes = inner.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'$' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                i += 2;
                let expr_start = i;
                let mut depth = 1usize;
                let mut quote: Option<u8> = None;
                while i < bytes.len() && depth > 0 {
                    let b = bytes[i];
                    if let Some(q) = quote {
                        if b == b'\\' && i + 1 < bytes.len() {
                            i += 2;
                            continue;
                        }
                        if b == q {
                            quote = None;
                        }
                    } else {
                        match b {
                            b'"' | b'\'' | b'`' => quote = Some(b),
                            b'{' => depth += 1,
                            b'}' => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                    i += 1;
                }
                let expr_str = &inner[expr_start..i];
                if i < bytes.len() && bytes[i] == b'}' {
                    i += 1;
                }
                if let Some(evaluated) = self.eval_snippet_expr(expr_str) {
                    out.push_str(&evaluated.display());
                }
            } else {
                let ch = inner[i..].chars().next()?;
                out.push(ch);
                i += ch.len_utf8();
            }
        }
        Some(out.split_whitespace().collect::<Vec<_>>().join(" "))
    }

    fn parse_snippet_expr(&self, expr_src: &str) -> Option<ExprIr> {
        let toks = tokenize(expr_src).ok()?;
        let mut sub = Parser {
            src: expr_src,
            tokens: toks,
            pos: 0,
            file_path: self.file_path.clone(),
            target: self.target,
            os_aliases: self.os_aliases.clone(),
            native_aliases: self.native_aliases.clone(),
            array_consts: self.array_consts.clone(),
            item_bindings: self.item_bindings.clone(),
            derived_exprs: self.derived_exprs.clone(),
            object_props: self.object_props.clone(),
            local_handlers: self.local_handlers.clone(),
            imported_components: self.imported_components.clone(),
            imported_hooks: self.imported_hooks.clone(),
            active_form_submit: self.active_form_submit,
            event_param: self.event_param.clone(),
            states: self.states.clone(),
            events: Vec::new(),
            next_node_id: self.next_node_id,
            next_event_id: self.next_event_id,
        };
        sub.parse_expr().ok()
    }

    fn eval_snippet_expr(&self, expr_src: &str) -> Option<StateValue> {
        let expr = self.parse_snippet_expr(expr_src)?;
        let t = self.target.unwrap_or(CompileTarget::Web);
        eval_const_value(&expr, t)
    }

    fn parse_template_segments(&self, raw_src_slice: &str) -> Option<Vec<TextSegmentIr>> {
        let inner = raw_src_slice.strip_prefix('`')?.strip_suffix('`')?;
        let mut segments = Vec::new();
        let bytes = inner.as_bytes();
        let mut i = 0usize;
        let mut lit = String::new();
        while i < bytes.len() {
            if bytes[i] == b'$' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                if !lit.is_empty() {
                    segments.push(TextSegmentIr::Literal(std::mem::take(&mut lit)));
                }
                i += 2;
                let expr_start = i;
                let mut depth = 1usize;
                let mut quote: Option<u8> = None;
                while i < bytes.len() && depth > 0 {
                    let b = bytes[i];
                    if let Some(q) = quote {
                        if b == b'\\' && i + 1 < bytes.len() {
                            i += 2;
                            continue;
                        }
                        if b == q {
                            quote = None;
                        }
                    } else {
                        match b {
                            b'"' | b'\'' | b'`' => quote = Some(b),
                            b'{' => depth += 1,
                            b'}' => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                    i += 1;
                }
                let expr_str = &inner[expr_start..i];
                if i < bytes.len() && bytes[i] == b'}' {
                    i += 1;
                }
                if let Some(expr) = self.parse_snippet_expr(expr_str) {
                    if let Some(val) = self.target.and_then(|t| eval_const_value(&expr, t)) {
                        segments.push(TextSegmentIr::Literal(val.display()));
                    } else {
                        segments.push(TextSegmentIr::Expr(expr));
                    }
                }
            } else {
                let ch = inner[i..].chars().next()?;
                lit.push(ch);
                i += ch.len_utf8();
            }
        }
        if !lit.is_empty() {
            segments.push(TextSegmentIr::Literal(lit));
        }
        Some(segments)
    }

    fn expand_imported_component(
        &mut self,
        comp: LoadedComponent,
        raw_tag: &str,
    ) -> Result<JsxNodeIr, CompileError> {
        let mut array_args: HashMap<String, Vec<HashMap<String, StateValue>>> = HashMap::new();
        let mut item_args: HashMap<String, HashMap<String, StateValue>> = HashMap::new();
        let mut expr_args: HashMap<String, ExprIr> = HashMap::new();

        while self.peek().kind != TokenKind::RAngle
            && !(self.peek().kind == TokenKind::Slash && self.peek_n(1).kind == TokenKind::RAngle)
        {
            if self.peek().kind == TokenKind::Eof {
                return Err(self.err(format!("Unexpected EOF in <{raw_tag} ...>")));
            }
            let attr_name = self.parse_jsx_attr_name()?;
            if self.peek().kind == TokenKind::Equal {
                self.bump();
                match self.peek().kind.clone() {
                    TokenKind::StringLit(s) => {
                        self.bump();
                        expr_args.insert(attr_name, ExprIr::Literal(StateValue::Text(s)));
                    }
                    TokenKind::LBrace => {
                        self.bump();
                        if let TokenKind::Ident(id) = self.peek().kind.clone() {
                            if self.peek_n(1).kind == TokenKind::RBrace {
                                if let Some(arr) = self.array_consts.get(&id).cloned() {
                                    array_args.insert(attr_name, arr);
                                    self.bump();
                                    self.expect_kind(&TokenKind::RBrace)?;
                                    continue;
                                }
                                if let Some(item) = self.item_bindings.get(&id).cloned() {
                                    item_args.insert(attr_name, item);
                                    self.bump();
                                    self.expect_kind(&TokenKind::RBrace)?;
                                    continue;
                                }
                            }
                        }
                        if let Ok(e) = self.parse_expr() {
                            expr_args.insert(attr_name, e);
                        }
                        self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace)?;
                    }
                    _ => return Err(self.err("Expected string or `{...}` JSX attribute value")),
                }
            }
        }

        if self.peek().kind == TokenKind::Slash {
            self.bump();
            self.expect_kind(&TokenKind::RAngle)?;
        } else {
            self.expect_kind(&TokenKind::RAngle)?;
            // Skip children inside `<Comp>...</Comp>` if provided.
            let mut depth = 1usize;
            while depth > 0 && self.peek().kind != TokenKind::Eof {
                if self.peek().kind == TokenKind::LAngle && self.peek_n(1).kind == TokenKind::Slash
                {
                    if let TokenKind::Ident(close_id) = &self.peek_n(2).kind {
                        if close_id == raw_tag {
                            depth -= 1;
                            self.bump();
                            self.bump();
                            self.bump();
                            self.expect_kind(&TokenKind::RAngle)?;
                            continue;
                        }
                    }
                } else if self.peek().kind == TokenKind::LAngle {
                    if let TokenKind::Ident(open_id) = &self.peek_n(1).kind {
                        if open_id == raw_tag {
                            depth += 1;
                        }
                    }
                }
                self.bump();
            }
        }

        let mut merged_arrays = self.array_consts.clone();
        for (k, v) in array_args {
            merged_arrays.insert(k, v);
        }
        let mut merged_items = self.item_bindings.clone();
        for (k, v) in item_args {
            merged_items.insert(k, v);
        }
        let mut merged_derived = self.derived_exprs.clone();
        for (k, v) in expr_args {
            merged_derived.insert(k, v);
        }

        let mut sub = Parser {
            src: &comp.src,
            tokens: comp.tokens.clone(),
            pos: comp.body_start,
            file_path: self.file_path.clone(),
            target: self.target,
            os_aliases: HashMap::new(),
            native_aliases: HashMap::new(),
            array_consts: merged_arrays,
            item_bindings: merged_items,
            derived_exprs: merged_derived,
            object_props: HashMap::new(),
            local_handlers: HashMap::new(),
            imported_components: self.imported_components.clone(),
            imported_hooks: self.imported_hooks.clone(),
            active_form_submit: self.active_form_submit,
            event_param: None,
            states: std::mem::take(&mut self.states),
            events: std::mem::take(&mut self.events),
            next_node_id: self.next_node_id,
            next_event_id: self.next_event_id,
        };

        let _ = comp.params;
        let _ = comp.name;
        let mut sub_root: Option<JsxNodeIr> = None;
        while sub.peek().kind != TokenKind::RBrace && sub.peek().kind != TokenKind::Eof {
            if sub.eat_ident("const") || sub.eat_ident("let") {
                if sub.peek().kind == TokenKind::LBracket {
                    sub.parse_use_state_decl()?;
                } else if sub.peek().kind == TokenKind::LBrace {
                    sub.try_parse_os_or_hook_destructure();
                } else {
                    sub.skip_statement();
                }
            } else if sub.eat_ident("function") {
                sub.try_parse_local_handler()?;
            } else if sub.eat_ident("if") {
                sub.parse_if_statement(&mut sub_root)?;
            } else if sub.eat_ident("return") {
                let has_paren = sub.peek().kind == TokenKind::LParen;
                if has_paren {
                    sub.bump();
                }
                let parsed = sub.parse_jsx_element()?;
                if sub_root.is_none() {
                    sub_root = Some(parsed);
                }
                if has_paren {
                    sub.expect_kind(&TokenKind::RParen)?;
                }
                if sub.peek().kind == TokenKind::Semicolon {
                    sub.bump();
                }
            } else {
                sub.bump();
            }
        }

        self.states = sub.states;
        self.events = sub.events;
        self.next_node_id = sub.next_node_id;
        self.next_event_id = sub.next_event_id;

        sub_root.ok_or_else(|| self.err(format!("Component `<{raw_tag}>` returned no JSX")))
    }

    fn parse_jsx_element(&mut self) -> Result<JsxNodeIr, CompileError> {
        self.expect_kind(&TokenKind::LAngle)?;

        // Fragment `<>...</>`
        let is_fragment = self.peek().kind == TokenKind::RAngle;
        let raw_tag = if is_fragment {
            String::new()
        } else {
            self.expect_ident()?
        };

        if !is_fragment {
            if let Some(comp) = self.imported_components.get(&raw_tag).cloned() {
                return self.expand_imported_component(comp, &raw_tag);
            }
        }

        let is_safe_area = raw_tag == "SafeArea" || raw_tag == "StatusBar";
        let tag = if is_fragment {
            String::from("__fragment__")
        } else if is_safe_area {
            String::from("div")
        } else {
            raw_tag.clone()
        };

        let mut class_name = if is_safe_area {
            String::from("w-full flex flex-col")
        } else {
            String::new()
        };
        let mut class_segments: Vec<TextSegmentIr> = Vec::new();
        let mut on_click: Option<u32> = None;
        let mut on_change: Option<u32> = None;
        let mut form_submit_handler: Option<u32> = None;
        let mut button_type: Option<String> = None;
        let mut input_type: Option<String> = None;
        let mut input_value: Option<ExprIr> = None;
        let mut placeholder: Option<String> = None;
        let mut navigate_to: Option<String> = None;
        let mut sys_bar = if is_safe_area {
            Some(SystemBarStyle::default())
        } else {
            None
        };

        while self.peek().kind != TokenKind::RAngle
            && !(self.peek().kind == TokenKind::Slash && self.peek_n(1).kind == TokenKind::RAngle)
        {
            if self.peek().kind == TokenKind::Eof {
                return Err(self.err("Unexpected EOF inside JSX opening tag"));
            }
            let attr_name = self.parse_jsx_attr_name()?;
            if self.peek().kind == TokenKind::Equal {
                self.bump();
                match self.peek().kind.clone() {
                    TokenKind::StringLit(s) => {
                        self.bump();
                        if attr_name == "className" {
                            class_name = s;
                        } else if attr_name == "href" {
                            navigate_to = Some(s);
                        } else if attr_name == "type" {
                            if raw_tag == "button" {
                                button_type = Some(s);
                            } else if raw_tag == "input" {
                                input_type = Some(s);
                            }
                        } else if attr_name == "placeholder" && raw_tag == "input" {
                            placeholder = Some(s);
                        } else if let Some(bar) = sys_bar.as_mut() {
                            match attr_name.as_str() {
                                "backgroundColor" => {
                                    let tok = if s.starts_with('#') {
                                        format!("[{s}]")
                                    } else {
                                        s.clone()
                                    };
                                    bar.top_bg = parse_color(&tok);
                                }
                                "bottomBackgroundColor" => {
                                    let tok = if s.starts_with('#') {
                                        format!("[{s}]")
                                    } else {
                                        s.clone()
                                    };
                                    bar.bottom_bg = parse_color(&tok);
                                }
                                "iconStyle" => {
                                    bar.icon_style = Some(match s.as_str() {
                                        "dark" => IconStyle::Dark,
                                        "light" => IconStyle::Light,
                                        "auto" => IconStyle::Auto,
                                        _ => IconStyle::Inherit,
                                    });
                                }
                                _ => {}
                            }
                        }
                    }
                    TokenKind::LBrace => {
                        self.bump();
                        if attr_name == "onClick" {
                            let ev_id = self.parse_event_handler_attr()?;
                            on_click = Some(ev_id);
                        } else if attr_name == "onChange" && raw_tag == "input" {
                            let ev_id = self.parse_event_handler_attr()?;
                            on_change = Some(ev_id);
                        } else if attr_name == "onSubmit" && raw_tag == "form" {
                            let ev_id = self.parse_event_handler_attr()?;
                            form_submit_handler = Some(ev_id);
                        } else if attr_name == "placeholder" && raw_tag == "input" {
                            if let TokenKind::StringLit(s) = self.peek().kind.clone() {
                                self.bump();
                                placeholder = Some(s);
                            }
                            self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace)?;
                            continue;
                        } else if attr_name == "value" && raw_tag == "input" {
                            let saved_val = self.pos;
                            if let Ok(expr) = self.parse_expr() {
                                input_value = Some(expr);
                            } else {
                                self.pos = saved_val;
                            }
                            self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace)?;
                            continue;
                        } else if attr_name == "href" {
                            if let Some(resolved) = self.try_resolve_item_member() {
                                navigate_to = Some(resolved);
                            } else if let TokenKind::StringLit(s) = self.peek().kind.clone() {
                                self.bump();
                                navigate_to = Some(s);
                            }
                            self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace)?;
                            continue;
                        } else if attr_name == "className" {
                            let tok = self.peek().clone();
                            if matches!(tok.kind, TokenKind::StringLit(_))
                                && self.peek_n(1).kind == TokenKind::RBrace
                                && tok.end <= self.src.len()
                                && self.src[tok.start..tok.end].starts_with('`')
                                && self.src[tok.start..tok.end].contains("${")
                            {
                                let slice = &self.src[tok.start..tok.end];
                                if let Some(segs) = self.parse_template_segments(slice) {
                                    if segs.iter().all(|s| matches!(s, TextSegmentIr::Literal(_))) {
                                        class_name = segs
                                            .into_iter()
                                            .filter_map(|s| match s {
                                                TextSegmentIr::Literal(l) => Some(l),
                                                _ => None,
                                            })
                                            .collect::<Vec<_>>()
                                            .join("")
                                            .split_whitespace()
                                            .collect::<Vec<_>>()
                                            .join(" ");
                                    } else {
                                        class_segments = segs;
                                    }
                                } else if let Some(evaled) = self.eval_template_literal(slice) {
                                    class_name = evaled;
                                } else if let TokenKind::StringLit(s) = tok.kind {
                                    class_name = s;
                                }
                                self.bump();
                                self.expect_kind(&TokenKind::RBrace)?;
                                continue;
                            }
                            let saved_cls = self.pos;
                            if let Ok(expr) = self.parse_expr() {
                                if self.peek().kind == TokenKind::RBrace {
                                    self.bump();
                                    if let Some(StateValue::Text(cls)) =
                                        self.target.and_then(|t| eval_const_value(&expr, t))
                                    {
                                        class_name = cls;
                                    } else {
                                        class_segments = vec![TextSegmentIr::Expr(expr)];
                                    }
                                    continue;
                                }
                            }
                            self.pos = saved_cls;
                            if let TokenKind::StringLit(s) = self.peek().kind.clone() {
                                self.bump();
                                class_name = s;
                            }
                            self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace)?;
                            continue;
                        } else if let Some(bar) = sys_bar.as_mut() {
                            if matches!(attr_name.as_str(), "top" | "bottom") {
                                let b = match &self.peek().kind {
                                    TokenKind::Ident(v) if v == "true" => {
                                        self.bump();
                                        Some(true)
                                    }
                                    TokenKind::Ident(v) if v == "false" => {
                                        self.bump();
                                        Some(false)
                                    }
                                    _ => None,
                                };
                                if attr_name == "top" {
                                    bar.top_enabled = b;
                                } else {
                                    bar.bottom_enabled = b;
                                }
                            }
                            self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace)?;
                            continue;
                        } else {
                            self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace)?;
                            continue;
                        }
                        self.expect_kind(&TokenKind::RBrace)?;
                    }
                    _ => return Err(self.err("Expected string or `{...}` JSX attribute value")),
                }
            } else if let Some(bar) = sys_bar.as_mut() {
                match attr_name.as_str() {
                    "top" => bar.top_enabled = Some(true),
                    "bottom" => bar.bottom_enabled = Some(true),
                    _ => {}
                }
            }
        }

        if raw_tag == "button" && button_type.as_deref() == Some("submit") && on_click.is_none() {
            on_click = self.active_form_submit;
        }

        let node_id = self.next_node_id;
        self.next_node_id += 1;

        // Self-closing `<tag ... />`
        if self.peek().kind == TokenKind::Slash {
            self.bump();
            self.expect_kind(&TokenKind::RAngle)?;
            let mut text_segments = Vec::new();
            let mut input_slot = None;
            let mut is_password = false;
            if raw_tag == "input" {
                is_password = input_type.as_deref() == Some("password");
                if let Some(expr) = input_value {
                    if let ExprIr::StateRef(slot) = expr {
                        input_slot = Some(slot);
                    }
                    text_segments.push(TextSegmentIr::Expr(expr));
                }
            }
            return Ok(JsxNodeIr {
                id: node_id,
                tag,
                class_name,
                class_segments,
                on_click,
                input_slot,
                on_change,
                on_submit: if raw_tag == "input" {
                    self.active_form_submit
                } else {
                    None
                },
                is_password,
                placeholder,
                navigate_to,
                condition: None,
                system_bar: sys_bar,
                text_segments,
                children: Vec::new(),
            });
        }

        let prev_form_submit = self.active_form_submit;
        if raw_tag == "form" && form_submit_handler.is_some() {
            self.active_form_submit = form_submit_handler;
        }

        // Consume `>` and keep its byte end offset so we can extract verbatim JSX text.
        let gt_tok = self.bump();
        let mut text_cursor = gt_tok.end;
        let mut text_segments = Vec::new();
        let mut children = Vec::new();

        loop {
            if self.peek().kind == TokenKind::Eof {
                self.active_form_submit = prev_form_submit;
                return Err(self.err(format!("Unclosed JSX tag <{raw_tag}>")));
            }

            // Check closing tag `</tag>` or `</>`
            if self.peek().kind == TokenKind::LAngle && self.peek_n(1).kind == TokenKind::Slash {
                self.push_jsx_text(text_cursor, self.peek().start, &mut text_segments);
                self.bump(); // <
                self.bump(); // /
                if self.peek().kind != TokenKind::RAngle {
                    let close_tag = self.expect_ident()?;
                    if !raw_tag.is_empty() && close_tag != raw_tag {
                        self.active_form_submit = prev_form_submit;
                        return Err(self.err(format!(
                            "Mismatched closing tag </{close_tag}> for <{raw_tag}>"
                        )));
                    }
                }
                let close_gt = self.bump();
                if close_gt.kind != TokenKind::RAngle {
                    self.active_form_submit = prev_form_submit;
                    return Err(self.err("Expected `>` in closing JSX tag"));
                }
                break;
            }

            if self.peek().kind == TokenKind::LAngle {
                self.push_jsx_text(text_cursor, self.peek().start, &mut text_segments);
                let child = self.parse_jsx_element()?;
                let has_inline_text = text_segments.iter().any(|seg| match seg {
                    TextSegmentIr::Literal(s) => !s.trim().is_empty(),
                    TextSegmentIr::Expr(_) => true,
                });
                if child.tag == "__fragment__" && child.condition.is_none() {
                    children.extend(child.children);
                } else if has_inline_text
                    && matches!(
                        child.tag.as_str(),
                        "strong" | "b" | "em" | "i" | "code" | "small" | "span"
                    )
                    && child.on_click.is_none()
                    && child.navigate_to.is_none()
                    && child.condition.is_none()
                    && child.children.is_empty()
                {
                    text_segments.extend(child.text_segments);
                } else {
                    children.push(child);
                }
                text_cursor = self.tokens[self.pos.saturating_sub(1)].end;
                continue;
            }

            if self.peek().kind == TokenKind::LBrace {
                self.push_jsx_text(text_cursor, self.peek().start, &mut text_segments);
                self.bump(); // {
                if self.peek().kind == TokenKind::RBrace {
                    self.bump();
                    text_cursor = self.tokens[self.pos.saturating_sub(1)].end;
                    continue;
                }
                if self.is_array_map_expr() {
                    self.parse_array_map_expansion(&mut children)?;
                    text_cursor = self.tokens[self.pos.saturating_sub(1)].end;
                    continue;
                }
                if let Some(resolved) = self.try_resolve_item_member() {
                    self.expect_kind(&TokenKind::RBrace)?;
                    text_segments.push(TextSegmentIr::Literal(resolved));
                    text_cursor = self.tokens[self.pos.saturating_sub(1)].end;
                    continue;
                }
                let expr = self.parse_jsx_or()?;
                if self.peek().kind == TokenKind::AndAnd {
                    self.bump(); // &&
                    let has_paren = self.peek().kind == TokenKind::LParen;
                    if has_paren {
                        self.bump();
                    }
                    let mut cond_child = self.parse_jsx_element()?;
                    cond_child.condition = Some(expr);
                    if has_paren {
                        self.expect_kind(&TokenKind::RParen)?;
                    }
                    self.expect_kind(&TokenKind::RBrace)?;
                    children.push(cond_child);
                } else if self.peek().kind == TokenKind::Question {
                    if self.next_is_jsx_branch() {
                        self.parse_jsx_ternary_into(expr, &mut children)?;
                    } else {
                        self.bump(); // ?
                        let then_expr = self.parse_expr()?;
                        self.expect_kind(&TokenKind::Colon)?;
                        let else_expr = self.parse_expr()?;
                        text_segments.push(TextSegmentIr::Expr(ExprIr::Ternary {
                            cond: Box::new(expr),
                            then_expr: Box::new(then_expr),
                            else_expr: Box::new(else_expr),
                        }));
                    }
                    self.expect_kind(&TokenKind::RBrace)?;
                } else {
                    self.expect_kind(&TokenKind::RBrace)?;
                    text_segments.push(TextSegmentIr::Expr(expr));
                }
                text_cursor = self.tokens[self.pos.saturating_sub(1)].end;
                continue;
            }

            self.bump();
        }

        self.active_form_submit = prev_form_submit;

        // Trim leading/trailing pure whitespace from multi-line element text when children exist.
        if !children.is_empty() {
            text_segments.retain(|seg| match seg {
                TextSegmentIr::Literal(s) => !s.trim().is_empty(),
                TextSegmentIr::Expr(_) => true,
            });
        } else if let Some(TextSegmentIr::Literal(first)) = text_segments.first_mut() {
            *first = first.trim_start().to_string();
        }
        if let Some(TextSegmentIr::Literal(last)) = text_segments.last_mut() {
            if children.is_empty() {
                *last = last.trim_end().to_string();
            }
        }
        text_segments.retain(|seg| match seg {
            TextSegmentIr::Literal(s) => !s.is_empty(),
            TextSegmentIr::Expr(_) => true,
        });

        Ok(JsxNodeIr {
            id: node_id,
            tag,
            class_name,
            class_segments,
            on_click,
            input_slot: None,
            on_change: None,
            on_submit: None,
            is_password: false,
            placeholder: None,
            navigate_to,
            condition: None,
            system_bar: sys_bar,
            text_segments,
            children,
        })
    }

    fn next_is_jsx_branch(&self) -> bool {
        let mut idx = 1;
        while self.peek_n(idx).kind == TokenKind::LParen {
            idx += 1;
        }
        matches!(self.peek_n(idx).kind, TokenKind::LAngle)
            || matches!(&self.peek_n(idx).kind, TokenKind::Ident(s) if s == "null" || s == "undefined")
    }

    fn parse_jsx_ternary_into(
        &mut self,
        expr: ExprIr,
        children: &mut Vec<JsxNodeIr>,
    ) -> Result<(), CompileError> {
        self.bump(); // ?
        if let Some(mut then_node) = self.parse_optional_jsx_branch()? {
            then_node.condition = Some(expr.clone());
            children.push(then_node);
        }
        self.expect_kind(&TokenKind::Colon)?;
        let neg_expr = ExprIr::UnaryNot(Box::new(expr));
        if self.peek().kind != TokenKind::LAngle
            && self.peek().kind != TokenKind::LParen
            && !self.is_ident("null")
            && !self.is_ident("undefined")
        {
            let next_cond = self.parse_eq()?;
            if self.peek().kind == TokenKind::Question {
                let mut nested = Vec::new();
                self.parse_jsx_ternary_into(next_cond, &mut nested)?;
                for mut node in nested {
                    let combined = match node.condition {
                        Some(inner) => ExprIr::Binary {
                            op: BinOp::And,
                            left: Box::new(neg_expr.clone()),
                            right: Box::new(inner),
                        },
                        None => neg_expr.clone(),
                    };
                    node.condition = Some(combined);
                    children.push(node);
                }
                return Ok(());
            }
        }
        if let Some(mut else_node) = self.parse_optional_jsx_branch()? {
            else_node.condition = Some(neg_expr);
            children.push(else_node);
        }
        Ok(())
    }

    fn parse_optional_jsx_branch(&mut self) -> Result<Option<JsxNodeIr>, CompileError> {
        if self.eat_ident("null") || self.eat_ident("undefined") {
            return Ok(None);
        }
        let has_paren = self.peek().kind == TokenKind::LParen;
        if has_paren {
            self.bump();
        }
        let node = self.parse_jsx_element()?;
        if has_paren {
            self.expect_kind(&TokenKind::RParen)?;
        }
        Ok(Some(node))
    }

    fn try_parse_array_const(&mut self) {
        let saved = self.pos;
        let Ok(name) = self.expect_ident() else {
            self.pos = saved;
            self.skip_statement();
            return;
        };
        // Optional TypeScript type annotation `: Type[]` before `=`
        if self.peek().kind == TokenKind::Colon {
            self.bump();
            let mut depth = 0usize;
            while self.peek().kind != TokenKind::Eof {
                match self.peek().kind {
                    TokenKind::Equal if depth == 0 => break,
                    TokenKind::Semicolon if depth == 0 => {
                        self.pos = saved;
                        self.skip_statement();
                        return;
                    }
                    TokenKind::LBrace
                    | TokenKind::LBracket
                    | TokenKind::LParen
                    | TokenKind::LAngle => {
                        depth += 1;
                        self.bump();
                    }
                    TokenKind::RBrace
                    | TokenKind::RBracket
                    | TokenKind::RParen
                    | TokenKind::RAngle => {
                        depth = depth.saturating_sub(1);
                        self.bump();
                    }
                    _ => {
                        self.bump();
                    }
                }
            }
        }
        if self.peek().kind != TokenKind::Equal {
            self.pos = saved;
            self.skip_statement();
            return;
        }
        self.bump();
        if self.peek().kind != TokenKind::LBracket {
            self.pos = saved;
            self.skip_statement();
            return;
        }
        self.bump(); // [
        let mut items = Vec::new();
        while self.peek().kind != TokenKind::RBracket && self.peek().kind != TokenKind::Eof {
            if self.peek().kind == TokenKind::Comma {
                self.bump();
                continue;
            }
            if self.peek().kind != TokenKind::LBrace {
                self.pos = saved;
                self.skip_statement();
                return;
            }
            self.bump(); // {
            let mut obj = HashMap::new();
            while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
                if self.peek().kind == TokenKind::Comma {
                    self.bump();
                    continue;
                }
                let Ok(key) = self.expect_ident() else {
                    self.pos = saved;
                    self.skip_statement();
                    return;
                };
                if self.peek().kind != TokenKind::Colon {
                    self.pos = saved;
                    self.skip_statement();
                    return;
                }
                self.bump();
                if let Ok(val) = self.parse_literal_value() {
                    obj.insert(key, val);
                } else {
                    self.pos = saved;
                    self.skip_statement();
                    return;
                }
            }
            if self.peek().kind != TokenKind::RBrace {
                self.pos = saved;
                self.skip_statement();
                return;
            }
            self.bump(); // }
            items.push(obj);
        }
        if self.peek().kind == TokenKind::RBracket {
            self.bump();
            if self.peek().kind == TokenKind::Semicolon {
                self.bump();
            }
            self.array_consts.insert(name, items);
            return;
        }
        self.pos = saved;
        self.skip_statement();
    }

    fn is_array_map_expr(&self) -> bool {
        matches!(&self.peek().kind, TokenKind::Ident(arr) if self.array_consts.contains_key(arr))
            && self.peek_n(1).kind == TokenKind::Dot
            && matches!(&self.peek_n(2).kind, TokenKind::Ident(m) if m == "map")
    }

    fn try_resolve_item_member(&mut self) -> Option<String> {
        if self.peek_n(3).kind != TokenKind::RBrace {
            return None;
        }
        let TokenKind::Ident(obj) = self.peek().kind.clone() else {
            return None;
        };
        if self.peek_n(1).kind != TokenKind::Dot {
            return None;
        }
        let TokenKind::Ident(prop) = self.peek_n(2).kind.clone() else {
            return None;
        };
        let val = self.item_bindings.get(&obj)?.get(&prop)?.display();
        self.bump();
        self.bump();
        self.bump();
        Some(val)
    }

    fn parse_array_map_expansion(
        &mut self,
        children: &mut Vec<JsxNodeIr>,
    ) -> Result<(), CompileError> {
        let arr_name = self.expect_ident()?;
        self.expect_kind(&TokenKind::Dot)?;
        let _map = self.expect_ident()?;
        self.expect_kind(&TokenKind::LParen)?;
        let inner_paren = self.peek().kind == TokenKind::LParen;
        if inner_paren {
            self.bump();
        }
        let param = self.expect_ident()?;
        if inner_paren {
            self.skip_balanced(TokenKind::LParen, TokenKind::RParen)?;
        }
        self.expect_kind(&TokenKind::Arrow)?;

        let items = self
            .array_consts
            .get(&arr_name)
            .cloned()
            .unwrap_or_default();
        let body_start = self.pos;

        if items.is_empty() {
            if self.peek().kind == TokenKind::LBrace {
                self.bump();
                self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace)?;
            }
            self.skip_balanced(TokenKind::LParen, TokenKind::RParen)?;
            self.expect_kind(&TokenKind::RBrace)?;
            return Ok(());
        }

        for item_map in items {
            self.pos = body_start;
            self.item_bindings.insert(param.clone(), item_map);
            let mut item_node: Option<JsxNodeIr> = None;
            if self.peek().kind == TokenKind::LBrace {
                self.bump();
                while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
                    if self.eat_ident("return") {
                        let has_p = self.peek().kind == TokenKind::LParen;
                        if has_p {
                            self.bump();
                        }
                        let parsed = self.parse_jsx_element()?;
                        item_node = Some(parsed);
                        if has_p {
                            self.expect_kind(&TokenKind::RParen)?;
                        }
                        if self.peek().kind == TokenKind::Semicolon {
                            self.bump();
                        }
                    } else {
                        self.skip_statement();
                    }
                }
                self.expect_kind(&TokenKind::RBrace)?;
            } else {
                let has_p = self.peek().kind == TokenKind::LParen;
                if has_p {
                    self.bump();
                }
                item_node = Some(self.parse_jsx_element()?);
                if has_p {
                    self.expect_kind(&TokenKind::RParen)?;
                }
            }
            if let Some(node) = item_node {
                if node.tag == "__fragment__" && node.condition.is_none() {
                    children.extend(node.children);
                } else {
                    children.push(node);
                }
            }
        }
        self.item_bindings.remove(&param);
        self.expect_kind(&TokenKind::RParen)?;
        self.expect_kind(&TokenKind::RBrace)?;
        Ok(())
    }

    fn try_parse_local_const_expr(&mut self) {
        let saved = self.pos;
        if let TokenKind::Ident(var_name) = self.peek().kind.clone() {
            self.bump();
            if self.peek().kind == TokenKind::Equal {
                self.bump();
                if let Ok(expr) = self.parse_expr() {
                    if matches!(self.peek().kind, TokenKind::Semicolon | TokenKind::Eof)
                        || self.is_ident("return")
                        || self.is_ident("const")
                        || self.is_ident("let")
                        || self.peek().kind == TokenKind::RBrace
                    {
                        if self.peek().kind == TokenKind::Semicolon {
                            self.bump();
                        }
                        self.derived_exprs.insert(var_name, expr);
                        return;
                    }
                }
            }
        }
        self.pos = saved;
        self.skip_statement();
    }

    fn try_parse_os_or_hook_destructure(&mut self) {
        let saved = self.pos;
        if self.peek().kind != TokenKind::LBrace {
            self.skip_statement();
            return;
        }
        self.bump(); // {
        let mut names = Vec::new();
        while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
            if let TokenKind::Ident(prop) = self.peek().kind.clone() {
                self.bump();
                if self.peek().kind == TokenKind::Colon {
                    self.bump();
                    if let TokenKind::Ident(alias) = self.peek().kind.clone() {
                        self.bump();
                        names.push((alias, prop));
                    }
                } else {
                    names.push((prop.clone(), prop));
                }
            } else if self.peek().kind == TokenKind::Comma {
                self.bump();
            } else {
                break;
            }
        }
        if self.peek().kind == TokenKind::RBrace {
            self.bump();
            if self.peek().kind == TokenKind::Equal {
                self.bump();
                if self.eat_ident("os") {
                    for (alias, prop) in names {
                        self.os_aliases.insert(alias, prop);
                    }
                    if self.peek().kind == TokenKind::Semicolon {
                        self.bump();
                    }
                    return;
                }
                if self.eat_ident("native") {
                    for (alias, prop) in names {
                        self.native_aliases.insert(alias, prop);
                    }
                    if self.peek().kind == TokenKind::Semicolon {
                        self.bump();
                    }
                    return;
                }
                if let TokenKind::Ident(hook_name) = self.peek().kind.clone() {
                    if let Some(hook) = self.imported_hooks.get(&hook_name).cloned() {
                        self.bump(); // hook_name
                        if self.peek().kind == TokenKind::LParen {
                            self.bump();
                            let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                        }
                        if self.peek().kind == TokenKind::Semicolon {
                            self.bump();
                        }
                        self.instantiate_hook(hook, &names);
                        return;
                    }
                }
            }
        }
        self.pos = saved;
        self.skip_statement();
    }

    fn instantiate_hook(&mut self, hook: LoadedHook, destructured: &[(String, String)]) {
        let alias_for = |prop: &str| -> String {
            destructured
                .iter()
                .find(|(_, orig)| orig == prop)
                .map(|(alias, _)| alias.clone())
                .unwrap_or_else(|| prop.to_string())
        };

        let mut setter_to_slot: HashMap<String, usize> = HashMap::new();
        let slot_offset = self.states.len();
        for (idx, (var_name, setter_name, initial)) in hook.states.iter().enumerate() {
            let slot = slot_offset + idx;
            let bound_var = alias_for(var_name);
            self.states.push(StateHookIr {
                slot,
                var_name: bound_var,
                setter_name: setter_name.clone(),
                initial: initial.clone(),
                initial_expr: None,
            });
            setter_to_slot.insert(setter_name.clone(), slot);
        }

        for (key, expr) in hook.derived {
            let mut remapped = expr;
            shift_expr_slots(&mut remapped, slot_offset);
            self.derived_exprs.insert(alias_for(&key), remapped);
        }

        for (obj_name, fields) in hook.object_props {
            let mut remapped_fields = HashMap::new();
            for (k, mut expr) in fields {
                shift_expr_slots(&mut expr, slot_offset);
                remapped_fields.insert(k, expr);
            }
            self.object_props
                .insert(alias_for(&obj_name), remapped_fields);
        }

        for (action_name, steps) in hook.actions {
            let mut actions = Vec::new();
            for step in steps {
                match step {
                    HookAction::Literal(setter, val) => {
                        if let Some(&slot) = setter_to_slot.get(&setter) {
                            actions.push(HandlerActionIr::SetState {
                                slot,
                                value: ExprIr::Literal(val),
                            });
                        }
                    }
                    HookAction::BoolTrue(setter) => {
                        if let Some(&slot) = setter_to_slot.get(&setter) {
                            actions.push(HandlerActionIr::SetState {
                                slot,
                                value: ExprIr::Literal(StateValue::Bool(true)),
                            });
                        }
                    }
                    HookAction::Expr(setter, mut expr) => {
                        if let Some(&slot) = setter_to_slot.get(&setter) {
                            shift_expr_slots(&mut expr, slot_offset);
                            actions.push(HandlerActionIr::SetState { slot, value: expr });
                        }
                    }
                }
            }
            self.local_handlers.insert(alias_for(&action_name), actions);
        }
    }

    fn is_arrow_handler_decl(&self) -> bool {
        if !matches!(self.peek().kind, TokenKind::Ident(_)) {
            return false;
        }
        if self.peek_n(1).kind != TokenKind::Equal {
            return false;
        }
        let mut idx = 2usize;
        if matches!(&self.peek_n(idx).kind, TokenKind::Ident(id) if id == "async") {
            idx += 1;
        }
        if self.peek_n(idx).kind == TokenKind::LParen {
            idx += 1;
            let mut depth = 1usize;
            while depth > 0 && self.peek_n(idx).kind != TokenKind::Eof {
                match self.peek_n(idx).kind {
                    TokenKind::LParen => depth += 1,
                    TokenKind::RParen => depth -= 1,
                    _ => {}
                }
                idx += 1;
            }
            return self.peek_n(idx).kind == TokenKind::Arrow;
        }
        false
    }

    fn try_parse_local_handler(&mut self) -> Result<(), CompileError> {
        let Ok(fn_name) = self.expect_ident() else {
            self.skip_statement();
            return Ok(());
        };
        if self.peek().kind == TokenKind::Equal {
            self.bump();
        }
        let _ = self.eat_ident("async");
        if self.peek().kind == TokenKind::LParen {
            self.bump();
            let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
        }
        if self.peek().kind == TokenKind::Arrow {
            self.bump();
        } else if self.peek().kind == TokenKind::Colon {
            self.bump();
            while self.peek().kind != TokenKind::LBrace && self.peek().kind != TokenKind::Eof {
                self.bump();
            }
        }
        if self.peek().kind != TokenKind::LBrace {
            self.skip_statement();
            return Ok(());
        }
        let actions = self.parse_handler_block()?;
        if !actions.is_empty() {
            self.local_handlers.insert(fn_name, actions);
        }
        Ok(())
    }

    fn parse_handler_block(&mut self) -> Result<Vec<HandlerActionIr>, CompileError> {
        if self.peek().kind != TokenKind::LBrace {
            return Ok(Vec::new());
        }
        self.bump(); // {
        let saved_derived = self.derived_exprs.clone();
        let mut async_bindings: HashMap<String, (String, String, ExprIr)> = HashMap::new();
        let mut actions = Vec::new();
        while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
            if self.eat_ident("try") {
                let try_err_loc = self.err_code(
                    "PING-E1001",
                    "Unsupported syntax: `try`/`catch` is only supported around async `fetch(...)` operations in Native AOT",
                );
                let mut try_actions = self.parse_handler_block()?;
                if !self.eat_ident("catch") {
                    return Err(try_err_loc);
                }
                if self.peek().kind == TokenKind::LParen {
                    self.bump();
                    let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                }
                let catch_actions = self.parse_handler_block()?;
                if self.eat_ident("finally") {
                    return Err(try_err_loc);
                }
                let has_fetch_async = try_actions.iter().any(|act| {
                    matches!(
                        act,
                        HandlerActionIr::NativeAsyncToSlot { module, .. } if module == "fetch"
                    )
                });
                if !has_fetch_async {
                    return Err(try_err_loc);
                }
                let catch_id = self.next_event_id;
                self.next_event_id += 1;
                self.events.push(EventHandlerIr {
                    id: catch_id,
                    actions: catch_actions,
                });
                for act in &mut try_actions {
                    if let HandlerActionIr::NativeAsyncToSlot {
                        module,
                        reject_event,
                        ..
                    } = act
                    {
                        if module == "fetch" {
                            *reject_event = Some(catch_id);
                        }
                    }
                }
                actions.extend(try_actions);
                continue;
            }
            self.check_unsupported_syntax()?;
            if self.peek().kind == TokenKind::Semicolon {
                self.bump();
                continue;
            }
            if self.eat_ident("const") || self.eat_ident("let") {
                if let TokenKind::Ident(var_name) = self.peek().kind.clone() {
                    self.bump();
                    if self.peek().kind == TokenKind::Equal {
                        self.bump();
                        let _ = self.eat_ident("await");
                        if self.is_ident("fetch") && self.peek_n(1).kind == TokenKind::LParen {
                            self.bump(); // fetch
                            self.bump(); // (
                            let url_expr = self.parse_expr().unwrap_or_else(|_| {
                                ExprIr::Literal(StateValue::Text(String::new()))
                            });
                            while self.peek().kind != TokenKind::RParen
                                && self.peek().kind != TokenKind::Eof
                            {
                                if self.peek().kind == TokenKind::LBrace {
                                    self.bump();
                                    let _ =
                                        self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace);
                                } else {
                                    self.bump();
                                }
                            }
                            if self.peek().kind == TokenKind::RParen {
                                self.bump();
                            }
                            async_bindings.insert(
                                var_name.clone(),
                                ("fetch".to_string(), "request".to_string(), url_expr),
                            );
                        } else if matches!(&self.peek().kind, TokenKind::Ident(resp_var) if async_bindings.contains_key(resp_var))
                            && self.peek_n(1).kind == TokenKind::Dot
                        {
                            let TokenKind::Ident(resp_var) = self.bump().kind else {
                                unreachable!();
                            };
                            self.bump(); // .
                            let method = self.expect_ident().unwrap_or_else(|_| "json".into());
                            if self.peek().kind == TokenKind::LParen {
                                self.bump();
                                let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                            }
                            if let Some((_, _, url_expr)) = async_bindings.get(&resp_var).cloned() {
                                let norm_method = if method == "text" { "text" } else { "json" };
                                async_bindings.insert(
                                    var_name.clone(),
                                    ("fetch".to_string(), norm_method.to_string(), url_expr),
                                );
                            }
                        } else if matches!(&self.peek().kind, TokenKind::Ident(id) if (id == "native" || self.native_aliases.contains_key(id)) && self.peek_n(1).kind == TokenKind::Dot)
                        {
                            if let Some((m, meth, arg)) = self.parse_native_call_parts() {
                                async_bindings.insert(var_name.clone(), (m, meth, arg));
                            }
                        } else if let Ok(expr) = self.parse_expr() {
                            self.derived_exprs.insert(var_name, expr);
                        }
                    }
                }
                if self.peek().kind == TokenKind::Semicolon {
                    self.bump();
                }
                continue;
            }

            if self.eat_ident("await") {
                continue;
            }

            if self.eat_ident("if") {
                if let Some(if_action) = self.parse_handler_if()? {
                    actions.push(if_action);
                    continue;
                }
            }

            if let TokenKind::Ident(callee) = self.peek().kind.clone() {
                if (callee == "stor" || callee == "storage")
                    && self.peek_n(1).kind == TokenKind::Dot
                {
                    if let Some(act) = self.try_parse_stor_action() {
                        actions.push(act);
                        if self.peek().kind == TokenKind::Semicolon {
                            self.bump();
                        }
                        continue;
                    }
                }
                if (callee == "native" || self.native_aliases.contains_key(&callee))
                    && self.peek_n(1).kind == TokenKind::Dot
                {
                    if let Some(act) = self.try_parse_native_action() {
                        actions.push(act);
                        if self.peek().kind == TokenKind::Semicolon {
                            self.bump();
                        }
                        continue;
                    }
                }
                // Allow DOM event helpers such as `e.preventDefault()` / `e.stopPropagation()`.
                if self.peek_n(1).kind == TokenKind::Dot
                    && matches!(&self.peek_n(2).kind, TokenKind::Ident(m) if m == "preventDefault" || m == "stopPropagation")
                {
                    self.bump();
                    self.bump();
                    self.bump();
                    if self.peek().kind == TokenKind::LParen {
                        self.bump();
                        let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                    }
                    if self.peek().kind == TokenKind::Semicolon {
                        self.bump();
                    }
                    continue;
                }
                if let Some(bound_actions) = self.local_handlers.get(&callee).cloned() {
                    self.bump();
                    if self.peek().kind == TokenKind::LParen {
                        self.bump();
                        let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                    }
                    if self.peek().kind == TokenKind::Semicolon {
                        self.bump();
                    }
                    actions.extend(bound_actions);
                    continue;
                }
                if let Some(slot) = self
                    .states
                    .iter()
                    .find(|s| s.setter_name == callee)
                    .map(|s| s.slot)
                {
                    if self.peek_n(1).kind == TokenKind::LParen {
                        if let TokenKind::Ident(arg_var) = &self.peek_n(2).kind {
                            if self.peek_n(3).kind == TokenKind::RParen {
                                if let Some((mod_name, method_name, arg_expr)) =
                                    async_bindings.get(arg_var).cloned()
                                {
                                    self.bump(); // setter
                                    self.bump(); // (
                                    self.bump(); // arg_var
                                    self.bump(); // )
                                    if self.peek().kind == TokenKind::Semicolon {
                                        self.bump();
                                    }
                                    actions.push(HandlerActionIr::NativeAsyncToSlot {
                                        module: mod_name,
                                        method: method_name,
                                        arg: arg_expr,
                                        target_slot: slot,
                                        reject_event: None,
                                    });
                                    continue;
                                }
                            }
                        }
                    }
                    if let Ok(act) = self.parse_setter_call() {
                        actions.push(act);
                        if self.peek().kind == TokenKind::Semicolon {
                            self.bump();
                        }
                        continue;
                    }
                }
            }
            let desc = match &self.peek().kind {
                TokenKind::Ident(id) => format!("`{id}`"),
                other => format!("{other:?}"),
            };
            return Err(self.err_code(
                "PING-E1005",
                format!("Unsupported statement {desc} inside event handler"),
            ));
        }
        if self.peek().kind == TokenKind::RBrace {
            self.bump();
        }
        self.derived_exprs = saved_derived;
        Ok(actions)
    }

    fn parse_handler_if(&mut self) -> Result<Option<HandlerActionIr>, CompileError> {
        self.expect_kind(&TokenKind::LParen)?;
        let cond = self.parse_expr()?;
        self.expect_kind(&TokenKind::RParen)?;
        let then_actions = if self.peek().kind == TokenKind::LBrace {
            self.parse_handler_block()?
        } else {
            Vec::new()
        };
        let else_actions = if self.eat_ident("else") {
            if self.eat_ident("if") {
                self.parse_handler_if()?.into_iter().collect()
            } else if self.peek().kind == TokenKind::LBrace {
                self.parse_handler_block()?
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };
        Ok(Some(HandlerActionIr::If {
            cond,
            then_actions,
            else_actions,
        }))
    }

    fn try_parse_stor_action(&mut self) -> Option<HandlerActionIr> {
        let saved = self.pos;
        self.bump(); // stor / storage
        if self.peek().kind != TokenKind::Dot {
            self.pos = saved;
            return None;
        }
        self.bump(); // .
        let TokenKind::Ident(method) = self.peek().kind.clone() else {
            self.pos = saved;
            return None;
        };
        self.bump();
        if self.peek().kind != TokenKind::LParen {
            self.pos = saved;
            return None;
        }
        self.bump(); // (
        match method.as_str() {
            "set" => {
                let key = self.parse_expr().ok()?;
                self.expect_kind(&TokenKind::Comma).ok()?;
                let value = self.parse_expr().ok()?;
                self.expect_kind(&TokenKind::RParen).ok()?;
                Some(HandlerActionIr::StorSet { key, value })
            }
            "remove" => {
                let key = self.parse_expr().ok()?;
                self.expect_kind(&TokenKind::RParen).ok()?;
                Some(HandlerActionIr::StorRemove { key })
            }
            "clear" => {
                self.expect_kind(&TokenKind::RParen).ok()?;
                Some(HandlerActionIr::StorClear)
            }
            _ => {
                self.pos = saved;
                None
            }
        }
    }

    fn parse_native_call_parts(&mut self) -> Option<(String, String, ExprIr)> {
        let saved = self.pos;
        let TokenKind::Ident(first) = self.peek().kind.clone() else {
            return None;
        };
        let (module, method) = if first == "native" {
            self.bump(); // native
            if self.peek().kind != TokenKind::Dot {
                self.pos = saved;
                return None;
            }
            self.bump(); // .
            let TokenKind::Ident(mod_name) = self.peek().kind.clone() else {
                self.pos = saved;
                return None;
            };
            self.bump();
            if self.peek().kind != TokenKind::Dot {
                self.pos = saved;
                return None;
            }
            self.bump(); // .
            let TokenKind::Ident(method_name) = self.peek().kind.clone() else {
                self.pos = saved;
                return None;
            };
            self.bump();
            (mod_name, method_name)
        } else {
            let mod_name = self.native_aliases.get(&first).cloned()?;
            self.bump(); // aliased module
            if self.peek().kind != TokenKind::Dot {
                self.pos = saved;
                return None;
            }
            self.bump(); // .
            let TokenKind::Ident(method_name) = self.peek().kind.clone() else {
                self.pos = saved;
                return None;
            };
            self.bump();
            (mod_name, method_name)
        };

        if self.peek().kind != TokenKind::LParen {
            self.pos = saved;
            return None;
        }
        self.bump(); // (

        let arg = if self.peek().kind == TokenKind::RParen {
            ExprIr::Literal(StateValue::Text(String::new()))
        } else if self.peek().kind == TokenKind::LBrace {
            // Object options `{ text: "...", reason: "...", facing: "...", color: "..." }`
            let start = self.peek().start;
            self.bump(); // {
            let _ = self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace);
            let raw = self.src.get(start..self.pos_end(start)).unwrap_or("");
            let summary = extract_native_option_summary(raw);
            ExprIr::Literal(StateValue::Text(summary))
        } else if let Ok(expr) = self.parse_expr() {
            while self.peek().kind != TokenKind::RParen && self.peek().kind != TokenKind::Eof {
                self.bump();
            }
            expr
        } else {
            let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
            return Some((
                module,
                method,
                ExprIr::Literal(StateValue::Text(String::new())),
            ));
        };

        if self.peek().kind == TokenKind::RParen {
            self.bump();
        }
        Some((module, method, arg))
    }

    fn pos_end(&self, fallback: usize) -> usize {
        self.tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.end)
            .unwrap_or(fallback)
    }

    fn try_parse_native_action(&mut self) -> Option<HandlerActionIr> {
        let (module, method, arg) = self.parse_native_call_parts()?;
        Some(HandlerActionIr::NativeCall {
            module,
            method,
            arg,
        })
    }

    fn parse_if_statement(&mut self, root: &mut Option<JsxNodeIr>) -> Result<(), CompileError> {
        self.expect_kind(&TokenKind::LParen)?;
        let cond = self.parse_expr()?;
        self.expect_kind(&TokenKind::RParen)?;
        self.expect_kind(&TokenKind::LBrace)?;

        let decision = self.target.and_then(|t| eval_const_bool(&cond, t));
        if decision == Some(false) {
            // Compile-time DCE: skip false `if` block completely.
            self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace)?;
            if self.eat_ident("else") {
                if self.peek().kind == TokenKind::LBrace {
                    self.bump();
                    self.parse_block_for_return(root)?;
                } else if self.eat_ident("if") {
                    self.parse_if_statement(root)?;
                }
            }
            return Ok(());
        }

        self.parse_block_for_return(root)?;
        if self.eat_ident("else") {
            if decision == Some(true) {
                // Skip dead `else` block.
                if self.peek().kind == TokenKind::LBrace {
                    self.bump();
                    self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace)?;
                } else {
                    self.skip_statement();
                }
            } else if self.peek().kind == TokenKind::LBrace {
                self.bump();
                self.parse_block_for_return(root)?;
            } else if self.eat_ident("if") {
                self.parse_if_statement(root)?;
            }
        }
        Ok(())
    }

    fn parse_block_for_return(&mut self, root: &mut Option<JsxNodeIr>) -> Result<(), CompileError> {
        while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
            if self.eat_ident("return") {
                let has_paren = self.peek().kind == TokenKind::LParen;
                if has_paren {
                    self.bump();
                }
                let node = self.parse_jsx_element()?;
                if root.is_none() {
                    *root = Some(node);
                }
                if has_paren {
                    self.expect_kind(&TokenKind::RParen)?;
                }
                if self.peek().kind == TokenKind::Semicolon {
                    self.bump();
                }
            } else {
                self.bump();
            }
        }
        if self.peek().kind == TokenKind::RBrace {
            self.bump();
        }
        Ok(())
    }

    fn push_jsx_text(&self, start: usize, end: usize, out: &mut Vec<TextSegmentIr>) {
        if end <= start || end > self.src.len() {
            return;
        }
        let raw = &self.src[start..end];
        let collapsed = decode_jsx_entities(&collapse_jsx_whitespace(raw));
        if !collapsed.is_empty() {
            out.push(TextSegmentIr::Literal(collapsed));
        }
    }

    fn parse_event_handler_attr(&mut self) -> Result<u32, CompileError> {
        if let TokenKind::Ident(fn_name) = self.peek().kind.clone() {
            if self.peek_n(1).kind == TokenKind::RBrace {
                self.bump();
                let actions = self
                    .local_handlers
                    .get(&fn_name)
                    .cloned()
                    .unwrap_or_default();
                let id = self.next_event_id;
                self.next_event_id += 1;
                self.events.push(EventHandlerIr { id, actions });
                return Ok(id);
            }
        }
        self.parse_event_handler()
    }

    fn parse_event_handler(&mut self) -> Result<u32, CompileError> {
        let _ = self.eat_ident("async");
        self.expect_kind(&TokenKind::LParen)?;
        let prev_param = self.event_param.clone();
        if let TokenKind::Ident(param) = self.peek().kind.clone() {
            self.bump();
            self.event_param = Some(param);
            if self.peek().kind == TokenKind::Colon {
                self.bump();
                while self.peek().kind != TokenKind::RParen && self.peek().kind != TokenKind::Eof {
                    self.bump();
                }
            }
        }
        self.expect_kind(&TokenKind::RParen)?;
        self.expect_kind(&TokenKind::Arrow)?;

        let mut actions = Vec::new();
        if self.peek().kind == TokenKind::LBrace {
            actions = self.parse_handler_block()?;
        } else if let Some(bound_actions) = self.try_parse_inline_handler_call() {
            actions = bound_actions;
        } else if (self.is_ident("stor") || self.is_ident("storage"))
            && self.peek_n(1).kind == TokenKind::Dot
        {
            if let Some(act) = self.try_parse_stor_action() {
                actions.push(act);
            }
        } else if matches!(&self.peek().kind, TokenKind::Ident(id) if (id == "native" || self.native_aliases.contains_key(id)) && self.peek_n(1).kind == TokenKind::Dot)
        {
            if let Some(act) = self.try_parse_native_action() {
                actions.push(act);
            }
        } else {
            actions.push(self.parse_setter_call()?);
        }
        self.event_param = prev_param;

        let id = self.next_event_id;
        self.next_event_id += 1;
        self.events.push(EventHandlerIr { id, actions });
        Ok(id)
    }

    fn try_parse_inline_handler_call(&mut self) -> Option<Vec<HandlerActionIr>> {
        let TokenKind::Ident(callee) = self.peek().kind.clone() else {
            return None;
        };
        let actions = self.local_handlers.get(&callee)?.clone();
        self.bump();
        if self.peek().kind == TokenKind::LParen {
            self.bump();
            let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
        }
        Some(actions)
    }

    fn parse_setter_call(&mut self) -> Result<HandlerActionIr, CompileError> {
        let setter_name = self.expect_ident()?;
        let slot = self
            .states
            .iter()
            .find(|s| s.setter_name == setter_name)
            .map(|s| s.slot)
            .ok_or_else(|| self.err(format!("Unknown state setter `{setter_name}`")))?;

        self.expect_kind(&TokenKind::LParen)?;
        let value = self.parse_expr()?;
        self.expect_kind(&TokenKind::RParen)?;
        Ok(HandlerActionIr::SetState { slot, value })
    }

    fn parse_expr(&mut self) -> Result<ExprIr, CompileError> {
        self.parse_ternary()
    }

    fn parse_ternary(&mut self) -> Result<ExprIr, CompileError> {
        let cond = self.parse_or()?;
        if self.peek().kind == TokenKind::Question {
            self.bump();
            let then_expr = self.parse_ternary()?;
            self.expect_kind(&TokenKind::Colon)?;
            let else_expr = self.parse_ternary()?;
            return Ok(ExprIr::Ternary {
                cond: Box::new(cond),
                then_expr: Box::new(then_expr),
                else_expr: Box::new(else_expr),
            });
        }
        Ok(cond)
    }

    fn parse_or(&mut self) -> Result<ExprIr, CompileError> {
        let mut left = self.parse_and()?;
        while self.peek().kind == TokenKind::OrOr {
            self.bump();
            let right = self.parse_and()?;
            left = ExprIr::Binary {
                op: BinOp::Or,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_jsx_or(&mut self) -> Result<ExprIr, CompileError> {
        let mut left = self.parse_jsx_and()?;
        while self.peek().kind == TokenKind::OrOr {
            self.bump();
            let right = self.parse_jsx_and()?;
            left = ExprIr::Binary {
                op: BinOp::Or,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_jsx_and(&mut self) -> Result<ExprIr, CompileError> {
        let mut left = self.parse_eq()?;
        while self.peek().kind == TokenKind::AndAnd && !self.next_is_jsx_branch() {
            self.bump();
            let right = self.parse_eq()?;
            left = ExprIr::Binary {
                op: BinOp::And,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<ExprIr, CompileError> {
        let mut left = self.parse_eq()?;
        while self.peek().kind == TokenKind::AndAnd {
            self.bump();
            let right = self.parse_eq()?;
            left = ExprIr::Binary {
                op: BinOp::And,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_eq(&mut self) -> Result<ExprIr, CompileError> {
        let mut left = self.parse_rel()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::EqEq => BinOp::Eq,
                TokenKind::NotEq => BinOp::NotEq,
                _ => break,
            };
            self.bump();
            let right = self.parse_rel()?;
            left = ExprIr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_rel(&mut self) -> Result<ExprIr, CompileError> {
        let mut left = self.parse_add_sub()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::LAngle => BinOp::Lt,
                TokenKind::LtEq => BinOp::LtEq,
                TokenKind::RAngle => BinOp::Gt,
                TokenKind::GtEq => BinOp::GtEq,
                _ => break,
            };
            self.bump();
            let right = self.parse_add_sub()?;
            left = ExprIr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_add_sub(&mut self) -> Result<ExprIr, CompileError> {
        let mut left = self.parse_mul_div()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Plus => BinOp::Add,
                TokenKind::Minus => BinOp::Sub,
                _ => break,
            };
            self.bump();
            let right = self.parse_mul_div()?;
            left = ExprIr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_mul_div(&mut self) -> Result<ExprIr, CompileError> {
        let mut left = self.parse_unary()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Star => BinOp::Mul,
                TokenKind::Slash => BinOp::Div,
                TokenKind::Percent => BinOp::Mod,
                _ => break,
            };
            self.bump();
            let right = self.parse_unary()?;
            left = ExprIr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<ExprIr, CompileError> {
        match self.peek().kind {
            TokenKind::Bang => {
                self.bump();
                Ok(ExprIr::UnaryNot(Box::new(self.parse_unary()?)))
            }
            TokenKind::Minus => {
                self.bump();
                Ok(ExprIr::UnaryNeg(Box::new(self.parse_unary()?)))
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Result<ExprIr, CompileError> {
        match self.bump().kind {
            TokenKind::Number(n, is_float) => Ok(ExprIr::Literal(if is_float {
                StateValue::Float(n)
            } else {
                StateValue::Int(n as i64)
            })),
            TokenKind::StringLit(s) => Ok(ExprIr::Literal(StateValue::Text(s))),
            TokenKind::Ident(id) if id == "true" => Ok(ExprIr::Literal(StateValue::Bool(true))),
            TokenKind::Ident(id) if id == "false" || id == "null" || id == "undefined" => {
                Ok(ExprIr::Literal(StateValue::Bool(false)))
            }
            TokenKind::Ident(id) if id == "await" => self.parse_primary(),
            TokenKind::Ident(id) => {
                if self.peek().kind == TokenKind::Dot {
                    if let Some(param) = &self.event_param {
                        if id == *param
                            && matches!(&self.peek_n(1).kind, TokenKind::Ident(t) if t == "target")
                            && self.peek_n(2).kind == TokenKind::Dot
                            && matches!(&self.peek_n(3).kind, TokenKind::Ident(v) if v == "value")
                        {
                            self.bump(); // .
                            self.bump(); // target
                            self.bump(); // .
                            self.bump(); // value
                            return Ok(ExprIr::EventValue);
                        }
                    }
                    if id == "os" {
                        self.bump();
                        let prop = self.expect_ident()?;
                        return Ok(ExprIr::OsProp(prop));
                    }
                    if id == "native" || self.native_aliases.contains_key(&id) {
                        let saved_native = self.pos;
                        self.pos -= 1; // step back to include module/native ident
                        if let Some((module, method, arg)) = self.parse_native_call_parts() {
                            if method == "isAvailable" {
                                return Ok(ExprIr::NativeAvailable { module });
                            }
                            return Ok(ExprIr::NativeCall {
                                module,
                                method,
                                arg: Box::new(arg),
                            });
                        }
                        self.pos = saved_native;
                    }
                    if id == "stor" || id == "storage" {
                        self.bump(); // .
                        let method = self.expect_ident()?;
                        self.expect_kind(&TokenKind::LParen)?;
                        let key = Box::new(self.parse_expr()?);
                        match method.as_str() {
                            "get" | "getString" | "getNumber" | "getBool" => {
                                let default = if self.peek().kind == TokenKind::Comma {
                                    self.bump();
                                    Box::new(self.parse_expr()?)
                                } else {
                                    Box::new(ExprIr::Literal(match method.as_str() {
                                        "getNumber" => StateValue::Int(0),
                                        "getBool" => StateValue::Bool(false),
                                        _ => StateValue::Text(String::new()),
                                    }))
                                };
                                self.expect_kind(&TokenKind::RParen)?;
                                return Ok(ExprIr::StorGet { key, default });
                            }
                            "has" => {
                                self.expect_kind(&TokenKind::RParen)?;
                                return Ok(ExprIr::StorHas { key });
                            }
                            other => {
                                return Err(
                                    self.err(format!("Unsupported `stor.{other}(...)` expression"))
                                );
                            }
                        }
                    }
                    if let Some(fields) = self.item_bindings.get(&id).cloned() {
                        self.bump(); // .
                        let prop = self.expect_ident()?;
                        if let Some(val) = fields.get(&prop) {
                            return Ok(ExprIr::Literal(val.clone()));
                        }
                    }
                    if let Some(fields) = self.object_props.get(&id).cloned() {
                        self.bump(); // .
                        let prop = self.expect_ident()?;
                        if let Some(expr) = fields.get(&prop) {
                            return Ok(expr.clone());
                        }
                    }
                }
                if let Some(prop) = self.os_aliases.get(&id) {
                    return Ok(ExprIr::OsProp(prop.clone()));
                }
                if let Some(derived) = self.derived_exprs.get(&id) {
                    return Ok(derived.clone());
                }
                let slot = self
                    .states
                    .iter()
                    .find(|s| s.var_name == id)
                    .map(|s| s.slot)
                    .ok_or_else(|| self.err(format!("Unknown identifier `{id}` in expression")))?;
                if self.peek().kind == TokenKind::Dot
                    && matches!(&self.peek_n(1).kind, TokenKind::Ident(prop) if prop == "length")
                {
                    self.bump();
                    self.bump();
                    return Ok(ExprIr::StrLen(Box::new(ExprIr::StateRef(slot))));
                }
                Ok(ExprIr::StateRef(slot))
            }
            TokenKind::LParen => {
                let inner = self.parse_expr()?;
                self.expect_kind(&TokenKind::RParen)?;
                if self.peek().kind == TokenKind::Dot
                    && matches!(&self.peek_n(1).kind, TokenKind::Ident(prop) if prop == "length")
                {
                    self.bump();
                    self.bump();
                    return Ok(ExprIr::StrLen(Box::new(inner)));
                }
                Ok(inner)
            }
            _ => Err(self.err("Expected expression")),
        }
    }
}

fn decode_jsx_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
}

fn shift_expr_slots(expr: &mut ExprIr, offset: usize) {
    if offset == 0 {
        return;
    }
    match expr {
        ExprIr::Literal(_) | ExprIr::OsProp(_) => {}
        ExprIr::StateRef(slot) => *slot += offset,
        ExprIr::UnaryNot(inner) | ExprIr::UnaryNeg(inner) => shift_expr_slots(inner, offset),
        ExprIr::Binary { left, right, .. } => {
            shift_expr_slots(left, offset);
            shift_expr_slots(right, offset);
        }
        ExprIr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            shift_expr_slots(cond, offset);
            shift_expr_slots(then_expr, offset);
            shift_expr_slots(else_expr, offset);
        }
        ExprIr::StorGet { key, default } => {
            shift_expr_slots(key, offset);
            shift_expr_slots(default, offset);
        }
        ExprIr::StorHas { key } => shift_expr_slots(key, offset),
        ExprIr::NativeAvailable { .. } | ExprIr::EventValue => {}
        ExprIr::NativeCall { arg, .. } => shift_expr_slots(arg, offset),
        ExprIr::StrLen(inner) => shift_expr_slots(inner, offset),
    }
}

fn resolve_import_path(base_dir: &Path, spec: &str) -> Option<PathBuf> {
    if !spec.starts_with('.') {
        return None;
    }
    let raw = base_dir.join(spec);
    if raw.is_file() {
        return raw.canonicalize().ok().or(Some(raw));
    }
    for ext in ["tsx", "ts"] {
        let cand = base_dir.join(format!("{spec}.{ext}"));
        if cand.is_file() {
            return cand.canonicalize().ok().or(Some(cand));
        }
    }
    for index_file in ["index.tsx", "index.ts"] {
        let cand = raw.join(index_file);
        if cand.is_file() {
            return cand.canonicalize().ok().or(Some(cand));
        }
    }
    None
}

fn load_relative_imports_recursive(file: &Path, src: &str, out: &mut LoadedImports) {
    let Ok(tokens) = tokenize(src) else {
        return;
    };
    let base_dir = file.parent().unwrap_or_else(|| Path::new("."));

    // Collect referenced relative modules from `import ... from "./..."` and `export ... from "./..."`.
    let mut i = 0usize;
    while i < tokens.len() {
        if matches!(&tokens[i].kind, TokenKind::Ident(k) if k == "from") {
            if let Some(TokenKind::StringLit(spec)) = tokens.get(i + 1).map(|t| &t.kind) {
                if let Some(dep_path) = resolve_import_path(base_dir, spec) {
                    if out.visited.insert(dep_path.clone()) {
                        if let Ok(dep_src) = fs::read_to_string(&dep_path) {
                            load_relative_imports_recursive(&dep_path, &dep_src, out);
                        }
                    }
                }
            }
        }
        i += 1;
    }

    extract_module_exports(src, &tokens, out);
}

fn extract_module_exports(src: &str, tokens: &[Token], out: &mut LoadedImports) {
    let mut scanner = Parser {
        src,
        tokens: tokens.to_vec(),
        pos: 0,
        file_path: None,
        target: None,
        os_aliases: HashMap::new(),
        native_aliases: HashMap::new(),
        array_consts: out.array_consts.clone(),
        item_bindings: HashMap::new(),
        derived_exprs: HashMap::new(),
        object_props: HashMap::new(),
        local_handlers: HashMap::new(),
        imported_components: HashMap::new(),
        imported_hooks: HashMap::new(),
        active_form_submit: None,
        event_param: None,
        states: Vec::new(),
        events: Vec::new(),
        next_node_id: 1,
        next_event_id: 1,
    };

    while scanner.peek().kind != TokenKind::Eof {
        if scanner.eat_ident("import")
            || scanner.eat_ident("type")
            || scanner.eat_ident("interface")
        {
            scanner.skip_statement();
            continue;
        }
        if scanner.eat_ident("export") {
            let _ = scanner.eat_ident("default");
            if scanner.eat_ident("const") {
                scanner.try_parse_array_const();
                continue;
            }
            if scanner.eat_ident("function") {
                parse_exported_fn(&mut scanner, src, tokens, out);
                continue;
            }
            scanner.skip_statement();
            continue;
        }
        if scanner.eat_ident("const") {
            scanner.try_parse_array_const();
            continue;
        }
        if scanner.eat_ident("function") {
            parse_exported_fn(&mut scanner, src, tokens, out);
            continue;
        }
        scanner.bump();
    }

    for (k, v) in scanner.array_consts {
        out.array_consts.entry(k).or_insert(v);
    }
}

fn parse_exported_fn(
    scanner: &mut Parser<'_>,
    src: &str,
    tokens: &[Token],
    out: &mut LoadedImports,
) {
    let Ok(fn_name) = scanner.expect_ident() else {
        scanner.skip_statement();
        return;
    };
    if scanner.peek().kind != TokenKind::LParen {
        scanner.skip_statement();
        return;
    }
    scanner.bump(); // (
    let mut params = Vec::new();
    let mut depth = 1usize;
    let mut capture_destructured = false;
    while depth > 0 && scanner.peek().kind != TokenKind::Eof {
        match scanner.bump().kind {
            TokenKind::LParen => depth += 1,
            TokenKind::RParen => depth -= 1,
            TokenKind::LBrace if depth == 1 && !capture_destructured => {
                capture_destructured = true;
            }
            TokenKind::RBrace if depth == 1 && capture_destructured => {
                capture_destructured = false;
            }
            TokenKind::Ident(id) if depth == 1 && capture_destructured => {
                params.push(id);
            }
            _ => {}
        }
    }
    if scanner.peek().kind == TokenKind::Colon {
        scanner.bump();
        while scanner.peek().kind != TokenKind::LBrace && scanner.peek().kind != TokenKind::Eof {
            scanner.bump();
        }
    }
    if scanner.peek().kind != TokenKind::LBrace {
        return;
    }
    scanner.bump(); // {
    let body_start = scanner.pos;
    let _ = scanner.skip_balanced(TokenKind::LBrace, TokenKind::RBrace);
    let body_end = scanner.pos.saturating_sub(1);

    if fn_name.starts_with("use") {
        if let Some(hook) = parse_loaded_hook(src, &tokens[body_start..body_end], &out.array_consts)
        {
            out.hooks.insert(fn_name, hook);
        }
    } else if tokens[body_start..body_end]
        .iter()
        .any(|t| matches!(&t.kind, TokenKind::LAngle))
    {
        out.components.insert(
            fn_name.clone(),
            LoadedComponent {
                name: fn_name,
                params,
                src: src.to_string(),
                tokens: tokens.to_vec(),
                body_start,
            },
        );
    }
}

fn parse_loaded_hook(
    src: &str,
    body_tokens: &[Token],
    array_consts: &HashMap<String, Vec<HashMap<String, StateValue>>>,
) -> Option<LoadedHook> {
    let mut slice_tokens = body_tokens.to_vec();
    slice_tokens.push(Token {
        kind: TokenKind::Eof,
        start: src.len(),
        end: src.len(),
        line: 1,
        col: 1,
    });
    let mut p = Parser {
        src,
        tokens: slice_tokens,
        pos: 0,
        file_path: None,
        target: None,
        os_aliases: HashMap::new(),
        native_aliases: HashMap::new(),
        array_consts: array_consts.clone(),
        item_bindings: HashMap::new(),
        derived_exprs: HashMap::new(),
        object_props: HashMap::new(),
        local_handlers: HashMap::new(),
        imported_components: HashMap::new(),
        imported_hooks: HashMap::new(),
        active_form_submit: None,
        event_param: None,
        states: Vec::new(),
        events: Vec::new(),
        next_node_id: 1,
        next_event_id: 1,
    };

    let mut actions: HashMap<String, Vec<HookAction>> = HashMap::new();
    let mut derived: HashMap<String, ExprIr> = HashMap::new();
    let mut object_props: HashMap<String, HashMap<String, ExprIr>> = HashMap::new();

    while p.peek().kind != TokenKind::Eof {
        if (p.eat_ident("const") || p.eat_ident("let")) && p.peek().kind == TokenKind::LBracket {
            let _ = p.parse_use_state_decl();
            continue;
        }
        if p.eat_ident("function") {
            let Ok(act_name) = p.expect_ident() else {
                p.skip_statement();
                continue;
            };
            if p.peek().kind == TokenKind::LParen {
                p.bump();
                let _ = p.skip_balanced(TokenKind::LParen, TokenKind::RParen);
            }
            if p.peek().kind == TokenKind::Colon {
                p.bump();
                while p.peek().kind != TokenKind::LBrace && p.peek().kind != TokenKind::Eof {
                    p.bump();
                }
            }
            if p.peek().kind != TokenKind::LBrace {
                continue;
            }
            p.bump(); // {
            let mut fn_steps = Vec::new();
            let mut var_array_source: HashMap<String, String> = HashMap::new();
            let mut depth = 1usize;
            while depth > 0 && p.peek().kind != TokenKind::Eof {
                match p.peek().kind.clone() {
                    TokenKind::LBrace => {
                        depth += 1;
                        p.bump();
                    }
                    TokenKind::RBrace => {
                        depth -= 1;
                        p.bump();
                    }
                    TokenKind::Ident(k) if k == "if" => {
                        p.bump();
                        if p.peek().kind == TokenKind::LParen {
                            p.bump();
                            let _ = p.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                        }
                        if p.peek().kind == TokenKind::LBrace {
                            p.bump();
                            let _ = p.skip_balanced(TokenKind::LBrace, TokenKind::RBrace);
                        }
                    }
                    TokenKind::Ident(k) if (k == "const" || k == "let") => {
                        p.bump();
                        if let TokenKind::Ident(lhs) = p.peek().kind.clone() {
                            p.bump();
                            if p.peek().kind == TokenKind::Equal {
                                p.bump();
                                if let TokenKind::Ident(arr) = p.peek().kind.clone() {
                                    if p.array_consts.contains_key(&arr) {
                                        var_array_source.insert(lhs, arr);
                                    }
                                }
                            }
                        }
                    }
                    TokenKind::Ident(setter)
                        if depth == 1 && p.states.iter().any(|s| s.setter_name == setter) =>
                    {
                        let state_is_str = matches!(
                            p.states
                                .iter()
                                .find(|s| s.setter_name == setter)
                                .map(|s| &s.initial),
                            Some(StateValue::Text(_))
                        );
                        p.bump(); // setter
                        if p.peek().kind == TokenKind::LParen {
                            p.bump();
                            if let TokenKind::Ident(arg_id) = p.peek().kind.clone() {
                                if arg_id == "null" || arg_id == "undefined" {
                                    let val = if state_is_str {
                                        StateValue::Text(String::new())
                                    } else {
                                        StateValue::Bool(false)
                                    };
                                    fn_steps.push(HookAction::Literal(setter, val));
                                    p.bump();
                                    let _ = p.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                                    continue;
                                }
                                if let Some(arr_name) = var_array_source.get(&arg_id).cloned() {
                                    if let Some(first_obj) = p
                                        .array_consts
                                        .get(&arr_name)
                                        .and_then(|v| v.first())
                                        .cloned()
                                    {
                                        if let Some(hook_var) = p
                                            .states
                                            .iter()
                                            .find(|s| s.setter_name == setter)
                                            .map(|s| s.var_name.clone())
                                        {
                                            let mut fields = HashMap::new();
                                            for (fk, fv) in first_obj {
                                                fields.insert(fk, ExprIr::Literal(fv));
                                            }
                                            object_props.insert(hook_var, fields);
                                        }
                                    }
                                    fn_steps.push(HookAction::BoolTrue(setter));
                                    p.bump();
                                    let _ = p.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                                    continue;
                                }
                            }
                            if let Ok(expr) = p.parse_expr() {
                                fn_steps.push(HookAction::Expr(setter, expr));
                            }
                            let _ = p.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                        }
                    }
                    _ => {
                        p.bump();
                    }
                }
            }
            actions.insert(act_name, fn_steps);
            continue;
        }
        if p.eat_ident("return") && p.peek().kind == TokenKind::LBrace {
            p.bump(); // {
            while p.peek().kind != TokenKind::RBrace && p.peek().kind != TokenKind::Eof {
                if p.peek().kind == TokenKind::Comma {
                    p.bump();
                    continue;
                }
                let Ok(key) = p.expect_ident() else {
                    break;
                };
                if p.peek().kind == TokenKind::Colon {
                    p.bump();
                    if let Ok(expr) = p.parse_expr() {
                        derived.insert(key, expr);
                    }
                }
            }
            break;
        }
        p.bump();
    }

    if p.states.is_empty() && actions.is_empty() {
        return None;
    }

    Some(LoadedHook {
        states: p
            .states
            .into_iter()
            .map(|s| (s.var_name, s.setter_name, s.initial))
            .collect(),
        derived,
        object_props,
        actions,
    })
}

fn collapse_jsx_whitespace(raw: &str) -> String {
    if !raw.contains('\n') {
        return raw.to_string();
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let leading_space = raw.chars().next().is_some_and(|c| c == ' ' || c == '\t');
    let trailing_space = raw.chars().last().is_some_and(|c| c == ' ' || c == '\t')
        && !raw.rsplit('\n').next().unwrap_or("").trim().is_empty();
    let collapsed = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::with_capacity(collapsed.len() + 2);
    if leading_space {
        out.push(' ');
    }
    out.push_str(&collapsed);
    if trailing_space {
        out.push(' ');
    }
    out
}

/// Scans any TSX file (even with web-only imports/components/Unicode JSX text) for `<SafeArea ...>` or `<StatusBar ...>`.
pub fn extract_safe_area_from_tsx(src: &str) -> Option<SystemBarStyle> {
    let tag_start = ["<SafeArea", "<StatusBar"]
        .iter()
        .filter_map(|pat| src.find(pat))
        .min()?;
    let slice = &src[tag_start..];
    let mut in_quote: Option<char> = None;
    let mut brace_depth = 0usize;
    let mut tag_end = None;
    for (idx, ch) in slice.char_indices().skip(1) {
        if let Some(q) = in_quote {
            if ch == q {
                in_quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => in_quote = Some(ch),
            '{' => brace_depth += 1,
            '}' => brace_depth = brace_depth.saturating_sub(1),
            '>' if brace_depth == 0 => {
                tag_end = Some(idx + 1);
                break;
            }
            _ => {}
        }
    }
    let opening_tag = &slice[..tag_end?];
    let tokens = tokenize(opening_tag).ok()?;
    let mut i = 2usize; // skip `<` and tag name
    let mut bar = SystemBarStyle::default();
    while i < tokens.len()
        && tokens[i].kind != TokenKind::RAngle
        && !(tokens[i].kind == TokenKind::Slash
            && i + 1 < tokens.len()
            && tokens[i + 1].kind == TokenKind::RAngle)
    {
        if let TokenKind::Ident(attr) = &tokens[i].kind {
            if i + 1 < tokens.len() && tokens[i + 1].kind == TokenKind::Equal {
                i += 2;
                if i < tokens.len() {
                    match &tokens[i].kind {
                        TokenKind::StringLit(s) => {
                            match attr.as_str() {
                                "backgroundColor" => {
                                    let tok = if s.starts_with('#') {
                                        format!("[{s}]")
                                    } else {
                                        s.clone()
                                    };
                                    bar.top_bg = parse_color(&tok);
                                }
                                "bottomBackgroundColor" => {
                                    let tok = if s.starts_with('#') {
                                        format!("[{s}]")
                                    } else {
                                        s.clone()
                                    };
                                    bar.bottom_bg = parse_color(&tok);
                                }
                                "iconStyle" => {
                                    bar.icon_style = Some(match s.as_str() {
                                        "dark" => IconStyle::Dark,
                                        "light" => IconStyle::Light,
                                        "auto" => IconStyle::Auto,
                                        _ => IconStyle::Inherit,
                                    });
                                }
                                _ => {}
                            }
                            i += 1;
                        }
                        TokenKind::LBrace => {
                            i += 1;
                            if i < tokens.len() {
                                if let TokenKind::Ident(v) = &tokens[i].kind {
                                    let b = if v == "true" {
                                        Some(true)
                                    } else if v == "false" {
                                        Some(false)
                                    } else {
                                        None
                                    };
                                    if attr == "top" {
                                        bar.top_enabled = b;
                                    } else if attr == "bottom" {
                                        bar.bottom_enabled = b;
                                    }
                                }
                            }
                            while i < tokens.len() && tokens[i].kind != TokenKind::RBrace {
                                i += 1;
                            }
                            if i < tokens.len() {
                                i += 1;
                            }
                        }
                        _ => i += 1,
                    }
                }
            } else {
                if attr == "top" {
                    bar.top_enabled = Some(true);
                } else if attr == "bottom" {
                    bar.bottom_enabled = Some(true);
                }
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    Some(bar)
}

pub fn eval_const_bool(expr: &ExprIr, target: CompileTarget) -> Option<bool> {
    match expr {
        ExprIr::Literal(v) => Some(v.as_bool()),
        ExprIr::OsProp(field) => eval_compile_time_bool(target, field),
        ExprIr::NativeAvailable { module } => {
            if is_compile_time_unavailable(target, module) {
                Some(false)
            } else {
                None // Evaluate actual hardware availability & permissions at runtime
            }
        }
        ExprIr::UnaryNot(inner) => eval_const_bool(inner, target).map(|b| !b),
        ExprIr::Binary { op, left, right } => match op {
            BinOp::And => {
                let l = eval_const_bool(left, target);
                if l == Some(false) {
                    return Some(false);
                }
                let r = eval_const_bool(right, target);
                match (l, r) {
                    (Some(true), Some(true)) => Some(true),
                    (_, Some(false)) => Some(false),
                    _ => None,
                }
            }
            BinOp::Or => {
                let l = eval_const_bool(left, target);
                if l == Some(true) {
                    return Some(true);
                }
                let r = eval_const_bool(right, target);
                match (l, r) {
                    (Some(false), Some(false)) => Some(false),
                    (_, Some(true)) => Some(true),
                    _ => None,
                }
            }
            BinOp::Eq | BinOp::NotEq => {
                let l = eval_const_value(left, target)?;
                let r = eval_const_value(right, target)?;
                let eq = l == r;
                Some(if *op == BinOp::Eq { eq } else { !eq })
            }
            _ => None,
        },
        ExprIr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            if eval_const_bool(cond, target)? {
                eval_const_bool(then_expr, target)
            } else {
                eval_const_bool(else_expr, target)
            }
        }
        _ => None,
    }
}

fn eval_const_value(expr: &ExprIr, target: CompileTarget) -> Option<StateValue> {
    match expr {
        ExprIr::Literal(v) => Some(v.clone()),
        ExprIr::OsProp(field) => {
            if let Some(b) = eval_compile_time_bool(target, field) {
                Some(StateValue::Bool(b))
            } else {
                eval_compile_time_string(target, field).map(|s| StateValue::Text(s.to_string()))
            }
        }
        ExprIr::NativeAvailable { module } => {
            if is_compile_time_unavailable(target, module) {
                Some(StateValue::Bool(false))
            } else {
                None
            }
        }
        ExprIr::UnaryNot(inner) => eval_const_bool(inner, target).map(StateValue::Bool),
        ExprIr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            if eval_const_bool(cond, target)? {
                eval_const_value(then_expr, target)
            } else {
                eval_const_value(else_expr, target)
            }
        }
        _ => None,
    }
}

pub fn optimize_ir_for_target(ir: &mut ComponentIr, target: CompileTarget) {
    optimize_node(&mut ir.root, target);
}

fn optimize_node(node: &mut JsxNodeIr, target: CompileTarget) {
    if node.tag == "__fragment__" {
        node.tag = String::from("div");
    }
    for seg in &mut node.class_segments {
        if let TextSegmentIr::Expr(expr) = seg {
            if let Some(val) = eval_const_value(expr, target) {
                *seg = TextSegmentIr::Literal(val.display());
            }
        }
    }
    for seg in &mut node.text_segments {
        if let TextSegmentIr::Expr(expr) = seg {
            if let Some(val) = eval_const_value(expr, target) {
                *seg = TextSegmentIr::Literal(val.display());
            }
        }
    }

    let mut kept = Vec::with_capacity(node.children.len());
    for mut child in std::mem::take(&mut node.children) {
        if let Some(cond) = &child.condition {
            match eval_const_bool(cond, target) {
                Some(false) => {
                    // Dead-code elimination: omit false target branch completely.
                    continue;
                }
                Some(true) => {
                    child.condition = None;
                }
                None => {}
            }
        }
        let is_frag = child.tag == "__fragment__";
        optimize_node(&mut child, target);
        if is_frag && child.condition.is_none() {
            kept.extend(child.children);
        } else {
            kept.push(child);
        }
    }
    node.children = kept;
}

fn extract_native_option_summary(raw: &str) -> String {
    for key in [
        "text",
        "reason",
        "message",
        "title",
        "facing",
        "color",
        "url",
        "phoneNumber",
        "to",
        "source",
    ] {
        for sep in [": \"", ": '", ":\"", ":'"] {
            let needle = format!("{key}{sep}");
            if let Some(pos) = raw.find(&needle) {
                let after = &raw[pos + needle.len()..];
                let quote = if sep.ends_with('"') { '"' } else { '\'' };
                if let Some(end) = after.find(quote) {
                    return after[..end].to_string();
                }
            }
        }
    }
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}
