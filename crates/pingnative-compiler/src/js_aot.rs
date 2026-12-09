//! PingJS Auto-AOT Compiler (`js_aot`): compiles arbitrary installed JS/TS `node_modules`
//! packages and local helper modules directly into AOT IR & native Rust functions,
//! plus extracts real SVG icon geometry from `react-icons` / `lucide-react` modules.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

const MAX_MODULE_DEPTH: usize = 32;
const MAX_MODULES_PER_SESSION: usize = 1000;
const MAX_MODULE_BUDGET_MS: u128 = 8_000;
const MAX_JS_PARSE_DEPTH: usize = 64;
const MAX_JS_EVAL_EXPR_DEPTH: usize = 64;

use pingnative_runtime::json::{parse_json, stringify_json};
use pingnative_runtime::web_apis::{
    is_js_date_object, js_abort_controller_new, js_array_buffer_is_view, js_array_buffer_new,
    js_array_from, js_buffer_static, js_bytes_method, js_crypto_get_random_values,
    js_data_view_call, js_data_view_new, js_date_call, js_date_new, js_date_now_ms,
    js_date_parse_ms, js_date_utc_ms, js_fetch_perform, js_get_computed_style, js_headers_call,
    js_headers_new, js_match_media, js_math_call, js_object_call, js_performance_now_ms,
    js_readable_stream_new, js_rect_from_bounds, js_reflect_call, js_regex_exec,
    js_regex_find_caps, js_regex_match, js_regex_replace, js_regex_split, js_regex_test,
    js_request_new, js_response_call, js_response_new, js_stream_call, js_transform_stream_new,
    js_typeof, js_uint8_array_new, js_url_parse_value, js_url_search_params_call,
    js_url_search_params_new, js_writable_stream_new, lodash_camel_case, lodash_capitalize,
    lodash_chunk, lodash_compact, lodash_flatten, lodash_get, lodash_group_by, lodash_kebab_case,
    lodash_omit, lodash_pick, lodash_snake_case, lodash_sort_by, lodash_truncate, lodash_uniq,
    random_uuid_v4, TextDecoder, TextEncoder,
};
use pingnative_runtime::StateValue;

use crate::lexer::CompileError;
use crate::resolver::{
    find_app_root, load_ts_path_aliases, resolve_module_specifier, TsPathConfig,
};

/// A bundle of AOT-compiled JS/TS functions referenced by a `ComponentIr`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct JsAotBundle {
    pub functions: Vec<JsFuncIr>,
    pub classes: BTreeMap<String, JsClassDef>,
    pub fn_props: BTreeMap<(usize, String), StateValue>,
}

impl JsAotBundle {
    pub fn push_fn(&mut self, mut f: JsFuncIr) -> usize {
        let id = self.functions.len();
        f.id = id;
        self.functions.push(f);
        id
    }
}

/// One compiled JavaScript/TypeScript function or class constructor/method.
#[derive(Debug, Clone, PartialEq)]
pub struct JsFuncIr {
    pub id: usize,
    pub name: String,
    pub source_file: String,
    pub params: Vec<JsParam>,
    pub rest_param: Option<String>,
    pub body: Vec<JsStmt>,
    pub captures: Vec<(String, StateValue)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct JsParam {
    pub pattern: JsPattern,
    pub default: Option<JsExpr>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum JsPattern {
    Ident(String),
    Object(Vec<(String, Option<String>, Option<JsExpr>)>),
    Array(Vec<(Option<String>, Option<JsExpr>)>, Option<String>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum JsStmt {
    VarDecl {
        pattern: JsPattern,
        init: JsExpr,
    },
    Assign {
        target: JsAssignTarget,
        op: JsAssignOp,
        value: JsExpr,
    },
    Expr(JsExpr),
    If {
        cond: JsExpr,
        then_body: Vec<JsStmt>,
        else_body: Vec<JsStmt>,
    },
    While {
        cond: JsExpr,
        body: Vec<JsStmt>,
    },
    For {
        init: Option<Box<JsStmt>>,
        cond: Option<JsExpr>,
        step: Option<Box<JsStmt>>,
        body: Vec<JsStmt>,
    },
    ForOf {
        binding: JsPattern,
        iterable: JsExpr,
        body: Vec<JsStmt>,
    },
    ForIn {
        binding: JsPattern,
        obj: JsExpr,
        body: Vec<JsStmt>,
    },
    Switch {
        discriminant: JsExpr,
        cases: Vec<(Option<JsExpr>, Vec<JsStmt>)>,
    },
    TryCatch {
        try_body: Vec<JsStmt>,
        catch_var: Option<String>,
        catch_body: Vec<JsStmt>,
    },
    Throw(JsExpr),
    Return(Option<JsExpr>),
    Block(Vec<JsStmt>),
    Break,
    Continue,
}

#[derive(Debug, Clone, PartialEq)]
pub enum JsPathSeg {
    Prop(String),
    Index(JsExpr),
}

#[derive(Debug, Clone, PartialEq)]
pub enum JsAssignTarget {
    Var(String),
    Prop {
        object: String,
        prop: String,
    },
    Index {
        object: String,
        index: JsExpr,
    },
    Chain {
        root: String,
        segments: Vec<JsPathSeg>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsAssignOp {
    Set,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    BitOr,
    BitAnd,
    BitXor,
}

#[derive(Debug, Clone, PartialEq)]
pub enum JsBinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
    Eq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    And,
    Or,
    Nullish,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    Ushr,
    InstanceOf,
    In,
}

#[derive(Debug, Clone, PartialEq)]
pub enum JsExpr {
    Lit(StateValue),
    Regex {
        pattern: String,
        flags: String,
    },
    Var(String),
    FnRef(usize),
    UnaryNot(Box<JsExpr>),
    UnaryNeg(Box<JsExpr>),
    UnaryPlus(Box<JsExpr>),
    UnaryTypeof(Box<JsExpr>),
    UnaryAwait(Box<JsExpr>),
    Binary {
        op: JsBinOp,
        left: Box<JsExpr>,
        right: Box<JsExpr>,
    },
    Ternary {
        cond: Box<JsExpr>,
        then_expr: Box<JsExpr>,
        else_expr: Box<JsExpr>,
    },
    Array(Vec<JsArrayItem>),
    Object(Vec<JsObjItem>),
    Template(Vec<JsTemplateSeg>),
    Prop {
        target: Box<JsExpr>,
        prop: String,
    },
    Index {
        target: Box<JsExpr>,
        index: Box<JsExpr>,
    },
    Call {
        callee: Box<JsExpr>,
        args: Vec<JsExpr>,
    },
    New {
        class_name: String,
        args: Vec<JsExpr>,
    },
    NewExpr {
        callee: Box<JsExpr>,
        args: Vec<JsExpr>,
    },
    PostfixUpdate {
        var: String,
        inc: bool,
    },
    UnaryBitNot(Box<JsExpr>),
    Assign {
        target: Box<JsExpr>,
        op: JsAssignOp,
        value: Box<JsExpr>,
    },
    Seq(Vec<JsExpr>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum JsArrayItem {
    Val(JsExpr),
    Spread(JsExpr),
}

#[derive(Debug, Clone, PartialEq)]
pub enum JsObjItem {
    Prop { key: String, val: JsExpr },
    Computed { key: JsExpr, val: JsExpr },
    Spread(JsExpr),
}

#[derive(Debug, Clone, PartialEq)]
pub enum JsTemplateSeg {
    Lit(String),
    Expr(JsExpr),
}

/// Export table resolved from a single JS/TS file or `node_modules` package.
#[derive(Debug, Clone, Default)]
pub struct LoadedJsModule {
    pub file_path: PathBuf,
    pub exports: BTreeMap<String, JsExportTarget>,
    pub fn_props: HashMap<usize, BTreeMap<String, JsExportTarget>>,
}

#[derive(Debug, Clone)]
pub enum JsExportTarget {
    Function(usize),
    Const(StateValue),
    ClassCtor(usize),
    IconSvg(IconSvgDescriptor),
}

#[derive(Debug, Clone)]
pub struct IconSvgDescriptor {
    pub view_box: String,
    pub stroke_mode: bool,
    pub inner_markup: String,
}

impl IconSvgDescriptor {
    pub fn render(&self, color: &str) -> String {
        if self.stroke_mode {
            format!(
                r#"<svg viewBox="{}" fill="none" stroke="{color}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" xmlns="http://www.w3.org/2000/svg">{}</svg>"#,
                self.view_box, self.inner_markup
            )
        } else {
            format!(
                r#"<svg viewBox="{}" fill="{color}" xmlns="http://www.w3.org/2000/svg">{}</svg>"#,
                self.view_box, self.inner_markup
            )
        }
    }
}

/// Workspace context storing compiled functions + cached modules during a compilation pass.
#[derive(Clone)]
pub struct JsCompilerSession {
    pub app_dir: PathBuf,
    pub ts_paths: TsPathConfig,
    pub bundle: JsAotBundle,
    modules_by_path: HashMap<PathBuf, LoadedJsModule>,
    filtered_modules: HashMap<(PathBuf, Vec<String>), LoadedJsModule>,
    modules_compiled: usize,
    compile_started: Instant,
    pub circular_modules: Vec<PathBuf>,
    classes: HashMap<String, JsClassDef>,
    pub fn_props: HashMap<usize, BTreeMap<String, JsExportTarget>>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct JsClassDef {
    pub ctor_fn: Option<usize>,
    pub methods: BTreeMap<String, usize>,
}

struct ModuleScanState<'a> {
    path: &'a Path,
    file_dir: PathBuf,
    wanted: Option<&'a HashSet<String>>,
    env_consts: BTreeMap<String, StateValue>,
    local_fns: BTreeMap<String, usize>,
    local_classes: HashMap<String, String>,
    exports: BTreeMap<String, JsExportTarget>,
    pending_exports: Vec<(String, String)>,
    pending_evals: Vec<(String, JsExpr, bool)>,
    pending_expr_exports: Vec<(String, JsExpr)>,
    default_return: Option<JsExpr>,
}

fn find_balanced_span(
    tokens: &[JsTok],
    open_idx: usize,
    open: JsTokKind,
    close: JsTokKind,
) -> Option<usize> {
    if tokens.get(open_idx)?.kind != open {
        return None;
    }
    let mut depth = 0usize;
    for (idx, tok) in tokens.iter().enumerate().skip(open_idx) {
        if tok.kind == open {
            depth += 1;
        } else if tok.kind == close {
            depth -= 1;
            if depth == 0 {
                return Some(idx);
            }
        }
    }
    None
}

fn any_ident_used_in_code(tokens: &[JsTok], aliases: &[String]) -> bool {
    if aliases.is_empty() {
        return false;
    }
    let mut i = 0usize;
    while i < tokens.len() {
        if matches!(&tokens[i].kind, JsTokKind::Ident(kw) if kw == "export")
            && tokens
                .get(i + 1)
                .is_some_and(|t| t.kind == JsTokKind::LBrace)
        {
            if let Some(end_b) =
                find_balanced_span(tokens, i + 1, JsTokKind::LBrace, JsTokKind::RBrace)
            {
                // Only treat `export { ... };` (without `from` or non-trivial code) as passive forwarding
                i = end_b + 1;
                if tokens
                    .get(i)
                    .is_some_and(|t| t.kind == JsTokKind::Semicolon)
                {
                    i += 1;
                }
                continue;
            }
        }
        if let JsTokKind::Ident(id) = &tokens[i].kind {
            if aliases.iter().any(|a| a == id) {
                return true;
            }
        }
        i += 1;
    }
    false
}
impl JsCompilerSession {
    pub fn new(entry_file: Option<&Path>) -> Self {
        let app_dir = entry_file
            .and_then(|p| p.parent())
            .map(find_app_root)
            .unwrap_or_else(|| PathBuf::from("."));
        let ts_paths = load_ts_path_aliases(&app_dir);
        Self {
            app_dir,
            ts_paths,
            bundle: JsAotBundle::default(),
            modules_by_path: HashMap::new(),
            filtered_modules: HashMap::new(),
            modules_compiled: 0,
            compile_started: Instant::now(),
            circular_modules: Vec::new(),
            classes: HashMap::new(),
            fn_props: HashMap::new(),
        }
    }

    /// Compiles a single pure JS/TS function snippet (e.g. a TSX module-level helper function)
    /// directly into this session's `JsAotBundle` and returns `(fn_name, fn_id)`.
    pub fn compile_inline_js_fn(
        &mut self,
        fn_src: &str,
        known_fns: &BTreeMap<String, usize>,
        known_consts: &BTreeMap<String, StateValue>,
    ) -> Option<(String, usize)> {
        let p_dummy = self.app_dir.join("__inline_helper.js");
        let tokens = tokenize_js(fn_src, &p_dummy).ok()?;
        let mut p = JsParser::new(&tokens, "<inline>");
        if !p.eat_kw("function") {
            return None;
        }
        let local_classes = HashMap::new();
        let (name, fid) =
            p.parse_named_function(&mut self.bundle, known_fns, known_consts, &local_classes)?;
        if name.is_empty() {
            None
        } else {
            Some((name, fid))
        }
    }

    /// Compiles an inline JS/TS arrow lambda or function expression from TSX into `JsFuncIr`
    /// and returns its function ID.
    pub fn compile_inline_js_lambda(
        &mut self,
        lambda_src: &str,
        known_fns: &BTreeMap<String, usize>,
        known_consts: &BTreeMap<String, StateValue>,
    ) -> Option<usize> {
        let p_dummy = self.app_dir.join("__inline_lambda.js");
        let tokens = tokenize_js(lambda_src, &p_dummy).ok()?;
        let mut p = JsParser::new(&tokens, "<inline>");
        let local_classes = HashMap::new();
        let expr = p
            .parse_expr(&mut self.bundle, known_fns, known_consts, &local_classes)
            .ok()?;
        match expr {
            JsExpr::FnRef(fid) => Some(fid),
            _ => None,
        }
    }

    /// Resolves `specifier` from `from_file` and extracts compiled JS/TS exports + real icon SVGs.
    pub fn load_import(
        &mut self,
        from_file: &Path,
        specifier: &str,
    ) -> Result<Option<LoadedJsModule>, CompileError> {
        self.load_import_filtered(from_file, specifier, None)
    }

    /// Like `load_import`, optionally filtering barrel re-exports to only `wanted` symbol names.
    pub fn load_import_filtered(
        &mut self,
        from_file: &Path,
        specifier: &str,
        wanted: Option<&HashSet<String>>,
    ) -> Result<Option<LoadedJsModule>, CompileError> {
        if let Some(react_mod) = synthetic_react_module(specifier) {
            return Ok(Some(react_mod));
        }
        let from_dir = from_file.parent().unwrap_or(&self.app_dir);
        let Some((entry, _fmt)) =
            resolve_module_specifier(from_dir, &self.app_dir, specifier, &self.ts_paths)
        else {
            if let Some(core_mod) = synthetic_node_builtin_module(specifier) {
                return Ok(Some(core_mod));
            }
            return Ok(None);
        };
        self.compile_started = Instant::now();
        let canonical = fs::canonicalize(&entry).unwrap_or(entry);
        let mut stack = HashSet::new();
        let mod_loaded = self.compile_module_file_filtered(&canonical, &mut stack, wanted, 0)?;
        Ok(Some(mod_loaded))
    }

    /// Attempts to extract authentic `<svg>` markup for `<IconName />` from `node_modules`
    /// (`react-icons/*` or `lucide-react`), following ESM/CJS re-exports up to depth 6.
    pub fn resolve_icon_svg(
        &mut self,
        from_file: &Path,
        specifier: &str,
        icon_name: &str,
        color: &str,
    ) -> Option<String> {
        let from_dir = from_file.parent().unwrap_or(&self.app_dir);
        let (entry, _) =
            resolve_module_specifier(from_dir, &self.app_dir, specifier, &self.ts_paths)?;
        let mut visited = HashSet::new();
        if let Some(desc) = extract_icon_descriptor_recursive(&entry, icon_name, &mut visited, 0) {
            return Some(desc.render(color));
        }
        // Fallback for `lucide-react` kebab-case per-icon files (`dist/esm/icons/<kebab>.js`)
        if specifier == "lucide-react" || specifier.starts_with("lucide-react/") {
            let kebab = lodash_kebab_case(icon_name);
            let pkg_root = find_pkg_root_from_entry(&entry);
            if let Some(root) = pkg_root {
                for rel in [
                    format!("dist/esm/icons/{kebab}.js"),
                    format!("dist/cjs/icons/{kebab}.js"),
                    format!("icons/{kebab}.js"),
                ] {
                    let cand = root.join(rel);
                    if cand.is_file() {
                        if let Some(desc) =
                            extract_icon_descriptor_recursive(&cand, icon_name, &mut visited, 0)
                        {
                            return Some(desc.render(color));
                        }
                    }
                }
            }
        }
        None
    }

    fn compile_module_file_filtered(
        &mut self,
        path: &Path,
        stack: &mut HashSet<PathBuf>,
        wanted: Option<&HashSet<String>>,
        depth: usize,
    ) -> Result<LoadedJsModule, CompileError> {
        if let Some(cached) = self.modules_by_path.get(path) {
            return Ok(cached.clone());
        }
        let wanted_key = wanted.map(|w| {
            let mut k: Vec<String> = w.iter().cloned().collect();
            k.sort();
            k
        });
        if let Some(ref wk) = wanted_key {
            if let Some(cached) = self.filtered_modules.get(&(path.to_path_buf(), wk.clone())) {
                return Ok(cached.clone());
            }
        }
        if depth > MAX_MODULE_DEPTH {
            return Ok(LoadedJsModule {
                file_path: path.to_path_buf(),
                exports: BTreeMap::new(),
                fn_props: HashMap::new(),
            });
        }
        if !stack.insert(path.to_path_buf()) {
            // Break circular require/import cycles cleanly with partial empty exports.
            if !self.circular_modules.iter().any(|p| p == path) {
                self.circular_modules.push(path.to_path_buf());
            }
            return Ok(LoadedJsModule {
                file_path: path.to_path_buf(),
                exports: BTreeMap::new(),
                fn_props: HashMap::new(),
            });
        }
        if self.modules_compiled >= MAX_MODULES_PER_SESSION
            || self.compile_started.elapsed().as_millis() >= MAX_MODULE_BUDGET_MS
        {
            stack.remove(path);
            return Err(CompileError {
                code: "PING-E1308".into(),
                file: Some(path.display().to_string()),
                message: format!(
                    "Module compilation resource budget exceeded (modules={}, elapsed_ms={})",
                    self.modules_compiled,
                    self.compile_started.elapsed().as_millis()
                ),
                line: 1,
                col: 1,
            });
        }
        self.modules_compiled += 1;

        let src = fs::read_to_string(path).map_err(|e| CompileError {
            code: "PING-E0003".into(),
            file: Some(path.display().to_string()),
            message: format!("Failed to read module `{}`: {e}", path.display()),
            line: 1,
            col: 1,
        })?;

        check_js_hazards(&src, path)?;

        let tokens = tokenize_js(&src, path)?;
        let file_str = path.display().to_string();
        let start_fn_idx = self.bundle.functions.len();
        let mut state = ModuleScanState {
            path,
            file_dir: path.parent().unwrap_or(&self.app_dir).to_path_buf(),
            wanted,
            env_consts: BTreeMap::new(),
            local_fns: BTreeMap::new(),
            local_classes: HashMap::new(),
            exports: BTreeMap::new(),
            pending_exports: Vec::new(),
            pending_evals: Vec::new(),
            pending_expr_exports: Vec::new(),
            default_return: None,
        };

        let mut p = JsParser::new(&tokens, &file_str);
        self.scan_module_tokens(&mut p, false, &mut state, stack, depth)?;

        // Pass 2a: Re-evaluate top-level const/let/var initializers that depended on hoisted functions.
        for (name, expr, is_export) in std::mem::take(&mut state.pending_evals) {
            if self.compile_started.elapsed().as_millis() >= MAX_MODULE_BUDGET_MS
                || self.bundle.functions.len() > 2_000
            {
                break;
            }
            if let Some(val) =
                eval_top_expr_frozen(&expr, &mut self.bundle, &state.env_consts, &state.local_fns)
            {
                state.env_consts.insert(name.clone(), val.clone());
                if is_export {
                    if let Some(fid) = decode_fn_val(&val) {
                        state.exports.insert(name, JsExportTarget::Function(fid));
                    } else {
                        state.exports.insert(name, JsExportTarget::Const(val));
                    }
                }
            }
        }

        // Pass 2b: Evaluate deferred export expressions (e.g. `module.exports = createColors()`).
        for (exp_name, expr) in std::mem::take(&mut state.pending_expr_exports) {
            if self.compile_started.elapsed().as_millis() >= MAX_MODULE_BUDGET_MS
                || self.bundle.functions.len() > 2_000
            {
                break;
            }
            if state.exports.contains_key(&exp_name) && exp_name != "default" {
                continue;
            }
            if let Some(val) =
                eval_top_expr_frozen(&expr, &mut self.bundle, &state.env_consts, &state.local_fns)
            {
                bind_frozen_value_export(&exp_name, val, &mut state.exports);
            }
        }

        // Resolve deferred / hoisted CommonJS exports (e.g. `exports.Buffer = Buffer;` before `function Buffer()`)
        for (exp_name, ident) in std::mem::take(&mut state.pending_exports) {
            if state.exports.contains_key(&exp_name) {
                continue;
            }
            if let Some(&id) = state.local_fns.get(&ident) {
                state.exports.insert(exp_name, JsExportTarget::Function(id));
            } else if state.local_classes.contains_key(&ident) {
                if let Some(cid) = self.bundle.classes.get(&ident).and_then(|c| c.ctor_fn) {
                    state
                        .exports
                        .insert(exp_name, JsExportTarget::ClassCtor(cid));
                }
            } else if let Some(val) = state.env_consts.get(&ident).cloned() {
                bind_frozen_value_export(&exp_name, val, &mut state.exports);
            } else {
                let prefix = format!("{ident}.");
                for (k, id) in &state.local_fns {
                    if let Some(sub) = k.strip_prefix(&prefix) {
                        if exp_name == "default" {
                            state
                                .exports
                                .insert(sub.to_string(), JsExportTarget::Function(*id));
                        } else {
                            state
                                .exports
                                .insert(format!("{exp_name}.{sub}"), JsExportTarget::Function(*id));
                        }
                    }
                }
                for (k, v) in &state.env_consts {
                    if let Some(sub) = k.strip_prefix(&prefix) {
                        if exp_name == "default" {
                            state
                                .exports
                                .insert(sub.to_string(), JsExportTarget::Const(v.clone()));
                        } else {
                            state.exports.insert(
                                format!("{exp_name}.{sub}"),
                                JsExportTarget::Const(v.clone()),
                            );
                        }
                    }
                }
            }
        }

        // Bind UMD/IIFE factory `return ...` as default export if `module.exports` wasn't explicitly bound (or was only stubbed as Null from `module.exports = e()`)
        if state.default_return.is_some()
            && matches!(
                state.exports.get("default"),
                None | Some(JsExportTarget::Const(StateValue::Null))
            )
        {
            if matches!(
                state.exports.get("default"),
                Some(JsExportTarget::Const(StateValue::Null))
            ) {
                state.exports.remove("default");
            }
            if let Some(ret_expr) = state.default_return.take() {
                let target_expr = match ret_expr {
                    JsExpr::Seq(mut items) => items.pop().unwrap_or(JsExpr::Lit(StateValue::Null)),
                    other => other,
                };
                Self::bind_js_expr_export(
                    "default",
                    &target_expr,
                    &self.bundle,
                    &state.local_fns,
                    &state.local_classes,
                    &state.env_consts,
                    &mut state.exports,
                );
            }
        }

        // Backfill captured top-level module constants for hoisted/nested JS functions.
        if !state.env_consts.is_empty() {
            for f in self.bundle.functions.iter_mut().skip(start_fn_idx) {
                let fresh = collect_captured_consts(&f.body, &f.params, &state.env_consts);
                for (k, v) in fresh {
                    if !f.captures.iter().any(|(ck, _)| ck == &k) {
                        f.captures.push((k, v));
                    }
                }
            }
        }

        let loaded = LoadedJsModule {
            file_path: path.to_path_buf(),
            exports: state.exports,
            fn_props: self.fn_props.clone(),
        };
        stack.remove(path);
        if let Some(wk) = wanted_key {
            self.filtered_modules
                .insert((path.to_path_buf(), wk), loaded.clone());
        } else {
            self.modules_by_path
                .insert(path.to_path_buf(), loaded.clone());
        }
        Ok(loaded)
    }

    fn scan_module_tokens(
        &mut self,
        p: &mut JsParser<'_>,
        is_wrapper_body: bool,
        state: &mut ModuleScanState<'_>,
        stack: &mut HashSet<PathBuf>,
        depth: usize,
    ) -> Result<(), CompileError> {
        while p.peek().kind != JsTokKind::Eof {
            if let Some(err) = p.fatal_error.take() {
                stack.remove(state.path);
                return Err(err);
            }
            let loop_pos = p.pos;
            // `import ... from "..."`
            if p.eat_kw("import") {
                if let JsTokKind::Str(spec) = p.peek().kind.clone() {
                    p.bump();
                    p.skip_semi();
                    let _ = self.resolve_and_bind_import(
                        &state.file_dir,
                        &spec,
                        None,
                        &[],
                        &mut state.env_consts,
                        &mut state.local_fns,
                        stack,
                        depth + 1,
                    );
                    continue;
                }
                let mut def_name = None;
                let mut named: Vec<(String, String)> = Vec::new();
                while p.peek().kind != JsTokKind::Eof && !p.is_kw("from") {
                    if p.peek().kind == JsTokKind::Star {
                        p.bump();
                        let _ = p.eat_kw("as");
                        if let Some(ns) = p.try_ident() {
                            def_name = Some(format!("*:{ns}"));
                        }
                    } else if p.peek().kind == JsTokKind::LBrace {
                        p.bump();
                        while p.peek().kind != JsTokKind::RBrace && p.peek().kind != JsTokKind::Eof
                        {
                            if p.eat_kw("type") {
                                let _ = p.try_ident();
                                if p.eat_kw("as") {
                                    let _ = p.try_ident();
                                }
                            } else if let Some(orig) = p.try_ident() {
                                let alias = if p.eat_kw("as") {
                                    p.try_ident().unwrap_or_else(|| orig.clone())
                                } else {
                                    orig.clone()
                                };
                                named.push((orig, alias));
                            } else {
                                p.bump();
                            }
                            let _ = p.eat_kind(&JsTokKind::Comma);
                        }
                        let _ = p.eat_kind(&JsTokKind::RBrace);
                    } else if let Some(d) = p.try_ident() {
                        if d != "type" {
                            def_name = Some(d);
                        }
                    } else {
                        p.bump();
                    }
                    let _ = p.eat_kind(&JsTokKind::Comma);
                }
                if p.eat_kw("from") {
                    if let JsTokKind::Str(spec) = p.peek().kind.clone() {
                        p.bump();
                        let mut should_resolve = true;
                        if let Some(w) = state.wanted {
                            if def_name.is_none() && !named.is_empty() {
                                let aliases: Vec<String> =
                                    named.iter().map(|(_, a)| a.clone()).collect();
                                let any_wanted = aliases.iter().any(|a| w.contains(a));
                                if !any_wanted
                                    && !any_ident_used_in_code(&p.tokens[p.pos..], &aliases)
                                {
                                    should_resolve = false;
                                }
                            }
                        }
                        if should_resolve {
                            let _ = self.resolve_and_bind_import(
                                &state.file_dir,
                                &spec,
                                def_name.as_deref(),
                                &named,
                                &mut state.env_consts,
                                &mut state.local_fns,
                                stack,
                                depth + 1,
                            );
                        }
                    }
                }
                p.skip_semi();
                continue;
            }

            // `type Foo = ...;` / `interface Bar { ... }`
            if p.eat_kw("type") || p.eat_kw("interface") {
                p.skip_stmt();
                continue;
            }

            // `export ...`
            if p.eat_kw("export") {
                if p.eat_kw("type") || p.eat_kw("interface") {
                    p.skip_stmt();
                    continue;
                }
                if p.peek().kind == JsTokKind::Star {
                    p.bump();
                    let _ = p.eat_kw("as");
                    let ns_opt = if !p.is_kw("from") {
                        p.try_ident()
                    } else {
                        None
                    };
                    if p.eat_kw("from") {
                        if let JsTokKind::Str(spec) = p.peek().kind.clone() {
                            p.bump();
                            let spec_stem = Path::new(&spec)
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or_default();
                            let should_follow = match state.wanted {
                                None => true,
                                Some(w) => {
                                    ns_opt.as_ref().is_some_and(|n| w.contains(n))
                                        || w.contains(spec_stem)
                                        || resolve_module_specifier(
                                            &state.file_dir,
                                            &self.app_dir,
                                            &spec,
                                            &self.ts_paths,
                                        )
                                        .and_then(|(dp, _)| fs::read_to_string(dp).ok())
                                        .is_some_and(|c| {
                                            w.iter().any(|sym| c.contains(sym.as_str()))
                                        })
                                }
                            };
                            if should_follow {
                                if let Ok(Some(dep)) = self.resolve_sub_module_filtered(
                                    &state.file_dir,
                                    &spec,
                                    stack,
                                    if ns_opt.is_some() { None } else { state.wanted },
                                    depth + 1,
                                ) {
                                    if let Some(ns) = ns_opt {
                                        let mut ns_map = BTreeMap::new();
                                        for (k, tgt) in &dep.exports {
                                            match tgt {
                                                JsExportTarget::Const(v) => {
                                                    ns_map.insert(k.clone(), v.clone());
                                                }
                                                JsExportTarget::Function(id)
                                                | JsExportTarget::ClassCtor(id) => {
                                                    ns_map.insert(k.clone(), encode_fn_val(*id));
                                                }
                                                _ => {}
                                            }
                                        }
                                        state.exports.insert(
                                            ns,
                                            JsExportTarget::Const(StateValue::Object(ns_map)),
                                        );
                                    } else {
                                        for (k, tgt) in dep.exports {
                                            state.exports.insert(k, tgt);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    p.skip_semi();
                    continue;
                }

                if p.peek().kind == JsTokKind::LBrace {
                    p.bump();
                    let mut list = Vec::new();
                    while p.peek().kind != JsTokKind::RBrace && p.peek().kind != JsTokKind::Eof {
                        if p.eat_kw("type") {
                            let _ = p.try_ident();
                            if p.eat_kw("as") {
                                let _ = p.try_ident();
                            }
                        } else if let Some(orig) = p.try_ident() {
                            let alias = if p.eat_kw("as") {
                                p.try_ident().unwrap_or_else(|| orig.clone())
                            } else {
                                orig.clone()
                            };
                            list.push((orig, alias));
                        } else {
                            p.bump();
                        }
                        let _ = p.eat_kind(&JsTokKind::Comma);
                    }
                    let _ = p.eat_kind(&JsTokKind::RBrace);
                    if p.eat_kw("from") {
                        if let JsTokKind::Str(spec) = p.peek().kind.clone() {
                            p.bump();
                            let matches_wanted = state
                                .wanted
                                .is_none_or(|w| list.iter().any(|(_, alias)| w.contains(alias)));
                            if matches_wanted {
                                let sub_wanted: Option<HashSet<String>> = state.wanted.map(|w| {
                                    list.iter()
                                        .filter(|(_, alias)| w.contains(alias))
                                        .map(|(orig, _)| orig.clone())
                                        .collect()
                                });
                                if let Ok(Some(dep)) = self.resolve_sub_module_filtered(
                                    &state.file_dir,
                                    &spec,
                                    stack,
                                    sub_wanted.as_ref(),
                                    depth + 1,
                                ) {
                                    for (orig, alias) in list {
                                        if let Some(tgt) = dep.exports.get(&orig) {
                                            state.exports.insert(alias, tgt.clone());
                                        }
                                    }
                                }
                            }
                        }
                    } else {
                        for (orig, alias) in list {
                            if let Some(&id) = state.local_fns.get(&orig) {
                                state.exports.insert(alias, JsExportTarget::Function(id));
                            } else if state.local_classes.contains_key(&orig) {
                                if let Some(cdef) = self.bundle.classes.get(&orig) {
                                    if let Some(cid) = cdef.ctor_fn {
                                        state.exports.insert(alias, JsExportTarget::ClassCtor(cid));
                                    }
                                }
                            } else if let Some(v) = state.env_consts.get(&orig) {
                                state
                                    .exports
                                    .insert(alias, JsExportTarget::Const(v.clone()));
                            } else {
                                state.pending_exports.push((alias, orig));
                            }
                        }
                    }
                    p.skip_semi();
                    continue;
                }

                let is_default = p.eat_kw("default");
                let _ = p.eat_kw("async");
                if p.eat_kw("function") {
                    if let Some((fn_name, fn_id)) = p.parse_named_function(
                        &mut self.bundle,
                        &state.local_fns,
                        &state.env_consts,
                        &state.local_classes,
                    ) {
                        if !fn_name.is_empty() {
                            state.local_fns.insert(fn_name.clone(), fn_id);
                            state
                                .exports
                                .insert(fn_name, JsExportTarget::Function(fn_id));
                        }
                        if is_default {
                            state
                                .exports
                                .insert("default".into(), JsExportTarget::Function(fn_id));
                        }
                    }
                    continue;
                }
                if p.eat_kw("class") {
                    if let Some((cname, cdef, statics)) = p.parse_class_def(
                        &mut self.bundle,
                        &state.local_fns,
                        &state.env_consts,
                        &state.local_classes,
                    ) {
                        self.classes.insert(cname.clone(), cdef.clone());
                        self.bundle.classes.insert(cname.clone(), cdef.clone());
                        state.local_classes.insert(cname.clone(), cname.clone());
                        if let Some(ctor_id) = cdef.ctor_fn {
                            state.local_fns.insert(cname.clone(), ctor_id);
                            for (sname, sid) in statics {
                                self.fn_props
                                    .entry(ctor_id)
                                    .or_default()
                                    .insert(sname.clone(), JsExportTarget::Function(sid));
                                state.local_fns.insert(format!("{cname}.{sname}"), sid);
                            }
                            state
                                .exports
                                .insert(cname, JsExportTarget::ClassCtor(ctor_id));
                            if is_default {
                                state
                                    .exports
                                    .insert("default".into(), JsExportTarget::ClassCtor(ctor_id));
                            }
                        }
                    }
                    continue;
                }
                if p.eat_kw("const") || p.eat_kw("let") || p.eat_kw("var") {
                    self.parse_top_var_decl(
                        p,
                        true,
                        &mut state.local_fns,
                        &mut state.env_consts,
                        &state.local_classes,
                        &mut state.exports,
                        &mut state.pending_exports,
                        &mut state.pending_evals,
                        stack,
                        depth,
                    );
                    continue;
                }
                if is_default {
                    if let Ok(expr) = p.parse_expr(
                        &mut self.bundle,
                        &state.local_fns,
                        &state.env_consts,
                        &state.local_classes,
                    ) {
                        p.skip_semi();
                        Self::bind_js_expr_export(
                            "default",
                            &expr,
                            &self.bundle,
                            &state.local_fns,
                            &state.local_classes,
                            &state.env_consts,
                            &mut state.exports,
                        );
                        if !state.exports.contains_key("default") {
                            if let JsExpr::Var(ref ident) = expr {
                                state
                                    .pending_exports
                                    .push(("default".into(), ident.clone()));
                            } else {
                                state.pending_expr_exports.push(("default".into(), expr));
                            }
                        }
                        continue;
                    }
                }
                p.skip_stmt();
                continue;
            }

            // UMD / IIFE Wrapper: `(function(...) { ... }(args))` or `!function(...) { ... }(args)`
            let is_iife = (p.peek().kind == JsTokKind::LParen
                && matches!(&p.peek_n(1).kind, JsTokKind::Ident(kw) if kw == "function"))
                || (matches!(p.peek().kind, JsTokKind::Bang | JsTokKind::Plus)
                    && matches!(&p.peek_n(1).kind, JsTokKind::Ident(kw) if kw == "function"))
                || (p.is_kw("void")
                    && matches!(&p.peek_n(1).kind, JsTokKind::Ident(kw) if kw == "function"));
            if is_iife && depth < MAX_MODULE_DEPTH {
                let outer_end = if p.peek().kind == JsTokKind::LParen {
                    find_balanced_span(p.tokens, p.pos, JsTokKind::LParen, JsTokKind::RParen)
                } else {
                    None
                };
                if !matches!(p.peek().kind, JsTokKind::Ident(ref k) if k != "void") {
                    p.bump();
                }
                if p.eat_kw("function") {
                    let _ = p.try_ident();
                    if p.peek().kind == JsTokKind::LParen {
                        if let Some(p_end) = find_balanced_span(
                            p.tokens,
                            p.pos,
                            JsTokKind::LParen,
                            JsTokKind::RParen,
                        ) {
                            p.pos = p_end + 1;
                        }
                    }
                    if p.peek().kind == JsTokKind::LBrace {
                        if let Some(b_end) = find_balanced_span(
                            p.tokens,
                            p.pos,
                            JsTokKind::LBrace,
                            JsTokKind::RBrace,
                        ) {
                            let body_slice = &p.tokens[p.pos + 1..b_end];
                            let mut sub_p = JsParser::new(body_slice, p.file_name);
                            let _ =
                                self.scan_module_tokens(&mut sub_p, true, state, stack, depth + 1);
                            p.pos = b_end + 1;
                            // Inspect any UMD factory functions in trailing `(this, function(){ ... })` args
                            let call_end = if p.peek().kind == JsTokKind::LParen {
                                find_balanced_span(
                                    p.tokens,
                                    p.pos,
                                    JsTokKind::LParen,
                                    JsTokKind::RParen,
                                )
                            } else {
                                outer_end
                            };
                            if let Some(c_end) = call_end {
                                let mut scan_i = p.pos;
                                while scan_i < c_end {
                                    if matches!(&p.tokens[scan_i].kind, JsTokKind::Ident(k) if k == "function")
                                    {
                                        let mut j = scan_i + 1;
                                        if p.tokens
                                            .get(j)
                                            .is_some_and(|t| matches!(t.kind, JsTokKind::Ident(_)))
                                        {
                                            j += 1;
                                        }
                                        if let Some(fp_end) = find_balanced_span(
                                            p.tokens,
                                            j,
                                            JsTokKind::LParen,
                                            JsTokKind::RParen,
                                        ) {
                                            if let Some(fb_end) = find_balanced_span(
                                                p.tokens,
                                                fp_end + 1,
                                                JsTokKind::LBrace,
                                                JsTokKind::RBrace,
                                            ) {
                                                let factory_slice = &p.tokens[fp_end + 2..fb_end];
                                                let mut fp =
                                                    JsParser::new(factory_slice, p.file_name);
                                                let _ = self.scan_module_tokens(
                                                    &mut fp,
                                                    true,
                                                    state,
                                                    stack,
                                                    depth + 1,
                                                );
                                                scan_i = fb_end + 1;
                                                continue;
                                            }
                                        }
                                    }
                                    scan_i += 1;
                                }
                                p.pos = outer_end.map(|oe| oe + 1).unwrap_or(c_end + 1);
                            }
                            p.skip_semi();
                            continue;
                        }
                    }
                }
            }

            if is_wrapper_body && p.eat_kw("return") {
                if let Ok(first) = p.parse_expr(
                    &mut self.bundle,
                    &state.local_fns,
                    &state.env_consts,
                    &state.local_classes,
                ) {
                    let mut final_expr = first;
                    while p.eat_kind(&JsTokKind::Comma) {
                        if let Ok(next_e) = p.parse_expr(
                            &mut self.bundle,
                            &state.local_fns,
                            &state.env_consts,
                            &state.local_classes,
                        ) {
                            final_expr = next_e;
                        } else {
                            break;
                        }
                    }
                    state.default_return = Some(final_expr);
                }
                p.skip_semi();
                continue;
            }

            // Non-exported top-level declarations & CommonJS `module.exports` / `exports.foo`
            if p.is_kw("async")
                && matches!(&p.peek_n(1).kind, JsTokKind::Ident(k) if k == "function")
            {
                p.bump();
            }
            if p.eat_kw("function") {
                if let Some((fn_name, fn_id)) = p.parse_named_function(
                    &mut self.bundle,
                    &state.local_fns,
                    &state.env_consts,
                    &state.local_classes,
                ) {
                    if !fn_name.is_empty() {
                        state.local_fns.insert(fn_name, fn_id);
                    }
                }
                continue;
            }
            if p.eat_kw("class") {
                if let Some((cname, cdef, statics)) = p.parse_class_def(
                    &mut self.bundle,
                    &state.local_fns,
                    &state.env_consts,
                    &state.local_classes,
                ) {
                    self.classes.insert(cname.clone(), cdef.clone());
                    self.bundle.classes.insert(cname.clone(), cdef.clone());
                    state.local_classes.insert(cname.clone(), cname.clone());
                    if let Some(ctor_id) = cdef.ctor_fn {
                        state.local_fns.insert(cname.clone(), ctor_id);
                        for (sname, sid) in statics {
                            self.fn_props
                                .entry(ctor_id)
                                .or_default()
                                .insert(sname.clone(), JsExportTarget::Function(sid));
                            state.local_fns.insert(format!("{cname}.{sname}"), sid);
                        }
                    }
                }
                continue;
            }
            if p.eat_kw("const") || p.eat_kw("let") || p.eat_kw("var") {
                self.parse_top_var_decl(
                    p,
                    false,
                    &mut state.local_fns,
                    &mut state.env_consts,
                    &state.local_classes,
                    &mut state.exports,
                    &mut state.pending_exports,
                    &mut state.pending_evals,
                    stack,
                    depth,
                );
                continue;
            }

            // CommonJS `module.exports = ...` / `module.exports.foo = ...` / `exports.foo = ...`
            if p.is_kw("module")
                && p.peek_n(1).kind == JsTokKind::Dot
                && matches!(&p.peek_n(2).kind, JsTokKind::Ident(s) if s == "exports")
            {
                p.bump();
                p.bump();
                p.bump();
                if p.peek().kind == JsTokKind::Dot {
                    p.bump();
                    if let Some(exp_name) = p.try_ident() {
                        if p.eat_kind(&JsTokKind::Equal) {
                            self.bind_commonjs_rhs(&exp_name, p, state, stack, depth);
                        }
                    }
                } else if p.eat_kind(&JsTokKind::Equal) {
                    if p.peek().kind == JsTokKind::LBrace {
                        if let Ok(JsExpr::Object(items)) = p.parse_expr(
                            &mut self.bundle,
                            &state.local_fns,
                            &state.env_consts,
                            &state.local_classes,
                        ) {
                            for item in items {
                                if let JsObjItem::Prop { key, val } = item {
                                    Self::bind_js_expr_export(
                                        &key,
                                        &val,
                                        &self.bundle,
                                        &state.local_fns,
                                        &state.local_classes,
                                        &state.env_consts,
                                        &mut state.exports,
                                    );
                                    if let JsExpr::Var(ref vname) = val {
                                        if !state.exports.contains_key(&key) {
                                            state.pending_exports.push((key, vname.clone()));
                                        }
                                    }
                                }
                            }
                        }
                    } else {
                        self.bind_commonjs_rhs("default", p, state, stack, depth);
                    }
                }
                p.skip_semi();
                continue;
            }
            if p.is_kw("exports") && p.peek_n(1).kind == JsTokKind::Dot {
                p.bump();
                p.bump();
                if let Some(exp_name) = p.try_ident() {
                    if p.eat_kind(&JsTokKind::Equal) {
                        self.bind_commonjs_rhs(&exp_name, p, state, stack, depth);
                    }
                }
                p.skip_semi();
                continue;
            }

            // Ctor.prototype.method = function(...) { ... } & fnObj.prop = ...
            if let JsTokKind::Ident(lhs) = p.peek().kind.clone() {
                if p.peek_n(1).kind == JsTokKind::Dot
                    && matches!(&p.peek_n(2).kind, JsTokKind::Ident(mid) if mid == "prototype")
                    && p.peek_n(3).kind == JsTokKind::Dot
                {
                    if let JsTokKind::Ident(mname) = p.peek_n(4).kind.clone() {
                        if p.peek_n(5).kind == JsTokKind::Equal {
                            p.bump();
                            p.bump();
                            p.bump();
                            p.bump();
                            p.bump();
                            p.bump();
                            if let Ok(rhs) = p.parse_expr(
                                &mut self.bundle,
                                &state.local_fns,
                                &state.env_consts,
                                &state.local_classes,
                            ) {
                                let resolved_fid = match &rhs {
                                    JsExpr::FnRef(fid) => Some(*fid),
                                    JsExpr::Var(v) => state.local_fns.get(v).copied(),
                                    JsExpr::Prop {
                                        target,
                                        prop: src_prop,
                                    } => {
                                        if let JsExpr::Prop {
                                            target: cls_expr,
                                            prop: kw,
                                        } = target.as_ref()
                                        {
                                            if kw == "prototype" {
                                                if let JsExpr::Var(src_cls) = cls_expr.as_ref() {
                                                    self.bundle
                                                        .classes
                                                        .get(src_cls)
                                                        .and_then(|c| c.methods.get(src_prop))
                                                        .copied()
                                                } else {
                                                    None
                                                }
                                            } else {
                                                None
                                            }
                                        } else if let JsExpr::Var(ns) = target.as_ref() {
                                            state
                                                .local_fns
                                                .get(&format!("{ns}.{src_prop}"))
                                                .copied()
                                        } else {
                                            None
                                        }
                                    }
                                    _ => None,
                                };
                                if let Some(fid) = resolved_fid {
                                    let ctor_id = state.local_fns.get(&lhs).copied();
                                    let entry =
                                        self.bundle.classes.entry(lhs.clone()).or_insert_with(
                                            || JsClassDef {
                                                ctor_fn: ctor_id,
                                                methods: BTreeMap::new(),
                                            },
                                        );
                                    if entry.ctor_fn.is_none() {
                                        entry.ctor_fn = ctor_id;
                                    }
                                    entry.methods.insert(mname, fid);
                                    state.local_classes.insert(lhs.clone(), lhs.clone());
                                }
                            }
                            p.skip_semi();
                            continue;
                        }
                    }
                }
                if p.peek_n(1).kind == JsTokKind::Dot
                    && matches!(&p.peek_n(2).kind, JsTokKind::Ident(_))
                    && p.peek_n(3).kind == JsTokKind::Equal
                    && (state.local_fns.contains_key(&lhs) || state.env_consts.contains_key(&lhs))
                {
                    p.bump();
                    p.bump();
                    let prop = p.try_ident().unwrap_or_default();
                    p.bump();
                    if let Ok(rhs_expr) = p.parse_expr(
                        &mut self.bundle,
                        &state.local_fns,
                        &state.env_consts,
                        &state.local_classes,
                    ) {
                        if let Some(&owner_fid) = state.local_fns.get(&lhs) {
                            let prop_tgt = match &rhs_expr {
                                JsExpr::FnRef(fid) => Some(JsExportTarget::Function(*fid)),
                                JsExpr::Var(v) => state
                                    .local_fns
                                    .get(v)
                                    .map(|id| JsExportTarget::Function(*id)),
                                _ => eval_pure_top_expr(&rhs_expr, &self.bundle, &state.env_consts)
                                    .map(JsExportTarget::Const),
                            };
                            if let Some(tgt) = prop_tgt {
                                match &tgt {
                                    JsExportTarget::Function(fid)
                                    | JsExportTarget::ClassCtor(fid) => {
                                        state.local_fns.insert(format!("{lhs}.{prop}"), *fid);
                                        self.bundle
                                            .fn_props
                                            .insert((owner_fid, prop.clone()), encode_fn_val(*fid));
                                    }
                                    JsExportTarget::Const(v) => {
                                        state.env_consts.insert(format!("{lhs}.{prop}"), v.clone());
                                        self.bundle
                                            .fn_props
                                            .insert((owner_fid, prop.clone()), v.clone());
                                    }
                                    _ => {}
                                }
                                self.fn_props
                                    .entry(owner_fid)
                                    .or_default()
                                    .insert(prop.clone(), tgt);
                            }
                        }
                        match rhs_expr {
                            JsExpr::FnRef(fid) => {
                                state
                                    .exports
                                    .insert(format!("{lhs}.{prop}"), JsExportTarget::Function(fid));
                            }
                            JsExpr::Var(ref v) => {
                                if let Some(&fid) = state.local_fns.get(v) {
                                    state.exports.insert(
                                        format!("{lhs}.{prop}"),
                                        JsExportTarget::Function(fid),
                                    );
                                }
                            }
                            _ => {}
                        }
                    }
                    p.skip_semi();
                    continue;
                }
            }

            if p.pos == loop_pos {
                p.bump();
            }
        }
        if let Some(err) = p.fatal_error.take() {
            stack.remove(state.path);
            return Err(err);
        }
        Ok(())
    }

    fn resolve_sub_module(
        &mut self,
        from_dir: &Path,
        spec: &str,
        stack: &mut HashSet<PathBuf>,
        depth: usize,
    ) -> Result<Option<LoadedJsModule>, CompileError> {
        self.resolve_sub_module_filtered(from_dir, spec, stack, None, depth)
    }

    fn resolve_sub_module_filtered(
        &mut self,
        from_dir: &Path,
        spec: &str,
        stack: &mut HashSet<PathBuf>,
        wanted: Option<&HashSet<String>>,
        depth: usize,
    ) -> Result<Option<LoadedJsModule>, CompileError> {
        if let Some(react_mod) = synthetic_react_module(spec) {
            return Ok(Some(react_mod));
        }
        let Some((dep_path, _)) =
            resolve_module_specifier(from_dir, &self.app_dir, spec, &self.ts_paths)
        else {
            if let Some(core_mod) = synthetic_node_builtin_module(spec) {
                return Ok(Some(core_mod));
            }
            return Ok(None);
        };
        let canonical = fs::canonicalize(&dep_path).unwrap_or(dep_path);
        Ok(Some(self.compile_module_file_filtered(
            &canonical, stack, wanted, depth,
        )?))
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve_and_bind_import(
        &mut self,
        from_dir: &Path,
        spec: &str,
        def_name: Option<&str>,
        named: &[(String, String)],
        env_consts: &mut BTreeMap<String, StateValue>,
        local_fns: &mut BTreeMap<String, usize>,
        stack: &mut HashSet<PathBuf>,
        depth: usize,
    ) -> Result<(), CompileError> {
        let Some(dep) = self.resolve_sub_module(from_dir, spec, stack, depth)? else {
            return Ok(());
        };
        if let Some(d) = def_name {
            if let Some(ns) = d.strip_prefix("*:") {
                let mut obj = BTreeMap::new();
                for (k, tgt) in &dep.exports {
                    match tgt {
                        JsExportTarget::Const(v) => {
                            obj.insert(k.clone(), v.clone());
                        }
                        JsExportTarget::Function(id) | JsExportTarget::ClassCtor(id) => {
                            local_fns.insert(format!("{ns}.{k}"), *id);
                            obj.insert(k.clone(), encode_fn_val(*id));
                        }
                        _ => {}
                    }
                }
                env_consts.insert(ns.to_string(), StateValue::Object(obj));
            } else if let Some(tgt) = dep.exports.get("default") {
                match tgt {
                    JsExportTarget::Function(id) | JsExportTarget::ClassCtor(id) => {
                        local_fns.insert(d.to_string(), *id);
                        if let Some(props) = dep.fn_props.get(id) {
                            for (pk, ptgt) in props {
                                match ptgt {
                                    JsExportTarget::Function(pid)
                                    | JsExportTarget::ClassCtor(pid) => {
                                        local_fns.insert(format!("{d}.{pk}"), *pid);
                                    }
                                    JsExportTarget::Const(pv) => {
                                        env_consts.insert(format!("{d}.{pk}"), pv.clone());
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    JsExportTarget::Const(v) => {
                        env_consts.insert(d.to_string(), v.clone());
                    }
                    _ => {}
                }
            } else {
                let mut ns_obj = BTreeMap::new();
                for (k, tgt) in &dep.exports {
                    match tgt {
                        JsExportTarget::Function(id) | JsExportTarget::ClassCtor(id) => {
                            local_fns.insert(format!("{d}.{k}"), *id);
                            ns_obj.insert(k.clone(), encode_fn_val(*id));
                        }
                        JsExportTarget::Const(v) => {
                            env_consts.insert(format!("{d}.{k}"), v.clone());
                            ns_obj.insert(k.clone(), v.clone());
                        }
                        _ => {}
                    }
                }
                env_consts.insert(d.to_string(), StateValue::Object(ns_obj));
            }
        }
        for (orig, alias) in named {
            if let Some(tgt) = dep.exports.get(orig) {
                match tgt {
                    JsExportTarget::Function(id) | JsExportTarget::ClassCtor(id) => {
                        local_fns.insert(alias.clone(), *id);
                        if let Some(props) = dep.fn_props.get(id) {
                            for (pk, ptgt) in props {
                                if let JsExportTarget::Function(pid) = ptgt {
                                    local_fns.insert(format!("{alias}.{pk}"), *pid);
                                } else if let JsExportTarget::Const(pv) = ptgt {
                                    env_consts.insert(format!("{alias}.{pk}"), pv.clone());
                                }
                            }
                        }
                    }
                    JsExportTarget::Const(v) => {
                        if let StateValue::Object(map) = v {
                            for (mk, mv) in map {
                                if let Some(fid) = mv
                                    .display()
                                    .strip_prefix(FN_TAG_PREFIX)
                                    .and_then(|s| s.split([':', '@']).next())
                                    .and_then(|n| n.parse::<usize>().ok())
                                {
                                    local_fns.insert(format!("{alias}.{mk}"), fid);
                                } else {
                                    env_consts.insert(format!("{alias}.{mk}"), mv.clone());
                                }
                            }
                        }
                        env_consts.insert(alias.clone(), v.clone());
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn parse_top_var_decl(
        &mut self,
        p: &mut JsParser<'_>,
        is_export: bool,
        local_fns: &mut BTreeMap<String, usize>,
        env_consts: &mut BTreeMap<String, StateValue>,
        local_classes: &HashMap<String, String>,
        exports: &mut BTreeMap<String, JsExportTarget>,
        pending_exports: &mut Vec<(String, String)>,
        pending_evals: &mut Vec<(String, JsExpr, bool)>,
        stack: &mut HashSet<PathBuf>,
        depth: usize,
    ) {
        // Handle destructuring `const { a, b: alias } = require("./sub")`
        if p.peek().kind == JsTokKind::LBrace {
            p.bump();
            let mut pairs = Vec::new();
            while p.peek().kind != JsTokKind::RBrace && p.peek().kind != JsTokKind::Eof {
                if let Some(orig) = p.try_ident() {
                    let alias = if p.eat_kind(&JsTokKind::Colon) {
                        p.try_ident().unwrap_or_else(|| orig.clone())
                    } else {
                        orig.clone()
                    };
                    pairs.push((orig, alias));
                } else {
                    p.bump();
                }
                let _ = p.eat_kind(&JsTokKind::Comma);
            }
            let _ = p.eat_kind(&JsTokKind::RBrace);
            p.skip_ts_type_annotation();
            if p.eat_kind(&JsTokKind::Equal)
                && p.is_kw("require")
                && p.peek_n(1).kind == JsTokKind::LParen
            {
                p.bump();
                p.bump();
                if let JsTokKind::Str(spec) = p.peek().kind.clone() {
                    p.bump();
                    let _ = p.eat_kind(&JsTokKind::RParen);
                    p.skip_semi();
                    let file_dir = Path::new(p.file_name)
                        .parent()
                        .unwrap_or(&self.app_dir)
                        .to_path_buf();
                    if let Ok(Some(dep)) =
                        self.resolve_sub_module(&file_dir, &spec, stack, depth + 1)
                    {
                        for (orig, alias) in pairs {
                            if let Some(tgt) = dep.exports.get(&orig) {
                                match tgt {
                                    JsExportTarget::Function(id)
                                    | JsExportTarget::ClassCtor(id) => {
                                        local_fns.insert(alias.clone(), *id);
                                        if is_export {
                                            exports.insert(alias, JsExportTarget::Function(*id));
                                        }
                                    }
                                    JsExportTarget::Const(v) => {
                                        env_consts.insert(alias.clone(), v.clone());
                                        if is_export {
                                            exports.insert(alias, JsExportTarget::Const(v.clone()));
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    return;
                }
            }
            p.skip_stmt();
            return;
        }
        loop {
            let Some(name) = p.try_ident() else {
                p.skip_stmt();
                return;
            };
            p.skip_ts_type_annotation();
            if !p.eat_kind(&JsTokKind::Equal) {
                if p.eat_kind(&JsTokKind::Comma) {
                    continue;
                }
                p.skip_stmt();
                return;
            }
            // Check `const foo = require("./bar")`
            if p.is_kw("require") && p.peek_n(1).kind == JsTokKind::LParen {
                p.bump();
                p.bump();
                if let JsTokKind::Str(spec) = p.peek().kind.clone() {
                    p.bump();
                    let _ = p.eat_kind(&JsTokKind::RParen);
                    p.skip_semi();
                    let file_dir = Path::new(p.file_name)
                        .parent()
                        .unwrap_or(&self.app_dir)
                        .to_path_buf();
                    if let Ok(Some(dep)) =
                        self.resolve_sub_module(&file_dir, &spec, stack, depth + 1)
                    {
                        if let Some(JsExportTarget::Function(id)) = dep.exports.get("default") {
                            local_fns.insert(name.clone(), *id);
                        } else {
                            for (k, tgt) in &dep.exports {
                                if let JsExportTarget::Function(id) = tgt {
                                    local_fns.insert(format!("{name}.{k}"), *id);
                                } else if let JsExportTarget::ClassCtor(id) = tgt {
                                    local_fns.insert(format!("{name}.{k}"), *id);
                                } else if let JsExportTarget::Const(v) = tgt {
                                    env_consts.insert(format!("{name}.{k}"), v.clone());
                                }
                            }
                        }
                    }
                    return;
                }
            }
            if let Ok(expr) = p.parse_expr(&mut self.bundle, local_fns, env_consts, local_classes) {
                match &expr {
                    JsExpr::FnRef(id) => {
                        if let Some(f) = self.bundle.functions.get_mut(*id) {
                            if f.name.is_empty() || f.name == "<lambda>" {
                                f.name = name.clone();
                            }
                        }
                        local_fns.insert(name.clone(), *id);
                        if is_export {
                            exports.insert(name, JsExportTarget::Function(*id));
                        }
                    }
                    JsExpr::Var(ref_name) => {
                        if let Some(&id) = local_fns.get(ref_name) {
                            local_fns.insert(name.clone(), id);
                            if is_export {
                                exports.insert(name, JsExportTarget::Function(id));
                            }
                        } else if let Some(val) = env_consts.get(ref_name).cloned() {
                            env_consts.insert(name.clone(), val.clone());
                            if is_export {
                                exports.insert(name, JsExportTarget::Const(val));
                            }
                        } else if is_export {
                            pending_exports.push((name.clone(), ref_name.clone()));
                        }
                    }
                    JsExpr::Prop { target, prop } => {
                        if let JsExpr::Var(obj_name) = target.as_ref() {
                            let dotted = format!("{obj_name}.{prop}");
                            if let Some(&id) =
                                local_fns.get(&dotted).or_else(|| local_fns.get(obj_name))
                            {
                                local_fns.insert(name.clone(), id);
                                if is_export {
                                    exports.insert(name, JsExportTarget::Function(id));
                                }
                            }
                        }
                    }
                    other => {
                        let has_call = expr_has_call(other);
                        if has_call
                            && pending_evals.len() < 64
                            && expr_calls_unresolved_fn(other, local_fns, env_consts)
                        {
                            pending_evals.push((name, other.clone(), is_export));
                        } else if let Some(val) = if has_call && local_fns.len() <= 128 {
                            eval_top_expr_frozen(other, &mut self.bundle, env_consts, local_fns)
                        } else if !has_call {
                            eval_pure_top_expr(other, &self.bundle, env_consts)
                        } else {
                            None
                        } {
                            env_consts.insert(name.clone(), val.clone());
                            if is_export {
                                if let Some(fid) = decode_fn_val(&val) {
                                    exports.insert(name, JsExportTarget::Function(fid));
                                } else {
                                    exports.insert(name, JsExportTarget::Const(val));
                                }
                            }
                        } else if has_call && pending_evals.len() < 64 {
                            pending_evals.push((name, other.clone(), is_export));
                        }
                    }
                }
            } else {
                p.skip_stmt();
                return;
            }
            if !p.eat_kind(&JsTokKind::Comma) {
                p.skip_semi();
                break;
            }
        }
    }

    fn bind_commonjs_rhs(
        &mut self,
        export_name: &str,
        p: &mut JsParser<'_>,
        state: &mut ModuleScanState<'_>,
        stack: &mut HashSet<PathBuf>,
        depth: usize,
    ) {
        if p.is_kw("require") && p.peek_n(1).kind == JsTokKind::LParen {
            p.bump();
            p.bump();
            if let JsTokKind::Str(spec) = p.peek().kind.clone() {
                p.bump();
                let _ = p.eat_kind(&JsTokKind::RParen);
                let has_factory_call = p.peek().kind == JsTokKind::LParen;
                if has_factory_call {
                    if let Some(end_c) =
                        find_balanced_span(p.tokens, p.pos, JsTokKind::LParen, JsTokKind::RParen)
                    {
                        p.pos = end_c + 1;
                    }
                }
                if let Ok(Some(dep)) =
                    self.resolve_sub_module(&state.file_dir, &spec, stack, depth + 1)
                {
                    if export_name == "default" {
                        for (k, tgt) in dep.exports {
                            state.exports.entry(k).or_insert(tgt);
                        }
                    } else if let Some(def) = dep.exports.get("default").cloned() {
                        state.exports.insert(export_name.to_string(), def);
                    }
                }
                return;
            }
        }
        if let Ok(expr) = p.parse_expr(
            &mut self.bundle,
            &state.local_fns,
            &state.env_consts,
            &state.local_classes,
        ) {
            Self::bind_js_expr_export(
                export_name,
                &expr,
                &self.bundle,
                &state.local_fns,
                &state.local_classes,
                &state.env_consts,
                &mut state.exports,
            );
            if let JsExpr::Var(ref ident) = expr {
                if !state.exports.contains_key(export_name) {
                    state
                        .pending_exports
                        .push((export_name.to_string(), ident.clone()));
                }
            } else if !state.exports.contains_key(export_name) {
                state
                    .pending_expr_exports
                    .push((export_name.to_string(), expr));
            }
        }
    }

    fn bind_js_expr_export(
        export_name: &str,
        expr: &JsExpr,
        bundle: &JsAotBundle,
        local_fns: &BTreeMap<String, usize>,
        local_classes: &HashMap<String, String>,
        env_consts: &BTreeMap<String, StateValue>,
        exports: &mut BTreeMap<String, JsExportTarget>,
    ) {
        match expr {
            JsExpr::FnRef(id) => {
                exports.insert(export_name.to_string(), JsExportTarget::Function(*id));
                if export_name == "default" {
                    if let Some(fname) = bundle.functions.get(*id).map(|f| &f.name) {
                        if !fname.is_empty() && !fname.starts_with('<') {
                            exports
                                .entry(fname.clone())
                                .or_insert(JsExportTarget::Function(*id));
                        }
                    }
                }
            }
            JsExpr::Object(items) if export_name == "default" => {
                for item in items {
                    if let JsObjItem::Prop { key, val } = item {
                        Self::bind_js_expr_export(
                            key,
                            val,
                            bundle,
                            local_fns,
                            local_classes,
                            env_consts,
                            exports,
                        );
                    }
                }
            }
            JsExpr::Var(name) => {
                if let Some(&id) = local_fns.get(name) {
                    exports.insert(export_name.to_string(), JsExportTarget::Function(id));
                    if export_name == "default" && !name.is_empty() {
                        exports
                            .entry(name.clone())
                            .or_insert(JsExportTarget::Function(id));
                    }
                } else if local_classes.contains_key(name) {
                    if let Some(cid) = bundle.classes.get(name).and_then(|c| c.ctor_fn) {
                        exports.insert(export_name.to_string(), JsExportTarget::ClassCtor(cid));
                        if export_name == "default" && !name.is_empty() {
                            exports
                                .entry(name.clone())
                                .or_insert(JsExportTarget::ClassCtor(cid));
                        }
                    }
                } else if let Some(v) = env_consts.get(name) {
                    exports.insert(export_name.to_string(), JsExportTarget::Const(v.clone()));
                } else {
                    let prefix = format!("{name}.");
                    for (k, id) in local_fns {
                        if let Some(sub) = k.strip_prefix(&prefix) {
                            let target_key = if export_name == "default" {
                                sub.to_string()
                            } else {
                                format!("{export_name}.{sub}")
                            };
                            exports.insert(target_key, JsExportTarget::Function(*id));
                        }
                    }
                    for (k, v) in env_consts {
                        if let Some(sub) = k.strip_prefix(&prefix) {
                            let target_key = if export_name == "default" {
                                sub.to_string()
                            } else {
                                format!("{export_name}.{sub}")
                            };
                            exports.insert(target_key, JsExportTarget::Const(v.clone()));
                        }
                    }
                }
            }
            JsExpr::Prop { target, prop } => {
                if let JsExpr::Var(obj) = target.as_ref() {
                    let dotted = format!("{obj}.{prop}");
                    if let Some(&id) = local_fns.get(&dotted) {
                        exports.insert(export_name.to_string(), JsExportTarget::Function(id));
                        return;
                    }
                    if let Some(v) = env_consts.get(&dotted) {
                        exports.insert(export_name.to_string(), JsExportTarget::Const(v.clone()));
                        return;
                    }
                }
                if let Some(v) = eval_pure_top_expr(expr, bundle, env_consts) {
                    exports.insert(export_name.to_string(), JsExportTarget::Const(v));
                }
            }
            other => {
                if let Some(v) = eval_pure_top_expr(other, bundle, env_consts) {
                    exports.insert(export_name.to_string(), JsExportTarget::Const(v));
                }
            }
        }
    }
}

fn collect_closure_scope_vars(frame: &EvalFrame, scope_id: usize) -> Vec<(String, StateValue)> {
    let scopes = frame.scopes.borrow();
    let mut chain = Vec::new();
    let mut cur = Some(scope_id);
    let mut hops = 0usize;
    while let Some(id) = cur {
        if id == 0 || hops > 32 {
            break;
        }
        hops += 1;
        if let Some(sc) = scopes.get(id) {
            chain.push(sc.vars.clone());
            cur = sc.parent;
        } else {
            break;
        }
    }
    let mut merged = BTreeMap::new();
    for map in chain.into_iter().rev() {
        for (k, v) in map {
            merged.insert(k, v);
        }
    }
    merged.into_iter().collect()
}

fn freeze_top_value(
    val: StateValue,
    bundle: &mut JsAotBundle,
    frame: &EvalFrame,
    depth: usize,
    budget: &mut usize,
    seen: &mut HashSet<(usize, usize)>,
) -> StateValue {
    if depth > 8 || *budget == 0 {
        return val;
    }
    *budget -= 1;
    if let Some((fid, opt_scope)) = decode_fn_val_scope(&val) {
        if let Some(sc) = opt_scope {
            if !seen.insert((fid, sc)) {
                return encode_fn_val(fid);
            }
            let captured = collect_closure_scope_vars(frame, sc);
            if !captured.is_empty() && bundle.functions.len() < 2_500 {
                if let Some(mut cloned) = bundle.functions.get(fid).cloned() {
                    for (k, v) in captured.into_iter().take(24) {
                        if decode_fn_val_scope(&v).is_some_and(|(f, s)| f == fid && s == Some(sc)) {
                            continue;
                        }
                        let fv = freeze_top_value(v, bundle, frame, depth + 1, budget, seen);
                        cloned.captures.push((k, fv));
                    }
                    let new_fid = bundle.push_fn(cloned);
                    return encode_fn_val(new_fid);
                }
            }
        }
        return encode_fn_val(fid);
    }
    match val {
        StateValue::Array(arr) => StateValue::Array(
            arr.into_iter()
                .map(|x| freeze_top_value(x, bundle, frame, depth + 1, budget, seen))
                .collect(),
        ),
        StateValue::Object(map) => {
            let mut out = BTreeMap::new();
            for (k, v) in map {
                out.insert(
                    k,
                    freeze_top_value(v, bundle, frame, depth + 1, budget, seen),
                );
            }
            StateValue::Object(out)
        }
        other => other,
    }
}

fn expr_has_call(expr: &JsExpr) -> bool {
    match expr {
        JsExpr::Call { .. } => true,
        JsExpr::Object(items) => items.iter().any(|it| match it {
            JsObjItem::Prop { val, .. } | JsObjItem::Spread(val) => expr_has_call(val),
            JsObjItem::Computed { key, val } => expr_has_call(key) || expr_has_call(val),
        }),
        JsExpr::Array(items) => items.iter().any(|it| match it {
            JsArrayItem::Val(e) | JsArrayItem::Spread(e) => expr_has_call(e),
        }),
        JsExpr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => expr_has_call(cond) || expr_has_call(then_expr) || expr_has_call(else_expr),
        JsExpr::Binary { left, right, .. } => expr_has_call(left) || expr_has_call(right),
        _ => false,
    }
}

fn expr_calls_unresolved_fn(
    expr: &JsExpr,
    local_fns: &BTreeMap<String, usize>,
    env_consts: &BTreeMap<String, StateValue>,
) -> bool {
    match expr {
        JsExpr::Call { callee, args } => {
            if let JsExpr::Var(cname) = callee.as_ref() {
                if !local_fns.contains_key(cname)
                    && !env_consts.contains_key(cname)
                    && !matches!(
                        cname.as_str(),
                        "Symbol"
                            | "Number"
                            | "String"
                            | "Boolean"
                            | "parseInt"
                            | "parseFloat"
                            | "isNaN"
                            | "isFinite"
                            | "encodeURIComponent"
                            | "decodeURIComponent"
                    )
                {
                    return true;
                }
            }
            expr_calls_unresolved_fn(callee, local_fns, env_consts)
                || args
                    .iter()
                    .any(|a| expr_calls_unresolved_fn(a, local_fns, env_consts))
        }
        JsExpr::Object(items) => items.iter().any(|it| match it {
            JsObjItem::Prop { val, .. } | JsObjItem::Spread(val) => {
                expr_calls_unresolved_fn(val, local_fns, env_consts)
            }
            JsObjItem::Computed { key, val } => {
                expr_calls_unresolved_fn(key, local_fns, env_consts)
                    || expr_calls_unresolved_fn(val, local_fns, env_consts)
            }
        }),
        JsExpr::Array(items) => items.iter().any(|it| match it {
            JsArrayItem::Val(e) | JsArrayItem::Spread(e) => {
                expr_calls_unresolved_fn(e, local_fns, env_consts)
            }
        }),
        JsExpr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            expr_calls_unresolved_fn(cond, local_fns, env_consts)
                || expr_calls_unresolved_fn(then_expr, local_fns, env_consts)
                || expr_calls_unresolved_fn(else_expr, local_fns, env_consts)
        }
        JsExpr::Binary { left, right, .. } => {
            expr_calls_unresolved_fn(left, local_fns, env_consts)
                || expr_calls_unresolved_fn(right, local_fns, env_consts)
        }
        _ => false,
    }
}

fn synthetic_react_module(spec: &str) -> Option<LoadedJsModule> {
    if !matches!(
        spec,
        "react" | "react-dom" | "react-dom/client" | "react/jsx-runtime" | "react/jsx-dev-runtime"
    ) {
        return None;
    }
    let mut exports = BTreeMap::new();
    let mut default_obj = BTreeMap::new();
    for name in [
        "useState",
        "useReducer",
        "useRef",
        "useMemo",
        "useCallback",
        "useEffect",
        "useLayoutEffect",
        "useImperativeHandle",
        "flushSync",
        "useContext",
        "useId",
        "useSyncExternalStore",
        "useTransition",
        "useDeferredValue",
        "createContext",
        "createElement",
        "cloneElement",
        "isValidElement",
        "createPortal",
        "forwardRef",
        "memo",
        "Fragment",
        "jsx",
        "jsxs",
        "jsxDEV",
    ] {
        let val = StateValue::Text(format!("__pn_builtin:React.{name}"));
        exports.insert(name.to_string(), JsExportTarget::Const(val.clone()));
        default_obj.insert(name.to_string(), val);
    }
    let mut children_obj = BTreeMap::new();
    for m in ["toArray", "count", "map", "forEach", "only"] {
        children_obj.insert(
            m.to_string(),
            StateValue::Text(format!("__pn_builtin:React.Children.{m}")),
        );
    }
    let children_val = StateValue::Object(children_obj);
    exports.insert(
        "Children".into(),
        JsExportTarget::Const(children_val.clone()),
    );
    default_obj.insert("Children".into(), children_val);
    default_obj.insert("version".into(), StateValue::Text("19.0.0".into()));
    exports.insert(
        "default".into(),
        JsExportTarget::Const(StateValue::Object(default_obj)),
    );
    Some(LoadedJsModule {
        file_path: PathBuf::from(spec),
        exports,
        fn_props: HashMap::new(),
    })
}

fn synthetic_node_builtin_module(spec: &str) -> Option<LoadedJsModule> {
    let norm = spec.strip_prefix("node:").unwrap_or(spec);
    let mut exports = BTreeMap::new();
    match norm {
        "events" => {
            let ee = StateValue::Text("__pn_builtin:EventEmitter".into());
            exports.insert("EventEmitter".into(), JsExportTarget::Const(ee.clone()));
            exports.insert("default".into(), JsExportTarget::Const(ee));
        }
        "buffer" => {
            let buf = StateValue::Text("__pn_builtin:Buffer".into());
            exports.insert("Buffer".into(), JsExportTarget::Const(buf.clone()));
            exports.insert("SlowBuffer".into(), JsExportTarget::Const(buf));
            let mut def = BTreeMap::new();
            def.insert(
                "Buffer".into(),
                StateValue::Text("__pn_builtin:Buffer".into()),
            );
            exports.insert(
                "default".into(),
                JsExportTarget::Const(StateValue::Object(def)),
            );
        }
        "url" => {
            let u = StateValue::Text("__pn_builtin:URL".into());
            let sp = StateValue::Text("__pn_builtin:URLSearchParams".into());
            exports.insert("URL".into(), JsExportTarget::Const(u.clone()));
            exports.insert("URLSearchParams".into(), JsExportTarget::Const(sp.clone()));
            let mut def = BTreeMap::new();
            def.insert("URL".into(), u);
            def.insert("URLSearchParams".into(), sp);
            exports.insert(
                "default".into(),
                JsExportTarget::Const(StateValue::Object(def)),
            );
        }
        "stream" | "stream/web" => {
            let r = StateValue::Text("__pn_builtin:ReadableStream".into());
            let w = StateValue::Text("__pn_builtin:WritableStream".into());
            let t = StateValue::Text("__pn_builtin:TransformStream".into());
            exports.insert("Readable".into(), JsExportTarget::Const(r.clone()));
            exports.insert("ReadableStream".into(), JsExportTarget::Const(r.clone()));
            exports.insert("Writable".into(), JsExportTarget::Const(w.clone()));
            exports.insert("WritableStream".into(), JsExportTarget::Const(w));
            exports.insert("Transform".into(), JsExportTarget::Const(t.clone()));
            exports.insert("PassThrough".into(), JsExportTarget::Const(t.clone()));
            exports.insert("Duplex".into(), JsExportTarget::Const(t.clone()));
            exports.insert("TransformStream".into(), JsExportTarget::Const(t));
            exports.insert("Stream".into(), JsExportTarget::Const(r.clone()));
            exports.insert("default".into(), JsExportTarget::Const(r));
        }
        "util" => {
            exports.insert(
                "TextEncoder".into(),
                JsExportTarget::Const(StateValue::Text("__pn_builtin:TextEncoder".into())),
            );
            exports.insert(
                "TextDecoder".into(),
                JsExportTarget::Const(StateValue::Text("__pn_builtin:TextDecoder".into())),
            );
            exports.insert(
                "inherits".into(),
                JsExportTarget::Const(StateValue::Text("__pn_builtin:util.inherits".into())),
            );
        }
        "crypto" => {
            exports.insert(
                "randomUUID".into(),
                JsExportTarget::Const(StateValue::Text("__pn_builtin:crypto.randomUUID".into())),
            );
            exports.insert(
                "getRandomValues".into(),
                JsExportTarget::Const(StateValue::Text(
                    "__pn_builtin:crypto.getRandomValues".into(),
                )),
            );
        }
        _ => return None,
    }
    Some(LoadedJsModule {
        file_path: PathBuf::from(spec),
        exports,
        fn_props: HashMap::new(),
    })
}

fn freeze_runtime_closures(val: StateValue, frame: &EvalFrame, depth: usize) -> StateValue {
    if depth > 6 {
        return val;
    }
    if let Some((fid, Some(sc))) = decode_fn_val_scope(&val) {
        let captured = collect_closure_scope_vars(frame, sc);
        if !captured.is_empty() {
            let mut env_obj = BTreeMap::new();
            for (k, v) in captured.into_iter().take(24) {
                if decode_fn_val_scope(&v).is_some_and(|(f, s)| f == fid && s == Some(sc)) {
                    continue;
                }
                env_obj.insert(k, freeze_runtime_closures(v, frame, depth + 1));
            }
            let mut bound = BTreeMap::new();
            bound.insert("__pn_bound_fn".into(), StateValue::Int(fid as i64));
            bound.insert("__pn_this".into(), StateValue::Null);
            bound.insert("__pn_args".into(), StateValue::Array(Vec::new()));
            bound.insert("__pn_env".into(), StateValue::Object(env_obj));
            return StateValue::Object(bound);
        }
    }
    match val {
        StateValue::Array(arr) => StateValue::Array(
            arr.into_iter()
                .map(|x| freeze_runtime_closures(x, frame, depth + 1))
                .collect(),
        ),
        StateValue::Object(map) => {
            if map.contains_key("__pn_bound_fn") {
                return StateValue::Object(map);
            }
            let mut out = BTreeMap::new();
            for (k, v) in map {
                out.insert(k, freeze_runtime_closures(v, frame, depth + 1));
            }
            StateValue::Object(out)
        }
        other => other,
    }
}

pub fn eval_top_expr_frozen(
    expr: &JsExpr,
    bundle: &mut JsAotBundle,
    consts: &BTreeMap<String, StateValue>,
    local_fns: &BTreeMap<String, usize>,
) -> Option<StateValue> {
    if local_fns.len() > 256 {
        return eval_pure_top_expr(expr, bundle, consts);
    }
    let mut env = EvalFrame::new_with_fuel(2_000);
    let mut proc_env = BTreeMap::new();
    proc_env.insert("env".into(), StateValue::Object(BTreeMap::new()));
    proc_env.insert("argv".into(), StateValue::Array(Vec::new()));
    proc_env.insert("platform".into(), StateValue::Text("darwin".into()));
    let mut stdout_obj = BTreeMap::new();
    stdout_obj.insert("isTTY".into(), StateValue::Bool(false));
    proc_env.insert("stdout".into(), StateValue::Object(stdout_obj));
    env.decl_var("process".into(), StateValue::Object(proc_env));
    for (k, &fid) in local_fns {
        env.decl_var(k.clone(), encode_fn_val(fid));
    }
    for (k, v) in consts {
        env.decl_var(k.clone(), v.clone());
    }
    let val = eval_js_expr_in(expr, bundle, &mut env).ok()?;
    if matches!(val, StateValue::Null) {
        if let JsExpr::Var(v) = expr {
            if !consts.contains_key(v) && !local_fns.contains_key(v) {
                return None;
            }
        } else if matches!(expr, JsExpr::Call { .. }) {
            // If callee didn't exist yet (hoisted function), let pass 2 retry
            if let JsExpr::Call { callee, .. } = expr {
                if let JsExpr::Var(cname) = callee.as_ref() {
                    if !local_fns.contains_key(cname) && !consts.contains_key(cname) {
                        return None;
                    }
                }
            }
        }
    }
    let mut budget = 128usize;
    let mut seen = HashSet::new();
    Some(freeze_top_value(
        val,
        bundle,
        &env,
        0,
        &mut budget,
        &mut seen,
    ))
}

fn bind_frozen_value_export(
    export_name: &str,
    val: StateValue,
    exports: &mut BTreeMap<String, JsExportTarget>,
) {
    if let Some(fid) = decode_fn_val(&val) {
        exports.insert(export_name.to_string(), JsExportTarget::Function(fid));
        return;
    }
    if export_name == "default" {
        if let StateValue::Object(ref map) = val {
            for (k, v) in map {
                if !k.starts_with("__") {
                    if let Some(fid) = decode_fn_val(v) {
                        exports
                            .entry(k.clone())
                            .or_insert(JsExportTarget::Function(fid));
                    } else {
                        exports
                            .entry(k.clone())
                            .or_insert(JsExportTarget::Const(v.clone()));
                    }
                }
            }
        }
    }
    exports.insert(export_name.to_string(), JsExportTarget::Const(val));
}

fn eval_pure_top_expr(
    expr: &JsExpr,
    bundle: &JsAotBundle,
    consts: &BTreeMap<String, StateValue>,
) -> Option<StateValue> {
    let mut needed = HashSet::new();
    collect_expr_vars(expr, &mut needed);
    let mut env = EvalFrame::new_with_fuel(2_000);
    for k in needed {
        if let Some(v) = consts.get(&k) {
            env.decl_var(k, v.clone());
        }
    }
    eval_js_expr_in(expr, bundle, &mut env).ok()
}

/// Checks a JS/TS file for unsupported dynamic execution constructs (`eval`, `new Function`, `.node` addons, `Proxy`).
pub fn check_js_hazards(src: &str, path: &Path) -> Result<(), CompileError> {
    let checks: &[(&str, &str, &str)] = &[
        ("eval(", "PING-E1301", "Dynamic `eval()` cannot be AOT-compiled natively without embedding a JS engine"),
        ("new Function(", "PING-E1302", "Dynamic `new Function()` cannot be AOT-compiled natively without embedding a JS engine"),
        ("new Proxy(", "PING-E1301", "Runtime `new Proxy()` meta-programming is unsupported in static Native AOT"),
        ("process.binding(", "PING-E1305", "Node.js native binary addon `process.binding()` is unsupported in client Native AOT"),
        (".node\"", "PING-E1305", "Node.js native `.node` addon binary cannot be compiled into client Native AOT"),
        (".node'", "PING-E1305", "Node.js native `.node` addon binary cannot be compiled into client Native AOT"),
    ];
    for (idx, line) in src.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") || trimmed.starts_with('*') {
            continue;
        }
        for &(pat, code, msg) in checks {
            if trimmed.contains(pat)
                && !(pat == "process.binding(" && trimmed.contains("freeProcess.binding"))
            {
                return Err(CompileError {
                    code: code.to_string(),
                    file: Some(path.display().to_string()),
                    message: msg.to_string(),
                    line: idx + 1,
                    col: 1,
                });
            }
        }
    }
    Ok(())
}

// -----------------------------------------------------------------------------
// Real SVG Extraction from `node_modules` (`react-icons` & `lucide-react`)
// -----------------------------------------------------------------------------

fn find_pkg_root_from_entry(entry: &Path) -> Option<PathBuf> {
    let mut cur = entry.parent();
    while let Some(dir) = cur {
        if dir.join("package.json").is_file() {
            return Some(dir.to_path_buf());
        }
        cur = dir.parent();
    }
    None
}

fn extract_icon_descriptor_recursive(
    file: &Path,
    icon_name: &str,
    visited: &mut HashSet<PathBuf>,
    depth: usize,
) -> Option<IconSvgDescriptor> {
    if depth > 6 {
        return None;
    }
    let canon = fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    if !visited.insert(canon) {
        return None;
    }
    let src = fs::read_to_string(file).ok()?;

    // 1. Direct `react-icons` GenIcon(...) match around `icon_name`
    if let Some(desc) = extract_react_icons_genicon(&src, icon_name) {
        return Some(desc);
    }

    // 2. Direct `lucide-react` createLucideIcon(...) match
    if let Some(desc) = extract_lucide_icon_nodes(&src, icon_name) {
        return Some(desc);
    }

    // 3. Follow barrel `export * from "..."` or `export { FaHome } from "..."`
    let dir = file.parent()?;
    for line in src.lines() {
        let trimmed = line.trim();
        if (trimmed.starts_with("export ") || trimmed.starts_with("__exportStar("))
            && trimmed.contains("from ")
        {
            if let Some((_, rhs)) = trimmed.split_once("from ") {
                let spec = rhs
                    .trim()
                    .trim_end_matches(';')
                    .trim_matches('"')
                    .trim_matches('\'');
                if spec.starts_with('.') {
                    if let Some(next_path) = probe_rel_file(dir, spec) {
                        if let Some(found) = extract_icon_descriptor_recursive(
                            &next_path,
                            icon_name,
                            visited,
                            depth + 1,
                        ) {
                            return Some(found);
                        }
                    }
                }
            }
        }
    }
    None
}

fn probe_rel_file(base: &Path, rel: &str) -> Option<PathBuf> {
    let raw = base.join(rel);
    if raw.is_file() {
        return Some(raw);
    }
    for ext in ["mjs", "js", "cjs", "ts"] {
        let cand = base.join(format!("{rel}.{ext}"));
        if cand.is_file() {
            return Some(cand);
        }
    }
    for idx in ["index.mjs", "index.js", "index.cjs"] {
        let cand = raw.join(idx);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

fn extract_react_icons_genicon(src: &str, icon_name: &str) -> Option<IconSvgDescriptor> {
    // Matches patterns like:
    // `export function FaHome (props) { return GenIcon({...})(props); }`
    // `module.exports.FaHome = function FaHome (props) { return GenIcon({...})(props); }`
    let needles = [
        format!("function {icon_name}"),
        format!("exports.{icon_name}"),
        format!("const {icon_name}"),
        format!("var {icon_name}"),
    ];
    let mut search_from = None;
    for needle in &needles {
        if let Some(pos) = src.find(needle) {
            search_from = Some(pos);
            break;
        }
    }
    let start_pos = search_from?;
    let tail = &src[start_pos..src.len().min(start_pos + 16_384)];
    let gen_pos = tail.find("GenIcon(")?;
    let obj_slice = &tail[gen_pos + "GenIcon(".len()..];
    let json_text = extract_balanced_braces(obj_slice)?;
    let normalized = normalize_js_object_to_json(&json_text);
    let StateValue::Object(root) = parse_json(&normalized).ok()? else {
        return None;
    };
    let view_box = root
        .get("attr")
        .and_then(|a| match a {
            StateValue::Object(m) => m.get("viewBox").map(StateValue::display),
            _ => None,
        })
        .unwrap_or_else(|| "0 0 24 24".to_string());
    let mut inner = String::new();
    if let Some(StateValue::Array(children)) = root.get("child") {
        append_genicon_children(children, &mut inner);
    }
    if inner.is_empty() {
        return None;
    }
    Some(IconSvgDescriptor {
        view_box,
        stroke_mode: false,
        inner_markup: inner,
    })
}

fn append_genicon_children(children: &[StateValue], out: &mut String) {
    for child in children {
        let StateValue::Object(map) = child else {
            continue;
        };
        let tag = map.get("tag").map(StateValue::display).unwrap_or_default();
        if tag.is_empty() {
            continue;
        }
        out.push('<');
        out.push_str(&tag);
        if let Some(StateValue::Object(attrs)) = map.get("attr") {
            for (k, v) in attrs {
                out.push(' ');
                out.push_str(k);
                out.push_str("=\"");
                out.push_str(&v.display().replace('"', "&quot;"));
                out.push('"');
            }
        }
        if let Some(StateValue::Array(grand)) = map.get("child") {
            if grand.is_empty() {
                out.push_str("/>");
            } else {
                out.push('>');
                append_genicon_children(grand, out);
                out.push_str("</");
                out.push_str(&tag);
                out.push('>');
            }
        } else {
            out.push_str("/>");
        }
    }
}

fn extract_lucide_icon_nodes(src: &str, icon_name: &str) -> Option<IconSvgDescriptor> {
    // Support both per-icon file `__iconNode = [...]` and barrel `createLucideIcon("Camera", [...])`
    let slice = if let Some(pos) = src.find("__iconNode") {
        &src[pos..]
    } else {
        let needle = format!("const {icon_name}");
        let pos = src
            .find(&needle)
            .or_else(|| src.find(&format!("exports.{icon_name}")))?;
        &src[pos..]
    };
    let arr_start = slice.find('[')?;
    let arr_text = extract_balanced_brackets(&slice[arr_start..])?;
    let normalized = normalize_js_object_to_json(&arr_text);
    let StateValue::Array(nodes) = parse_json(&normalized).ok()? else {
        return None;
    };
    let mut inner = String::new();
    for entry in nodes {
        let StateValue::Array(pair) = entry else {
            continue;
        };
        let Some(tag) = pair.first().map(StateValue::display) else {
            continue;
        };
        inner.push('<');
        inner.push_str(&tag);
        if let Some(StateValue::Object(attrs)) = pair.get(1) {
            for (k, v) in attrs {
                if k == "key" {
                    continue;
                }
                inner.push(' ');
                inner.push_str(k);
                inner.push_str("=\"");
                inner.push_str(&v.display().replace('"', "&quot;"));
                inner.push('"');
            }
        }
        inner.push_str("/>");
    }
    if inner.is_empty() {
        return None;
    }
    Some(IconSvgDescriptor {
        view_box: "0 0 24 24".into(),
        stroke_mode: true,
        inner_markup: inner,
    })
}

fn extract_balanced_braces(s: &str) -> Option<String> {
    extract_balanced_pair(s, '{', '}')
}

fn extract_balanced_brackets(s: &str) -> Option<String> {
    extract_balanced_pair(s, '[', ']')
}

fn extract_balanced_pair(s: &str, open: char, close: char) -> Option<String> {
    let mut start = None;
    let mut depth = 0usize;
    let mut in_str: Option<char> = None;
    let mut escaped = false;
    for (idx, ch) in s.char_indices() {
        if let Some(q) = in_str {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                in_str = None;
            }
            continue;
        }
        if ch == '"' || ch == '\'' {
            in_str = Some(ch);
            continue;
        }
        if ch == open {
            if start.is_none() {
                start = Some(idx);
            }
            depth += 1;
        } else if ch == close && depth > 0 {
            depth -= 1;
            if depth == 0 {
                return Some(s[start?..=idx].to_string());
            }
        }
    }
    None
}

fn normalize_js_object_to_json(raw: &str) -> String {
    // Converts unquoted JS object keys `{ d: "M1 2" }` -> `{"d":"M1 2"}` and single quotes -> double quotes
    let mut out = String::with_capacity(raw.len() + 32);
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '"' || ch == '\'' {
            let quote = ch;
            out.push('"');
            i += 1;
            while i < chars.len() && chars[i] != quote {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    let next = chars[i + 1];
                    if quote == '\'' && next == '\'' {
                        out.push('\'');
                    } else if quote == '\'' && next == '"' {
                        out.push_str("\\\"");
                    } else {
                        out.push('\\');
                        out.push(next);
                    }
                    i += 2;
                    continue;
                }
                if chars[i] == '"' && quote == '\'' {
                    out.push_str("\\\"");
                } else {
                    out.push(chars[i]);
                }
                i += 1;
            }
            out.push('"');
            i += 1;
            continue;
        }
        // Unquoted identifier key followed by `:` (e.g., `viewBox: "..."`)
        if ch.is_ascii_alphabetic() || ch == '_' || ch == '$' {
            let start = i;
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '$')
            {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let mut look = i;
            while look < chars.len() && chars[look].is_whitespace() {
                look += 1;
            }
            if look < chars.len() && chars[look] == ':' {
                out.push('"');
                out.push_str(&word);
                out.push('"');
            } else {
                out.push_str(&word);
            }
            continue;
        }
        // Strip trailing commas before `}` or `]`
        if ch == ',' {
            let mut look = i + 1;
            while look < chars.len() && chars[look].is_whitespace() {
                look += 1;
            }
            if look < chars.len() && (chars[look] == '}' || chars[look] == ']') {
                i += 1;
                continue;
            }
        }
        out.push(ch);
        i += 1;
    }
    out
}

// -----------------------------------------------------------------------------
// General JS/TS Tokenizer & Recursive-Descent Parser
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum JsTokKind {
    Ident(String),
    Num(f64, bool),
    Str(String),
    TemplateRaw(String),
    Regex(String, String),
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Dot,
    DotDotDot,
    Comma,
    Colon,
    Semicolon,
    Question,
    QuestionQuestion,
    OptionalDot,
    Arrow,
    Equal,
    PlusEqual,
    MinusEqual,
    StarEqual,
    SlashEqual,
    PercentEqual,
    PipeEqual,
    AmpEqual,
    CaretEqual,
    PlusPlus,
    MinusMinus,
    EqEq,
    EqEqEq,
    NotEq,
    NotEqEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    Plus,
    Minus,
    Star,
    StarStar,
    Slash,
    Percent,
    Bang,
    Tilde,
    AndAnd,
    OrOr,
    Amp,
    Pipe,
    Caret,
    Shl,
    Shr,
    Ushr,
    Eof,
}

#[derive(Debug, Clone)]
struct JsTok {
    kind: JsTokKind,
    line: usize,
    col: usize,
}

fn regex_can_follow(prev: Option<&JsTokKind>) -> bool {
    match prev {
        None => true,
        Some(
            JsTokKind::LParen
            | JsTokKind::LBrace
            | JsTokKind::LBracket
            | JsTokKind::Comma
            | JsTokKind::Colon
            | JsTokKind::Semicolon
            | JsTokKind::Question
            | JsTokKind::QuestionQuestion
            | JsTokKind::Arrow
            | JsTokKind::Equal
            | JsTokKind::PlusEqual
            | JsTokKind::MinusEqual
            | JsTokKind::StarEqual
            | JsTokKind::SlashEqual
            | JsTokKind::EqEq
            | JsTokKind::EqEqEq
            | JsTokKind::NotEq
            | JsTokKind::NotEqEq
            | JsTokKind::Lt
            | JsTokKind::LtEq
            | JsTokKind::Gt
            | JsTokKind::GtEq
            | JsTokKind::Plus
            | JsTokKind::Minus
            | JsTokKind::Star
            | JsTokKind::Slash
            | JsTokKind::Percent
            | JsTokKind::Bang
            | JsTokKind::AndAnd
            | JsTokKind::OrOr
            | JsTokKind::Amp
            | JsTokKind::Pipe
            | JsTokKind::Caret,
        ) => true,
        Some(JsTokKind::Ident(k)) => matches!(
            k.as_str(),
            "return" | "throw" | "case" | "default" | "typeof" | "else"
        ),
        _ => false,
    }
}

fn push_escaped_js_char(out: &mut String, bytes: &[u8], src: &str, i: &mut usize) {
    if *i >= bytes.len() {
        return;
    }
    match bytes[*i] {
        b'n' => {
            out.push('\n');
            *i += 1;
        }
        b'r' => {
            out.push('\r');
            *i += 1;
        }
        b't' => {
            out.push('\t');
            *i += 1;
        }
        b'0' => {
            out.push('\0');
            *i += 1;
        }
        b'\\' => {
            out.push('\\');
            *i += 1;
        }
        b'\'' => {
            out.push('\'');
            *i += 1;
        }
        b'"' => {
            out.push('"');
            *i += 1;
        }
        b'x' if *i + 2 < bytes.len() => {
            if let Ok(hex) = std::str::from_utf8(&bytes[*i + 1..*i + 3]) {
                if let Ok(v) = u32::from_str_radix(hex, 16) {
                    if let Some(ch) = char::from_u32(v) {
                        out.push(ch);
                        *i += 3;
                        return;
                    }
                }
            }
            out.push('x');
            *i += 1;
        }
        b'u' => {
            *i += 1;
            if *i < bytes.len() && bytes[*i] == b'{' {
                *i += 1;
                let start = *i;
                while *i < bytes.len() && bytes[*i] != b'}' && bytes[*i].is_ascii_hexdigit() {
                    *i += 1;
                }
                if let Ok(hex) = std::str::from_utf8(&bytes[start..*i]) {
                    if let Ok(v) = u32::from_str_radix(hex, 16) {
                        if let Some(ch) = char::from_u32(v) {
                            out.push(ch);
                        }
                    }
                }
                if *i < bytes.len() && bytes[*i] == b'}' {
                    *i += 1;
                }
            } else if *i + 4 <= bytes.len() {
                if let Ok(hex) = std::str::from_utf8(&bytes[*i..*i + 4]) {
                    if let Ok(v) = u32::from_str_radix(hex, 16) {
                        if let Some(ch) = char::from_u32(v) {
                            out.push(ch);
                            *i += 4;
                            return;
                        }
                    }
                }
                out.push('u');
            } else {
                out.push('u');
            }
        }
        other if other < 0x80 => {
            out.push(other as char);
            *i += 1;
        }
        _ => {
            if let Some(c) = src[*i..].chars().next() {
                out.push(c);
                *i += c.len_utf8();
            } else {
                *i += 1;
            }
        }
    }
}

fn tokenize_js(src: &str, path: &Path) -> Result<Vec<JsTok>, CompileError> {
    let bytes = src.as_bytes();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut line_start = 0usize;
    let mut toks: Vec<JsTok> = Vec::new();

    let push_tok =
        |toks: &mut Vec<JsTok>, kind: JsTokKind, line: usize, start: usize, ls: usize| {
            toks.push(JsTok {
                kind,
                line,
                col: start.saturating_sub(ls) + 1,
            });
        };

    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\n' {
            line += 1;
            i += 1;
            line_start = i;
            continue;
        }
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Comments
        if b == b'/' && i + 1 < bytes.len() {
            if bytes[i + 1] == b'/' {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            if bytes[i + 1] == b'*' {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    if bytes[i] == b'\n' {
                        line += 1;
                        line_start = i + 1;
                    }
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
                continue;
            }
        }

        let start = i;
        // Regex literal `/pattern/flags`
        if b == b'/' && regex_can_follow(toks.last().map(|t| &t.kind)) {
            i += 1;
            let mut pat = String::new();
            let mut in_class = false;
            while i < bytes.len() && bytes[i] != b'\n' {
                let c = src[i..].chars().next().unwrap();
                if c == '\\' {
                    pat.push(c);
                    i += 1;
                    if i < bytes.len() {
                        let next_c = src[i..].chars().next().unwrap();
                        pat.push(next_c);
                        i += next_c.len_utf8();
                    }
                    continue;
                }
                if c == '[' {
                    in_class = true;
                } else if c == ']' {
                    in_class = false;
                } else if c == '/' && !in_class {
                    i += 1;
                    break;
                }
                pat.push(c);
                i += c.len_utf8();
            }
            let mut flags = String::new();
            while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                flags.push(bytes[i] as char);
                i += 1;
            }
            push_tok(
                &mut toks,
                JsTokKind::Regex(pat, flags),
                line,
                start,
                line_start,
            );
            continue;
        }

        // Template literal `` `...` ``
        if b == b'`' {
            i += 1;
            let mut raw = String::new();
            let mut brace_depth = 0usize;
            while i < bytes.len() {
                let c = src[i..].chars().next().unwrap();
                if c == '\n' {
                    line += 1;
                    line_start = i + 1;
                }
                if c == '\\' {
                    i += 1;
                    push_escaped_js_char(&mut raw, bytes, src, &mut i);
                    continue;
                }
                if c == '$' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                    raw.push_str("${");
                    brace_depth += 1;
                    i += 2;
                    continue;
                }
                if c == '}' && brace_depth > 0 {
                    brace_depth -= 1;
                    raw.push('}');
                    i += 1;
                    continue;
                }
                if c == '`' && brace_depth == 0 {
                    i += 1;
                    break;
                }
                raw.push(c);
                i += c.len_utf8();
            }
            push_tok(
                &mut toks,
                JsTokKind::TemplateRaw(raw),
                line,
                start,
                line_start,
            );
            continue;
        }

        // String literal `'...'` or `"..."`
        if b == b'"' || b == b'\'' {
            let quote = b;
            i += 1;
            let mut s = String::new();
            while i < bytes.len() && bytes[i] != quote {
                if bytes[i] == b'\n' {
                    line += 1;
                    line_start = i + 1;
                }
                if bytes[i] == b'\\' {
                    i += 1;
                    push_escaped_js_char(&mut s, bytes, src, &mut i);
                    continue;
                }
                let c = src[i..].chars().next().unwrap();
                s.push(c);
                i += c.len_utf8();
            }
            if i < bytes.len() && bytes[i] == quote {
                i += 1;
            }
            push_tok(&mut toks, JsTokKind::Str(s), line, start, line_start);
            continue;
        }

        // Numbers
        if b.is_ascii_digit() {
            if b == b'0' && i + 1 < bytes.len() && (bytes[i + 1] == b'x' || bytes[i + 1] == b'X') {
                i += 2;
                let hstart = i;
                while i < bytes.len() && (bytes[i].is_ascii_hexdigit() || bytes[i] == b'_') {
                    i += 1;
                }
                let cleaned = src[hstart..i].replace('_', "");
                let val = i64::from_str_radix(&cleaned, 16).unwrap_or(0) as f64;
                push_tok(
                    &mut toks,
                    JsTokKind::Num(val, false),
                    line,
                    start,
                    line_start,
                );
                continue;
            }
            let mut is_float = false;
            while i < bytes.len()
                && (bytes[i].is_ascii_digit() || bytes[i] == b'_' || bytes[i] == b'.')
            {
                if bytes[i] == b'.' {
                    if is_float || (i + 1 < bytes.len() && !bytes[i + 1].is_ascii_digit()) {
                        break;
                    }
                    is_float = true;
                }
                i += 1;
            }
            let cleaned = src[start..i].replace('_', "");
            let val = cleaned.parse::<f64>().map_err(|_| CompileError {
                code: "PING-E0002".into(),
                file: Some(path.display().to_string()),
                message: format!("Invalid numeric literal `{cleaned}`"),
                line,
                col: start.saturating_sub(line_start) + 1,
            })?;
            push_tok(
                &mut toks,
                JsTokKind::Num(val, is_float),
                line,
                start,
                line_start,
            );
            continue;
        }

        // Identifiers / keywords (including `#privateField`)
        if b.is_ascii_alphabetic()
            || b == b'_'
            || b == b'$'
            || (b == b'#'
                && i + 1 < bytes.len()
                && (bytes[i + 1].is_ascii_alphabetic() || bytes[i + 1] == b'_'))
        {
            i += 1;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'$')
            {
                i += 1;
            }
            let id = src[start..i].to_string();
            push_tok(&mut toks, JsTokKind::Ident(id), line, start, line_start);
            continue;
        }

        // Multi-char punctuation
        let rest_bytes = &bytes[i..];
        let matched: Option<(&str, JsTokKind)> = [
            ("===", JsTokKind::EqEqEq),
            ("!==", JsTokKind::NotEqEq),
            (">>>", JsTokKind::Ushr),
            ("...", JsTokKind::DotDotDot),
            ("==", JsTokKind::EqEq),
            ("!=", JsTokKind::NotEq),
            ("<=", JsTokKind::LtEq),
            (">=", JsTokKind::GtEq),
            ("=>", JsTokKind::Arrow),
            ("&&", JsTokKind::AndAnd),
            ("||", JsTokKind::OrOr),
            ("??", JsTokKind::QuestionQuestion),
            ("?.", JsTokKind::OptionalDot),
            ("+=", JsTokKind::PlusEqual),
            ("-=", JsTokKind::MinusEqual),
            ("*=", JsTokKind::StarEqual),
            ("/=", JsTokKind::SlashEqual),
            ("%=", JsTokKind::PercentEqual),
            ("|=", JsTokKind::PipeEqual),
            ("&=", JsTokKind::AmpEqual),
            ("^=", JsTokKind::CaretEqual),
            ("++", JsTokKind::PlusPlus),
            ("--", JsTokKind::MinusMinus),
            ("**", JsTokKind::StarStar),
            ("<<", JsTokKind::Shl),
            (">>", JsTokKind::Shr),
        ]
        .into_iter()
        .find(|(pat, _)| rest_bytes.starts_with(pat.as_bytes()));

        if let Some((pat, kind)) = matched {
            if kind == JsTokKind::OptionalDot
                && rest_bytes.get(2).is_some_and(|c| c.is_ascii_digit())
            {
                i += 1;
                push_tok(&mut toks, JsTokKind::Question, line, start, line_start);
                continue;
            }
            i += pat.len();
            push_tok(&mut toks, kind, line, start, line_start);
            continue;
        }

        let single = match b {
            b'(' => JsTokKind::LParen,
            b')' => JsTokKind::RParen,
            b'{' => JsTokKind::LBrace,
            b'}' => JsTokKind::RBrace,
            b'[' => JsTokKind::LBracket,
            b']' => JsTokKind::RBracket,
            b'.' => JsTokKind::Dot,
            b',' => JsTokKind::Comma,
            b':' => JsTokKind::Colon,
            b';' => JsTokKind::Semicolon,
            b'?' => JsTokKind::Question,
            b'=' => JsTokKind::Equal,
            b'<' => JsTokKind::Lt,
            b'>' => JsTokKind::Gt,
            b'+' => JsTokKind::Plus,
            b'-' => JsTokKind::Minus,
            b'*' => JsTokKind::Star,
            b'/' => JsTokKind::Slash,
            b'%' => JsTokKind::Percent,
            b'!' => JsTokKind::Bang,
            b'~' => JsTokKind::Tilde,
            b'&' => JsTokKind::Amp,
            b'|' => JsTokKind::Pipe,
            b'^' => JsTokKind::Caret,
            _ => {
                let step = src
                    .get(i..)
                    .and_then(|s| s.chars().next())
                    .map(|c| c.len_utf8())
                    .unwrap_or(1);
                i += step;
                continue;
            }
        };
        i += 1;
        push_tok(&mut toks, single, line, start, line_start);
    }

    push_tok(&mut toks, JsTokKind::Eof, line, bytes.len(), line_start);
    Ok(toks)
}

struct JsParser<'a> {
    tokens: &'a [JsTok],
    pos: usize,
    file_name: &'a str,
    depth: usize,
    fatal_error: Option<CompileError>,
}

impl<'a> JsParser<'a> {
    fn new(tokens: &'a [JsTok], file_name: &'a str) -> Self {
        Self {
            tokens,
            pos: 0,
            file_name,
            depth: 0,
            fatal_error: None,
        }
    }

    fn err_depth(&mut self) -> CompileError {
        let tok = self.peek().clone();
        let err = CompileError {
            code: "PING-E1307".into(),
            file: Some(self.file_name.to_string()),
            message: format!(
                "JavaScript AST nesting depth limit exceeded (max {MAX_JS_PARSE_DEPTH})"
            ),
            line: tok.line,
            col: tok.col,
        };
        if self.fatal_error.is_none() {
            self.fatal_error = Some(err.clone());
        }
        err
    }

    fn peek(&self) -> &JsTok {
        static EOF_TOK: JsTok = JsTok {
            kind: JsTokKind::Eof,
            line: 0,
            col: 0,
        };
        self.tokens.get(self.pos).unwrap_or(&EOF_TOK)
    }

    fn peek_n(&self, n: usize) -> &JsTok {
        static EOF_TOK: JsTok = JsTok {
            kind: JsTokKind::Eof,
            line: 0,
            col: 0,
        };
        self.tokens.get(self.pos + n).unwrap_or(&EOF_TOK)
    }

    fn bump(&mut self) -> JsTok {
        let t = self.peek().clone();
        if self.pos < self.tokens.len() {
            self.pos += 1;
        }
        t
    }

    fn is_kw(&self, kw: &str) -> bool {
        matches!(&self.peek().kind, JsTokKind::Ident(s) if s == kw)
    }

    fn eat_kw(&mut self, kw: &str) -> bool {
        if self.is_kw(kw) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn eat_kind(&mut self, kind: &JsTokKind) -> bool {
        if &self.peek().kind == kind {
            self.bump();
            true
        } else {
            false
        }
    }

    fn try_ident(&mut self) -> Option<String> {
        if let JsTokKind::Ident(s) = self.peek().kind.clone() {
            self.bump();
            Some(s)
        } else {
            None
        }
    }

    fn expect_kind(&mut self, kind: &JsTokKind) -> Result<(), CompileError> {
        if &self.peek().kind == kind {
            self.bump();
            Ok(())
        } else {
            Err(CompileError {
                code: "PING-E1310".into(),
                file: Some(self.file_name.to_string()),
                message: format!("Expected {:?}, found {:?}", kind, self.peek().kind),
                line: self.peek().line,
                col: self.peek().col,
            })
        }
    }

    fn skip_semi(&mut self) {
        while self.peek().kind == JsTokKind::Semicolon {
            self.bump();
        }
    }

    fn skip_ts_generics(&mut self) {
        if self.peek().kind != JsTokKind::Lt {
            return;
        }
        let save = self.pos;
        self.bump();
        let mut depth = 1usize;
        while depth > 0 && self.peek().kind != JsTokKind::Eof {
            match self.peek().kind {
                JsTokKind::Lt => depth += 1,
                JsTokKind::Gt => depth -= 1,
                JsTokKind::Semicolon | JsTokKind::LBrace => {
                    self.pos = save;
                    return;
                }
                _ => {}
            }
            self.bump();
        }
    }

    fn skip_ts_type_annotation(&mut self) {
        if self.peek().kind != JsTokKind::Colon {
            return;
        }
        self.bump();
        let mut depth = 0usize;
        while self.peek().kind != JsTokKind::Eof {
            match self.peek().kind {
                JsTokKind::LParen | JsTokKind::LBrace | JsTokKind::LBracket | JsTokKind::Lt => {
                    depth += 1;
                    self.bump();
                }
                JsTokKind::RParen | JsTokKind::RBrace | JsTokKind::RBracket | JsTokKind::Gt => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                    self.bump();
                }
                JsTokKind::Equal | JsTokKind::Comma | JsTokKind::Semicolon if depth == 0 => break,
                _ => {
                    self.bump();
                }
            }
        }
    }

    fn skip_stmt(&mut self) {
        let mut depth = 0usize;
        while self.peek().kind != JsTokKind::Eof {
            match self.bump().kind {
                JsTokKind::LBrace => depth += 1,
                JsTokKind::RBrace => {
                    if depth <= 1 {
                        break;
                    }
                    depth -= 1;
                }
                JsTokKind::Semicolon if depth == 0 => break,
                _ => {}
            }
        }
    }

    fn parse_params(
        &mut self,
        bundle: &mut JsAotBundle,
        local_fns: &BTreeMap<String, usize>,
        env_consts: &BTreeMap<String, StateValue>,
        local_classes: &HashMap<String, String>,
    ) -> Result<(Vec<JsParam>, Option<String>), CompileError> {
        self.expect_kind(&JsTokKind::LParen)?;
        let mut params = Vec::new();
        let mut rest = None;
        while self.peek().kind != JsTokKind::RParen && self.peek().kind != JsTokKind::Eof {
            let before = self.pos;
            if self.eat_kind(&JsTokKind::DotDotDot) {
                rest = self.try_ident();
                self.skip_ts_type_annotation();
                let _ = self.eat_kind(&JsTokKind::Comma);
                break;
            }
            let pat = self.parse_pattern(bundle, local_fns, env_consts, local_classes)?;
            self.skip_ts_type_annotation();
            let default = if self.eat_kind(&JsTokKind::Equal) {
                Some(self.parse_expr(bundle, local_fns, env_consts, local_classes)?)
            } else {
                None
            };
            params.push(JsParam {
                pattern: pat,
                default,
            });
            let _ = self.eat_kind(&JsTokKind::Comma);
            if self.pos == before {
                self.bump();
            }
        }
        self.expect_kind(&JsTokKind::RParen)?;
        // Optional TypeScript return type `: Type` before `{` or `=>`
        if self.peek().kind == JsTokKind::Colon {
            self.bump();
            let mut depth = 0usize;
            while self.peek().kind != JsTokKind::Eof {
                match self.peek().kind {
                    JsTokKind::LParen | JsTokKind::LBrace | JsTokKind::LBracket | JsTokKind::Lt => {
                        if depth == 0 && self.peek().kind == JsTokKind::LBrace {
                            break;
                        }
                        depth += 1;
                        self.bump();
                    }
                    JsTokKind::RParen | JsTokKind::RBrace | JsTokKind::RBracket | JsTokKind::Gt => {
                        if depth == 0 {
                            break;
                        }
                        depth -= 1;
                        self.bump();
                    }
                    JsTokKind::Arrow if depth == 0 => break,
                    _ => {
                        self.bump();
                    }
                }
            }
        }
        Ok((params, rest))
    }

    fn parse_pattern(
        &mut self,
        bundle: &mut JsAotBundle,
        local_fns: &BTreeMap<String, usize>,
        env_consts: &BTreeMap<String, StateValue>,
        local_classes: &HashMap<String, String>,
    ) -> Result<JsPattern, CompileError> {
        if self.eat_kind(&JsTokKind::LBrace) {
            let mut fields = Vec::new();
            while self.peek().kind != JsTokKind::RBrace && self.peek().kind != JsTokKind::Eof {
                if self.eat_kind(&JsTokKind::DotDotDot) {
                    let _ = self.try_ident();
                    let _ = self.eat_kind(&JsTokKind::Comma);
                    continue;
                }
                let Some(key) = self.try_ident() else {
                    break;
                };
                let alias = if self.eat_kind(&JsTokKind::Colon) {
                    self.try_ident()
                } else {
                    None
                };
                let default = if self.eat_kind(&JsTokKind::Equal) {
                    self.parse_expr(bundle, local_fns, env_consts, local_classes)
                        .ok()
                } else {
                    None
                };
                fields.push((key, alias, default));
                let _ = self.eat_kind(&JsTokKind::Comma);
            }
            self.expect_kind(&JsTokKind::RBrace)?;
            Ok(JsPattern::Object(fields))
        } else if self.eat_kind(&JsTokKind::LBracket) {
            let mut items = Vec::new();
            let mut rest = None;
            while self.peek().kind != JsTokKind::RBracket && self.peek().kind != JsTokKind::Eof {
                let before = self.pos;
                if self.eat_kind(&JsTokKind::DotDotDot) {
                    rest = self.try_ident();
                    let _ = self.eat_kind(&JsTokKind::Comma);
                    break;
                }
                if self.peek().kind == JsTokKind::Comma {
                    self.bump();
                    items.push((None, None));
                    continue;
                }
                let name = self.try_ident();
                let default = if name.is_some() && self.eat_kind(&JsTokKind::Equal) {
                    self.parse_expr(bundle, local_fns, env_consts, local_classes)
                        .ok()
                } else {
                    None
                };
                items.push((name, default));
                let _ = self.eat_kind(&JsTokKind::Comma);
                if self.pos == before {
                    self.bump();
                }
            }
            self.expect_kind(&JsTokKind::RBracket)?;
            Ok(JsPattern::Array(items, rest))
        } else {
            let name = self.try_ident().unwrap_or_else(|| "_".into());
            Ok(JsPattern::Ident(name))
        }
    }

    fn parse_named_function(
        &mut self,
        bundle: &mut JsAotBundle,
        local_fns: &BTreeMap<String, usize>,
        env_consts: &BTreeMap<String, StateValue>,
        local_classes: &HashMap<String, String>,
    ) -> Option<(String, usize)> {
        let name = self.try_ident().unwrap_or_default();
        self.skip_ts_generics();
        let (params, rest) = self
            .parse_params(bundle, local_fns, env_consts, local_classes)
            .ok()?;
        let body = self
            .parse_block(bundle, local_fns, env_consts, local_classes)
            .ok()?;
        let captures = collect_captured_consts(&body, &params, env_consts);
        let fn_id = bundle.push_fn(JsFuncIr {
            id: 0,
            name: name.clone(),
            source_file: self.file_name.to_string(),
            params,
            rest_param: rest,
            body,
            captures,
        });
        Some((name, fn_id))
    }

    #[allow(clippy::type_complexity)]
    fn parse_class_def(
        &mut self,
        bundle: &mut JsAotBundle,
        local_fns: &BTreeMap<String, usize>,
        env_consts: &BTreeMap<String, StateValue>,
        local_classes: &HashMap<String, String>,
    ) -> Option<(String, JsClassDef, Vec<(String, usize)>)> {
        let name = self.try_ident()?;
        self.skip_ts_generics();
        if self.eat_kw("extends") {
            let _ = self.try_ident();
        }
        self.expect_kind(&JsTokKind::LBrace).ok()?;
        let mut cdef = JsClassDef::default();
        let mut static_methods: Vec<(String, usize)> = Vec::new();
        while self.peek().kind != JsTokKind::RBrace && self.peek().kind != JsTokKind::Eof {
            let before = self.pos;
            let mut is_static = false;
            while self.is_kw("static")
                || self.is_kw("public")
                || self.is_kw("private")
                || self.is_kw("async")
                || self.peek().kind == JsTokKind::Star
            {
                if self.eat_kw("static") {
                    is_static = true;
                } else {
                    self.bump();
                }
            }
            let is_getter = (self.is_kw("get") || self.is_kw("set"))
                && matches!(self.peek_n(1).kind, JsTokKind::Ident(_));
            if is_getter {
                self.bump();
            }
            let mname = if self.peek().kind == JsTokKind::LBracket {
                if let Some(end_b) = find_balanced_span(
                    self.tokens,
                    self.pos,
                    JsTokKind::LBracket,
                    JsTokKind::RBracket,
                ) {
                    let inner = self.tokens[self.pos + 1..end_b]
                        .iter()
                        .map(|t| match &t.kind {
                            JsTokKind::Ident(s) | JsTokKind::Str(s) => s.clone(),
                            _ => "_".into(),
                        })
                        .collect::<Vec<_>>()
                        .join(".");
                    self.pos = end_b + 1;
                    inner
                } else {
                    self.bump();
                    continue;
                }
            } else if let Some(mname) = self.try_ident() {
                mname
            } else {
                self.bump();
                continue;
            };
            self.skip_ts_generics();
            if self.peek().kind == JsTokKind::LParen {
                if let Ok((params, rest)) =
                    self.parse_params(bundle, local_fns, env_consts, local_classes)
                {
                    if let Ok(mut body) =
                        self.parse_block(bundle, local_fns, env_consts, local_classes)
                    {
                        if mname == "constructor" {
                            body.push(JsStmt::Return(Some(JsExpr::Var("this".into()))));
                        }
                        let captures = collect_captured_consts(&body, &params, env_consts);
                        let id = bundle.push_fn(JsFuncIr {
                            id: 0,
                            name: format!("{name}.{mname}"),
                            source_file: self.file_name.to_string(),
                            params,
                            rest_param: rest,
                            body,
                            captures,
                        });
                        if mname == "constructor" {
                            cdef.ctor_fn = Some(id);
                        } else if is_static {
                            static_methods.push((mname, id));
                        } else {
                            cdef.methods.insert(mname, id);
                        }
                    }
                }
            } else {
                self.skip_stmt();
            }
            if self.pos == before {
                self.bump();
            }
        }
        let _ = self.eat_kind(&JsTokKind::RBrace);
        Some((name, cdef, static_methods))
    }

    fn parse_block(
        &mut self,
        bundle: &mut JsAotBundle,
        local_fns: &BTreeMap<String, usize>,
        env_consts: &BTreeMap<String, StateValue>,
        local_classes: &HashMap<String, String>,
    ) -> Result<Vec<JsStmt>, CompileError> {
        if self.depth >= MAX_JS_PARSE_DEPTH {
            return Err(self.err_depth());
        }
        self.depth += 1;
        let res = self.parse_block_inner(bundle, local_fns, env_consts, local_classes);
        self.depth -= 1;
        res
    }

    fn parse_block_inner(
        &mut self,
        bundle: &mut JsAotBundle,
        local_fns: &BTreeMap<String, usize>,
        env_consts: &BTreeMap<String, StateValue>,
        local_classes: &HashMap<String, String>,
    ) -> Result<Vec<JsStmt>, CompileError> {
        self.expect_kind(&JsTokKind::LBrace)?;
        let mut stmts = Vec::new();
        let mut inner_fns = local_fns.clone();
        while self.peek().kind != JsTokKind::RBrace && self.peek().kind != JsTokKind::Eof {
            let before = self.pos;
            if self.peek().kind == JsTokKind::Semicolon {
                self.bump();
                continue;
            }
            if let Some(s) = self.parse_stmt(bundle, &mut inner_fns, env_consts, local_classes)? {
                stmts.push(s);
            }
            if self.pos == before {
                self.bump();
            }
        }
        self.expect_kind(&JsTokKind::RBrace)?;
        Ok(stmts)
    }

    fn parse_stmt(
        &mut self,
        bundle: &mut JsAotBundle,
        local_fns: &mut BTreeMap<String, usize>,
        env_consts: &BTreeMap<String, StateValue>,
        local_classes: &HashMap<String, String>,
    ) -> Result<Option<JsStmt>, CompileError> {
        if self.depth >= MAX_JS_PARSE_DEPTH {
            return Err(self.err_depth());
        }
        self.depth += 1;
        let res = self.parse_stmt_inner(bundle, local_fns, env_consts, local_classes);
        self.depth -= 1;
        res
    }

    fn parse_stmt_inner(
        &mut self,
        bundle: &mut JsAotBundle,
        local_fns: &mut BTreeMap<String, usize>,
        env_consts: &BTreeMap<String, StateValue>,
        local_classes: &HashMap<String, String>,
    ) -> Result<Option<JsStmt>, CompileError> {
        if self.peek().kind == JsTokKind::LBrace {
            let body = self.parse_block(bundle, local_fns, env_consts, local_classes)?;
            return Ok(Some(JsStmt::Block(body)));
        }
        if self.eat_kw("function") {
            if let Some((fname, fid)) =
                self.parse_named_function(bundle, local_fns, env_consts, local_classes)
            {
                if !fname.is_empty() {
                    local_fns.insert(fname, fid);
                }
            }
            return Ok(None);
        }
        if self.eat_kw("const") || self.eat_kw("let") || self.eat_kw("var") {
            let mut decls = Vec::new();
            loop {
                let pat = self.parse_pattern(bundle, local_fns, env_consts, local_classes)?;
                self.skip_ts_type_annotation();
                let init = if self.eat_kind(&JsTokKind::Equal) {
                    self.parse_expr(bundle, local_fns, env_consts, local_classes)?
                } else {
                    JsExpr::Lit(StateValue::Null)
                };
                if !self.eat_kind(&JsTokKind::Comma) {
                    decls.push(JsStmt::VarDecl { pattern: pat, init });
                    break;
                }
                decls.push(JsStmt::VarDecl { pattern: pat, init });
            }
            self.skip_semi();
            return Ok(if decls.len() == 1 {
                decls.pop()
            } else {
                Some(JsStmt::Block(decls))
            });
        }
        if self.eat_kw("return") {
            let val = if self.peek().kind == JsTokKind::Semicolon
                || self.peek().kind == JsTokKind::RBrace
            {
                None
            } else {
                let first = self.parse_expr(bundle, local_fns, env_consts, local_classes)?;
                if self.eat_kind(&JsTokKind::Comma) {
                    let mut seq = vec![first];
                    loop {
                        seq.push(self.parse_expr(bundle, local_fns, env_consts, local_classes)?);
                        if !self.eat_kind(&JsTokKind::Comma) {
                            break;
                        }
                    }
                    Some(JsExpr::Seq(seq))
                } else {
                    Some(first)
                }
            };
            self.skip_semi();
            return Ok(Some(JsStmt::Return(val)));
        }
        if self.eat_kw("break") {
            self.skip_semi();
            return Ok(Some(JsStmt::Break));
        }
        if self.eat_kw("continue") {
            self.skip_semi();
            return Ok(Some(JsStmt::Continue));
        }
        if self.eat_kw("throw") {
            let expr = self.parse_expr(bundle, local_fns, env_consts, local_classes)?;
            self.skip_semi();
            return Ok(Some(JsStmt::Throw(expr)));
        }
        if self.eat_kw("if") {
            self.expect_kind(&JsTokKind::LParen)?;
            let cond = self.parse_expr(bundle, local_fns, env_consts, local_classes)?;
            self.expect_kind(&JsTokKind::RParen)?;
            let then_body = if self.peek().kind == JsTokKind::LBrace {
                self.parse_block(bundle, local_fns, env_consts, local_classes)?
            } else if let Some(s) = self.parse_stmt(bundle, local_fns, env_consts, local_classes)? {
                vec![s]
            } else {
                Vec::new()
            };
            let else_body = if self.eat_kw("else") {
                if self.peek().kind == JsTokKind::LBrace {
                    self.parse_block(bundle, local_fns, env_consts, local_classes)?
                } else if let Some(s) =
                    self.parse_stmt(bundle, local_fns, env_consts, local_classes)?
                {
                    vec![s]
                } else {
                    Vec::new()
                }
            } else {
                Vec::new()
            };
            return Ok(Some(JsStmt::If {
                cond,
                then_body,
                else_body,
            }));
        }
        if self.eat_kw("while") {
            self.expect_kind(&JsTokKind::LParen)?;
            let cond = self.parse_expr(bundle, local_fns, env_consts, local_classes)?;
            self.expect_kind(&JsTokKind::RParen)?;
            let body = if self.peek().kind == JsTokKind::LBrace {
                self.parse_block(bundle, local_fns, env_consts, local_classes)?
            } else if let Some(s) = self.parse_stmt(bundle, local_fns, env_consts, local_classes)? {
                vec![s]
            } else {
                Vec::new()
            };
            return Ok(Some(JsStmt::While { cond, body }));
        }
        if self.eat_kw("for") {
            self.expect_kind(&JsTokKind::LParen)?;
            // Check `for (const/let/var x of iterable)` or `for ([const/let/var] k in obj)`
            let save = self.pos;
            let _had_decl = self.eat_kw("const") || self.eat_kw("let") || self.eat_kw("var");
            if let Ok(pat) = self.parse_pattern(bundle, local_fns, env_consts, local_classes) {
                if self.eat_kw("of") {
                    let iterable = self.parse_expr(bundle, local_fns, env_consts, local_classes)?;
                    self.expect_kind(&JsTokKind::RParen)?;
                    let body = if self.peek().kind == JsTokKind::LBrace {
                        self.parse_block(bundle, local_fns, env_consts, local_classes)?
                    } else if let Some(s) =
                        self.parse_stmt(bundle, local_fns, env_consts, local_classes)?
                    {
                        vec![s]
                    } else {
                        Vec::new()
                    };
                    return Ok(Some(JsStmt::ForOf {
                        binding: pat,
                        iterable,
                        body,
                    }));
                }
                if self.eat_kw("in") {
                    let obj = self.parse_expr(bundle, local_fns, env_consts, local_classes)?;
                    self.expect_kind(&JsTokKind::RParen)?;
                    let body = if self.peek().kind == JsTokKind::LBrace {
                        self.parse_block(bundle, local_fns, env_consts, local_classes)?
                    } else if let Some(s) =
                        self.parse_stmt(bundle, local_fns, env_consts, local_classes)?
                    {
                        vec![s]
                    } else {
                        Vec::new()
                    };
                    return Ok(Some(JsStmt::ForIn {
                        binding: pat,
                        obj,
                        body,
                    }));
                }
            }
            self.pos = save;
            let init = if self.eat_kind(&JsTokKind::Semicolon) {
                None
            } else {
                let s = self.parse_stmt(bundle, local_fns, env_consts, local_classes)?;
                s.map(Box::new)
            };
            let cond = if self.peek().kind == JsTokKind::Semicolon {
                None
            } else {
                Some(self.parse_expr(bundle, local_fns, env_consts, local_classes)?)
            };
            self.expect_kind(&JsTokKind::Semicolon)?;
            let step = if self.peek().kind == JsTokKind::RParen {
                None
            } else {
                self.parse_simple_assign_or_expr(bundle, local_fns, env_consts, local_classes)
                    .map(Box::new)
            };
            self.expect_kind(&JsTokKind::RParen)?;
            let body = if self.peek().kind == JsTokKind::LBrace {
                self.parse_block(bundle, local_fns, env_consts, local_classes)?
            } else if let Some(s) = self.parse_stmt(bundle, local_fns, env_consts, local_classes)? {
                vec![s]
            } else {
                Vec::new()
            };
            return Ok(Some(JsStmt::For {
                init,
                cond,
                step,
                body,
            }));
        }
        if self.eat_kw("switch") {
            self.expect_kind(&JsTokKind::LParen)?;
            let disc = self.parse_expr(bundle, local_fns, env_consts, local_classes)?;
            self.expect_kind(&JsTokKind::RParen)?;
            self.expect_kind(&JsTokKind::LBrace)?;
            let mut cases = Vec::new();
            while self.peek().kind != JsTokKind::RBrace && self.peek().kind != JsTokKind::Eof {
                let case_val = if self.eat_kw("case") {
                    let e = self.parse_expr(bundle, local_fns, env_consts, local_classes)?;
                    self.expect_kind(&JsTokKind::Colon)?;
                    Some(e)
                } else if self.eat_kw("default") {
                    self.expect_kind(&JsTokKind::Colon)?;
                    None
                } else {
                    self.bump();
                    continue;
                };
                let mut stmts = Vec::new();
                while self.peek().kind != JsTokKind::RBrace
                    && self.peek().kind != JsTokKind::Eof
                    && !self.is_kw("case")
                    && !self.is_kw("default")
                {
                    let before = self.pos;
                    if let Some(s) =
                        self.parse_stmt(bundle, local_fns, env_consts, local_classes)?
                    {
                        stmts.push(s);
                    }
                    if self.pos == before {
                        self.bump();
                    }
                }
                cases.push((case_val, stmts));
            }
            self.expect_kind(&JsTokKind::RBrace)?;
            return Ok(Some(JsStmt::Switch {
                discriminant: disc,
                cases,
            }));
        }
        if self.eat_kw("try") {
            let try_body = self.parse_block(bundle, local_fns, env_consts, local_classes)?;
            let mut catch_var = None;
            let mut catch_body = Vec::new();
            if self.eat_kw("catch") {
                if self.eat_kind(&JsTokKind::LParen) {
                    catch_var = self.try_ident();
                    let _ = self.eat_kind(&JsTokKind::RParen);
                }
                catch_body = self.parse_block(bundle, local_fns, env_consts, local_classes)?;
            }
            if self.eat_kw("finally") {
                let fin = self.parse_block(bundle, local_fns, env_consts, local_classes)?;
                catch_body.extend(fin);
            }
            return Ok(Some(JsStmt::TryCatch {
                try_body,
                catch_var,
                catch_body,
            }));
        }

        let Some(first_stmt) =
            self.parse_simple_assign_or_expr(bundle, local_fns, env_consts, local_classes)
        else {
            self.skip_semi();
            return Ok(None);
        };
        if self.eat_kind(&JsTokKind::Comma) {
            let mut seq = vec![first_stmt];
            loop {
                if let Some(next_s) =
                    self.parse_simple_assign_or_expr(bundle, local_fns, env_consts, local_classes)
                {
                    seq.push(next_s);
                }
                if !self.eat_kind(&JsTokKind::Comma) {
                    break;
                }
            }
            self.skip_semi();
            return Ok(Some(JsStmt::Block(seq)));
        }
        self.skip_semi();
        Ok(Some(first_stmt))
    }

    fn parse_simple_assign_or_expr(
        &mut self,
        bundle: &mut JsAotBundle,
        local_fns: &BTreeMap<String, usize>,
        env_consts: &BTreeMap<String, StateValue>,
        local_classes: &HashMap<String, String>,
    ) -> Option<JsStmt> {
        let save = self.pos;
        if let Some(id) = self.try_ident() {
            let mut segments: Vec<JsPathSeg> = Vec::new();
            let mut malformed = false;
            loop {
                if self.eat_kind(&JsTokKind::Dot) {
                    if let Some(prop) = self.try_ident() {
                        segments.push(JsPathSeg::Prop(prop));
                    } else {
                        malformed = true;
                        break;
                    }
                } else if self.eat_kind(&JsTokKind::LBracket) {
                    if let Ok(index) = self.parse_expr(bundle, local_fns, env_consts, local_classes)
                    {
                        if self.eat_kind(&JsTokKind::RBracket) {
                            segments.push(JsPathSeg::Index(index));
                        } else {
                            malformed = true;
                            break;
                        }
                    } else {
                        malformed = true;
                        break;
                    }
                } else {
                    break;
                }
            }
            if !malformed {
                let target = match segments.len() {
                    0 => JsAssignTarget::Var(id),
                    1 => match segments.pop().unwrap() {
                        JsPathSeg::Prop(prop) => JsAssignTarget::Prop { object: id, prop },
                        JsPathSeg::Index(index) => JsAssignTarget::Index { object: id, index },
                    },
                    _ => JsAssignTarget::Chain { root: id, segments },
                };
                if self.eat_kind(&JsTokKind::PlusPlus) {
                    return Some(JsStmt::Assign {
                        target,
                        op: JsAssignOp::Add,
                        value: JsExpr::Lit(StateValue::Int(1)),
                    });
                }
                if self.eat_kind(&JsTokKind::MinusMinus) {
                    return Some(JsStmt::Assign {
                        target,
                        op: JsAssignOp::Sub,
                        value: JsExpr::Lit(StateValue::Int(1)),
                    });
                }
                let op_opt = match self.peek().kind {
                    JsTokKind::Equal => Some(JsAssignOp::Set),
                    JsTokKind::PlusEqual => Some(JsAssignOp::Add),
                    JsTokKind::MinusEqual => Some(JsAssignOp::Sub),
                    JsTokKind::StarEqual => Some(JsAssignOp::Mul),
                    JsTokKind::SlashEqual => Some(JsAssignOp::Div),
                    JsTokKind::PercentEqual => Some(JsAssignOp::Mod),
                    JsTokKind::PipeEqual => Some(JsAssignOp::BitOr),
                    JsTokKind::AmpEqual => Some(JsAssignOp::BitAnd),
                    JsTokKind::CaretEqual => Some(JsAssignOp::BitXor),
                    _ => None,
                };
                if let Some(op) = op_opt {
                    self.bump();
                    if let Ok(val) = self.parse_expr(bundle, local_fns, env_consts, local_classes) {
                        return Some(JsStmt::Assign {
                            target,
                            op,
                            value: val,
                        });
                    }
                }
            }
            self.pos = save;
        }
        self.parse_expr(bundle, local_fns, env_consts, local_classes)
            .ok()
            .map(JsStmt::Expr)
    }

    fn parse_expr(
        &mut self,
        bundle: &mut JsAotBundle,
        local_fns: &BTreeMap<String, usize>,
        env_consts: &BTreeMap<String, StateValue>,
        local_classes: &HashMap<String, String>,
    ) -> Result<JsExpr, CompileError> {
        if self.depth >= MAX_JS_PARSE_DEPTH {
            return Err(self.err_depth());
        }
        self.depth += 1;
        let res = self.parse_expr_inner(bundle, local_fns, env_consts, local_classes);
        self.depth -= 1;
        res
    }

    fn parse_expr_inner(
        &mut self,
        bundle: &mut JsAotBundle,
        local_fns: &BTreeMap<String, usize>,
        env_consts: &BTreeMap<String, StateValue>,
        local_classes: &HashMap<String, String>,
    ) -> Result<JsExpr, CompileError> {
        let expr = self.parse_assign(bundle, local_fns, env_consts, local_classes)?;
        if self.is_kw("as") {
            self.bump();
            let _ = self.try_ident();
            self.skip_ts_generics();
        }
        Ok(expr)
    }

    fn parse_assign(
        &mut self,
        bundle: &mut JsAotBundle,
        local_fns: &BTreeMap<String, usize>,
        env_consts: &BTreeMap<String, StateValue>,
        local_classes: &HashMap<String, String>,
    ) -> Result<JsExpr, CompileError> {
        let lhs = self.parse_ternary(bundle, local_fns, env_consts, local_classes)?;
        if matches!(
            lhs,
            JsExpr::Var(_) | JsExpr::Prop { .. } | JsExpr::Index { .. }
        ) {
            let op_opt = match self.peek().kind {
                JsTokKind::Equal => Some(JsAssignOp::Set),
                JsTokKind::PlusEqual => Some(JsAssignOp::Add),
                JsTokKind::MinusEqual => Some(JsAssignOp::Sub),
                JsTokKind::StarEqual => Some(JsAssignOp::Mul),
                JsTokKind::SlashEqual => Some(JsAssignOp::Div),
                JsTokKind::PercentEqual => Some(JsAssignOp::Mod),
                JsTokKind::PipeEqual => Some(JsAssignOp::BitOr),
                JsTokKind::AmpEqual => Some(JsAssignOp::BitAnd),
                JsTokKind::CaretEqual => Some(JsAssignOp::BitXor),
                _ => None,
            };
            if let Some(op) = op_opt {
                self.bump();
                let rhs = self.parse_assign(bundle, local_fns, env_consts, local_classes)?;
                return Ok(JsExpr::Assign {
                    target: Box::new(lhs),
                    op,
                    value: Box::new(rhs),
                });
            }
        }
        Ok(lhs)
    }

    fn parse_ternary(
        &mut self,
        bundle: &mut JsAotBundle,
        local_fns: &BTreeMap<String, usize>,
        env_consts: &BTreeMap<String, StateValue>,
        local_classes: &HashMap<String, String>,
    ) -> Result<JsExpr, CompileError> {
        let cond = self.parse_binop(1, bundle, local_fns, env_consts, local_classes)?;
        if self.eat_kind(&JsTokKind::Question) {
            let then_expr = self.parse_expr(bundle, local_fns, env_consts, local_classes)?;
            self.expect_kind(&JsTokKind::Colon)?;
            let else_expr = self.parse_expr(bundle, local_fns, env_consts, local_classes)?;
            return Ok(JsExpr::Ternary {
                cond: Box::new(cond),
                then_expr: Box::new(then_expr),
                else_expr: Box::new(else_expr),
            });
        }
        Ok(cond)
    }

    fn peek_binop_prec(&self) -> Option<(JsBinOp, u8, bool)> {
        match &self.peek().kind {
            JsTokKind::QuestionQuestion => Some((JsBinOp::Nullish, 1, false)),
            JsTokKind::OrOr => Some((JsBinOp::Or, 2, false)),
            JsTokKind::AndAnd => Some((JsBinOp::And, 3, false)),
            JsTokKind::Pipe => Some((JsBinOp::BitOr, 4, false)),
            JsTokKind::Caret => Some((JsBinOp::BitXor, 5, false)),
            JsTokKind::Amp => Some((JsBinOp::BitAnd, 6, false)),
            JsTokKind::EqEq | JsTokKind::EqEqEq => Some((JsBinOp::Eq, 7, false)),
            JsTokKind::NotEq | JsTokKind::NotEqEq => Some((JsBinOp::NotEq, 7, false)),
            JsTokKind::Lt => Some((JsBinOp::Lt, 8, false)),
            JsTokKind::LtEq => Some((JsBinOp::LtEq, 8, false)),
            JsTokKind::Gt => Some((JsBinOp::Gt, 8, false)),
            JsTokKind::GtEq => Some((JsBinOp::GtEq, 8, false)),
            JsTokKind::Ident(kw) if kw == "instanceof" => Some((JsBinOp::InstanceOf, 8, false)),
            JsTokKind::Ident(kw) if kw == "in" => Some((JsBinOp::In, 8, false)),
            JsTokKind::Shl => Some((JsBinOp::Shl, 9, false)),
            JsTokKind::Shr => Some((JsBinOp::Shr, 9, false)),
            JsTokKind::Ushr => Some((JsBinOp::Ushr, 9, false)),
            JsTokKind::Plus => Some((JsBinOp::Add, 10, false)),
            JsTokKind::Minus => Some((JsBinOp::Sub, 10, false)),
            JsTokKind::Star => Some((JsBinOp::Mul, 11, false)),
            JsTokKind::Slash => Some((JsBinOp::Div, 11, false)),
            JsTokKind::Percent => Some((JsBinOp::Mod, 11, false)),
            JsTokKind::StarStar => Some((JsBinOp::Pow, 12, true)),
            _ => None,
        }
    }

    fn parse_binop(
        &mut self,
        min_prec: u8,
        bundle: &mut JsAotBundle,
        local_fns: &BTreeMap<String, usize>,
        env_consts: &BTreeMap<String, StateValue>,
        local_classes: &HashMap<String, String>,
    ) -> Result<JsExpr, CompileError> {
        let mut left = self.parse_unary(bundle, local_fns, env_consts, local_classes)?;
        while let Some((op, prec, right_assoc)) = self.peek_binop_prec() {
            if prec < min_prec {
                break;
            }
            self.bump();
            let next_min = if right_assoc { prec } else { prec + 1 };
            let right = self.parse_binop(next_min, bundle, local_fns, env_consts, local_classes)?;
            left = JsExpr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_unary(
        &mut self,
        bundle: &mut JsAotBundle,
        local_fns: &BTreeMap<String, usize>,
        env_consts: &BTreeMap<String, StateValue>,
        local_classes: &HashMap<String, String>,
    ) -> Result<JsExpr, CompileError> {
        let mut ops: Vec<u8> = Vec::new();
        loop {
            if self.eat_kind(&JsTokKind::Bang) {
                ops.push(0);
            } else if self.eat_kind(&JsTokKind::Minus) {
                ops.push(1);
            } else if self.eat_kind(&JsTokKind::Plus) {
                ops.push(2);
            } else if self.eat_kw("typeof") {
                ops.push(3);
            } else if self.eat_kw("void") || self.eat_kw("delete") {
                ops.push(4);
            } else if self.eat_kind(&JsTokKind::Tilde) {
                ops.push(5);
            } else if self.eat_kw("await") {
                ops.push(6);
            } else {
                break;
            }
        }
        let mut expr = self.parse_postfix(bundle, local_fns, env_consts, local_classes)?;
        for op in ops.into_iter().rev() {
            expr = match op {
                0 => JsExpr::UnaryNot(Box::new(expr)),
                1 => JsExpr::UnaryNeg(Box::new(expr)),
                2 => JsExpr::UnaryPlus(Box::new(expr)),
                3 => JsExpr::UnaryTypeof(Box::new(expr)),
                5 => JsExpr::UnaryBitNot(Box::new(expr)),
                6 => JsExpr::UnaryAwait(Box::new(expr)),
                _ => JsExpr::Seq(vec![expr, JsExpr::Lit(StateValue::Null)]),
            };
        }
        Ok(expr)
    }

    fn parse_postfix(
        &mut self,
        bundle: &mut JsAotBundle,
        local_fns: &BTreeMap<String, usize>,
        env_consts: &BTreeMap<String, StateValue>,
        local_classes: &HashMap<String, String>,
    ) -> Result<JsExpr, CompileError> {
        let mut expr = self.parse_primary(bundle, local_fns, env_consts, local_classes)?;
        loop {
            if self.eat_kind(&JsTokKind::Dot) || self.eat_kind(&JsTokKind::OptionalDot) {
                let prop = self.try_ident().unwrap_or_default();
                expr = JsExpr::Prop {
                    target: Box::new(expr),
                    prop,
                };
            } else if self.eat_kind(&JsTokKind::LBracket) {
                let idx = self.parse_expr(bundle, local_fns, env_consts, local_classes)?;
                self.expect_kind(&JsTokKind::RBracket)?;
                expr = JsExpr::Index {
                    target: Box::new(expr),
                    index: Box::new(idx),
                };
            } else if self.peek().kind == JsTokKind::LParen {
                self.bump();
                let mut args = Vec::new();
                while self.peek().kind != JsTokKind::RParen && self.peek().kind != JsTokKind::Eof {
                    let _ = self.eat_kind(&JsTokKind::DotDotDot);
                    args.push(self.parse_expr(bundle, local_fns, env_consts, local_classes)?);
                    let _ = self.eat_kind(&JsTokKind::Comma);
                }
                self.expect_kind(&JsTokKind::RParen)?;
                expr = JsExpr::Call {
                    callee: Box::new(expr),
                    args,
                };
            } else if matches!(expr, JsExpr::Var(_))
                && (self.eat_kind(&JsTokKind::PlusPlus) || self.eat_kind(&JsTokKind::MinusMinus))
            {
                let inc = self.tokens[self.pos - 1].kind == JsTokKind::PlusPlus;
                if let JsExpr::Var(var) = expr {
                    expr = JsExpr::PostfixUpdate { var, inc };
                }
            } else {
                break;
            }
        }
        Ok(expr)
    }

    fn parse_primary(
        &mut self,
        bundle: &mut JsAotBundle,
        local_fns: &BTreeMap<String, usize>,
        env_consts: &BTreeMap<String, StateValue>,
        local_classes: &HashMap<String, String>,
    ) -> Result<JsExpr, CompileError> {
        if self.depth >= MAX_JS_PARSE_DEPTH {
            return Err(self.err_depth());
        }
        self.depth += 1;
        let res = self.parse_primary_inner(bundle, local_fns, env_consts, local_classes);
        self.depth -= 1;
        res
    }

    fn parse_primary_inner(
        &mut self,
        bundle: &mut JsAotBundle,
        local_fns: &BTreeMap<String, usize>,
        env_consts: &BTreeMap<String, StateValue>,
        local_classes: &HashMap<String, String>,
    ) -> Result<JsExpr, CompileError> {
        let tok = self.peek().clone();
        if self.is_kw("async")
            && (matches!(&self.peek_n(1).kind, JsTokKind::Ident(k) if k == "function")
                || self.peek_n(1).kind == JsTokKind::LParen
                || (matches!(&self.peek_n(1).kind, JsTokKind::Ident(_))
                    && self.peek_n(2).kind == JsTokKind::Arrow))
        {
            self.bump();
        }
        // Arrow function single param `x => ...`
        if let JsTokKind::Ident(p1) = &tok.kind {
            if self.peek_n(1).kind == JsTokKind::Arrow {
                let name = p1.clone();
                self.bump();
                self.bump();
                return self.parse_arrow_body(
                    vec![JsParam {
                        pattern: JsPattern::Ident(name),
                        default: None,
                    }],
                    None,
                    bundle,
                    local_fns,
                    env_consts,
                    local_classes,
                );
            }
        }

        // Arrow function `(a, b) => ...` or `(a, b): Ret => ...`
        if tok.kind == JsTokKind::LParen && self.looks_like_arrow_params() {
            let (params, rest) = self.parse_params(bundle, local_fns, env_consts, local_classes)?;
            if self.eat_kind(&JsTokKind::Arrow) {
                return self.parse_arrow_body(
                    params,
                    rest,
                    bundle,
                    local_fns,
                    env_consts,
                    local_classes,
                );
            }
        }

        match self.bump().kind {
            JsTokKind::Num(n, is_float) => Ok(JsExpr::Lit(if is_float {
                StateValue::Float(n)
            } else {
                StateValue::Int(n as i64)
            })),
            JsTokKind::Str(s) => Ok(JsExpr::Lit(StateValue::Text(s))),
            JsTokKind::Regex(pat, flags) => Ok(JsExpr::Regex {
                pattern: pat,
                flags,
            }),
            JsTokKind::TemplateRaw(raw) => {
                self.parse_template(&raw, bundle, local_fns, env_consts, local_classes)
            }
            JsTokKind::Ident(id) if id == "true" => Ok(JsExpr::Lit(StateValue::Bool(true))),
            JsTokKind::Ident(id) if id == "false" => Ok(JsExpr::Lit(StateValue::Bool(false))),
            JsTokKind::Ident(id) if id == "null" || id == "undefined" => {
                Ok(JsExpr::Lit(StateValue::Null))
            }
            JsTokKind::Ident(id) if id == "function" => {
                let mut opt_name = String::new();
                if let JsTokKind::Ident(_) = self.peek().kind {
                    opt_name = self.try_ident().unwrap_or_default();
                }
                self.skip_ts_generics();
                let (params, rest) =
                    self.parse_params(bundle, local_fns, env_consts, local_classes)?;
                let fname = if opt_name.is_empty() {
                    "<anon>".to_string()
                } else {
                    opt_name.clone()
                };
                let fid = bundle.push_fn(JsFuncIr {
                    id: 0,
                    name: fname,
                    source_file: self.file_name.to_string(),
                    params: Vec::new(),
                    rest_param: None,
                    body: Vec::new(),
                    captures: Vec::new(),
                });
                let mut fn_local = local_fns.clone();
                if !opt_name.is_empty() {
                    fn_local.insert(opt_name, fid);
                }
                let body = self.parse_block(bundle, &fn_local, env_consts, local_classes)?;
                let captures = collect_captured_consts(&body, &params, env_consts);
                if let Some(slot) = bundle.functions.get_mut(fid) {
                    slot.params = params;
                    slot.rest_param = rest;
                    slot.body = body;
                    slot.captures = captures;
                }
                Ok(JsExpr::FnRef(fid))
            }
            JsTokKind::Ident(id) if id == "new" => {
                let first_name = self.try_ident().unwrap_or_else(|| "Object".into());
                let mut callee_expr: Option<JsExpr> = None;
                while self.eat_kind(&JsTokKind::Dot) {
                    if let Some(prop) = self.try_ident() {
                        let base = callee_expr
                            .take()
                            .unwrap_or_else(|| JsExpr::Var(first_name.clone()));
                        callee_expr = Some(JsExpr::Prop {
                            target: Box::new(base),
                            prop,
                        });
                    }
                }
                self.skip_ts_generics();
                let mut args = Vec::new();
                if self.eat_kind(&JsTokKind::LParen) {
                    while self.peek().kind != JsTokKind::RParen
                        && self.peek().kind != JsTokKind::Eof
                    {
                        args.push(self.parse_expr(bundle, local_fns, env_consts, local_classes)?);
                        let _ = self.eat_kind(&JsTokKind::Comma);
                    }
                    self.expect_kind(&JsTokKind::RParen)?;
                }
                if let Some(callee) = callee_expr {
                    Ok(JsExpr::NewExpr {
                        callee: Box::new(callee),
                        args,
                    })
                } else if !matches!(
                    first_name.as_str(),
                    "Set"
                        | "Map"
                        | "RegExp"
                        | "URL"
                        | "URLSearchParams"
                        | "Headers"
                        | "Request"
                        | "Response"
                        | "AbortController"
                        | "TextEncoder"
                        | "TextDecoder"
                        | "ArrayBuffer"
                        | "Uint8Array"
                        | "DataView"
                        | "Buffer"
                        | "ReadableStream"
                        | "WritableStream"
                        | "TransformStream"
                        | "Promise"
                        | "ResizeObserver"
                        | "IntersectionObserver"
                        | "MutationObserver"
                        | "Date"
                        | "Error"
                        | "TypeError"
                        | "RangeError"
                        | "Object"
                        | "Array"
                ) && !local_classes.contains_key(&first_name)
                {
                    if let Some(&fid) = local_fns.get(&first_name) {
                        Ok(JsExpr::NewExpr {
                            callee: Box::new(JsExpr::FnRef(fid)),
                            args,
                        })
                    } else {
                        Ok(JsExpr::New {
                            class_name: first_name,
                            args,
                        })
                    }
                } else {
                    Ok(JsExpr::New {
                        class_name: first_name,
                        args,
                    })
                }
            }
            JsTokKind::Ident(id) => {
                if let Some(&fid) = local_fns.get(&id) {
                    Ok(JsExpr::FnRef(fid))
                } else {
                    Ok(JsExpr::Var(id))
                }
            }
            JsTokKind::LBracket => {
                let mut items = Vec::new();
                while self.peek().kind != JsTokKind::RBracket && self.peek().kind != JsTokKind::Eof
                {
                    if self.eat_kind(&JsTokKind::Comma) {
                        continue;
                    }
                    if self.eat_kind(&JsTokKind::DotDotDot) {
                        items.push(JsArrayItem::Spread(self.parse_expr(
                            bundle,
                            local_fns,
                            env_consts,
                            local_classes,
                        )?));
                    } else {
                        items.push(JsArrayItem::Val(self.parse_expr(
                            bundle,
                            local_fns,
                            env_consts,
                            local_classes,
                        )?));
                    }
                    let _ = self.eat_kind(&JsTokKind::Comma);
                }
                self.expect_kind(&JsTokKind::RBracket)?;
                Ok(JsExpr::Array(items))
            }
            JsTokKind::LBrace => {
                let mut entries = Vec::new();
                while self.peek().kind != JsTokKind::RBrace && self.peek().kind != JsTokKind::Eof {
                    if self.eat_kind(&JsTokKind::Comma) {
                        continue;
                    }
                    if self.eat_kind(&JsTokKind::DotDotDot) {
                        entries.push(JsObjItem::Spread(self.parse_expr(
                            bundle,
                            local_fns,
                            env_consts,
                            local_classes,
                        )?));
                        let _ = self.eat_kind(&JsTokKind::Comma);
                        continue;
                    }
                    if self.eat_kind(&JsTokKind::LBracket) {
                        let k = self.parse_expr(bundle, local_fns, env_consts, local_classes)?;
                        self.expect_kind(&JsTokKind::RBracket)?;
                        self.expect_kind(&JsTokKind::Colon)?;
                        let v = self.parse_expr(bundle, local_fns, env_consts, local_classes)?;
                        entries.push(JsObjItem::Computed { key: k, val: v });
                    } else {
                        let mut is_getter_or_async = false;
                        let key = match self.bump().kind {
                            JsTokKind::Ident(k)
                                if (k == "async" || k == "get" || k == "set")
                                    && !matches!(
                                        self.peek().kind,
                                        JsTokKind::Colon
                                            | JsTokKind::LParen
                                            | JsTokKind::Comma
                                            | JsTokKind::RBrace
                                    ) =>
                            {
                                is_getter_or_async = k == "get" || k == "async";
                                match self.bump().kind {
                                    JsTokKind::Ident(k2) | JsTokKind::Str(k2) => k2,
                                    JsTokKind::Num(n, _) => (n as i64).to_string(),
                                    _ => k,
                                }
                            }
                            JsTokKind::Ident(k) | JsTokKind::Str(k) => k,
                            JsTokKind::Num(n, _) => (n as i64).to_string(),
                            other => {
                                return Err(CompileError {
                                    code: "PING-E1310".into(),
                                    file: Some(self.file_name.to_string()),
                                    message: format!(
                                        "Unexpected token in object literal: {other:?}"
                                    ),
                                    line: tok.line,
                                    col: tok.col,
                                });
                            }
                        };
                        let _ = is_getter_or_async;
                        if self.eat_kind(&JsTokKind::Colon) {
                            let val =
                                self.parse_expr(bundle, local_fns, env_consts, local_classes)?;
                            entries.push(JsObjItem::Prop { key, val });
                        } else if self.peek().kind == JsTokKind::LParen {
                            let (params, rest) =
                                self.parse_params(bundle, local_fns, env_consts, local_classes)?;
                            let body =
                                self.parse_block(bundle, local_fns, env_consts, local_classes)?;
                            let captures = collect_captured_consts(&body, &params, env_consts);
                            let fid = bundle.push_fn(JsFuncIr {
                                id: 0,
                                name: key.clone(),
                                source_file: self.file_name.to_string(),
                                params,
                                rest_param: rest,
                                body,
                                captures,
                            });
                            entries.push(JsObjItem::Prop {
                                key,
                                val: JsExpr::FnRef(fid),
                            });
                        } else {
                            let val = if let Some(&fid) = local_fns.get(&key) {
                                JsExpr::FnRef(fid)
                            } else {
                                JsExpr::Var(key.clone())
                            };
                            entries.push(JsObjItem::Prop { key, val });
                        }
                    }
                    let _ = self.eat_kind(&JsTokKind::Comma);
                }
                self.expect_kind(&JsTokKind::RBrace)?;
                Ok(JsExpr::Object(entries))
            }
            JsTokKind::LParen => {
                let first = self.parse_expr(bundle, local_fns, env_consts, local_classes)?;
                if self.eat_kind(&JsTokKind::Comma) {
                    let mut seq = vec![first];
                    loop {
                        seq.push(self.parse_expr(bundle, local_fns, env_consts, local_classes)?);
                        if !self.eat_kind(&JsTokKind::Comma) {
                            break;
                        }
                    }
                    self.expect_kind(&JsTokKind::RParen)?;
                    Ok(JsExpr::Seq(seq))
                } else {
                    self.expect_kind(&JsTokKind::RParen)?;
                    Ok(first)
                }
            }
            other => Err(CompileError {
                code: "PING-E1310".into(),
                file: Some(self.file_name.to_string()),
                message: format!("Expected expression in JS module, found {other:?}"),
                line: tok.line,
                col: tok.col,
            }),
        }
    }

    fn looks_like_arrow_params(&self) -> bool {
        let mut depth = 0usize;
        let mut idx = self.pos;
        while idx < self.tokens.len() {
            match self.tokens[idx].kind {
                JsTokKind::LParen => depth += 1,
                JsTokKind::RParen => {
                    if depth <= 1 {
                        let mut k = idx + 1;
                        if k < self.tokens.len() && self.tokens[k].kind == JsTokKind::Colon {
                            k += 1;
                            while k < self.tokens.len()
                                && self.tokens[k].kind != JsTokKind::Arrow
                                && self.tokens[k].kind != JsTokKind::LBrace
                                && self.tokens[k].kind != JsTokKind::Semicolon
                            {
                                k += 1;
                            }
                        }
                        return k < self.tokens.len() && self.tokens[k].kind == JsTokKind::Arrow;
                    }
                    depth -= 1;
                }
                JsTokKind::Eof | JsTokKind::Semicolon => return false,
                _ => {}
            }
            idx += 1;
        }
        false
    }

    fn parse_arrow_body(
        &mut self,
        params: Vec<JsParam>,
        rest: Option<String>,
        bundle: &mut JsAotBundle,
        local_fns: &BTreeMap<String, usize>,
        env_consts: &BTreeMap<String, StateValue>,
        local_classes: &HashMap<String, String>,
    ) -> Result<JsExpr, CompileError> {
        let body = if self.peek().kind == JsTokKind::LBrace {
            self.parse_block(bundle, local_fns, env_consts, local_classes)?
        } else {
            let e = self.parse_expr(bundle, local_fns, env_consts, local_classes)?;
            vec![JsStmt::Return(Some(e))]
        };
        let captures = collect_captured_consts(&body, &params, env_consts);
        let fid = bundle.push_fn(JsFuncIr {
            id: 0,
            name: "<lambda>".into(),
            source_file: self.file_name.to_string(),
            params,
            rest_param: rest,
            body,
            captures,
        });
        Ok(JsExpr::FnRef(fid))
    }

    fn parse_template(
        &mut self,
        raw: &str,
        bundle: &mut JsAotBundle,
        local_fns: &BTreeMap<String, usize>,
        env_consts: &BTreeMap<String, StateValue>,
        local_classes: &HashMap<String, String>,
    ) -> Result<JsExpr, CompileError> {
        let mut segs = Vec::new();
        let mut rest = raw;
        while let Some(start) = rest.find("${") {
            if start > 0 {
                segs.push(JsTemplateSeg::Lit(rest[..start].to_string()));
            }
            let after = &rest[start + 2..];
            let mut depth = 1usize;
            let mut end_idx = None;
            for (idx, ch) in after.char_indices() {
                if ch == '{' {
                    depth += 1;
                } else if ch == '}' {
                    depth -= 1;
                    if depth == 0 {
                        end_idx = Some(idx);
                        break;
                    }
                }
            }
            let Some(end) = end_idx else {
                break;
            };
            let expr_src = &after[..end];
            let toks = tokenize_js(expr_src, Path::new(self.file_name))?;
            let mut sub_p = JsParser::new(&toks, self.file_name);
            sub_p.depth = self.depth + 1;
            let expr = sub_p.parse_expr(bundle, local_fns, env_consts, local_classes)?;
            segs.push(JsTemplateSeg::Expr(expr));
            rest = &after[end + 1..];
        }
        if !rest.is_empty() {
            segs.push(JsTemplateSeg::Lit(rest.to_string()));
        }
        Ok(JsExpr::Template(segs))
    }
}

fn collect_expr_vars(expr: &JsExpr, out: &mut HashSet<String>) {
    match expr {
        JsExpr::Lit(_) | JsExpr::Regex { .. } | JsExpr::FnRef(_) => {}
        JsExpr::Var(name) | JsExpr::PostfixUpdate { var: name, .. } => {
            out.insert(name.clone());
        }
        JsExpr::UnaryNot(e)
        | JsExpr::UnaryNeg(e)
        | JsExpr::UnaryPlus(e)
        | JsExpr::UnaryTypeof(e)
        | JsExpr::UnaryAwait(e)
        | JsExpr::UnaryBitNot(e) => collect_expr_vars(e, out),
        JsExpr::Assign { target, value, .. } => {
            collect_expr_vars(target, out);
            collect_expr_vars(value, out);
        }
        JsExpr::Binary { left, right, .. } => {
            collect_expr_vars(left, out);
            collect_expr_vars(right, out);
        }
        JsExpr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            collect_expr_vars(cond, out);
            collect_expr_vars(then_expr, out);
            collect_expr_vars(else_expr, out);
        }
        JsExpr::Array(items) => {
            for item in items {
                match item {
                    JsArrayItem::Val(e) | JsArrayItem::Spread(e) => collect_expr_vars(e, out),
                }
            }
        }
        JsExpr::Object(entries) => {
            for entry in entries {
                match entry {
                    JsObjItem::Prop { val, .. } | JsObjItem::Spread(val) => {
                        collect_expr_vars(val, out);
                    }
                    JsObjItem::Computed { key, val } => {
                        collect_expr_vars(key, out);
                        collect_expr_vars(val, out);
                    }
                }
            }
        }
        JsExpr::Template(segs) => {
            for seg in segs {
                if let JsTemplateSeg::Expr(e) = seg {
                    collect_expr_vars(e, out);
                }
            }
        }
        JsExpr::Prop { target, .. } => collect_expr_vars(target, out),
        JsExpr::Index { target, index } => {
            collect_expr_vars(target, out);
            collect_expr_vars(index, out);
        }
        JsExpr::Call { callee, args } | JsExpr::NewExpr { callee, args } => {
            collect_expr_vars(callee, out);
            for a in args {
                collect_expr_vars(a, out);
            }
        }
        JsExpr::New { args, .. } | JsExpr::Seq(args) => {
            for a in args {
                collect_expr_vars(a, out);
            }
        }
    }
}

fn collect_stmt_vars(stmt: &JsStmt, out: &mut HashSet<String>) {
    match stmt {
        JsStmt::VarDecl { pattern, init } => {
            match pattern {
                JsPattern::Object(fields) => {
                    for (_, _, def) in fields {
                        if let Some(d) = def {
                            collect_expr_vars(d, out);
                        }
                    }
                }
                JsPattern::Array(items, _) => {
                    for (_, def) in items {
                        if let Some(d) = def {
                            collect_expr_vars(d, out);
                        }
                    }
                }
                JsPattern::Ident(_) => {}
            }
            collect_expr_vars(init, out);
        }
        JsStmt::Assign { target, value, .. } => {
            match target {
                JsAssignTarget::Var(r) | JsAssignTarget::Prop { object: r, .. } => {
                    out.insert(r.clone());
                }
                JsAssignTarget::Index { object: r, index } => {
                    out.insert(r.clone());
                    collect_expr_vars(index, out);
                }
                JsAssignTarget::Chain { root, segments } => {
                    out.insert(root.clone());
                    for seg in segments {
                        if let JsPathSeg::Index(ix) = seg {
                            collect_expr_vars(ix, out);
                        }
                    }
                }
            }
            collect_expr_vars(value, out);
        }
        JsStmt::Expr(e) | JsStmt::Throw(e) => collect_expr_vars(e, out),
        JsStmt::If {
            cond,
            then_body,
            else_body,
        } => {
            collect_expr_vars(cond, out);
            for s in then_body {
                collect_stmt_vars(s, out);
            }
            for s in else_body {
                collect_stmt_vars(s, out);
            }
        }
        JsStmt::While { cond, body } => {
            collect_expr_vars(cond, out);
            for s in body {
                collect_stmt_vars(s, out);
            }
        }
        JsStmt::For {
            init,
            cond,
            step,
            body,
        } => {
            if let Some(i) = init {
                collect_stmt_vars(i, out);
            }
            if let Some(c) = cond {
                collect_expr_vars(c, out);
            }
            if let Some(st) = step {
                collect_stmt_vars(st, out);
            }
            for s in body {
                collect_stmt_vars(s, out);
            }
        }
        JsStmt::ForOf { iterable, body, .. } => {
            collect_expr_vars(iterable, out);
            for s in body {
                collect_stmt_vars(s, out);
            }
        }
        JsStmt::ForIn { obj, body, .. } => {
            collect_expr_vars(obj, out);
            for s in body {
                collect_stmt_vars(s, out);
            }
        }
        JsStmt::Switch {
            discriminant,
            cases,
        } => {
            collect_expr_vars(discriminant, out);
            for (c, stmts) in cases {
                if let Some(ce) = c {
                    collect_expr_vars(ce, out);
                }
                for s in stmts {
                    collect_stmt_vars(s, out);
                }
            }
        }
        JsStmt::TryCatch {
            try_body,
            catch_body,
            ..
        } => {
            for s in try_body {
                collect_stmt_vars(s, out);
            }
            for s in catch_body {
                collect_stmt_vars(s, out);
            }
        }
        JsStmt::Block(stmts) => {
            for s in stmts {
                collect_stmt_vars(s, out);
            }
        }
        JsStmt::Return(opt) => {
            if let Some(e) = opt {
                collect_expr_vars(e, out);
            }
        }
        JsStmt::Break | JsStmt::Continue => {}
    }
}

fn collect_captured_consts(
    body: &[JsStmt],
    params: &[JsParam],
    env_consts: &BTreeMap<String, StateValue>,
) -> Vec<(String, StateValue)> {
    if env_consts.is_empty() {
        return Vec::new();
    }
    let mut referenced = HashSet::new();
    for p in params {
        if let Some(d) = &p.default {
            collect_expr_vars(d, &mut referenced);
        }
    }
    for s in body {
        collect_stmt_vars(s, &mut referenced);
    }
    let mut param_names = HashSet::new();
    for p in params {
        match &p.pattern {
            JsPattern::Ident(n) => {
                param_names.insert(n.clone());
            }
            JsPattern::Object(fields) => {
                for (k, alias, _) in fields {
                    param_names.insert(alias.as_deref().unwrap_or(k).to_string());
                }
            }
            JsPattern::Array(items, rest) => {
                for (opt_n, _) in items {
                    if let Some(n) = opt_n {
                        param_names.insert(n.clone());
                    }
                }
                if let Some(r) = rest {
                    param_names.insert(r.clone());
                }
            }
        }
    }
    let mut out = Vec::new();
    for k in referenced {
        if !param_names.contains(&k) {
            if let Some(v) = env_consts.get(&k) {
                out.push((k, v.clone()));
            }
        }
    }
    out
}

// -----------------------------------------------------------------------------
// AOT Evaluation Engine (Fast `dev desktop` preview + unit tests)
// -----------------------------------------------------------------------------

fn encode_uri_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        let ch = *b as char;
        if ch.is_ascii_alphanumeric()
            || matches!(ch, '-' | '_' | '.' | '!' | '~' | '*' | '\'' | '(' | ')')
        {
            out.push(ch);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn decode_uri_component(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut raw = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    raw.push(v);
                    i += 3;
                    continue;
                }
            }
        }
        raw.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&raw).into_owned()
}

#[derive(Clone)]
struct VarAlias {
    scope: usize,
    root: String,
    path: Vec<RuntimePathKey>,
}

#[derive(Clone, Default)]
struct EvalScope {
    vars: BTreeMap<String, StateValue>,
    declared: HashSet<String>,
    aliases: BTreeMap<String, VarAlias>,
    parent: Option<usize>,
}

pub type HookSlotStore = std::sync::Arc<std::sync::Mutex<BTreeMap<(usize, usize), StateValue>>>;

#[derive(Clone)]
struct EvalFrame {
    scopes: std::rc::Rc<std::cell::RefCell<Vec<EvalScope>>>,
    scope_id: usize,
    loop_fuel: std::rc::Rc<std::cell::Cell<usize>>,
    hook_slots: HookSlotStore,
    hook_ns: usize,
    hook_cursor: std::rc::Rc<std::cell::Cell<usize>>,
    expr_depth: usize,
    call_depth: usize,
    raf_depth: std::rc::Rc<std::cell::Cell<usize>>,
}

impl EvalFrame {
    fn new() -> Self {
        Self::new_with_fuel(200_000)
    }

    fn new_with_fuel(fuel: usize) -> Self {
        Self {
            scopes: std::rc::Rc::new(std::cell::RefCell::new(vec![EvalScope::default()])),
            scope_id: 0,
            loop_fuel: std::rc::Rc::new(std::cell::Cell::new(fuel)),
            hook_slots: std::sync::Arc::new(std::sync::Mutex::new(BTreeMap::new())),
            hook_ns: 0,
            hook_cursor: std::rc::Rc::new(std::cell::Cell::new(0)),
            expr_depth: 0,
            call_depth: 0,
            raf_depth: std::rc::Rc::new(std::cell::Cell::new(0)),
        }
    }

    fn new_with_hooks(hooks: HookSlotStore, hook_ns: usize) -> Self {
        Self {
            scopes: std::rc::Rc::new(std::cell::RefCell::new(vec![EvalScope::default()])),
            scope_id: 0,
            loop_fuel: std::rc::Rc::new(std::cell::Cell::new(200_000)),
            hook_slots: hooks,
            hook_ns,
            hook_cursor: std::rc::Rc::new(std::cell::Cell::new(0)),
            expr_depth: 0,
            call_depth: 0,
            raf_depth: std::rc::Rc::new(std::cell::Cell::new(0)),
        }
    }

    fn next_hook_key(&self) -> (usize, usize) {
        let cur = self.hook_cursor.get();
        self.hook_cursor.set(cur + 1);
        (self.hook_ns, cur)
    }

    fn consume_fuel(&self) -> bool {
        let cur = self.loop_fuel.get();
        if cur == 0 {
            false
        } else {
            self.loop_fuel.set(cur - 1);
            true
        }
    }

    fn child_frame(&self, parent_scope: Option<usize>) -> Self {
        let mut scopes = self.scopes.borrow_mut();
        let next_id = scopes.len();
        scopes.push(EvalScope {
            vars: BTreeMap::new(),
            declared: HashSet::new(),
            aliases: BTreeMap::new(),
            parent: parent_scope,
        });
        Self {
            scopes: self.scopes.clone(),
            scope_id: next_id,
            loop_fuel: self.loop_fuel.clone(),
            hook_slots: self.hook_slots.clone(),
            hook_ns: self.hook_ns,
            hook_cursor: self.hook_cursor.clone(),
            expr_depth: self.expr_depth,
            call_depth: self.call_depth + 1,
            raf_depth: self.raf_depth.clone(),
        }
    }

    fn find_var_scope(&self, name: &str) -> Option<usize> {
        let scopes = self.scopes.borrow();
        let mut cur = Some(self.scope_id);
        let mut hops = 0usize;
        while let Some(id) = cur {
            if hops > 64 {
                break;
            }
            hops += 1;
            let sc = scopes.get(id)?;
            if sc.declared.contains(name) || sc.vars.contains_key(name) {
                return Some(id);
            }
            cur = sc.parent;
        }
        None
    }

    fn resolve_var_target(&self, name: &str) -> VarAlias {
        let scopes = self.scopes.borrow();
        let mut cur = Some(self.scope_id);
        let mut hops = 0usize;
        while let Some(id) = cur {
            if hops > 64 {
                break;
            }
            hops += 1;
            let Some(sc) = scopes.get(id) else {
                break;
            };
            if let Some(al) = sc.aliases.get(name) {
                return al.clone();
            }
            if sc.declared.contains(name) || sc.vars.contains_key(name) {
                return VarAlias {
                    scope: id,
                    root: name.to_string(),
                    path: Vec::new(),
                };
            }
            cur = sc.parent;
        }
        VarAlias {
            scope: self.scope_id,
            root: name.to_string(),
            path: Vec::new(),
        }
    }

    fn get_var(&self, name: &str) -> Option<StateValue> {
        let scopes = self.scopes.borrow();
        let mut cur = Some(self.scope_id);
        let mut hops = 0usize;
        while let Some(id) = cur {
            if hops > 64 {
                break;
            }
            hops += 1;
            let sc = scopes.get(id)?;
            if let Some(al) = sc.aliases.get(name) {
                if let Some(root_val) = scopes.get(al.scope).and_then(|s| s.vars.get(&al.root)) {
                    return Some(read_path_in_val(root_val, &al.path));
                }
            }
            if let Some(v) = sc.vars.get(name) {
                return Some(v.clone());
            }
            if sc.declared.contains(name) {
                return Some(StateValue::Null);
            }
            cur = sc.parent;
        }
        None
    }

    fn decl_var(&self, name: String, val: StateValue) {
        let mut scopes = self.scopes.borrow_mut();
        if let Some(sc) = scopes.get_mut(self.scope_id) {
            sc.declared.insert(name.clone());
            sc.aliases.remove(&name);
            sc.vars.insert(name, val);
        }
    }

    fn decl_alias(&self, name: &str, alias: VarAlias) {
        let mut scopes = self.scopes.borrow_mut();
        if let Some(sc) = scopes.get_mut(self.scope_id) {
            sc.aliases.insert(name.to_string(), alias);
        }
    }

    fn set_var(&self, name: &str, val: StateValue) {
        let mut scopes = self.scopes.borrow_mut();
        let mut cur = Some(self.scope_id);
        let mut hops = 0usize;
        while let Some(id) = cur {
            if hops > 64 {
                break;
            }
            hops += 1;
            if let Some(sc) = scopes.get(id) {
                if sc.declared.contains(name) || sc.vars.contains_key(name) {
                    if let Some(sc_mut) = scopes.get_mut(id) {
                        sc_mut.aliases.remove(name);
                        sc_mut.vars.insert(name.to_string(), val);
                    }
                    return;
                }
                cur = sc.parent;
            } else {
                break;
            }
        }
        if let Some(sc) = scopes.get_mut(self.scope_id) {
            sc.aliases.remove(name);
            sc.vars.insert(name.to_string(), val);
        }
    }

    fn set_var_alias(&self, name: &str, alias: VarAlias) {
        let target_scope = self.find_var_scope(name).unwrap_or(self.scope_id);
        let mut scopes = self.scopes.borrow_mut();
        if let Some(sc) = scopes.get_mut(target_scope) {
            sc.aliases.insert(name.to_string(), alias);
        }
    }

    fn write_alias_path(&self, al: &VarAlias, op: JsAssignOp, rhs: &StateValue) {
        let mut scopes = self.scopes.borrow_mut();
        if let Some(sc) = scopes.get_mut(al.scope) {
            let cur = sc.vars.get(&al.root).cloned().unwrap_or(StateValue::Null);
            let next = write_path_in_val(cur, &al.path, op, rhs);
            sc.vars.insert(al.root.clone(), next);
        }
    }

    fn remove_local(&self, name: &str) -> Option<StateValue> {
        let mut scopes = self.scopes.borrow_mut();
        let sc = scopes.get_mut(self.scope_id)?;
        sc.aliases.remove(name);
        sc.vars.remove(name)
    }
}

enum ControlFlow {
    None,
    Return(StateValue),
    Break,
    Continue,
}

const FN_TAG_PREFIX: &str = "__ping_fn__:";

fn encode_fn_val(id: usize) -> StateValue {
    StateValue::Text(format!("{FN_TAG_PREFIX}{id}"))
}

fn encode_fn_val_in(id: usize, scope_id: usize) -> StateValue {
    StateValue::Text(format!("{FN_TAG_PREFIX}{id}@{scope_id}"))
}

fn decode_fn_val_scope(v: &StateValue) -> Option<(usize, Option<usize>)> {
    if let StateValue::Text(s) = v {
        let rest = s.strip_prefix(FN_TAG_PREFIX)?;
        if let Some((id_s, sc_s)) = rest.split_once('@') {
            return Some((id_s.parse::<usize>().ok()?, sc_s.parse::<usize>().ok()));
        }
        return Some((rest.parse::<usize>().ok()?, None));
    }
    None
}

fn decode_fn_val(v: &StateValue) -> Option<usize> {
    decode_fn_val_scope(v).map(|(id, _)| id)
}

fn is_callable_val(v: &StateValue) -> bool {
    if decode_fn_val(v).is_some() {
        return true;
    }
    if let StateValue::Object(m) = v {
        return m.contains_key("__pn_bound_fn")
            || m.contains_key("__pn_react_dispatch")
            || m.contains_key("__pn_forward_ref");
    }
    matches!(v, StateValue::Text(t) if t.starts_with("__pn_builtin:"))
}

fn invoke_callable_val(
    bundle: &JsAotBundle,
    frame: &EvalFrame,
    callee_val: &StateValue,
    this_override: StateValue,
    args: &[StateValue],
    depth: usize,
) -> Result<(StateValue, StateValue), StateValue> {
    if let Some((fid, parent_scope)) = decode_fn_val_scope(callee_val) {
        return eval_js_fn_in_frame(bundle, fid, parent_scope, this_override, args, frame, depth);
    }
    if let StateValue::Object(m) = callee_val {
        if let Some(render_fn) = m.get("__pn_forward_ref") {
            let props = args.first().cloned().unwrap_or(StateValue::Null);
            let fwd_ref = props.get_prop("ref");
            return invoke_callable_val(
                bundle,
                frame,
                render_fn,
                this_override,
                &[props, fwd_ref],
                depth + 1,
            );
        }
        if let Some(StateValue::Int(fid)) = m.get("__pn_bound_fn") {
            let bound_this = m.get("__pn_this").cloned().unwrap_or(StateValue::Null);
            let mut full_args = m
                .get("__pn_args")
                .map(|v| v.items().to_vec())
                .unwrap_or_default();
            full_args.extend_from_slice(args);
            let parent_scope = if let Some(StateValue::Object(env_map)) = m.get("__pn_env") {
                let env_frame = frame.child_frame(None);
                for (ek, ev) in env_map {
                    env_frame.decl_var(ek.clone(), ev.clone());
                }
                Some(env_frame.scope_id)
            } else {
                m.get("__pn_scope").and_then(|v| match v {
                    StateValue::Int(s) if *s >= 0 => Some(*s as usize),
                    _ => None,
                })
            };
            let eff_this = if matches!(bound_this, StateValue::Null) {
                this_override
            } else {
                bound_this
            };
            return eval_js_fn_in_frame(
                bundle,
                *fid as usize,
                parent_scope,
                eff_this,
                &full_args,
                frame,
                depth,
            );
        }
        if let (Some(StateValue::Int(ns)), Some(StateValue::Int(slot))) =
            (m.get("__pn_react_ns"), m.get("__pn_react_dispatch"))
        {
            let key = (*ns as usize, *slot as usize);
            let reducer = m.get("__pn_reducer").cloned().unwrap_or(StateValue::Null);
            let prev = frame
                .hook_slots
                .lock()
                .unwrap()
                .get(&key)
                .cloned()
                .unwrap_or(StateValue::Null);
            let act = args.first().cloned().unwrap_or(StateValue::Null);
            let (next, _) = invoke_callable_val(
                bundle,
                frame,
                &reducer,
                StateValue::Null,
                &[prev, act],
                depth + 1,
            )?;
            frame.hook_slots.lock().unwrap().insert(key, next);
            return Ok((StateValue::Null, this_override));
        }
    }
    if let StateValue::Text(builtin) = callee_val {
        if let Some(spec) = builtin.strip_prefix("__pn_builtin:") {
            if let Some(slot_s) = spec.strip_prefix("React.setter:") {
                if let Some((ns_s, idx_s)) = slot_s.split_once(':') {
                    if let (Ok(ns), Ok(idx)) = (ns_s.parse::<usize>(), idx_s.parse::<usize>()) {
                        let key = (ns, idx);
                        let prev = frame
                            .hook_slots
                            .lock()
                            .unwrap()
                            .get(&key)
                            .cloned()
                            .unwrap_or(StateValue::Null);
                        let next_arg = args.first().cloned().unwrap_or(StateValue::Null);
                        let next = if is_callable_val(&next_arg) {
                            invoke_callable_val(
                                bundle,
                                frame,
                                &next_arg,
                                StateValue::Null,
                                &[prev],
                                depth + 1,
                            )?
                            .0
                        } else {
                            next_arg
                        };
                        frame.hook_slots.lock().unwrap().insert(key, next);
                    }
                }
                return Ok((StateValue::Null, this_override));
            }
            if let Some(rmethod) = spec.strip_prefix("React.") {
                let res = match rmethod {
                    "useState" => {
                        let key = frame.next_hook_key();
                        let existing = frame.hook_slots.lock().unwrap().get(&key).cloned();
                        let cur = if let Some(v) = existing {
                            v
                        } else {
                            let init_arg = args.first().cloned().unwrap_or(StateValue::Null);
                            let init_v = if is_callable_val(&init_arg) {
                                invoke_callable_val(
                                    bundle,
                                    frame,
                                    &init_arg,
                                    StateValue::Null,
                                    &[],
                                    depth + 1,
                                )?
                                .0
                            } else {
                                init_arg
                            };
                            frame.hook_slots.lock().unwrap().insert(key, init_v.clone());
                            init_v
                        };
                        StateValue::Array(vec![
                            cur,
                            StateValue::Text(format!(
                                "__pn_builtin:React.setter:{}:{}",
                                key.0, key.1
                            )),
                        ])
                    }
                    "useReducer" => {
                        let key = frame.next_hook_key();
                        let reducer = args.first().cloned().unwrap_or(StateValue::Null);
                        let existing = frame.hook_slots.lock().unwrap().get(&key).cloned();
                        let cur = if let Some(v) = existing {
                            v
                        } else {
                            let init_arg = args.get(1).cloned().unwrap_or(StateValue::Null);
                            let init_v =
                                if let Some(init_fn) = args.get(2).filter(|f| is_callable_val(f)) {
                                    invoke_callable_val(
                                        bundle,
                                        frame,
                                        init_fn,
                                        StateValue::Null,
                                        &[init_arg],
                                        depth + 1,
                                    )?
                                    .0
                                } else {
                                    init_arg
                                };
                            frame.hook_slots.lock().unwrap().insert(key, init_v.clone());
                            init_v
                        };
                        let mut disp = BTreeMap::new();
                        disp.insert("__pn_react_ns".into(), StateValue::Int(key.0 as i64));
                        disp.insert("__pn_react_dispatch".into(), StateValue::Int(key.1 as i64));
                        disp.insert("__pn_reducer".into(), reducer);
                        StateValue::Array(vec![cur, StateValue::Object(disp)])
                    }
                    "useRef" => {
                        let key = frame.next_hook_key();
                        let existing = frame.hook_slots.lock().unwrap().get(&key).cloned();
                        if let Some(v) = existing {
                            v
                        } else {
                            let mut r = BTreeMap::new();
                            r.insert(
                                "current".into(),
                                args.first().cloned().unwrap_or(StateValue::Null),
                            );
                            let rv = StateValue::Object(r);
                            frame.hook_slots.lock().unwrap().insert(key, rv.clone());
                            rv
                        }
                    }
                    "useMemo" => {
                        if let Some(cb) = args.first().filter(|v| is_callable_val(v)) {
                            invoke_callable_val(
                                bundle,
                                frame,
                                cb,
                                StateValue::Null,
                                &[],
                                depth + 1,
                            )?
                            .0
                        } else {
                            StateValue::Null
                        }
                    }
                    "useCallback" | "memo" => args.first().cloned().unwrap_or(StateValue::Null),
                    "forwardRef" => {
                        let render_fn = args.first().cloned().unwrap_or(StateValue::Null);
                        let mut wrap = BTreeMap::new();
                        wrap.insert("__pn_forward_ref".into(), render_fn);
                        StateValue::Object(wrap)
                    }
                    "useImperativeHandle" => {
                        let ref_arg = args.first().cloned().unwrap_or(StateValue::Null);
                        let handle_val =
                            if let Some(create_fn) = args.get(1).filter(|f| is_callable_val(f)) {
                                invoke_callable_val(
                                    bundle,
                                    frame,
                                    create_fn,
                                    StateValue::Null,
                                    &[],
                                    depth + 1,
                                )?
                                .0
                            } else {
                                args.get(1).cloned().unwrap_or(StateValue::Null)
                            };
                        if is_callable_val(&ref_arg) {
                            let _ = invoke_callable_val(
                                bundle,
                                frame,
                                &ref_arg,
                                StateValue::Null,
                                &[handle_val],
                                depth + 1,
                            )?;
                        } else if matches!(ref_arg, StateValue::Object(_)) {
                            if let Some(StateValue::Text(ns_k)) = match &ref_arg {
                                StateValue::Object(m) => m.get("__pn_ref_slot"),
                                _ => None,
                            } {
                                let _ = ns_k;
                            }
                            return Ok((handle_val, this_override));
                        }
                        StateValue::Null
                    }
                    "flushSync" => {
                        if let Some(cb) = args.first().filter(|v| is_callable_val(v)) {
                            invoke_callable_val(
                                bundle,
                                frame,
                                cb,
                                StateValue::Null,
                                &[],
                                depth + 1,
                            )?
                            .0
                        } else {
                            StateValue::Null
                        }
                    }
                    "useSyncExternalStore" => {
                        if let Some(snap) = args.get(1).filter(|v| is_callable_val(v)) {
                            invoke_callable_val(
                                bundle,
                                frame,
                                snap,
                                StateValue::Null,
                                &[],
                                depth + 1,
                            )?
                            .0
                        } else {
                            StateValue::Null
                        }
                    }
                    "useId" => {
                        let key = frame.next_hook_key();
                        StateValue::Text(format!(":r{}_{}:", key.0, key.1))
                    }
                    "useTransition" => StateValue::Array(vec![
                        StateValue::Bool(false),
                        StateValue::Text("__pn_builtin:React.useCallback".into()),
                    ]),
                    "useDeferredValue" => args.first().cloned().unwrap_or(StateValue::Null),
                    "createContext" => {
                        let mut c = BTreeMap::new();
                        c.insert(
                            "__pn_ctx_default".into(),
                            args.first().cloned().unwrap_or(StateValue::Null),
                        );
                        c.insert(
                            "Provider".into(),
                            StateValue::Text("__pn_builtin:React.Provider".into()),
                        );
                        StateValue::Object(c)
                    }
                    "useContext" => {
                        let ctx = args.first().unwrap_or(&StateValue::Null);
                        let v = ctx.get_prop("__pn_ctx_val");
                        if matches!(v, StateValue::Null) {
                            ctx.get_prop("__pn_ctx_default")
                        } else {
                            v
                        }
                    }
                    "createElement" | "jsx" | "jsxs" | "jsxDEV" => {
                        let ty = args.first().cloned().unwrap_or(StateValue::Null);
                        let mut props = match args.get(1) {
                            Some(StateValue::Object(m)) => m.clone(),
                            _ => BTreeMap::new(),
                        };
                        let children: Vec<StateValue> = args.iter().skip(2).cloned().collect();
                        if !children.is_empty() && !props.contains_key("children") {
                            let cv = if children.len() == 1 {
                                children[0].clone()
                            } else {
                                StateValue::Array(children.clone())
                            };
                            props.insert("children".into(), cv);
                        }
                        if is_callable_val(&ty) {
                            invoke_callable_val(
                                bundle,
                                frame,
                                &ty,
                                StateValue::Null,
                                &[StateValue::Object(props)],
                                depth + 1,
                            )?
                            .0
                        } else {
                            let mut vnode = BTreeMap::new();
                            vnode.insert("__pn_jsx".into(), StateValue::Bool(true));
                            vnode.insert("type".into(), ty);
                            vnode.insert("props".into(), StateValue::Object(props));
                            vnode.insert("children".into(), StateValue::Array(children));
                            StateValue::Object(vnode)
                        }
                    }
                    "cloneElement" => args.first().cloned().unwrap_or(StateValue::Null),
                    "createPortal" => {
                        let children = args.first().cloned().unwrap_or(StateValue::Null);
                        let mut props = BTreeMap::new();
                        props.insert(
                            "className".into(),
                            StateValue::Text("fixed inset-0 z-50".into()),
                        );
                        if let Some(t) = args.get(1) {
                            props.insert("__portal_target".into(), t.clone());
                        }
                        let mut vnode = BTreeMap::new();
                        vnode.insert("__pn_jsx".into(), StateValue::Bool(true));
                        vnode.insert("__pn_portal".into(), StateValue::Bool(true));
                        vnode.insert("type".into(), StateValue::Text("overlay".into()));
                        vnode.insert("props".into(), StateValue::Object(props));
                        vnode.insert("children".into(), StateValue::Array(vec![children]));
                        StateValue::Object(vnode)
                    }
                    "isValidElement" => StateValue::Bool(
                        matches!(args.first(), Some(StateValue::Object(m)) if m.get("__pn_jsx").is_some_and(StateValue::as_bool)),
                    ),
                    "Children.toArray" => {
                        let c = args.first().unwrap_or(&StateValue::Null);
                        match c {
                            StateValue::Array(_) => c.clone(),
                            StateValue::Null => StateValue::Array(Vec::new()),
                            other => StateValue::Array(vec![other.clone()]),
                        }
                    }
                    "Children.count" => {
                        let n = match args.first() {
                            Some(StateValue::Array(a)) => a.len(),
                            Some(StateValue::Null) | None => 0,
                            _ => 1,
                        };
                        StateValue::Int(n as i64)
                    }
                    "Children.only" => args.first().cloned().unwrap_or(StateValue::Null),
                    "useEffect" => StateValue::Null,
                    "useLayoutEffect" => {
                        if let Some(cb) = args.first().filter(|v| is_callable_val(v)) {
                            let _ = invoke_callable_val(
                                bundle,
                                frame,
                                cb,
                                StateValue::Null,
                                &[],
                                depth + 1,
                            )?;
                        }
                        StateValue::Null
                    }
                    _ => StateValue::Null,
                };
                return Ok((res, this_override));
            }
            let res = match spec {
                "Object.hasOwn" => {
                    let key = args.first().cloned().unwrap_or(StateValue::Null);
                    js_object_call("hasOwn", &[this_override.clone(), key])
                }
                "Object.valueOf" => this_override.clone(),
                "Object.toString" => StateValue::Text("[object Object]".into()),
                "String" => {
                    StateValue::Text(args.first().map(StateValue::display).unwrap_or_default())
                }
                "Number" => StateValue::Float(args.first().map(StateValue::as_f64).unwrap_or(0.0)),
                "Boolean" => StateValue::Bool(args.first().is_some_and(StateValue::as_bool)),
                "Array.slice" => eval_array_slice(this_override.items(), args),
                "Array.push" => {
                    let mut updated = this_override.items().to_vec();
                    updated.extend_from_slice(args);
                    let len = updated.len() as i64;
                    return Ok((StateValue::Int(len), StateValue::Array(updated)));
                }
                "crypto.randomUUID" => StateValue::Text(random_uuid_v4()),
                "crypto.getRandomValues" => {
                    js_crypto_get_random_values(args.first().unwrap_or(&StateValue::Int(16)))
                }
                "Date" => js_date_new(args),
                "URL" => js_url_parse_value(
                    &args.first().map(StateValue::display).unwrap_or_default(),
                    args.get(1).map(StateValue::display).as_deref(),
                )
                .unwrap_or(StateValue::Null),
                "URLSearchParams" => js_url_search_params_new(args.first()),
                "Headers" => js_headers_new(args.first()),
                "Request" => js_request_new(args.first(), args.get(1)),
                "Response" => js_response_new(args.first(), args.get(1)),
                "AbortController" => js_abort_controller_new(),
                "AbortSignal.abort" => {
                    let mut sig = BTreeMap::new();
                    sig.insert("__type".into(), StateValue::Text("AbortSignal".into()));
                    sig.insert("aborted".into(), StateValue::Bool(true));
                    sig.insert(
                        "reason".into(),
                        args.first()
                            .cloned()
                            .unwrap_or_else(|| StateValue::Text("AbortError".into())),
                    );
                    StateValue::Object(sig)
                }
                "fetch" => match js_fetch_perform(args.first(), args.get(1)) {
                    Ok(resp) => make_resolved_promise(resp),
                    Err(e) => return Err(StateValue::Text(e)),
                },
                "TextEncoder" => {
                    let mut m = BTreeMap::new();
                    m.insert("__type".into(), StateValue::Text("TextEncoder".into()));
                    m.insert("encoding".into(), StateValue::Text("utf-8".into()));
                    StateValue::Object(m)
                }
                "TextDecoder" => {
                    let mut m = BTreeMap::new();
                    m.insert("__type".into(), StateValue::Text("TextDecoder".into()));
                    m.insert(
                        "encoding".into(),
                        StateValue::Text(
                            args.first()
                                .map(StateValue::display)
                                .unwrap_or_else(|| "utf-8".into()),
                        ),
                    );
                    StateValue::Object(m)
                }
                "ArrayBuffer" => js_array_buffer_new(args.first()),
                "ArrayBuffer.isView" => StateValue::Bool(js_array_buffer_is_view(args.first())),
                "Uint8Array" => js_uint8_array_new(args),
                "DataView" => js_data_view_new(args),
                "Buffer" => js_buffer_static("from", args),
                "ReadableStream" => js_readable_stream_new(args.first()),
                "WritableStream" => js_writable_stream_new(args.first()),
                "TransformStream" => js_transform_stream_new(),
                "EventEmitter" => {
                    let mut m = BTreeMap::new();
                    m.insert("__type".into(), StateValue::Text("EventEmitter".into()));
                    m.insert("_events".into(), StateValue::Object(BTreeMap::new()));
                    StateValue::Object(m)
                }
                "Promise.resolve" => {
                    make_resolved_promise(args.first().cloned().unwrap_or(StateValue::Null))
                }
                "Promise.reject" => {
                    make_rejected_promise(args.first().cloned().unwrap_or(StateValue::Null))
                }
                "Promise.all" | "Promise.allSettled" => {
                    let arr = args
                        .first()
                        .map(|v| v.items().iter().map(unwrap_promise_val).collect::<Vec<_>>())
                        .unwrap_or_default();
                    make_resolved_promise(StateValue::Array(arr))
                }
                "Reflect.apply" => {
                    if let Some(target_fn) = args.first() {
                        let this_a = args.get(1).cloned().unwrap_or(StateValue::Null);
                        let call_a = args.get(2).map(|v| v.items().to_vec()).unwrap_or_default();
                        return invoke_callable_val(
                            bundle,
                            frame,
                            target_fn,
                            this_a,
                            &call_a,
                            depth + 1,
                        );
                    }
                    StateValue::Null
                }
                "Function.apply" => {
                    let call_a = args.get(1).map(|v| v.items().to_vec()).unwrap_or_default();
                    let this_a = args.first().cloned().unwrap_or(StateValue::Null);
                    if is_callable_val(&this_override) {
                        return invoke_callable_val(
                            bundle,
                            frame,
                            &this_override,
                            this_a,
                            &call_a,
                            depth + 1,
                        );
                    }
                    StateValue::Null
                }
                "Function.call" => {
                    let this_a = args.first().cloned().unwrap_or(StateValue::Null);
                    let call_a = if args.len() > 1 {
                        args[1..].to_vec()
                    } else {
                        Vec::new()
                    };
                    if is_callable_val(&this_override) {
                        return invoke_callable_val(
                            bundle,
                            frame,
                            &this_override,
                            this_a,
                            &call_a,
                            depth + 1,
                        );
                    }
                    StateValue::Null
                }
                "queueMicrotask" | "setTimeout" => {
                    if let Some(cb) = args.first().filter(|v| is_callable_val(v)) {
                        let cb_args = if spec == "setTimeout" && args.len() > 2 {
                            args[2..].to_vec()
                        } else {
                            Vec::new()
                        };
                        let _ = invoke_callable_val(
                            bundle,
                            frame,
                            cb,
                            StateValue::Null,
                            &cb_args,
                            depth + 1,
                        )?;
                    }
                    StateValue::Int(1)
                }
                "clearTimeout" | "clearInterval" | "util.inherits" | "cancelAnimationFrame" => {
                    StateValue::Null
                }
                "requestAnimationFrame" => {
                    static RAF_SEQ: std::sync::atomic::AtomicI64 =
                        std::sync::atomic::AtomicI64::new(1);
                    let id = RAF_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let cur_raf = frame.raf_depth.get();
                    if cur_raf < 4 {
                        frame.raf_depth.set(cur_raf + 1);
                        if let Some(cb) = args.first().filter(|v| is_callable_val(v)) {
                            let ts = StateValue::Float(js_performance_now_ms());
                            let _ = invoke_callable_val(
                                bundle,
                                frame,
                                cb,
                                StateValue::Null,
                                &[ts],
                                depth + 1,
                            );
                        }
                        frame.raf_depth.set(cur_raf);
                    }
                    StateValue::Int(id)
                }
                "performance.now" => StateValue::Float(js_performance_now_ms()),
                "matchMedia" => {
                    let q = args.first().map(StateValue::display).unwrap_or_default();
                    js_match_media(&q, 1280.0, 800.0)
                }
                "getComputedStyle" => {
                    js_get_computed_style(args.first().unwrap_or(&StateValue::Null))
                }
                "ResizeObserver" => {
                    let mut m = BTreeMap::new();
                    m.insert("__type".into(), StateValue::Text("ResizeObserver".into()));
                    if let Some(cb) = args.first() {
                        m.insert("__cb".into(), cb.clone());
                    }
                    m.insert("__observed".into(), StateValue::Array(Vec::new()));
                    StateValue::Object(m)
                }
                "IntersectionObserver" => {
                    let mut m = BTreeMap::new();
                    m.insert(
                        "__type".into(),
                        StateValue::Text("IntersectionObserver".into()),
                    );
                    if let Some(cb) = args.first() {
                        m.insert("__cb".into(), cb.clone());
                    }
                    m.insert("__observed".into(), StateValue::Array(Vec::new()));
                    StateValue::Object(m)
                }
                "MutationObserver" => pingnative_runtime::browser::aot_new_mutation_observer(
                    args.first().unwrap_or(&StateValue::Null),
                ),
                "getSelection" => pingnative_runtime::browser::aot_get_selection(),
                other => {
                    if let Some(m) = other.strip_prefix("Reflect.") {
                        js_reflect_call(m, args)
                    } else if let Some(m) = other.strip_prefix("Buffer.") {
                        js_buffer_static(m, args)
                    } else if let Some(m) = other.strip_prefix("Object.") {
                        js_object_call(m, args)
                    } else if let Some(m) = other.strip_prefix("str.") {
                        eval_string_method_in(
                            &this_override.display(),
                            m,
                            args,
                            bundle,
                            &mut frame.clone(),
                        )?
                    } else if let Some(m) = other.strip_prefix("arr.") {
                        eval_array_method(
                            this_override.items(),
                            m,
                            args,
                            &JsExpr::Lit(StateValue::Null),
                            &mut frame.clone(),
                            bundle,
                        )?
                    } else {
                        StateValue::Null
                    }
                }
            };
            return Ok((res, this_override));
        }
    }
    Ok((StateValue::Null, this_override))
}

pub fn eval_compiled_js_fn(bundle: &JsAotBundle, fn_id: usize, args: &[StateValue]) -> StateValue {
    let root = EvalFrame::new();
    eval_js_fn_in_frame(bundle, fn_id, None, StateValue::Null, args, &root, 0)
        .map(|(ret, _)| freeze_runtime_closures(ret, &root, 0))
        .unwrap_or(StateValue::Null)
}

pub fn eval_compiled_js_fn_with_hooks(
    bundle: &JsAotBundle,
    fn_id: usize,
    args: &[StateValue],
    hooks: Option<&HookSlotStore>,
) -> StateValue {
    let root = match hooks {
        Some(h) => EvalFrame::new_with_hooks(h.clone(), fn_id + 1),
        None => EvalFrame::new(),
    };
    eval_js_fn_in_frame(bundle, fn_id, None, StateValue::Null, args, &root, 0)
        .map(|(ret, _)| freeze_runtime_closures(ret, &root, 0))
        .unwrap_or(StateValue::Null)
}

pub fn eval_compiled_js_method_with_hooks(
    bundle: &JsAotBundle,
    recv: &StateValue,
    method: &str,
    args: &[StateValue],
    hooks: Option<&HookSlotStore>,
) -> StateValue {
    let frame = match hooks {
        Some(h) => EvalFrame::new_with_hooks(h.clone(), 0),
        None => EvalFrame::new(),
    };
    if method == "__call__" && is_callable_val(recv) {
        return invoke_callable_val(bundle, &frame, recv, StateValue::Null, args, 0)
            .map(|(ret, _)| ret)
            .unwrap_or(StateValue::Null);
    }
    if is_js_date_object(recv).is_some() {
        return js_date_call(recv, method, args).0;
    }
    if let StateValue::Text(cname) = recv.get_prop("__cls") {
        if let Some(mid) = bundle
            .classes
            .get(&cname)
            .and_then(|c| c.methods.get(method))
            .copied()
        {
            if let Ok((res, _)) =
                eval_js_fn_in_frame(bundle, mid, None, recv.clone(), args, &frame, 0)
            {
                return res;
            }
        }
    }
    let prop_val = read_prop_proto(recv, method);
    if is_callable_val(&prop_val) {
        if let Ok((res, _)) = invoke_callable_val(bundle, &frame, &prop_val, recv.clone(), args, 0)
        {
            return res;
        }
    }
    match recv {
        StateValue::Array(arr) => eval_array_method(
            arr,
            method,
            args,
            &JsExpr::Lit(StateValue::Null),
            &mut frame.clone(),
            bundle,
        )
        .unwrap_or(StateValue::Null),
        StateValue::Text(s) => eval_string_method_in(s, method, args, bundle, &mut frame.clone())
            .unwrap_or(StateValue::Null),
        StateValue::Int(n) => eval_number_method(*n as f64, method, args),
        StateValue::Float(f) => eval_number_method(*f, method, args),
        _ => StateValue::Null,
    }
}

pub fn eval_compiled_js_method(
    bundle: &JsAotBundle,
    recv: &StateValue,
    method: &str,
    args: &[StateValue],
) -> StateValue {
    eval_compiled_js_method_with_hooks(bundle, recv, method, args, None)
}

fn eval_js_fn_depth(
    bundle: &JsAotBundle,
    fn_id: usize,
    args: &[StateValue],
    depth: usize,
) -> Result<StateValue, StateValue> {
    let root = EvalFrame::new();
    let (ret, _) = eval_js_fn_in_frame(bundle, fn_id, None, StateValue::Null, args, &root, depth)?;
    Ok(ret)
}

fn eval_js_fn_in_frame(
    bundle: &JsAotBundle,
    fn_id: usize,
    parent_scope: Option<usize>,
    this_val: StateValue,
    args: &[StateValue],
    caller: &EvalFrame,
    depth: usize,
) -> Result<(StateValue, StateValue), StateValue> {
    eval_js_fn_in_frame_wb(
        bundle,
        fn_id,
        parent_scope,
        this_val,
        args,
        &[],
        caller,
        depth,
    )
}

fn bind_pattern(pat: &JsPattern, val: &StateValue, bundle: &JsAotBundle, frame: &mut EvalFrame) {
    match pat {
        JsPattern::Ident(name) => {
            frame.decl_var(name.clone(), val.clone());
        }
        JsPattern::Object(fields) => {
            for (k, alias, def) in fields {
                let mut fv = val.get_prop(k);
                if matches!(fv, StateValue::Null) {
                    if let Some(d) = def {
                        fv = eval_js_expr_in(d, bundle, frame).unwrap_or(StateValue::Null);
                    }
                }
                let bind_name = alias.as_deref().unwrap_or(k.as_str());
                frame.decl_var(bind_name.to_string(), fv);
            }
        }
        JsPattern::Array(items, rest) => {
            let slice = val.items();
            for (i, (opt_name, def)) in items.iter().enumerate() {
                if let Some(name) = opt_name {
                    let mut v = slice.get(i).cloned().unwrap_or(StateValue::Null);
                    if matches!(v, StateValue::Null) {
                        if let Some(d) = def {
                            v = eval_js_expr_in(d, bundle, frame).unwrap_or(StateValue::Null);
                        }
                    }
                    frame.decl_var(name.clone(), v);
                }
            }
            if let Some(rname) = rest {
                let tail = if slice.len() > items.len() {
                    slice[items.len()..].to_vec()
                } else {
                    Vec::new()
                };
                frame.decl_var(rname.clone(), StateValue::Array(tail));
            }
        }
    }
}

#[derive(Clone)]
enum RuntimePathKey {
    Prop(String),
    Index(StateValue),
}

fn read_prop_proto(val: &StateValue, prop: &str) -> StateValue {
    let direct = val.get_prop(prop);
    if !matches!(direct, StateValue::Null) {
        return direct;
    }
    if let StateValue::Object(m) = val {
        if m.contains_key(prop) {
            return direct;
        }
        let mut cur = m.get("__proto");
        let mut hops = 0usize;
        while let Some(StateValue::Object(pm)) = cur {
            if hops > 8 {
                break;
            }
            hops += 1;
            if let Some(v) = pm.get(prop) {
                return v.clone();
            }
            cur = pm.get("__proto");
        }
    }
    StateValue::Null
}

fn read_path_in_val(container: &StateValue, keys: &[RuntimePathKey]) -> StateValue {
    let mut cur = container.clone();
    for key in keys {
        cur = match key {
            RuntimePathKey::Prop(p) => read_prop_proto(&cur, p),
            RuntimePathKey::Index(idx) => match idx {
                StateValue::Text(k) => read_prop_proto(&cur, k),
                other => cur.get_index(other.as_i64().max(0) as usize),
            },
        };
    }
    cur
}

fn resolve_expr_alias(
    expr: &JsExpr,
    bundle: &JsAotBundle,
    frame: &mut EvalFrame,
) -> Option<VarAlias> {
    match expr {
        JsExpr::Var(v) => Some(frame.resolve_var_target(v)),
        JsExpr::Prop { target, prop } => {
            let mut base = resolve_expr_alias(target, bundle, frame)?;
            base.path.push(RuntimePathKey::Prop(prop.clone()));
            Some(base)
        }
        JsExpr::Index { target, index } => {
            let mut base = resolve_expr_alias(target, bundle, frame)?;
            let idx = eval_js_expr_in(index, bundle, frame).ok()?;
            base.path.push(RuntimePathKey::Index(idx));
            Some(base)
        }
        JsExpr::Assign { target, .. } => resolve_expr_alias(target, bundle, frame),
        JsExpr::Call { callee, args } => {
            if let JsExpr::Prop { target, prop } = callee.as_ref() {
                if prop == "get" {
                    let recv = eval_js_expr_in(target, bundle, frame).ok()?;
                    if recv.get_prop("__type").display() == "Map" {
                        let key = args
                            .first()
                            .and_then(|a| eval_js_expr_in(a, bundle, frame).ok())
                            .map(|v| v.display())
                            .unwrap_or_default();
                        let mut base = resolve_expr_alias(target, bundle, frame)?;
                        base.path.push(RuntimePathKey::Prop("__map".into()));
                        base.path.push(RuntimePathKey::Prop(key));
                        return Some(base);
                    }
                }
            }
            None
        }
        _ => None,
    }
}

fn eval_iterable_items(v: &StateValue) -> Vec<StateValue> {
    match v {
        StateValue::Text(s) => s.chars().map(|c| StateValue::Text(c.to_string())).collect(),
        StateValue::Object(m) => {
            if m.get("__type").is_some_and(|t| t.display() == "Set") {
                return m
                    .get("__items")
                    .map(|x| x.items().to_vec())
                    .unwrap_or_default();
            }
            if m.get("__type").is_some_and(|t| t.display() == "Map") {
                if let Some(StateValue::Object(inner)) = m.get("__map") {
                    return inner
                        .iter()
                        .map(|(k, val)| {
                            StateValue::Array(vec![StateValue::Text(k.clone()), val.clone()])
                        })
                        .collect();
                }
            }
            v.items().to_vec()
        }
        _ => v.items().to_vec(),
    }
}

fn write_path_in_val(
    container: StateValue,
    keys: &[RuntimePathKey],
    op: JsAssignOp,
    rhs: &StateValue,
) -> StateValue {
    let Some((first, rest)) = keys.split_first() else {
        return apply_assign_op(&container, op, rhs);
    };
    if rest.is_empty() {
        return match first {
            RuntimePathKey::Prop(prop) => {
                let cur_p = container.get_prop(prop);
                container.with_prop(prop, apply_assign_op(&cur_p, op, rhs))
            }
            RuntimePathKey::Index(idx_val) => match container {
                StateValue::Object(mut map) => {
                    if let (
                        Some(StateValue::Array(mut bytes)),
                        StateValue::Int(_) | StateValue::Float(_),
                    ) = (map.get("__bytes").cloned(), idx_val)
                    {
                        let i = idx_val.as_i64().max(0) as usize;
                        if i < bytes.len() {
                            bytes[i] = apply_assign_op(&bytes[i], op, rhs);
                            map.insert("__bytes".into(), StateValue::Array(bytes));
                            return StateValue::Object(map);
                        }
                    }
                    let k = idx_val.display();
                    let cur_v = map.get(&k).cloned().unwrap_or(StateValue::Null);
                    map.insert(k, apply_assign_op(&cur_v, op, rhs));
                    StateValue::Object(map)
                }
                StateValue::Array(mut arr) => {
                    let i = idx_val.as_i64().max(0) as usize;
                    while arr.len() <= i {
                        arr.push(StateValue::Null);
                    }
                    arr[i] = apply_assign_op(&arr[i], op, rhs);
                    StateValue::Array(arr)
                }
                other => other,
            },
        };
    }
    match first {
        RuntimePathKey::Prop(prop) => {
            let child = container.get_prop(prop);
            let next_child = write_path_in_val(child, rest, op, rhs);
            container.with_prop(prop, next_child)
        }
        RuntimePathKey::Index(idx_val) => match container {
            StateValue::Object(mut map) => {
                let k = idx_val.display();
                let child = map.get(&k).cloned().unwrap_or(StateValue::Null);
                map.insert(k, write_path_in_val(child, rest, op, rhs));
                StateValue::Object(map)
            }
            StateValue::Array(mut arr) => {
                let i = idx_val.as_i64().max(0) as usize;
                while arr.len() <= i {
                    arr.push(StateValue::Null);
                }
                let child = arr[i].clone();
                arr[i] = write_path_in_val(child, rest, op, rhs);
                StateValue::Array(arr)
            }
            other => other,
        },
    }
}

fn assign_target_with_alias(
    target: &JsExpr,
    val: StateValue,
    bundle: &JsAotBundle,
    frame: &mut EvalFrame,
) {
    if let Some(al) = resolve_expr_alias(target, bundle, frame) {
        if al.path.is_empty() && matches!(target, JsExpr::Var(_)) {
            if let JsExpr::Var(v) = target {
                frame.set_var(v, val);
                return;
            }
        }
        frame.write_alias_path(&al, JsAssignOp::Set, &val);
        return;
    }
    match target {
        JsExpr::Var(name) => frame.set_var(name, val),
        JsExpr::Prop {
            target: inner,
            prop,
        } => {
            if let JsExpr::Var(root) = inner.as_ref() {
                let cur = frame.get_var(root).unwrap_or(StateValue::Null);
                frame.set_var(root, cur.with_prop(prop, val));
            }
        }
        _ => {}
    }
}

fn exec_block(
    stmts: &[JsStmt],
    bundle: &JsAotBundle,
    frame: &mut EvalFrame,
) -> Result<ControlFlow, StateValue> {
    for stmt in stmts {
        if !frame.consume_fuel() {
            return Err(StateValue::Text("AOT loop fuel limit reached".into()));
        }
        match stmt {
            JsStmt::VarDecl { pattern, init } => {
                let v = eval_js_expr_in(init, bundle, frame)?;
                bind_pattern(pattern, &v, bundle, frame);
                if let JsPattern::Ident(name) = pattern {
                    if matches!(v, StateValue::Object(_) | StateValue::Array(_))
                        && is_js_date_object(&v).is_none()
                    {
                        if let Some(al) = resolve_expr_alias(init, bundle, frame) {
                            frame.decl_alias(name, al);
                        }
                    }
                }
            }
            JsStmt::Assign { target, op, value } => {
                let rhs = eval_js_expr_in(value, bundle, frame)?;
                match target {
                    JsAssignTarget::Var(name) => {
                        let cur = frame.get_var(name).unwrap_or(StateValue::Null);
                        let next = apply_assign_op(&cur, *op, &rhs);
                        let next_alias = if *op == JsAssignOp::Set
                            && matches!(next, StateValue::Object(_) | StateValue::Array(_))
                            && is_js_date_object(&next).is_none()
                        {
                            resolve_expr_alias(value, bundle, frame)
                        } else {
                            None
                        };
                        frame.set_var(name, next);
                        if let Some(al) = next_alias {
                            frame.set_var_alias(name, al);
                        }
                    }
                    JsAssignTarget::Prop { object, prop } => {
                        let mut al = frame.resolve_var_target(object);
                        al.path.push(RuntimePathKey::Prop(prop.clone()));
                        frame.write_alias_path(&al, *op, &rhs);
                    }
                    JsAssignTarget::Index { object, index } => {
                        let idx_val = eval_js_expr_in(index, bundle, frame)?;
                        let mut al = frame.resolve_var_target(object);
                        al.path.push(RuntimePathKey::Index(idx_val));
                        frame.write_alias_path(&al, *op, &rhs);
                    }
                    JsAssignTarget::Chain { root, segments } => {
                        let mut al = frame.resolve_var_target(root);
                        for seg in segments {
                            match seg {
                                JsPathSeg::Prop(p) => al.path.push(RuntimePathKey::Prop(p.clone())),
                                JsPathSeg::Index(ix) => {
                                    al.path.push(RuntimePathKey::Index(eval_js_expr_in(
                                        ix, bundle, frame,
                                    )?));
                                }
                            }
                        }
                        frame.write_alias_path(&al, *op, &rhs);
                    }
                }
            }
            JsStmt::Expr(e) => {
                let _ = eval_js_expr_in(e, bundle, frame)?;
            }
            JsStmt::Block(inner) => {
                let flow = exec_block(inner, bundle, frame)?;
                if !matches!(flow, ControlFlow::None) {
                    return Ok(flow);
                }
            }
            JsStmt::If {
                cond,
                then_body,
                else_body,
            } => {
                let branch = if eval_js_expr_in(cond, bundle, frame)?.as_bool() {
                    then_body
                } else {
                    else_body
                };
                let flow = exec_block(branch, bundle, frame)?;
                if !matches!(flow, ControlFlow::None) {
                    return Ok(flow);
                }
            }
            JsStmt::While { cond, body } => {
                while eval_js_expr_in(cond, bundle, frame)?.as_bool() {
                    if !frame.consume_fuel() {
                        return Err(StateValue::Text("AOT while loop limit reached".into()));
                    }
                    match exec_block(body, bundle, frame)? {
                        ControlFlow::Break => break,
                        ControlFlow::Continue => continue,
                        ControlFlow::Return(v) => return Ok(ControlFlow::Return(v)),
                        ControlFlow::None => {}
                    }
                }
            }
            JsStmt::For {
                init,
                cond,
                step,
                body,
            } => {
                if let Some(init_stmt) = init {
                    let _ = exec_block(std::slice::from_ref(init_stmt.as_ref()), bundle, frame)?;
                }
                loop {
                    if !frame.consume_fuel() {
                        return Err(StateValue::Text("AOT for loop limit reached".into()));
                    }
                    if let Some(c) = cond {
                        if !eval_js_expr_in(c, bundle, frame)?.as_bool() {
                            break;
                        }
                    }
                    match exec_block(body, bundle, frame)? {
                        ControlFlow::Break => break,
                        ControlFlow::Continue => {}
                        ControlFlow::Return(v) => return Ok(ControlFlow::Return(v)),
                        ControlFlow::None => {}
                    }
                    if let Some(st) = step {
                        let _ = exec_block(std::slice::from_ref(st.as_ref()), bundle, frame)?;
                    }
                }
            }
            JsStmt::ForOf {
                binding,
                iterable,
                body,
            } => {
                let items = eval_iterable_items(&eval_js_expr_in(iterable, bundle, frame)?);
                for item in items {
                    if !frame.consume_fuel() {
                        return Err(StateValue::Text("AOT for-of loop limit reached".into()));
                    }
                    bind_pattern(binding, &item, bundle, frame);
                    match exec_block(body, bundle, frame)? {
                        ControlFlow::Break => break,
                        ControlFlow::Continue => continue,
                        ControlFlow::Return(v) => return Ok(ControlFlow::Return(v)),
                        ControlFlow::None => {}
                    }
                }
            }
            JsStmt::ForIn { binding, obj, body } => {
                let target_val = eval_js_expr_in(obj, bundle, frame)?;
                let keys: Vec<StateValue> = match target_val {
                    StateValue::Object(map) => map
                        .keys()
                        .filter(|k| !k.starts_with("__"))
                        .map(|k| StateValue::Text(k.clone()))
                        .collect(),
                    StateValue::Array(arr) => (0..arr.len())
                        .map(|i| StateValue::Text(i.to_string()))
                        .collect(),
                    _ => Vec::new(),
                };
                for k in keys {
                    if !frame.consume_fuel() {
                        return Err(StateValue::Text("AOT for-in loop limit reached".into()));
                    }
                    bind_pattern(binding, &k, bundle, frame);
                    match exec_block(body, bundle, frame)? {
                        ControlFlow::Break => break,
                        ControlFlow::Continue => continue,
                        ControlFlow::Return(v) => return Ok(ControlFlow::Return(v)),
                        ControlFlow::None => {}
                    }
                }
            }
            JsStmt::Switch {
                discriminant,
                cases,
            } => {
                let target = eval_js_expr_in(discriminant, bundle, frame)?;
                let mut matched = false;
                let mut default_idx = None;
                for (idx, (case_expr, _)) in cases.iter().enumerate() {
                    match case_expr {
                        None => default_idx = Some(idx),
                        Some(ce) => {
                            if eval_js_expr_in(ce, bundle, frame)? == target {
                                matched = true;
                                for (_, stmts) in &cases[idx..] {
                                    match exec_block(stmts, bundle, frame)? {
                                        ControlFlow::Break => {
                                            return Ok(ControlFlow::None);
                                        }
                                        flow @ (ControlFlow::Return(_) | ControlFlow::Continue) => {
                                            return Ok(flow)
                                        }
                                        ControlFlow::None => {}
                                    }
                                }
                                break;
                            }
                        }
                    }
                }
                if !matched {
                    if let Some(di) = default_idx {
                        match exec_block(&cases[di].1, bundle, frame)? {
                            ControlFlow::Break | ControlFlow::None => {}
                            flow => return Ok(flow),
                        }
                    }
                }
            }
            JsStmt::TryCatch {
                try_body,
                catch_var,
                catch_body,
            } => match exec_block(try_body, bundle, frame) {
                Ok(flow) => {
                    if !matches!(flow, ControlFlow::None) {
                        return Ok(flow);
                    }
                }
                Err(err_val) => {
                    if let Some(cv) = catch_var {
                        frame.decl_var(cv.clone(), err_val);
                    }
                    let flow = exec_block(catch_body, bundle, frame)?;
                    if !matches!(flow, ControlFlow::None) {
                        return Ok(flow);
                    }
                }
            },
            JsStmt::Throw(e) => {
                let err = eval_js_expr_in(e, bundle, frame)?;
                return Err(err);
            }
            JsStmt::Return(opt) => {
                let val = match opt {
                    Some(e) => eval_js_expr_in(e, bundle, frame)?,
                    None => StateValue::Null,
                };
                return Ok(ControlFlow::Return(val));
            }
            JsStmt::Break => return Ok(ControlFlow::Break),
            JsStmt::Continue => return Ok(ControlFlow::Continue),
        }
    }
    Ok(ControlFlow::None)
}

fn apply_assign_op(cur: &StateValue, op: JsAssignOp, rhs: &StateValue) -> StateValue {
    match op {
        JsAssignOp::Set => rhs.clone(),
        JsAssignOp::Add => apply_js_binop(JsBinOp::Add, cur, rhs),
        JsAssignOp::Sub => apply_js_binop(JsBinOp::Sub, cur, rhs),
        JsAssignOp::Mul => apply_js_binop(JsBinOp::Mul, cur, rhs),
        JsAssignOp::Div => apply_js_binop(JsBinOp::Div, cur, rhs),
        JsAssignOp::Mod => apply_js_binop(JsBinOp::Mod, cur, rhs),
        JsAssignOp::BitOr => apply_js_binop(JsBinOp::BitOr, cur, rhs),
        JsAssignOp::BitAnd => apply_js_binop(JsBinOp::BitAnd, cur, rhs),
        JsAssignOp::BitXor => apply_js_binop(JsBinOp::BitXor, cur, rhs),
    }
}

fn make_resolved_promise(val: StateValue) -> StateValue {
    if matches!(&val, StateValue::Object(m) if m.get("__type").is_some_and(|t| t.display() == "Promise"))
    {
        return val;
    }
    let mut m = BTreeMap::new();
    m.insert("__type".into(), StateValue::Text("Promise".into()));
    m.insert("__status".into(), StateValue::Text("fulfilled".into()));
    m.insert("__value".into(), val);
    StateValue::Object(m)
}

fn make_rejected_promise(err: StateValue) -> StateValue {
    let mut m = BTreeMap::new();
    m.insert("__type".into(), StateValue::Text("Promise".into()));
    m.insert("__status".into(), StateValue::Text("rejected".into()));
    m.insert("__value".into(), err);
    StateValue::Object(m)
}

fn unwrap_promise_val(val: &StateValue) -> StateValue {
    if let StateValue::Object(m) = val {
        if m.get("__type").is_some_and(|t| t.display() == "Promise") {
            return m.get("__value").cloned().unwrap_or(StateValue::Null);
        }
    }
    val.clone()
}

fn make_uint8_vec_val(bytes: Vec<u8>) -> StateValue {
    pingnative_runtime::web_apis::make_typed_bytes_obj("Uint8Array", bytes)
}

fn js_global_this_obj() -> StateValue {
    let mut g = BTreeMap::new();
    for k in [
        "RegExp",
        "Object",
        "Array",
        "String",
        "Number",
        "Boolean",
        "Date",
        "Map",
        "Set",
        "Error",
        "TypeError",
        "RangeError",
        "URL",
        "URLSearchParams",
        "Headers",
        "Request",
        "Response",
        "AbortController",
        "AbortSignal",
        "fetch",
        "TextEncoder",
        "TextDecoder",
        "ArrayBuffer",
        "Uint8Array",
        "DataView",
        "Buffer",
        "ReadableStream",
        "WritableStream",
        "TransformStream",
        "EventEmitter",
        "Promise",
        "ResizeObserver",
        "IntersectionObserver",
        "MutationObserver",
        "getSelection",
        "requestAnimationFrame",
        "cancelAnimationFrame",
        "matchMedia",
        "getComputedStyle",
        "Function",
        "queueMicrotask",
        "setTimeout",
        "clearTimeout",
        "clearInterval",
        "encodeURIComponent",
        "decodeURIComponent",
        "parseInt",
        "parseFloat",
        "isNaN",
        "isFinite",
    ] {
        g.insert(k.to_string(), StateValue::Text(format!("__pn_builtin:{k}")));
    }
    let mut reflect_ns = BTreeMap::new();
    for rm in [
        "apply",
        "construct",
        "ownKeys",
        "get",
        "set",
        "has",
        "deleteProperty",
        "getPrototypeOf",
        "setPrototypeOf",
    ] {
        reflect_ns.insert(
            rm.into(),
            StateValue::Text(format!("__pn_builtin:Reflect.{rm}")),
        );
    }
    g.insert("Reflect".into(), StateValue::Object(reflect_ns));
    let mut crypto_ns = BTreeMap::new();
    crypto_ns.insert(
        "randomUUID".into(),
        StateValue::Text("__pn_builtin:crypto.randomUUID".into()),
    );
    crypto_ns.insert(
        "getRandomValues".into(),
        StateValue::Text("__pn_builtin:crypto.getRandomValues".into()),
    );
    g.insert("crypto".into(), StateValue::Object(crypto_ns));
    let mut perf_ns = BTreeMap::new();
    perf_ns.insert(
        "now".into(),
        StateValue::Text("__pn_builtin:performance.now".into()),
    );
    g.insert("performance".into(), StateValue::Object(perf_ns));
    g.insert("innerWidth".into(), StateValue::Int(1280));
    g.insert("innerHeight".into(), StateValue::Int(800));
    g.insert("devicePixelRatio".into(), StateValue::Float(2.0));
    StateValue::Object(g)
}

fn js_global_var(name: &str) -> StateValue {
    match name {
        "globalThis" | "global" | "self" | "window" => js_global_this_obj(),
        "performance" => {
            let mut m = BTreeMap::new();
            m.insert(
                "now".into(),
                StateValue::Text("__pn_builtin:performance.now".into()),
            );
            StateValue::Object(m)
        }
        "Reflect" => {
            let mut m = BTreeMap::new();
            for rm in [
                "apply",
                "construct",
                "ownKeys",
                "get",
                "set",
                "has",
                "deleteProperty",
                "getPrototypeOf",
                "setPrototypeOf",
            ] {
                m.insert(
                    rm.into(),
                    StateValue::Text(format!("__pn_builtin:Reflect.{rm}")),
                );
            }
            StateValue::Object(m)
        }
        "console" => {
            let mut m = BTreeMap::new();
            for cm in ["log", "warn", "error", "info", "debug"] {
                m.insert(
                    cm.into(),
                    StateValue::Text(format!("__pn_builtin:console.{cm}")),
                );
            }
            StateValue::Object(m)
        }
        "RegExp"
        | "Object"
        | "Array"
        | "String"
        | "Number"
        | "Boolean"
        | "Date"
        | "Map"
        | "Set"
        | "Error"
        | "TypeError"
        | "RangeError"
        | "URL"
        | "URLSearchParams"
        | "Headers"
        | "Request"
        | "Response"
        | "AbortController"
        | "AbortSignal"
        | "fetch"
        | "TextEncoder"
        | "TextDecoder"
        | "ArrayBuffer"
        | "Uint8Array"
        | "DataView"
        | "Buffer"
        | "ReadableStream"
        | "WritableStream"
        | "TransformStream"
        | "EventEmitter"
        | "Promise"
        | "ResizeObserver"
        | "IntersectionObserver"
        | "MutationObserver"
        | "getSelection"
        | "requestAnimationFrame"
        | "cancelAnimationFrame"
        | "matchMedia"
        | "getComputedStyle"
        | "Function"
        | "queueMicrotask"
        | "setTimeout"
        | "clearTimeout"
        | "clearInterval"
        | "encodeURIComponent"
        | "decodeURIComponent"
        | "parseInt"
        | "parseFloat"
        | "isNaN"
        | "isFinite" => StateValue::Text(format!("__pn_builtin:{name}")),
        "document" => pingnative_runtime::browser::aot_document_handle(),
        _ => StateValue::Null,
    }
}

fn eval_js_expr_in(
    expr: &JsExpr,
    bundle: &JsAotBundle,
    frame: &mut EvalFrame,
) -> Result<StateValue, StateValue> {
    if frame.expr_depth >= MAX_JS_EVAL_EXPR_DEPTH {
        return Err(StateValue::Text(
            "Maximum expression evaluation depth exceeded".into(),
        ));
    }
    frame.expr_depth += 1;
    let res = eval_js_expr_inner(expr, bundle, frame);
    frame.expr_depth -= 1;
    res
}

fn eval_js_expr_inner(
    expr: &JsExpr,
    bundle: &JsAotBundle,
    frame: &mut EvalFrame,
) -> Result<StateValue, StateValue> {
    match expr {
        JsExpr::Lit(v) => Ok(v.clone()),
        JsExpr::Regex { pattern, flags } => {
            let mut map = BTreeMap::new();
            map.insert("__rx_pat".into(), StateValue::Text(pattern.clone()));
            map.insert("__rx_flags".into(), StateValue::Text(flags.clone()));
            Ok(StateValue::Object(map))
        }
        JsExpr::Var(name) => {
            if let Some(v) = frame.get_var(name) {
                Ok(v)
            } else if let Some(fid) = bundle.functions.iter().position(|f| f.name == *name) {
                Ok(encode_fn_val(fid))
            } else {
                Ok(js_global_var(name))
            }
        }
        JsExpr::FnRef(id) => Ok(encode_fn_val_in(*id, frame.scope_id)),
        JsExpr::PostfixUpdate { var, inc } => {
            let cur = frame.get_var(var).unwrap_or(StateValue::Null).as_i64();
            let next = if *inc { cur + 1 } else { cur - 1 };
            frame.set_var(var, StateValue::Int(next));
            Ok(StateValue::Int(cur))
        }
        JsExpr::UnaryBitNot(inner) => {
            let v = eval_js_expr_in(inner, bundle, frame)?;
            Ok(StateValue::Int((!(v.as_i64() as i32)) as i64))
        }
        JsExpr::Assign { target, op, value } => {
            let rhs = eval_js_expr_in(value, bundle, frame)?;
            match target.as_ref() {
                JsExpr::Var(name) => {
                    let cur = frame.get_var(name).unwrap_or(StateValue::Null);
                    let next = apply_assign_op(&cur, *op, &rhs);
                    let next_alias = if *op == JsAssignOp::Set
                        && matches!(next, StateValue::Object(_) | StateValue::Array(_))
                        && is_js_date_object(&next).is_none()
                    {
                        resolve_expr_alias(value, bundle, frame)
                    } else {
                        None
                    };
                    frame.set_var(name, next.clone());
                    if let Some(al) = next_alias {
                        frame.set_var_alias(name, al);
                    }
                    Ok(next)
                }
                _ => {
                    if let Some(al) = resolve_expr_alias(target, bundle, frame) {
                        let next = if *op == JsAssignOp::Set {
                            rhs
                        } else {
                            let cur = {
                                let scopes = frame.scopes.borrow();
                                scopes
                                    .get(al.scope)
                                    .and_then(|s| s.vars.get(&al.root))
                                    .map(|v| read_path_in_val(v, &al.path))
                                    .unwrap_or(StateValue::Null)
                            };
                            apply_assign_op(&cur, *op, &rhs)
                        };
                        frame.write_alias_path(&al, JsAssignOp::Set, &next);
                        Ok(next)
                    } else {
                        Ok(rhs)
                    }
                }
            }
        }
        JsExpr::UnaryNot(inner) => Ok(StateValue::Bool(
            !eval_js_expr_in(inner, bundle, frame)?.as_bool(),
        )),
        JsExpr::UnaryNeg(inner) => {
            let v = eval_js_expr_in(inner, bundle, frame)?;
            Ok(if let Some(ms) = is_js_date_object(&v) {
                StateValue::Int(-ms)
            } else {
                match v {
                    StateValue::Float(f) => StateValue::Float(-f),
                    other => StateValue::Int(-other.as_i64()),
                }
            })
        }
        JsExpr::UnaryPlus(inner) => {
            let v = eval_js_expr_in(inner, bundle, frame)?;
            Ok(if let Some(ms) = is_js_date_object(&v) {
                StateValue::Int(ms)
            } else {
                match v {
                    StateValue::Int(_) | StateValue::Float(_) => v,
                    StateValue::Bool(b) => StateValue::Int(if b { 1 } else { 0 }),
                    StateValue::Null => StateValue::Int(0),
                    StateValue::Text(t) => t
                        .trim()
                        .parse::<f64>()
                        .map(|f| {
                            if f.fract() == 0.0 {
                                StateValue::Int(f as i64)
                            } else {
                                StateValue::Float(f)
                            }
                        })
                        .unwrap_or(StateValue::Int(0)),
                    other => StateValue::Int(other.as_i64()),
                }
            })
        }
        JsExpr::UnaryTypeof(inner) => {
            let v = eval_js_expr_in(inner, bundle, frame)?;
            if is_callable_val(&v) {
                Ok(StateValue::Text("function".into()))
            } else {
                Ok(StateValue::Text(js_typeof(&v).into()))
            }
        }
        JsExpr::UnaryAwait(inner) => {
            let v = eval_js_expr_in(inner, bundle, frame)?;
            if let StateValue::Object(ref m) = v {
                if m.get("__type").is_some_and(|t| t.display() == "Promise")
                    && m.get("__status").is_some_and(|s| s.display() == "rejected")
                {
                    return Err(m.get("__value").cloned().unwrap_or(StateValue::Null));
                }
            }
            Ok(unwrap_promise_val(&v))
        }
        JsExpr::Seq(items) => {
            let mut last = StateValue::Null;
            for item in items {
                last = eval_js_expr_in(item, bundle, frame)?;
            }
            Ok(last)
        }
        JsExpr::Binary { op, left, right } => {
            if *op == JsBinOp::And {
                let l = eval_js_expr_in(left, bundle, frame)?;
                return if !l.as_bool() {
                    Ok(l)
                } else {
                    eval_js_expr_in(right, bundle, frame)
                };
            }
            if *op == JsBinOp::Or {
                let l = eval_js_expr_in(left, bundle, frame)?;
                return if l.as_bool() {
                    Ok(l)
                } else {
                    eval_js_expr_in(right, bundle, frame)
                };
            }
            if *op == JsBinOp::Nullish {
                let l = eval_js_expr_in(left, bundle, frame)?;
                return if matches!(l, StateValue::Null) {
                    eval_js_expr_in(right, bundle, frame)
                } else {
                    Ok(l)
                };
            }
            if *op == JsBinOp::InstanceOf {
                let l = eval_js_expr_in(left, bundle, frame)?;
                if let JsExpr::Var(cname) = right.as_ref() {
                    let ok = match cname.as_str() {
                        "Date" => is_js_date_object(&l).is_some(),
                        "Array" => matches!(l, StateValue::Array(_)),
                        "RegExp" => {
                            matches!(&l, StateValue::Object(m) if m.contains_key("__rx_pat"))
                        }
                        "Function" => is_callable_val(&l),
                        "URL" | "URLSearchParams" | "Headers" | "Request" | "Response"
                        | "AbortController" | "AbortSignal" | "ArrayBuffer" | "Uint8Array"
                        | "DataView" | "Buffer" | "ReadableStream" | "WritableStream"
                        | "TransformStream" | "Promise" | "Map" | "Set" => {
                            l.get_prop("__type").display() == *cname
                                || l.get_prop("__cls").display() == *cname
                        }
                        "Error" | "TypeError" | "RangeError" => {
                            let n = l.get_prop("name").display();
                            n == *cname
                                || n == "Error"
                                || n == "TypeError"
                                || n == "RangeError"
                                || l.get_prop("__cls").display() == *cname
                        }
                        _ => matches!(
                            l.get_prop("__cls"),
                            StateValue::Text(ref t) if t == cname
                        ),
                    };
                    return Ok(StateValue::Bool(ok));
                }
                return Ok(StateValue::Bool(false));
            }
            if *op == JsBinOp::In {
                let l = eval_js_expr_in(left, bundle, frame)?;
                let r = eval_js_expr_in(right, bundle, frame)?;
                return Ok(StateValue::Bool(match r {
                    StateValue::Object(m) => m.contains_key(&l.display()),
                    StateValue::Array(a) => {
                        let i = l.as_i64();
                        i >= 0 && (i as usize) < a.len()
                    }
                    _ => false,
                }));
            }
            let l = eval_js_expr_in(left, bundle, frame)?;
            let r = eval_js_expr_in(right, bundle, frame)?;
            Ok(apply_js_binop(op.clone(), &l, &r))
        }
        JsExpr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            if eval_js_expr_in(cond, bundle, frame)?.as_bool() {
                eval_js_expr_in(then_expr, bundle, frame)
            } else {
                eval_js_expr_in(else_expr, bundle, frame)
            }
        }
        JsExpr::Array(items) => {
            let mut out = Vec::new();
            for item in items {
                match item {
                    JsArrayItem::Val(e) => out.push(eval_js_expr_in(e, bundle, frame)?),
                    JsArrayItem::Spread(e) => {
                        out.extend_from_slice(eval_js_expr_in(e, bundle, frame)?.items());
                    }
                }
            }
            Ok(StateValue::Array(out))
        }
        JsExpr::Object(entries) => {
            let mut map = BTreeMap::new();
            for entry in entries {
                match entry {
                    JsObjItem::Prop { key, val } => {
                        map.insert(key.clone(), eval_js_expr_in(val, bundle, frame)?);
                    }
                    JsObjItem::Computed { key, val } => {
                        let k = eval_js_expr_in(key, bundle, frame)?.display();
                        let v = eval_js_expr_in(val, bundle, frame)?;
                        map.insert(k, v);
                    }
                    JsObjItem::Spread(e) => {
                        if let StateValue::Object(other) = eval_js_expr_in(e, bundle, frame)? {
                            for (k, v) in other {
                                map.insert(k, v);
                            }
                        }
                    }
                }
            }
            Ok(StateValue::Object(map))
        }
        JsExpr::Template(segs) => {
            let mut out = String::new();
            for seg in segs {
                match seg {
                    JsTemplateSeg::Lit(s) => out.push_str(s),
                    JsTemplateSeg::Expr(e) => {
                        out.push_str(&eval_js_expr_in(e, bundle, frame)?.display());
                    }
                }
            }
            Ok(StateValue::Text(out))
        }
        JsExpr::Prop { target, prop } => {
            if let JsExpr::Var(ns) = target.as_ref() {
                if ns == "crypto" && matches!(prop.as_str(), "randomUUID" | "getRandomValues") {
                    return Ok(StateValue::Text(format!("__pn_builtin:crypto.{prop}")));
                }
                if ns == "Reflect"
                    && matches!(
                        prop.as_str(),
                        "apply"
                            | "construct"
                            | "ownKeys"
                            | "get"
                            | "set"
                            | "has"
                            | "deleteProperty"
                            | "getPrototypeOf"
                            | "setPrototypeOf"
                    )
                {
                    return Ok(StateValue::Text(format!("__pn_builtin:Reflect.{prop}")));
                }
                if ns == "Buffer"
                    && matches!(
                        prop.as_str(),
                        "from" | "alloc" | "allocUnsafe" | "concat" | "isBuffer" | "byteLength"
                    )
                {
                    return Ok(StateValue::Text(format!("__pn_builtin:Buffer.{prop}")));
                }
                if ns == "ArrayBuffer" && prop == "isView" {
                    return Ok(StateValue::Text("__pn_builtin:ArrayBuffer.isView".into()));
                }
                if ns == "AbortSignal" && prop == "abort" {
                    return Ok(StateValue::Text("__pn_builtin:AbortSignal.abort".into()));
                }
                if ns == "Promise"
                    && matches!(
                        prop.as_str(),
                        "resolve" | "reject" | "all" | "allSettled" | "race"
                    )
                {
                    return Ok(StateValue::Text(format!("__pn_builtin:Promise.{prop}")));
                }
            }
            if let JsExpr::Prop {
                target: proto_owner,
                prop: proto_kw,
            } = target.as_ref()
            {
                if proto_kw == "prototype" {
                    if let JsExpr::Var(owner) = proto_owner.as_ref() {
                        if let Some(mid) = bundle
                            .classes
                            .get(owner)
                            .and_then(|c| c.methods.get(prop))
                            .copied()
                        {
                            return Ok(encode_fn_val(mid));
                        }
                        if owner == "Function" && matches!(prop.as_str(), "apply" | "call" | "bind")
                        {
                            return Ok(StateValue::Text(format!("__pn_builtin:Function.{prop}")));
                        }
                        if owner == "Date" && prop == "toISOString" {
                            return Ok(StateValue::Text("__pn_builtin:Date.toISOString".into()));
                        }
                        if owner == "Object" && prop == "hasOwnProperty" {
                            return Ok(StateValue::Text("__pn_builtin:Object.hasOwn".into()));
                        }
                        if owner == "Object" && (prop == "valueOf" || prop == "toString") {
                            return Ok(StateValue::Text(format!("__pn_builtin:Object.{prop}")));
                        }
                        if owner == "Array" && (prop == "slice" || prop == "push") {
                            return Ok(StateValue::Text(format!("__pn_builtin:Array.{prop}")));
                        }
                        if owner == "String"
                            && matches!(prop.as_str(), "slice" | "split" | "replace" | "match")
                        {
                            return Ok(StateValue::Text(format!("__pn_builtin:str.{prop}")));
                        }
                    }
                }
            }
            if let JsExpr::Array(elems) = target.as_ref() {
                if elems.is_empty() && (prop == "slice" || prop == "push") {
                    return Ok(StateValue::Text(format!("__pn_builtin:Array.{prop}")));
                }
            }
            let tgt = eval_js_expr_in(target, bundle, frame)?;
            if let Some(bv) = pingnative_runtime::browser::aot_browser_prop(&tgt, prop) {
                return Ok(bv);
            }
            if matches!(tgt, StateValue::Null) {
                return Ok(StateValue::Null);
            }
            if let Some(fid) = decode_fn_val(&tgt) {
                if let Some(pv) = bundle.fn_props.get(&(fid, prop.clone())) {
                    return Ok(pv.clone());
                }
                if prop == "prototype" {
                    let mut p = BTreeMap::new();
                    p.insert("__pn_proto_of".into(), StateValue::Int(fid as i64));
                    if let Some((cname, cdef)) =
                        bundle.classes.iter().find(|(_, c)| c.ctor_fn == Some(fid))
                    {
                        p.insert("__cls".into(), StateValue::Text(cname.clone()));
                        for (mname, mid) in &cdef.methods {
                            p.insert(mname.clone(), encode_fn_val(*mid));
                        }
                    }
                    return Ok(StateValue::Object(p));
                }
            }
            if matches!(&tgt, StateValue::Text(t) if t == "__pn_builtin:Uint8Array" || t == "__pn_builtin:Buffer" || t == "__pn_builtin:Function")
                && prop == "prototype"
            {
                let mut p = BTreeMap::new();
                p.insert("__pn_builtin_proto".into(), tgt.clone());
                if tgt == StateValue::Text("__pn_builtin:Function".into()) {
                    p.insert(
                        "apply".into(),
                        StateValue::Text("__pn_builtin:Function.apply".into()),
                    );
                    p.insert(
                        "call".into(),
                        StateValue::Text("__pn_builtin:Function.call".into()),
                    );
                }
                return Ok(StateValue::Object(p));
            }
            if let StateValue::Object(m) = &tgt {
                if let Some(getter) = m.get(&format!("__pn_get_{prop}")) {
                    if is_callable_val(getter) {
                        if let Ok((gv, _)) =
                            invoke_callable_val(bundle, frame, getter, tgt.clone(), &[], 1)
                        {
                            return Ok(gv);
                        }
                    }
                }
                if let Some(StateValue::Text(cname)) = m.get("__cls") {
                    if let Some(mid) = bundle
                        .classes
                        .get(cname)
                        .and_then(|c| c.methods.get(prop))
                        .copied()
                    {
                        if !m.contains_key(prop) {
                            return Ok(encode_fn_val(mid));
                        }
                    }
                }
            }
            if prop == "constructor" {
                if is_js_date_object(&tgt).is_some() {
                    return Ok(StateValue::Text("__pn_builtin:Date".into()));
                }
                return Ok(match &tgt {
                    StateValue::Array(_) => StateValue::Text("__pn_builtin:Array".into()),
                    StateValue::Text(_) => StateValue::Text("__pn_builtin:String".into()),
                    StateValue::Int(_) | StateValue::Float(_) => {
                        StateValue::Text("__pn_builtin:Number".into())
                    }
                    StateValue::Bool(_) => StateValue::Text("__pn_builtin:Boolean".into()),
                    StateValue::Object(m) if m.contains_key("__rx_pat") => {
                        StateValue::Text("__pn_builtin:RegExp".into())
                    }
                    StateValue::Object(_) => StateValue::Text("__pn_builtin:Object".into()),
                    StateValue::Null => StateValue::Null,
                });
            }
            if (prop == "valueOf" || prop == "toString")
                && matches!(&tgt, StateValue::Object(m) if !m.contains_key(prop))
                && is_js_date_object(&tgt).is_none()
            {
                return Ok(StateValue::Text(format!("__pn_builtin:Object.{prop}")));
            }
            if prop == "length" {
                return Ok(StateValue::Int(match &tgt {
                    StateValue::Text(s) => s.chars().count() as i64,
                    StateValue::Array(a) => a.len() as i64,
                    _ => tgt.get_prop("length").as_i64(),
                }));
            }
            if prop == "size" {
                if let StateValue::Object(m) = &tgt {
                    if let Some(StateValue::Array(items)) = m.get("__items") {
                        return Ok(StateValue::Int(items.len() as i64));
                    }
                    if let Some(StateValue::Object(entries)) = m.get("__map") {
                        return Ok(StateValue::Int(entries.len() as i64));
                    }
                }
            }
            if matches!(tgt, StateValue::Text(_))
                && matches!(
                    prop.as_str(),
                    "trim"
                        | "trimStart"
                        | "trimEnd"
                        | "toLowerCase"
                        | "toUpperCase"
                        | "toLocaleLowerCase"
                        | "toLocaleUpperCase"
                        | "includes"
                        | "startsWith"
                        | "endsWith"
                        | "indexOf"
                        | "split"
                        | "slice"
                        | "substring"
                        | "replace"
                        | "replaceAll"
                        | "match"
                        | "padStart"
                        | "padEnd"
                        | "repeat"
                        | "charAt"
                        | "charCodeAt"
                        | "at"
                )
            {
                return Ok(StateValue::Text(format!("__pn_builtin:str.{prop}")));
            }
            if matches!(tgt, StateValue::Array(_))
                && matches!(
                    prop.as_str(),
                    "push"
                        | "pop"
                        | "slice"
                        | "concat"
                        | "join"
                        | "includes"
                        | "indexOf"
                        | "reverse"
                        | "flat"
                        | "map"
                        | "filter"
                        | "reduce"
                        | "find"
                        | "findIndex"
                        | "some"
                        | "every"
                        | "forEach"
                        | "sort"
                        | "at"
                )
            {
                return Ok(StateValue::Text(format!("__pn_builtin:arr.{prop}")));
            }
            Ok(read_prop_proto(&tgt, prop))
        }
        JsExpr::Index { target, index } => {
            let tgt = eval_js_expr_in(target, bundle, frame)?;
            let idx = eval_js_expr_in(index, bundle, frame)?;
            Ok(match idx {
                StateValue::Text(k) => tgt.get_prop(&k),
                other => {
                    let i = other.as_i64();
                    if i < 0 {
                        StateValue::Null
                    } else if let StateValue::Text(s) = &tgt {
                        s.chars()
                            .nth(i as usize)
                            .map(|c| StateValue::Text(c.to_string()))
                            .unwrap_or(StateValue::Null)
                    } else {
                        tgt.get_index(i as usize)
                    }
                }
            })
        }
        JsExpr::New { class_name, args } => {
            let mut eval_args = Vec::with_capacity(args.len());
            for a in args {
                eval_args.push(eval_js_expr_in(a, bundle, frame)?);
            }
            match class_name.as_str() {
                "Set" => {
                    let mut uniq = Vec::new();
                    if let Some(first) = eval_args.first() {
                        for it in first.items() {
                            if !uniq.contains(it) {
                                uniq.push(it.clone());
                            }
                        }
                    }
                    let mut m = BTreeMap::new();
                    m.insert("__type".into(), StateValue::Text("Set".into()));
                    m.insert("__items".into(), StateValue::Array(uniq));
                    Ok(StateValue::Object(m))
                }
                "Map" => {
                    let mut entries = BTreeMap::new();
                    if let Some(first) = eval_args.first() {
                        for pair in first.items() {
                            let kv = pair.items();
                            if kv.len() >= 2 {
                                entries.insert(kv[0].display(), kv[1].clone());
                            }
                        }
                    }
                    let mut m = BTreeMap::new();
                    m.insert("__type".into(), StateValue::Text("Map".into()));
                    m.insert("__map".into(), StateValue::Object(entries));
                    Ok(StateValue::Object(m))
                }
                "RegExp" => {
                    let pat = eval_args
                        .first()
                        .map(StateValue::display)
                        .unwrap_or_default();
                    let flags = eval_args
                        .get(1)
                        .map(StateValue::display)
                        .unwrap_or_default();
                    let mut m = BTreeMap::new();
                    m.insert("__rx_pat".into(), StateValue::Text(pat));
                    m.insert("__rx_flags".into(), StateValue::Text(flags));
                    Ok(StateValue::Object(m))
                }
                "URL" => {
                    let raw = eval_args
                        .first()
                        .map(StateValue::display)
                        .unwrap_or_default();
                    let base = eval_args.get(1).map(StateValue::display);
                    js_url_parse_value(&raw, base.as_deref()).map_err(StateValue::Text)
                }
                "URLSearchParams" => Ok(js_url_search_params_new(eval_args.first())),
                "Headers" => Ok(js_headers_new(eval_args.first())),
                "Request" => Ok(js_request_new(eval_args.first(), eval_args.get(1))),
                "Response" => Ok(js_response_new(eval_args.first(), eval_args.get(1))),
                "AbortController" => Ok(js_abort_controller_new()),
                "TextEncoder" => {
                    let mut m = BTreeMap::new();
                    m.insert("__type".into(), StateValue::Text("TextEncoder".into()));
                    m.insert("encoding".into(), StateValue::Text("utf-8".into()));
                    Ok(StateValue::Object(m))
                }
                "TextDecoder" => {
                    let mut m = BTreeMap::new();
                    m.insert("__type".into(), StateValue::Text("TextDecoder".into()));
                    m.insert(
                        "encoding".into(),
                        StateValue::Text(
                            eval_args
                                .first()
                                .map(StateValue::display)
                                .unwrap_or_else(|| "utf-8".into()),
                        ),
                    );
                    Ok(StateValue::Object(m))
                }
                "ArrayBuffer" => Ok(js_array_buffer_new(eval_args.first())),
                "Date" => Ok(js_date_new(&eval_args)),
                "Uint8Array" => Ok(js_uint8_array_new(&eval_args)),
                "DataView" => Ok(js_data_view_new(&eval_args)),
                "Buffer" => Ok(js_buffer_static("from", &eval_args)),
                "ReadableStream" => Ok(js_readable_stream_new(eval_args.first())),
                "WritableStream" => Ok(js_writable_stream_new(eval_args.first())),
                "TransformStream" => Ok(js_transform_stream_new()),
                "ResizeObserver" => {
                    let mut m = BTreeMap::new();
                    m.insert("__type".into(), StateValue::Text("ResizeObserver".into()));
                    if let Some(cb) = eval_args.first() {
                        m.insert("__cb".into(), cb.clone());
                    }
                    m.insert("__observed".into(), StateValue::Array(Vec::new()));
                    Ok(StateValue::Object(m))
                }
                "IntersectionObserver" => {
                    let mut m = BTreeMap::new();
                    m.insert(
                        "__type".into(),
                        StateValue::Text("IntersectionObserver".into()),
                    );
                    if let Some(cb) = eval_args.first() {
                        m.insert("__cb".into(), cb.clone());
                    }
                    m.insert("__observed".into(), StateValue::Array(Vec::new()));
                    Ok(StateValue::Object(m))
                }
                "EventEmitter" => {
                    if let Some(cid) = bundle
                        .classes
                        .get("EventEmitter")
                        .and_then(|c| c.ctor_fn)
                        .or_else(|| {
                            bundle
                                .functions
                                .iter()
                                .position(|f| f.name == "EventEmitter")
                        })
                    {
                        let mut inst = BTreeMap::new();
                        inst.insert("__cls".into(), StateValue::Text("EventEmitter".into()));
                        let obj = StateValue::Object(inst);
                        let (ret, ut) =
                            eval_js_fn_in_frame(bundle, cid, None, obj, &eval_args, frame, 1)?;
                        return Ok(if matches!(ret, StateValue::Object(_)) {
                            ret
                        } else {
                            ut
                        });
                    }
                    let mut m = BTreeMap::new();
                    m.insert("__type".into(), StateValue::Text("EventEmitter".into()));
                    m.insert("_events".into(), StateValue::Object(BTreeMap::new()));
                    Ok(StateValue::Object(m))
                }
                "Promise" => {
                    let mut resolved_val = StateValue::Null;
                    if let Some(exec) = eval_args.first().filter(|v| is_callable_val(v)) {
                        let _ = invoke_callable_val(
                            bundle,
                            frame,
                            exec,
                            StateValue::Null,
                            &[
                                StateValue::Text("__pn_builtin:Promise.resolve".into()),
                                StateValue::Text("__pn_builtin:Promise.reject".into()),
                            ],
                            1,
                        )
                        .map(|(r, _)| {
                            resolved_val = r;
                        });
                    }
                    Ok(make_resolved_promise(resolved_val))
                }
                "Error" | "TypeError" | "RangeError" => {
                    let msg = eval_args
                        .first()
                        .map(StateValue::display)
                        .unwrap_or_default();
                    let mut m = BTreeMap::new();
                    m.insert("name".into(), StateValue::Text(class_name.clone()));
                    m.insert("message".into(), StateValue::Text(msg));
                    Ok(StateValue::Object(m))
                }
                _ => {
                    let mut inst = BTreeMap::new();
                    inst.insert("__cls".into(), StateValue::Text(class_name.clone()));
                    let obj = StateValue::Object(inst);
                    if let Some(cid) = bundle
                        .classes
                        .get(class_name)
                        .and_then(|c| c.ctor_fn)
                        .or_else(|| bundle.functions.iter().position(|f| f.name == *class_name))
                    {
                        let (ret, updated_this) = eval_js_fn_in_frame(
                            bundle,
                            cid,
                            None,
                            obj.clone(),
                            &eval_args,
                            frame,
                            1,
                        )?;
                        return Ok(if matches!(ret, StateValue::Object(_)) {
                            ret
                        } else {
                            updated_this
                        });
                    }
                    Ok(obj)
                }
            }
        }
        JsExpr::NewExpr { callee, args } => {
            let ctor_v = eval_js_expr_in(callee, bundle, frame)?;
            let mut eval_args = Vec::with_capacity(args.len());
            for a in args {
                eval_args.push(eval_js_expr_in(a, bundle, frame)?);
            }
            if matches!(&ctor_v, StateValue::Text(t) if t == "__pn_builtin:Date") {
                return Ok(js_date_new(&eval_args));
            }
            if matches!(&ctor_v, StateValue::Text(t) if t.starts_with("__pn_builtin:")) {
                let (ret, ut) =
                    invoke_callable_val(bundle, frame, &ctor_v, StateValue::Null, &eval_args, 1)?;
                return Ok(if matches!(ret, StateValue::Object(_)) {
                    ret
                } else {
                    ut
                });
            }
            if is_callable_val(&ctor_v) {
                let mut cls_name = "Object".to_string();
                if let Some(fid) = decode_fn_val(&ctor_v) {
                    if let Some((cn, _)) =
                        bundle.classes.iter().find(|(_, c)| c.ctor_fn == Some(fid))
                    {
                        cls_name = cn.clone();
                    } else if let Some(f) = bundle.functions.get(fid) {
                        if !f.name.is_empty() && !f.name.starts_with('<') {
                            cls_name = f.name.clone();
                        }
                    }
                }
                let mut inst = BTreeMap::new();
                inst.insert("__cls".into(), StateValue::Text(cls_name));
                let (ret, ut) = invoke_callable_val(
                    bundle,
                    frame,
                    &ctor_v,
                    StateValue::Object(inst),
                    &eval_args,
                    1,
                )?;
                return Ok(if matches!(ret, StateValue::Object(_)) {
                    ret
                } else {
                    ut
                });
            }
            Ok(StateValue::Object(BTreeMap::new()))
        }
        JsExpr::Call { callee, args } => eval_js_call(callee, args, bundle, frame),
    }
}

fn eval_js_call(
    callee: &JsExpr,
    raw_args: &[JsExpr],
    bundle: &JsAotBundle,
    frame: &mut EvalFrame,
) -> Result<StateValue, StateValue> {
    let mut args = Vec::with_capacity(raw_args.len());
    for a in raw_args {
        args.push(eval_js_expr_in(a, bundle, frame)?);
    }

    match callee {
        JsExpr::FnRef(fid) => eval_js_fn_in_frame_wb(
            bundle,
            *fid,
            Some(frame.scope_id),
            StateValue::Null,
            &args,
            raw_args,
            frame,
            1,
        )
        .map(|(ret, _)| ret),
        JsExpr::Var(name) => match name.as_str() {
            "Symbol" => Ok(StateValue::Text(format!(
                "__pn_sym:{}",
                args.first().map(StateValue::display).unwrap_or_default()
            ))),
            "Number" => Ok(args
                .first()
                .map(|v| {
                    if let Some(ms) = is_js_date_object(v) {
                        StateValue::Int(ms)
                    } else {
                        match v {
                            StateValue::Int(_) | StateValue::Float(_) => v.clone(),
                            other => other
                                .display()
                                .trim()
                                .parse::<f64>()
                                .map(|f| {
                                    if f.fract() == 0.0 {
                                        StateValue::Int(f as i64)
                                    } else {
                                        StateValue::Float(f)
                                    }
                                })
                                .unwrap_or(StateValue::Int(0)),
                        }
                    }
                })
                .unwrap_or(StateValue::Int(0))),
            "String" => Ok(StateValue::Text(
                args.first().map(StateValue::display).unwrap_or_default(),
            )),
            "Boolean" => Ok(StateValue::Bool(
                args.first().is_some_and(StateValue::as_bool),
            )),
            "parseInt" => {
                let s = args.first().map(StateValue::display).unwrap_or_default();
                let radix = args
                    .get(1)
                    .map(StateValue::as_i64)
                    .unwrap_or(10)
                    .clamp(2, 36) as u32;
                let trimmed = s.trim();
                Ok(StateValue::Int(
                    i64::from_str_radix(trimmed, radix).unwrap_or(0),
                ))
            }
            "parseFloat" => {
                let s = args.first().map(StateValue::display).unwrap_or_default();
                Ok(StateValue::Float(s.trim().parse::<f64>().unwrap_or(0.0)))
            }
            "isNaN" => {
                let ok = args
                    .first()
                    .map(|v| {
                        if is_js_date_object(v).is_some() {
                            false
                        } else {
                            match v {
                                StateValue::Float(f) => f.is_nan(),
                                StateValue::Int(_) | StateValue::Bool(_) => false,
                                StateValue::Null => true,
                                other => other.display().trim().parse::<f64>().is_err(),
                            }
                        }
                    })
                    .unwrap_or(true);
                Ok(StateValue::Bool(ok))
            }
            "isFinite" => {
                let ok = args
                    .first()
                    .map(|v| match v {
                        StateValue::Int(_) | StateValue::Bool(_) | StateValue::Null => true,
                        StateValue::Float(f) => f.is_finite(),
                        StateValue::Text(t) => {
                            let tr = t.trim();
                            tr.is_empty() || tr.parse::<f64>().is_ok_and(|f| f.is_finite())
                        }
                        _ => is_js_date_object(v).is_some(),
                    })
                    .unwrap_or(false);
                Ok(StateValue::Bool(ok))
            }
            "encodeURIComponent" => {
                let s = args.first().map(StateValue::display).unwrap_or_default();
                Ok(StateValue::Text(encode_uri_component(&s)))
            }
            "decodeURIComponent" => {
                let s = args.first().map(StateValue::display).unwrap_or_default();
                Ok(StateValue::Text(decode_uri_component(&s)))
            }
            "fetch"
            | "Request"
            | "Response"
            | "Headers"
            | "AbortController"
            | "URL"
            | "URLSearchParams"
            | "TextEncoder"
            | "TextDecoder"
            | "ArrayBuffer"
            | "Uint8Array"
            | "DataView"
            | "Buffer"
            | "ReadableStream"
            | "WritableStream"
            | "TransformStream"
            | "EventEmitter"
            | "queueMicrotask"
            | "setTimeout"
            | "clearTimeout"
            | "clearInterval"
            | "ResizeObserver"
            | "IntersectionObserver"
            | "requestAnimationFrame"
            | "cancelAnimationFrame"
            | "matchMedia"
            | "getComputedStyle" => {
                if name == "AbortController"
                    || name == "URL"
                    || name == "URLSearchParams"
                    || name == "Headers"
                    || name == "Request"
                    || name == "Response"
                    || name == "fetch"
                    || name == "TextEncoder"
                    || name == "TextDecoder"
                    || name == "ArrayBuffer"
                    || name == "Uint8Array"
                    || name == "DataView"
                    || name == "Buffer"
                    || name == "ReadableStream"
                    || name == "WritableStream"
                    || name == "TransformStream"
                    || name == "EventEmitter"
                    || name == "queueMicrotask"
                    || name == "setTimeout"
                    || name == "clearTimeout"
                    || name == "clearInterval"
                    || name == "ResizeObserver"
                    || name == "IntersectionObserver"
                    || name == "MutationObserver"
                    || name == "getSelection"
                    || name == "requestAnimationFrame"
                    || name == "cancelAnimationFrame"
                    || name == "matchMedia"
                    || name == "getComputedStyle"
                {
                    let builtin = StateValue::Text(format!("__pn_builtin:{name}"));
                    return invoke_callable_val(
                        bundle,
                        frame,
                        &builtin,
                        StateValue::Null,
                        &args,
                        1,
                    )
                    .map(|(ret, _)| ret);
                }
                Ok(StateValue::Null)
            }
            _ => {
                if let Some(val) = frame.get_var(name) {
                    if let Some((fid, pscope)) = decode_fn_val_scope(&val) {
                        return eval_js_fn_in_frame_wb(
                            bundle,
                            fid,
                            pscope,
                            StateValue::Null,
                            &args,
                            raw_args,
                            frame,
                            1,
                        )
                        .map(|(ret, _)| ret);
                    }
                    if is_callable_val(&val) {
                        return invoke_callable_val(
                            bundle,
                            frame,
                            &val,
                            StateValue::Null,
                            &args,
                            1,
                        )
                        .map(|(ret, _)| ret);
                    }
                }
                if let Some(fid) = bundle.functions.iter().position(|f| f.name == *name) {
                    return eval_js_fn_in_frame_wb(
                        bundle,
                        fid,
                        None,
                        StateValue::Null,
                        &args,
                        raw_args,
                        frame,
                        1,
                    )
                    .map(|(ret, _)| ret);
                }
                Ok(StateValue::Null)
            }
        },
        JsExpr::Prop { target, prop } => {
            if let JsExpr::Var(ns) = target.as_ref() {
                match (ns.as_str(), prop.as_str()) {
                    ("Math", m) => return Ok(js_math_call(m, &args)),
                    ("Object", "defineProperty")
                    | ("Object", "defineProperties")
                    | ("Object", "setPrototypeOf")
                    | ("Object", "assign") => {
                        let res = js_object_call(prop, &args);
                        if let Some(raw_tgt) = raw_args.first() {
                            assign_target_with_alias(raw_tgt, res.clone(), bundle, frame);
                        }
                        return Ok(res);
                    }
                    ("Object", m) => return Ok(js_object_call(m, &args)),
                    ("Reflect", "apply") => {
                        if let Some(tfn) = args.first() {
                            let this_a = args.get(1).cloned().unwrap_or(StateValue::Null);
                            let call_a =
                                args.get(2).map(|v| v.items().to_vec()).unwrap_or_default();
                            let (ret, ut) = invoke_callable_val(
                                bundle,
                                frame,
                                tfn,
                                this_a.clone(),
                                &call_a,
                                1,
                            )?;
                            if ut != this_a {
                                if let Some(raw_this) = raw_args.get(1) {
                                    assign_target_with_alias(raw_this, ut, bundle, frame);
                                }
                            }
                            return Ok(ret);
                        }
                        return Ok(StateValue::Null);
                    }
                    ("Reflect", "construct") => {
                        if let Some(ctor) = args.first() {
                            let call_a =
                                args.get(1).map(|v| v.items().to_vec()).unwrap_or_default();
                            let (ret, ut) = invoke_callable_val(
                                bundle,
                                frame,
                                ctor,
                                StateValue::Object(BTreeMap::new()),
                                &call_a,
                                1,
                            )?;
                            return Ok(if matches!(ret, StateValue::Object(_)) {
                                ret
                            } else {
                                ut
                            });
                        }
                        return Ok(StateValue::Null);
                    }
                    ("Reflect", m) => return Ok(js_reflect_call(m, &args)),
                    ("Buffer", m) => return Ok(js_buffer_static(m, &args)),
                    ("ArrayBuffer", "isView") => {
                        return Ok(StateValue::Bool(js_array_buffer_is_view(args.first())));
                    }
                    ("Promise", "resolve" | "reject" | "all" | "allSettled" | "race") => {
                        let b = StateValue::Text(format!("__pn_builtin:Promise.{prop}"));
                        return invoke_callable_val(bundle, frame, &b, StateValue::Null, &args, 1)
                            .map(|(r, _)| r);
                    }
                    ("AbortSignal", "abort") => {
                        let b = StateValue::Text("__pn_builtin:AbortSignal.abort".into());
                        return invoke_callable_val(bundle, frame, &b, StateValue::Null, &args, 1)
                            .map(|(r, _)| r);
                    }
                    ("console", "log" | "warn" | "error" | "info" | "debug") => {
                        return Ok(StateValue::Null);
                    }
                    ("performance", "now") => {
                        return Ok(StateValue::Float(js_performance_now_ms()));
                    }
                    ("window" | "globalThis", "matchMedia") => {
                        let q = args.first().map(StateValue::display).unwrap_or_default();
                        return Ok(js_match_media(&q, 1280.0, 800.0));
                    }
                    ("window" | "globalThis", "requestAnimationFrame") => {
                        let b = StateValue::Text("__pn_builtin:requestAnimationFrame".into());
                        return invoke_callable_val(bundle, frame, &b, StateValue::Null, &args, 1)
                            .map(|(r, _)| r);
                    }
                    ("window" | "globalThis", "cancelAnimationFrame") => {
                        return Ok(StateValue::Null);
                    }
                    ("window" | "globalThis", "getComputedStyle") => {
                        return Ok(js_get_computed_style(
                            args.first().unwrap_or(&StateValue::Null),
                        ));
                    }
                    ("String", "fromCharCode") => {
                        let text: String = args
                            .iter()
                            .filter_map(|v| char::from_u32(v.as_i64().max(0) as u32))
                            .collect();
                        return Ok(StateValue::Text(text));
                    }
                    ("Array", "isArray") => {
                        return Ok(StateValue::Bool(matches!(
                            args.first(),
                            Some(StateValue::Array(_))
                        )));
                    }
                    ("Array", "from") => {
                        let arr = js_array_from(args.first().unwrap_or(&StateValue::Null));
                        if let Some(fid) = args.get(1).and_then(decode_fn_val) {
                            let mapped = arr
                                .items()
                                .iter()
                                .enumerate()
                                .map(|(i, x)| {
                                    eval_js_fn_depth(
                                        bundle,
                                        fid,
                                        &[x.clone(), StateValue::Int(i as i64)],
                                        1,
                                    )
                                    .unwrap_or(StateValue::Null)
                                })
                                .collect();
                            return Ok(StateValue::Array(mapped));
                        }
                        return Ok(arr);
                    }
                    ("JSON", "parse") => {
                        let s = args.first().map(StateValue::display).unwrap_or_default();
                        return Ok(parse_json(&s).unwrap_or(StateValue::Null));
                    }
                    ("JSON", "stringify") => {
                        return Ok(StateValue::Text(
                            args.first()
                                .map(stringify_json)
                                .unwrap_or_else(|| "null".into()),
                        ));
                    }
                    ("crypto", "randomUUID") => return Ok(StateValue::Text(random_uuid_v4())),
                    ("crypto", "getRandomValues") => {
                        let filled = js_crypto_get_random_values(
                            args.first().unwrap_or(&StateValue::Int(16)),
                        );
                        if let Some(JsExpr::Var(vname)) = raw_args.first() {
                            frame.set_var(vname, filled.clone());
                        }
                        return Ok(filled);
                    }
                    ("Symbol", "for") => {
                        let k = args.first().map(StateValue::display).unwrap_or_default();
                        return Ok(StateValue::Text(format!("__pn_sym:{k}")));
                    }
                    ("Date", "now") => return Ok(StateValue::Int(js_date_now_ms())),
                    ("Date", "parse") => {
                        let s = args.first().map(StateValue::display).unwrap_or_default();
                        return Ok(js_date_parse_ms(&s)
                            .map(StateValue::Int)
                            .unwrap_or(StateValue::Null));
                    }
                    ("Date", "UTC") => return Ok(StateValue::Int(js_date_utc_ms(&args))),
                    ("Number", "isFinite") => {
                        let ok = matches!(args.first(), Some(StateValue::Int(_)))
                            || matches!(args.first(), Some(StateValue::Float(x)) if x.is_finite());
                        return Ok(StateValue::Bool(ok));
                    }
                    ("Number", "isInteger") => {
                        return Ok(StateValue::Bool(matches!(
                            args.first(),
                            Some(StateValue::Int(_))
                        )));
                    }
                    _ => {}
                }
            }

            let recv = eval_js_expr_in(target, bundle, frame)?;
            if prop == "bind" {
                if let Some((fid, pscope)) = decode_fn_val_scope(&recv) {
                    let mut bound = BTreeMap::new();
                    bound.insert("__pn_bound_fn".into(), StateValue::Int(fid as i64));
                    bound.insert(
                        "__pn_this".into(),
                        args.first().cloned().unwrap_or(StateValue::Null),
                    );
                    bound.insert(
                        "__pn_args".into(),
                        StateValue::Array(if args.len() > 1 {
                            args[1..].to_vec()
                        } else {
                            Vec::new()
                        }),
                    );
                    if let Some(sc) = pscope {
                        bound.insert("__pn_scope".into(), StateValue::Int(sc as i64));
                    }
                    return Ok(StateValue::Object(bound));
                }
            }
            if (prop == "call" || prop == "apply") && is_callable_val(&recv) {
                let this_arg = args.first().cloned().unwrap_or(StateValue::Null);
                let call_args: Vec<StateValue> = if prop == "apply" {
                    args.get(1).map(|a| a.items().to_vec()).unwrap_or_default()
                } else if args.len() > 1 {
                    args[1..].to_vec()
                } else {
                    Vec::new()
                };
                let (ret, updated_this) =
                    invoke_callable_val(bundle, frame, &recv, this_arg.clone(), &call_args, 1)?;
                if updated_this != this_arg {
                    if let Some(raw_this) = raw_args.first() {
                        assign_target_with_alias(raw_this, updated_this, bundle, frame);
                    }
                }
                return Ok(ret);
            }
            if is_js_date_object(&recv).is_some() {
                let (res, updated) = js_date_call(&recv, prop, &args);
                if let Some(next_date) = updated {
                    assign_target_with_alias(target, next_date, bundle, frame);
                }
                return Ok(res);
            }
            // Method call on target value
            if let StateValue::Object(map) = &recv {
                if let Some(StateValue::Text(builtin_ty)) = map.get("__type") {
                    match builtin_ty.as_str() {
                        "URLSearchParams" => {
                            let (ret, next_sp) = js_url_search_params_call(&recv, prop, &args);
                            if let Some(u) = next_sp {
                                assign_target_with_alias(target, u, bundle, frame);
                            }
                            return Ok(ret);
                        }
                        "URL" if prop == "toString" || prop == "toJSON" => {
                            return Ok(recv.get_prop("href"));
                        }
                        "Headers" => {
                            let (ret, next_h) = js_headers_call(&recv, prop, &args);
                            if let Some(u) = next_h {
                                assign_target_with_alias(target, u, bundle, frame);
                            }
                            return Ok(ret);
                        }
                        "AbortController" if prop == "abort" => {
                            let mut sig = match map.get("signal") {
                                Some(StateValue::Object(sm)) => sm.clone(),
                                _ => BTreeMap::new(),
                            };
                            sig.insert("aborted".into(), StateValue::Bool(true));
                            sig.insert(
                                "reason".into(),
                                args.first()
                                    .cloned()
                                    .unwrap_or_else(|| StateValue::Text("AbortError".into())),
                            );
                            let next = recv.clone().with_prop("signal", StateValue::Object(sig));
                            assign_target_with_alias(target, next, bundle, frame);
                            return Ok(StateValue::Null);
                        }
                        "ResizeObserver" => {
                            if prop == "observe" {
                                let tgt = args.first().cloned().unwrap_or(StateValue::Null);
                                let w = match tgt.get_prop("width") {
                                    StateValue::Int(n) => n as f64,
                                    StateValue::Float(f) => f,
                                    _ => 1280.0,
                                };
                                let h = match tgt.get_prop("height") {
                                    StateValue::Int(n) => n as f64,
                                    StateValue::Float(f) => f,
                                    _ => 800.0,
                                };
                                let rect = js_rect_from_bounds(0.0, 0.0, w, h);
                                let mut entry = BTreeMap::new();
                                entry.insert("target".into(), tgt.clone());
                                entry.insert("contentRect".into(), rect);
                                if let Some(cb) = map.get("__cb").filter(|c| is_callable_val(c)) {
                                    let _ = invoke_callable_val(
                                        bundle,
                                        frame,
                                        cb,
                                        recv.clone(),
                                        &[
                                            StateValue::Array(vec![StateValue::Object(entry)]),
                                            recv.clone(),
                                        ],
                                        1,
                                    )?;
                                }
                                let next = recv.clone().with_prop(
                                    "__observed",
                                    recv.get_prop("__observed").push_item(tgt),
                                );
                                assign_target_with_alias(target, next, bundle, frame);
                            } else if prop == "disconnect" {
                                let next = recv
                                    .clone()
                                    .with_prop("__observed", StateValue::Array(Vec::new()));
                                assign_target_with_alias(target, next, bundle, frame);
                            }
                            return Ok(StateValue::Null);
                        }
                        "IntersectionObserver" => {
                            if prop == "observe" {
                                let tgt = args.first().cloned().unwrap_or(StateValue::Null);
                                let rect = js_rect_from_bounds(0.0, 0.0, 1280.0, 800.0);
                                let mut entry = BTreeMap::new();
                                entry.insert("target".into(), tgt);
                                entry.insert("isIntersecting".into(), StateValue::Bool(true));
                                entry.insert("intersectionRatio".into(), StateValue::Float(1.0));
                                entry.insert("boundingClientRect".into(), rect);
                                if let Some(cb) = map.get("__cb").filter(|c| is_callable_val(c)) {
                                    let _ = invoke_callable_val(
                                        bundle,
                                        frame,
                                        cb,
                                        recv.clone(),
                                        &[
                                            StateValue::Array(vec![StateValue::Object(entry)]),
                                            recv.clone(),
                                        ],
                                        1,
                                    )?;
                                }
                            }
                            return Ok(StateValue::Null);
                        }
                        "CSSStyleDeclaration" if prop == "getPropertyValue" => {
                            if let Some(bv) =
                                pingnative_runtime::browser::aot_browser_method(&recv, prop, &args)
                            {
                                return Ok(bv);
                            }
                            let k = args.first().map(StateValue::display).unwrap_or_default();
                            return Ok(recv.get_prop(&k));
                        }
                        "Document"
                        | "Element"
                        | "Text"
                        | "DocumentFragment"
                        | "DOMTokenList"
                        | "CSSStyleDeclaration"
                        | "MutationObserver" => {
                            if let Some(bv) =
                                pingnative_runtime::browser::aot_browser_method(&recv, prop, &args)
                            {
                                return Ok(bv);
                            }
                        }
                        "MediaQueryList"
                            if prop == "addEventListener"
                                || prop == "removeEventListener"
                                || prop == "addListener"
                                || prop == "removeListener" =>
                        {
                            return Ok(StateValue::Null);
                        }
                        "Response" => {
                            let ret = js_response_call(&recv, prop);
                            return Ok(make_resolved_promise(ret));
                        }
                        "TextEncoder" if prop == "encode" => {
                            let bytes = TextEncoder::encode(
                                &args.first().map(StateValue::display).unwrap_or_default(),
                            );
                            return Ok(make_uint8_vec_val(bytes));
                        }
                        "TextDecoder" if prop == "decode" => {
                            let raw = args
                                .first()
                                .map(pingnative_runtime::web_apis::extract_byte_vec)
                                .unwrap_or_default();
                            return Ok(StateValue::Text(TextDecoder::decode(&raw)));
                        }
                        "DataView" => {
                            let (ret, upd) = js_data_view_call(&recv, prop, &args);
                            if let Some(u) = upd {
                                assign_target_with_alias(target, u, bundle, frame);
                            }
                            return Ok(ret);
                        }
                        "Uint8Array" | "Buffer" => {
                            if prop == "forEach" {
                                if let Some(cb) = args.first().filter(|v| is_callable_val(v)) {
                                    for (i, b) in
                                        pingnative_runtime::web_apis::extract_byte_vec(&recv)
                                            .into_iter()
                                            .enumerate()
                                    {
                                        let _ = invoke_callable_val(
                                            bundle,
                                            frame,
                                            cb,
                                            StateValue::Null,
                                            &[
                                                StateValue::Int(b as i64),
                                                StateValue::Int(i as i64),
                                                recv.clone(),
                                            ],
                                            1,
                                        )?;
                                    }
                                }
                                return Ok(StateValue::Null);
                            }
                            let (ret, upd) = js_bytes_method(&recv, builtin_ty, prop, &args);
                            if let Some(u) = upd {
                                assign_target_with_alias(target, u, bundle, frame);
                            }
                            return Ok(ret);
                        }
                        "ReadableStream"
                        | "ReadableStreamReader"
                        | "WritableStream"
                        | "WritableStreamWriter" => {
                            let (ret, upd) = js_stream_call(&recv, prop, &args);
                            if let Some(u) = upd {
                                assign_target_with_alias(target, u, bundle, frame);
                            }
                            return Ok(
                                if matches!(
                                    prop.as_str(),
                                    "read" | "write" | "close" | "cancel" | "abort"
                                ) {
                                    make_resolved_promise(ret)
                                } else {
                                    ret
                                },
                            );
                        }
                        "EventEmitter" => {
                            if prop == "on" || prop == "addListener" || prop == "once" {
                                let ev = args.first().map(StateValue::display).unwrap_or_default();
                                if let Some(cb) = args.get(1) {
                                    let mut evs = match map.get("_events") {
                                        Some(StateValue::Object(em)) => em.clone(),
                                        _ => BTreeMap::new(),
                                    };
                                    let next_arr = evs
                                        .get(&ev)
                                        .cloned()
                                        .unwrap_or_else(|| StateValue::Array(Vec::new()))
                                        .push_item(cb.clone());
                                    evs.insert(ev, next_arr);
                                    let next =
                                        recv.clone().with_prop("_events", StateValue::Object(evs));
                                    assign_target_with_alias(target, next.clone(), bundle, frame);
                                    return Ok(next);
                                }
                                return Ok(recv.clone());
                            }
                            if prop == "emit" {
                                let ev = args.first().map(StateValue::display).unwrap_or_default();
                                let call_a: Vec<StateValue> = if args.len() > 1 {
                                    args[1..].to_vec()
                                } else {
                                    Vec::new()
                                };
                                let listeners = map
                                    .get("_events")
                                    .and_then(|e| match e {
                                        StateValue::Object(em) => em.get(&ev),
                                        _ => None,
                                    })
                                    .map(|v| v.items().to_vec())
                                    .unwrap_or_default();
                                for cb in &listeners {
                                    if is_callable_val(cb) {
                                        let _ = invoke_callable_val(
                                            bundle,
                                            frame,
                                            cb,
                                            recv.clone(),
                                            &call_a,
                                            1,
                                        )?;
                                    }
                                }
                                return Ok(StateValue::Bool(!listeners.is_empty()));
                            }
                            if prop == "removeAllListeners" {
                                let next = recv
                                    .clone()
                                    .with_prop("_events", StateValue::Object(BTreeMap::new()));
                                assign_target_with_alias(target, next.clone(), bundle, frame);
                                return Ok(next);
                            }
                        }
                        "Promise" => {
                            let val = map.get("__value").cloned().unwrap_or(StateValue::Null);
                            let rejected = map
                                .get("__status")
                                .is_some_and(|s| s.display() == "rejected");
                            match prop.as_str() {
                                "then" => {
                                    if !rejected {
                                        if let Some(cb) =
                                            args.first().filter(|v| is_callable_val(v))
                                        {
                                            let (next_v, _) = invoke_callable_val(
                                                bundle,
                                                frame,
                                                cb,
                                                StateValue::Null,
                                                &[val],
                                                1,
                                            )?;
                                            return Ok(make_resolved_promise(next_v));
                                        }
                                    }
                                    return Ok(recv.clone());
                                }
                                "catch" => {
                                    if rejected {
                                        if let Some(cb) =
                                            args.first().filter(|v| is_callable_val(v))
                                        {
                                            let (next_v, _) = invoke_callable_val(
                                                bundle,
                                                frame,
                                                cb,
                                                StateValue::Null,
                                                &[val],
                                                1,
                                            )?;
                                            return Ok(make_resolved_promise(next_v));
                                        }
                                    }
                                    return Ok(recv.clone());
                                }
                                "finally" => {
                                    if let Some(cb) = args.first().filter(|v| is_callable_val(v)) {
                                        let _ = invoke_callable_val(
                                            bundle,
                                            frame,
                                            cb,
                                            StateValue::Null,
                                            &[],
                                            1,
                                        )?;
                                    }
                                    return Ok(recv.clone());
                                }
                                _ => {}
                            }
                        }
                        _ => {}
                    }
                }
                if let Some(StateValue::Text(cls_name)) = map.get("__cls") {
                    if let Some(mid) = bundle
                        .classes
                        .get(cls_name)
                        .and_then(|c| c.methods.get(prop))
                        .copied()
                    {
                        let (res, updated_this) =
                            eval_js_fn_in_frame(bundle, mid, None, recv.clone(), &args, frame, 1)?;
                        assign_target_with_alias(target, updated_this, bundle, frame);
                        return Ok(res);
                    }
                }
                if let (Some(StateValue::Text(pat)), Some(StateValue::Text(flags))) =
                    (map.get("__rx_pat"), map.get("__rx_flags"))
                {
                    if prop == "test" {
                        let s = args.first().map(StateValue::display).unwrap_or_default();
                        return Ok(StateValue::Bool(js_regex_test(pat, flags, &s)));
                    }
                    if prop == "exec" {
                        let s = args.first().map(StateValue::display).unwrap_or_default();
                        return Ok(js_regex_exec(pat, flags, &s));
                    }
                }
                if map.get("__type").is_some_and(|t| t.display() == "Set") {
                    let mut items = map
                        .get("__items")
                        .map(|v| v.items().to_vec())
                        .unwrap_or_default();
                    let val0 = args.first().cloned().unwrap_or(StateValue::Null);
                    match prop.as_str() {
                        "has" => return Ok(StateValue::Bool(items.contains(&val0))),
                        "add" => {
                            if !items.contains(&val0) {
                                items.push(val0);
                            }
                            let updated = recv.with_prop("__items", StateValue::Array(items));
                            assign_target_with_alias(target, updated.clone(), bundle, frame);
                            return Ok(updated);
                        }
                        "delete" => {
                            let before = items.len();
                            items.retain(|x| x != &val0);
                            let updated =
                                recv.with_prop("__items", StateValue::Array(items.clone()));
                            assign_target_with_alias(target, updated, bundle, frame);
                            return Ok(StateValue::Bool(items.len() < before));
                        }
                        "clear" => {
                            let updated = recv.with_prop("__items", StateValue::Array(Vec::new()));
                            assign_target_with_alias(target, updated, bundle, frame);
                            return Ok(StateValue::Null);
                        }
                        "keys" | "values" => return Ok(StateValue::Array(items)),
                        "entries" => {
                            return Ok(StateValue::Array(
                                items
                                    .into_iter()
                                    .map(|x| StateValue::Array(vec![x.clone(), x]))
                                    .collect(),
                            ));
                        }
                        "forEach" => {
                            if let Some(cb) = args.first().filter(|v| is_callable_val(v)) {
                                for x in &items {
                                    let _ = invoke_callable_val(
                                        bundle,
                                        frame,
                                        cb,
                                        StateValue::Null,
                                        &[x.clone(), x.clone(), recv.clone()],
                                        1,
                                    )?;
                                }
                            }
                            return Ok(StateValue::Null);
                        }
                        _ => {}
                    }
                }
                if map.get("__type").is_some_and(|t| t.display() == "Map") {
                    let mut inner = match map.get("__map") {
                        Some(StateValue::Object(m)) => m.clone(),
                        _ => BTreeMap::new(),
                    };
                    let key0 = args.first().map(StateValue::display).unwrap_or_default();
                    match prop.as_str() {
                        "has" => return Ok(StateValue::Bool(inner.contains_key(&key0))),
                        "get" => return Ok(inner.get(&key0).cloned().unwrap_or(StateValue::Null)),
                        "set" => {
                            let val1 = args.get(1).cloned().unwrap_or(StateValue::Null);
                            inner.insert(key0, val1);
                            let updated = recv.with_prop("__map", StateValue::Object(inner));
                            assign_target_with_alias(target, updated.clone(), bundle, frame);
                            return Ok(updated);
                        }
                        "delete" => {
                            let removed = inner.remove(&key0).is_some();
                            let updated = recv.with_prop("__map", StateValue::Object(inner));
                            assign_target_with_alias(target, updated, bundle, frame);
                            return Ok(StateValue::Bool(removed));
                        }
                        "clear" => {
                            let updated =
                                recv.with_prop("__map", StateValue::Object(BTreeMap::new()));
                            assign_target_with_alias(target, updated, bundle, frame);
                            return Ok(StateValue::Null);
                        }
                        "keys" => {
                            return Ok(StateValue::Array(
                                inner.keys().cloned().map(StateValue::Text).collect(),
                            ));
                        }
                        "values" => {
                            return Ok(StateValue::Array(inner.values().cloned().collect()));
                        }
                        "entries" => {
                            return Ok(StateValue::Array(
                                inner
                                    .into_iter()
                                    .map(|(k, v)| StateValue::Array(vec![StateValue::Text(k), v]))
                                    .collect(),
                            ));
                        }
                        "forEach" => {
                            if let Some(cb) = args.first().filter(|v| is_callable_val(v)) {
                                for (k, v) in &inner {
                                    let _ = invoke_callable_val(
                                        bundle,
                                        frame,
                                        cb,
                                        StateValue::Null,
                                        &[v.clone(), StateValue::Text(k.clone()), recv.clone()],
                                        1,
                                    )?;
                                }
                            }
                            return Ok(StateValue::Null);
                        }
                        _ => {}
                    }
                }
            }

            match &recv {
                StateValue::Array(arr) => {
                    eval_array_method(arr, prop, &args, target, frame, bundle)
                }
                StateValue::Text(s) => eval_string_method_in(s, prop, &args, bundle, frame),
                StateValue::Int(n) => Ok(eval_number_method(*n as f64, prop, &args)),
                StateValue::Float(f) => Ok(eval_number_method(*f, prop, &args)),
                other => {
                    let prop_val = read_prop_proto(other, prop);
                    if is_callable_val(&prop_val) {
                        return invoke_callable_val(
                            bundle,
                            frame,
                            &prop_val,
                            other.clone(),
                            &args,
                            1,
                        )
                        .map(|(ret, updated_t)| {
                            if matches!(updated_t, StateValue::Object(_)) {
                                assign_target_with_alias(target, updated_t, bundle, frame);
                            }
                            ret
                        });
                    }
                    Ok(StateValue::Null)
                }
            }
        }
        other => {
            let v = eval_js_expr_in(other, bundle, frame)?;
            if is_callable_val(&v) {
                invoke_callable_val(bundle, frame, &v, StateValue::Null, &args, 1)
                    .map(|(ret, _)| ret)
            } else {
                Ok(StateValue::Null)
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn eval_js_fn_in_frame_wb(
    bundle: &JsAotBundle,
    fn_id: usize,
    parent_scope: Option<usize>,
    mut this_val: StateValue,
    args: &[StateValue],
    raw_args: &[JsExpr],
    caller: &EvalFrame,
    depth: usize,
) -> Result<(StateValue, StateValue), StateValue> {
    if depth > 64 || caller.call_depth > 96 {
        return Err(StateValue::Text("Maximum recursion depth exceeded".into()));
    }
    let Some(func) = bundle.functions.get(fn_id) else {
        return Ok((StateValue::Null, this_val));
    };
    if matches!(this_val, StateValue::Null) {
        if let Some((cname, _)) = bundle
            .classes
            .iter()
            .find(|(_, c)| c.ctor_fn == Some(fn_id))
        {
            let mut inst = BTreeMap::new();
            inst.insert("__cls".into(), StateValue::Text(cname.clone()));
            this_val = StateValue::Object(inst);
        }
    }
    let mut frame = caller.child_frame(parent_scope);
    frame.decl_var("arguments".into(), StateValue::Array(args.to_vec()));
    for (k, v) in &func.captures {
        frame.decl_var(k.clone(), v.clone());
    }
    if !matches!(this_val, StateValue::Null) {
        frame.decl_var("this".into(), this_val);
    }
    for (idx, param) in func.params.iter().enumerate() {
        let mut arg_val = args.get(idx).cloned().unwrap_or(StateValue::Null);
        if matches!(arg_val, StateValue::Null) {
            if let Some(def) = &param.default {
                arg_val = eval_js_expr_in(def, bundle, &mut frame)?;
            }
        }
        bind_pattern(&param.pattern, &arg_val, bundle, &mut frame);
        if let (JsPattern::Ident(pname), Some(raw_arg)) = (&param.pattern, raw_args.get(idx)) {
            if matches!(arg_val, StateValue::Object(_) | StateValue::Array(_))
                && is_js_date_object(&arg_val).is_none()
            {
                let mut caller_clone = caller.clone();
                if let Some(al) = resolve_expr_alias(raw_arg, bundle, &mut caller_clone) {
                    frame.decl_alias(pname, al);
                }
            }
        }
    }
    if let Some(rest_name) = &func.rest_param {
        let rest_items = if args.len() > func.params.len() {
            args[func.params.len()..].to_vec()
        } else {
            Vec::new()
        };
        frame.decl_var(rest_name.clone(), StateValue::Array(rest_items));
    }

    let ret = match exec_block(&func.body, bundle, &mut frame)? {
        ControlFlow::Return(v) => v,
        _ => StateValue::Null,
    };
    for (idx, param) in func.params.iter().enumerate() {
        if let (JsPattern::Ident(pname), Some(JsExpr::Var(caller_name))) =
            (&param.pattern, raw_args.get(idx))
        {
            if let Some(next_val) = frame.get_var(pname) {
                if matches!(next_val, StateValue::Object(_) | StateValue::Array(_))
                    && args.get(idx) != Some(&next_val)
                {
                    caller.set_var(caller_name, next_val);
                }
            }
        }
    }
    let updated_this = frame.remove_local("this").unwrap_or(StateValue::Null);
    if matches!(ret, StateValue::Null)
        && bundle.classes.iter().any(|(_, c)| c.ctor_fn == Some(fn_id))
        && matches!(updated_this, StateValue::Object(_))
    {
        return Ok((updated_this.clone(), updated_this));
    }
    Ok((ret, updated_this))
}

fn eval_array_slice(arr: &[StateValue], args: &[StateValue]) -> StateValue {
    let len = arr.len() as isize;
    let s0 = args.first().map(StateValue::as_i64).unwrap_or(0) as isize;
    let e0 = args.get(1).map(|v| v.as_i64() as isize).unwrap_or(len);
    let s = if s0 < 0 {
        (len + s0).max(0)
    } else {
        s0.min(len)
    } as usize;
    let e = if e0 < 0 {
        (len + e0).max(0)
    } else {
        e0.min(len)
    } as usize;
    StateValue::Array(if s < e {
        arr[s..e].to_vec()
    } else {
        Vec::new()
    })
}

fn eval_array_method(
    arr: &[StateValue],
    method: &str,
    args: &[StateValue],
    target_expr: &JsExpr,
    frame: &mut EvalFrame,
    bundle: &JsAotBundle,
) -> Result<StateValue, StateValue> {
    let cb = args.first().filter(|v| is_callable_val(v));
    match method {
        "push" => {
            let mut updated = arr.to_vec();
            updated.extend_from_slice(args);
            let new_len = updated.len() as i64;
            assign_target_with_alias(target_expr, StateValue::Array(updated), bundle, frame);
            Ok(StateValue::Int(new_len))
        }
        "pop" => {
            let mut updated = arr.to_vec();
            let last = updated.pop().unwrap_or(StateValue::Null);
            assign_target_with_alias(target_expr, StateValue::Array(updated), bundle, frame);
            Ok(last)
        }
        "at" => {
            let idx = args.first().map(StateValue::as_i64).unwrap_or(0) as isize;
            let len = arr.len() as isize;
            let norm = if idx < 0 { len + idx } else { idx };
            if norm < 0 || norm >= len {
                Ok(StateValue::Null)
            } else {
                Ok(arr[norm as usize].clone())
            }
        }
        "slice" => Ok(eval_array_slice(arr, args)),
        "concat" => {
            let mut out = arr.to_vec();
            for a in args {
                if let StateValue::Array(sub) = a {
                    out.extend_from_slice(sub);
                } else {
                    out.push(a.clone());
                }
            }
            Ok(StateValue::Array(out))
        }
        "join" => {
            let sep = args
                .first()
                .map(StateValue::display)
                .unwrap_or_else(|| ",".into());
            let parts: Vec<String> = arr.iter().map(StateValue::display).collect();
            Ok(StateValue::Text(parts.join(&sep)))
        }
        "includes" => {
            let needle = args.first().unwrap_or(&StateValue::Null);
            Ok(StateValue::Bool(arr.contains(needle)))
        }
        "indexOf" => {
            let needle = args.first().unwrap_or(&StateValue::Null);
            Ok(StateValue::Int(
                arr.iter()
                    .position(|x| x == needle)
                    .map(|i| i as i64)
                    .unwrap_or(-1),
            ))
        }
        "reverse" => {
            let mut rev = arr.to_vec();
            rev.reverse();
            Ok(StateValue::Array(rev))
        }
        "flat" => Ok(lodash_flatten(&StateValue::Array(arr.to_vec()))),
        "sort" => {
            let mut out = arr.to_vec();
            if let Some(cmp_fn) = cb {
                out.sort_by(|a, b| {
                    let cmp = invoke_callable_val(
                        bundle,
                        frame,
                        cmp_fn,
                        StateValue::Null,
                        &[a.clone(), b.clone()],
                        1,
                    )
                    .map(|(r, _)| r)
                    .unwrap_or(StateValue::Int(0))
                    .as_f64();
                    if cmp < 0.0 {
                        std::cmp::Ordering::Less
                    } else if cmp > 0.0 {
                        std::cmp::Ordering::Greater
                    } else {
                        std::cmp::Ordering::Equal
                    }
                });
            } else {
                out.sort_by_key(StateValue::display);
            }
            Ok(StateValue::Array(out))
        }
        "map" => {
            let Some(fn_v) = cb else {
                return Ok(StateValue::Array(arr.to_vec()));
            };
            let mut out = Vec::with_capacity(arr.len());
            for (i, item) in arr.iter().enumerate() {
                let (r, _) = invoke_callable_val(
                    bundle,
                    frame,
                    fn_v,
                    StateValue::Null,
                    &[item.clone(), StateValue::Int(i as i64)],
                    1,
                )?;
                out.push(r);
            }
            Ok(StateValue::Array(out))
        }
        "filter" => {
            let Some(fn_v) = cb else {
                return Ok(StateValue::Array(Vec::new()));
            };
            let mut out = Vec::new();
            for (i, item) in arr.iter().enumerate() {
                let (r, _) = invoke_callable_val(
                    bundle,
                    frame,
                    fn_v,
                    StateValue::Null,
                    &[item.clone(), StateValue::Int(i as i64)],
                    1,
                )?;
                if r.as_bool() {
                    out.push(item.clone());
                }
            }
            Ok(StateValue::Array(out))
        }
        "find" => {
            let Some(fn_v) = cb else {
                return Ok(StateValue::Null);
            };
            for (i, item) in arr.iter().enumerate() {
                let (r, _) = invoke_callable_val(
                    bundle,
                    frame,
                    fn_v,
                    StateValue::Null,
                    &[item.clone(), StateValue::Int(i as i64)],
                    1,
                )?;
                if r.as_bool() {
                    return Ok(item.clone());
                }
            }
            Ok(StateValue::Null)
        }
        "some" => {
            let Some(fn_v) = cb else {
                return Ok(StateValue::Bool(false));
            };
            for (i, item) in arr.iter().enumerate() {
                let (r, _) = invoke_callable_val(
                    bundle,
                    frame,
                    fn_v,
                    StateValue::Null,
                    &[item.clone(), StateValue::Int(i as i64)],
                    1,
                )?;
                if r.as_bool() {
                    return Ok(StateValue::Bool(true));
                }
            }
            Ok(StateValue::Bool(false))
        }
        "every" => {
            let Some(fn_v) = cb else {
                return Ok(StateValue::Bool(true));
            };
            for (i, item) in arr.iter().enumerate() {
                let (r, _) = invoke_callable_val(
                    bundle,
                    frame,
                    fn_v,
                    StateValue::Null,
                    &[item.clone(), StateValue::Int(i as i64)],
                    1,
                )?;
                if !r.as_bool() {
                    return Ok(StateValue::Bool(false));
                }
            }
            Ok(StateValue::Bool(true))
        }
        "reduce" => {
            let Some(fn_v) = cb else {
                return Ok(StateValue::Null);
            };
            let mut acc = args
                .get(1)
                .cloned()
                .unwrap_or_else(|| arr.first().cloned().unwrap_or(StateValue::Null));
            let skip = if args.len() > 1 { 0 } else { 1 };
            for (i, item) in arr.iter().enumerate().skip(skip) {
                let (r, _) = invoke_callable_val(
                    bundle,
                    frame,
                    fn_v,
                    StateValue::Null,
                    &[acc, item.clone(), StateValue::Int(i as i64)],
                    1,
                )?;
                acc = r;
            }
            Ok(acc)
        }
        "forEach" => {
            if let Some(fn_v) = cb {
                for (i, item) in arr.iter().enumerate() {
                    let _ = invoke_callable_val(
                        bundle,
                        frame,
                        fn_v,
                        StateValue::Null,
                        &[item.clone(), StateValue::Int(i as i64)],
                        1,
                    )?;
                }
            }
            Ok(StateValue::Null)
        }
        _ => Ok(StateValue::Null),
    }
}

fn eval_string_method_in(
    s: &str,
    method: &str,
    args: &[StateValue],
    bundle: &JsAotBundle,
    frame: &mut EvalFrame,
) -> Result<StateValue, StateValue> {
    match method {
        "at" => {
            let chars: Vec<char> = s.chars().collect();
            let len = chars.len() as isize;
            let idx = args.first().map(StateValue::as_i64).unwrap_or(0) as isize;
            let norm = if idx < 0 { len + idx } else { idx };
            if norm < 0 || norm >= len {
                Ok(StateValue::Null)
            } else {
                Ok(StateValue::Text(chars[norm as usize].to_string()))
            }
        }
        "split" => {
            if args.is_empty() || matches!(args.first(), Some(StateValue::Null)) {
                return Ok(StateValue::Array(vec![StateValue::Text(s.to_string())]));
            }
            if let Some(StateValue::Object(m)) = args.first() {
                if let (Some(StateValue::Text(pat)), Some(StateValue::Text(flags))) =
                    (m.get("__rx_pat"), m.get("__rx_flags"))
                {
                    return Ok(js_regex_split(s, pat, flags));
                }
            }
            let sep = args.first().map(StateValue::display).unwrap_or_default();
            if sep.is_empty() {
                Ok(StateValue::Array(
                    s.chars().map(|c| StateValue::Text(c.to_string())).collect(),
                ))
            } else {
                Ok(StateValue::Array(
                    s.split(&sep)
                        .map(|p| StateValue::Text(p.to_string()))
                        .collect(),
                ))
            }
        }
        "replace" | "replaceAll" => {
            if let Some(cb) = args.get(1).filter(|v| is_callable_val(v)) {
                if let Some(StateValue::Object(m)) = args.first() {
                    if let (Some(StateValue::Text(pat)), Some(StateValue::Text(flags))) =
                        (m.get("__rx_pat"), m.get("__rx_flags"))
                    {
                        let chars: Vec<char> = s.chars().collect();
                        let is_global = method == "replaceAll" || flags.contains('g');
                        let mut out = String::new();
                        let mut cursor = 0usize;
                        let mut iters = 0usize;
                        while cursor <= chars.len() && iters < 20_000 {
                            iters += 1;
                            let Some((start, end, caps)) =
                                js_regex_find_caps(pat, flags, s, cursor)
                            else {
                                break;
                            };
                            for &ch in &chars[cursor..start] {
                                out.push(ch);
                            }
                            let full: String = chars[start..end].iter().collect();
                            let mut cb_args = vec![StateValue::Text(full)];
                            for cap in caps {
                                cb_args.push(cap.map(StateValue::Text).unwrap_or(StateValue::Null));
                            }
                            cb_args.push(StateValue::Int(start as i64));
                            cb_args.push(StateValue::Text(s.to_string()));
                            let (rep_val, _) = invoke_callable_val(
                                bundle,
                                frame,
                                cb,
                                StateValue::Null,
                                &cb_args,
                                1,
                            )?;
                            out.push_str(&rep_val.display());
                            if end == cursor {
                                if cursor < chars.len() {
                                    out.push(chars[cursor]);
                                }
                                cursor += 1;
                            } else {
                                cursor = end;
                            }
                            if !is_global {
                                break;
                            }
                        }
                        if cursor < chars.len() {
                            for &ch in &chars[cursor..] {
                                out.push(ch);
                            }
                        }
                        return Ok(StateValue::Text(out));
                    }
                }
                let pat = args.first().map(StateValue::display).unwrap_or_default();
                let mut out = String::new();
                let mut rest = s;
                let mut offset = 0usize;
                loop {
                    let Some(pos) = rest.find(&pat) else {
                        out.push_str(rest);
                        break;
                    };
                    out.push_str(&rest[..pos]);
                    let char_off = offset + rest[..pos].chars().count();
                    let (rep_val, _) = invoke_callable_val(
                        bundle,
                        frame,
                        cb,
                        StateValue::Null,
                        &[
                            StateValue::Text(pat.clone()),
                            StateValue::Int(char_off as i64),
                            StateValue::Text(s.to_string()),
                        ],
                        1,
                    )?;
                    out.push_str(&rep_val.display());
                    let step = pos + pat.len().max(1);
                    offset += rest[..step.min(rest.len())].chars().count();
                    rest = &rest[step.min(rest.len())..];
                    if method != "replaceAll" {
                        out.push_str(rest);
                        break;
                    }
                }
                return Ok(StateValue::Text(out));
            }
            Ok(eval_string_method(s, method, args))
        }
        _ => Ok(eval_string_method(s, method, args)),
    }
}

fn eval_string_method(s: &str, method: &str, args: &[StateValue]) -> StateValue {
    match method {
        "trim" => StateValue::Text(s.trim().to_string()),
        "trimStart" => StateValue::Text(s.trim_start().to_string()),
        "trimEnd" => StateValue::Text(s.trim_end().to_string()),
        "toLowerCase" | "toLocaleLowerCase" => StateValue::Text(s.to_lowercase()),
        "toUpperCase" | "toLocaleUpperCase" => StateValue::Text(s.to_uppercase()),
        "includes" => {
            StateValue::Bool(s.contains(&args.first().map(StateValue::display).unwrap_or_default()))
        }
        "startsWith" => StateValue::Bool(
            s.starts_with(&args.first().map(StateValue::display).unwrap_or_default()),
        ),
        "endsWith" => StateValue::Bool(
            s.ends_with(&args.first().map(StateValue::display).unwrap_or_default()),
        ),
        "indexOf" => {
            let pat = args.first().map(StateValue::display).unwrap_or_default();
            StateValue::Int(
                s.find(&pat)
                    .map(|b| s[..b].chars().count() as i64)
                    .unwrap_or(-1),
            )
        }
        "split" => {
            let sep = args.first().map(StateValue::display).unwrap_or_default();
            if sep.is_empty() {
                StateValue::Array(s.chars().map(|c| StateValue::Text(c.to_string())).collect())
            } else {
                StateValue::Array(
                    s.split(&sep)
                        .map(|p| StateValue::Text(p.to_string()))
                        .collect(),
                )
            }
        }
        "slice" | "substring" => {
            let chars: Vec<char> = s.chars().collect();
            let len = chars.len() as isize;
            let s0 = args.first().map(StateValue::as_i64).unwrap_or(0) as isize;
            let e0 = args.get(1).map(|v| v.as_i64() as isize).unwrap_or(len);
            let start = if method == "slice" && s0 < 0 {
                (len + s0).max(0)
            } else {
                s0.clamp(0, len)
            } as usize;
            let end = if method == "slice" && e0 < 0 {
                (len + e0).max(0)
            } else {
                e0.clamp(0, len)
            } as usize;
            if start < end {
                StateValue::Text(chars[start..end].iter().collect())
            } else {
                StateValue::Text(String::new())
            }
        }
        "replace" | "replaceAll" => {
            let repl = args.get(1).map(StateValue::display).unwrap_or_default();
            if let Some(StateValue::Object(m)) = args.first() {
                if let (Some(StateValue::Text(pat)), Some(StateValue::Text(flags))) =
                    (m.get("__rx_pat"), m.get("__rx_flags"))
                {
                    let eff_flags = if method == "replaceAll" && !flags.contains('g') {
                        format!("{flags}g")
                    } else {
                        flags.clone()
                    };
                    return StateValue::Text(js_regex_replace(s, pat, &eff_flags, &repl));
                }
            }
            let pat = args.first().map(StateValue::display).unwrap_or_default();
            if method == "replaceAll" {
                StateValue::Text(s.replace(&pat, &repl))
            } else {
                StateValue::Text(s.replacen(&pat, &repl, 1))
            }
        }
        "match" => {
            if let Some(StateValue::Object(m)) = args.first() {
                if let (Some(StateValue::Text(pat)), Some(StateValue::Text(flags))) =
                    (m.get("__rx_pat"), m.get("__rx_flags"))
                {
                    return js_regex_match(s, pat, flags);
                }
            }
            let pat = args.first().map(StateValue::display).unwrap_or_default();
            js_regex_match(s, &pat, "")
        }
        "padStart" => {
            let target_len = args.first().map(StateValue::as_i64).unwrap_or(0).max(0) as usize;
            let fill = args
                .get(1)
                .map(StateValue::display)
                .unwrap_or_else(|| " ".into());
            let cur_len = s.chars().count();
            if cur_len >= target_len || fill.is_empty() {
                StateValue::Text(s.to_string())
            } else {
                let need = target_len - cur_len;
                let mut pad: String = fill.chars().cycle().take(need).collect();
                pad.push_str(s);
                StateValue::Text(pad)
            }
        }
        "padEnd" => {
            let target_len = args.first().map(StateValue::as_i64).unwrap_or(0).max(0) as usize;
            let fill = args
                .get(1)
                .map(StateValue::display)
                .unwrap_or_else(|| " ".into());
            let cur_len = s.chars().count();
            if cur_len >= target_len || fill.is_empty() {
                StateValue::Text(s.to_string())
            } else {
                let need = target_len - cur_len;
                let mut out = s.to_string();
                let tail: String = fill.chars().cycle().take(need).collect();
                out.push_str(&tail);
                StateValue::Text(out)
            }
        }
        "repeat" => {
            let count = args
                .first()
                .map(StateValue::as_i64)
                .unwrap_or(0)
                .clamp(0, 10_000) as usize;
            StateValue::Text(s.repeat(count))
        }
        "charAt" => {
            let idx = args.first().map(StateValue::as_i64).unwrap_or(0);
            if idx < 0 {
                StateValue::Text(String::new())
            } else {
                StateValue::Text(
                    s.chars()
                        .nth(idx as usize)
                        .map(|c| c.to_string())
                        .unwrap_or_default(),
                )
            }
        }
        "charCodeAt" => {
            let idx = args.first().map(StateValue::as_i64).unwrap_or(0);
            if idx < 0 {
                StateValue::Null
            } else {
                s.chars()
                    .nth(idx as usize)
                    .map(|c| StateValue::Int(c as u32 as i64))
                    .unwrap_or(StateValue::Null)
            }
        }
        _ => StateValue::Null,
    }
}

fn eval_number_method(n: f64, method: &str, args: &[StateValue]) -> StateValue {
    match method {
        "toFixed" => {
            let prec = args
                .first()
                .map(StateValue::as_i64)
                .unwrap_or(0)
                .clamp(0, 20) as usize;
            StateValue::Text(format!("{n:.prec$}"))
        }
        "toString" => {
            if n.fract() == 0.0 {
                StateValue::Text((n as i64).to_string())
            } else {
                StateValue::Text(n.to_string())
            }
        }
        _ => StateValue::Null,
    }
}

fn js_num_val(v: &StateValue) -> Option<f64> {
    is_js_date_object(v).map(|ms| ms as f64)
}

fn apply_js_binop(op: JsBinOp, l: &StateValue, r: &StateValue) -> StateValue {
    match op {
        JsBinOp::Add => {
            if matches!(l, StateValue::Text(_)) || matches!(r, StateValue::Text(_)) {
                StateValue::Text(format!("{}{}", l.display(), r.display()))
            } else if matches!(l, StateValue::Float(_)) || matches!(r, StateValue::Float(_)) {
                StateValue::Float(l.as_f64() + r.as_f64())
            } else {
                StateValue::Int(
                    js_num_val(l)
                        .map(|x| x as i64)
                        .unwrap_or_else(|| l.as_i64())
                        + js_num_val(r)
                            .map(|x| x as i64)
                            .unwrap_or_else(|| r.as_i64()),
                )
            }
        }
        JsBinOp::Sub => {
            if let (Some(ld), Some(rd)) = (js_num_val(l), js_num_val(r)) {
                StateValue::Int(ld as i64 - rd as i64)
            } else if matches!(l, StateValue::Float(_)) || matches!(r, StateValue::Float(_)) {
                StateValue::Float(l.as_f64() - r.as_f64())
            } else {
                StateValue::Int(
                    js_num_val(l)
                        .map(|x| x as i64)
                        .unwrap_or_else(|| l.as_i64())
                        - js_num_val(r)
                            .map(|x| x as i64)
                            .unwrap_or_else(|| r.as_i64()),
                )
            }
        }
        JsBinOp::Mul => {
            let num_of = |v: &StateValue| -> Option<f64> {
                match v {
                    StateValue::Int(i) => Some(*i as f64),
                    StateValue::Float(f) => Some(*f),
                    StateValue::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
                    StateValue::Null => Some(0.0),
                    StateValue::Text(s) => {
                        let t = s.trim();
                        if t.is_empty() {
                            Some(0.0)
                        } else {
                            Some(t.parse::<f64>().unwrap_or(f64::NAN))
                        }
                    }
                    _ => is_js_date_object(v).map(|ms| ms as f64),
                }
            };
            if let (Some(lf), Some(rf)) = (num_of(l), num_of(r)) {
                let prod = lf * rf;
                if prod.is_nan()
                    || matches!(l, StateValue::Float(_))
                    || matches!(r, StateValue::Float(_))
                {
                    StateValue::Float(prod)
                } else if prod.fract() == 0.0 && prod.abs() <= i64::MAX as f64 {
                    StateValue::Int(prod as i64)
                } else {
                    StateValue::Float(prod)
                }
            } else {
                StateValue::Float(f64::NAN)
            }
        }
        JsBinOp::Div => {
            let rf = r.as_f64();
            if rf == 0.0 {
                StateValue::Float(0.0)
            } else {
                let res = l.as_f64() / rf;
                if res.fract() == 0.0 {
                    StateValue::Int(res as i64)
                } else {
                    StateValue::Float(res)
                }
            }
        }
        JsBinOp::Mod => {
            let ri = r.as_i64();
            if ri == 0 {
                StateValue::Int(0)
            } else {
                StateValue::Int(l.as_i64() % ri)
            }
        }
        JsBinOp::Pow => StateValue::Float(l.as_f64().powf(r.as_f64())),
        JsBinOp::Eq => StateValue::Bool(l == r),
        JsBinOp::NotEq => StateValue::Bool(l != r),
        JsBinOp::Lt => StateValue::Bool(
            if let (StateValue::Text(ls), StateValue::Text(rs)) = (l, r) {
                ls < rs
            } else {
                js_num_val(l).unwrap_or_else(|| l.as_f64())
                    < js_num_val(r).unwrap_or_else(|| r.as_f64())
            },
        ),
        JsBinOp::LtEq => StateValue::Bool(
            if let (StateValue::Text(ls), StateValue::Text(rs)) = (l, r) {
                ls <= rs
            } else {
                js_num_val(l).unwrap_or_else(|| l.as_f64())
                    <= js_num_val(r).unwrap_or_else(|| r.as_f64())
            },
        ),
        JsBinOp::Gt => StateValue::Bool(
            if let (StateValue::Text(ls), StateValue::Text(rs)) = (l, r) {
                ls > rs
            } else {
                js_num_val(l).unwrap_or_else(|| l.as_f64())
                    > js_num_val(r).unwrap_or_else(|| r.as_f64())
            },
        ),
        JsBinOp::GtEq => StateValue::Bool(
            if let (StateValue::Text(ls), StateValue::Text(rs)) = (l, r) {
                ls >= rs
            } else {
                js_num_val(l).unwrap_or_else(|| l.as_f64())
                    >= js_num_val(r).unwrap_or_else(|| r.as_f64())
            },
        ),
        JsBinOp::BitAnd => StateValue::Int((l.as_i64() as i32 & r.as_i64() as i32) as i64),
        JsBinOp::BitOr => StateValue::Int((l.as_i64() as i32 | r.as_i64() as i32) as i64),
        JsBinOp::BitXor => StateValue::Int((l.as_i64() as i32 ^ r.as_i64() as i32) as i64),
        JsBinOp::Shl => {
            StateValue::Int(((l.as_i64() as i32).wrapping_shl(r.as_i64() as u32)) as i64)
        }
        JsBinOp::Shr => {
            StateValue::Int(((l.as_i64() as i32).wrapping_shr(r.as_i64() as u32)) as i64)
        }
        JsBinOp::Ushr => {
            StateValue::Int(((l.as_i64() as u32).wrapping_shr(r.as_i64() as u32)) as i64)
        }
        _ => StateValue::Null,
    }
}

/// Generates pure standalone Rust AOT functions for every `JsFuncIr` in `bundle`,
/// so compiled binaries execute LLVM native machine code without any JS engine or interpreter.
pub fn emit_rust_js_bundle(bundle: &JsAotBundle) -> String {
    if bundle.functions.is_empty() {
        return String::new();
    }
    let mut out =
        String::from("// Auto-compiled JS/TS NPM package functions -> Native Rust/LLVM AOT\n");
    out.push_str(
        r#"struct __PingJsEnv {
    vars: std::collections::BTreeMap<String, StateValue>,
    parent: Option<std::sync::Arc<std::sync::Mutex<__PingJsEnv>>>,
}
struct __PingClosureTable {
    slots: Vec<Option<(usize, std::sync::Arc<std::sync::Mutex<__PingJsEnv>>)>>,
    free: Vec<usize>,
}
std::thread_local! {
    static __PING_ACTIVE_CLS: std::cell::RefCell<Vec<usize>> = const { std::cell::RefCell::new(Vec::new()) };
    static __PING_ACTIVE_ENVS: std::cell::RefCell<Vec<std::sync::Arc<std::sync::Mutex<__PingJsEnv>>>> = const { std::cell::RefCell::new(Vec::new()) };
}
struct __PingActiveEnvGuard {
    pushed_cl: bool,
}
impl __PingActiveEnvGuard {
    fn enter_cl(packed: Option<usize>) -> Self {
        if let Some(p) = packed {
            __PING_ACTIVE_CLS.with(|s| s.borrow_mut().push(p));
            Self { pushed_cl: true }
        } else {
            Self { pushed_cl: false }
        }
    }
}
impl Drop for __PingActiveEnvGuard {
    fn drop(&mut self) {
        if self.pushed_cl {
            __PING_ACTIVE_CLS.with(|s| {
                let _ = s.borrow_mut().pop();
            });
        }
    }
}
struct __PingScopeEnvGuard;
impl __PingScopeEnvGuard {
    fn enter(env: &std::sync::Arc<std::sync::Mutex<__PingJsEnv>>) -> Self {
        __PING_ACTIVE_ENVS.with(|s| s.borrow_mut().push(std::sync::Arc::clone(env)));
        Self
    }
}
impl Drop for __PingScopeEnvGuard {
    fn drop(&mut self) {
        __PING_ACTIVE_ENVS.with(|s| {
            let _ = s.borrow_mut().pop();
        });
    }
}
fn __ping_js_closures() -> &'static std::sync::Mutex<__PingClosureTable> {
    static CL: std::sync::OnceLock<std::sync::Mutex<__PingClosureTable>> = std::sync::OnceLock::new();
    CL.get_or_init(|| {
        std::sync::Mutex::new(__PingClosureTable {
            slots: Vec::new(),
            free: Vec::new(),
        })
    })
}
fn __ping_collect_env_roots(env: &std::sync::Arc<std::sync::Mutex<__PingJsEnv>>, out: &mut std::collections::HashSet<usize>) {
    let mut cur = Some(std::sync::Arc::clone(env));
    let mut hops = 0usize;
    while let Some(cell) = cur {
        if hops > 256 {
            break;
        }
        hops += 1;
        let g = cell.lock().unwrap_or_else(|e| e.into_inner());
        for v in g.vars.values() {
            pingnative_runtime::browser::collect_fn_ids_from_value(v, out);
        }
        cur = g.parent.as_ref().map(std::sync::Arc::clone);
    }
}
fn __ping_js_gc_sweep_locked(t: &mut __PingClosureTable, initial_roots: &std::collections::HashSet<usize>) -> usize {
    let mut marked_slots = vec![false; t.slots.len()];
    let mut queue: Vec<usize> = initial_roots.iter().copied().collect();
    while let Some(raw) = queue.pop() {
        let cl_idx = raw >> 20;
        if cl_idx == 0 || cl_idx > t.slots.len() {
            continue;
        }
        let slot_i = cl_idx - 1;
        if marked_slots[slot_i] {
            continue;
        }
        marked_slots[slot_i] = true;
        if let Some((_, ref env)) = t.slots[slot_i] {
            let mut nested = std::collections::HashSet::new();
            __ping_collect_env_roots(env, &mut nested);
            for nid in nested {
                queue.push(nid);
            }
        }
    }
    let mut freed = 0usize;
    for (i, slot) in t.slots.iter_mut().enumerate() {
        if slot.is_some() && !marked_slots[i] {
            *slot = None;
            t.free.push(i);
            freed += 1;
        }
    }
    freed
}
#[allow(dead_code)]
pub fn __ping_js_gc_closures() -> usize {
    let mut roots = pingnative_runtime::browser::aot_live_fn_ids();
    __PING_ACTIVE_CLS.with(|s| roots.extend(s.borrow().iter().copied()));
    __PING_ACTIVE_ENVS.with(|s| {
        for env in s.borrow().iter() {
            __ping_collect_env_roots(env, &mut roots);
        }
    });
    let mut g = __ping_js_closures().lock().unwrap_or_else(|e| e.into_inner());
    __ping_js_gc_sweep_locked(&mut g, &roots)
}
#[allow(dead_code)]
pub fn __ping_js_active_closure_count() -> usize {
    let g = __ping_js_closures().lock().unwrap_or_else(|e| e.into_inner());
    g.slots.iter().filter(|s| s.is_some()).count()
}
fn __ping_js_mk_cl(fn_id: usize, env: &std::sync::Arc<std::sync::Mutex<__PingJsEnv>>) -> StateValue {
    let needs_gc = {
        let g = __ping_js_closures().lock().unwrap_or_else(|e| e.into_inner());
        g.free.is_empty() && g.slots.len() >= 128
    };
    if needs_gc {
        let _ = __ping_js_gc_closures();
    }
    let mut g = __ping_js_closures().lock().unwrap_or_else(|e| e.into_inner());
    let idx = if let Some(reused) = g.free.pop() {
        g.slots[reused] = Some((fn_id, std::sync::Arc::clone(env)));
        reused
    } else {
        let i = g.slots.len();
        g.slots.push(Some((fn_id, std::sync::Arc::clone(env))));
        i
    };
    let packed = ((idx + 1) << 20) | (fn_id & 0xF_FFFF);
    StateValue::Text(format!("__ping_fn__:{packed}"))
}
fn __ping_js_lookup_cl(cl_idx: usize) -> Option<(usize, std::sync::Arc<std::sync::Mutex<__PingJsEnv>>)> {
    if cl_idx == 0 {
        return None;
    }
    let g = __ping_js_closures().lock().unwrap_or_else(|e| e.into_inner());
    g.slots
        .get(cl_idx - 1)
        .and_then(|opt| opt.as_ref().map(|(fid, env)| (*fid, std::sync::Arc::clone(env))))
}
fn __ping_js_try_get(env: &std::sync::Arc<std::sync::Mutex<__PingJsEnv>>, name: &str) -> Option<StateValue> {
    let mut cur = Some(std::sync::Arc::clone(env));
    while let Some(cell) = cur {
        let g = cell.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(v) = g.vars.get(name) {
            return Some(v.clone());
        }
        cur = g.parent.as_ref().map(std::sync::Arc::clone);
    }
    None
}
fn __ping_js_get(env: &std::sync::Arc<std::sync::Mutex<__PingJsEnv>>, name: &str) -> StateValue {
    __ping_js_try_get(env, name).unwrap_or(StateValue::Null)
}
fn __ping_js_decl(env: &std::sync::Arc<std::sync::Mutex<__PingJsEnv>>, name: &str, val: StateValue) {
    let mut g = env.lock().unwrap_or_else(|e| e.into_inner());
    g.vars.insert(name.to_string(), val);
}
fn __ping_js_set(env: &std::sync::Arc<std::sync::Mutex<__PingJsEnv>>, name: &str, val: StateValue) {
    let mut cur = Some(std::sync::Arc::clone(env));
    while let Some(cell) = cur {
        let has_key = {
            let mut g = cell.lock().unwrap_or_else(|e| e.into_inner());
            if g.vars.contains_key(name) {
                g.vars.insert(name.to_string(), val.clone());
                true
            } else {
                false
            }
        };
        if has_key {
            return;
        }
        cur = {
            let g = cell.lock().unwrap_or_else(|e| e.into_inner());
            g.parent.as_ref().map(std::sync::Arc::clone)
        };
    }
    let mut g = env.lock().unwrap_or_else(|e| e.into_inner());
    g.vars.insert(name.to_string(), val);
}
fn __ping_js_make_portal(children: StateValue, target: StateValue) -> StateValue {
    let mut props = std::collections::BTreeMap::new();
    props.insert("className".into(), StateValue::Text("fixed inset-0 z-50".into()));
    if !matches!(target, StateValue::Null) {
        props.insert("__portal_target".into(), target);
    }
    let mut vnode = std::collections::BTreeMap::new();
    vnode.insert("__pn_jsx".into(), StateValue::Bool(true));
    vnode.insert("__pn_portal".into(), StateValue::Bool(true));
    vnode.insert("type".into(), StateValue::Text("portal".into()));
    vnode.insert("props".into(), StateValue::Object(props));
    vnode.insert("children".into(), StateValue::Array(vec![children]));
    StateValue::Object(vnode)
}
fn __ping_js_num(v: &StateValue) -> Option<f64> {
    pingnative_runtime::web_apis::is_js_date_object(v).map(|ms| ms as f64)
}
fn __ping_js_binop(op: &str, l: &StateValue, r: &StateValue) -> StateValue {
    match op {
        "+" => if matches!(l, StateValue::Text(_)) || matches!(r, StateValue::Text(_)) {
            StateValue::Text(format!("{}{}", l.display(), r.display()))
        } else if matches!(l, StateValue::Float(_)) || matches!(r, StateValue::Float(_)) {
            StateValue::Float(l.as_f64() + r.as_f64())
        } else {
            StateValue::Int(l.as_i64() + r.as_i64())
        },
        "-" => if let (Some(ld), Some(rd)) = (__ping_js_num(l), __ping_js_num(r)) {
            StateValue::Int(ld as i64 - rd as i64)
        } else if matches!(l, StateValue::Float(_)) || matches!(r, StateValue::Float(_)) {
            StateValue::Float(l.as_f64() - r.as_f64())
        } else {
            StateValue::Int(l.as_i64() - r.as_i64())
        },
        "*" => if matches!(l, StateValue::Float(_)) || matches!(r, StateValue::Float(_)) { StateValue::Float(l.as_f64() * r.as_f64()) } else { StateValue::Int(l.as_i64() * r.as_i64()) },
        "/" => { let rf = r.as_f64(); if rf == 0.0 { StateValue::Float(0.0) } else { let res = l.as_f64() / rf; if res.fract() == 0.0 { StateValue::Int(res as i64) } else { StateValue::Float(res) } } }
        "%" => { let ri = r.as_i64(); if ri == 0 { StateValue::Int(0) } else { StateValue::Int(l.as_i64() % ri) } }
        "==" => StateValue::Bool(l == r),
        "!=" => StateValue::Bool(l != r),
        "<" => StateValue::Bool(if let (StateValue::Text(ls), StateValue::Text(rs)) = (l, r) { ls < rs } else { __ping_js_num(l).unwrap_or_else(|| l.as_f64()) < __ping_js_num(r).unwrap_or_else(|| r.as_f64()) }),
        "<=" => StateValue::Bool(if let (StateValue::Text(ls), StateValue::Text(rs)) = (l, r) { ls <= rs } else { __ping_js_num(l).unwrap_or_else(|| l.as_f64()) <= __ping_js_num(r).unwrap_or_else(|| r.as_f64()) }),
        ">" => StateValue::Bool(if let (StateValue::Text(ls), StateValue::Text(rs)) = (l, r) { ls > rs } else { __ping_js_num(l).unwrap_or_else(|| l.as_f64()) > __ping_js_num(r).unwrap_or_else(|| r.as_f64()) }),
        ">=" => StateValue::Bool(if let (StateValue::Text(ls), StateValue::Text(rs)) = (l, r) { ls >= rs } else { __ping_js_num(l).unwrap_or_else(|| l.as_f64()) >= __ping_js_num(r).unwrap_or_else(|| r.as_f64()) }),
        "&" => StateValue::Int((l.as_i64() as i32 & r.as_i64() as i32) as i64),
        "|" => StateValue::Int((l.as_i64() as i32 | r.as_i64() as i32) as i64),
        "^" => StateValue::Int((l.as_i64() as i32 ^ r.as_i64() as i32) as i64),
        _ => StateValue::Null,
    }
}
fn __ping_js_dispatch_this_fn(packed: usize, this_val: StateValue, args: &[StateValue]) -> (StateValue, StateValue) {
    let cl_idx = packed >> 20;
    let raw_id = packed & 0xF_FFFF;
    let (id, parent) = if let Some((fid, penv)) = __ping_js_lookup_cl(cl_idx) {
        (fid, Some(penv))
    } else {
        (raw_id, None)
    };
    let _cl_guard = __PingActiveEnvGuard::enter_cl(if cl_idx > 0 { Some(packed) } else { None });
    match id {
"#,
    );
    for func in &bundle.functions {
        out.push_str(&format!(
            "        {} => __ping_js_fn_env_{}(parent, this_val, args),\n",
            func.id, func.id
        ));
    }
    out.push_str("        _ => (StateValue::Null, this_val),\n    }\n}\nfn __ping_js_dispatch_this_unwrapped_fn(id: usize, this_val: StateValue, args: &[StateValue]) -> (StateValue, StateValue) {\n    __ping_js_dispatch_this_fn(id, this_val, args)\n}\nfn __ping_js_dispatch_fn(id: usize, args: &[StateValue]) -> StateValue {\n    __ping_js_dispatch_this_unwrapped_fn(id, StateValue::Null, args).0\n}\n#[allow(unused_variables)]\nfn __ping_js_lookup_method(cls: &str, method: &str) -> Option<usize> {\n    match (cls, method) {\n");
    for (cname, cdef) in &bundle.classes {
        for (mname, mid) in &cdef.methods {
            out.push_str(&format!("        ({cname:?}, {mname:?}) => Some({mid}),\n"));
        }
    }
    out.push_str("        _ => None,\n    }\n}\n#[allow(unused_variables)]\nfn __ping_js_lookup_ctor(cls: &str) -> Option<usize> {\n    match cls {\n");
    for (cname, cdef) in &bundle.classes {
        if let Some(cid) = cdef.ctor_fn {
            out.push_str(&format!("        {cname:?} => Some({cid}),\n"));
        }
    }
    out.push_str("        _ => None,\n    }\n}\n");
    out.push_str(&format!(
        r#"#[allow(dead_code, unused_variables)]
fn __ping_js_call_method(__r: StateValue, prop: &str, __args: &[StateValue]) -> (StateValue, Option<StateValue>) {{
    if let Some(__br) = pingnative_runtime::browser::aot_browser_method(&__r, prop, __args) {{
        return (__br, None);
    }}
    if matches!(&__r, StateValue::Object(m) if m.get("__type").is_some_and(|t| t.display() == "Promise")) {{
        let __rej = matches!(&__r, StateValue::Object(m) if m.get("__status").is_some_and(|s| s.display() == "rejected"));
        let __pv = __r.get_prop("__value");
        let __res = match prop {{
            "then" => {{
                let __cb_i = if __rej {{ 1 }} else {{ 0 }};
                if let Some(id) = __args.get(__cb_i).and_then(|v| match v {{ StateValue::Text(t) => t.strip_prefix({FN_TAG_PREFIX:?}).and_then(|s| s.split([':', '@']).next()).and_then(|s| s.parse::<usize>().ok()), _ => None }}) {{
                    let __nv = __ping_js_dispatch_fn(id, &[__pv]);
                    if matches!(&__nv, StateValue::Object(mm) if mm.get("__type").is_some_and(|t| t.display() == "Promise")) {{ __nv }} else {{
                        let mut __pm = std::collections::BTreeMap::new();
                        __pm.insert("__type".into(), StateValue::Text("Promise".into()));
                        __pm.insert("__status".into(), StateValue::Text("fulfilled".into()));
                        __pm.insert("__value".into(), __nv);
                        StateValue::Object(__pm)
                    }}
                }} else {{ __r }}
            }}
            "catch" => {{
                if __rej {{
                    if let Some(id) = __args.first().and_then(|v| match v {{ StateValue::Text(t) => t.strip_prefix({FN_TAG_PREFIX:?}).and_then(|s| s.split([':', '@']).next()).and_then(|s| s.parse::<usize>().ok()), _ => None }}) {{
                        let __nv = __ping_js_dispatch_fn(id, &[__pv]);
                        let mut __pm = std::collections::BTreeMap::new();
                        __pm.insert("__type".into(), StateValue::Text("Promise".into()));
                        __pm.insert("__status".into(), StateValue::Text("fulfilled".into()));
                        __pm.insert("__value".into(), __nv);
                        StateValue::Object(__pm)
                    }} else {{ __r }}
                }} else {{ __r }}
            }}
            "finally" => {{
                if let Some(id) = __args.first().and_then(|v| match v {{ StateValue::Text(t) => t.strip_prefix({FN_TAG_PREFIX:?}).and_then(|s| s.split([':', '@']).next()).and_then(|s| s.parse::<usize>().ok()), _ => None }}) {{
                    let _ = __ping_js_dispatch_fn(id, &[]);
                }}
                __r
            }}
            _ => StateValue::Null,
        }};
        return (__res, None);
    }}
    if pingnative_runtime::web_apis::is_js_date_object(&__r).is_some() {{
        return pingnative_runtime::web_apis::js_date_call(&__r, prop, __args);
    }}
    let mut __mut_wb: Option<StateValue> = None;
    let __fn_id = __args.first().and_then(|v| match v {{
        StateValue::Text(t) => t.strip_prefix({FN_TAG_PREFIX:?}).and_then(|s| s.split([':', '@']).next()).and_then(|s| s.parse::<usize>().ok()),
        _ => None,
    }});
    let __res = match prop {{
        "trim" => StateValue::Text(__r.display().trim().to_string()),
        "toLowerCase" => StateValue::Text(__r.display().to_lowercase()),
        "toUpperCase" => StateValue::Text(__r.display().to_uppercase()),
        "startsWith" => StateValue::Bool(__r.display().starts_with(&__args.first().map(StateValue::display).unwrap_or_default())),
        "endsWith" => StateValue::Bool(__r.display().ends_with(&__args.first().map(StateValue::display).unwrap_or_default())),
        "split" => {{
            let __sep = __args.first().map(StateValue::display).unwrap_or_default();
            if __sep.is_empty() {{
                StateValue::Array(__r.display().chars().map(|c| StateValue::Text(c.to_string())).collect())
            }} else {{
                StateValue::Array(__r.display().split(&__sep).map(|s| StateValue::Text(s.to_string())).collect())
            }}
        }}
        "slice" | "substring" => {{
            let __chars: Vec<char> = __r.display().chars().collect();
            let __len = __chars.len() as isize;
            let __s0 = __args.first().map(StateValue::as_i64).unwrap_or(0) as isize;
            let __e0 = __args.get(1).map(|v| v.as_i64() as isize).unwrap_or(__len);
            let __st = if prop == "slice" && __s0 < 0 {{ (__len + __s0).max(0) }} else {{ __s0.clamp(0, __len) }} as usize;
            let __en = if prop == "slice" && __e0 < 0 {{ (__len + __e0).max(0) }} else {{ __e0.clamp(0, __len) }} as usize;
            match __r {{
                StateValue::Array(a) => StateValue::Array(if __st < __en.min(a.len()) {{ a[__st..__en.min(a.len())].to_vec() }} else {{ Vec::new() }}),
                _ => StateValue::Text(if __st < __en {{ __chars[__st..__en].iter().collect() }} else {{ String::new() }}),
            }}
        }}
        "concat" => {{
            let mut __o = __r.items().to_vec();
            for __a in __args {{
                if let StateValue::Array(sub) = __a {{ __o.extend_from_slice(sub); }} else {{ __o.push(__a.clone()); }}
            }}
            StateValue::Array(__o)
        }}
        "join" => StateValue::Text(__r.items().iter().map(StateValue::display).collect::<Vec<_>>().join(&__args.first().map(StateValue::display).unwrap_or_else(|| ",".into()))),
        "includes" => StateValue::Bool(match &__r {{
            StateValue::Array(a) => a.contains(__args.first().unwrap_or(&StateValue::Null)),
            _ => __r.display().contains(&__args.first().map(StateValue::display).unwrap_or_default()),
        }}),
        "indexOf" => {{
            let __n = __args.first().unwrap_or(&StateValue::Null);
            StateValue::Int(__r.items().iter().position(|x| x == __n).map(|i| i as i64).unwrap_or(-1))
        }}
        "flat" => pingnative_runtime::web_apis::lodash_flatten(&__r),
        "push" => {{
            let mut __v = __r.items().to_vec();
            __v.extend(__args.iter().cloned());
            let __n = __v.len() as i64;
            __mut_wb = Some(StateValue::Array(__v));
            StateValue::Int(__n)
        }}
        "pop" => {{
            let mut __v = __r.items().to_vec();
            let __out = __v.pop().unwrap_or(StateValue::Null);
            __mut_wb = Some(StateValue::Array(__v));
            __out
        }}
        "shift" => {{
            let mut __v = __r.items().to_vec();
            let __out = if __v.is_empty() {{ StateValue::Null }} else {{ __v.remove(0) }};
            __mut_wb = Some(StateValue::Array(__v));
            __out
        }}
        "unshift" => {{
            let mut __v = __args.to_vec();
            __v.extend(__r.items().iter().cloned());
            let __n = __v.len() as i64;
            __mut_wb = Some(StateValue::Array(__v));
            StateValue::Int(__n)
        }}
        "reverse" => {{
            let mut __v = __r.items().to_vec();
            __v.reverse();
            let __next = StateValue::Array(__v);
            __mut_wb = Some(__next.clone());
            __next
        }}
        "forEach" => {{
            if let Some(id) = __fn_id {{
                for (i, x) in __r.items().iter().enumerate() {{ let _ = __ping_js_dispatch_fn(id, &[x.clone(), StateValue::Int(i as i64)]); }}
            }}
            StateValue::Null
        }}
        "some" => StateValue::Bool(__fn_id.is_some_and(|id| __r.items().iter().enumerate().any(|(i, x)| __ping_js_dispatch_fn(id, &[x.clone(), StateValue::Int(i as i64)]).as_bool()))),
        "every" => StateValue::Bool(__fn_id.is_none_or(|id| __r.items().iter().enumerate().all(|(i, x)| __ping_js_dispatch_fn(id, &[x.clone(), StateValue::Int(i as i64)]).as_bool()))),
        "findIndex" => StateValue::Int(__fn_id.and_then(|id| __r.items().iter().enumerate().position(|(i, x)| __ping_js_dispatch_fn(id, &[x.clone(), StateValue::Int(i as i64)]).as_bool())).map(|i| i as i64).unwrap_or(-1)),
        "map" => if let Some(id) = __fn_id {{ StateValue::Array(__r.items().iter().enumerate().map(|(i, x)| __ping_js_dispatch_fn(id, &[x.clone(), StateValue::Int(i as i64)])).collect()) }} else {{ __r }},
        "filter" => if let Some(id) = __fn_id {{ StateValue::Array(__r.items().iter().enumerate().filter(|(i, x)| __ping_js_dispatch_fn(id, &[(*x).clone(), StateValue::Int(*i as i64)]).as_bool()).map(|(_, x)| x.clone()).collect()) }} else {{ StateValue::Array(Vec::new()) }},
        "find" => __fn_id.and_then(|id| __r.items().iter().enumerate().find(|(i, x)| __ping_js_dispatch_fn(id, &[(*x).clone(), StateValue::Int(*i as i64)]).as_bool()).map(|(_, x)| x.clone())).unwrap_or(StateValue::Null),
        "reduce" => if let Some(id) = __fn_id {{
            let __arr = __r.items();
            let mut __acc = __args.get(1).cloned().unwrap_or_else(|| __arr.first().cloned().unwrap_or(StateValue::Null));
            let __sk = if __args.len() > 1 {{ 0 }} else {{ 1 }};
            for (i, x) in __arr.iter().enumerate().skip(__sk) {{ __acc = __ping_js_dispatch_fn(id, &[__acc, x.clone(), StateValue::Int(i as i64)]); }}
            __acc
        }} else {{ StateValue::Null }},
        "replace" | "replaceAll" => {{
            let __repl = __args.get(1).map(StateValue::display).unwrap_or_default();
            let __pat_v = __args.first().cloned().unwrap_or(StateValue::Null);
            if let StateValue::Object(m) = &__pat_v {{
                if let (Some(StateValue::Text(p)), Some(StateValue::Text(f))) = (m.get("__rx_pat"), m.get("__rx_flags")) {{
                    let eff = if prop == "replaceAll" && !f.contains('g') {{ format!("{{f}}g") }} else {{ f.clone() }};
                    StateValue::Text(pingnative_runtime::web_apis::js_regex_replace(&__r.display(), p, &eff, &__repl))
                }} else {{ __r }}
            }} else if prop == "replaceAll" {{
                StateValue::Text(__r.display().replace(&__pat_v.display(), &__repl))
            }} else {{
                StateValue::Text(__r.display().replacen(&__pat_v.display(), &__repl, 1))
            }}
        }}
        "test" => {{
            let __inp = __args.first().map(StateValue::display).unwrap_or_default();
            StateValue::Bool(if let StateValue::Object(m) = &__r {{
                if let (Some(StateValue::Text(p)), Some(StateValue::Text(f))) = (m.get("__rx_pat"), m.get("__rx_flags")) {{
                    pingnative_runtime::web_apis::js_regex_test(p, f, &__inp)
                }} else {{ false }}
            }} else {{ false }})
        }}
        _ => {{
            let __cls = __r.get_prop("__cls").display();
            if let Some(__mid) = __ping_js_lookup_method(&__cls, prop) {{
                __ping_js_dispatch_this_fn(__mid, __r, __args).0
            }} else if let StateValue::Text(ref t) = __r.get_prop(prop) {{
                if let Some(__fid) = t.strip_prefix({FN_TAG_PREFIX:?}).and_then(|s| s.split([':', '@']).next()).and_then(|s| s.parse::<usize>().ok()) {{
                    __ping_js_dispatch_fn(__fid, __args)
                }} else {{ StateValue::Null }}
            }} else {{ StateValue::Null }}
        }}
    }};
    (__res, __mut_wb)
}}
"#
    ));

    for func in &bundle.functions {
        out.push_str(&emit_rust_single_fn(func));
    }
    out
}

fn emit_rust_single_fn(func: &JsFuncIr) -> String {
    let mut s = format!(
        "#[allow(unused_variables, unused_mut, unused_assignments, unreachable_code)]\nfn __ping_js_fn_env_{}(__parent: Option<std::sync::Arc<std::sync::Mutex<__PingJsEnv>>>, __this: StateValue, args: &[StateValue]) -> (StateValue, StateValue) {{\n    let mut __init_vars: std::collections::BTreeMap<String, StateValue> = std::collections::BTreeMap::new();\n    __init_vars.insert(\"arguments\".to_string(), StateValue::Array(args.to_vec()));\n",
        func.id
    );
    for (k, v) in &func.captures {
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
    for stmt in &func.body {
        s.push_str(&emit_js_stmt_rust(stmt, 1, false));
    }
    s.push_str(&format!(
        "    (StateValue::Null, __ping_js_get(&__env, \"this\"))\n}}\n#[allow(dead_code, unused_variables)]\nfn __ping_js_fn_this_{}(__this: StateValue, args: &[StateValue]) -> (StateValue, StateValue) {{\n    __ping_js_fn_env_{}(None, __this, args)\n}}\n#[allow(dead_code, unused_variables)]\nfn __ping_js_fn_{}(args: &[StateValue]) -> StateValue {{\n    __ping_js_fn_env_{}(None, StateValue::Null, args).0\n}}\n",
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
        JsPattern::Object(fields) => {
            let mut out = format!("    {{\n        let __pat_v = {val_expr};\n");
            for (k, alias, def) in fields {
                let bname = alias.as_deref().unwrap_or(k.as_str());
                let def_rs = def
                    .as_ref()
                    .map(emit_js_expr_rust)
                    .unwrap_or_else(|| "StateValue::Null".into());
                out.push_str(&format!(
                    "        let mut __fv = __pat_v.get_prop({k:?});\n        if matches!(__fv, StateValue::Null) {{ __fv = {def_rs}; }}\n        __ping_js_decl(&__env, {bname:?}, __fv);\n"
                ));
            }
            out.push_str("    }\n");
            out
        }
        JsPattern::Array(items, rest) => {
            let mut out = format!("    {{\n        let __pat_v = {val_expr};\n        let __slice = __pat_v.items();\n");
            for (i, (opt_name, def)) in items.iter().enumerate() {
                if let Some(name) = opt_name {
                    let def_rs = def
                        .as_ref()
                        .map(emit_js_expr_rust)
                        .unwrap_or_else(|| "StateValue::Null".into());
                    out.push_str(&format!(
                        "        let mut __av = __slice.get({i}).cloned().unwrap_or(StateValue::Null);\n        if matches!(__av, StateValue::Null) {{ __av = {def_rs}; }}\n        __ping_js_decl(&__env, {name:?}, __av);\n"
                    ));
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
        JsStmt::VarDecl { pattern, init } => {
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
            let mut s = format!("{pad}while ({}).as_bool() {{\n", emit_js_expr_rust(cond));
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
                    "{pad}    while ({}).as_bool() {{\n",
                    emit_js_expr_rust(c)
                ));
            } else {
                s.push_str(&format!("{pad}    loop {{\n"));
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
                "{pad}{{\n{pad}    let __iter_v = {};\n{pad}    let __iter_items: Vec<StateValue> = match &__iter_v {{ StateValue::Text(t) => t.chars().map(|c| StateValue::Text(c.to_string())).collect(), _ => __iter_v.items().to_vec() }};\n{pad}    for __item in __iter_items {{\n",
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
                "{pad}{{\n{pad}    let __obj_keys: Vec<StateValue> = match {} {{ StateValue::Object(m) => m.keys().filter(|k| !k.starts_with(\"__\")).map(|k| StateValue::Text(k.clone())).collect(), StateValue::Array(a) => (0..a.len()).map(|i| StateValue::Text(i.to_string())).collect(), _ => Vec::new() }};\n{pad}    for __item in __obj_keys {{\n",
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
                        if !matches!(st, JsStmt::Break) {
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
                    if !matches!(st, JsStmt::Break) {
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
        JsStmt::TryCatch { try_body, .. } => {
            let mut s = String::new();
            for st in try_body {
                s.push_str(&emit_js_stmt_rust(st, indent, in_loop));
            }
            s
        }
        JsStmt::Throw(_) => {
            format!("{pad}return (StateValue::Null, __ping_js_get(&__env, \"this\"));\n")
        }
        JsStmt::Return(opt) => match opt {
            Some(e) => format!(
                "{pad}{{ let __ret = {}; return (__ret, __ping_js_get(&__env, \"this\")); }}\n",
                emit_js_expr_rust(e)
            ),
            None => format!("{pad}return (StateValue::Null, __ping_js_get(&__env, \"this\"));\n"),
        },
        JsStmt::Break => {
            if in_loop {
                format!("{pad}break;\n")
            } else {
                String::new()
            }
        }
        JsStmt::Continue => {
            if in_loop {
                format!("{pad}continue;\n")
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

fn emit_js_expr_rust(expr: &JsExpr) -> String {
    match expr {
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
        JsExpr::FnRef(id) => format!("__ping_js_mk_cl({id}, &__env)"),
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
            if let JsExpr::Var(v) = target.as_ref() {
                if *op == JsAssignOp::Set {
                    format!("{{ let __rv = {rhs}; __ping_js_set(&__env, {v:?}, __rv.clone()); __rv }}")
                } else {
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
                    };
                    format!("{{ let __c = __ping_js_get(&__env, {v:?}); let __nv = __ping_js_binop({op_sym:?}, &__c, &({rhs})); __ping_js_set(&__env, {v:?}, __nv.clone()); __nv }}")
                }
            } else {
                rhs
            }
        }
        JsExpr::UnaryTypeof(inner) => format!(
            "{{ let __tv = {}; match &__tv {{ StateValue::Text(t) if t.starts_with({FN_TAG_PREFIX:?}) || t.starts_with(\"__pn_builtin:\") => StateValue::Text(\"function\".into()), _ => StateValue::Text(pingnative_runtime::web_apis::js_typeof(&__tv).into()) }} }}",
            emit_js_expr_rust(inner)
        ),
        JsExpr::UnaryAwait(inner) => format!(
            "{{ let __aw = {}; match &__aw {{ StateValue::Object(m) if m.get(\"__type\").is_some_and(|t| t.display() == \"Promise\") => m.get(\"__value\").cloned().unwrap_or(StateValue::Null), _ => __aw }} }}",
            emit_js_expr_rust(inner)
        ),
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
                        match cname.as_str() {
                            "Date" => format!("StateValue::Bool(pingnative_runtime::web_apis::is_js_date_object(&({lr})).is_some())"),
                            "Array" => format!("StateValue::Bool(matches!({lr}, StateValue::Array(_)))"),
                            _ => format!("StateValue::Bool(({lr}).get_prop(\"__cls\").display() == {cname:?})"),
                        }
                    } else {
                        "StateValue::Bool(false)".into()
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
                        JsBinOp::Eq => "==",
                        JsBinOp::NotEq => "!=",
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
            } else if class_name == "Uint8Array" {
                let n = args.first().map(emit_js_expr_rust).unwrap_or_else(|| "StateValue::Int(0)".into());
                format!("StateValue::Array(vec![StateValue::Int(0); ({n}).as_i64().clamp(0, 65_536) as usize])")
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
                if name == "CSSStyleSheet" {
                    return "pingnative_runtime::browser::aot_new_css_stylesheet()".into();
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
            let arg_list: Vec<String> = args.iter().map(emit_js_expr_rust).collect();
            let args_arr = format!("[{}]", arg_list.join(", "));
            match callee.as_ref() {
                JsExpr::FnRef(id) => format!("__ping_js_fn_{id}(&{args_arr})"),
                JsExpr::Var(name) => {
                    match name.as_str() {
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
                        "{{ let __f = __ping_js_get(&__env, {name:?}); if let StateValue::Text(ref t) = __f {{ if let Some(id) = t.strip_prefix({FN_TAG_PREFIX:?}).and_then(|s| s.parse::<usize>().ok()) {{ __ping_js_dispatch_fn(id, &{args_arr}) }} else {{ StateValue::Null }} }} else {{ StateValue::Null }} }}"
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
                            "Object" if prop == "assign" => {
                                let tgt_wb = match args.first() {
                                    Some(JsExpr::Var(vn)) => format!("__ping_js_set(&__env, {vn:?}, __res.clone());"),
                                    _ => String::new(),
                                };
                                return format!("{{ let __oa = {args_arr}; let __res = pingnative_runtime::web_apis::js_object_call(\"assign\", &__oa); {tgt_wb} __res }}");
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
                                return format!("{{ let __pv = {a0}; if matches!(&__pv, StateValue::Object(m) if m.get(\"__type\").is_some_and(|t| t.display() == \"Promise\")) {{ __pv }} else {{ let mut __pm = std::collections::BTreeMap::new(); __pm.insert(\"__type\".into(), StateValue::Text(\"Promise\".into())); __pm.insert(\"__status\".into(), StateValue::Text(\"fulfilled\".into())); __pm.insert(\"__value\".into(), __pv); StateValue::Object(__pm) }} }}");
                            }
                            "Promise" if prop == "reject" => {
                                let a0 = args.first().map(emit_js_expr_rust).unwrap_or_else(|| "StateValue::Null".into());
                                return format!("{{ let mut __pm = std::collections::BTreeMap::new(); __pm.insert(\"__type\".into(), StateValue::Text(\"Promise\".into())); __pm.insert(\"__status\".into(), StateValue::Text(\"rejected\".into())); __pm.insert(\"__value\".into(), {a0}); StateValue::Object(__pm) }}");
                            }
                            "Promise" if prop == "all" || prop == "allSettled" => {
                                let a0 = args.first().map(emit_js_expr_rust).unwrap_or_else(|| "StateValue::Null".into());
                                return format!("{{ let __items = ({a0}).items().into_iter().map(|v| if matches!(&v, StateValue::Object(m) if m.get(\"__type\").is_some_and(|t| t.display() == \"Promise\")) {{ v.get_prop(\"__value\") }} else {{ v }}).collect::<Vec<_>>(); let mut __pm = std::collections::BTreeMap::new(); __pm.insert(\"__type\".into(), StateValue::Text(\"Promise\".into())); __pm.insert(\"__status\".into(), StateValue::Text(\"fulfilled\".into())); __pm.insert(\"__value\".into(), StateValue::Array(__items)); StateValue::Object(__pm) }}");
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
