//! Recursive-descent TypeScript/TSX parser lowering into `ComponentIr`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use pingnative_css::parse_color;
use pingnative_runtime::{
    eval_compile_time_bool, eval_compile_time_string, is_compile_time_unavailable, CompileTarget,
    IconStyle, StateValue, SystemBarStyle, VirtualKind,
};

use crate::adapters::{
    normalize_package_name, react_icon_svg_markup, AxiosInstanceConfig, NpmAdapterContext,
    RhfFormDef, RhfRule, ZustandActionUpdate, ZustandStoreDef,
};
use crate::ir::{
    offset_expr_slots, ArrayItemIr, ArrayMethodKind, BinOp, ComponentIr, EffectIr, EventHandlerIr,
    ExprIr, HandlerActionIr, JsSemanticsMode, JsxNodeIr, JsxRepeatIr, JsxVirtualIr, LodashOpKind,
    ObjectEntryIr, RefHookIr, RouterPropKind, StateHookIr, StringMethodKind, TextSegmentIr,
};
use crate::js_aot::{JsCompilerSession, JsExportTarget};
use crate::lexer::{tokenize, CompileError, Token, TokenKind};

pub fn compile_tsx(src: &str) -> Result<ComponentIr, CompileError> {
    compile_tsx_impl(src, None, None, JsSemanticsMode::Legacy)
}

pub fn compile_tsx_with_semantics(
    src: &str,
    js_semantics: JsSemanticsMode,
) -> Result<ComponentIr, CompileError> {
    compile_tsx_impl(src, None, None, js_semantics)
}

pub fn compile_tsx_for_target(
    src: &str,
    target: CompileTarget,
) -> Result<ComponentIr, CompileError> {
    let mut ir = compile_tsx_impl(src, Some(target), None, JsSemanticsMode::Legacy)?;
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
    compile_tsx_impl(&src, None, Some(entry_file), JsSemanticsMode::Legacy)
}

pub fn compile_tsx_file_for_target(
    entry_file: &Path,
    target: CompileTarget,
) -> Result<ComponentIr, CompileError> {
    compile_tsx_file_for_target_with_semantics(entry_file, target, JsSemanticsMode::Legacy)
}

pub fn compile_tsx_file_for_target_with_semantics(
    entry_file: &Path,
    target: CompileTarget,
    js_semantics: JsSemanticsMode,
) -> Result<ComponentIr, CompileError> {
    let src = fs::read_to_string(entry_file).map_err(|e| CompileError {
        code: "PING-E0003".into(),
        file: Some(entry_file.display().to_string()),
        message: format!("Failed to read `{}`: {e}", entry_file.display()),
        line: 1,
        col: 1,
    })?;
    let mut ir = compile_tsx_impl(&src, Some(target), Some(entry_file), js_semantics)?;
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
    js_semantics: JsSemanticsMode,
) -> Result<ComponentIr, CompileError> {
    let mut imports = LoadedImports::default();
    if let Some(path) = entry_file {
        load_relative_imports_recursive(path, src, &mut imports);
    }

    let mut tokens = tokenize(src)?;
    extract_module_exports(src, &tokens, &mut imports);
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
        local_vars: HashSet::new(),
        contexts: HashMap::new(),
        reducers: HashMap::new(),
        router_vars: HashSet::new(),
        params_vars: HashSet::new(),
        search_params_vars: HashSet::new(),
        active_catch_stack: Vec::new(),
        imported_components: imports.components,
        imported_hooks: imports.hooks,
        npm_ctx: NpmAdapterContext::default(),
        js_session: JsCompilerSession::new(entry_file),
        js_fn_vars: HashMap::new(),
        js_const_vars: HashMap::new(),
        js_ns_vars: HashMap::new(),
        icon_import_sources: HashMap::new(),
        rhf_pending_submits: HashMap::new(),
        compound_open_stack: Vec::new(),
        styled_components: HashMap::new(),
        active_form_submit: None,
        event_param: None,
        states: Vec::new(),
        refs: Vec::new(),
        effects: Vec::new(),
        events: Vec::new(),
        next_node_id: 1,
        next_event_id: 1,
        parse_depth: 0,
    };
    let mut ir = parser.parse_module().map_err(|mut e| {
        if e.file.is_none() {
            e.file = file_path;
        }
        e
    })?;
    ir.js_semantics = js_semantics;
    Ok(ir)
}

#[derive(Debug, Clone)]
struct CompoundOpenCtx {
    open_expr: ExprIr,
    open_actions: Vec<HandlerActionIr>,
    close_actions: Vec<HandlerActionIr>,
}

#[derive(Debug, Clone)]
struct ReducerDef {
    slot: usize,
    state_var: String,
    action_var: String,
    body: ExprIr,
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
    local_vars: HashSet<String>,
    contexts: HashMap<String, ExprIr>,
    reducers: HashMap<String, ReducerDef>,
    router_vars: HashSet<String>,
    params_vars: HashSet<String>,
    search_params_vars: HashSet<String>,
    active_catch_stack: Vec<(u32, Option<String>, Option<usize>)>,
    imported_components: HashMap<String, LoadedComponent>,
    imported_hooks: HashMap<String, LoadedHook>,
    npm_ctx: NpmAdapterContext,
    js_session: JsCompilerSession,
    js_fn_vars: HashMap<String, usize>,
    js_const_vars: HashMap<String, StateValue>,
    js_ns_vars: HashMap<String, BTreeMap<String, JsExportTarget>>,
    icon_import_sources: HashMap<String, String>,
    rhf_pending_submits: HashMap<u32, Vec<HandlerActionIr>>,
    compound_open_stack: Vec<CompoundOpenCtx>,
    styled_components: HashMap<String, (String, String)>,
    active_form_submit: Option<u32>,
    event_param: Option<String>,
    states: Vec<StateHookIr>,
    refs: Vec<RefHookIr>,
    effects: Vec<EffectIr>,
    events: Vec<EventHandlerIr>,
    next_node_id: u32,
    next_event_id: u32,
    parse_depth: usize,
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
            "switch" => Err(self.err_code(
                "PING-E1002",
                "Unsupported syntax: `switch` statement (use `if / else if / else`)",
            )),
            "for" | "while" | "do" => Err(self.err_code(
                "PING-E1003",
                format!("Unsupported syntax: `{kw}` loop (use `.map()`, `.filter()`, `.reduce()` for lists)"),
            )),
            "class" | "yield" => Err(self.err_code(
                "PING-E1007",
                format!("Unsupported syntax: `{kw}` in Native AOT"),
            )),
            "eval" if self.peek_n(1).kind == TokenKind::LParen => Err(self.err_code(
                "PING-E1301",
                "Unsupported dynamic JavaScript: `eval()` cannot execute in zero-JS Native AOT",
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
        let has_export_default_fn = self.tokens.windows(3).any(|w| {
            matches!(
                (&w[0].kind, &w[1].kind, &w[2].kind),
                (TokenKind::Ident(a), TokenKind::Ident(b), TokenKind::Ident(c))
                    if a == "export" && b == "default" && c == "function"
            )
        });
        // Skip leading imports/types/metadata, capture array constants, and locate entry component function.
        while !matches!(self.peek().kind, TokenKind::Eof) {
            if self.eat_ident("import") {
                self.parse_and_register_import()?;
                continue;
            }
            if self.eat_ident("type") || self.eat_ident("interface") || self.eat_ident("declare") {
                self.skip_statement();
                continue;
            }
            if self.is_ident("export") {
                if matches!(
                    &self.peek_n(1).kind,
                    TokenKind::Ident(k) if k == "default" || (k == "function" && !has_export_default_fn)
                ) {
                    break;
                }
                self.bump(); // export
                if self.eat_ident("const") {
                    if !self.try_parse_create_context()
                        && !self.try_parse_npm_module_decl()
                        && !self.try_parse_array_const()
                    {
                        self.try_parse_local_const_expr()?;
                    }
                } else {
                    self.skip_statement();
                }
                continue;
            }
            if self.eat_ident("const") || self.eat_ident("let") || self.eat_ident("var") {
                if !self.try_parse_create_context()
                    && !self.try_parse_npm_module_decl()
                    && !self.try_parse_array_const()
                {
                    self.try_parse_local_const_expr()?;
                }
                continue;
            }
            if self.is_ident("function") {
                if !has_export_default_fn {
                    break;
                }
                let fn_start = self.peek().start;
                self.skip_statement();
                let fn_end = self.tokens[self.pos.saturating_sub(1)].end;
                if let Some(fn_src) = self.src.get(fn_start..fn_end) {
                    if !Self::looks_like_jsx_fn_src(fn_src) {
                        let known_fns: BTreeMap<String, usize> = self
                            .js_fn_vars
                            .iter()
                            .map(|(k, v)| (k.clone(), *v))
                            .collect();
                        let known_consts: BTreeMap<String, StateValue> = self
                            .js_const_vars
                            .iter()
                            .map(|(k, v)| (k.clone(), v.clone()))
                            .collect();
                        if let Some((fname, fid)) =
                            self.js_session
                                .compile_inline_js_fn(fn_src, &known_fns, &known_consts)
                        {
                            self.js_fn_vars.insert(fname, fid);
                        }
                    }
                }
                continue;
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
            if self.eat_ident("type") || self.eat_ident("interface") || self.eat_ident("declare") {
                self.skip_statement();
                continue;
            }
            if self.eat_ident("const") || self.eat_ident("let") {
                if self.peek().kind == TokenKind::LBracket {
                    self.parse_use_state_decl()?;
                } else if self.peek().kind == TokenKind::LBrace {
                    self.try_parse_os_or_hook_destructure();
                } else if self.try_parse_component_hook_const() {
                    // Handled useRef, useContext, useMemo, useCallback, useRouter, useParams, useSearchParams, usePathname
                } else if self.try_parse_npm_module_decl() {
                    // Handled axios.create, z.object, zustand stores inside component
                } else if self.is_arrow_handler_decl() {
                    self.try_parse_local_handler()?;
                } else {
                    self.try_parse_local_const_expr()?;
                }
            } else if self.eat_ident("useEffect") || self.eat_ident("useLayoutEffect") {
                self.parse_use_effect()?;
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
            } else if self.try_skip_npm_side_effect_stmt() {
                // Handled axios.interceptors.*.use(...) / useStore.subscribe(...) / console.*
            } else {
                let saved_stmt = self.pos;
                if let Ok(stmt_expr) = self.parse_expr() {
                    if matches!(
                        stmt_expr,
                        ExprIr::JsModuleCall { .. }
                            | ExprIr::JsMethodCall { .. }
                            | ExprIr::JsBuiltinCall { .. }
                    ) && (matches!(
                        self.peek().kind,
                        TokenKind::Semicolon | TokenKind::RBrace | TokenKind::Eof
                    ) || self.is_ident("return")
                        || self.is_ident("const")
                        || self.is_ident("let"))
                    {
                        if self.peek().kind == TokenKind::Semicolon {
                            self.bump();
                        }
                        continue;
                    }
                }
                self.pos = saved_stmt;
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

        if self.npm_ctx.razorpay_vars.contains("__SECRET_LEAK__") {
            return Err(self.err_code(
                "PING-E1306",
                "Security violation: Razorpay `key_secret` must never be placed in client TSX; sign orders on the Next.js backend `/api/razorpay` route.",
            ));
        }
        let root = root.ok_or_else(|| self.err("Component has no JSX `return` statement"))?;
        Ok(ComponentIr {
            name,
            states: self.states.clone(),
            refs: self.refs.clone(),
            effects: self.effects.clone(),
            events: self.events.clone(),
            js_bundle: self.js_session.bundle.clone(),
            js_semantics: JsSemanticsMode::Legacy,
            root,
        })
    }

    fn skip_statement(&mut self) {
        let mut brace_depth = 0usize;
        let mut paren_depth = 0usize;
        let mut bracket_depth = 0usize;
        while self.peek().kind != TokenKind::Eof {
            match self.peek().kind {
                TokenKind::LParen => {
                    paren_depth += 1;
                    self.bump();
                }
                TokenKind::RParen => {
                    paren_depth = paren_depth.saturating_sub(1);
                    self.bump();
                }
                TokenKind::LBracket => {
                    bracket_depth += 1;
                    self.bump();
                }
                TokenKind::RBracket => {
                    bracket_depth = bracket_depth.saturating_sub(1);
                    self.bump();
                }
                TokenKind::LBrace => {
                    brace_depth += 1;
                    self.bump();
                }
                TokenKind::RBrace => {
                    if brace_depth == 0 && paren_depth == 0 && bracket_depth == 0 {
                        break;
                    }
                    brace_depth = brace_depth.saturating_sub(1);
                    self.bump();
                    if brace_depth == 0 && paren_depth == 0 && bracket_depth == 0 {
                        if self.peek().kind == TokenKind::Semicolon {
                            self.bump();
                        }
                        break;
                    }
                }
                TokenKind::Semicolon
                    if brace_depth == 0 && paren_depth == 0 && bracket_depth == 0 =>
                {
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
        let mut arr_vars: Vec<Option<String>> = Vec::new();
        while self.peek().kind != TokenKind::RBracket && self.peek().kind != TokenKind::Eof {
            if self.peek().kind == TokenKind::Comma {
                self.bump();
                arr_vars.push(None);
                continue;
            }
            if self.peek().kind == TokenKind::DotDotDot {
                self.bump();
                let _ = self.try_expect_ident();
                let _ = self.peek().kind == TokenKind::Comma && {
                    self.bump();
                    true
                };
                break;
            }
            let id = self.expect_ident()?;
            arr_vars.push(Some(id));
            if self.peek().kind == TokenKind::Comma {
                self.bump();
            } else {
                break;
            }
        }
        self.expect_kind(&TokenKind::RBracket)?;
        self.expect_kind(&TokenKind::Equal)?;

        if self.eat_ident("useReducer") {
            let var_name = arr_vars
                .first()
                .and_then(|o| o.clone())
                .unwrap_or_else(|| "_s".into());
            let setter_name = arr_vars
                .get(1)
                .and_then(|o| o.clone())
                .unwrap_or_else(|| "_dispatch".into());
            let mut _hint = false;
            self.skip_generic_angle_brackets(&mut _hint);
            self.expect_kind(&TokenKind::LParen)?;
            let (state_var, action_var, body) = self.parse_reducer_fn()?;
            self.expect_kind(&TokenKind::Comma)?;
            let (initial, initial_expr) = self.parse_state_init_value(false)?;
            self.expect_kind(&TokenKind::RParen)?;
            if self.peek().kind == TokenKind::Semicolon {
                self.bump();
            }
            let slot = self.states.len();
            self.states.push(StateHookIr {
                slot,
                var_name,
                setter_name: format!("__reducer_set_{slot}"),
                initial,
                initial_expr,
            });
            self.reducers.insert(
                setter_name,
                ReducerDef {
                    slot,
                    state_var,
                    action_var,
                    body,
                },
            );
            return Ok(());
        }

        if !self.eat_ident("useState") {
            let rhs = self
                .parse_expr()
                .unwrap_or(ExprIr::Literal(StateValue::Null));
            if self.peek().kind == TokenKind::Semicolon {
                self.bump();
            }
            for (idx, opt_v) in arr_vars.into_iter().enumerate() {
                if let Some(vname) = opt_v {
                    self.derived_exprs.insert(
                        vname,
                        ExprIr::IndexAccess {
                            target: Box::new(rhs.clone()),
                            index: Box::new(ExprIr::Literal(StateValue::Int(idx as i64))),
                        },
                    );
                }
            }
            return Ok(());
        }

        let var_name = arr_vars
            .first()
            .and_then(|o| o.clone())
            .unwrap_or_else(|| "_s".into());
        let setter_name = arr_vars
            .get(1)
            .and_then(|o| o.clone())
            .unwrap_or_else(|| format!("__set_{var_name}"));

        // Optional generic type parameter: `useState<number>(0)` or `useState<string | null>(null)`
        let mut is_string_hint = false;
        self.skip_generic_angle_brackets(&mut is_string_hint);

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

    fn skip_generic_angle_brackets(&mut self, is_string_hint: &mut bool) {
        if self.peek().kind == TokenKind::LAngle {
            self.bump();
            let mut depth = 1usize;
            while depth > 0 && self.peek().kind != TokenKind::Eof {
                match &self.bump().kind {
                    TokenKind::LAngle => depth += 1,
                    TokenKind::RAngle => depth -= 1,
                    TokenKind::Ident(id) if id == "string" => *is_string_hint = true,
                    _ => {}
                }
            }
        }
    }

    fn parse_reducer_fn(&mut self) -> Result<(String, String, ExprIr), CompileError> {
        self.expect_kind(&TokenKind::LParen)?;
        let state_var = self.expect_ident()?;
        if self.peek().kind == TokenKind::Colon {
            self.bump();
            while !matches!(
                self.peek().kind,
                TokenKind::Comma | TokenKind::RParen | TokenKind::Eof
            ) {
                self.bump();
            }
        }
        self.expect_kind(&TokenKind::Comma)?;
        let action_var = self.expect_ident()?;
        if self.peek().kind == TokenKind::Colon {
            self.bump();
            while self.peek().kind != TokenKind::RParen && self.peek().kind != TokenKind::Eof {
                self.bump();
            }
        }
        self.expect_kind(&TokenKind::RParen)?;
        self.expect_kind(&TokenKind::Arrow)?;
        self.local_vars.insert(state_var.clone());
        self.local_vars.insert(action_var.clone());
        let body = if self.peek().kind == TokenKind::LBrace {
            self.bump();
            let mut expr = None;
            while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
                if self.eat_ident("return") {
                    expr = Some(self.parse_expr()?);
                    if self.peek().kind == TokenKind::Semicolon {
                        self.bump();
                    }
                } else {
                    self.bump();
                }
            }
            self.expect_kind(&TokenKind::RBrace)?;
            expr.unwrap_or_else(|| ExprIr::LocalVar(state_var.clone()))
        } else {
            self.parse_expr()?
        };
        self.local_vars.remove(&state_var);
        self.local_vars.remove(&action_var);
        Ok((state_var, action_var, body))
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
            return Ok((StateValue::Null, None));
        }
        let saved = self.pos;
        if let Ok(expr) = self.parse_expr() {
            match &expr {
                ExprIr::Literal(StateValue::Text(tag)) if tag.starts_with("__ping_fn__:") => {
                    if let Some(fid) = tag
                        .strip_prefix("__ping_fn__:")
                        .and_then(|s| s.split([':', '@']).next())
                        .and_then(|s| s.parse::<usize>().ok())
                    {
                        return Ok((
                            StateValue::Null,
                            Some(ExprIr::JsModuleCall {
                                fn_id: fid,
                                args: Vec::new(),
                            }),
                        ));
                    }
                    return Ok((StateValue::Text(tag.clone()), None));
                }
                ExprIr::Literal(lit) => return Ok((lit.clone(), None)),
                ExprIr::ArrayLit(_) => {
                    let evaluated = pingnative_compiler_eval_literal(&expr);
                    if let Some(arr) = evaluated {
                        return Ok((arr, None));
                    }
                    return Ok((StateValue::Array(Vec::new()), Some(expr)));
                }
                ExprIr::ObjectLit(_) => {
                    let evaluated = pingnative_compiler_eval_literal(&expr);
                    if let Some(obj) = evaluated {
                        return Ok((obj, None));
                    }
                    return Ok((StateValue::Object(BTreeMap::new()), Some(expr)));
                }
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
                        StateValue::Null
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
            local_vars: self.local_vars.clone(),
            contexts: self.contexts.clone(),
            reducers: self.reducers.clone(),
            router_vars: self.router_vars.clone(),
            params_vars: self.params_vars.clone(),
            search_params_vars: self.search_params_vars.clone(),
            active_catch_stack: self.active_catch_stack.clone(),
            imported_components: self.imported_components.clone(),
            imported_hooks: self.imported_hooks.clone(),
            npm_ctx: self.npm_ctx.clone(),
            js_session: self.js_session.clone(),
            js_fn_vars: self.js_fn_vars.clone(),
            js_const_vars: self.js_const_vars.clone(),
            js_ns_vars: self.js_ns_vars.clone(),
            icon_import_sources: self.icon_import_sources.clone(),
            rhf_pending_submits: self.rhf_pending_submits.clone(),
            compound_open_stack: self.compound_open_stack.clone(),
            styled_components: self.styled_components.clone(),
            active_form_submit: self.active_form_submit,
            event_param: self.event_param.clone(),
            states: self.states.clone(),
            refs: self.refs.clone(),
            effects: self.effects.clone(),
            events: Vec::new(),
            next_node_id: self.next_node_id,
            next_event_id: self.next_event_id,
            parse_depth: self.parse_depth + 1,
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
        let mut handler_args: HashMap<String, Vec<HandlerActionIr>> = HashMap::new();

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
                        if attr_name.starts_with("on") && attr_name.len() > 2 {
                            if let TokenKind::Ident(id) = self.peek().kind.clone() {
                                if self.peek_n(1).kind == TokenKind::RBrace {
                                    if let Some(acts) = self.local_handlers.get(&id).cloned() {
                                        handler_args.insert(attr_name, acts);
                                        self.bump();
                                        self.expect_kind(&TokenKind::RBrace)?;
                                        continue;
                                    }
                                }
                            }
                            let saved_pos = self.pos;
                            let saved_events = self.events.len();
                            let saved_next_ev = self.next_event_id;
                            if let Ok(ev_id) = self.parse_event_handler() {
                                if let Some(eh) =
                                    self.events.iter().find(|e| e.id == ev_id).cloned()
                                {
                                    handler_args.insert(attr_name, eh.actions);
                                    self.events.truncate(saved_events);
                                    self.next_event_id = saved_next_ev;
                                    self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace)?;
                                    continue;
                                }
                            }
                            self.pos = saved_pos;
                            self.events.truncate(saved_events);
                            self.next_event_id = saved_next_ev;
                        }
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
            local_handlers: handler_args,
            local_vars: self.local_vars.clone(),
            contexts: self.contexts.clone(),
            reducers: HashMap::new(),
            router_vars: HashSet::new(),
            params_vars: HashSet::new(),
            search_params_vars: HashSet::new(),
            active_catch_stack: Vec::new(),
            imported_components: self.imported_components.clone(),
            imported_hooks: self.imported_hooks.clone(),
            npm_ctx: self.npm_ctx.clone(),
            js_session: self.js_session.clone(),
            js_fn_vars: self.js_fn_vars.clone(),
            js_const_vars: self.js_const_vars.clone(),
            js_ns_vars: self.js_ns_vars.clone(),
            icon_import_sources: self.icon_import_sources.clone(),
            rhf_pending_submits: self.rhf_pending_submits.clone(),
            compound_open_stack: self.compound_open_stack.clone(),
            styled_components: self.styled_components.clone(),
            active_form_submit: self.active_form_submit,
            event_param: None,
            states: std::mem::take(&mut self.states),
            refs: std::mem::take(&mut self.refs),
            effects: std::mem::take(&mut self.effects),
            events: std::mem::take(&mut self.events),
            next_node_id: self.next_node_id,
            next_event_id: self.next_event_id,
            parse_depth: self.parse_depth + 1,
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
                } else if sub.try_parse_component_hook_const() {
                } else if sub.is_arrow_handler_decl() {
                    sub.try_parse_local_handler()?;
                } else {
                    sub.try_parse_local_const_expr()?;
                }
            } else if sub.eat_ident("useEffect") || sub.eat_ident("useLayoutEffect") {
                sub.parse_use_effect()?;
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
        self.refs = sub.refs;
        self.effects = sub.effects;
        self.events = sub.events;
        self.js_session = sub.js_session;
        self.next_node_id = sub.next_node_id;
        self.next_event_id = sub.next_event_id;

        sub_root.ok_or_else(|| self.err(format!("Component `<{raw_tag}>` returned no JSX")))
    }

    fn parse_jsx_element(&mut self) -> Result<JsxNodeIr, CompileError> {
        if self.parse_depth >= 28 {
            return Err(self.err_code(
                "PING-E1008",
                "TSX component/JSX nesting depth limit exceeded (max 28)",
            ));
        }
        self.parse_depth += 1;
        let res = self.parse_jsx_element_inner();
        self.parse_depth -= 1;
        res
    }

    fn parse_jsx_element_inner(&mut self) -> Result<JsxNodeIr, CompileError> {
        let jsx_open_start = self.peek().start;
        self.expect_kind(&TokenKind::LAngle)?;

        // Fragment `<>...</>`
        let is_fragment = self.peek().kind == TokenKind::RAngle;
        let raw_tag = if is_fragment {
            String::new()
        } else {
            let mut full = self.expect_ident()?;
            while self.peek().kind == TokenKind::Dot {
                self.bump();
                full.push('.');
                full.push_str(&self.expect_ident()?);
            }
            full
        };

        if !is_fragment {
            if self.npm_ctx.react_icon_vars.contains(&raw_tag) {
                return self.parse_react_icon_jsx(&raw_tag);
            }
            if let Some((tag_name, base_cls)) = self.styled_components.get(&raw_tag).cloned() {
                return self.parse_styled_component_jsx(&raw_tag, &tag_name, &base_cls);
            }
            if let Some(comp) = self.imported_components.get(&raw_tag).cloned() {
                return self.expand_imported_component(comp, &raw_tag);
            }
            let is_external_react = (raw_tag == "Portal" || raw_tag.ends_with(".Portal"))
                || raw_tag.ends_with(".Root")
                || raw_tag.ends_with(".Trigger")
                || raw_tag.ends_with(".Close")
                || raw_tag.ends_with(".Content")
                || raw_tag.ends_with(".Overlay")
                || (raw_tag
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_uppercase())
                    && !matches!(
                        raw_tag.as_str(),
                        "View"
                            | "Text"
                            | "Button"
                            | "Input"
                            | "ScrollView"
                            | "VirtualList"
                            | "VirtualGrid"
                            | "SectionList"
                            | "Image"
                            | "SafeArea"
                            | "StatusBar"
                            | "Navbar"
                            | "Link"
                            | "ActivityIndicator"
                            | "Switch"
                            | "Slider"
                            | "Progress"
                            | "Fragment"
                            | "Suspense"
                    )
                    && !raw_tag.ends_with(".Provider")
                    && !raw_tag.starts_with("motion.")
                    && (self.js_fn_vars.contains_key(&raw_tag)
                        || self.js_ns_vars.contains_key(&raw_tag)
                        || self.js_const_vars.contains_key(&raw_tag)));
            if is_external_react {
                return self.parse_external_react_component_jsx(&raw_tag);
            }
        }

        // Capture raw `<svg ...>...</svg>` markup directly for cross-platform SVG vector rendering.
        if raw_tag == "svg" {
            let mut class_name = String::new();
            while self.peek().kind != TokenKind::RAngle && self.peek().kind != TokenKind::Eof {
                if self.peek().kind == TokenKind::Slash && self.peek_n(1).kind == TokenKind::RAngle
                {
                    self.bump();
                    let close_gt = self.bump();
                    let raw_svg = self
                        .src
                        .get(jsx_open_start..close_gt.end)
                        .unwrap_or("")
                        .to_string();
                    let id = self.next_node_id;
                    self.next_node_id += 1;
                    return Ok(JsxNodeIr {
                        id,
                        dom_id: None,
                        key_expr: None,
                        tag: "svg".into(),
                        class_name,
                        class_segments: Vec::new(),
                        on_click: None,
                        input_slot: None,
                        on_change: None,
                        on_submit: None,
                        is_password: false,
                        placeholder: None,
                        navigate_to: None,
                        navigate_href: Vec::new(),
                        image_src: Vec::new(),
                        svg_markup: Some(raw_svg),
                        condition: None,
                        repeat: None,
                        system_bar: None,
                        portal: None,
                        virtual_list: None,
                        text_segments: Vec::new(),
                        children: Vec::new(),
                    });
                }
                if let Ok(attr) = self.parse_jsx_attr_name() {
                    if self.peek().kind == TokenKind::Equal {
                        self.bump();
                        if let TokenKind::StringLit(s) = self.peek().kind.clone() {
                            self.bump();
                            if attr == "className" {
                                class_name = s;
                            }
                        } else if self.peek().kind == TokenKind::LBrace {
                            self.bump();
                            let _ = self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace);
                        } else {
                            self.bump();
                        }
                    }
                } else {
                    self.bump();
                }
            }
            if self.peek().kind == TokenKind::RAngle {
                self.bump();
                let mut depth = 1usize;
                let mut end_byte = self.peek().end;
                while depth > 0 && self.peek().kind != TokenKind::Eof {
                    if self.peek().kind == TokenKind::LAngle
                        && self.peek_n(1).kind == TokenKind::Slash
                        && matches!(&self.peek_n(2).kind, TokenKind::Ident(c) if c == "svg")
                    {
                        depth -= 1;
                        self.bump();
                        self.bump();
                        self.bump();
                        let gt = self.bump();
                        end_byte = gt.end;
                        if depth == 0 {
                            break;
                        }
                    } else if self.peek().kind == TokenKind::LAngle
                        && matches!(&self.peek_n(1).kind, TokenKind::Ident(o) if o == "svg")
                    {
                        depth += 1;
                        self.bump();
                    } else {
                        end_byte = self.bump().end;
                    }
                }
                let raw_svg = self
                    .src
                    .get(jsx_open_start..end_byte)
                    .unwrap_or("")
                    .to_string();
                let id = self.next_node_id;
                self.next_node_id += 1;
                return Ok(JsxNodeIr {
                    id,
                    dom_id: None,
                    key_expr: None,
                    tag: "svg".into(),
                    class_name,
                    class_segments: Vec::new(),
                    on_click: None,
                    input_slot: None,
                    on_change: None,
                    on_submit: None,
                    is_password: false,
                    placeholder: None,
                    navigate_to: None,
                    navigate_href: Vec::new(),
                    image_src: Vec::new(),
                    svg_markup: Some(raw_svg),
                    condition: None,
                    repeat: None,
                    system_bar: None,
                    portal: None,
                    virtual_list: None,
                    text_segments: Vec::new(),
                    children: Vec::new(),
                });
            }
        }

        let ctx_provider_name = raw_tag.strip_suffix(".Provider").map(str::to_string);
        let mut prev_ctx_val: Option<(String, Option<ExprIr>)> = None;

        let is_safe_area = raw_tag == "SafeArea" || raw_tag == "StatusBar";
        let tag = if is_fragment || ctx_provider_name.is_some() {
            String::from("__fragment__")
        } else if is_safe_area {
            String::from("div")
        } else if raw_tag == "Image" {
            String::from("img")
        } else if let Some(motion_inner) = raw_tag.strip_prefix("motion.") {
            motion_inner.to_string()
        } else {
            raw_tag.clone()
        };

        let mut class_name = if is_safe_area {
            String::from("w-full flex flex-col")
        } else {
            String::new()
        };
        let mut class_segments: Vec<TextSegmentIr> = Vec::new();
        let mut attr_classes: Vec<String> = Vec::new();
        let mut inline_style_classes: Vec<String> = Vec::new();
        let mut key_expr: Option<ExprIr> = None;
        let mut dom_id: Option<String> = None;
        let mut on_click: Option<u32> = None;
        let mut on_change: Option<u32> = None;
        let mut form_submit_handler: Option<u32> = None;
        let mut button_type: Option<String> = None;
        let mut input_type: Option<String> = None;
        let mut input_value: Option<ExprIr> = None;
        let mut placeholder: Option<String> = None;
        let mut navigate_to: Option<String> = None;
        let mut navigate_href: Vec<TextSegmentIr> = Vec::new();
        let mut image_src: Vec<TextSegmentIr> = Vec::new();
        let mut sys_bar = if is_safe_area {
            Some(SystemBarStyle::default())
        } else {
            None
        };
        let virt_kind = match raw_tag.as_str() {
            "VirtualList" => Some(VirtualKind::List),
            "VirtualGrid" => Some(VirtualKind::Grid),
            "SectionList" => Some(VirtualKind::SectionList),
            _ => None,
        };
        let mut virt_data: Option<ExprIr> = None;
        let mut virt_item_var = String::from("item");
        let mut virt_index_var: Option<String> = None;
        let mut virt_render_item: Option<JsxNodeIr> = None;
        let mut virt_key_extractor: Option<ExprIr> = None;
        let mut virt_est_size = 64.0f32;
        let mut virt_overscan = 5usize;
        let mut virt_horizontal = false;
        let mut virt_columns = if virt_kind == Some(VirtualKind::Grid) {
            2usize
        } else {
            1usize
        };
        let mut virt_gap = if virt_kind == Some(VirtualKind::Grid) {
            8.0f32
        } else {
            0.0f32
        };
        let mut virt_end_threshold = 0.2f32;
        let mut virt_on_end_reached: Option<u32> = None;
        let mut virt_section_var: Option<String> = None;
        let mut virt_section_header: Option<JsxNodeIr> = None;

        let mut motion_init_op: Option<f64> = None;
        let mut motion_anim_op: Option<f64> = None;
        let mut motion_init_y: Option<f64> = None;
        let mut motion_anim_y: Option<f64> = None;
        let mut motion_dur_ms: u32 = 300;
        let mut rhf_bound_rule: Option<(String, Option<usize>, Option<usize>, RhfRule)> = None;

        while self.peek().kind != TokenKind::RAngle
            && !(self.peek().kind == TokenKind::Slash && self.peek_n(1).kind == TokenKind::RAngle)
        {
            if self.peek().kind == TokenKind::Eof {
                return Err(self.err("Unexpected EOF inside JSX opening tag"));
            }
            // Support `{...register("field", { required: true, minLength: 3 })}` spread attributes
            if self.peek().kind == TokenKind::LBrace && self.peek_n(1).kind == TokenKind::DotDotDot
            {
                self.bump(); // {
                self.bump(); // ...
                if let TokenKind::Ident(reg_fn) = self.peek().kind.clone() {
                    if let Some((field, val_slot, err_slot, rule)) =
                        self.try_parse_rhf_register_call(&reg_fn)
                    {
                        input_value = Some(ExprIr::StateRef(val_slot));
                        let ev_id = self.next_event_id;
                        self.next_event_id += 1;
                        self.events.push(EventHandlerIr {
                            id: ev_id,
                            actions: vec![HandlerActionIr::SetState {
                                slot: val_slot,
                                value: ExprIr::EventValue,
                            }],
                        });
                        on_change = Some(ev_id);
                        rhf_bound_rule = Some((field, Some(val_slot), Some(err_slot), rule));
                    }
                }
                let _ = self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace);
                continue;
            }
            let attr_name = self.parse_jsx_attr_name()?;
            if self.peek().kind == TokenKind::Equal {
                self.bump();
                match self.peek().kind.clone() {
                    TokenKind::StringLit(s) => {
                        self.bump();
                        if attr_name == "className" {
                            class_name = s;
                        } else if attr_name == "id" {
                            dom_id = Some(s);
                        } else if attr_name == "href" {
                            navigate_to = Some(s);
                        } else if attr_name == "src" && (raw_tag == "img" || raw_tag == "Image") {
                            image_src = vec![TextSegmentIr::Literal(s)];
                        } else if attr_name == "width" || attr_name == "height" {
                            if let Some(tok) = dim_attr_to_class(&attr_name, &s) {
                                attr_classes.push(tok);
                            }
                        } else if attr_name == "type" {
                            if raw_tag == "button" {
                                button_type = Some(s);
                            } else if raw_tag == "input" {
                                input_type = Some(s);
                            }
                        } else if attr_name == "placeholder" && raw_tag == "input" {
                            placeholder = Some(s);
                        } else if attr_name == "value" && ctx_provider_name.is_some() {
                            if let Some(cname) = &ctx_provider_name {
                                let old = self
                                    .contexts
                                    .insert(cname.clone(), ExprIr::Literal(StateValue::Text(s)));
                                prev_ctx_val = Some((cname.clone(), old));
                            }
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
                        } else if attr_name == "key" {
                            if let Ok(kexpr) = self.parse_expr() {
                                key_expr = Some(kexpr);
                            }
                            self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace)?;
                            continue;
                        } else if attr_name == "value" && ctx_provider_name.is_some() {
                            if let (Some(cname), Ok(vexpr)) =
                                (&ctx_provider_name, self.parse_expr())
                            {
                                let old = self.contexts.insert(cname.clone(), vexpr);
                                prev_ctx_val = Some((cname.clone(), old));
                            }
                            self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace)?;
                            continue;
                        } else if attr_name == "src" && (raw_tag == "img" || raw_tag == "Image") {
                            let tok = self.peek().clone();
                            if matches!(tok.kind, TokenKind::StringLit(_))
                                && self.peek_n(1).kind == TokenKind::RBrace
                                && tok.end <= self.src.len()
                                && self.src[tok.start..tok.end].starts_with('`')
                                && self.src[tok.start..tok.end].contains("${")
                            {
                                if let Some(segs) =
                                    self.parse_template_segments(&self.src[tok.start..tok.end])
                                {
                                    image_src = segs;
                                    self.bump();
                                    self.expect_kind(&TokenKind::RBrace)?;
                                    continue;
                                }
                            }
                            if let Ok(sexpr) = self.parse_expr() {
                                image_src = vec![TextSegmentIr::Expr(sexpr)];
                            }
                            self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace)?;
                            continue;
                        } else if attr_name == "href" {
                            let tok = self.peek().clone();
                            if matches!(tok.kind, TokenKind::StringLit(_))
                                && self.peek_n(1).kind == TokenKind::RBrace
                                && tok.end <= self.src.len()
                                && self.src[tok.start..tok.end].starts_with('`')
                                && self.src[tok.start..tok.end].contains("${")
                            {
                                if let Some(segs) =
                                    self.parse_template_segments(&self.src[tok.start..tok.end])
                                {
                                    navigate_href = segs;
                                    self.bump();
                                    self.expect_kind(&TokenKind::RBrace)?;
                                    continue;
                                }
                            }
                            if let Some(resolved) = self.try_resolve_item_member() {
                                navigate_to = Some(resolved);
                            } else if let TokenKind::StringLit(s) = self.peek().kind.clone() {
                                self.bump();
                                navigate_to = Some(s);
                            } else if let Ok(hexpr) = self.parse_expr() {
                                navigate_href = vec![TextSegmentIr::Expr(hexpr)];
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
                        } else if virt_kind.is_some()
                            && matches!(
                                attr_name.as_str(),
                                "data"
                                    | "sections"
                                    | "estimatedItemHeight"
                                    | "itemHeight"
                                    | "estimatedItemSize"
                                    | "overscan"
                                    | "columns"
                                    | "numColumns"
                                    | "gap"
                                    | "horizontal"
                                    | "onEndReachedThreshold"
                                    | "onEndReached"
                                    | "keyExtractor"
                                    | "renderItem"
                                    | "renderSectionHeader"
                            )
                        {
                            match attr_name.as_str() {
                                "data" | "sections" => {
                                    if let Ok(e) = self.parse_expr() {
                                        virt_data = Some(e);
                                    }
                                }
                                "estimatedItemHeight" | "itemHeight" | "estimatedItemSize" => {
                                    if let Ok(ExprIr::Literal(v)) = self.parse_expr() {
                                        let f = v.as_f64() as f32;
                                        if f > 4.0 {
                                            virt_est_size = f;
                                        }
                                    }
                                }
                                "overscan" => {
                                    if let Ok(ExprIr::Literal(v)) = self.parse_expr() {
                                        virt_overscan = v.as_i64().max(0) as usize;
                                    }
                                }
                                "columns" | "numColumns" => {
                                    if let Ok(ExprIr::Literal(v)) = self.parse_expr() {
                                        virt_columns = (v.as_i64().max(1)) as usize;
                                    }
                                }
                                "gap" => {
                                    if let Ok(ExprIr::Literal(v)) = self.parse_expr() {
                                        virt_gap = (v.as_f64() as f32).max(0.0);
                                    }
                                }
                                "horizontal" => {
                                    if let Ok(ExprIr::Literal(v)) = self.parse_expr() {
                                        virt_horizontal = v.as_bool();
                                    }
                                }
                                "onEndReachedThreshold" => {
                                    if let Ok(ExprIr::Literal(v)) = self.parse_expr() {
                                        virt_end_threshold = (v.as_f64() as f32).clamp(0.0, 0.95);
                                    }
                                }
                                "onEndReached" => {
                                    virt_on_end_reached = Some(self.parse_event_handler_attr()?);
                                }
                                "keyExtractor" => {
                                    if let Ok((params, _)) = self.parse_lambda_params() {
                                        if self.peek().kind == TokenKind::Arrow {
                                            self.bump();
                                            let iv = params
                                                .first()
                                                .cloned()
                                                .unwrap_or_else(|| "item".into());
                                            let idxv = params.get(1).cloned();
                                            let had_iv = self.local_vars.contains(&iv);
                                            self.local_vars.insert(iv.clone());
                                            let had_idx = idxv
                                                .as_ref()
                                                .map(|x| self.local_vars.contains(x))
                                                .unwrap_or(false);
                                            if let Some(x) = &idxv {
                                                self.local_vars.insert(x.clone());
                                            }
                                            if let Ok(expr) = self.parse_expr() {
                                                virt_key_extractor = Some(expr);
                                            }
                                            if !had_iv {
                                                self.local_vars.remove(&iv);
                                            }
                                            if let Some(x) = &idxv {
                                                if !had_idx {
                                                    self.local_vars.remove(x);
                                                }
                                            }
                                        }
                                    }
                                }
                                "renderItem" | "renderSectionHeader" => {
                                    if let Ok((params, _)) = self.parse_lambda_params() {
                                        if self.peek().kind == TokenKind::Arrow {
                                            self.bump();
                                            let p0 = params
                                                .first()
                                                .cloned()
                                                .unwrap_or_else(|| "item".into());
                                            let p1 = params.get(1).cloned();
                                            let had_p0 = self.local_vars.contains(&p0);
                                            self.local_vars.insert(p0.clone());
                                            let had_p1 = p1
                                                .as_ref()
                                                .map(|x| self.local_vars.contains(x))
                                                .unwrap_or(false);
                                            if let Some(x) = &p1 {
                                                self.local_vars.insert(x.clone());
                                            }
                                            let parsed = if self.peek().kind == TokenKind::LBrace {
                                                self.bump();
                                                let mut found = None;
                                                while self.peek().kind != TokenKind::RBrace
                                                    && self.peek().kind != TokenKind::Eof
                                                {
                                                    if self.eat_ident("return") {
                                                        let hp =
                                                            self.peek().kind == TokenKind::LParen;
                                                        if hp {
                                                            self.bump();
                                                        }
                                                        found = Some(self.parse_jsx_element()?);
                                                        if hp {
                                                            self.expect_kind(&TokenKind::RParen)?;
                                                        }
                                                        if self.peek().kind == TokenKind::Semicolon
                                                        {
                                                            self.bump();
                                                        }
                                                    } else {
                                                        self.skip_statement();
                                                    }
                                                }
                                                let _ = self.expect_kind(&TokenKind::RBrace);
                                                found
                                            } else {
                                                let hp = self.peek().kind == TokenKind::LParen;
                                                if hp {
                                                    self.bump();
                                                }
                                                let node = self.parse_jsx_element()?;
                                                if hp {
                                                    self.expect_kind(&TokenKind::RParen)?;
                                                }
                                                Some(node)
                                            };
                                            if !had_p0 {
                                                self.local_vars.remove(&p0);
                                            }
                                            if let Some(x) = &p1 {
                                                if !had_p1 {
                                                    self.local_vars.remove(x);
                                                }
                                            }
                                            if attr_name == "renderItem" {
                                                virt_item_var = p0;
                                                virt_index_var = p1;
                                                virt_render_item = parsed;
                                            } else {
                                                virt_section_var = Some(p0);
                                                virt_section_header = parsed;
                                            }
                                        }
                                    }
                                }
                                _ => {}
                            }
                            self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace)?;
                            continue;
                        } else if attr_name == "style" {
                            self.parse_inline_style_tokens(&mut inline_style_classes)?;
                            self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace)?;
                            continue;
                        } else if attr_name == "width" || attr_name == "height" {
                            if let Ok(expr) = self.parse_expr() {
                                if let Some(val) = self
                                    .target
                                    .and_then(|t| eval_const_value(&expr, t))
                                    .or(match expr {
                                        ExprIr::Literal(v) => Some(v),
                                        _ => None,
                                    })
                                {
                                    let s = match val {
                                        StateValue::Int(n) => n.to_string(),
                                        StateValue::Float(f) => format_style_num(f),
                                        StateValue::Text(t) => t,
                                        _ => String::new(),
                                    };
                                    if let Some(tok) = dim_attr_to_class(&attr_name, &s) {
                                        attr_classes.push(tok);
                                    }
                                }
                            }
                            self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace)?;
                            continue;
                        } else if raw_tag.starts_with("motion.")
                            && matches!(attr_name.as_str(), "initial" | "animate" | "transition")
                        {
                            if let Ok(ExprIr::ObjectLit(entries)) = self.parse_expr() {
                                for ent in entries {
                                    if let ObjectEntryIr::Prop(k, ExprIr::Literal(v)) = ent {
                                        match (attr_name.as_str(), k.as_str()) {
                                            ("initial", "opacity") => {
                                                motion_init_op = Some(v.as_f64());
                                            }
                                            ("animate", "opacity") => {
                                                motion_anim_op = Some(v.as_f64());
                                            }
                                            ("initial", "y") => {
                                                motion_init_y = Some(v.as_f64());
                                            }
                                            ("animate", "y") => {
                                                motion_anim_y = Some(v.as_f64());
                                            }
                                            ("transition", "duration") => {
                                                let secs = v.as_f64();
                                                motion_dur_ms =
                                                    (secs * 1000.0).clamp(16.0, 10_000.0) as u32;
                                            }
                                            _ => {}
                                        }
                                    }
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
            } else if virt_kind.is_some() && attr_name == "horizontal" {
                virt_horizontal = true;
            } else if let Some(bar) = sys_bar.as_mut() {
                match attr_name.as_str() {
                    "top" => bar.top_enabled = Some(true),
                    "bottom" => bar.bottom_enabled = Some(true),
                    _ => {}
                }
            }
        }

        if motion_init_op.is_some()
            || motion_anim_op.is_some()
            || motion_init_y.is_some()
            || motion_anim_y.is_some()
        {
            let mslot = self.states.len();
            self.states.push(StateHookIr {
                slot: mslot,
                var_name: format!("__motion_p_{mslot}"),
                setter_name: format!("__motion_set_{mslot}"),
                initial: StateValue::Int(0),
                initial_expr: None,
            });
            let eslot = self.effects.len();
            self.effects.push(EffectIr {
                slot: eslot,
                deps: Some(Vec::new()),
                actions: vec![HandlerActionIr::NativeCall {
                    module: "motion".into(),
                    method: "start".into(),
                    arg: ExprIr::Literal(StateValue::Text(format!("{mslot},{motion_dur_ms}"))),
                }],
                cleanup: Vec::new(),
            });

            if class_segments.is_empty() && !class_name.trim().is_empty() {
                class_segments.push(TextSegmentIr::Literal(format!("{class_name} ")));
            } else if !class_segments.is_empty() {
                class_segments.push(TextSegmentIr::Literal(" ".into()));
            }
            if motion_init_op.is_some() || motion_anim_op.is_some() {
                let op0 = motion_init_op.unwrap_or(1.0);
                let op1 = motion_anim_op.unwrap_or(1.0);
                let op_mid = (op0 + op1) * 0.5;
                let op_expr = ExprIr::Ternary {
                    cond: Box::new(ExprIr::Binary {
                        op: BinOp::Eq,
                        left: Box::new(ExprIr::StateRef(mslot)),
                        right: Box::new(ExprIr::Literal(StateValue::Int(0))),
                    }),
                    then_expr: Box::new(ExprIr::Literal(StateValue::Text(format_style_num(op0)))),
                    else_expr: Box::new(ExprIr::Ternary {
                        cond: Box::new(ExprIr::Binary {
                            op: BinOp::Lt,
                            left: Box::new(ExprIr::StateRef(mslot)),
                            right: Box::new(ExprIr::Literal(StateValue::Int(100))),
                        }),
                        then_expr: Box::new(ExprIr::Literal(StateValue::Text(format_style_num(
                            op_mid,
                        )))),
                        else_expr: Box::new(ExprIr::Literal(StateValue::Text(format_style_num(
                            op1,
                        )))),
                    }),
                };
                class_segments.push(TextSegmentIr::Literal("opacity-[".into()));
                class_segments.push(TextSegmentIr::Expr(op_expr));
                class_segments.push(TextSegmentIr::Literal("]".into()));
            }
            if motion_init_y.is_some() || motion_anim_y.is_some() {
                let y0 = motion_init_y.unwrap_or(0.0).round() as i64;
                let y1 = motion_anim_y.unwrap_or(0.0).round() as i64;
                let y_expr = ExprIr::Binary {
                    op: BinOp::Add,
                    left: Box::new(ExprIr::Literal(StateValue::Int(y0))),
                    right: Box::new(ExprIr::Binary {
                        op: BinOp::Div,
                        left: Box::new(ExprIr::Binary {
                            op: BinOp::Mul,
                            left: Box::new(ExprIr::Literal(StateValue::Int(y1 - y0))),
                            right: Box::new(ExprIr::StateRef(mslot)),
                        }),
                        right: Box::new(ExprIr::Literal(StateValue::Int(100))),
                    }),
                };
                if !class_segments.is_empty() {
                    class_segments.push(TextSegmentIr::Literal(" ".into()));
                }
                class_segments.push(TextSegmentIr::Literal("mt-[".into()));
                class_segments.push(TextSegmentIr::Expr(y_expr));
                class_segments.push(TextSegmentIr::Literal("px]".into()));
            }
        }
        let _ = rhf_bound_rule;

        if class_segments.is_empty() {
            let mut merged = Vec::new();
            if !attr_classes.is_empty() {
                merged.push(attr_classes.join(" "));
            }
            if !class_name.trim().is_empty() {
                merged.push(class_name);
            }
            if !inline_style_classes.is_empty() {
                merged.push(inline_style_classes.join(" "));
            }
            class_name = merged.join(" ");
        } else {
            if !attr_classes.is_empty() {
                class_segments.insert(
                    0,
                    TextSegmentIr::Literal(format!("{} ", attr_classes.join(" "))),
                );
            }
            if !inline_style_classes.is_empty() {
                class_segments.push(TextSegmentIr::Literal(format!(
                    " {}",
                    inline_style_classes.join(" ")
                )));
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
            let virtual_list = virt_kind.and_then(|kind| {
                Some(JsxVirtualIr {
                    kind,
                    data_expr: virt_data.clone()?,
                    item_var: virt_item_var.clone(),
                    index_var: virt_index_var.clone(),
                    render_item: Box::new(virt_render_item.clone()?),
                    key_extractor: virt_key_extractor.clone(),
                    estimated_item_size: virt_est_size,
                    overscan: virt_overscan,
                    horizontal: virt_horizontal,
                    columns: virt_columns,
                    gap: virt_gap,
                    end_reached_threshold: virt_end_threshold,
                    on_end_reached: virt_on_end_reached,
                    section_var: virt_section_var.clone(),
                    render_section_header: virt_section_header.clone().map(Box::new),
                })
            });
            return Ok(JsxNodeIr {
                id: node_id,
                dom_id: dom_id.clone(),
                key_expr,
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
                navigate_href,
                image_src,
                svg_markup: None,
                condition: None,
                repeat: None,
                system_bar: sys_bar,
                portal: None,
                virtual_list,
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
        let mut inline_candidates: Vec<(usize, usize, JsxNodeIr)> = Vec::new();

        loop {
            if self.peek().kind == TokenKind::Eof {
                self.active_form_submit = prev_form_submit;
                if raw_tag == "form" {
                    if let Some(sub_ev_id) = form_submit_handler {
                        if let Some(on_valid) = self.rhf_pending_submits.remove(&sub_ev_id) {
                            let finalized = self.build_rhf_submit_actions(on_valid);
                            if let Some(ev) = self.events.iter_mut().find(|e| e.id == sub_ev_id) {
                                ev.actions = finalized;
                            }
                        }
                    }
                }
                return Err(self.err(format!("Unclosed JSX tag <{raw_tag}>")));
            }

            // Check closing tag `</tag>` or `</>`
            if self.peek().kind == TokenKind::LAngle && self.peek_n(1).kind == TokenKind::Slash {
                self.push_jsx_text(text_cursor, self.peek().start, &mut text_segments);
                self.bump(); // <
                self.bump(); // /
                if self.peek().kind != TokenKind::RAngle {
                    let mut close_tag = self.expect_ident()?;
                    while self.peek().kind == TokenKind::Dot {
                        self.bump();
                        close_tag.push('.');
                        close_tag.push_str(&self.expect_ident()?);
                    }
                    if !raw_tag.is_empty() && close_tag != raw_tag {
                        self.active_form_submit = prev_form_submit;
                        if raw_tag == "form" {
                            if let Some(sub_ev_id) = form_submit_handler {
                                if let Some(on_valid) = self.rhf_pending_submits.remove(&sub_ev_id)
                                {
                                    let finalized = self.build_rhf_submit_actions(on_valid);
                                    if let Some(ev) =
                                        self.events.iter_mut().find(|e| e.id == sub_ev_id)
                                    {
                                        ev.actions = finalized;
                                    }
                                }
                            }
                        }
                        return Err(self.err(format!(
                            "Mismatched closing tag </{close_tag}> for <{raw_tag}>"
                        )));
                    }
                }
                let close_gt = self.bump();
                if close_gt.kind != TokenKind::RAngle {
                    self.active_form_submit = prev_form_submit;
                    if raw_tag == "form" {
                        if let Some(sub_ev_id) = form_submit_handler {
                            if let Some(on_valid) = self.rhf_pending_submits.remove(&sub_ev_id) {
                                let finalized = self.build_rhf_submit_actions(on_valid);
                                if let Some(ev) = self.events.iter_mut().find(|e| e.id == sub_ev_id)
                                {
                                    ev.actions = finalized;
                                }
                            }
                        }
                    }
                    return Err(self.err("Expected `>` in closing JSX tag"));
                }
                break;
            }

            if self.peek().kind == TokenKind::LAngle {
                self.push_jsx_text(text_cursor, self.peek().start, &mut text_segments);
                let child = self.parse_jsx_element()?;
                if child.tag == "__fragment__"
                    && child.condition.is_none()
                    && child.repeat.is_none()
                    && child.text_segments.is_empty()
                    && child.on_click.is_none()
                    && child.portal.is_none()
                    && child.dom_id.is_none()
                {
                    children.extend(child.children);
                } else if matches!(
                    child.tag.as_str(),
                    "strong" | "b" | "em" | "i" | "code" | "small" | "span"
                ) && child.on_click.is_none()
                    && child.navigate_to.is_none()
                    && child.condition.is_none()
                    && child.children.is_empty()
                {
                    inline_candidates.push((children.len(), text_segments.len(), child));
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
                if self.is_dynamic_jsx_map_expr() {
                    self.parse_dynamic_jsx_map(&mut children)?;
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
        if raw_tag == "form" {
            if let Some(sub_ev_id) = form_submit_handler {
                if let Some(on_valid) = self.rhf_pending_submits.remove(&sub_ev_id) {
                    let finalized = self.build_rhf_submit_actions(on_valid);
                    if let Some(ev) = self.events.iter_mut().find(|e| e.id == sub_ev_id) {
                        ev.actions = finalized;
                    }
                }
            }
        }
        if let Some((cname, old_val)) = prev_ctx_val {
            match old_val {
                Some(v) => {
                    self.contexts.insert(cname, v);
                }
                None => {
                    self.contexts.remove(&cname);
                }
            }
        }

        if !inline_candidates.is_empty() {
            let has_inline_text = text_segments.iter().any(|seg| match seg {
                TextSegmentIr::Literal(s) => !s.trim().is_empty(),
                TextSegmentIr::Expr(_) => true,
            });
            if has_inline_text {
                let mut offset = 0usize;
                for (_, seg_idx, node) in inline_candidates {
                    let pos = (seg_idx + offset).min(text_segments.len());
                    let count = node.text_segments.len();
                    text_segments.splice(pos..pos, node.text_segments);
                    offset += count;
                }
            } else {
                let mut merged = Vec::with_capacity(children.len() + inline_candidates.len());
                let mut cand_iter = inline_candidates.into_iter().peekable();
                for (idx, child) in children.into_iter().enumerate() {
                    while let Some((pos, _, _)) = cand_iter.peek() {
                        if *pos <= idx {
                            merged.push(cand_iter.next().unwrap().2);
                        } else {
                            break;
                        }
                    }
                    merged.push(child);
                }
                for (_, _, node) in cand_iter {
                    merged.push(node);
                }
                children = merged;
            }
        }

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

        let virtual_list = virt_kind.and_then(|kind| {
            Some(JsxVirtualIr {
                kind,
                data_expr: virt_data?,
                item_var: virt_item_var,
                index_var: virt_index_var,
                render_item: Box::new(virt_render_item?),
                key_extractor: virt_key_extractor,
                estimated_item_size: virt_est_size,
                overscan: virt_overscan,
                horizontal: virt_horizontal,
                columns: virt_columns,
                gap: virt_gap,
                end_reached_threshold: virt_end_threshold,
                on_end_reached: virt_on_end_reached,
                section_var: virt_section_var,
                render_section_header: virt_section_header.map(Box::new),
            })
        });

        Ok(JsxNodeIr {
            id: node_id,
            dom_id,
            key_expr,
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
            navigate_href,
            image_src,
            svg_markup: None,
            condition: None,
            repeat: None,
            system_bar: sys_bar,
            portal: None,
            virtual_list,
            text_segments,
            children,
        })
    }

    fn parse_inline_style_tokens(&mut self, out: &mut Vec<String>) -> Result<(), CompileError> {
        if self.peek().kind != TokenKind::LBrace {
            return Ok(());
        }
        self.bump(); // inner `{`
        while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
            let key = match self.peek().kind.clone() {
                TokenKind::Ident(s) | TokenKind::StringLit(s) => {
                    self.bump();
                    s
                }
                TokenKind::Comma => {
                    self.bump();
                    continue;
                }
                _ => break,
            };
            if self.peek().kind != TokenKind::Colon {
                break;
            }
            self.bump(); // `:`
            match self.peek().kind.clone() {
                TokenKind::Number(n, _) => {
                    self.bump();
                    inline_style_prop_to_class(&key, &format_style_num(n), true, out);
                }
                TokenKind::Minus => {
                    self.bump();
                    if let TokenKind::Number(n, _) = self.peek().kind {
                        self.bump();
                        inline_style_prop_to_class(&key, &format_style_num(-n), true, out);
                    }
                }
                TokenKind::StringLit(s) => {
                    self.bump();
                    inline_style_prop_to_class(&key, &s, false, out);
                }
                _ => {
                    let mut depth = 0usize;
                    while self.peek().kind != TokenKind::Eof {
                        match self.peek().kind {
                            TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket => {
                                depth += 1;
                                self.bump();
                            }
                            TokenKind::RParen | TokenKind::RBracket if depth > 0 => {
                                depth -= 1;
                                self.bump();
                            }
                            TokenKind::RBrace => {
                                if depth == 0 {
                                    break;
                                }
                                depth -= 1;
                                self.bump();
                            }
                            TokenKind::Comma if depth == 0 => break,
                            _ => {
                                self.bump();
                            }
                        }
                    }
                }
            }
            if self.peek().kind == TokenKind::Comma {
                self.bump();
            }
        }
        if self.peek().kind == TokenKind::RBrace {
            self.bump();
        }
        Ok(())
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

    fn is_dynamic_jsx_map_expr(&self) -> bool {
        // Scan forward inside `{ ... }` at bracket depth 0 to check for `.map(<lambda> => <JSX>)`
        let mut idx = 0usize;
        let mut depth = 0isize;
        while self.peek_n(idx).kind != TokenKind::Eof {
            match &self.peek_n(idx).kind {
                TokenKind::RBrace if depth == 0 => return false,
                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => depth -= 1,
                TokenKind::Dot
                    if depth == 0
                        && matches!(&self.peek_n(idx + 1).kind, TokenKind::Ident(m) if m == "map")
                        && self.peek_n(idx + 2).kind == TokenKind::LParen =>
                {
                    return true;
                }
                _ => {}
            }
            idx += 1;
        }
        false
    }

    fn parse_dynamic_jsx_map(&mut self, children: &mut Vec<JsxNodeIr>) -> Result<(), CompileError> {
        let items_expr = self.parse_expr()?;
        self.expect_kind(&TokenKind::Dot)?;
        let map_kw = self.expect_ident()?;
        if map_kw != "map" {
            return Err(self.err(format!("Expected `.map(...)`, found `.{map_kw}`")));
        }
        self.expect_kind(&TokenKind::LParen)?;
        let (params, _has_p) = self.parse_lambda_params()?;
        let item_var = params.first().cloned().unwrap_or_else(|| "item".into());
        let index_var = params.get(1).cloned();
        self.expect_kind(&TokenKind::Arrow)?;

        self.local_vars.insert(item_var.clone());
        if let Some(iv) = &index_var {
            self.local_vars.insert(iv.clone());
        }

        let mut item_node: Option<JsxNodeIr> = None;
        if self.peek().kind == TokenKind::LBrace {
            self.bump();
            while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
                if self.eat_ident("return") {
                    let has_p = self.peek().kind == TokenKind::LParen;
                    if has_p {
                        self.bump();
                    }
                    item_node = Some(self.parse_jsx_element()?);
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

        self.local_vars.remove(&item_var);
        if let Some(iv) = &index_var {
            self.local_vars.remove(iv);
        }

        self.expect_kind(&TokenKind::RParen)?;
        self.expect_kind(&TokenKind::RBrace)?;

        if let Some(node) = item_node {
            let rep_id = self.next_node_id;
            self.next_node_id += 1;
            let inner_children = if node.tag == "__fragment__"
                && node.condition.is_none()
                && node.text_segments.is_empty()
                && node.on_click.is_none()
                && node.portal.is_none()
                && node.dom_id.is_none()
            {
                node.children
            } else {
                vec![node]
            };
            children.push(JsxNodeIr {
                id: rep_id,
                dom_id: None,
                key_expr: None,
                tag: "__fragment__".into(),
                class_name: String::new(),
                class_segments: Vec::new(),
                on_click: None,
                input_slot: None,
                on_change: None,
                on_submit: None,
                is_password: false,
                placeholder: None,
                navigate_to: None,
                navigate_href: Vec::new(),
                image_src: Vec::new(),
                svg_markup: None,
                condition: None,
                repeat: Some(JsxRepeatIr {
                    items: items_expr,
                    item_var,
                    index_var,
                }),
                system_bar: None,
                portal: None,
                virtual_list: None,
                text_segments: Vec::new(),
                children: inner_children,
            });
        }
        Ok(())
    }

    fn try_parse_create_context(&mut self) -> bool {
        let saved = self.pos;
        let Ok(ctx_name) = self.expect_ident() else {
            self.pos = saved;
            return false;
        };
        if self.peek().kind == TokenKind::Colon {
            self.bump();
            while self.peek().kind != TokenKind::Equal
                && self.peek().kind != TokenKind::Semicolon
                && self.peek().kind != TokenKind::Eof
            {
                self.bump();
            }
        }
        if self.peek().kind != TokenKind::Equal
            || !matches!(&self.peek_n(1).kind, TokenKind::Ident(k) if k == "createContext")
        {
            self.pos = saved;
            return false;
        }
        self.bump(); // =
        self.bump(); // createContext
        let mut _hint = false;
        self.skip_generic_angle_brackets(&mut _hint);
        if self.peek().kind == TokenKind::LParen {
            self.bump();
            let val = if self.peek().kind == TokenKind::RParen {
                ExprIr::Literal(StateValue::Null)
            } else {
                self.parse_expr()
                    .unwrap_or(ExprIr::Literal(StateValue::Null))
            };
            let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
            self.contexts.insert(ctx_name, val);
        }
        if self.peek().kind == TokenKind::Semicolon {
            self.bump();
        }
        true
    }

    fn try_parse_component_hook_const(&mut self) -> bool {
        let saved = self.pos;
        let Ok(var_name) = self.expect_ident() else {
            self.pos = saved;
            return false;
        };
        if self.peek().kind == TokenKind::Colon {
            self.bump();
            while !matches!(
                self.peek().kind,
                TokenKind::Equal | TokenKind::Semicolon | TokenKind::Eof
            ) {
                self.bump();
            }
        }
        if self.peek().kind != TokenKind::Equal {
            self.pos = saved;
            return false;
        }
        self.bump(); // =
        let TokenKind::Ident(callee) = self.peek().kind.clone() else {
            self.pos = saved;
            return false;
        };
        match callee.as_str() {
            "useRef" => {
                self.bump();
                let mut _hint = false;
                self.skip_generic_angle_brackets(&mut _hint);
                if self.expect_kind(&TokenKind::LParen).is_err() {
                    self.pos = saved;
                    return false;
                }
                let (initial, initial_expr) = if self.peek().kind == TokenKind::RParen {
                    (StateValue::Null, None)
                } else {
                    self.parse_state_init_value(false)
                        .unwrap_or((StateValue::Null, None))
                };
                let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                if self.peek().kind == TokenKind::Semicolon {
                    self.bump();
                }
                let slot = self.refs.len();
                self.refs.push(RefHookIr {
                    slot,
                    var_name: var_name.clone(),
                    initial,
                    initial_expr,
                });
                true
            }
            "useContext" => {
                self.bump();
                if self.expect_kind(&TokenKind::LParen).is_err() {
                    self.pos = saved;
                    return false;
                }
                let ctx_name = self.expect_ident().unwrap_or_default();
                let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                if self.peek().kind == TokenKind::Semicolon {
                    self.bump();
                }
                let expr = self
                    .contexts
                    .get(&ctx_name)
                    .cloned()
                    .unwrap_or(ExprIr::Literal(StateValue::Null));
                self.derived_exprs.insert(var_name, expr);
                true
            }
            "useMemo" => {
                self.bump();
                let mut _hint = false;
                self.skip_generic_angle_brackets(&mut _hint);
                if self.expect_kind(&TokenKind::LParen).is_err() {
                    self.pos = saved;
                    return false;
                }
                // `() => expr` or `() => { return expr; }`
                let _ = self.parse_lambda_params();
                if self.peek().kind == TokenKind::Arrow {
                    self.bump();
                }
                let expr = if self.peek().kind == TokenKind::LBrace {
                    self.parse_block_return_expr()
                        .unwrap_or(ExprIr::Literal(StateValue::Null))
                } else {
                    self.parse_expr()
                        .unwrap_or(ExprIr::Literal(StateValue::Null))
                };
                let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                if self.peek().kind == TokenKind::Semicolon {
                    self.bump();
                }
                self.derived_exprs.insert(var_name, expr);
                true
            }
            "useCallback" => {
                self.bump();
                let mut _hint = false;
                self.skip_generic_angle_brackets(&mut _hint);
                if self.expect_kind(&TokenKind::LParen).is_err() {
                    self.pos = saved;
                    return false;
                }
                let _ = self.eat_ident("async");
                let _ = self.parse_lambda_params();
                if self.peek().kind == TokenKind::Arrow {
                    self.bump();
                }
                let actions = if self.peek().kind == TokenKind::LBrace {
                    self.parse_handler_block().unwrap_or_default()
                } else {
                    Vec::new()
                };
                let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                if self.peek().kind == TokenKind::Semicolon {
                    self.bump();
                }
                self.local_handlers.insert(var_name, actions);
                true
            }
            "useRouter" => {
                self.bump();
                if self.peek().kind == TokenKind::LParen {
                    self.bump();
                    let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                }
                if self.peek().kind == TokenKind::Semicolon {
                    self.bump();
                }
                self.router_vars.insert(var_name);
                true
            }
            "useParams" => {
                self.bump();
                let mut _hint = false;
                self.skip_generic_angle_brackets(&mut _hint);
                if self.peek().kind == TokenKind::LParen {
                    self.bump();
                    let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                }
                if self.peek().kind == TokenKind::Semicolon {
                    self.bump();
                }
                self.params_vars.insert(var_name);
                true
            }
            "useSearchParams" => {
                self.bump();
                if self.peek().kind == TokenKind::LParen {
                    self.bump();
                    let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                }
                if self.peek().kind == TokenKind::Semicolon {
                    self.bump();
                }
                self.search_params_vars.insert(var_name);
                true
            }
            "usePathname" => {
                self.bump();
                if self.peek().kind == TokenKind::LParen {
                    self.bump();
                    let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                }
                if self.peek().kind == TokenKind::Semicolon {
                    self.bump();
                }
                self.derived_exprs
                    .insert(var_name, ExprIr::RouterProp(RouterPropKind::Pathname));
                true
            }
            _ if self.npm_ctx.zustand_stores.contains_key(&callee) => {
                self.bump(); // store hook name
                let mut selected_prop: Option<String> = None;
                if self.peek().kind == TokenKind::LParen {
                    self.bump();
                    selected_prop = self.parse_zustand_selector_prop();
                    let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                }
                if self.peek().kind == TokenKind::Semicolon {
                    self.bump();
                }
                self.bind_zustand_single(&callee, &var_name, selected_prop.as_deref());
                true
            }
            _ => {
                self.pos = saved;
                false
            }
        }
    }

    fn parse_use_effect(&mut self) -> Result<(), CompileError> {
        self.expect_kind(&TokenKind::LParen)?;
        let _ = self.parse_lambda_params();
        self.expect_kind(&TokenKind::Arrow)?;

        let mut actions = Vec::new();
        let mut cleanup = Vec::new();
        let saved_effect_derived = self.derived_exprs.clone();
        if self.peek().kind == TokenKind::LBrace {
            self.bump(); // {
            let mut body_tokens_prefix = Vec::new();
            // Parse normal effect statements, capturing optional trailing `return () => { ... };`.
            while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
                if self.eat_ident("return") {
                    let _ = self.parse_lambda_params();
                    if self.peek().kind == TokenKind::Arrow {
                        self.bump();
                        if self.peek().kind == TokenKind::LBrace {
                            cleanup = self.parse_handler_block()?;
                        } else if let Ok(act) = self.parse_setter_call() {
                            cleanup.push(act);
                        }
                    }
                    if self.peek().kind == TokenKind::Semicolon {
                        self.bump();
                    }
                    break;
                }
                body_tokens_prefix.push(self.peek().clone());
                // Reuse handler parsing cleanly on statements inside useEffect!
                if let Some(stmt_actions) = self.try_parse_single_effect_step()? {
                    actions.extend(stmt_actions);
                }
            }
            if self.peek().kind == TokenKind::RBrace {
                self.bump();
            }
        }
        self.derived_exprs = saved_effect_derived;

        let mut deps: Option<Vec<ExprIr>> = None;
        if self.peek().kind == TokenKind::Comma {
            self.bump();
            if self.peek().kind == TokenKind::LBracket {
                self.bump();
                let mut dep_list = Vec::new();
                while self.peek().kind != TokenKind::RBracket && self.peek().kind != TokenKind::Eof
                {
                    if self.peek().kind == TokenKind::Comma {
                        self.bump();
                        continue;
                    }
                    if let Ok(d) = self.parse_expr() {
                        dep_list.push(d);
                    } else {
                        break;
                    }
                }
                if self.peek().kind == TokenKind::RBracket {
                    self.bump();
                }
                deps = Some(dep_list);
            }
        }
        let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
        if self.peek().kind == TokenKind::Semicolon {
            self.bump();
        }
        let slot = self.effects.len();
        self.effects.push(EffectIr {
            slot,
            deps,
            actions,
            cleanup,
        });
        Ok(())
    }

    fn parse_single_stmt_as_block(&mut self) -> Result<Vec<HandlerActionIr>, CompileError> {
        if self.eat_ident("if") {
            return Ok(self.parse_handler_if()?.into_iter().collect());
        }
        let start = self.pos;
        let mut depth = 0isize;
        let mut end = start;
        while self.peek_n(end - start).kind != TokenKind::Eof {
            let k = &self.peek_n(end - start).kind;
            match k {
                TokenKind::LBrace | TokenKind::LParen | TokenKind::LBracket => depth += 1,
                TokenKind::RBrace | TokenKind::RParen | TokenKind::RBracket | TokenKind::Comma
                    if depth == 0 =>
                {
                    break;
                }
                TokenKind::RBrace | TokenKind::RParen | TokenKind::RBracket => depth -= 1,
                TokenKind::Semicolon if depth == 0 => {
                    end += 1;
                    break;
                }
                TokenKind::Ident(kw) if depth == 0 && kw == "return" && end > start => break,
                _ => {}
            }
            end += 1;
        }
        let stmt_slice = self.tokens[start..end].to_vec();
        let saved_tokens = std::mem::replace(&mut self.tokens, {
            let mut wrapped = vec![Token {
                kind: TokenKind::LBrace,
                start: 0,
                end: 0,
                line: 1,
                col: 1,
            }];
            wrapped.extend(stmt_slice);
            wrapped.push(Token {
                kind: TokenKind::RBrace,
                start: 0,
                end: 0,
                line: 1,
                col: 1,
            });
            wrapped
        });
        self.pos = 0;
        let res = if self.expect_kind(&TokenKind::LBrace).is_ok() {
            let r = self.parse_handler_stmts_until_rbrace();
            if self.peek().kind == TokenKind::RBrace {
                self.bump();
            }
            r
        } else {
            Ok(Vec::new())
        };
        self.tokens = saved_tokens;
        self.pos = end;
        res
    }

    fn try_parse_single_effect_step(
        &mut self,
    ) -> Result<Option<Vec<HandlerActionIr>>, CompileError> {
        if self.peek().kind == TokenKind::Semicolon {
            self.bump();
            return Ok(Some(Vec::new()));
        }
        self.parse_single_stmt_as_block().map(Some)
    }

    fn parse_block_return_expr(&mut self) -> Result<ExprIr, CompileError> {
        self.expect_kind(&TokenKind::LBrace)?;
        let saved_derived = self.derived_exprs.clone();
        let mut ret = ExprIr::Literal(StateValue::Null);
        let mut seen_return = false;
        while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
            if !seen_return && (self.eat_ident("const") || self.eat_ident("let")) {
                if let TokenKind::Ident(local_name) = self.peek().kind.clone() {
                    self.bump();
                    if self.peek().kind == TokenKind::Colon {
                        self.bump();
                        while !matches!(
                            self.peek().kind,
                            TokenKind::Equal | TokenKind::Semicolon | TokenKind::Eof
                        ) {
                            self.bump();
                        }
                    }
                    if self.peek().kind == TokenKind::Equal {
                        self.bump();
                        if let Ok(val) = self.parse_expr() {
                            self.derived_exprs.insert(local_name, val);
                        } else {
                            self.skip_statement();
                            continue;
                        }
                    }
                    if self.peek().kind == TokenKind::Semicolon {
                        self.bump();
                    }
                    continue;
                }
            }
            if !seen_return && self.eat_ident("return") {
                ret = self.parse_expr()?;
                seen_return = true;
                if self.peek().kind == TokenKind::Semicolon {
                    self.bump();
                }
                continue;
            }
            if self.peek().kind == TokenKind::LBrace {
                self.bump();
                let _ = self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace);
            } else {
                self.bump();
            }
        }
        self.expect_kind(&TokenKind::RBrace)?;
        self.derived_exprs = saved_derived;
        Ok(ret)
    }

    fn parse_lambda_params(&mut self) -> Result<(Vec<String>, bool), CompileError> {
        let mut params = Vec::new();
        if self.peek().kind == TokenKind::LParen {
            self.bump();
            while self.peek().kind != TokenKind::RParen && self.peek().kind != TokenKind::Eof {
                if self.peek().kind == TokenKind::Comma {
                    self.bump();
                    continue;
                }
                if let TokenKind::Ident(p) = self.peek().kind.clone() {
                    self.bump();
                    params.push(p);
                    if self.peek().kind == TokenKind::Colon {
                        self.bump();
                        let mut depth = 0isize;
                        while self.peek().kind != TokenKind::Eof {
                            match self.peek().kind {
                                TokenKind::Comma | TokenKind::RParen if depth == 0 => break,
                                TokenKind::LAngle | TokenKind::LParen | TokenKind::LBrace => {
                                    depth += 1;
                                    self.bump();
                                }
                                TokenKind::RAngle | TokenKind::RParen | TokenKind::RBrace => {
                                    depth -= 1;
                                    self.bump();
                                }
                                _ => {
                                    self.bump();
                                }
                            }
                        }
                    }
                } else {
                    self.bump();
                }
            }
            self.expect_kind(&TokenKind::RParen)?;
            Ok((params, true))
        } else if let TokenKind::Ident(p) = self.peek().kind.clone() {
            self.bump();
            params.push(p);
            Ok((params, false))
        } else {
            Ok((params, false))
        }
    }

    fn try_parse_array_const(&mut self) -> bool {
        let saved = self.pos;
        let Ok(name) = self.expect_ident() else {
            self.pos = saved;
            return false;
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
                        return false;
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
            return false;
        }
        self.bump();
        if self.peek().kind != TokenKind::LBracket {
            self.pos = saved;
            return false;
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
                return false;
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
                    return false;
                };
                if self.peek().kind != TokenKind::Colon {
                    self.pos = saved;
                    return false;
                }
                self.bump();
                if let Ok(val) = self.parse_literal_value() {
                    obj.insert(key, val);
                } else {
                    self.pos = saved;
                    return false;
                }
            }
            if self.peek().kind != TokenKind::RBrace {
                self.pos = saved;
                return false;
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
            return true;
        }
        self.pos = saved;
        false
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
                if node.tag == "__fragment__"
                    && node.condition.is_none()
                    && node.text_segments.is_empty()
                    && node.on_click.is_none()
                    && node.portal.is_none()
                    && node.dom_id.is_none()
                {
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

    fn try_parse_styled_component_decl(&mut self) -> bool {
        let saved = self.pos;
        let Ok(var_name) = self.expect_ident() else {
            self.pos = saved;
            return false;
        };
        if self.peek().kind != TokenKind::Equal {
            self.pos = saved;
            return false;
        }
        self.bump(); // =
        let TokenKind::Ident(_styled_ident) = self.peek().kind.clone() else {
            self.pos = saved;
            return false;
        };
        if !(self.js_fn_vars.contains_key(&_styled_ident)
            || self.js_ns_vars.contains_key(&_styled_ident)
            || _styled_ident == "styled")
        {
            self.pos = saved;
            return false;
        }
        self.bump(); // styled
        let html_tag = if self.peek().kind == TokenKind::Dot {
            self.bump();
            match self.expect_ident() {
                Ok(t) => t,
                Err(_) => {
                    self.pos = saved;
                    return false;
                }
            }
        } else if self.peek().kind == TokenKind::LParen {
            self.bump();
            let t = if let TokenKind::StringLit(s) = self.peek().kind.clone() {
                self.bump();
                s
            } else {
                "div".into()
            };
            let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
            t
        } else {
            self.pos = saved;
            return false;
        };
        let css_raw = if let TokenKind::StringLit(raw) = self.peek().kind.clone() {
            self.bump();
            raw
        } else if self.peek().kind == TokenKind::Symbol('`') {
            let bt_start = self.bump().end;
            let mut bt_end = bt_start;
            while self.peek().kind != TokenKind::Eof {
                let tok = self.bump();
                if tok.kind == TokenKind::Symbol('`') {
                    bt_end = tok.start;
                    break;
                }
            }
            self.src.get(bt_start..bt_end).unwrap_or("").to_string()
        } else {
            self.pos = saved;
            return false;
        };
        if self.peek().kind == TokenKind::Semicolon {
            self.bump();
        }
        let mut cls_parts = Vec::new();
        for decl in pingnative_css::parse_declarations(&css_raw) {
            let v = decl.value.trim();
            match decl.property.as_str() {
                "padding" => cls_parts.push(format!("p-[{v}]")),
                "padding-top" => cls_parts.push(format!("pt-[{v}]")),
                "padding-right" => cls_parts.push(format!("pr-[{v}]")),
                "padding-bottom" => cls_parts.push(format!("pb-[{v}]")),
                "padding-left" => cls_parts.push(format!("pl-[{v}]")),
                "margin" => cls_parts.push(format!("m-[{v}]")),
                "border-radius" => cls_parts.push(format!("rounded-[{v}]")),
                "color" => cls_parts.push(format!("text-[{v}]")),
                "background-color" | "background" => cls_parts.push(format!("bg-[{v}]")),
                "width" => cls_parts.push(format!("w-[{v}]")),
                "height" => cls_parts.push(format!("h-[{v}]")),
                "font-size" => cls_parts.push(format!("text-[{v}]")),
                "display" if v == "flex" => cls_parts.push("flex".into()),
                "display" if v == "none" => cls_parts.push("hidden".into()),
                "gap" => cls_parts.push(format!("gap-[{v}]")),
                _ => {}
            }
        }
        let cls = cls_parts.join(" ");
        self.styled_components
            .insert(var_name.clone(), (html_tag, cls));
        self.js_const_vars
            .insert(var_name, StateValue::Text("__pn_styled_component__".into()));
        true
    }

    fn try_parse_local_const_expr(&mut self) -> Result<(), CompileError> {
        if self.try_parse_styled_component_decl() {
            return Ok(());
        }
        let saved = self.pos;
        if let TokenKind::Ident(var_name) = self.peek().kind.clone() {
            self.bump();
            if self.peek().kind == TokenKind::Colon {
                self.bump();
                while !matches!(
                    self.peek().kind,
                    TokenKind::Equal | TokenKind::Semicolon | TokenKind::RBrace | TokenKind::Eof
                ) {
                    self.bump();
                }
            }
            if self.peek().kind == TokenKind::Equal {
                self.bump();
                match self.parse_expr() {
                    Ok(expr) => {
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
                            return Ok(());
                        }
                    }
                    Err(e) if e.code.starts_with("PING-E13") => return Err(e),
                    Err(_) => {}
                }
            }
        }
        self.pos = saved;
        self.skip_statement();
        Ok(())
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
                    if self.peek().kind == TokenKind::LBrace {
                        self.bump();
                        while self.peek().kind != TokenKind::RBrace
                            && self.peek().kind != TokenKind::Eof
                        {
                            if let TokenKind::Ident(inner) = self.peek().kind.clone() {
                                self.bump();
                                names.push((inner.clone(), format!("{prop}.{inner}")));
                            } else {
                                self.bump();
                            }
                        }
                        if self.peek().kind == TokenKind::RBrace {
                            self.bump();
                        }
                    } else if let TokenKind::Ident(alias) = self.peek().kind.clone() {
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
                    if self.npm_ctx.zustand_stores.contains_key(&hook_name) {
                        self.bump(); // hook_name
                        if self.peek().kind == TokenKind::LParen {
                            self.bump();
                            let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                        }
                        if self.peek().kind == TokenKind::Semicolon {
                            self.bump();
                        }
                        self.bind_zustand_destructure(&hook_name, &names);
                        return;
                    }
                    if self.npm_ctx.rhf_use_form_vars.contains(&hook_name) {
                        self.bump(); // useForm
                        let mut _hint = false;
                        self.skip_generic_angle_brackets(&mut _hint);
                        let mut form_def = RhfFormDef::default();
                        if self.peek().kind == TokenKind::LParen {
                            self.bump();
                            if let Ok(ExprIr::ObjectLit(entries)) = self.parse_expr() {
                                for ent in entries {
                                    if let ObjectEntryIr::Prop(k, ExprIr::ObjectLit(defs)) = ent {
                                        if k == "defaultValues" {
                                            for df in defs {
                                                if let ObjectEntryIr::Prop(
                                                    fk,
                                                    ExprIr::Literal(fv),
                                                ) = df
                                                {
                                                    form_def
                                                        .default_values
                                                        .insert(fk, fv.display());
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                        }
                        if self.peek().kind == TokenKind::Semicolon {
                            self.bump();
                        }
                        for (alias, prop) in &names {
                            match prop.as_str() {
                                "register" => form_def.register_var = Some(alias.clone()),
                                "handleSubmit" => form_def.handle_submit_var = Some(alias.clone()),
                                "watch" => form_def.watch_var = Some(alias.clone()),
                                "reset" => form_def.reset_var = Some(alias.clone()),
                                "formState.errors" | "errors" => {
                                    form_def.errors_var = Some(alias.clone());
                                }
                                _ => {}
                            }
                        }
                        // Pre-allocate slots for declared defaultValues
                        let keys: Vec<String> = form_def.default_values.keys().cloned().collect();
                        for fk in keys {
                            let def_val = form_def
                                .default_values
                                .get(&fk)
                                .cloned()
                                .unwrap_or_default();
                            let vslot = self.states.len();
                            self.states.push(StateHookIr {
                                slot: vslot,
                                var_name: format!("__rhf_{fk}"),
                                setter_name: format!("__rhf_set_{fk}"),
                                initial: StateValue::Text(def_val),
                                initial_expr: None,
                            });
                            let eslot = self.states.len();
                            self.states.push(StateHookIr {
                                slot: eslot,
                                var_name: format!("__rhf_err_{fk}"),
                                setter_name: format!("__rhf_set_err_{fk}"),
                                initial: StateValue::Text(String::new()),
                                initial_expr: None,
                            });
                            form_def.field_slots.insert(fk.clone(), vslot);
                            form_def.error_slots.insert(fk, eslot);
                        }
                        self.npm_ctx.rhf_forms.push(form_def);
                        return;
                    }
                }
            }
            if let Ok(rhs) = self.parse_expr() {
                if self.peek().kind == TokenKind::Semicolon {
                    self.bump();
                }
                for (alias, prop) in names {
                    let mut target = rhs.clone();
                    for seg in prop.split('.') {
                        target = ExprIr::PropAccess {
                            target: Box::new(target),
                            prop: seg.to_string(),
                        };
                    }
                    self.derived_exprs.insert(alias, target);
                }
                return;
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
            offset_expr_slots(&mut remapped, slot_offset);
            self.derived_exprs.insert(alias_for(&key), remapped);
        }

        for (obj_name, fields) in hook.object_props {
            let mut remapped_fields = HashMap::new();
            for (k, mut expr) in fields {
                offset_expr_slots(&mut expr, slot_offset);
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
                            offset_expr_slots(&mut expr, slot_offset);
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
        let mut first_param: Option<String> = None;
        if self.peek().kind == TokenKind::LParen {
            self.bump();
            if let TokenKind::Ident(p) = self.peek().kind.clone() {
                first_param = Some(p);
            }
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
        let mut bound_rhf_param: Option<String> = None;
        if let Some(p) = &first_param {
            if let Some(form) = self.npm_ctx.rhf_forms.first() {
                if !form.field_slots.is_empty() && !self.object_props.contains_key(p) {
                    let props = form
                        .field_slots
                        .iter()
                        .map(|(k, &vslot)| (k.clone(), ExprIr::StateRef(vslot)))
                        .collect();
                    self.object_props.insert(p.clone(), props);
                    bound_rhf_param = Some(p.clone());
                }
            }
        }
        if self.peek().kind != TokenKind::LBrace {
            if let Ok(act) = self.parse_setter_call() {
                if self.peek().kind == TokenKind::Semicolon {
                    self.bump();
                }
                self.local_handlers.insert(fn_name, vec![act]);
            } else {
                self.skip_statement();
            }
            if let Some(bp) = bound_rhf_param {
                self.object_props.remove(&bp);
            }
            return Ok(());
        }
        let actions = self.parse_handler_block()?;
        if let Some(bp) = bound_rhf_param {
            self.object_props.remove(&bp);
        }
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
        let res = self.parse_handler_stmts_until_rbrace();
        if self.peek().kind == TokenKind::RBrace {
            self.bump();
        }
        self.derived_exprs = saved_derived;
        res
    }

    fn parse_handler_stmts_until_rbrace(&mut self) -> Result<Vec<HandlerActionIr>, CompileError> {
        let mut async_bindings: HashMap<String, (String, String, ExprIr)> = HashMap::new();
        let mut actions = Vec::new();
        while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
            if self.eat_ident("try") {
                let err_slot = self.states.len();
                self.states.push(StateHookIr {
                    slot: err_slot,
                    var_name: format!("__try_err_{err_slot}"),
                    setter_name: format!("__try_err_set_{err_slot}"),
                    initial: StateValue::Null,
                    initial_expr: None,
                });
                let catch_id = self.next_event_id;
                self.next_event_id += 1;

                self.active_catch_stack
                    .push((catch_id, None, Some(err_slot)));
                let mut try_actions = self.parse_handler_block()?;
                self.active_catch_stack.pop();

                let mut catch_actions = Vec::new();
                if self.eat_ident("catch") {
                    let mut catch_var: Option<String> = None;
                    if self.peek().kind == TokenKind::LParen {
                        self.bump();
                        if let TokenKind::Ident(cv) = self.peek().kind.clone() {
                            self.bump();
                            catch_var = Some(cv);
                        }
                        let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                    }
                    let prev_binding = catch_var.as_ref().and_then(|k| {
                        self.derived_exprs
                            .insert(k.clone(), ExprIr::StateRef(err_slot))
                    });
                    catch_actions = self.parse_handler_block()?;
                    if let Some(cv) = catch_var {
                        if let Some(old) = prev_binding {
                            self.derived_exprs.insert(cv, old);
                        } else {
                            self.derived_exprs.remove(&cv);
                        }
                    }
                }
                let finally_actions = if self.eat_ident("finally") {
                    self.parse_handler_block()?
                } else {
                    Vec::new()
                };

                let catch_uses_err = Self::actions_read_slot(&catch_actions, err_slot);
                if !finally_actions.is_empty() {
                    catch_actions.extend(finally_actions.clone());
                }
                self.events.push(EventHandlerIr {
                    id: catch_id,
                    actions: catch_actions,
                });

                self.attach_try_handlers(
                    &mut try_actions,
                    catch_id,
                    err_slot,
                    catch_uses_err,
                    &finally_actions,
                );
                actions.extend(try_actions);
                continue;
            }
            self.check_unsupported_syntax()?;
            if self.peek().kind == TokenKind::Semicolon {
                self.bump();
                continue;
            }
            if self.eat_ident("throw") {
                let err_expr = self.parse_throw_expr();
                if self.peek().kind == TokenKind::Semicolon {
                    self.bump();
                }
                if let Some((catch_id, _, Some(err_slot))) = self.active_catch_stack.last().cloned()
                {
                    actions.push(HandlerActionIr::SetState {
                        slot: err_slot,
                        value: err_expr,
                    });
                    actions.push(HandlerActionIr::DispatchEvent(catch_id));
                    actions.push(HandlerActionIr::Return);
                    // Skip remaining statements in current try block after throw until `}`
                    while self.peek().kind != TokenKind::RBrace
                        && self.peek().kind != TokenKind::Eof
                    {
                        self.bump();
                    }
                    break;
                }
                continue;
            }
            if self.eat_ident("return") {
                if self.peek().kind != TokenKind::Semicolon && self.peek().kind != TokenKind::RBrace
                {
                    let _ = self.parse_expr();
                }
                if self.peek().kind == TokenKind::Semicolon {
                    self.bump();
                }
                actions.push(HandlerActionIr::Return);
                continue;
            }
            if self.eat_ident("const") || self.eat_ident("let") {
                if let TokenKind::Ident(var_name) = self.peek().kind.clone() {
                    self.bump();
                    if self.peek().kind == TokenKind::Colon {
                        self.bump();
                        while !matches!(
                            self.peek().kind,
                            TokenKind::Equal | TokenKind::Semicolon | TokenKind::Eof
                        ) {
                            self.bump();
                        }
                    }
                    if self.peek().kind == TokenKind::Equal {
                        self.bump();
                        let had_await = self.eat_ident("await");
                        if let Some(req_arg) = self.try_parse_axios_async_call() {
                            if self.peek().kind == TokenKind::Semicolon {
                                self.bump();
                            }
                            if had_await && !self.is_direct_setter_only(&var_name) {
                                let tmp_slot = self.alloc_hidden_slot(&var_name);
                                self.derived_exprs
                                    .insert(var_name, ExprIr::StateRef(tmp_slot));
                                let cont_actions = self.parse_handler_stmts_until_rbrace()?;
                                let cont_id = self.push_synthetic_event(cont_actions);
                                actions.push(HandlerActionIr::NativeAsyncToSlot {
                                    module: "fetch".into(),
                                    method: "axios".into(),
                                    arg: req_arg,
                                    target_slot: tmp_slot,
                                    resolve_event: Some(cont_id),
                                    reject_event: None,
                                });
                                break;
                            }
                            async_bindings.insert(
                                var_name,
                                ("fetch".to_string(), "axios".to_string(), req_arg),
                            );
                            continue;
                        }
                        if self.is_ident("fetch") && self.peek_n(1).kind == TokenKind::LParen {
                            let req_arg = self.parse_fetch_call_arg();
                            if self.peek().kind == TokenKind::Semicolon {
                                self.bump();
                            }
                            if self.is_chained_await_continuation(&var_name) {
                                let tmp_slot = self.alloc_hidden_slot(&var_name);
                                self.derived_exprs
                                    .insert(var_name, ExprIr::StateRef(tmp_slot));
                                let cont_actions = self.parse_handler_stmts_until_rbrace()?;
                                let cont_id = self.push_synthetic_event(cont_actions);
                                actions.push(HandlerActionIr::NativeAsyncToSlot {
                                    module: "fetch".into(),
                                    method: "response".into(),
                                    arg: req_arg,
                                    target_slot: tmp_slot,
                                    resolve_event: Some(cont_id),
                                    reject_event: None,
                                });
                                break;
                            } else {
                                async_bindings.insert(
                                    var_name,
                                    ("fetch".to_string(), "request".to_string(), req_arg),
                                );
                                continue;
                            }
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
                            if self.peek().kind == TokenKind::Semicolon {
                                self.bump();
                            }
                            if let Some((_, _, url_expr)) = async_bindings.get(&resp_var).cloned() {
                                let norm_method = if method == "text" { "text" } else { "json" };
                                if self.is_direct_setter_only(&var_name) {
                                    async_bindings.insert(
                                        var_name,
                                        ("fetch".to_string(), norm_method.to_string(), url_expr),
                                    );
                                    continue;
                                }
                                let tmp_slot = self.alloc_hidden_slot(&var_name);
                                self.derived_exprs
                                    .insert(var_name, ExprIr::StateRef(tmp_slot));
                                let cont_actions = self.parse_handler_stmts_until_rbrace()?;
                                let cont_id = self.push_synthetic_event(cont_actions);
                                actions.push(HandlerActionIr::NativeAsyncToSlot {
                                    module: "fetch".into(),
                                    method: norm_method.to_string(),
                                    arg: url_expr,
                                    target_slot: tmp_slot,
                                    resolve_event: Some(cont_id),
                                    reject_event: None,
                                });
                                break;
                            }
                        } else if matches!(&self.peek().kind, TokenKind::Ident(id) if (id == "native" || self.native_aliases.contains_key(id)) && self.peek_n(1).kind == TokenKind::Dot)
                        {
                            if let Some((m, meth, arg)) = self.parse_native_call_parts() {
                                if self.peek().kind == TokenKind::Semicolon {
                                    self.bump();
                                }
                                if had_await && !self.is_direct_setter_only(&var_name) {
                                    let tmp_slot = self.alloc_hidden_slot(&var_name);
                                    self.derived_exprs
                                        .insert(var_name, ExprIr::StateRef(tmp_slot));
                                    let cont_actions = self.parse_handler_stmts_until_rbrace()?;
                                    let cont_id = self.push_synthetic_event(cont_actions);
                                    actions.push(HandlerActionIr::NativeAsyncToSlot {
                                        module: m,
                                        method: meth,
                                        arg,
                                        target_slot: tmp_slot,
                                        resolve_event: Some(cont_id),
                                        reject_event: None,
                                    });
                                    break;
                                }
                                async_bindings.insert(var_name.clone(), (m, meth, arg));
                                continue;
                            }
                        } else if let Ok(expr) = self.parse_expr() {
                            if Self::expr_needs_slot_capture(&expr) {
                                let tmp_slot = self.alloc_hidden_slot(&var_name);
                                actions.push(HandlerActionIr::SetState {
                                    slot: tmp_slot,
                                    value: expr,
                                });
                                self.derived_exprs
                                    .insert(var_name, ExprIr::StateRef(tmp_slot));
                            } else {
                                self.derived_exprs.insert(var_name, expr);
                            }
                        }
                    }
                }
                if self.peek().kind == TokenKind::Semicolon {
                    self.bump();
                }
                continue;
            }

            if self.eat_ident("await") {
                if let Some(req_arg) = self.try_parse_axios_async_call() {
                    let sink = self.alloc_hidden_slot("__await_axios");
                    actions.push(HandlerActionIr::NativeAsyncToSlot {
                        module: "fetch".into(),
                        method: "axios".into(),
                        arg: req_arg,
                        target_slot: sink,
                        resolve_event: None,
                        reject_event: None,
                    });
                    if self.peek().kind == TokenKind::Semicolon {
                        self.bump();
                    }
                    continue;
                }
                if self.is_ident("fetch") && self.peek_n(1).kind == TokenKind::LParen {
                    let req_arg = self.parse_fetch_call_arg();
                    let sink = self.alloc_hidden_slot("__await_fetch");
                    actions.push(HandlerActionIr::NativeAsyncToSlot {
                        module: "fetch".into(),
                        method: "request".into(),
                        arg: req_arg,
                        target_slot: sink,
                        resolve_event: None,
                        reject_event: None,
                    });
                    if self.peek().kind == TokenKind::Semicolon {
                        self.bump();
                    }
                } else if let Some((m, meth, arg)) = self.parse_native_call_parts() {
                    if self.peek().kind == TokenKind::Semicolon {
                        self.bump();
                    }
                    let sink = self.alloc_hidden_slot("__await_native");
                    let cont_actions = self.parse_handler_stmts_until_rbrace()?;
                    let cont_id = if cont_actions.is_empty() {
                        None
                    } else {
                        Some(self.push_synthetic_event(cont_actions))
                    };
                    actions.push(HandlerActionIr::NativeAsyncToSlot {
                        module: m,
                        method: meth,
                        arg,
                        target_slot: sink,
                        resolve_event: cont_id,
                        reject_event: None,
                    });
                    break;
                }
                continue;
            }

            if self.eat_ident("if") {
                if let Some(if_action) = self.parse_handler_if()? {
                    actions.push(if_action);
                    continue;
                }
            }

            if let TokenKind::Ident(callee) = self.peek().kind.clone() {
                // `myRef.current = expr;`
                if let Some(rslot) = self
                    .refs
                    .iter()
                    .find(|r| r.var_name == callee)
                    .map(|r| r.slot)
                {
                    if self.peek_n(1).kind == TokenKind::Dot
                        && matches!(&self.peek_n(2).kind, TokenKind::Ident(p) if p == "current")
                        && self.peek_n(3).kind == TokenKind::Equal
                    {
                        self.bump(); // ref
                        self.bump(); // .
                        self.bump(); // current
                        self.bump(); // =
                        let val = self.parse_expr()?;
                        if self.peek().kind == TokenKind::Semicolon {
                            self.bump();
                        }
                        actions.push(HandlerActionIr::SetRef {
                            slot: rslot,
                            value: val,
                        });
                        continue;
                    }
                }
                // `items.push(item);` on state array
                if let Some(slot) = self
                    .states
                    .iter()
                    .find(|s| s.var_name == callee)
                    .map(|s| s.slot)
                {
                    if self.peek_n(1).kind == TokenKind::Dot
                        && matches!(&self.peek_n(2).kind, TokenKind::Ident(m) if m == "push")
                        && self.peek_n(3).kind == TokenKind::LParen
                    {
                        self.bump(); // arr
                        self.bump(); // .
                        self.bump(); // push
                        self.bump(); // (
                        let item = self.parse_expr()?;
                        self.expect_kind(&TokenKind::RParen)?;
                        if self.peek().kind == TokenKind::Semicolon {
                            self.bump();
                        }
                        actions.push(HandlerActionIr::PushArrayState { slot, item });
                        continue;
                    }
                }
                // `dispatch(action)` for useReducer
                if let Some(red) = self.reducers.get(&callee).cloned() {
                    if self.peek_n(1).kind == TokenKind::LParen {
                        self.bump(); // dispatch
                        self.bump(); // (
                        let act_expr = self.parse_expr()?;
                        self.expect_kind(&TokenKind::RParen)?;
                        if self.peek().kind == TokenKind::Semicolon {
                            self.bump();
                        }
                        // Substitute `state_var` -> `StateRef(slot)`, `action_var` -> `act_expr` cleanly via LocalVar + Let?
                        // We wrap into `UpdateState` with `prev_var = state_var` and substitute `action_var`:
                        let mut updated_body = red.body.clone();
                        substitute_local_var(&mut updated_body, &red.action_var, &act_expr);
                        actions.push(HandlerActionIr::UpdateState {
                            slot: red.slot,
                            prev_var: red.state_var,
                            value: updated_body,
                        });
                        continue;
                    }
                }
                // `router.push(...)` / `router.replace(...)` / `router.back()`
                if self.router_vars.contains(&callee) && self.peek_n(1).kind == TokenKind::Dot {
                    self.bump(); // router
                    self.bump(); // .
                    let method = self.expect_ident()?;
                    self.expect_kind(&TokenKind::LParen)?;
                    match method.as_str() {
                        "push" => {
                            let url = self.parse_expr()?;
                            self.expect_kind(&TokenKind::RParen)?;
                            actions.push(HandlerActionIr::NavPush(url));
                        }
                        "replace" => {
                            let url = self.parse_expr()?;
                            self.expect_kind(&TokenKind::RParen)?;
                            actions.push(HandlerActionIr::NavReplace(url));
                        }
                        "back" => {
                            self.expect_kind(&TokenKind::RParen)?;
                            actions.push(HandlerActionIr::NavBack);
                        }
                        _ => {
                            let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                        }
                    }
                    if self.peek().kind == TokenKind::Semicolon {
                        self.bump();
                    }
                    continue;
                }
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
                if let Some(form_idx) = self
                    .npm_ctx
                    .rhf_forms
                    .iter()
                    .position(|f| f.reset_var.as_deref() == Some(callee.as_str()))
                {
                    self.bump(); // reset
                    if self.peek().kind == TokenKind::LParen {
                        self.bump();
                        let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                    }
                    if self.peek().kind == TokenKind::Semicolon {
                        self.bump();
                    }
                    let form = self.npm_ctx.rhf_forms[form_idx].clone();
                    for (field, &vslot) in &form.field_slots {
                        let def_val = form.default_values.get(field).cloned().unwrap_or_default();
                        actions.push(HandlerActionIr::SetState {
                            slot: vslot,
                            value: ExprIr::Literal(StateValue::Text(def_val)),
                        });
                    }
                    for &eslot in form.error_slots.values() {
                        actions.push(HandlerActionIr::SetState {
                            slot: eslot,
                            value: ExprIr::Literal(StateValue::Text(String::new())),
                        });
                    }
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
                                        resolve_event: None,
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
                // `checkout.on("payment.failed", (response) => { ... })`
                if self.peek_n(1).kind == TokenKind::Dot
                    && matches!(&self.peek_n(2).kind, TokenKind::Ident(m) if m == "on")
                    && self.peek_n(3).kind == TokenKind::LParen
                {
                    if let Ok(target) = self.resolve_ident_or_derived(&callee) {
                        let saved_on = self.pos;
                        self.bump(); // callee
                        self.bump(); // .
                        self.bump(); // on
                        self.bump(); // (
                        if let TokenKind::StringLit(ev_name) = self.peek().kind.clone() {
                            self.bump();
                            if self.peek().kind == TokenKind::Comma {
                                self.bump();
                                if let Ok((cb_ev, param_slot)) = self.parse_inline_event_callback()
                                {
                                    let _ =
                                        self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                                    if self.peek().kind == TokenKind::Semicolon {
                                        self.bump();
                                    }
                                    actions.push(HandlerActionIr::CheckoutOn {
                                        target,
                                        event_name: ev_name,
                                        callback_event: cb_ev,
                                        param_slot,
                                    });
                                    continue;
                                }
                            }
                        }
                        self.pos = saved_on;
                    }
                }
                // Property assignment: `script.src = ...`, `script.dataset.razorpayCheckout = "true"`, `script.onload = () => ...`
                if self.peek_n(1).kind == TokenKind::Dot {
                    let saved_pa = self.pos;
                    if let Ok(target) = self.resolve_ident_or_derived(&callee) {
                        self.bump(); // callee
                        let mut path = Vec::new();
                        while self.peek().kind == TokenKind::Dot {
                            self.bump();
                            if let TokenKind::Ident(prop) = self.peek().kind.clone() {
                                self.bump();
                                path.push(prop);
                            } else {
                                break;
                            }
                        }
                        if !path.is_empty() && self.peek().kind == TokenKind::Equal {
                            self.bump(); // =
                            let val_expr = if self.looks_like_inline_callback() {
                                let (ev_id, _) = self.parse_inline_event_callback()?;
                                ExprIr::Literal(StateValue::Text(format!("__pn_ev__:{ev_id}")))
                            } else {
                                self.parse_expr()?
                            };
                            if self.peek().kind == TokenKind::Semicolon {
                                self.bump();
                            }
                            actions.push(HandlerActionIr::BrowserSetProp {
                                target,
                                path,
                                value: val_expr,
                            });
                            continue;
                        }
                    }
                    self.pos = saved_pa;
                }
            }
            let saved_h = self.pos;
            if let Ok(act_expr) = self.parse_expr() {
                if matches!(
                    act_expr,
                    ExprIr::JsModuleCall { .. }
                        | ExprIr::JsMethodCall { .. }
                        | ExprIr::JsBuiltinCall { .. }
                ) {
                    actions.push(HandlerActionIr::EvalExpr(act_expr));
                    if self.peek().kind == TokenKind::Semicolon {
                        self.bump();
                    }
                    continue;
                }
            }
            self.pos = saved_h;
            let desc = match &self.peek().kind {
                TokenKind::Ident(id) => format!("`{id}`"),
                other => format!("{other:?}"),
            };
            return Err(self.err_code(
                "PING-E1005",
                format!("Unsupported statement {desc} inside event handler"),
            ));
        }
        Ok(actions)
    }

    fn alloc_hidden_slot(&mut self, prefix: &str) -> usize {
        let slot = self.states.len();
        self.states.push(StateHookIr {
            slot,
            var_name: format!("__tmp_{prefix}_{slot}"),
            setter_name: format!("__tmp_set_{prefix}_{slot}"),
            initial: StateValue::Null,
            initial_expr: None,
        });
        slot
    }

    fn push_synthetic_event(&mut self, actions: Vec<HandlerActionIr>) -> u32 {
        let id = self.next_event_id;
        self.next_event_id += 1;
        self.events.push(EventHandlerIr { id, actions });
        id
    }

    fn expr_reads_slot(expr: &ExprIr, slot: usize) -> bool {
        match expr {
            ExprIr::StateRef(s) => *s == slot,
            ExprIr::UnaryNot(e)
            | ExprIr::InstanceofError(e)
            | ExprIr::JsonParse(e)
            | ExprIr::JsonStringify(e) => Self::expr_reads_slot(e, slot),
            ExprIr::Binary { left, right, .. } => {
                Self::expr_reads_slot(left, slot) || Self::expr_reads_slot(right, slot)
            }
            ExprIr::Ternary {
                cond,
                then_expr,
                else_expr,
            } => {
                Self::expr_reads_slot(cond, slot)
                    || Self::expr_reads_slot(then_expr, slot)
                    || Self::expr_reads_slot(else_expr, slot)
            }
            ExprIr::PropAccess { target, .. } => Self::expr_reads_slot(target, slot),
            ExprIr::JsMethodCall { target, args, .. } => {
                Self::expr_reads_slot(target, slot)
                    || args.iter().any(|a| Self::expr_reads_slot(a, slot))
            }
            ExprIr::JsModuleCall { args, .. } => {
                args.iter().any(|a| Self::expr_reads_slot(a, slot))
            }
            ExprIr::Template(segs) => segs.iter().any(|s| match s {
                TextSegmentIr::Expr(e) => Self::expr_reads_slot(e, slot),
                _ => false,
            }),
            ExprIr::ObjectLit(props) => props.iter().any(|p| match p {
                ObjectEntryIr::Prop(_, v) | ObjectEntryIr::Spread(v) => {
                    Self::expr_reads_slot(v, slot)
                }
            }),
            ExprIr::ArrayLit(items) => items.iter().any(|i| match i {
                ArrayItemIr::Value(e) | ArrayItemIr::Spread(e) => Self::expr_reads_slot(e, slot),
            }),
            _ => false,
        }
    }

    fn actions_read_slot(actions: &[HandlerActionIr], slot: usize) -> bool {
        actions.iter().any(|a| match a {
            HandlerActionIr::SetState { value, .. }
            | HandlerActionIr::SetRef { value, .. }
            | HandlerActionIr::StorSet { value, .. } => Self::expr_reads_slot(value, slot),
            HandlerActionIr::If {
                cond,
                then_actions,
                else_actions,
            } => {
                Self::expr_reads_slot(cond, slot)
                    || Self::actions_read_slot(then_actions, slot)
                    || Self::actions_read_slot(else_actions, slot)
            }
            _ => false,
        })
    }

    fn make_reject_bridge(
        next_event_id: &mut u32,
        extra_events: &mut Vec<EventHandlerIr>,
        catch_id: u32,
        err_slot: usize,
        src_slot: usize,
        catch_uses_err: bool,
    ) -> u32 {
        if !catch_uses_err || src_slot == err_slot {
            return catch_id;
        }
        let bridge_id = *next_event_id;
        *next_event_id += 1;
        extra_events.push(EventHandlerIr {
            id: bridge_id,
            actions: vec![
                HandlerActionIr::SetState {
                    slot: err_slot,
                    value: ExprIr::StateRef(src_slot),
                },
                HandlerActionIr::DispatchEvent(catch_id),
            ],
        });
        bridge_id
    }

    fn attach_try_handlers(
        &mut self,
        actions: &mut Vec<HandlerActionIr>,
        catch_id: u32,
        err_slot: usize,
        catch_uses_err: bool,
        finally_actions: &[HandlerActionIr],
    ) {
        let mut had_async_chain = false;
        let mut extra_events = Vec::new();
        for act in actions.iter_mut() {
            if let HandlerActionIr::NativeAsyncToSlot {
                resolve_event,
                reject_event,
                target_slot,
                ..
            } = act
            {
                if reject_event.is_none() {
                    *reject_event = Some(Self::make_reject_bridge(
                        &mut self.next_event_id,
                        &mut extra_events,
                        catch_id,
                        err_slot,
                        *target_slot,
                        catch_uses_err,
                    ));
                }
                if let Some(res_id) = *resolve_event {
                    had_async_chain = true;
                    if let Some(ev) = self.events.iter_mut().find(|e| e.id == res_id) {
                        for sub in &mut ev.actions {
                            if let HandlerActionIr::NativeAsyncToSlot {
                                reject_event: sub_rej,
                                target_slot: sub_slot,
                                ..
                            } = sub
                            {
                                if sub_rej.is_none() {
                                    *sub_rej = Some(Self::make_reject_bridge(
                                        &mut self.next_event_id,
                                        &mut extra_events,
                                        catch_id,
                                        err_slot,
                                        *sub_slot,
                                        catch_uses_err,
                                    ));
                                }
                            }
                        }
                        if !finally_actions.is_empty() {
                            ev.actions.extend(finally_actions.iter().cloned());
                        }
                    }
                }
            } else if let HandlerActionIr::If {
                then_actions,
                else_actions,
                ..
            } = act
            {
                self.attach_try_handlers(
                    then_actions,
                    catch_id,
                    err_slot,
                    catch_uses_err,
                    finally_actions,
                );
                self.attach_try_handlers(
                    else_actions,
                    catch_id,
                    err_slot,
                    catch_uses_err,
                    finally_actions,
                );
            }
        }
        self.events.extend(extra_events);
        if !had_async_chain && !finally_actions.is_empty() {
            actions.extend(finally_actions.iter().cloned());
        }
    }

    fn is_direct_setter_only(&self, var_name: &str) -> bool {
        // Matches `setSomeState(var_name)` as next statement followed by `}` (keeping single-slot AOT test output clean)
        if let TokenKind::Ident(callee) = &self.peek().kind {
            if self.states.iter().any(|s| s.setter_name == *callee)
                && self.peek_n(1).kind == TokenKind::LParen
                && matches!(&self.peek_n(2).kind, TokenKind::Ident(v) if v == var_name)
                && self.peek_n(3).kind == TokenKind::RParen
            {
                let after = if self.peek_n(4).kind == TokenKind::Semicolon {
                    5
                } else {
                    4
                };
                return self.peek_n(after).kind == TokenKind::RBrace;
            }
        }
        false
    }

    fn is_chained_await_continuation(&self, resp_var: &str) -> bool {
        // If next statement is NOT `const data = await resp_var.json()` (which keeps legacy single-slot path),
        // we chain via continuation!
        let next_is_resp_method = (self.is_ident("const") || self.is_ident("let"))
            && matches!(&self.peek_n(1).kind, TokenKind::Ident(_))
            && self.peek_n(2).kind == TokenKind::Equal
            && matches!(&self.peek_n(3).kind, TokenKind::Ident(k) if k == "await")
            && matches!(&self.peek_n(4).kind, TokenKind::Ident(v) if v == resp_var)
            && self.peek_n(5).kind == TokenKind::Dot;
        !next_is_resp_method && self.peek().kind != TokenKind::RBrace
    }

    fn resolve_ident_or_derived(&self, id: &str) -> Result<ExprIr, CompileError> {
        self.resolve_ident_expr(id)
    }

    fn expr_needs_slot_capture(expr: &ExprIr) -> bool {
        matches!(
            expr,
            ExprIr::JsMethodCall { .. }
                | ExprIr::JsModuleCall { .. }
                | ExprIr::JsBuiltinCall { .. }
                | ExprIr::RazorpayNew { .. }
                | ExprIr::NativeCall { .. }
                | ExprIr::ObjectLit(_)
                | ExprIr::ArrayLit(_)
                | ExprIr::Ternary { .. }
                | ExprIr::JsonParse(_)
        )
    }

    fn looks_like_inline_callback(&self) -> bool {
        let mut idx = 0usize;
        if matches!(&self.peek_n(idx).kind, TokenKind::Ident(k) if k == "async") {
            idx += 1;
        }
        if matches!(&self.peek_n(idx).kind, TokenKind::Ident(_))
            && self.peek_n(idx + 1).kind == TokenKind::Arrow
        {
            return true;
        }
        if self.peek_n(idx).kind == TokenKind::LParen {
            let mut depth = 1isize;
            idx += 1;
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

    fn parse_inline_event_callback(&mut self) -> Result<(u32, Option<usize>), CompileError> {
        let _ = self.eat_ident("async");
        let (params, _) = self.parse_lambda_params()?;
        self.expect_kind(&TokenKind::Arrow)?;

        let param_name = params.into_iter().next();
        let mut param_slot = None;
        let mut prev_binding = None;
        if let Some(ref p) = param_name {
            let slot = self.alloc_hidden_slot(p);
            prev_binding = self.derived_exprs.insert(p.clone(), ExprIr::StateRef(slot));
            param_slot = Some(slot);
        }

        let actions = if self.peek().kind == TokenKind::LBrace {
            self.parse_handler_block()?
        } else {
            self.parse_single_stmt_as_block()?
        };

        if let Some(p) = param_name {
            if let Some(old) = prev_binding {
                self.derived_exprs.insert(p, old);
            } else {
                self.derived_exprs.remove(&p);
            }
        }

        let ev_id = self.push_synthetic_event(actions);
        Ok((ev_id, param_slot))
    }

    fn parse_razorpay_new(&mut self) -> Result<ExprIr, CompileError> {
        self.expect_kind(&TokenKind::LParen)?;
        self.expect_kind(&TokenKind::LBrace)?;
        let mut clean_entries = Vec::new();
        let mut handler_event: Option<(u32, Option<usize>)> = None;
        let mut ondismiss_event: Option<u32> = None;

        while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
            if self.peek().kind == TokenKind::Comma {
                self.bump();
                continue;
            }
            if self.peek().kind == TokenKind::DotDotDot {
                self.bump();
                clean_entries.push(ObjectEntryIr::Spread(self.parse_expr()?));
                continue;
            }
            let key = match self.bump().kind {
                TokenKind::Ident(k) | TokenKind::StringLit(k) => k,
                _ => return Err(self.err("Expected Razorpay options property name")),
            };
            if self.peek().kind == TokenKind::Colon {
                self.bump();
                if key == "handler" && self.looks_like_inline_callback() {
                    handler_event = Some(self.parse_inline_event_callback()?);
                } else if key == "modal" && self.peek().kind == TokenKind::LBrace {
                    self.bump(); // {
                    let mut modal_entries = Vec::new();
                    while self.peek().kind != TokenKind::RBrace
                        && self.peek().kind != TokenKind::Eof
                    {
                        if self.peek().kind == TokenKind::Comma {
                            self.bump();
                            continue;
                        }
                        let mkey = match self.bump().kind {
                            TokenKind::Ident(k) | TokenKind::StringLit(k) => k,
                            _ => break,
                        };
                        if self.peek().kind == TokenKind::Colon {
                            self.bump();
                            if mkey == "ondismiss" && self.looks_like_inline_callback() {
                                let (ev_id, _) = self.parse_inline_event_callback()?;
                                ondismiss_event = Some(ev_id);
                            } else {
                                let mv = self.parse_expr()?;
                                modal_entries.push(ObjectEntryIr::Prop(mkey, mv));
                            }
                        } else {
                            let mv = self.resolve_ident_expr(&mkey)?;
                            modal_entries.push(ObjectEntryIr::Prop(mkey, mv));
                        }
                    }
                    self.expect_kind(&TokenKind::RBrace)?;
                    clean_entries.push(ObjectEntryIr::Prop(
                        "modal".into(),
                        ExprIr::ObjectLit(modal_entries),
                    ));
                } else {
                    let val = self.parse_expr()?;
                    clean_entries.push(ObjectEntryIr::Prop(key, val));
                }
            } else {
                let val = self.resolve_ident_expr(&key)?;
                clean_entries.push(ObjectEntryIr::Prop(key, val));
            }
        }
        self.expect_kind(&TokenKind::RBrace)?;
        self.expect_kind(&TokenKind::RParen)?;
        Ok(ExprIr::RazorpayNew {
            options: Box::new(ExprIr::ObjectLit(clean_entries)),
            handler_event,
            ondismiss_event,
        })
    }

    fn parse_fetch_call_arg(&mut self) -> ExprIr {
        self.bump(); // fetch
        self.bump(); // (
        let url_expr = self
            .parse_expr()
            .unwrap_or_else(|_| ExprIr::Literal(StateValue::Text(String::new())));
        let mut req_expr = url_expr.clone();
        if self.peek().kind == TokenKind::Comma {
            self.bump(); // ,
            if let Ok(ExprIr::ObjectLit(mut entries)) = self.parse_expr() {
                entries.push(ObjectEntryIr::Prop("url".into(), url_expr));
                req_expr = ExprIr::JsonStringify(Box::new(ExprIr::ObjectLit(entries)));
            }
        }
        while self.peek().kind != TokenKind::RParen && self.peek().kind != TokenKind::Eof {
            if self.peek().kind == TokenKind::LBrace {
                self.bump();
                let _ = self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace);
            } else {
                self.bump();
            }
        }
        if self.peek().kind == TokenKind::RParen {
            self.bump();
        }
        req_expr
    }

    fn parse_throw_expr(&mut self) -> ExprIr {
        if self.eat_ident("new") && self.eat_ident("Error") && self.peek().kind == TokenKind::LParen
        {
            self.bump();
            let msg = if self.peek().kind == TokenKind::RParen {
                ExprIr::Literal(StateValue::Text("Error".into()))
            } else {
                self.parse_expr()
                    .unwrap_or_else(|_| ExprIr::Literal(StateValue::Text("Error".into())))
            };
            let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
            ExprIr::ObjectLit(vec![
                ObjectEntryIr::Prop(
                    "__type".into(),
                    ExprIr::Literal(StateValue::Text("Error".into())),
                ),
                ObjectEntryIr::Prop("message".into(), msg),
            ])
        } else {
            self.parse_expr()
                .unwrap_or_else(|_| ExprIr::Literal(StateValue::Text("Error".into())))
        }
    }

    fn parse_handler_if(&mut self) -> Result<Option<HandlerActionIr>, CompileError> {
        self.expect_kind(&TokenKind::LParen)?;
        let cond = self.parse_expr()?;
        self.expect_kind(&TokenKind::RParen)?;
        let then_actions = if self.peek().kind == TokenKind::LBrace {
            self.parse_handler_block()?
        } else {
            self.parse_single_stmt_as_block()?
        };
        let else_actions = if self.eat_ident("else") {
            if self.eat_ident("if") {
                self.parse_handler_if()?.into_iter().collect()
            } else if self.peek().kind == TokenKind::LBrace {
                self.parse_handler_block()?
            } else {
                self.parse_single_stmt_as_block()?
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
        } else if let Ok(first_expr) = self.parse_expr() {
            if self.peek().kind == TokenKind::Comma {
                let mut arg_exprs = vec![first_expr];
                while self.peek().kind == TokenKind::Comma {
                    self.bump(); // ,
                    if let Ok(next_expr) = self.parse_expr() {
                        arg_exprs.push(next_expr);
                    } else {
                        break;
                    }
                }
                while self.peek().kind != TokenKind::RParen && self.peek().kind != TokenKind::Eof {
                    self.bump();
                }
                let mut entries = Vec::new();
                if let Some(first) = arg_exprs.first() {
                    entries.push(ObjectEntryIr::Prop("key".into(), first.clone()));
                }
                if let Some(second) = arg_exprs.get(1) {
                    entries.push(ObjectEntryIr::Prop("value".into(), second.clone()));
                }
                if let Some(third) = arg_exprs.get(2) {
                    entries.push(ObjectEntryIr::Prop("extra".into(), third.clone()));
                }
                let array_items = arg_exprs.into_iter().map(ArrayItemIr::Value).collect();
                entries.push(ObjectEntryIr::Prop(
                    "args".into(),
                    ExprIr::ArrayLit(array_items),
                ));
                ExprIr::JsonStringify(Box::new(ExprIr::ObjectLit(entries)))
            } else {
                while self.peek().kind != TokenKind::RParen && self.peek().kind != TokenKind::Eof {
                    self.bump();
                }
                first_expr
            }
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
        if let TokenKind::Ident(hs_name) = self.peek().kind.clone() {
            if self
                .npm_ctx
                .rhf_forms
                .iter()
                .any(|f| f.handle_submit_var.as_deref() == Some(hs_name.as_str()))
                && self.peek_n(1).kind == TokenKind::LParen
            {
                self.bump(); // handleSubmit
                self.bump(); // (
                let on_valid_actions = if let TokenKind::Ident(cb) = self.peek().kind.clone() {
                    self.bump();
                    self.local_handlers.get(&cb).cloned().unwrap_or_default()
                } else {
                    self.parse_lambda_params().ok();
                    if self.peek().kind == TokenKind::Arrow {
                        self.bump();
                        if self.peek().kind == TokenKind::LBrace {
                            self.parse_handler_block().unwrap_or_default()
                        } else {
                            Vec::new()
                        }
                    } else {
                        Vec::new()
                    }
                };
                let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                let actions = self.build_rhf_submit_actions(on_valid_actions.clone());
                let id = self.next_event_id;
                self.next_event_id += 1;
                self.rhf_pending_submits.insert(id, on_valid_actions);
                self.events.push(EventHandlerIr { id, actions });
                return Ok(id);
            }
        }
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
        } else if matches!(&self.peek().kind, TokenKind::Ident(id) if self.router_vars.contains(id))
            && self.peek_n(1).kind == TokenKind::Dot
        {
            self.bump();
            self.bump();
            let method = self.expect_ident()?;
            self.expect_kind(&TokenKind::LParen)?;
            match method.as_str() {
                "push" => {
                    let url = self.parse_expr()?;
                    self.expect_kind(&TokenKind::RParen)?;
                    actions.push(HandlerActionIr::NavPush(url));
                }
                "replace" => {
                    let url = self.parse_expr()?;
                    self.expect_kind(&TokenKind::RParen)?;
                    actions.push(HandlerActionIr::NavReplace(url));
                }
                "back" => {
                    self.expect_kind(&TokenKind::RParen)?;
                    actions.push(HandlerActionIr::NavBack);
                }
                _ => {
                    let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                }
            }
        } else if matches!(&self.peek().kind, TokenKind::Ident(id) if self.reducers.contains_key(id))
            && self.peek_n(1).kind == TokenKind::LParen
        {
            let TokenKind::Ident(callee) = self.bump().kind else {
                unreachable!();
            };
            let red = self.reducers[&callee].clone();
            self.bump();
            let act_expr = self.parse_expr()?;
            self.expect_kind(&TokenKind::RParen)?;
            let mut body = red.body;
            substitute_local_var(&mut body, &red.action_var, &act_expr);
            actions.push(HandlerActionIr::UpdateState {
                slot: red.slot,
                prev_var: red.state_var,
                value: body,
            });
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
            let saved_act = self.pos;
            if let Ok(act) = self.parse_setter_call() {
                actions.push(act);
            } else {
                self.pos = saved_act;
                let expr = self.parse_expr()?;
                actions.push(HandlerActionIr::EvalExpr(expr));
            }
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
        // Check for functional update `setState(prev => ...)` or `setState((prev) => ...)`
        let is_func_updater = (matches!(&self.peek().kind, TokenKind::Ident(_))
            && self.peek_n(1).kind == TokenKind::Arrow)
            || (self.peek().kind == TokenKind::LParen
                && matches!(&self.peek_n(1).kind, TokenKind::Ident(_))
                && self.peek_n(2).kind == TokenKind::RParen
                && self.peek_n(3).kind == TokenKind::Arrow);
        if is_func_updater {
            let (params, _) = self.parse_lambda_params()?;
            let prev_var = params.into_iter().next().unwrap_or_else(|| "prev".into());
            self.expect_kind(&TokenKind::Arrow)?;
            self.local_vars.insert(prev_var.clone());
            let value = if self.peek().kind == TokenKind::LParen
                && self.peek_n(1).kind == TokenKind::LBrace
            {
                self.bump();
                let obj = self.parse_expr()?;
                self.expect_kind(&TokenKind::RParen)?;
                obj
            } else {
                self.parse_expr()?
            };
            self.local_vars.remove(&prev_var);
            self.expect_kind(&TokenKind::RParen)?;
            return Ok(HandlerActionIr::UpdateState {
                slot,
                prev_var,
                value,
            });
        }
        let value = self.parse_expr()?;
        self.expect_kind(&TokenKind::RParen)?;
        Ok(HandlerActionIr::SetState { slot, value })
    }

    fn parse_expr(&mut self) -> Result<ExprIr, CompileError> {
        if self.parse_depth >= 28 {
            return Err(self.err_code(
                "PING-E1008",
                "TSX expression nesting depth limit exceeded (max 28)",
            ));
        }
        self.parse_depth += 1;
        let res = self.parse_ternary().inspect(|_expr| {
            if self.is_ident("as") {
                self.bump();
                self.try_skip_ts_type();
            }
        });
        self.parse_depth -= 1;
        res
    }

    fn try_skip_ts_type(&mut self) {
        if self.peek().kind == TokenKind::LBrace {
            let _ = self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace);
            return;
        }
        if matches!(self.peek().kind, TokenKind::Ident(_)) {
            self.bump();
            while self.peek().kind == TokenKind::Dot {
                self.bump();
                if matches!(self.peek().kind, TokenKind::Ident(_)) {
                    self.bump();
                }
            }
            if self.peek().kind == TokenKind::LAngle {
                let mut depth = 0usize;
                while self.peek().kind != TokenKind::Eof {
                    if self.peek().kind == TokenKind::LAngle {
                        depth += 1;
                        self.bump();
                    } else if self.peek().kind == TokenKind::RAngle {
                        depth = depth.saturating_sub(1);
                        self.bump();
                        if depth == 0 {
                            break;
                        }
                    } else {
                        self.bump();
                    }
                }
            }
            while self.peek().kind == TokenKind::LBracket {
                let _ = self.skip_balanced(TokenKind::LBracket, TokenKind::RBracket);
            }
        }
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
        while matches!(
            self.peek().kind,
            TokenKind::OrOr | TokenKind::QuestionQuestion
        ) {
            let op = self.bump().kind;
            let right = self.parse_and()?;
            left = if op == TokenKind::QuestionQuestion {
                ExprIr::Nullish {
                    left: Box::new(left),
                    right: Box::new(right),
                }
            } else {
                ExprIr::Binary {
                    op: BinOp::Or,
                    left: Box::new(left),
                    right: Box::new(right),
                }
            };
        }
        Ok(left)
    }

    fn parse_jsx_or(&mut self) -> Result<ExprIr, CompileError> {
        let mut left = self.parse_jsx_and()?;
        while matches!(
            self.peek().kind,
            TokenKind::OrOr | TokenKind::QuestionQuestion
        ) {
            let op = self.bump().kind;
            let right = self.parse_jsx_and()?;
            left = if op == TokenKind::QuestionQuestion {
                ExprIr::Nullish {
                    left: Box::new(left),
                    right: Box::new(right),
                }
            } else {
                ExprIr::Binary {
                    op: BinOp::Or,
                    left: Box::new(left),
                    right: Box::new(right),
                }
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
            if self.eat_ident("instanceof") {
                let ctor = self.expect_ident()?;
                if ctor == "Error" {
                    left = ExprIr::InstanceofError(Box::new(left));
                } else {
                    left = ExprIr::Literal(StateValue::Bool(false));
                }
                continue;
            }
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
        let base = self.parse_primary_atom()?;
        self.parse_postfix(base)
    }

    fn parse_primary_atom(&mut self) -> Result<ExprIr, CompileError> {
        let tok = self.peek().clone();
        match self.bump().kind {
            TokenKind::Number(n, is_float) => Ok(ExprIr::Literal(if is_float {
                StateValue::Float(n)
            } else {
                StateValue::Int(n as i64)
            })),
            TokenKind::StringLit(s) => {
                if tok.end <= self.src.len()
                    && self.src[tok.start..tok.end].starts_with('`')
                    && self.src[tok.start..tok.end].contains("${")
                {
                    if let Some(segs) = self.parse_template_segments(&self.src[tok.start..tok.end])
                    {
                        return Ok(ExprIr::Template(segs));
                    }
                }
                Ok(ExprIr::Literal(StateValue::Text(s)))
            }
            TokenKind::LBracket => {
                let mut items = Vec::new();
                while self.peek().kind != TokenKind::RBracket && self.peek().kind != TokenKind::Eof
                {
                    if self.peek().kind == TokenKind::Comma {
                        self.bump();
                        continue;
                    }
                    if self.peek().kind == TokenKind::DotDotDot {
                        self.bump();
                        items.push(ArrayItemIr::Spread(self.parse_expr()?));
                    } else {
                        items.push(ArrayItemIr::Value(self.parse_expr()?));
                    }
                }
                self.expect_kind(&TokenKind::RBracket)?;
                Ok(ExprIr::ArrayLit(items))
            }
            TokenKind::LBrace => {
                let mut entries = Vec::new();
                while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
                    if self.peek().kind == TokenKind::Comma {
                        self.bump();
                        continue;
                    }
                    if self.peek().kind == TokenKind::DotDotDot {
                        self.bump();
                        entries.push(ObjectEntryIr::Spread(self.parse_expr()?));
                        continue;
                    }
                    let key = match self.bump().kind {
                        TokenKind::Ident(k) | TokenKind::StringLit(k) => k,
                        _ => return Err(self.err("Expected object literal property name")),
                    };
                    if self.peek().kind == TokenKind::Colon {
                        self.bump();
                        let val = self.parse_expr()?;
                        entries.push(ObjectEntryIr::Prop(key, val));
                    } else {
                        let resolved = self.resolve_ident_expr(&key)?;
                        entries.push(ObjectEntryIr::Prop(key, resolved));
                    }
                }
                self.expect_kind(&TokenKind::RBrace)?;
                Ok(ExprIr::ObjectLit(entries))
            }
            TokenKind::Ident(id) if id == "true" => Ok(ExprIr::Literal(StateValue::Bool(true))),
            TokenKind::Ident(id) if id == "false" => Ok(ExprIr::Literal(StateValue::Bool(false))),
            TokenKind::Ident(id) if id == "null" || id == "undefined" => {
                Ok(ExprIr::Literal(StateValue::Null))
            }
            TokenKind::Ident(id) if id == "await" => self.parse_primary_atom(),
            TokenKind::Ident(id) if id == "typeof" => {
                let inner = self.parse_primary()?;
                Ok(ExprIr::UnaryTypeof(Box::new(inner)))
            }
            TokenKind::Ident(id) => {
                if id == "eval" && self.peek().kind == TokenKind::LParen {
                    return Err(self.err_code(
                        "PING-E1301",
                        "Unsupported dynamic JavaScript: `eval()` cannot execute in zero-JS Native AOT",
                    ));
                }
                if matches!(
                    id.as_str(),
                    "String"
                        | "Number"
                        | "Boolean"
                        | "queueMicrotask"
                        | "setTimeout"
                        | "clearTimeout"
                ) && self.peek().kind == TokenKind::LParen
                {
                    self.bump(); // (
                    let mut args = Vec::new();
                    while self.peek().kind != TokenKind::RParen
                        && self.peek().kind != TokenKind::Eof
                    {
                        args.push(self.parse_expr()?);
                        if self.peek().kind == TokenKind::Comma {
                            self.bump();
                        } else {
                            break;
                        }
                    }
                    self.expect_kind(&TokenKind::RParen)?;
                    return Ok(ExprIr::JsBuiltinCall { name: id, args });
                }
                if id == "Array"
                    && self.peek().kind == TokenKind::Dot
                    && matches!(&self.peek_n(1).kind, TokenKind::Ident(m) if m == "isArray")
                    && self.peek_n(2).kind == TokenKind::LParen
                {
                    self.bump(); // .
                    self.bump(); // isArray
                    self.bump(); // (
                    let arg = self.parse_expr()?;
                    self.expect_kind(&TokenKind::RParen)?;
                    return Ok(ExprIr::JsBuiltinCall {
                        name: "Array.isArray".into(),
                        args: vec![arg],
                    });
                }
                if ((id == "Date"
                    && self.peek().kind == TokenKind::Dot
                    && matches!(&self.peek_n(1).kind, TokenKind::Ident(m) if matches!(m.as_str(), "now" | "parse" | "UTC")))
                    || (id == "Math"
                        && self.peek().kind == TokenKind::Dot
                        && matches!(&self.peek_n(1).kind, TokenKind::Ident(_)))
                    || (id == "Promise"
                        && self.peek().kind == TokenKind::Dot
                        && matches!(&self.peek_n(1).kind, TokenKind::Ident(m) if matches!(m.as_str(), "resolve" | "reject" | "all" | "race" | "allSettled")))
                    || (id == "Object"
                        && self.peek().kind == TokenKind::Dot
                        && matches!(&self.peek_n(1).kind, TokenKind::Ident(m) if matches!(m.as_str(), "keys" | "values" | "entries" | "assign" | "hasOwn" | "freeze" | "getPrototypeOf" | "fromEntries"))))
                    && self.peek_n(2).kind == TokenKind::LParen
                {
                    self.bump(); // .
                    let method = self.expect_ident()?;
                    self.bump(); // (
                    let mut args = Vec::new();
                    while self.peek().kind != TokenKind::RParen
                        && self.peek().kind != TokenKind::Eof
                    {
                        args.push(self.parse_expr()?);
                        if self.peek().kind == TokenKind::Comma {
                            self.bump();
                        } else {
                            break;
                        }
                    }
                    self.expect_kind(&TokenKind::RParen)?;
                    return Ok(ExprIr::JsBuiltinCall {
                        name: format!("{id}.{method}"),
                        args,
                    });
                }
                if id == "new" {
                    if self.is_ident("window")
                        && self.peek_n(1).kind == TokenKind::Dot
                        && matches!(&self.peek_n(2).kind, TokenKind::Ident(c) if c == "Razorpay")
                        && self.peek_n(3).kind == TokenKind::LParen
                    {
                        self.bump(); // window
                        self.bump(); // .
                        self.bump(); // Razorpay
                        return self.parse_razorpay_new();
                    }
                    if let TokenKind::Ident(ctor) = self.peek().kind.clone() {
                        if ctor == "Razorpay" && self.peek_n(1).kind == TokenKind::LParen {
                            self.bump(); // Razorpay
                            return self.parse_razorpay_new();
                        }
                        if ctor == "Function" {
                            return Err(self.err_code(
                                "PING-E1301",
                                "Unsupported dynamic JavaScript: `new Function()` cannot execute in zero-JS Native AOT",
                            ));
                        }
                        if ctor == "Proxy" {
                            return Err(self.err_code(
                                "PING-E1302",
                                "Unsupported dynamic JavaScript: `Proxy` runtime reflection is unsupported in Native AOT",
                            ));
                        }
                        if (ctor == "Date" || ctor == "Promise")
                            && self.peek_n(1).kind == TokenKind::LParen
                        {
                            self.bump(); // Date | Promise
                            self.bump(); // (
                            let mut args = Vec::new();
                            while self.peek().kind != TokenKind::RParen
                                && self.peek().kind != TokenKind::Eof
                            {
                                args.push(self.parse_expr()?);
                                if self.peek().kind == TokenKind::Comma {
                                    self.bump();
                                } else {
                                    break;
                                }
                            }
                            self.expect_kind(&TokenKind::RParen)?;
                            return Ok(ExprIr::JsBuiltinCall {
                                name: format!("{ctor}.new"),
                                args,
                            });
                        }
                        if (ctor == "Map" || ctor == "Set")
                            && self.peek_n(1).kind == TokenKind::LParen
                        {
                            self.bump();
                            self.bump();
                            let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                            let mut obj = BTreeMap::new();
                            obj.insert("__type".into(), StateValue::Text(ctor.clone()));
                            if ctor == "Map" {
                                obj.insert("__map".into(), StateValue::Object(BTreeMap::new()));
                            } else {
                                obj.insert("__items".into(), StateValue::Array(Vec::new()));
                            }
                            return Ok(ExprIr::Literal(StateValue::Object(obj)));
                        }
                        if let Some(&fn_id) = self.js_fn_vars.get(&ctor) {
                            let mut has_gen = false;
                            let save_c = self.pos;
                            self.bump(); // ctor
                            self.skip_generic_angle_brackets(&mut has_gen);
                            if self.peek().kind == TokenKind::LParen {
                                self.bump(); // (
                                let mut args = Vec::new();
                                while self.peek().kind != TokenKind::RParen
                                    && self.peek().kind != TokenKind::Eof
                                {
                                    args.push(self.parse_expr()?);
                                    if self.peek().kind == TokenKind::Comma {
                                        self.bump();
                                    } else {
                                        break;
                                    }
                                }
                                self.expect_kind(&TokenKind::RParen)?;
                                return Ok(ExprIr::JsModuleCall { fn_id, args });
                            }
                            self.pos = save_c;
                        }
                        if ctor == "URL" && self.peek_n(1).kind == TokenKind::LParen {
                            self.bump(); // URL
                            self.bump(); // (
                            let url_expr = Box::new(self.parse_expr()?);
                            let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                            if self.peek().kind == TokenKind::Dot {
                                self.bump();
                                let prop = self.expect_ident()?;
                                if prop == "searchParams"
                                    && self.peek().kind == TokenKind::Dot
                                    && matches!(&self.peek_n(1).kind, TokenKind::Ident(m) if m == "get")
                                {
                                    self.bump(); // .
                                    self.bump(); // get
                                    self.expect_kind(&TokenKind::LParen)?;
                                    let qk = match self.bump().kind {
                                        TokenKind::StringLit(s) => Some(s),
                                        _ => None,
                                    };
                                    let _ =
                                        self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                                    return Ok(ExprIr::UrlProp {
                                        url: url_expr,
                                        prop,
                                        query_key: qk,
                                    });
                                }
                                return Ok(ExprIr::UrlProp {
                                    url: url_expr,
                                    prop,
                                    query_key: None,
                                });
                            }
                            return Ok(ExprIr::UrlProp {
                                url: url_expr,
                                prop: "href".into(),
                                query_key: None,
                            });
                        }
                    }
                }
                if let Some(npm_expr) = self.try_parse_npm_expr(&id)? {
                    return Ok(npm_expr);
                }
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
                    if id == "JSON"
                        && matches!(&self.peek_n(1).kind, TokenKind::Ident(m) if m == "parse" || m == "stringify")
                    {
                        self.bump(); // .
                        let method = self.expect_ident()?;
                        self.expect_kind(&TokenKind::LParen)?;
                        let inner = Box::new(self.parse_expr()?);
                        self.expect_kind(&TokenKind::RParen)?;
                        return Ok(if method == "parse" {
                            ExprIr::JsonParse(inner)
                        } else {
                            ExprIr::JsonStringify(inner)
                        });
                    }
                    if id == "os" {
                        self.bump();
                        let prop = self.expect_ident()?;
                        return Ok(ExprIr::OsProp(prop));
                    }
                    if self.params_vars.contains(&id) {
                        self.bump();
                        let prop = self.expect_ident()?;
                        return Ok(ExprIr::RouterProp(RouterPropKind::Param(prop)));
                    }
                    if self.search_params_vars.contains(&id)
                        && matches!(&self.peek_n(1).kind, TokenKind::Ident(m) if m == "get")
                    {
                        self.bump();
                        self.bump();
                        self.expect_kind(&TokenKind::LParen)?;
                        let key = match self.bump().kind {
                            TokenKind::StringLit(s) => s,
                            _ => String::new(),
                        };
                        self.expect_kind(&TokenKind::RParen)?;
                        return Ok(ExprIr::RouterProp(RouterPropKind::SearchParam(key)));
                    }
                    if self.router_vars.contains(&id) {
                        self.bump();
                        let prop = self.expect_ident()?;
                        return Ok(match prop.as_str() {
                            "canGoBack" => ExprIr::RouterProp(RouterPropKind::CanGoBack),
                            _ => ExprIr::RouterProp(RouterPropKind::Pathname),
                        });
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
                        if let TokenKind::Ident(prop) = &self.peek_n(1).kind {
                            if let Some(val) = fields.get(prop) {
                                self.bump();
                                self.bump();
                                return Ok(ExprIr::Literal(val.clone()));
                            }
                        }
                    }
                    if let Some(fields) = self.object_props.get(&id).cloned() {
                        if let TokenKind::Ident(prop) = &self.peek_n(1).kind {
                            if let Some(expr) = fields.get(prop) {
                                self.bump();
                                self.bump();
                                return Ok(expr.clone());
                            }
                        }
                    }
                    if let Some(slot) = self.references_handler_or_arrow(&id) {
                        return Ok(slot);
                    }
                }
                if self.peek().kind == TokenKind::Arrow {
                    let save_arrow_start = self.pos - 1;
                    let start_byte = tok.start;
                    self.bump(); // =>
                    self.skip_inline_arrow_body();
                    let end_byte = self.tokens[self.pos.saturating_sub(1)].end;
                    if let Some(src_slice) = self.src.get(start_byte..end_byte) {
                        let touches_react_setter = self.states.iter().any(|st| {
                            !st.setter_name.is_empty() && src_slice.contains(&st.setter_name)
                        });
                        if touches_react_setter {
                            let end_after = self.pos;
                            self.pos = save_arrow_start;
                            if let Ok((ev_id, param_slot)) = self.parse_inline_event_callback() {
                                let tag = match param_slot {
                                    Some(slot) => format!("__pn_ev__:{ev_id}:{slot}"),
                                    None => format!("__pn_ev__:{ev_id}"),
                                };
                                return Ok(ExprIr::Literal(StateValue::Text(tag)));
                            }
                            self.pos = end_after;
                        }
                        if let Some(fid) = self.compile_inline_lambda_src(src_slice) {
                            return Ok(ExprIr::Literal(StateValue::Text(format!(
                                "__ping_fn__:{fid}"
                            ))));
                        }
                    }
                    return Ok(ExprIr::Literal(StateValue::Text(
                        "__pn_builtin:arrow".into(),
                    )));
                }
                self.resolve_ident_expr(&id)
            }
            TokenKind::LParen => {
                self.pos -= 1;
                if self.looks_like_paren_arrow() {
                    let save_arrow_start = self.pos;
                    self.bump(); // (
                    let start_byte = tok.start;
                    self.skip_balanced(TokenKind::LParen, TokenKind::RParen)?;
                    if self.peek().kind == TokenKind::Colon {
                        self.bump();
                        self.try_skip_ts_type();
                    }
                    if self.peek().kind == TokenKind::Arrow {
                        self.bump();
                        self.skip_inline_arrow_body();
                        let end_byte = self.tokens[self.pos.saturating_sub(1)].end;
                        if let Some(src_slice) = self.src.get(start_byte..end_byte) {
                            let touches_react_setter = self.states.iter().any(|st| {
                                !st.setter_name.is_empty() && src_slice.contains(&st.setter_name)
                            });
                            if touches_react_setter {
                                let end_after = self.pos;
                                self.pos = save_arrow_start;
                                if let Ok((ev_id, param_slot)) = self.parse_inline_event_callback()
                                {
                                    let tag = match param_slot {
                                        Some(slot) => format!("__pn_ev__:{ev_id}:{slot}"),
                                        None => format!("__pn_ev__:{ev_id}"),
                                    };
                                    return Ok(ExprIr::Literal(StateValue::Text(tag)));
                                }
                                self.pos = end_after;
                            }
                            if let Some(fid) = self.compile_inline_lambda_src(src_slice) {
                                return Ok(ExprIr::Literal(StateValue::Text(format!(
                                    "__ping_fn__:{fid}"
                                ))));
                            }
                        }
                        return Ok(ExprIr::Literal(StateValue::Text(
                            "__pn_builtin:arrow".into(),
                        )));
                    }
                } else {
                    self.bump(); // (
                }
                let inner = self.parse_expr()?;
                self.expect_kind(&TokenKind::RParen)?;
                Ok(inner)
            }
            _ => Err(self.err("Expected expression")),
        }
    }

    fn resolve_ident_expr(&self, id: &str) -> Result<ExprIr, CompileError> {
        if matches!(id, "window" | "globalThis" | "self") {
            return Ok(ExprIr::WindowObj);
        }
        if id == "document" {
            return Ok(ExprIr::DocumentObj);
        }
        if self.local_vars.contains(id) {
            return Ok(ExprIr::LocalVar(id.to_string()));
        }
        if let Some(prop) = self.os_aliases.get(id) {
            return Ok(ExprIr::OsProp(prop.clone()));
        }
        if let Some(derived) = self.derived_exprs.get(id) {
            return Ok(derived.clone());
        }
        if let Some(r) = self.refs.iter().find(|r| r.var_name == id) {
            return Ok(ExprIr::RefGet(r.slot));
        }
        if let Some(arr) = self.array_consts.get(id) {
            let items = arr
                .iter()
                .map(|map| {
                    let bmap: BTreeMap<String, StateValue> =
                        map.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                    StateValue::Object(bmap)
                })
                .collect();
            return Ok(ExprIr::Literal(StateValue::Array(items)));
        }
        if let Some(slot) = self
            .states
            .iter()
            .find(|s| s.var_name == id)
            .map(|s| s.slot)
        {
            return Ok(ExprIr::StateRef(slot));
        }
        Err(self.err(format!("Unknown identifier `{id}` in expression")))
    }

    fn parse_postfix(&mut self, mut expr: ExprIr) -> Result<ExprIr, CompileError> {
        loop {
            if self.peek().kind == TokenKind::LBracket {
                self.bump();
                let index = Box::new(self.parse_expr()?);
                self.expect_kind(&TokenKind::RBracket)?;
                expr = ExprIr::IndexAccess {
                    target: Box::new(expr),
                    index,
                };
                continue;
            }
            if self.looks_like_ts_type_args_before_lparen() {
                let mut _hint = false;
                self.skip_generic_angle_brackets(&mut _hint);
            }
            if self.peek().kind == TokenKind::LParen {
                self.bump(); // (
                let mut args = Vec::new();
                while self.peek().kind != TokenKind::RParen && self.peek().kind != TokenKind::Eof {
                    args.push(self.parse_expr()?);
                    if self.peek().kind == TokenKind::Comma {
                        self.bump();
                    } else {
                        break;
                    }
                }
                self.expect_kind(&TokenKind::RParen)?;
                expr = ExprIr::JsMethodCall {
                    target: Box::new(expr),
                    method: "__call__".into(),
                    args,
                };
                continue;
            }
            if !matches!(self.peek().kind, TokenKind::Dot | TokenKind::QuestionDot) {
                break;
            }
            if matches!(&self.peek_n(1).kind, TokenKind::Ident(m) if m == "map")
                && self.peek_n(2).kind == TokenKind::LParen
                && self.next_map_returns_jsx()
            {
                break;
            }
            self.bump(); // . or ?.
            let prop = self.expect_ident()?;
            if self.peek().kind != TokenKind::LParen {
                if prop == "current" && matches!(expr, ExprIr::RefGet(_)) {
                    continue;
                }
                if prop == "length" {
                    expr = ExprIr::StrLen(Box::new(expr));
                } else {
                    expr = ExprIr::PropAccess {
                        target: Box::new(expr),
                        prop,
                    };
                }
                continue;
            }
            self.bump(); // (
            match prop.as_str() {
                "trim" => {
                    self.expect_kind(&TokenKind::RParen)?;
                    expr = ExprIr::StringMethod {
                        target: Box::new(expr),
                        kind: StringMethodKind::Trim,
                        args: Vec::new(),
                    };
                }
                "toLowerCase" => {
                    self.expect_kind(&TokenKind::RParen)?;
                    expr = ExprIr::StringMethod {
                        target: Box::new(expr),
                        kind: StringMethodKind::ToLowerCase,
                        args: Vec::new(),
                    };
                }
                "toUpperCase" => {
                    self.expect_kind(&TokenKind::RParen)?;
                    expr = ExprIr::StringMethod {
                        target: Box::new(expr),
                        kind: StringMethodKind::ToUpperCase,
                        args: Vec::new(),
                    };
                }
                "replace" => {
                    if self.peek().kind == TokenKind::Slash {
                        let slash_tok = self.peek().clone();
                        let bytes = self.src.as_bytes();
                        let mut idx = slash_tok.start + 1;
                        let mut in_class = false;
                        while idx < bytes.len() {
                            let b = bytes[idx];
                            if b == b'\\' && idx + 1 < bytes.len() {
                                idx += 2;
                                continue;
                            }
                            if b == b'[' {
                                in_class = true;
                            } else if b == b']' {
                                in_class = false;
                            } else if b == b'/' && !in_class {
                                break;
                            }
                            idx += 1;
                        }
                        let pattern = self
                            .src
                            .get(slash_tok.start + 1..idx)
                            .unwrap_or("")
                            .to_string();
                        let mut flags_end = (idx + 1).min(bytes.len());
                        while flags_end < bytes.len() && bytes[flags_end].is_ascii_alphabetic() {
                            flags_end += 1;
                        }
                        let flags = self.src.get(idx + 1..flags_end).unwrap_or("").to_string();
                        while self.peek().kind != TokenKind::Eof && self.peek().start < flags_end {
                            self.bump();
                        }
                        self.expect_kind(&TokenKind::Comma)?;
                        let replacement = Box::new(self.parse_expr()?);
                        self.expect_kind(&TokenKind::RParen)?;
                        expr = ExprIr::RegexReplace {
                            target: Box::new(expr),
                            pattern,
                            flags,
                            replacement,
                        };
                    } else {
                        let pat = self.parse_expr()?;
                        self.expect_kind(&TokenKind::Comma)?;
                        let repl = self.parse_expr()?;
                        self.expect_kind(&TokenKind::RParen)?;
                        expr = ExprIr::JsMethodCall {
                            target: Box::new(expr),
                            method: "replace".into(),
                            args: vec![pat, repl],
                        };
                    }
                }
                "startsWith" | "split" => {
                    let arg = self.parse_expr()?;
                    self.expect_kind(&TokenKind::RParen)?;
                    expr = ExprIr::StringMethod {
                        target: Box::new(expr),
                        kind: if prop == "split" {
                            StringMethodKind::Split
                        } else {
                            StringMethodKind::StartsWith
                        },
                        args: vec![arg],
                    };
                }
                "includes" => {
                    let arg = self.parse_expr()?;
                    self.expect_kind(&TokenKind::RParen)?;
                    expr = ExprIr::StringMethod {
                        target: Box::new(expr),
                        kind: StringMethodKind::Includes,
                        args: vec![arg],
                    };
                }
                "join" => {
                    let sep = if self.peek().kind == TokenKind::RParen {
                        ExprIr::Literal(StateValue::Text(",".into()))
                    } else {
                        self.parse_expr()?
                    };
                    self.expect_kind(&TokenKind::RParen)?;
                    expr = ExprIr::ArrayMethod {
                        target: Box::new(expr),
                        kind: ArrayMethodKind::Join,
                        item_var: String::new(),
                        index_var: None,
                        acc_var: None,
                        body: Box::new(sep),
                        initial: None,
                    };
                }
                "map" | "filter" | "find" | "some" | "every" => {
                    let kind = match prop.as_str() {
                        "map" => ArrayMethodKind::Map,
                        "filter" => ArrayMethodKind::Filter,
                        "find" => ArrayMethodKind::Find,
                        "some" => ArrayMethodKind::Some,
                        _ => ArrayMethodKind::Every,
                    };
                    let (params, _) = self.parse_lambda_params()?;
                    let item_var = params.first().cloned().unwrap_or_else(|| "item".into());
                    let index_var = params.get(1).cloned();
                    self.expect_kind(&TokenKind::Arrow)?;
                    self.local_vars.insert(item_var.clone());
                    if let Some(iv) = &index_var {
                        self.local_vars.insert(iv.clone());
                    }
                    let body = if self.peek().kind == TokenKind::LParen
                        && self.peek_n(1).kind == TokenKind::LBrace
                    {
                        self.bump();
                        let obj = self.parse_expr()?;
                        self.expect_kind(&TokenKind::RParen)?;
                        obj
                    } else if self.peek().kind == TokenKind::LBrace {
                        self.parse_block_return_expr()?
                    } else {
                        self.parse_expr()?
                    };
                    self.local_vars.remove(&item_var);
                    if let Some(iv) = &index_var {
                        self.local_vars.remove(iv);
                    }
                    self.expect_kind(&TokenKind::RParen)?;
                    expr = ExprIr::ArrayMethod {
                        target: Box::new(expr),
                        kind,
                        item_var,
                        index_var,
                        acc_var: None,
                        body: Box::new(body),
                        initial: None,
                    };
                }
                "reduce" => {
                    let (params, _) = self.parse_lambda_params()?;
                    let acc_var = params.first().cloned().unwrap_or_else(|| "acc".into());
                    let item_var = params.get(1).cloned().unwrap_or_else(|| "item".into());
                    let index_var = params.get(2).cloned();
                    self.expect_kind(&TokenKind::Arrow)?;
                    self.local_vars.insert(acc_var.clone());
                    self.local_vars.insert(item_var.clone());
                    if let Some(iv) = &index_var {
                        self.local_vars.insert(iv.clone());
                    }
                    let body = self.parse_expr()?;
                    self.local_vars.remove(&acc_var);
                    self.local_vars.remove(&item_var);
                    if let Some(iv) = &index_var {
                        self.local_vars.remove(iv);
                    }
                    let initial = if self.peek().kind == TokenKind::Comma {
                        self.bump();
                        Some(Box::new(self.parse_expr()?))
                    } else {
                        None
                    };
                    self.expect_kind(&TokenKind::RParen)?;
                    expr = ExprIr::ArrayMethod {
                        target: Box::new(expr),
                        kind: ArrayMethodKind::Reduce,
                        item_var,
                        index_var,
                        acc_var: Some(acc_var),
                        body: Box::new(body),
                        initial,
                    };
                }
                "getTime" | "valueOf" | "getFullYear" | "getMonth" | "getDate" | "getDay"
                | "getHours" | "getMinutes" | "getSeconds" | "getMilliseconds"
                | "getUTCFullYear" | "getUTCMonth" | "getUTCDate" | "getUTCDay" | "getUTCHours"
                | "getUTCMinutes" | "getUTCSeconds" | "getUTCMilliseconds"
                | "getTimezoneOffset" | "toISOString" | "toJSON" => {
                    let mut args = Vec::new();
                    while self.peek().kind != TokenKind::RParen
                        && self.peek().kind != TokenKind::Eof
                    {
                        args.push(self.parse_expr()?);
                        if self.peek().kind == TokenKind::Comma {
                            self.bump();
                        } else {
                            break;
                        }
                    }
                    self.expect_kind(&TokenKind::RParen)?;
                    expr = ExprIr::DateMethod {
                        target: Box::new(expr),
                        method: prop,
                        args,
                    };
                }
                other => {
                    let mut args = Vec::new();
                    while self.peek().kind != TokenKind::RParen
                        && self.peek().kind != TokenKind::Eof
                    {
                        args.push(self.parse_expr()?);
                        if self.peek().kind == TokenKind::Comma {
                            self.bump();
                        } else {
                            break;
                        }
                    }
                    self.expect_kind(&TokenKind::RParen)?;
                    expr = ExprIr::JsMethodCall {
                        target: Box::new(expr),
                        method: other.to_string(),
                        args,
                    };
                }
            }
        }
        Ok(expr)
    }

    fn next_map_returns_jsx(&self) -> bool {
        let mut i = 3usize;
        let mut pdepth = 1isize;
        while pdepth > 0 && self.peek_n(i).kind != TokenKind::Eof {
            match self.peek_n(i).kind {
                TokenKind::LParen => pdepth += 1,
                TokenKind::RParen => pdepth -= 1,
                TokenKind::Arrow if pdepth == 1 => {
                    let mut k = i + 1;
                    while matches!(self.peek_n(k).kind, TokenKind::LParen) {
                        k += 1;
                    }
                    if self.peek_n(k).kind == TokenKind::LAngle {
                        return true;
                    }
                    if self.peek_n(k).kind == TokenKind::LBrace {
                        let mut b = k + 1;
                        while self.peek_n(b).kind != TokenKind::Eof
                            && !matches!(&self.peek_n(b).kind, TokenKind::Ident(s) if s == "return")
                            && self.peek_n(b).kind != TokenKind::RBrace
                        {
                            b += 1;
                        }
                        if matches!(&self.peek_n(b).kind, TokenKind::Ident(s) if s == "return") {
                            let mut r = b + 1;
                            while self.peek_n(r).kind == TokenKind::LParen {
                                r += 1;
                            }
                            return self.peek_n(r).kind == TokenKind::LAngle;
                        }
                    }
                    return false;
                }
                _ => {}
            }
            i += 1;
        }
        false
    }

    fn parse_and_register_import(&mut self) -> Result<(), CompileError> {
        if self.is_ident("type")
            && !matches!(&self.peek_n(1).kind, TokenKind::Ident(f) if f == "from")
        {
            self.skip_statement();
            return Ok(());
        }
        if let TokenKind::StringLit(spec) = self.peek().kind.clone() {
            self.bump();
            if self.peek().kind == TokenKind::Semicolon {
                self.bump();
            }
            self.check_server_only_import(&spec)?;
            return Ok(());
        }

        let mut default_name: Option<String> = None;
        let mut is_namespace_import = false;
        let mut named: Vec<(String, String)> = Vec::new();
        while self.peek().kind != TokenKind::Eof && !self.is_ident("from") {
            if self.peek().kind == TokenKind::Star {
                self.bump();
                let _ = self.eat_ident("as");
                if let TokenKind::Ident(ns) = self.peek().kind.clone() {
                    self.bump();
                    default_name = Some(ns);
                    is_namespace_import = true;
                }
            } else if self.peek().kind == TokenKind::LBrace {
                self.bump();
                while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
                    if self.eat_ident("type") {
                        let _ = self.expect_ident();
                        if self.eat_ident("as") {
                            let _ = self.expect_ident();
                        }
                    } else if let TokenKind::Ident(orig) = self.peek().kind.clone() {
                        self.bump();
                        let alias = if self.eat_ident("as") {
                            self.expect_ident().unwrap_or_else(|_| orig.clone())
                        } else {
                            orig.clone()
                        };
                        named.push((orig, alias));
                    } else {
                        self.bump();
                    }
                    if self.peek().kind == TokenKind::Comma {
                        self.bump();
                    }
                }
                if self.peek().kind == TokenKind::RBrace {
                    self.bump();
                }
            } else if let TokenKind::Ident(def) = self.peek().kind.clone() {
                self.bump();
                default_name = Some(def);
            } else {
                self.bump();
            }
            if self.peek().kind == TokenKind::Comma {
                self.bump();
            }
        }

        let mut spec = String::new();
        if self.eat_ident("from") {
            if let TokenKind::StringLit(s) = self.peek().kind.clone() {
                self.bump();
                spec = s;
            }
        }
        if self.peek().kind == TokenKind::Semicolon {
            self.bump();
        }
        if spec.is_empty() {
            return Ok(());
        }

        self.check_server_only_import(&spec)?;
        let top = normalize_package_name(&spec);
        match top {
            "axios" => {
                if let Some(d) = default_name {
                    self.npm_ctx
                        .axios_vars
                        .insert(d, AxiosInstanceConfig::default());
                }
            }
            "firebase" => {
                if spec == "firebase-admin" || spec.starts_with("firebase-admin/") {
                    return Err(self.err_code(
                        "PING-E1306",
                        "Admin SDK `firebase-admin` must stay on Next.js server routes; client TSX can use modular `firebase/app`, `firebase/auth`, `firebase/firestore`.",
                    ));
                }
                for (orig, alias) in named {
                    if matches!(
                        orig.as_str(),
                        "initializeApp"
                            | "getAuth"
                            | "getFirestore"
                            | "signInWithEmailAndPassword"
                            | "getDoc"
                            | "getDocs"
                            | "addDoc"
                    ) {
                        self.npm_ctx.firebase_vars.insert(alias);
                    }
                }
            }
            "razorpay" => {
                if let Some(d) = default_name {
                    self.npm_ctx.razorpay_vars.insert(d);
                }
            }
            "zod" => {
                if let Some(d) = default_name {
                    self.npm_ctx.zod_vars.insert(d);
                }
                for (orig, alias) in named {
                    if orig == "z" {
                        self.npm_ctx.zod_vars.insert(alias);
                    }
                }
            }
            "lodash" | "lodash-es" => {
                if let Some(d) = default_name {
                    self.npm_ctx.lodash_ns_vars.insert(d);
                }
                for (orig, alias) in named {
                    self.npm_ctx.lodash_fn_vars.insert(alias, orig);
                }
            }
            "zustand" => {
                if let Some(d) = default_name {
                    self.npm_ctx.zustand_create_vars.insert(d);
                }
                for (orig, alias) in named {
                    if orig == "create" {
                        self.npm_ctx.zustand_create_vars.insert(alias);
                    }
                }
            }
            "react-icons" | "lucide-react" => {
                for (_, alias) in named {
                    self.npm_ctx.react_icon_vars.insert(alias.clone());
                    self.icon_import_sources.insert(alias, spec.clone());
                }
            }
            "react-hook-form" => {
                for (orig, alias) in named {
                    if orig == "useForm" {
                        self.npm_ctx.rhf_use_form_vars.insert(alias);
                    }
                }
            }
            "framer-motion" => {
                for (orig, alias) in named {
                    if orig == "motion" {
                        self.npm_ctx.framer_motion_vars.insert(alias);
                    }
                }
            }
            "socket.io-client" => {
                if let Some(d) = default_name {
                    self.npm_ctx.socket_io_vars.insert(d);
                }
                for (orig, alias) in named {
                    if orig == "io" {
                        self.npm_ctx.socket_io_vars.insert(alias);
                    }
                }
            }
            _ if !matches!(top, "react" | "react-dom" | "next" | "@pingnative/core") => {
                let already_tsx_loaded = default_name.as_ref().is_some_and(|d| {
                    self.imported_components.contains_key(d) || self.imported_hooks.contains_key(d)
                }) || named.iter().any(|(_, a)| {
                    self.imported_components.contains_key(a) || self.imported_hooks.contains_key(a)
                });
                if !already_tsx_loaded {
                    if let Some(entry_fp) = self.file_path.clone() {
                        let filter_set: Option<HashSet<String>> =
                            if default_name.is_none() && !named.is_empty() {
                                Some(named.iter().map(|(orig, _)| orig.clone()).collect())
                            } else {
                                None
                            };
                        if let Some(loaded) = self.js_session.load_import_filtered(
                            Path::new(&entry_fp),
                            &spec,
                            filter_set.as_ref(),
                        )? {
                            if let Some(d) = default_name {
                                if is_namespace_import {
                                    let mut ns_obj = BTreeMap::new();
                                    for (ek, ev) in &loaded.exports {
                                        match ev {
                                            JsExportTarget::Function(id)
                                            | JsExportTarget::ClassCtor(id) => {
                                                ns_obj.insert(
                                                    ek.clone(),
                                                    StateValue::Text(format!("__ping_fn__:{id}")),
                                                );
                                            }
                                            JsExportTarget::Const(v) => {
                                                ns_obj.insert(ek.clone(), v.clone());
                                            }
                                            JsExportTarget::IconSvg(_) => {}
                                        }
                                    }
                                    self.js_const_vars
                                        .insert(d.clone(), StateValue::Object(ns_obj));
                                    self.js_ns_vars.insert(d, loaded.exports.clone());
                                } else if let Some(tgt) = loaded.exports.get("default") {
                                    match tgt {
                                        JsExportTarget::Function(id)
                                        | JsExportTarget::ClassCtor(id) => {
                                            self.js_fn_vars.insert(d.clone(), *id);
                                            if let Some(props) = loaded.fn_props.get(id) {
                                                self.js_ns_vars.insert(d, props.clone());
                                            }
                                        }
                                        JsExportTarget::Const(v) => {
                                            if let Some(fid) = Self::extract_fn_id_from_val(v) {
                                                self.js_fn_vars.insert(d.clone(), fid);
                                            }
                                            if let StateValue::Object(obj) = v {
                                                let mut ns = BTreeMap::new();
                                                for (k, val) in obj {
                                                    if let Some(fid) =
                                                        Self::extract_fn_id_from_val(val)
                                                    {
                                                        ns.insert(
                                                            k.clone(),
                                                            JsExportTarget::Function(fid),
                                                        );
                                                    } else {
                                                        ns.insert(
                                                            k.clone(),
                                                            JsExportTarget::Const(val.clone()),
                                                        );
                                                    }
                                                }
                                                if !ns.is_empty() {
                                                    self.js_ns_vars.insert(d.clone(), ns);
                                                }
                                            }
                                            self.js_const_vars.insert(d, v.clone());
                                        }
                                        _ => {}
                                    }
                                } else {
                                    self.js_ns_vars.insert(d, loaded.exports.clone());
                                }
                            }
                            for (orig, alias) in named {
                                if let Some(tgt) = loaded.exports.get(&orig) {
                                    match tgt {
                                        JsExportTarget::Function(id)
                                        | JsExportTarget::ClassCtor(id) => {
                                            self.js_fn_vars.insert(alias.clone(), *id);
                                            if let Some(props) = loaded.fn_props.get(id) {
                                                self.js_ns_vars.insert(alias, props.clone());
                                            }
                                        }
                                        JsExportTarget::Const(v) => {
                                            if let Some(fid) = Self::extract_fn_id_from_val(v) {
                                                self.js_fn_vars.insert(alias.clone(), fid);
                                            }
                                            if let StateValue::Object(obj) = v {
                                                let mut ns = BTreeMap::new();
                                                for (k, val) in obj {
                                                    if let Some(fid) =
                                                        Self::extract_fn_id_from_val(val)
                                                    {
                                                        ns.insert(
                                                            k.clone(),
                                                            JsExportTarget::Function(fid),
                                                        );
                                                    } else {
                                                        ns.insert(
                                                            k.clone(),
                                                            JsExportTarget::Const(val.clone()),
                                                        );
                                                    }
                                                }
                                                if !ns.is_empty() {
                                                    self.js_ns_vars.insert(alias.clone(), ns);
                                                }
                                            }
                                            self.js_const_vars.insert(alias, v.clone());
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn extract_fn_id_from_val(v: &StateValue) -> Option<usize> {
        if let StateValue::Object(m) = v {
            if let Some(inner) = m.get("__pn_forward_ref") {
                return Self::extract_fn_id_from_val(inner);
            }
        }
        if let StateValue::Text(s) = v {
            let raw_fid = s
                .strip_prefix("__ping_fn__:")
                .or_else(|| s.strip_prefix("__pn_fn:"));
            if let Some(fid) = raw_fid
                .and_then(|r| r.split([':', '@']).next())
                .and_then(|n| n.parse::<usize>().ok())
            {
                return Some(fid);
            }
        }
        None
    }

    fn check_server_only_import(&self, spec: &str) -> Result<(), CompileError> {
        let top = normalize_package_name(spec);
        if top == "firebase-admin" {
            return Err(self.err_code(
                "PING-E1306",
                format!(
                    "Admin SDK `{spec}` contains server privileges and cannot be compiled into client Native UI; keep it in Next.js `/api/*` routes."
                ),
            ));
        }
        if matches!(
            top,
            "prisma"
                | "@prisma/client"
                | "pg"
                | "mysql2"
                | "mongodb"
                | "mongoose"
                | "redis"
                | "nodemailer"
                | "fs"
                | "child_process"
        ) {
            return Err(self.err_code(
                "PING-E1303",
                format!(
                    "Server-only package `{spec}` cannot be compiled into Native UI; keep database/server logic in Next.js `/api/*` routes and call it via `axios` or `fetch`."
                ),
            ));
        }
        Ok(())
    }

    fn try_parse_npm_module_decl(&mut self) -> bool {
        let saved = self.pos;
        let Ok(var_name) = self.expect_ident() else {
            self.pos = saved;
            return false;
        };
        if self.peek().kind == TokenKind::Colon {
            self.bump();
            while !matches!(
                self.peek().kind,
                TokenKind::Equal | TokenKind::Semicolon | TokenKind::Eof
            ) {
                self.bump();
            }
        }
        if self.peek().kind != TokenKind::Equal {
            self.pos = saved;
            return false;
        }
        self.bump(); // =

        let TokenKind::Ident(callee) = self.peek().kind.clone() else {
            self.pos = saved;
            return false;
        };

        // `const api = axios.create({ baseURL: "https://...", headers: {...}, timeout: 5000 })`
        if self.npm_ctx.axios_vars.contains_key(&callee)
            && self.peek_n(1).kind == TokenKind::Dot
            && matches!(&self.peek_n(2).kind, TokenKind::Ident(m) if m == "create")
            && self.peek_n(3).kind == TokenKind::LParen
        {
            self.bump(); // axios
            self.bump(); // .
            self.bump(); // create
            self.bump(); // (
            let mut inst = AxiosInstanceConfig::default();
            if let Ok(ExprIr::ObjectLit(entries)) = self.parse_expr() {
                for ent in entries {
                    if let ObjectEntryIr::Prop(k, val) = ent {
                        match (k.as_str(), val) {
                            ("baseURL", ExprIr::Literal(StateValue::Text(v))) => {
                                inst.base_url = Some(v);
                            }
                            ("timeout", ExprIr::Literal(StateValue::Int(ms))) => {
                                inst.timeout_ms = Some(ms);
                            }
                            ("headers", ExprIr::ObjectLit(hdrs)) => {
                                for h in hdrs {
                                    if let ObjectEntryIr::Prop(hk, ExprIr::Literal(hv)) = h {
                                        inst.default_headers.push((hk, hv.display()));
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
            if self.peek().kind == TokenKind::Semicolon {
                self.bump();
            }
            self.npm_ctx.axios_vars.insert(var_name, inst);
            return true;
        }

        // Security guard: forbid Razorpay server `key_secret` in client TSX (`new Razorpay(...)`)
        let is_new_razorpay = callee == "new"
            && matches!(&self.peek_n(1).kind, TokenKind::Ident(c) if self.npm_ctx.razorpay_vars.contains(c) || c == "Razorpay");
        if is_new_razorpay || self.npm_ctx.razorpay_vars.contains(&callee) || callee == "Razorpay" {
            if is_new_razorpay {
                self.bump(); // new
            }
            self.bump(); // Razorpay
            if self.peek().kind == TokenKind::LParen {
                self.bump();
                if let Ok(ExprIr::ObjectLit(entries)) = self.parse_expr() {
                    for ent in entries {
                        if let ObjectEntryIr::Prop(k, _) = ent {
                            if k == "key_secret" {
                                self.npm_ctx.razorpay_vars.insert("__SECRET_LEAK__".into());
                            }
                        }
                    }
                }
                let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                if self.peek().kind == TokenKind::Semicolon {
                    self.bump();
                }
                return true;
            }
        }

        // `const schema = z.object({ ... })` / `z.string()...`
        if self.npm_ctx.zod_vars.contains(&callee) && self.peek_n(1).kind == TokenKind::Dot {
            if let Some(schema_json) = self.try_parse_zod_chain_json() {
                if self.peek().kind == TokenKind::Semicolon {
                    self.bump();
                }
                self.npm_ctx.zod_schemas.insert(var_name, schema_json);
                return true;
            }
        }

        // `const useStore = create((set) => ({ ... }))`
        if self.npm_ctx.zustand_create_vars.contains(&callee)
            && (self.peek_n(1).kind == TokenKind::LParen
                || self.peek_n(1).kind == TokenKind::LAngle)
        {
            if let Some(store_def) = self.try_parse_zustand_store() {
                self.npm_ctx.zustand_stores.insert(var_name, store_def);
                return true;
            }
        }

        self.pos = saved;
        false
    }

    fn try_parse_zustand_store(&mut self) -> Option<ZustandStoreDef> {
        self.bump(); // create
        let mut _hint = false;
        self.skip_generic_angle_brackets(&mut _hint);
        self.expect_kind(&TokenKind::LParen).ok()?;
        // Curried `create<State>()((set) => ...)`
        if self.peek().kind == TokenKind::RParen {
            self.bump();
            self.expect_kind(&TokenKind::LParen).ok()?;
        }
        let _ = self.parse_lambda_params().ok()?;
        self.expect_kind(&TokenKind::Arrow).ok()?;
        let had_paren = self.peek().kind == TokenKind::LParen;
        if had_paren {
            self.bump();
        }
        self.expect_kind(&TokenKind::LBrace).ok()?;

        let mut def = ZustandStoreDef::default();
        while self.peek().kind != TokenKind::RBrace && self.peek().kind != TokenKind::Eof {
            if self.peek().kind == TokenKind::Comma {
                self.bump();
                continue;
            }
            let key = match self.bump().kind {
                TokenKind::Ident(k) | TokenKind::StringLit(k) => k,
                _ => break,
            };
            self.expect_kind(&TokenKind::Colon).ok()?;
            // Action method: `inc: () => set(...)`
            if self.peek().kind == TokenKind::LParen {
                let _ = self.parse_lambda_params();
                if self.peek().kind == TokenKind::Arrow {
                    self.bump();
                    let updates = self.parse_zustand_set_updates();
                    def.actions.insert(key, updates);
                    continue;
                }
            }
            // Initial state literal property
            if let Ok(expr) = self.parse_expr() {
                let val = eval_const_value(&expr, self.target.unwrap_or(CompileTarget::Web))
                    .unwrap_or(StateValue::Null);
                def.fields.push((key, val));
            }
        }
        let _ = self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace);
        if had_paren && self.peek().kind == TokenKind::RParen {
            self.bump();
        }
        let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
        if self.peek().kind == TokenKind::Semicolon {
            self.bump();
        }
        Some(def)
    }

    fn parse_zustand_set_updates(&mut self) -> Vec<ZustandActionUpdate> {
        let mut out = Vec::new();
        let in_block = self.peek().kind == TokenKind::LBrace;
        if in_block {
            self.bump();
        }
        if self.eat_ident("set") && self.peek().kind == TokenKind::LParen {
            self.bump(); // (
            if self.peek().kind == TokenKind::LBrace {
                if let Ok(ExprIr::ObjectLit(entries)) = self.parse_expr() {
                    for ent in entries {
                        if let ObjectEntryIr::Prop(k, ExprIr::Literal(v)) = ent {
                            out.push(ZustandActionUpdate {
                                field: k,
                                value: v,
                                is_delta: false,
                            });
                        }
                    }
                }
            } else if let Ok((params, _)) = self.parse_lambda_params() {
                let state_param = params.first().cloned().unwrap_or_else(|| "state".into());
                if self.peek().kind == TokenKind::Arrow {
                    self.bump();
                    let hp = self.peek().kind == TokenKind::LParen;
                    if hp {
                        self.bump();
                    }
                    let saved_local = self.local_vars.contains(&state_param);
                    self.local_vars.insert(state_param.clone());
                    if let Ok(ExprIr::ObjectLit(entries)) = self.parse_expr() {
                        for ent in entries {
                            if let ObjectEntryIr::Prop(field, rhs) = ent {
                                match rhs {
                                    ExprIr::Literal(v) => out.push(ZustandActionUpdate {
                                        field,
                                        value: v,
                                        is_delta: false,
                                    }),
                                    ExprIr::Binary {
                                        op: op @ (BinOp::Add | BinOp::Sub),
                                        left,
                                        right,
                                    } => {
                                        let delta = match (*left, *right) {
                                            (
                                                ExprIr::PropAccess { target, prop },
                                                ExprIr::Literal(StateValue::Int(n)),
                                            ) if matches!(&*target, ExprIr::LocalVar(v) if v == &state_param)
                                                && prop == field =>
                                            {
                                                Some(if op == BinOp::Sub { -n } else { n })
                                            }
                                            _ => None,
                                        };
                                        if let Some(n) = delta {
                                            out.push(ZustandActionUpdate {
                                                field,
                                                value: StateValue::Int(n),
                                                is_delta: true,
                                            });
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    if !saved_local {
                        self.local_vars.remove(&state_param);
                    }
                    if hp && self.peek().kind == TokenKind::RParen {
                        self.bump();
                    }
                }
            }
            let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
        }
        if in_block {
            if self.peek().kind == TokenKind::Semicolon {
                self.bump();
            }
            let _ = self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace);
        }
        out
    }

    fn parse_zustand_selector_prop(&mut self) -> Option<String> {
        let (params, _) = self.parse_lambda_params().ok()?;
        let p = params.first()?;
        if self.peek().kind != TokenKind::Arrow {
            return None;
        }
        self.bump();
        if matches!(&self.peek().kind, TokenKind::Ident(id) if id == p)
            && self.peek_n(1).kind == TokenKind::Dot
        {
            self.bump();
            self.bump();
            return self.expect_ident().ok();
        }
        None
    }

    fn ensure_zustand_field_slot(
        &mut self,
        store_name: &str,
        field: &str,
        initial: &StateValue,
    ) -> usize {
        let key = format!("{store_name}::{field}");
        if let Some(&slot) = self.npm_ctx.zustand_bound_slots.get(&key) {
            return slot;
        }
        let slot = self.states.len();
        self.states.push(StateHookIr {
            slot,
            var_name: format!("__zustand_{store_name}_{field}"),
            setter_name: format!("__zustand_set_{store_name}_{field}"),
            initial: initial.clone(),
            initial_expr: None,
        });
        self.npm_ctx.zustand_bound_slots.insert(key, slot);
        slot
    }

    fn bind_zustand_single(&mut self, store_name: &str, var_name: &str, prop_opt: Option<&str>) {
        let Some(def) = self.npm_ctx.zustand_stores.get(store_name).cloned() else {
            return;
        };
        let prop = prop_opt.unwrap_or(var_name);
        if let Some((_, init)) = def.fields.iter().find(|(f, _)| f == prop) {
            let slot = self.ensure_zustand_field_slot(store_name, prop, init);
            self.derived_exprs
                .insert(var_name.to_string(), ExprIr::StateRef(slot));
        } else if let Some(updates) = def.actions.get(prop) {
            let mut actions = Vec::new();
            for u in updates {
                let init = def
                    .fields
                    .iter()
                    .find(|(f, _)| f == &u.field)
                    .map(|(_, v)| v)
                    .unwrap_or(&StateValue::Int(0));
                let slot = self.ensure_zustand_field_slot(store_name, &u.field, init);
                let val_expr = if u.is_delta {
                    ExprIr::Binary {
                        op: BinOp::Add,
                        left: Box::new(ExprIr::StateRef(slot)),
                        right: Box::new(ExprIr::Literal(u.value.clone())),
                    }
                } else {
                    ExprIr::Literal(u.value.clone())
                };
                actions.push(HandlerActionIr::SetState {
                    slot,
                    value: val_expr,
                });
            }
            self.local_handlers.insert(var_name.to_string(), actions);
        }
    }

    fn bind_zustand_destructure(&mut self, store_name: &str, names: &[(String, String)]) {
        for (alias, prop) in names {
            self.bind_zustand_single(store_name, alias, Some(prop));
        }
    }

    fn try_parse_axios_async_call(&mut self) -> Option<ExprIr> {
        let TokenKind::Ident(axios_var) = self.peek().kind.clone() else {
            return None;
        };
        let inst_cfg = self.npm_ctx.axios_vars.get(&axios_var)?.clone();
        if self.peek_n(1).kind != TokenKind::Dot {
            return None;
        }
        let TokenKind::Ident(method_raw) = self.peek_n(2).kind.clone() else {
            return None;
        };
        if !matches!(
            method_raw.as_str(),
            "get" | "post" | "put" | "patch" | "delete"
        ) || self.peek_n(3).kind != TokenKind::LParen
        {
            return None;
        }
        self.bump(); // axios_var
        self.bump(); // .
        self.bump(); // method
        self.bump(); // (

        let raw_url_expr = self
            .parse_expr()
            .unwrap_or_else(|_| ExprIr::Literal(StateValue::Text(String::new())));
        let url_expr = match (inst_cfg.base_url, &raw_url_expr) {
            (Some(base), ExprIr::Literal(StateValue::Text(path))) if path.starts_with('/') => {
                ExprIr::Literal(StateValue::Text(format!(
                    "{}{path}",
                    base.trim_end_matches('/')
                )))
            }
            (Some(base), other) => ExprIr::Template(vec![
                TextSegmentIr::Literal(base.trim_end_matches('/').to_string()),
                TextSegmentIr::Expr(other.clone()),
            ]),
            (None, _) => raw_url_expr,
        };

        let mut header_entries: Vec<ObjectEntryIr> = inst_cfg
            .default_headers
            .into_iter()
            .map(|(k, v)| ObjectEntryIr::Prop(k, ExprIr::Literal(StateValue::Text(v))))
            .collect();
        let mut timeout_override = inst_cfg.timeout_ms;
        let mut body_expr: Option<ExprIr> = None;

        if self.peek().kind == TokenKind::Comma {
            self.bump();
            if let Ok(arg2) = self.parse_expr() {
                if matches!(method_raw.as_str(), "post" | "put" | "patch") {
                    body_expr = Some(ExprIr::JsonStringify(Box::new(arg2)));
                    if self.peek().kind == TokenKind::Comma {
                        self.bump();
                        if let Ok(ExprIr::ObjectLit(cfg_entries)) = self.parse_expr() {
                            for ent in cfg_entries {
                                if let ObjectEntryIr::Prop(k, v) = ent {
                                    if k == "headers" {
                                        if let ExprIr::ObjectLit(hs) = v {
                                            header_entries.extend(hs);
                                        }
                                    } else if k == "timeout" {
                                        if let ExprIr::Literal(StateValue::Int(ms)) = v {
                                            timeout_override = Some(ms);
                                        }
                                    }
                                }
                            }
                        }
                    }
                } else if let ExprIr::ObjectLit(cfg_entries) = arg2 {
                    for ent in cfg_entries {
                        if let ObjectEntryIr::Prop(k, v) = ent {
                            if k == "headers" {
                                if let ExprIr::ObjectLit(hs) = v {
                                    header_entries.extend(hs);
                                }
                            } else if k == "timeout" {
                                if let ExprIr::Literal(StateValue::Int(ms)) = v {
                                    timeout_override = Some(ms);
                                }
                            }
                        }
                    }
                }
            }
        }
        let mut entries = vec![
            ObjectEntryIr::Prop("url".into(), url_expr),
            ObjectEntryIr::Prop(
                "method".into(),
                ExprIr::Literal(StateValue::Text(method_raw.to_ascii_uppercase())),
            ),
        ];
        if let Some(b) = body_expr {
            entries.push(ObjectEntryIr::Prop("body".into(), b));
        }
        if !header_entries.is_empty() {
            entries.push(ObjectEntryIr::Prop(
                "headers".into(),
                ExprIr::ObjectLit(header_entries),
            ));
        }
        if let Some(ms) = timeout_override {
            entries.push(ObjectEntryIr::Prop(
                "timeoutMs".into(),
                ExprIr::Literal(StateValue::Int(ms)),
            ));
        }
        let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
        Some(ExprIr::JsonStringify(Box::new(ExprIr::ObjectLit(entries))))
    }

    fn try_parse_zod_chain_json(&mut self) -> Option<String> {
        self.bump(); // z
        self.expect_kind(&TokenKind::Dot).ok()?;
        let kind_name = self.expect_ident().ok()?;
        self.expect_kind(&TokenKind::LParen).ok()?;
        let mut map = BTreeMap::new();
        match kind_name.as_str() {
            "string" => {
                map.insert("kind".into(), StateValue::Text("string".into()));
                let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
            }
            "number" => {
                map.insert("kind".into(), StateValue::Text("number".into()));
                let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
            }
            "boolean" => {
                map.insert("kind".into(), StateValue::Text("boolean".into()));
                let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
            }
            "array" => {
                map.insert("kind".into(), StateValue::Text("array".into()));
                if matches!(&self.peek().kind, TokenKind::Ident(zv) if self.npm_ctx.zod_vars.contains(zv))
                {
                    if let Some(sub_json) = self.try_parse_zod_chain_json() {
                        if let Ok(sv) = pingnative_runtime::json::parse_json(&sub_json) {
                            map.insert("items".into(), sv);
                        }
                    }
                }
                let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
            }
            "enum" => {
                map.insert("kind".into(), StateValue::Text("enum".into()));
                let mut vals = Vec::new();
                if self.peek().kind == TokenKind::LBracket {
                    self.bump();
                    while self.peek().kind != TokenKind::RBracket
                        && self.peek().kind != TokenKind::Eof
                    {
                        if let TokenKind::StringLit(s) = self.bump().kind {
                            vals.push(StateValue::Text(s));
                        }
                        if self.peek().kind == TokenKind::Comma {
                            self.bump();
                        }
                    }
                    if self.peek().kind == TokenKind::RBracket {
                        self.bump();
                    }
                }
                map.insert("values".into(), StateValue::Array(vals));
                let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
            }
            "literal" => {
                map.insert("kind".into(), StateValue::Text("literal".into()));
                if let Ok(ExprIr::Literal(v)) = self.parse_expr() {
                    map.insert("value".into(), v);
                }
                let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
            }
            "union" => {
                map.insert("kind".into(), StateValue::Text("union".into()));
                let mut opts = Vec::new();
                if self.peek().kind == TokenKind::LBracket {
                    self.bump();
                    while self.peek().kind != TokenKind::RBracket
                        && self.peek().kind != TokenKind::Eof
                    {
                        if matches!(&self.peek().kind, TokenKind::Ident(zv) if self.npm_ctx.zod_vars.contains(zv))
                        {
                            if let Some(sub_json) = self.try_parse_zod_chain_json() {
                                if let Ok(sv) = pingnative_runtime::json::parse_json(&sub_json) {
                                    opts.push(sv);
                                }
                            }
                        } else {
                            self.bump();
                        }
                        if self.peek().kind == TokenKind::Comma {
                            self.bump();
                        }
                    }
                    if self.peek().kind == TokenKind::RBracket {
                        self.bump();
                    }
                }
                map.insert("options".into(), StateValue::Array(opts));
                let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
            }
            "object" => {
                map.insert("kind".into(), StateValue::Text("object".into()));
                let mut fields = BTreeMap::new();
                if self.peek().kind == TokenKind::LBrace {
                    self.bump();
                    while self.peek().kind != TokenKind::RBrace
                        && self.peek().kind != TokenKind::Eof
                    {
                        if self.peek().kind == TokenKind::Comma {
                            self.bump();
                            continue;
                        }
                        let fk = match self.bump().kind {
                            TokenKind::Ident(k) | TokenKind::StringLit(k) => k,
                            _ => break,
                        };
                        if self.peek().kind == TokenKind::Colon {
                            self.bump();
                        }
                        if matches!(&self.peek().kind, TokenKind::Ident(zv) if self.npm_ctx.zod_vars.contains(zv))
                        {
                            if let Some(sub_json) = self.try_parse_zod_chain_json() {
                                if let Ok(sv) = pingnative_runtime::json::parse_json(&sub_json) {
                                    fields.insert(fk, sv);
                                }
                            }
                        } else {
                            let _ = self.parse_expr();
                        }
                    }
                    if self.peek().kind == TokenKind::RBrace {
                        self.bump();
                    }
                }
                let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                map.insert("fields".into(), StateValue::Object(fields));
            }
            _ => {
                let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                return None;
            }
        }
        while self.peek().kind == TokenKind::Dot {
            if matches!(
                &self.peek_n(1).kind,
                TokenKind::Ident(m) if matches!(m.as_str(), "min" | "max" | "email" | "url" | "uuid" | "regex" | "optional" | "nullable" | "default")
            ) && self.peek_n(2).kind == TokenKind::LParen
            {
                self.bump(); // .
                let mod_name = self.expect_ident().ok()?;
                self.bump(); // (
                match mod_name.as_str() {
                    "min" | "max" => {
                        if let Ok(ExprIr::Literal(v)) = self.parse_expr() {
                            map.insert(mod_name, v);
                        }
                    }
                    "default" => {
                        if let Ok(ExprIr::Literal(v)) = self.parse_expr() {
                            map.insert("default".into(), v);
                        }
                    }
                    "email" | "url" | "uuid" | "optional" | "nullable" => {
                        map.insert(mod_name, StateValue::Bool(true));
                    }
                    "regex" => {
                        if let TokenKind::StringLit(pat) = self.peek().kind.clone() {
                            self.bump();
                            map.insert("regex".into(), StateValue::Text(pat));
                        }
                    }
                    _ => {}
                }
                let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
            } else {
                break;
            }
        }
        Some(pingnative_runtime::json::stringify_json(
            &StateValue::Object(map),
        ))
    }

    fn try_parse_npm_expr(&mut self, id: &str) -> Result<Option<ExprIr>, CompileError> {
        // `crypto.randomUUID()`
        if id == "crypto"
            && self.peek().kind == TokenKind::Dot
            && matches!(&self.peek_n(1).kind, TokenKind::Ident(m) if m == "randomUUID")
            && self.peek_n(2).kind == TokenKind::LParen
        {
            self.bump();
            self.bump();
            self.bump();
            let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
            return Ok(Some(ExprIr::RandomUuid));
        }

        // Zod inline `z.object(...).safeParse(val)` or schemaVar `.safeParse(val)` / `.parse(val)`
        if self.npm_ctx.zod_vars.contains(id) && self.peek().kind == TokenKind::Dot {
            self.pos -= 1;
            if let Some(schema_json) = self.try_parse_zod_chain_json() {
                if self.peek().kind == TokenKind::Dot
                    && matches!(&self.peek_n(1).kind, TokenKind::Ident(m) if m == "safeParse" || m == "parse")
                    && self.peek_n(2).kind == TokenKind::LParen
                {
                    self.bump();
                    let m = self.expect_ident()?;
                    self.bump();
                    let value = Box::new(self.parse_expr()?);
                    self.expect_kind(&TokenKind::RParen)?;
                    return Ok(Some(ExprIr::ZodSafeParse {
                        schema_json,
                        value,
                        unwrap_data: m == "parse",
                    }));
                }
                return Ok(Some(ExprIr::Literal(StateValue::Text(schema_json))));
            }
            self.bump();
        }
        if let Some(schema_json) = self.npm_ctx.zod_schemas.get(id).cloned() {
            if self.peek().kind == TokenKind::Dot
                && matches!(&self.peek_n(1).kind, TokenKind::Ident(m) if m == "safeParse" || m == "parse")
                && self.peek_n(2).kind == TokenKind::LParen
            {
                self.bump();
                let m = self.expect_ident()?;
                self.bump();
                let value = Box::new(self.parse_expr()?);
                self.expect_kind(&TokenKind::RParen)?;
                return Ok(Some(ExprIr::ZodSafeParse {
                    schema_json,
                    value,
                    unwrap_data: m == "parse",
                }));
            }
        }

        // React Hook Form `watch("field")` & `errors.field`
        if self
            .npm_ctx
            .rhf_forms
            .iter()
            .any(|f| f.watch_var.as_deref() == Some(id))
            && self.peek().kind == TokenKind::LParen
        {
            self.bump(); // (
            let fname = match self.bump().kind {
                TokenKind::StringLit(s) => s,
                _ => String::new(),
            };
            let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
            if let Some(slot) = self
                .npm_ctx
                .rhf_forms
                .iter()
                .find_map(|f| f.field_slots.get(&fname).copied())
            {
                return Ok(Some(ExprIr::StateRef(slot)));
            }
            return Ok(Some(ExprIr::Literal(StateValue::Text(String::new()))));
        }
        if self
            .npm_ctx
            .rhf_forms
            .iter()
            .any(|f| f.errors_var.as_deref() == Some(id))
            && self.peek().kind == TokenKind::Dot
        {
            self.bump(); // .
            let fname = self.expect_ident()?;
            if let Some(eslot) = self
                .npm_ctx
                .rhf_forms
                .iter()
                .find_map(|f| f.error_slots.get(&fname).copied())
            {
                return Ok(Some(ExprIr::StateRef(eslot)));
            }
            return Ok(Some(ExprIr::Literal(StateValue::Null)));
        }

        // Lodash namespace `_ .uniq(...)` or named `uniq(...)`
        let lodash_method: Option<String> = if self.npm_ctx.lodash_ns_vars.contains(id)
            && self.peek().kind == TokenKind::Dot
            && matches!(&self.peek_n(1).kind, TokenKind::Ident(_))
            && self.peek_n(2).kind == TokenKind::LParen
        {
            self.bump();
            let m = self.expect_ident()?;
            Some(m)
        } else if self.peek().kind == TokenKind::LParen {
            self.npm_ctx.lodash_fn_vars.get(id).cloned()
        } else {
            None
        };
        if let Some(m) = lodash_method {
            let op = match m.as_str() {
                "uniq" => LodashOpKind::Uniq,
                "compact" => LodashOpKind::Compact,
                "flatten" => LodashOpKind::Flatten,
                "chunk" => LodashOpKind::Chunk,
                "capitalize" => LodashOpKind::Capitalize,
                "clamp" => LodashOpKind::Clamp,
                "camelCase" => LodashOpKind::CamelCase,
                "kebabCase" => LodashOpKind::KebabCase,
                "snakeCase" => LodashOpKind::SnakeCase,
                "truncate" => LodashOpKind::Truncate,
                "pick" => LodashOpKind::Pick,
                "omit" => LodashOpKind::Omit,
                "groupBy" => LodashOpKind::GroupBy,
                "sortBy" => LodashOpKind::SortBy,
                "get" => LodashOpKind::Get,
                _ => {
                    return Err(self.err_code(
                        "PING-E1304",
                        format!("Lodash method `{m}()` is not yet supported in Native AOT (supported: uniq, compact, flatten, chunk, capitalize, clamp, camelCase, kebabCase, snakeCase, truncate, pick, omit, groupBy, sortBy, get)"),
                    ))
                }
            };
            self.bump(); // (
            let arg = Box::new(self.parse_expr()?);
            let mut extra = Vec::new();
            while self.peek().kind == TokenKind::Comma {
                self.bump();
                extra.push(self.parse_expr()?);
            }
            self.expect_kind(&TokenKind::RParen)?;
            return Ok(Some(ExprIr::LodashOp { op, arg, extra }));
        }

        // Compiled JS/TS package function calls & namespace exports (`import { slugify } from "pkg"`, `import * as u from "pkg"`)
        if let Some(ns_exports) = self.js_ns_vars.get(id).cloned() {
            if matches!(self.peek().kind, TokenKind::Dot | TokenKind::QuestionDot) {
                if let TokenKind::Ident(member) = self.peek_n(1).kind.clone() {
                    if let Some(tgt) = ns_exports.get(&member) {
                        self.bump(); // .
                        self.bump(); // member
                        if self.looks_like_ts_type_args_before_lparen() {
                            let mut _hint = false;
                            self.skip_generic_angle_brackets(&mut _hint);
                        }
                        match tgt {
                            JsExportTarget::Function(fn_id) | JsExportTarget::ClassCtor(fn_id)
                                if self.peek().kind == TokenKind::LParen =>
                            {
                                self.bump(); // (
                                let mut args = Vec::new();
                                while self.peek().kind != TokenKind::RParen
                                    && self.peek().kind != TokenKind::Eof
                                {
                                    args.push(self.parse_expr()?);
                                    if self.peek().kind == TokenKind::Comma {
                                        self.bump();
                                    } else {
                                        break;
                                    }
                                }
                                self.expect_kind(&TokenKind::RParen)?;
                                return Ok(Some(ExprIr::JsModuleCall {
                                    fn_id: *fn_id,
                                    args,
                                }));
                            }
                            JsExportTarget::Function(fn_id) | JsExportTarget::ClassCtor(fn_id) => {
                                return Ok(Some(ExprIr::Literal(StateValue::Text(format!(
                                    "__ping_fn__:{fn_id}"
                                )))));
                            }
                            JsExportTarget::Const(val) => {
                                let vs = val.display();
                                if let Some(fid) = vs
                                    .strip_prefix("__ping_fn__:")
                                    .or_else(|| vs.strip_prefix("__pn_fn:"))
                                    .and_then(|r| r.split([':', '@']).next())
                                    .and_then(|n| n.parse::<usize>().ok())
                                {
                                    if self.peek().kind == TokenKind::LParen {
                                        self.bump();
                                        let mut args = Vec::new();
                                        while self.peek().kind != TokenKind::RParen
                                            && self.peek().kind != TokenKind::Eof
                                        {
                                            args.push(self.parse_expr()?);
                                            if self.peek().kind == TokenKind::Comma {
                                                self.bump();
                                            } else {
                                                break;
                                            }
                                        }
                                        self.expect_kind(&TokenKind::RParen)?;
                                        return Ok(Some(ExprIr::JsModuleCall { fn_id: fid, args }));
                                    }
                                    return Ok(Some(ExprIr::Literal(StateValue::Text(format!(
                                        "__ping_fn__:{fid}"
                                    )))));
                                }
                                return Ok(Some(ExprIr::Literal(val.clone())));
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        if let Some(&fn_id) = self.js_fn_vars.get(id) {
            if self.looks_like_ts_type_args_before_lparen() {
                let mut _hint = false;
                self.skip_generic_angle_brackets(&mut _hint);
            }
            if self.peek().kind == TokenKind::LParen {
                self.bump(); // (
                let mut args = Vec::new();
                while self.peek().kind != TokenKind::RParen && self.peek().kind != TokenKind::Eof {
                    args.push(self.parse_expr()?);
                    if self.peek().kind == TokenKind::Comma {
                        self.bump();
                    } else {
                        break;
                    }
                }
                self.expect_kind(&TokenKind::RParen)?;
                return Ok(Some(ExprIr::JsModuleCall { fn_id, args }));
            } else if self.peek().kind != TokenKind::Dot {
                return Ok(Some(ExprIr::Literal(StateValue::Text(format!(
                    "__ping_fn__:{fn_id}"
                )))));
            }
        }
        if let Some(val) = self.js_const_vars.get(id).cloned() {
            let vs = val.display();
            if let Some(fid) = vs
                .strip_prefix("__ping_fn__:")
                .or_else(|| vs.strip_prefix("__pn_fn:"))
                .and_then(|r| r.split([':', '@']).next())
                .and_then(|n| n.parse::<usize>().ok())
            {
                if self.peek().kind == TokenKind::LParen {
                    self.bump();
                    let mut args = Vec::new();
                    while self.peek().kind != TokenKind::RParen
                        && self.peek().kind != TokenKind::Eof
                    {
                        args.push(self.parse_expr()?);
                        if self.peek().kind == TokenKind::Comma {
                            self.bump();
                        } else {
                            break;
                        }
                    }
                    self.expect_kind(&TokenKind::RParen)?;
                    return Ok(Some(ExprIr::JsModuleCall { fn_id: fid, args }));
                }
            }
            return Ok(Some(ExprIr::Literal(val)));
        }
        if !matches!(self.peek().kind, TokenKind::Dot | TokenKind::LParen) {
            if self.npm_ctx.socket_io_vars.contains(id)
                || self.npm_ctx.axios_vars.contains_key(id)
                || self.npm_ctx.zustand_create_vars.contains(id)
            {
                return Ok(Some(ExprIr::Literal(StateValue::Text(
                    "__pn_builtin:adapter".into(),
                ))));
            }
            if self.npm_ctx.zod_vars.contains(id) || self.js_ns_vars.contains_key(id) {
                return Ok(Some(ExprIr::Literal(StateValue::Object(BTreeMap::new()))));
            }
        }

        Ok(None)
    }

    fn try_skip_npm_side_effect_stmt(&mut self) -> bool {
        let TokenKind::Ident(id) = self.peek().kind.clone() else {
            return false;
        };
        let is_axios_interceptor = self.npm_ctx.axios_vars.contains_key(&id)
            && self.peek_n(1).kind == TokenKind::Dot
            && matches!(&self.peek_n(2).kind, TokenKind::Ident(m) if m == "interceptors" || m == "defaults");
        let is_zustand_subscribe = self.npm_ctx.zustand_stores.contains_key(&id)
            && self.peek_n(1).kind == TokenKind::Dot
            && matches!(&self.peek_n(2).kind, TokenKind::Ident(m) if m == "subscribe");
        if !is_axios_interceptor && !is_zustand_subscribe {
            return false;
        }
        self.skip_statement();
        true
    }

    fn try_parse_rhf_register_call(
        &mut self,
        reg_fn: &str,
    ) -> Option<(String, usize, usize, RhfRule)> {
        if !self
            .npm_ctx
            .rhf_forms
            .iter()
            .any(|f| f.register_var.as_deref() == Some(reg_fn))
        {
            return None;
        }
        self.bump(); // register
        if self.peek().kind != TokenKind::LParen {
            return None;
        }
        self.bump(); // (
        let field = match self.bump().kind {
            TokenKind::StringLit(s) => s,
            _ => return None,
        };
        let mut rule = RhfRule::default();
        if self.peek().kind == TokenKind::Comma {
            self.bump();
            if let Ok(ExprIr::ObjectLit(entries)) = self.parse_expr() {
                for ent in entries {
                    if let ObjectEntryIr::Prop(k, ExprIr::Literal(v)) = ent {
                        match k.as_str() {
                            "required" => rule.required = v.as_bool() || !v.display().is_empty(),
                            "minLength" => rule.min_length = Some(v.as_i64().max(1) as usize),
                            _ => {}
                        }
                    }
                }
            }
        }
        let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);

        if self.npm_ctx.rhf_forms.is_empty() {
            self.npm_ctx.rhf_forms.push(RhfFormDef::default());
        }
        let (vslot, eslot) = {
            let existing_v = self.npm_ctx.rhf_forms[0].field_slots.get(&field).copied();
            let existing_e = self.npm_ctx.rhf_forms[0].error_slots.get(&field).copied();
            let vslot = existing_v.unwrap_or_else(|| {
                let s = self.states.len();
                let def = self.npm_ctx.rhf_forms[0]
                    .default_values
                    .get(&field)
                    .cloned()
                    .unwrap_or_default();
                self.states.push(StateHookIr {
                    slot: s,
                    var_name: format!("__rhf_{field}"),
                    setter_name: format!("__rhf_set_{field}"),
                    initial: StateValue::Text(def),
                    initial_expr: None,
                });
                self.npm_ctx.rhf_forms[0]
                    .field_slots
                    .insert(field.clone(), s);
                s
            });
            let eslot = existing_e.unwrap_or_else(|| {
                let s = self.states.len();
                self.states.push(StateHookIr {
                    slot: s,
                    var_name: format!("__rhf_err_{field}"),
                    setter_name: format!("__rhf_set_err_{field}"),
                    initial: StateValue::Text(String::new()),
                    initial_expr: None,
                });
                self.npm_ctx.rhf_forms[0]
                    .error_slots
                    .insert(field.clone(), s);
                s
            });
            self.npm_ctx.rhf_forms[0]
                .rules
                .insert(field.clone(), rule.clone());
            (vslot, eslot)
        };
        Some((field, vslot, eslot, rule))
    }

    fn build_rhf_submit_actions(
        &self,
        on_valid_actions: Vec<HandlerActionIr>,
    ) -> Vec<HandlerActionIr> {
        let Some(form) = self.npm_ctx.rhf_forms.first() else {
            return on_valid_actions;
        };
        let mut out = Vec::new();
        let mut all_valid_cond: Option<ExprIr> = None;

        for (field, rule) in &form.rules {
            let Some(&vslot) = form.field_slots.get(field) else {
                continue;
            };
            let Some(&eslot) = form.error_slots.get(field) else {
                continue;
            };
            let mut field_invalid_cond: Option<ExprIr> = None;
            let mut err_msg = format!("{field} is invalid");

            if rule.required {
                let empty_cond = ExprIr::Binary {
                    op: BinOp::Eq,
                    left: Box::new(ExprIr::StrLen(Box::new(ExprIr::StringMethod {
                        target: Box::new(ExprIr::StateRef(vslot)),
                        kind: StringMethodKind::Trim,
                        args: Vec::new(),
                    }))),
                    right: Box::new(ExprIr::Literal(StateValue::Int(0))),
                };
                err_msg = format!("{field} is required");
                field_invalid_cond = Some(empty_cond);
            }
            if let Some(min_len) = rule.min_length {
                let short_cond = ExprIr::Binary {
                    op: BinOp::Lt,
                    left: Box::new(ExprIr::StrLen(Box::new(ExprIr::StateRef(vslot)))),
                    right: Box::new(ExprIr::Literal(StateValue::Int(min_len as i64))),
                };
                if field_invalid_cond.is_none() {
                    err_msg = format!("{field} must be at least {min_len} chars");
                }
                field_invalid_cond = Some(match field_invalid_cond {
                    Some(prev) => ExprIr::Binary {
                        op: BinOp::Or,
                        left: Box::new(prev),
                        right: Box::new(short_cond),
                    },
                    None => short_cond,
                });
            }

            if let Some(inv_cond) = field_invalid_cond {
                out.push(HandlerActionIr::If {
                    cond: inv_cond.clone(),
                    then_actions: vec![HandlerActionIr::SetState {
                        slot: eslot,
                        value: ExprIr::Literal(StateValue::Text(err_msg)),
                    }],
                    else_actions: vec![HandlerActionIr::SetState {
                        slot: eslot,
                        value: ExprIr::Literal(StateValue::Text(String::new())),
                    }],
                });
                let valid_field = ExprIr::UnaryNot(Box::new(inv_cond));
                all_valid_cond = Some(match all_valid_cond {
                    Some(prev) => ExprIr::Binary {
                        op: BinOp::And,
                        left: Box::new(prev),
                        right: Box::new(valid_field),
                    },
                    None => valid_field,
                });
            }
        }

        if let Some(valid_cond) = all_valid_cond {
            if !on_valid_actions.is_empty() {
                out.push(HandlerActionIr::If {
                    cond: valid_cond,
                    then_actions: on_valid_actions,
                    else_actions: Vec::new(),
                });
            }
        } else {
            out.extend(on_valid_actions);
        }
        out
    }

    fn looks_like_jsx_fn_src(src: &str) -> bool {
        let bytes = src.as_bytes();
        let mut i = 0usize;
        let mut quote: Option<u8> = None;
        while i < bytes.len() {
            let b = bytes[i];
            if let Some(q) = quote {
                if b == b'\\' {
                    i += 2;
                    continue;
                }
                if b == q {
                    quote = None;
                }
                i += 1;
                continue;
            }
            if matches!(b, b'"' | b'\'' | b'`') {
                quote = Some(b);
                i += 1;
                continue;
            }
            if bytes[i..].starts_with(b"</") || bytes[i..].starts_with(b"/>") {
                return true;
            }
            i += 1;
        }
        false
    }

    fn references_handler_or_arrow(&self, _id: &str) -> Option<ExprIr> {
        None
    }

    fn try_expect_ident(&mut self) -> Option<String> {
        if let TokenKind::Ident(s) = self.peek().kind.clone() {
            self.bump();
            Some(s)
        } else {
            None
        }
    }

    fn looks_like_ts_type_args_before_lparen(&self) -> bool {
        if self.peek().kind != TokenKind::LAngle {
            return false;
        }
        let mut depth = 0usize;
        let mut i = 0usize;
        while i < 64 {
            match self.peek_n(i).kind {
                TokenKind::Eof => return false,
                TokenKind::LAngle => depth += 1,
                TokenKind::RAngle => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return self.peek_n(i + 1).kind == TokenKind::LParen;
                    }
                }
                TokenKind::Plus
                | TokenKind::Minus
                | TokenKind::Star
                | TokenKind::Slash
                | TokenKind::AndAnd
                | TokenKind::OrOr
                | TokenKind::Semicolon => return false,
                _ => {}
            }
            i += 1;
        }
        false
    }

    fn looks_like_paren_arrow(&self) -> bool {
        if self.peek().kind != TokenKind::LParen {
            return false;
        }
        let mut depth = 0usize;
        let mut i = 0usize;
        while i < 64 {
            match self.peek_n(i).kind {
                TokenKind::Eof => return false,
                TokenKind::LParen => depth += 1,
                TokenKind::RParen => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        if self.peek_n(i + 1).kind == TokenKind::Arrow {
                            return true;
                        }
                        if self.peek_n(i + 1).kind == TokenKind::Colon {
                            let mut j = i + 2;
                            while j < i + 24 {
                                match self.peek_n(j).kind {
                                    TokenKind::Arrow => return true,
                                    TokenKind::Semicolon | TokenKind::Eof => return false,
                                    _ => {}
                                }
                                j += 1;
                            }
                        }
                        return false;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        false
    }

    fn skip_inline_arrow_body(&mut self) {
        if self.peek().kind == TokenKind::LBrace {
            self.bump();
            let _ = self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace);
            return;
        }
        let mut p = 0usize;
        let mut b = 0usize;
        let mut br = 0usize;
        while self.peek().kind != TokenKind::Eof {
            match self.peek().kind {
                TokenKind::LParen => p += 1,
                TokenKind::RParen => {
                    if p == 0 && b == 0 && br == 0 {
                        break;
                    }
                    p = p.saturating_sub(1);
                }
                TokenKind::LBracket => b += 1,
                TokenKind::RBracket => {
                    if p == 0 && b == 0 && br == 0 {
                        break;
                    }
                    b = b.saturating_sub(1);
                }
                TokenKind::LBrace => br += 1,
                TokenKind::RBrace => {
                    if p == 0 && b == 0 && br == 0 {
                        break;
                    }
                    br = br.saturating_sub(1);
                }
                TokenKind::Comma | TokenKind::Semicolon if p == 0 && b == 0 && br == 0 => break,
                _ => {}
            }
            self.bump();
        }
    }

    fn compile_inline_lambda_src(&mut self, slice: &str) -> Option<usize> {
        let known_fns: BTreeMap<String, usize> = self
            .js_fn_vars
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        let known_consts: BTreeMap<String, StateValue> = self
            .js_const_vars
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        self.js_session
            .compile_inline_js_lambda(slice, &known_fns, &known_consts)
    }

    fn parse_external_react_component_jsx(
        &mut self,
        raw_tag: &str,
    ) -> Result<JsxNodeIr, CompileError> {
        let mut render_jsx: Option<JsxNodeIr> = None;
        let mut fallback_text: Option<String> = None;
        let mut portal_on_dismiss: Option<u32> = None;
        let mut prop_entries: Vec<ObjectEntryIr> = Vec::new();
        let mut root_open_expr: Option<ExprIr> = None;
        let mut root_default_open: Option<bool> = None;
        let mut root_setter_slot: Option<usize> = None;
        let mut root_extra_close_actions: Vec<HandlerActionIr> = Vec::new();
        while self.peek().kind != TokenKind::RAngle
            && !(self.peek().kind == TokenKind::Slash && self.peek_n(1).kind == TokenKind::RAngle)
        {
            if self.peek().kind == TokenKind::Eof {
                return Err(self.err(format!("Unexpected EOF inside <{raw_tag}> JSX tag")));
            }
            if self.peek().kind == TokenKind::LBrace && self.peek_n(1).kind == TokenKind::DotDotDot
            {
                self.bump();
                let _ = self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace);
                continue;
            }
            let attr = self.parse_jsx_attr_name()?;
            if self.peek().kind == TokenKind::Equal {
                self.bump();
                if let TokenKind::StringLit(s) = self.peek().kind.clone() {
                    self.bump();
                    if attr == "defaultMessage" {
                        fallback_text = Some(s.clone());
                    }
                    prop_entries.push(ObjectEntryIr::Prop(
                        attr,
                        ExprIr::Literal(StateValue::Text(s)),
                    ));
                } else if self.peek().kind == TokenKind::LBrace {
                    self.bump();
                    let save_attr = self.pos;
                    if (raw_tag == "Portal" || raw_tag.ends_with(".Portal"))
                        && (attr == "onDismiss" || attr == "onEscapeKeyDown")
                    {
                        if let Ok(ev_id) = self.parse_event_handler_attr() {
                            portal_on_dismiss = Some(ev_id);
                            let _ = self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace);
                            continue;
                        }
                        self.pos = save_attr;
                    }
                    if raw_tag.ends_with(".Root") && (attr == "onOpenChange" || attr == "onClose") {
                        if let TokenKind::Ident(setter) = self.peek().kind.clone() {
                            if self.peek_n(1).kind == TokenKind::RBrace {
                                if let Some(slot) = self
                                    .states
                                    .iter()
                                    .find(|s| s.setter_name == setter)
                                    .map(|s| s.slot)
                                {
                                    self.bump();
                                    root_setter_slot = Some(slot);
                                    let _ =
                                        self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace);
                                    continue;
                                }
                            }
                        }
                        self.pos = save_attr;
                        if let Ok(ev_id) = self.parse_event_handler_attr() {
                            if let Some(ev) = self.events.iter().find(|e| e.id == ev_id) {
                                root_extra_close_actions = ev.actions.clone();
                            }
                            let _ = self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace);
                            continue;
                        }
                        self.pos = save_attr;
                    }
                    if (attr == "render" || attr == "fallback") && self.looks_like_paren_arrow() {
                        self.bump(); // (
                        let _ = self.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                        if self.peek().kind == TokenKind::Arrow {
                            self.bump();
                            let hp = self.peek().kind == TokenKind::LParen;
                            if hp {
                                self.bump();
                            }
                            if self.peek().kind == TokenKind::LAngle {
                                if let Ok(node) = self.parse_jsx_element() {
                                    if attr == "render" {
                                        render_jsx = Some(node);
                                    }
                                }
                            }
                            if hp && self.peek().kind == TokenKind::RParen {
                                self.bump();
                            }
                            let _ = self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace);
                            continue;
                        }
                    }
                    self.pos = save_attr;
                    if let Ok(e) = self.parse_expr() {
                        if raw_tag.ends_with(".Root") && attr == "open" {
                            root_open_expr = Some(e.clone());
                        } else if raw_tag.ends_with(".Root") && attr == "defaultOpen" {
                            if let ExprIr::Literal(StateValue::Bool(b)) = e {
                                root_default_open = Some(b);
                            }
                        }
                        prop_entries.push(ObjectEntryIr::Prop(attr, e));
                    }
                    let _ = self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace);
                } else {
                    self.bump();
                }
            } else {
                if raw_tag.ends_with(".Root") && attr == "defaultOpen" {
                    root_default_open = Some(true);
                }
                prop_entries.push(ObjectEntryIr::Prop(
                    attr,
                    ExprIr::Literal(StateValue::Bool(true)),
                ));
            }
        }
        let pushed_ctx = if raw_tag.ends_with(".Root") {
            let (open_expr, open_actions, close_actions) = if let Some(oe) = root_open_expr {
                let (oa, ca) = if let Some(slot) = root_setter_slot {
                    (
                        vec![HandlerActionIr::SetState {
                            slot,
                            value: ExprIr::Literal(StateValue::Bool(true)),
                        }],
                        vec![HandlerActionIr::SetState {
                            slot,
                            value: ExprIr::Literal(StateValue::Bool(false)),
                        }],
                    )
                } else {
                    (Vec::new(), root_extra_close_actions)
                };
                (oe, oa, ca)
            } else {
                let init_b = root_default_open.unwrap_or(false);
                let slot = self.alloc_hidden_slot("compound_open");
                if let Some(st) = self.states.get_mut(slot) {
                    st.initial = StateValue::Bool(init_b);
                }
                (
                    ExprIr::StateRef(slot),
                    vec![HandlerActionIr::SetState {
                        slot,
                        value: ExprIr::Literal(StateValue::Bool(true)),
                    }],
                    vec![HandlerActionIr::SetState {
                        slot,
                        value: ExprIr::Literal(StateValue::Bool(false)),
                    }],
                )
            };
            self.compound_open_stack.push(CompoundOpenCtx {
                open_expr,
                open_actions,
                close_actions,
            });
            true
        } else {
            false
        };
        let self_closing = if self.peek().kind == TokenKind::Slash {
            self.bump();
            self.expect_kind(&TokenKind::RAngle)?;
            true
        } else {
            self.expect_kind(&TokenKind::RAngle)?;
            false
        };
        let mut children = Vec::new();
        let mut direct_text = String::new();
        if !self_closing {
            while !(self.peek().kind == TokenKind::LAngle
                && self.peek_n(1).kind == TokenKind::Slash)
                && self.peek().kind != TokenKind::Eof
            {
                if self.peek().kind == TokenKind::LAngle {
                    children.push(self.parse_jsx_element()?);
                } else if self.peek().kind == TokenKind::LBrace {
                    self.bump();
                    let _ = self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace);
                } else {
                    let t = self.bump();
                    if let TokenKind::Ident(s) | TokenKind::StringLit(s) = t.kind {
                        if !direct_text.is_empty() {
                            direct_text.push(' ');
                        }
                        direct_text.push_str(&s);
                    }
                }
            }
            if self.peek().kind == TokenKind::LAngle && self.peek_n(1).kind == TokenKind::Slash {
                self.bump();
                self.bump();
                while self.peek().kind != TokenKind::RAngle && self.peek().kind != TokenKind::Eof {
                    self.bump();
                }
                if self.peek().kind == TokenKind::RAngle {
                    self.bump();
                }
            }
        }
        if pushed_ctx {
            self.compound_open_stack.pop();
        }
        let active_ctx = self.compound_open_stack.last().cloned();
        let mut text_segments = Vec::new();
        if let Some(rnode) = render_jsx {
            children.push(rnode);
        } else if children.is_empty() {
            if let Some(&fid) = self.js_fn_vars.get(raw_tag) {
                let call_expr = ExprIr::JsModuleCall {
                    fn_id: fid,
                    args: vec![ExprIr::ObjectLit(prop_entries.clone())],
                };
                if let Some(fb) = fallback_text {
                    text_segments.push(TextSegmentIr::Expr(ExprIr::Nullish {
                        left: Box::new(call_expr),
                        right: Box::new(ExprIr::Literal(StateValue::Text(fb))),
                    }));
                } else {
                    text_segments.push(TextSegmentIr::Expr(call_expr));
                }
            } else if let Some(fb) = fallback_text {
                text_segments.push(TextSegmentIr::Literal(fb));
            } else if !direct_text.is_empty() {
                text_segments.push(TextSegmentIr::Literal(direct_text));
            }
        }
        let is_trigger = raw_tag.ends_with(".Trigger");
        let is_close = raw_tag.ends_with(".Close");
        let mut on_click_ev = None;
        let mut node_tag_override = None;
        if let Some(ref ctx) = active_ctx {
            if is_trigger && !ctx.open_actions.is_empty() {
                let ev_id = self.push_synthetic_event(ctx.open_actions.clone());
                if let Some(btn) = children
                    .iter_mut()
                    .find(|c| (c.tag == "button" || c.tag == "a") && c.on_click.is_none())
                {
                    btn.on_click = Some(ev_id);
                } else {
                    node_tag_override = Some("button".to_string());
                    on_click_ev = Some(ev_id);
                }
            } else if is_close && !ctx.close_actions.is_empty() {
                let ev_id = self.push_synthetic_event(ctx.close_actions.clone());
                if let Some(btn) = children
                    .iter_mut()
                    .find(|c| (c.tag == "button" || c.tag == "a") && c.on_click.is_none())
                {
                    btn.on_click = Some(ev_id);
                } else {
                    node_tag_override = Some("button".to_string());
                    on_click_ev = Some(ev_id);
                }
            }
        }
        let is_portal = raw_tag == "Portal" || raw_tag.ends_with(".Portal");
        let portal_dom_id = prop_entries.iter().find_map(|e| match e {
            ObjectEntryIr::Prop(k, ExprIr::Literal(StateValue::Text(v))) if k == "id" => {
                Some(v.clone())
            }
            _ => None,
        });
        let portal_kind = prop_entries
            .iter()
            .find_map(|e| match e {
                ObjectEntryIr::Prop(k, ExprIr::Literal(StateValue::Text(v))) if k == "kind" => {
                    Some(v.clone())
                }
                _ => None,
            })
            .unwrap_or_else(|| "portal".into());
        let portal_trap_focus = !prop_entries.iter().any(|e| {
            matches!(
                e,
                ObjectEntryIr::Prop(k, ExprIr::Literal(StateValue::Bool(false)))
                    if k == "trapFocus"
            )
        });
        let mut condition = None;
        if is_portal {
            if let Some(ref ctx) = active_ctx {
                condition = Some(ctx.open_expr.clone());
                if portal_on_dismiss.is_none() && !ctx.close_actions.is_empty() {
                    portal_on_dismiss = Some(self.push_synthetic_event(ctx.close_actions.clone()));
                }
            }
        }
        let portal_meta = if is_portal {
            Some(crate::ir::PortalMetaIr {
                kind: portal_kind,
                layer: 50,
                trap_focus: portal_trap_focus,
                close_on_escape: true,
                close_on_outside_click: true,
                on_dismiss: portal_on_dismiss,
            })
        } else {
            None
        };
        let node_id = self.next_node_id;
        self.next_node_id += 1;
        Ok(JsxNodeIr {
            id: node_id,
            dom_id: portal_dom_id,
            key_expr: None,
            tag: if let Some(t) = node_tag_override {
                t
            } else if is_portal {
                "portal".into()
            } else {
                "__fragment__".into()
            },
            class_name: if is_portal {
                "fixed inset-0 z-50".into()
            } else {
                String::new()
            },
            class_segments: Vec::new(),
            on_click: on_click_ev,
            input_slot: None,
            on_change: None,
            on_submit: None,
            is_password: false,
            placeholder: None,
            navigate_to: None,
            navigate_href: Vec::new(),
            image_src: Vec::new(),
            svg_markup: None,
            condition,
            repeat: None,
            system_bar: None,
            portal: portal_meta,
            virtual_list: None,
            text_segments,
            children,
        })
    }

    fn parse_styled_component_jsx(
        &mut self,
        raw_tag: &str,
        html_tag: &str,
        base_class: &str,
    ) -> Result<JsxNodeIr, CompileError> {
        let mut class_name = base_class.to_string();
        let mut dom_id = None;
        while self.peek().kind != TokenKind::RAngle
            && !(self.peek().kind == TokenKind::Slash && self.peek_n(1).kind == TokenKind::RAngle)
        {
            if self.peek().kind == TokenKind::Eof {
                return Err(self.err(format!("Unexpected EOF inside <{raw_tag}> JSX tag")));
            }
            let attr = self.parse_jsx_attr_name()?;
            if self.peek().kind == TokenKind::Equal {
                self.bump();
                if let TokenKind::StringLit(s) = self.peek().kind.clone() {
                    self.bump();
                    if attr == "className" {
                        if !class_name.is_empty() {
                            class_name.push(' ');
                        }
                        class_name.push_str(&s);
                    } else if attr == "id" {
                        dom_id = Some(s);
                    }
                } else if self.peek().kind == TokenKind::LBrace {
                    self.bump();
                    let _ = self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace);
                } else {
                    self.bump();
                }
            }
        }
        let self_closing = if self.peek().kind == TokenKind::Slash {
            self.bump();
            self.expect_kind(&TokenKind::RAngle)?;
            true
        } else {
            self.expect_kind(&TokenKind::RAngle)?;
            false
        };
        let mut children = Vec::new();
        if !self_closing {
            while !(self.peek().kind == TokenKind::LAngle
                && self.peek_n(1).kind == TokenKind::Slash)
                && self.peek().kind != TokenKind::Eof
            {
                if self.peek().kind == TokenKind::LAngle {
                    children.push(self.parse_jsx_element()?);
                } else if self.peek().kind == TokenKind::LBrace {
                    self.bump();
                    let _ = self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace);
                } else {
                    self.bump();
                }
            }
            if self.peek().kind == TokenKind::LAngle && self.peek_n(1).kind == TokenKind::Slash {
                self.bump();
                self.bump();
                while self.peek().kind != TokenKind::RAngle && self.peek().kind != TokenKind::Eof {
                    self.bump();
                }
                if self.peek().kind == TokenKind::RAngle {
                    self.bump();
                }
            }
        }
        let node_id = self.next_node_id;
        self.next_node_id += 1;
        Ok(JsxNodeIr {
            id: node_id,
            dom_id,
            key_expr: None,
            tag: html_tag.to_string(),
            class_name,
            class_segments: Vec::new(),
            on_click: None,
            input_slot: None,
            on_change: None,
            on_submit: None,
            is_password: false,
            placeholder: None,
            navigate_to: None,
            navigate_href: Vec::new(),
            image_src: Vec::new(),
            svg_markup: None,
            condition: None,
            repeat: None,
            system_bar: None,
            portal: None,
            virtual_list: None,
            text_segments: Vec::new(),
            children,
        })
    }

    fn parse_react_icon_jsx(&mut self, icon_name: &str) -> Result<JsxNodeIr, CompileError> {
        let mut size_px = String::from("20");
        let mut color = String::from("#0F172A");
        let mut class_name = String::new();

        while self.peek().kind != TokenKind::RAngle
            && !(self.peek().kind == TokenKind::Slash && self.peek_n(1).kind == TokenKind::RAngle)
        {
            if self.peek().kind == TokenKind::Eof {
                return Err(self.err("Unexpected EOF inside react-icons JSX tag"));
            }
            let attr = self.parse_jsx_attr_name()?;
            if self.peek().kind == TokenKind::Equal {
                self.bump();
                match self.peek().kind.clone() {
                    TokenKind::StringLit(s) => {
                        self.bump();
                        match attr.as_str() {
                            "color" => color = s,
                            "className" => class_name = s,
                            "size" => size_px = s,
                            _ => {}
                        }
                    }
                    TokenKind::LBrace => {
                        self.bump();
                        if attr == "size" {
                            if let Ok(ExprIr::Literal(v)) = self.parse_expr() {
                                size_px = v.as_i64().max(8).to_string();
                            }
                        } else if attr == "color" {
                            if let Ok(ExprIr::Literal(StateValue::Text(c))) = self.parse_expr() {
                                color = c;
                            }
                        }
                        self.skip_balanced(TokenKind::LBrace, TokenKind::RBrace)?;
                    }
                    _ => {
                        self.bump();
                    }
                }
            }
        }
        if self.peek().kind == TokenKind::Slash {
            self.bump();
            self.expect_kind(&TokenKind::RAngle)?;
        } else {
            self.expect_kind(&TokenKind::RAngle)?;
            let _ = self.skip_balanced(TokenKind::LAngle, TokenKind::RAngle);
        }

        let size_cls = format!("w-[{size_px}px] h-[{size_px}px]");
        let final_class = if class_name.trim().is_empty() {
            size_cls
        } else {
            format!("{size_cls} {class_name}")
        };
        let id = self.next_node_id;
        self.next_node_id += 1;
        let svg_markup = self
            .file_path
            .as_deref()
            .and_then(|fp| {
                self.icon_import_sources
                    .get(icon_name)
                    .cloned()
                    .and_then(|spec| {
                        self.js_session
                            .resolve_icon_svg(Path::new(fp), &spec, icon_name, &color)
                    })
            })
            .unwrap_or_else(|| react_icon_svg_markup(icon_name, &color));

        Ok(JsxNodeIr {
            id,
            dom_id: None,
            key_expr: None,
            tag: "svg".into(),
            class_name: final_class,
            class_segments: Vec::new(),
            on_click: None,
            input_slot: None,
            on_change: None,
            on_submit: None,
            is_password: false,
            placeholder: None,
            navigate_to: None,
            navigate_href: Vec::new(),
            image_src: Vec::new(),
            svg_markup: Some(svg_markup),
            condition: None,
            repeat: None,
            system_bar: None,
            portal: None,
            virtual_list: None,
            text_segments: Vec::new(),
            children: Vec::new(),
        })
    }
}

fn substitute_local_var(expr: &mut ExprIr, name: &str, replacement: &ExprIr) {
    match expr {
        ExprIr::LocalVar(v) if v == name => {
            *expr = replacement.clone();
        }
        ExprIr::Literal(_)
        | ExprIr::LocalVar(_)
        | ExprIr::StateRef(_)
        | ExprIr::RefGet(_)
        | ExprIr::OsProp(_)
        | ExprIr::NativeAvailable { .. }
        | ExprIr::RouterProp(_)
        | ExprIr::RandomUuid
        | ExprIr::EventValue => {}
        ExprIr::UnaryNot(e)
        | ExprIr::UnaryNeg(e)
        | ExprIr::UnaryTypeof(e)
        | ExprIr::StrLen(e)
        | ExprIr::JsonParse(e)
        | ExprIr::JsonStringify(e)
        | ExprIr::PropAccess { target: e, .. }
        | ExprIr::ZodSafeParse { value: e, .. }
        | ExprIr::UrlProp { url: e, .. }
        | ExprIr::NativeCall { arg: e, .. } => substitute_local_var(e, name, replacement),
        ExprIr::LodashOp { arg, extra, .. } => {
            substitute_local_var(arg, name, replacement);
            for a in extra {
                substitute_local_var(a, name, replacement);
            }
        }
        ExprIr::Binary { left, right, .. } => {
            substitute_local_var(left, name, replacement);
            substitute_local_var(right, name, replacement);
        }
        ExprIr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            substitute_local_var(cond, name, replacement);
            substitute_local_var(then_expr, name, replacement);
            substitute_local_var(else_expr, name, replacement);
        }
        ExprIr::Nullish { left, right } => {
            substitute_local_var(left, name, replacement);
            substitute_local_var(right, name, replacement);
        }
        ExprIr::StorGet { key, default } => {
            substitute_local_var(key, name, replacement);
            substitute_local_var(default, name, replacement);
        }
        ExprIr::StorHas { key } => substitute_local_var(key, name, replacement),
        ExprIr::ArrayLit(items) => {
            for i in items {
                match i {
                    ArrayItemIr::Value(e) | ArrayItemIr::Spread(e) => {
                        substitute_local_var(e, name, replacement)
                    }
                }
            }
        }
        ExprIr::ObjectLit(entries) => {
            for ent in entries {
                match ent {
                    ObjectEntryIr::Prop(_, e) | ObjectEntryIr::Spread(e) => {
                        substitute_local_var(e, name, replacement)
                    }
                }
            }
        }
        ExprIr::IndexAccess { target, index } => {
            substitute_local_var(target, name, replacement);
            substitute_local_var(index, name, replacement);
        }
        ExprIr::ArrayMethod {
            target,
            body,
            initial,
            ..
        } => {
            substitute_local_var(target, name, replacement);
            substitute_local_var(body, name, replacement);
            if let Some(init) = initial {
                substitute_local_var(init, name, replacement);
            }
        }
        ExprIr::StringMethod { target, args, .. } => {
            substitute_local_var(target, name, replacement);
            for a in args {
                substitute_local_var(a, name, replacement);
            }
        }
        ExprIr::Template(segs) => {
            for seg in segs {
                if let TextSegmentIr::Expr(e) = seg {
                    substitute_local_var(e, name, replacement);
                }
            }
        }
        ExprIr::JsModuleCall { args, .. } | ExprIr::JsBuiltinCall { args, .. } => {
            for a in args {
                substitute_local_var(a, name, replacement);
            }
        }
        ExprIr::WindowObj | ExprIr::DocumentObj => {}
        ExprIr::InstanceofError(e) => substitute_local_var(e, name, replacement),
        ExprIr::RegexReplace {
            target,
            replacement: repl_expr,
            ..
        } => {
            substitute_local_var(target, name, replacement);
            substitute_local_var(repl_expr, name, replacement);
        }
        ExprIr::RazorpayNew { options, .. } => substitute_local_var(options, name, replacement),
        ExprIr::DateMethod { target, args, .. } | ExprIr::JsMethodCall { target, args, .. } => {
            substitute_local_var(target, name, replacement);
            for a in args {
                substitute_local_var(a, name, replacement);
            }
        }
    }
}

fn pingnative_compiler_eval_literal(expr: &ExprIr) -> Option<StateValue> {
    match expr {
        ExprIr::Literal(v) => Some(v.clone()),
        ExprIr::ArrayLit(items) => {
            let mut out = Vec::new();
            for item in items {
                match item {
                    ArrayItemIr::Value(e) => out.push(pingnative_compiler_eval_literal(e)?),
                    ArrayItemIr::Spread(e) => {
                        if let StateValue::Array(arr) = pingnative_compiler_eval_literal(e)? {
                            out.extend(arr);
                        } else {
                            return None;
                        }
                    }
                }
            }
            Some(StateValue::Array(out))
        }
        ExprIr::ObjectLit(entries) => {
            let mut map = BTreeMap::new();
            for entry in entries {
                match entry {
                    ObjectEntryIr::Prop(k, e) => {
                        map.insert(k.clone(), pingnative_compiler_eval_literal(e)?);
                    }
                    ObjectEntryIr::Spread(e) => {
                        if let StateValue::Object(other) = pingnative_compiler_eval_literal(e)? {
                            for (k, v) in other {
                                map.insert(k, v);
                            }
                        } else {
                            return None;
                        }
                    }
                }
            }
            Some(StateValue::Object(map))
        }
        _ => None,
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

fn try_parse_const_component(
    scanner: &mut Parser<'_>,
    src: &str,
    tokens: &[Token],
    out: &mut LoadedImports,
) {
    let saved = scanner.pos;
    if let Ok(comp_name) = scanner.expect_ident() {
        if scanner.peek().kind == TokenKind::Equal {
            scanner.bump();
            let is_fwd = scanner.eat_ident("forwardRef")
                || (scanner.eat_ident("React") && scanner.peek().kind == TokenKind::Dot && {
                    scanner.bump();
                    scanner.eat_ident("forwardRef")
                });
            if is_fwd {
                scanner.skip_generic_angle_brackets(&mut false);
                if scanner.peek().kind == TokenKind::LParen {
                    scanner.bump();
                    let _ = scanner.eat_ident("function");
                    let _ = scanner.expect_ident();
                    if scanner.peek().kind == TokenKind::LParen {
                        scanner.bump();
                        let _ = scanner.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                    }
                    if scanner.peek().kind == TokenKind::Arrow {
                        scanner.bump();
                    }
                    if scanner.peek().kind == TokenKind::LBrace {
                        scanner.bump();
                        let body_start = scanner.pos;
                        let _ = scanner.skip_balanced(TokenKind::LBrace, TokenKind::RBrace);
                        let body_end = scanner.pos.saturating_sub(1);
                        if tokens[body_start..body_end]
                            .iter()
                            .any(|t| matches!(&t.kind, TokenKind::LAngle))
                        {
                            out.components.insert(
                                comp_name.clone(),
                                LoadedComponent {
                                    name: comp_name,
                                    src: src.to_string(),
                                    tokens: tokens.to_vec(),
                                    body_start,
                                    params: vec!["props".into(), "ref".into()],
                                },
                            );
                        }
                        let _ = scanner.skip_balanced(TokenKind::LParen, TokenKind::RParen);
                        return;
                    }
                }
            }
        }
    }
    scanner.pos = saved;
    scanner.try_parse_array_const();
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
        local_vars: HashSet::new(),
        contexts: HashMap::new(),
        reducers: HashMap::new(),
        router_vars: HashSet::new(),
        params_vars: HashSet::new(),
        search_params_vars: HashSet::new(),
        active_catch_stack: Vec::new(),
        imported_components: HashMap::new(),
        imported_hooks: HashMap::new(),
        npm_ctx: NpmAdapterContext::default(),
        js_session: JsCompilerSession::new(None),
        js_fn_vars: HashMap::new(),
        js_const_vars: HashMap::new(),
        js_ns_vars: HashMap::new(),
        icon_import_sources: HashMap::new(),
        rhf_pending_submits: HashMap::new(),
        compound_open_stack: Vec::new(),
        styled_components: HashMap::new(),
        active_form_submit: None,
        event_param: None,
        states: Vec::new(),
        refs: Vec::new(),
        effects: Vec::new(),
        events: Vec::new(),
        next_node_id: 1,
        next_event_id: 1,
        parse_depth: 0,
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
                try_parse_const_component(&mut scanner, src, tokens, out);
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
            try_parse_const_component(&mut scanner, src, tokens, out);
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
    let mut in_type_annotation = false;
    while depth > 0 && scanner.peek().kind != TokenKind::Eof {
        match scanner.bump().kind {
            TokenKind::LParen => depth += 1,
            TokenKind::RParen => depth -= 1,
            TokenKind::Colon if depth == 1 && !capture_destructured => {
                in_type_annotation = true;
            }
            TokenKind::LBrace if depth == 1 && !capture_destructured && !in_type_annotation => {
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
        local_vars: HashSet::new(),
        contexts: HashMap::new(),
        reducers: HashMap::new(),
        router_vars: HashSet::new(),
        params_vars: HashSet::new(),
        search_params_vars: HashSet::new(),
        active_catch_stack: Vec::new(),
        imported_components: HashMap::new(),
        imported_hooks: HashMap::new(),
        npm_ctx: NpmAdapterContext::default(),
        js_session: JsCompilerSession::new(None),
        js_fn_vars: HashMap::new(),
        js_const_vars: HashMap::new(),
        js_ns_vars: HashMap::new(),
        icon_import_sources: HashMap::new(),
        rhf_pending_submits: HashMap::new(),
        compound_open_stack: Vec::new(),
        styled_components: HashMap::new(),
        active_form_submit: None,
        event_param: None,
        states: Vec::new(),
        refs: Vec::new(),
        effects: Vec::new(),
        events: Vec::new(),
        next_node_id: 1,
        next_event_id: 1,
        parse_depth: 0,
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
        let is_frag = child.tag == "__fragment__"
            && child.text_segments.is_empty()
            && child.on_click.is_none()
            && child.portal.is_none()
            && child.dom_id.is_none();
        optimize_node(&mut child, target);
        if is_frag && child.condition.is_none() && child.repeat.is_none() {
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

fn format_style_num(n: f64) -> String {
    if (n - n.round()).abs() < 1e-4 {
        format!("{}", n.round() as i64)
    } else {
        format!("{n:.3}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}

fn dim_attr_to_class(attr: &str, raw: &str) -> Option<String> {
    let prefix = if attr == "width" { "w" } else { "h" };
    format_dim_token(prefix, raw, false)
}

fn format_dim_token(prefix: &str, raw: &str, numeric_input: bool) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.eq_ignore_ascii_case("auto") {
        return Some(format!("{prefix}-auto"));
    }
    if trimmed == "100%" {
        return Some(format!("{prefix}-full"));
    }
    if trimmed.ends_with('%') || trimmed.ends_with("px") {
        return Some(format!("{prefix}-[{trimmed}]"));
    }
    if numeric_input || trimmed.parse::<f32>().is_ok() {
        return Some(format!("{prefix}-[{trimmed}px]"));
    }
    None
}

fn format_len_px_token(prefix: &str, v: &str, is_num: bool) -> Option<String> {
    if is_num || v.parse::<f32>().is_ok() {
        Some(format!("{prefix}-[{v}px]"))
    } else if v.ends_with("px") || v.ends_with('%') {
        Some(format!("{prefix}-[{v}]"))
    } else {
        None
    }
}

fn inline_style_prop_to_class(key: &str, raw: &str, is_num: bool, out: &mut Vec<String>) {
    let v = raw.trim();
    if v.is_empty() {
        return;
    }
    match key {
        "width" => {
            if let Some(tok) = format_dim_token("w", v, is_num) {
                out.push(tok);
            }
        }
        "minWidth" => {
            if let Some(tok) = format_dim_token("min-w", v, is_num) {
                out.push(tok);
            }
        }
        "maxWidth" => {
            if let Some(tok) = format_dim_token("max-w", v, is_num) {
                out.push(tok);
            }
        }
        "height" => {
            if let Some(tok) = format_dim_token("h", v, is_num) {
                out.push(tok);
            }
        }
        "minHeight" => {
            if let Some(tok) = format_dim_token("min-h", v, is_num) {
                out.push(tok);
            }
        }
        "maxHeight" => {
            if let Some(tok) = format_dim_token("max-h", v, is_num) {
                out.push(tok);
            }
        }
        "borderRadius" => {
            if v == "9999px" || v == "50%" {
                out.push("rounded-full".into());
            } else if let Some(tok) = format_len_px_token("rounded", v, is_num) {
                out.push(tok);
            }
        }
        "borderWidth" => {
            if let Some(tok) = format_len_px_token("border", v, is_num) {
                out.push(tok);
            }
        }
        "borderColor" => out.push(format!("border-[{v}]")),
        "backgroundColor" => out.push(format!("bg-[{v}]")),
        "color" => out.push(format!("text-[{v}]")),
        "padding" => {
            if let Some(tok) = format_len_px_token("p", v, is_num) {
                out.push(tok);
            }
        }
        "paddingLeft" => {
            if let Some(tok) = format_len_px_token("pl", v, is_num) {
                out.push(tok);
            }
        }
        "paddingRight" => {
            if let Some(tok) = format_len_px_token("pr", v, is_num) {
                out.push(tok);
            }
        }
        "paddingTop" => {
            if let Some(tok) = format_len_px_token("pt", v, is_num) {
                out.push(tok);
            }
        }
        "paddingBottom" => {
            if let Some(tok) = format_len_px_token("pb", v, is_num) {
                out.push(tok);
            }
        }
        "paddingHorizontal" => {
            if let Some(tok) = format_len_px_token("px", v, is_num) {
                out.push(tok);
            }
        }
        "paddingVertical" => {
            if let Some(tok) = format_len_px_token("py", v, is_num) {
                out.push(tok);
            }
        }
        "margin" => {
            if let Some(tok) = format_len_px_token("m", v, is_num) {
                out.push(tok);
            }
        }
        "marginLeft" => {
            if let Some(tok) = format_len_px_token("ml", v, is_num) {
                out.push(tok);
            }
        }
        "marginRight" => {
            if let Some(tok) = format_len_px_token("mr", v, is_num) {
                out.push(tok);
            }
        }
        "marginTop" => {
            if let Some(tok) = format_len_px_token("mt", v, is_num) {
                out.push(tok);
            }
        }
        "marginBottom" => {
            if let Some(tok) = format_len_px_token("mb", v, is_num) {
                out.push(tok);
            }
        }
        "marginHorizontal" => {
            if let Some(tok) = format_len_px_token("mx", v, is_num) {
                out.push(tok);
            }
        }
        "marginVertical" => {
            if let Some(tok) = format_len_px_token("my", v, is_num) {
                out.push(tok);
            }
        }
        "gap" => {
            if let Some(tok) = format_len_px_token("gap", v, is_num) {
                out.push(tok);
            }
        }
        "fontSize" => {
            if let Some(tok) = format_len_px_token("text", v, is_num) {
                out.push(tok);
            }
        }
        "fontWeight" => {
            if matches!(v, "bold" | "700" | "800" | "900" | "600") {
                out.push("font-bold".into());
            } else if matches!(v, "normal" | "400" | "500") {
                out.push("font-normal".into());
            }
        }
        "opacity" => out.push(format!("opacity-[{v}]")),
        "display" => match v {
            "none" => out.push("hidden".into()),
            "flex" => out.push("flex".into()),
            _ => {}
        },
        "flexDirection" => match v {
            "row" => out.push("flex-row".into()),
            "column" => out.push("flex-col".into()),
            _ => {}
        },
        "alignItems" => match v {
            "center" => out.push("items-center".into()),
            "flex-start" | "start" => out.push("items-start".into()),
            "flex-end" | "end" => out.push("items-end".into()),
            _ => {}
        },
        "justifyContent" => match v {
            "center" => out.push("justify-center".into()),
            "space-between" => out.push("justify-between".into()),
            "flex-start" | "start" => out.push("justify-start".into()),
            "flex-end" | "end" => out.push("justify-end".into()),
            _ => {}
        },
        "textAlign" => match v {
            "center" => out.push("text-center".into()),
            "right" => out.push("text-right".into()),
            "left" => out.push("text-left".into()),
            _ => {}
        },
        _ => {}
    }
}
