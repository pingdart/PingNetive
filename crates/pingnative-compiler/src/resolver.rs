//! NPM Dependency Resolver (`PingResolver`).
//!
//! Resolves ESM `import` / CommonJS `require()` / TypeScript `paths` aliases, `node_modules`
//! packages, `package.json` `exports` & `#imports`, conditional exports (`browser`, `import`,
//! `require`, `default`), transitive dependencies, circular cycles, and AOT compatibility hazards.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use pingnative_runtime::{json::parse_json, StateValue};

use crate::adapters::{lookup_native_adapter, normalize_package_name, DepCompatClass};

#[derive(Debug, Clone, Default)]
pub struct TsPathConfig {
    pub base_url: Option<String>,
    pub paths: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModuleFormat {
    Esm,
    CommonJs,
    TypeScript,
    Unknown,
}

#[derive(Debug, Clone)]
pub struct ResolvedPackage {
    pub name: String,
    pub declared_version: Option<String>,
    pub installed_version: Option<String>,
    pub pkg_dir: Option<PathBuf>,
    pub entrypoint: Option<PathBuf>,
    pub format: ModuleFormat,
    pub side_effects_free: bool,
    pub imported_symbols: Vec<String>,
    pub used_in_files: Vec<String>,
    pub dependencies: Vec<String>,
    pub hazards: Vec<String>,
    pub compat_class: DepCompatClass,
    pub adapter_engine: Option<String>,
    pub notes: String,
}

#[derive(Debug, Clone)]
pub struct DependencyAudit {
    pub packages: Vec<ResolvedPackage>,
    pub circular_chains: Vec<Vec<String>>,
    pub ts_aliases_loaded: usize,
    pub lockfile: Option<String>,
    pub multi_version_packages: Vec<String>,
}

impl DependencyAudit {
    pub fn count_by(&self, class: DepCompatClass) -> usize {
        self.packages
            .iter()
            .filter(|p| p.compat_class == class)
            .count()
    }
}

pub fn load_ts_path_aliases(app_dir: &Path) -> TsPathConfig {
    let mut out = TsPathConfig::default();
    let Ok(raw) = fs::read_to_string(app_dir.join("tsconfig.json")) else {
        return out;
    };
    // Strip JS line comments so tsconfig.json parses cleanly
    let cleaned: String = raw
        .lines()
        .map(|l| {
            if let Some(idx) = l.find("//") {
                if !l[..idx].contains(':') || l[..idx].matches('"').count().is_multiple_of(2) {
                    return &l[..idx];
                }
            }
            l
        })
        .collect::<Vec<_>>()
        .join("\n");

    let Ok(StateValue::Object(root)) = parse_json(&cleaned) else {
        return out;
    };
    let Some(StateValue::Object(comp)) = root.get("compilerOptions") else {
        return out;
    };
    if let Some(StateValue::Text(bu)) = comp.get("baseUrl") {
        out.base_url = Some(bu.clone());
    }
    if let Some(StateValue::Object(paths)) = comp.get("paths") {
        for (alias, targets) in paths {
            if let StateValue::Array(arr) = targets {
                let list = arr
                    .iter()
                    .filter_map(|v| match v {
                        StateValue::Text(s) => Some(s.clone()),
                        _ => None,
                    })
                    .collect();
                out.paths.insert(alias.clone(), list);
            }
        }
    }
    out
}

pub fn resolve_ts_alias(
    app_dir: &Path,
    specifier: &str,
    ts_paths: &TsPathConfig,
) -> Option<PathBuf> {
    let base_dir = ts_paths
        .base_url
        .as_deref()
        .map(|b| app_dir.join(b))
        .unwrap_or_else(|| app_dir.to_path_buf());

    for (pattern, candidates) in &ts_paths.paths {
        if let Some(prefix) = pattern.strip_suffix('*') {
            if let Some(matched) = specifier.strip_prefix(prefix) {
                for cand in candidates {
                    let replaced = cand.replace('*', matched);
                    if let Some(hit) = probe_source_file(&base_dir.join(replaced)) {
                        return Some(hit);
                    }
                }
            }
        } else if pattern == specifier {
            for cand in candidates {
                if let Some(hit) = probe_source_file(&base_dir.join(cand)) {
                    return Some(hit);
                }
            }
        }
    }
    None
}

/// Walks upwards from `start_dir` to find the nearest app root directory containing `package.json` or `tsconfig.json`.
pub fn find_app_root(start_dir: &Path) -> PathBuf {
    let mut cur = Some(start_dir);
    while let Some(dir) = cur {
        if dir.join("package.json").is_file() || dir.join("tsconfig.json").is_file() {
            return dir.to_path_buf();
        }
        cur = dir.parent();
    }
    start_dir.to_path_buf()
}

/// Resolves any relative path, TypeScript `@/*` alias, or `node_modules` package/subpath import
/// using Node ESM/CJS `package.json` `exports`, `module`, `browser`, and `main` rules.
pub fn resolve_module_specifier(
    from_dir: &Path,
    app_dir: &Path,
    specifier: &str,
    ts_paths: &TsPathConfig,
) -> Option<(PathBuf, ModuleFormat)> {
    if specifier.starts_with('.') {
        let cand = from_dir.join(specifier);
        let hit = probe_source_file(&cand)?;
        let fmt = infer_format(&hit, &BTreeMap::new());
        return Some((hit, fmt));
    }
    if let Some(hit) = resolve_ts_alias(app_dir, specifier, ts_paths) {
        return Some((hit, ModuleFormat::TypeScript));
    }
    let pkg_name = normalize_package_name(specifier);
    let sub = specifier
        .strip_prefix(pkg_name)
        .filter(|s| !s.is_empty())
        .map(|s| format!(".{s}"))
        .unwrap_or_else(|| ".".to_string());
    let pkg_dir = find_package_dir(from_dir, app_dir, pkg_name)?;
    let raw = fs::read_to_string(pkg_dir.join("package.json")).ok()?;
    let StateValue::Object(manifest) = parse_json(&raw).ok()? else {
        return None;
    };
    let (ep, fmt) = resolve_pkg_entrypoint(&pkg_dir, &sub, &manifest);
    ep.map(|p| (p, fmt))
}

fn probe_source_file(base: &Path) -> Option<PathBuf> {
    if base.is_file() {
        return Some(base.to_path_buf());
    }
    let orig = base.to_string_lossy();
    for ext in ["tsx", "ts", "jsx", "js", "mjs", "cjs"] {
        let appended = PathBuf::from(format!("{orig}.{ext}"));
        if appended.is_file() {
            return Some(appended);
        }
        if base.extension().is_none() {
            let with_ext = base.with_extension(ext);
            if with_ext.is_file() {
                return Some(with_ext);
            }
        }
    }
    for idx in [
        "index.tsx",
        "index.ts",
        "index.jsx",
        "index.js",
        "index.mjs",
    ] {
        let p = base.join(idx);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn find_package_dir(start_dir: &Path, app_dir: &Path, pkg_name: &str) -> Option<PathBuf> {
    let mut cur = Some(start_dir);
    while let Some(dir) = cur {
        let nm_cand = dir.join("node_modules").join(pkg_name);
        if nm_cand.join("package.json").is_file() {
            return Some(fs::canonicalize(&nm_cand).unwrap_or(nm_cand));
        }
        if dir == app_dir {
            break;
        }
        cur = dir.parent();
    }
    let root_cand = app_dir.join("node_modules").join(pkg_name);
    if root_cand.join("package.json").is_file() {
        return Some(fs::canonicalize(&root_cand).unwrap_or(root_cand));
    }
    None
}

fn select_conditional_export(val: &StateValue) -> Option<String> {
    match val {
        StateValue::Text(s) => Some(s.clone()),
        StateValue::Array(arr) => arr.iter().find_map(select_conditional_export),
        StateValue::Object(map) => {
            for cond in [
                "pingnative",
                "react-native",
                "browser",
                "import",
                "module",
                "default",
                "require",
                "node",
            ] {
                if let Some(sub) = map.get(cond) {
                    if let Some(hit) = select_conditional_export(sub) {
                        return Some(hit);
                    }
                }
            }
            None
        }
        _ => None,
    }
}

fn resolve_pkg_entrypoint(
    pkg_dir: &Path,
    subpath: &str,
    manifest: &BTreeMap<String, StateValue>,
) -> (Option<PathBuf>, ModuleFormat) {
    let subkey = if subpath.is_empty() { "." } else { subpath };
    let mut chosen_rel: Option<String> = None;

    if let Some(exports) = manifest.get("exports") {
        match exports {
            StateValue::Text(s) if subkey == "." => chosen_rel = Some(s.clone()),
            StateValue::Object(map) => {
                if let Some(entry) = map.get(subkey) {
                    chosen_rel = select_conditional_export(entry);
                } else if subkey == "." && !map.keys().any(|k| k.starts_with('.')) {
                    chosen_rel = select_conditional_export(exports);
                } else {
                    for (pat, entry) in map {
                        if let Some((pre, post)) = pat.split_once('*') {
                            if subkey.starts_with(pre) && subkey.ends_with(post) {
                                let mid = &subkey[pre.len()..subkey.len() - post.len()];
                                if let Some(target) = select_conditional_export(entry) {
                                    chosen_rel = Some(target.replace('*', mid));
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    if chosen_rel.is_none() && subkey != "." {
        let stripped = subkey.trim_start_matches("./");
        if let Some(hit) = probe_source_file(&pkg_dir.join(stripped)) {
            return (Some(hit.clone()), infer_format(&hit, manifest));
        }
    }

    if chosen_rel.is_none() && subkey == "." {
        for field in ["module", "browser", "main"] {
            if let Some(StateValue::Text(s)) = manifest.get(field) {
                chosen_rel = Some(s.clone());
                break;
            }
        }
    }

    if let Some(rel) = chosen_rel {
        // Apply `package.json` `"browser"` object path remapping if present
        let remapped = if let Some(StateValue::Object(bmap)) = manifest.get("browser") {
            let norm = if rel.starts_with("./") {
                rel.clone()
            } else {
                format!("./{rel}")
            };
            bmap.get(&norm)
                .or_else(|| bmap.get(rel.trim_start_matches("./")))
                .and_then(|v| match v {
                    StateValue::Text(s) => Some(s.clone()),
                    _ => None,
                })
                .unwrap_or(rel)
        } else {
            rel
        };
        let cand = pkg_dir.join(remapped.trim_start_matches("./"));
        if let Some(hit) = probe_source_file(&cand) {
            return (Some(hit.clone()), infer_format(&hit, manifest));
        }
    }

    if let Some(hit) = probe_source_file(&pkg_dir.join("index")) {
        return (Some(hit.clone()), infer_format(&hit, manifest));
    }
    (None, ModuleFormat::Unknown)
}

fn infer_format(path: &Path, manifest: &BTreeMap<String, StateValue>) -> ModuleFormat {
    match path.extension().and_then(|e| e.to_str()) {
        Some("mjs") => ModuleFormat::Esm,
        Some("cjs") => ModuleFormat::CommonJs,
        Some("ts") | Some("tsx") => ModuleFormat::TypeScript,
        Some("js") => {
            if manifest
                .get("type")
                .is_some_and(|v| matches!(v, StateValue::Text(t) if t == "module"))
            {
                ModuleFormat::Esm
            } else {
                ModuleFormat::CommonJs
            }
        }
        _ => ModuleFormat::Unknown,
    }
}

fn scan_source_hazards(path: &Path) -> Vec<String> {
    let mut hazards = Vec::new();
    let Ok(content) = fs::read_to_string(path) else {
        return hazards;
    };
    if content.contains("eval(") {
        hazards.push("uses eval()".into());
    }
    if content.contains("new Function(") {
        hazards.push("uses new Function()".into());
    }
    if content.contains("new Proxy(") {
        hazards.push("uses Proxy runtime reflection".into());
    }
    if (content.contains("process.binding(") && !content.contains("freeProcess.binding"))
        || content.contains(".node\"")
        || content.contains(".node'")
    {
        hazards.push("references Node.js native binary addon".into());
    }
    hazards
}

fn scan_pkg_dom_and_hazards(
    entrypoint: &Path,
    pkg_dir: &Path,
    dependencies: &[String],
) -> (Vec<String>, bool) {
    let mut hazards = Vec::new();
    let mut seen_hazards = BTreeSet::new();
    let mut visited = BTreeSet::new();
    let mut queue = vec![entrypoint.to_path_buf()];
    let mut dom_only = dependencies.iter().any(|d| d == "react-dom");

    while let Some(file) = queue.pop() {
        if visited.len() >= 16 {
            break;
        }
        let canon = fs::canonicalize(&file).unwrap_or(file.clone());
        if !visited.insert(canon.clone()) {
            continue;
        }
        if let Ok(content) = fs::read_to_string(&canon) {
            for h in scan_source_hazards(&canon) {
                if seen_hazards.insert(h.clone()) {
                    hazards.push(h);
                }
            }
            if content.contains("document.createElement")
                || content.contains("document.createTextNode")
                || content.contains("window.addEventListener")
                || content.contains("XMLHttpRequest")
                || content.contains("from \"react-dom\"")
                || content.contains("from 'react-dom'")
                || content.contains("require(\"react-dom\")")
                || content.contains("require('react-dom')")
                || content.contains("createPortal(")
            {
                dom_only = true;
            }
            if let Some(dir) = canon.parent() {
                for (spec, _) in extract_import_specifiers(&content) {
                    if spec.starts_with('.') {
                        if let Some(next) = probe_source_file(&dir.join(&spec)) {
                            if next.starts_with(pkg_dir) {
                                queue.push(next);
                            }
                        }
                    }
                }
            }
        }
    }
    (hazards, dom_only)
}

fn collect_app_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut items: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    items.sort();
    for p in items {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if matches!(
            name,
            "node_modules" | ".next" | ".pingnative" | "dist" | "target"
        ) {
            continue;
        }
        if p.is_dir() {
            collect_app_sources(&p, out);
        } else if p
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| matches!(e, "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs"))
        {
            out.push(p);
        }
    }
}

/// Extracts `(specifier, imported_symbols)` pairs from ESM `import` and CommonJS `require()` statements.
pub fn extract_import_specifiers(src: &str) -> Vec<(String, Vec<String>)> {
    let mut results = Vec::new();
    for line in src.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") {
            continue;
        }
        if trimmed.starts_with("import ") || trimmed.starts_with("export ") {
            if let Some((before_from, after_from)) = trimmed.split_once("from ") {
                let spec = after_from
                    .trim()
                    .trim_end_matches(';')
                    .trim_matches('"')
                    .trim_matches('\'');
                if !spec.is_empty() {
                    let syms = extract_brace_or_default_symbols(before_from);
                    results.push((spec.to_string(), syms));
                }
            }
        }
        let mut rest = trimmed;
        while let Some(idx) = rest.find("require(") {
            let after = &rest[idx + "require(".len()..];
            if let Some(quote) = after.chars().next().filter(|c| *c == '"' || *c == '\'') {
                let inner = &after[1..];
                if let Some(end) = inner.find(quote) {
                    results.push((inner[..end].to_string(), vec!["*".to_string()]));
                }
            }
            rest = after;
        }
    }
    results
}

fn extract_brace_or_default_symbols(clause: &str) -> Vec<String> {
    let mut syms = Vec::new();
    let cleaned = clause
        .trim_start_matches("import ")
        .trim_start_matches("export ")
        .trim_start_matches("type ")
        .trim();
    if let (Some(l), Some(r)) = (cleaned.find('{'), cleaned.find('}')) {
        for part in cleaned[l + 1..r].split(',') {
            let name = part
                .trim()
                .trim_start_matches("type ")
                .split(" as ")
                .next()
                .unwrap_or("")
                .trim();
            if !name.is_empty() {
                syms.push(name.to_string());
            }
        }
        let before = cleaned[..l].trim().trim_end_matches(',').trim();
        if !before.is_empty() {
            syms.push(before.to_string());
        }
    } else if let Some(rest) = cleaned.strip_prefix("* as ") {
        syms.push(format!("* as {}", rest.trim()));
    } else if !cleaned.is_empty() {
        syms.push(format!("default:{}", cleaned));
    }
    syms
}

pub fn audit_project_dependencies(app_dir: &Path) -> DependencyAudit {
    let ts_paths = load_ts_path_aliases(app_dir);
    let mut declared_deps: BTreeMap<String, String> = BTreeMap::new();
    if let Ok(raw) = fs::read_to_string(app_dir.join("package.json")) {
        if let Ok(StateValue::Object(obj)) = parse_json(&raw) {
            if let Some(StateValue::Object(deps)) = obj.get("dependencies") {
                for (k, v) in deps {
                    declared_deps.insert(k.clone(), v.display());
                }
            }
        }
    }

    let mut usage_files: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut usage_symbols: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut subpaths_used: BTreeMap<String, String> = BTreeMap::new();

    let mut src_files = Vec::new();
    for folder in ["app", "components", "hooks", "models", "lib", "src"] {
        collect_app_sources(&app_dir.join(folder), &mut src_files);
    }

    for file in &src_files {
        let rel = file
            .strip_prefix(app_dir)
            .unwrap_or(file)
            .to_string_lossy()
            .replace('\\', "/");
        let Ok(text) = fs::read_to_string(file) else {
            continue;
        };
        let is_server_file = rel.starts_with("app/api/")
            || text.contains("\"use server\"")
            || text.contains("'use server'");

        for (spec, syms) in extract_import_specifiers(&text) {
            if spec.starts_with('.') || spec.starts_with('#') {
                continue;
            }
            if resolve_ts_alias(app_dir, &spec, &ts_paths).is_some() {
                continue;
            }
            let top = normalize_package_name(&spec).to_string();
            let sub = spec
                .strip_prefix(&top)
                .map(|s| format!(".{s}"))
                .unwrap_or_else(|| ".".to_string());
            subpaths_used.entry(top.clone()).or_insert(sub);
            usage_files
                .entry(top.clone())
                .or_default()
                .insert(if is_server_file {
                    format!("{rel} [server]")
                } else {
                    rel.clone()
                });
            for sym in syms {
                usage_symbols.entry(top.clone()).or_default().insert(sym);
            }
        }
    }

    let mut all_names: BTreeSet<String> = declared_deps.keys().cloned().collect();
    all_names.extend(usage_files.keys().cloned());

    let mut graph: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut resolved = Vec::new();

    for name in all_names {
        let declared_version = declared_deps.get(&name).cloned();
        let pkg_dir = find_package_dir(app_dir, app_dir, &name);
        let mut installed_version = None;
        let mut side_effects_free = false;
        let mut dependencies = Vec::new();
        let mut entrypoint = None;
        let mut format = ModuleFormat::Unknown;
        let mut hazards = Vec::new();

        let mut dom_only = false;
        if let Some(dir) = &pkg_dir {
            if let Ok(raw) = fs::read_to_string(dir.join("package.json")) {
                if let Ok(StateValue::Object(manifest)) = parse_json(&raw) {
                    if let Some(v) = manifest.get("version") {
                        installed_version = Some(v.display());
                    }
                    if let Some(StateValue::Bool(se)) = manifest.get("sideEffects") {
                        side_effects_free = !*se;
                    }
                    for dep_key in ["dependencies", "peerDependencies"] {
                        if let Some(StateValue::Object(deps)) = manifest.get(dep_key) {
                            for k in deps.keys() {
                                if !dependencies.contains(k) {
                                    dependencies.push(k.clone());
                                }
                            }
                        }
                    }
                    let sub = subpaths_used.get(&name).map(String::as_str).unwrap_or(".");
                    let (ep, fmt) = resolve_pkg_entrypoint(dir, sub, &manifest);
                    entrypoint = ep;
                    format = fmt;
                }
            }
            if let Some(ep) = &entrypoint {
                let (h, is_dom) = scan_pkg_dom_and_hazards(ep, dir, &dependencies);
                hazards = h;
                dom_only = is_dom;
            }
        }

        graph.insert(name.clone(), dependencies.clone());

        let (compat_class, adapter_engine, notes) = if let Some(spec) = lookup_native_adapter(&name)
        {
            if !hazards.is_empty() && spec.compat_class == DepCompatClass::AotCompatible {
                (
                    DepCompatClass::Unsupported,
                    None,
                    format!("Dynamic hazards detected: {}", hazards.join(", ")),
                )
            } else {
                (
                    spec.compat_class,
                    Some(spec.engine.to_string()),
                    spec.notes.to_string(),
                )
            }
        } else if !hazards.is_empty() {
            (
                DepCompatClass::Unsupported,
                None,
                format!("Unsupported dynamic JS constructs: {}", hazards.join(", ")),
            )
        } else if dom_only {
            (
                DepCompatClass::WebOnly,
                None,
                "Uses browser DOM APIs (document/window/XHR); runs on Web or requires native adapter.".to_string(),
            )
        } else if format == ModuleFormat::Esm
            || format == ModuleFormat::TypeScript
            || format == ModuleFormat::CommonJs
        {
            (
                DepCompatClass::AotCompatible,
                Some("PingJS AOT Module Resolver".to_string()),
                "Clean ESM/CommonJS/TypeScript package compiled via PingJS AOT.".to_string(),
            )
        } else if pkg_dir.is_some() {
            (
                DepCompatClass::WebOnly,
                None,
                "Browser DOM / unknown module format; runs on Web or requires native adapter."
                    .to_string(),
            )
        } else {
            (
                DepCompatClass::Unsupported,
                None,
                "Package not installed in node_modules and not in native adapter registry."
                    .to_string(),
            )
        };

        resolved.push(ResolvedPackage {
            name: name.clone(),
            declared_version,
            installed_version,
            pkg_dir,
            entrypoint,
            format,
            side_effects_free,
            imported_symbols: usage_symbols
                .get(&name)
                .map(|s| s.iter().cloned().collect())
                .unwrap_or_default(),
            used_in_files: usage_files
                .get(&name)
                .map(|s| s.iter().cloned().collect())
                .unwrap_or_default(),
            dependencies,
            hazards,
            compat_class,
            adapter_engine,
            notes,
        });
    }

    let lockfile = ["pnpm-lock.yaml", "package-lock.json", "yarn.lock"]
        .into_iter()
        .find(|f| app_dir.join(f).is_file())
        .map(str::to_string);
    let multi_version_packages = detect_nested_node_modules_versions(app_dir);
    let circular_chains = detect_cycles(&graph);
    DependencyAudit {
        packages: resolved,
        circular_chains,
        ts_aliases_loaded: ts_paths.paths.len(),
        lockfile,
        multi_version_packages,
    }
}

fn detect_nested_node_modules_versions(app_dir: &Path) -> Vec<String> {
    let mut versions: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let nm_root = app_dir.join("node_modules");
    if nm_root.is_dir() {
        scan_nm_versions(&nm_root, &mut versions, 0);
    }
    versions
        .into_iter()
        .filter(|(_, vs)| vs.len() > 1)
        .map(|(pkg, vs)| format!("{pkg} ({})", vs.into_iter().collect::<Vec<_>>().join(", ")))
        .collect()
}

fn scan_nm_versions(nm_dir: &Path, out: &mut BTreeMap<String, BTreeSet<String>>, depth: usize) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = fs::read_dir(nm_dir) else {
        return;
    };
    for ent in entries.flatten() {
        let p = ent.path();
        if !p.is_dir() {
            continue;
        }
        let name = ent.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        if name.starts_with('@') {
            scan_nm_versions(&p, out, depth);
            continue;
        }
        let pkg_json = p.join("package.json");
        if pkg_json.is_file() {
            if let Ok(raw) = fs::read_to_string(&pkg_json) {
                if let Ok(StateValue::Object(m)) = parse_json(&raw) {
                    if let (Some(n), Some(v)) = (m.get("name"), m.get("version")) {
                        out.entry(n.display()).or_default().insert(v.display());
                    }
                }
            }
        }
        let nested_nm = p.join("node_modules");
        if nested_nm.is_dir() {
            scan_nm_versions(&nested_nm, out, depth + 1);
        }
    }
}

fn detect_cycles(graph: &BTreeMap<String, Vec<String>>) -> Vec<Vec<String>> {
    let mut visited = BTreeSet::new();
    let mut on_stack = BTreeSet::new();
    let mut stack = Vec::new();
    let mut cycles = Vec::new();

    fn dfs(
        node: &str,
        graph: &BTreeMap<String, Vec<String>>,
        visited: &mut BTreeSet<String>,
        on_stack: &mut BTreeSet<String>,
        stack: &mut Vec<String>,
        cycles: &mut Vec<Vec<String>>,
    ) {
        visited.insert(node.to_string());
        on_stack.insert(node.to_string());
        stack.push(node.to_string());

        if let Some(neighbors) = graph.get(node) {
            for next in neighbors {
                if !graph.contains_key(next) {
                    continue;
                }
                if !visited.contains(next) {
                    dfs(next, graph, visited, on_stack, stack, cycles);
                } else if on_stack.contains(next) {
                    if let Some(pos) = stack.iter().position(|n| n == next) {
                        let mut cycle = stack[pos..].to_vec();
                        cycle.push(next.clone());
                        cycles.push(cycle);
                    }
                }
            }
        }

        stack.pop();
        on_stack.remove(node);
    }

    for node in graph.keys() {
        if !visited.contains(node) {
            dfs(
                node,
                graph,
                &mut visited,
                &mut on_stack,
                &mut stack,
                &mut cycles,
            );
        }
    }
    cycles
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_package_exports_ts_paths_and_adapters() {
        let tmp =
            std::env::temp_dir().join(format!("pingnative_resolver_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("app")).unwrap();
        fs::create_dir_all(tmp.join("lib")).unwrap();
        fs::create_dir_all(tmp.join("node_modules/axios/dist/esm")).unwrap();
        fs::create_dir_all(tmp.join("node_modules/evil-eval")).unwrap();

        fs::write(
            tmp.join("tsconfig.json"),
            r#"{"compilerOptions":{"baseUrl":".","paths":{"@/*":["./*"]}}}"#,
        )
        .unwrap();
        fs::write(tmp.join("lib/helper.ts"), "export const ok = true;\n").unwrap();
        fs::write(
            tmp.join("package.json"),
            r#"{"name":"app","dependencies":{"axios":"^1.7.0","evil-eval":"^1.0.0"}}"#,
        )
        .unwrap();
        fs::write(
            tmp.join("node_modules/axios/package.json"),
            r#"{"name":"axios","version":"1.7.7","sideEffects":false,"exports":{".":{"import":"./dist/esm/axios.js","default":"./index.js"}}}"#,
        )
        .unwrap();
        fs::write(
            tmp.join("node_modules/axios/dist/esm/axios.js"),
            "export default {};\n",
        )
        .unwrap();
        fs::write(
            tmp.join("node_modules/evil-eval/package.json"),
            r#"{"name":"evil-eval","version":"1.0.0","main":"./index.js"}"#,
        )
        .unwrap();
        fs::write(
            tmp.join("node_modules/evil-eval/index.js"),
            "module.exports = function(x) { return eval(x); };\n",
        )
        .unwrap();
        fs::write(
            tmp.join("app/page.tsx"),
            "import axios from \"axios\";\nimport { ok } from \"@/lib/helper\";\nconst evil = require(\"evil-eval\");\n",
        )
        .unwrap();

        let ts_cfg = load_ts_path_aliases(&tmp);
        assert!(resolve_ts_alias(&tmp, "@/lib/helper", &ts_cfg).is_some());

        let audit = audit_project_dependencies(&tmp);
        assert_eq!(audit.ts_aliases_loaded, 1);
        let axios = audit.packages.iter().find(|p| p.name == "axios").unwrap();
        assert_eq!(axios.compat_class, DepCompatClass::NativeAdapter);
        assert_eq!(axios.installed_version.as_deref(), Some("1.7.7"));
        assert!(axios.side_effects_free);

        let evil = audit
            .packages
            .iter()
            .find(|p| p.name == "evil-eval")
            .unwrap();
        assert_eq!(evil.compat_class, DepCompatClass::Unsupported);
        assert!(evil.hazards.iter().any(|h| h.contains("eval")));
        let _ = fs::remove_dir_all(&tmp);
    }
}
