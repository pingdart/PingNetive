//! Next.js-compatible `app/` directory filesystem router, dynamic `[param]` matcher, and navigation history for PingNative.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteSegment {
    Static(String),
    Param(String),
    CatchAll(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteEntry {
    pub route_path: String,
    pub is_dynamic: bool,
    pub segments: Vec<RouteSegment>,
    pub page_file: PathBuf,
    pub layout_files: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteMatch {
    pub route_index: usize,
    pub route_path: String,
    pub pathname: String,
    pub params: BTreeMap<String, String>,
    pub search_params: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default)]
pub struct RouterHistory {
    stack: Vec<String>,
}

impl RouterHistory {
    pub fn new(initial_url: impl Into<String>) -> Self {
        let norm = normalize_url_string(&initial_url.into());
        Self { stack: vec![norm] }
    }

    pub fn current(&self) -> &str {
        self.stack.last().map(String::as_str).unwrap_or("/")
    }

    pub fn can_go_back(&self) -> bool {
        self.stack.len() > 1
    }

    pub fn push(&mut self, url: impl Into<String>) {
        let norm = normalize_url_string(&url.into());
        if self.current() != norm {
            self.stack.push(norm);
        }
    }

    pub fn replace(&mut self, url: impl Into<String>) {
        let norm = normalize_url_string(&url.into());
        if self.stack.is_empty() {
            self.stack.push(norm);
        } else if let Some(last) = self.stack.last_mut() {
            *last = norm;
        }
    }

    pub fn back(&mut self) -> Option<String> {
        if self.stack.len() > 1 {
            self.stack.pop();
            Some(self.current().to_string())
        } else {
            None
        }
    }
}

pub fn normalize_url_string(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "/".to_string();
    }
    let path_and_query = if let Some(idx) = trimmed.find("://") {
        let after_scheme = &trimmed[idx + 3..];
        if let Some(slash) = after_scheme.find('/') {
            &after_scheme[slash..]
        } else {
            "/"
        }
    } else {
        trimmed
    };
    if path_and_query.starts_with('/') {
        path_and_query.to_string()
    } else {
        format!("/{path_and_query}")
    }
}

pub fn split_pathname_and_query(raw: &str) -> (String, BTreeMap<String, String>) {
    let norm = normalize_url_string(raw);
    let (path_raw, query_raw) = match norm.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (norm.as_str(), None),
    };
    let clean_path = if path_raw.len() > 1 {
        path_raw.trim_end_matches('/').to_string()
    } else {
        "/".to_string()
    };
    let mut search = BTreeMap::new();
    if let Some(q) = query_raw {
        for pair in q.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            search.insert(percent_decode(k), percent_decode(v));
        }
    }
    (clean_path, search)
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                    if let Ok(b) = u8::from_str_radix(hex, 16) {
                        out.push(b);
                        i += 3;
                        continue;
                    }
                }
                out.push(bytes[i]);
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(Debug, Clone, Default)]
pub struct RouteManifest {
    pub routes: Vec<RouteEntry>,
}

impl RouteManifest {
    pub fn match_url(&self, raw_url: &str) -> Option<RouteMatch> {
        let (pathname, search_params) = split_pathname_and_query(raw_url);
        let parts: Vec<&str> = pathname
            .trim_start_matches('/')
            .split('/')
            .filter(|s| !s.is_empty())
            .collect();

        let mut best: Option<(u8, usize, BTreeMap<String, String>)> = None;
        for (idx, route) in self.routes.iter().enumerate() {
            if let Some((specificity, params)) = match_segments(&route.segments, &parts) {
                let replace = match &best {
                    None => true,
                    Some((best_spec, _, _)) => specificity > *best_spec,
                };
                if replace {
                    best = Some((specificity, idx, params));
                }
            }
        }
        best.map(|(_, idx, params)| RouteMatch {
            route_index: idx,
            route_path: self.routes[idx].route_path.clone(),
            pathname,
            params,
            search_params,
        })
    }
}

fn match_segments(
    segments: &[RouteSegment],
    parts: &[&str],
) -> Option<(u8, BTreeMap<String, String>)> {
    let mut params = BTreeMap::new();
    let mut specificity = 0u8;
    let mut i = 0usize;
    while i < segments.len() {
        match &segments[i] {
            RouteSegment::Static(lit) => {
                let actual = *parts.get(i)?;
                if actual != lit {
                    return None;
                }
                specificity = specificity.saturating_add(3);
            }
            RouteSegment::Param(name) => {
                let actual = *parts.get(i)?;
                params.insert(name.clone(), percent_decode(actual));
                specificity = specificity.saturating_add(2);
            }
            RouteSegment::CatchAll(name) => {
                if i >= parts.len() {
                    return None;
                }
                let joined = parts[i..]
                    .iter()
                    .map(|p| percent_decode(p))
                    .collect::<Vec<_>>()
                    .join("/");
                params.insert(name.clone(), joined);
                specificity = specificity.saturating_add(1);
                return Some((specificity, params));
            }
        }
        i += 1;
    }
    if parts.len() == segments.len() {
        Some((specificity.max(1), params))
    } else {
        None
    }
}

pub fn scan_app_dir(app_dir: &Path) -> std::io::Result<RouteManifest> {
    let mut routes = Vec::new();
    let mut layouts = Vec::new();
    if app_dir.exists() {
        walk_dir(app_dir, app_dir, &mut layouts, &mut routes)?;
    }
    routes.sort_by(|a, b| {
        a.is_dynamic
            .cmp(&b.is_dynamic)
            .then_with(|| a.route_path.cmp(&b.route_path))
    });
    Ok(RouteManifest { routes })
}

fn walk_dir(
    root: &Path,
    dir: &Path,
    layouts: &mut Vec<PathBuf>,
    routes: &mut Vec<RouteEntry>,
) -> std::io::Result<()> {
    let layout_path = dir.join("layout.tsx");
    let pushed_layout = if layout_path.is_file() {
        layouts.push(layout_path);
        true
    } else {
        false
    };

    let page_path = dir.join("page.tsx");
    if page_path.is_file() {
        let (route_path, segments, is_dynamic) = to_route_info(root, dir);
        routes.push(RouteEntry {
            route_path,
            is_dynamic,
            segments,
            page_file: page_path,
            layout_files: layouts.clone(),
        });
    }

    let mut subdirs = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            subdirs.push(path);
        }
    }
    subdirs.sort();
    for sub in subdirs {
        walk_dir(root, &sub, layouts, routes)?;
    }

    if pushed_layout {
        layouts.pop();
    }
    Ok(())
}

fn to_route_info(root: &Path, dir: &Path) -> (String, Vec<RouteSegment>, bool) {
    let rel = dir.strip_prefix(root).unwrap_or(Path::new(""));
    let mut url_parts = Vec::new();
    let mut segments = Vec::new();
    let mut is_dynamic = false;
    for comp in rel.components() {
        let s = comp.as_os_str().to_string_lossy();
        // Route groups `(group)` are omitted from URL paths like Next.js.
        if s.starts_with('(') && s.ends_with(')') {
            continue;
        }
        if let Some(inner) = s.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
            is_dynamic = true;
            if let Some(catch) = inner.strip_prefix("...") {
                url_parts.push(format!("*{catch}"));
                segments.push(RouteSegment::CatchAll(catch.to_string()));
            } else {
                url_parts.push(format!(":{inner}"));
                segments.push(RouteSegment::Param(inner.to_string()));
            }
        } else {
            url_parts.push(s.to_string());
            segments.push(RouteSegment::Static(s.to_string()));
        }
    }
    let route_path = if url_parts.is_empty() {
        "/".to_string()
    } else {
        format!("/{}", url_parts.join("/"))
    };
    (route_path, segments, is_dynamic)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn scans_nextjs_app_routes_and_layouts() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let temp_root = std::env::temp_dir().join(format!("pingnative_router_test_{nonce}"));
        let app_dir = temp_root.join("app");
        fs::create_dir_all(app_dir.join("login")).unwrap();
        fs::create_dir_all(app_dir.join("dashboard")).unwrap();
        fs::write(
            app_dir.join("layout.tsx"),
            "export default function RootLayout() {}",
        )
        .unwrap();
        fs::write(
            app_dir.join("page.tsx"),
            "export default function Home() {}",
        )
        .unwrap();
        fs::write(
            app_dir.join("login").join("page.tsx"),
            "export default function Login() {}",
        )
        .unwrap();
        fs::write(
            app_dir.join("dashboard").join("layout.tsx"),
            "export default function DashboardLayout() {}",
        )
        .unwrap();
        fs::write(
            app_dir.join("dashboard").join("page.tsx"),
            "export default function Dashboard() {}",
        )
        .unwrap();

        let manifest = scan_app_dir(&app_dir).unwrap();
        let paths: Vec<&str> = manifest
            .routes
            .iter()
            .map(|r| r.route_path.as_str())
            .collect();
        assert_eq!(paths, vec!["/", "/dashboard", "/login"]);
        assert_eq!(manifest.routes[0].layout_files.len(), 1);
        assert_eq!(manifest.routes[1].layout_files.len(), 2);
        assert!(manifest.routes[1].layout_files[1].ends_with("dashboard/layout.tsx"));

        let _ = fs::remove_dir_all(&temp_root);
    }

    #[test]
    fn matches_dynamic_routes_search_params_deep_links_and_history() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let temp_root = std::env::temp_dir().join(format!("pingnative_dyn_router_{nonce}"));
        let app_dir = temp_root.join("app");
        fs::create_dir_all(app_dir.join("customers").join("[id]")).unwrap();
        fs::create_dir_all(app_dir.join("customers").join("new")).unwrap();
        fs::write(
            app_dir.join("page.tsx"),
            "export default function Home() {}",
        )
        .unwrap();
        fs::write(
            app_dir.join("customers").join("[id]").join("page.tsx"),
            "export default function CustomerDetail() {}",
        )
        .unwrap();
        fs::write(
            app_dir.join("customers").join("new").join("page.tsx"),
            "export default function NewCustomer() {}",
        )
        .unwrap();

        let manifest = scan_app_dir(&app_dir).unwrap();
        // Static route `/customers/new` must win over `/customers/:id`.
        let static_match = manifest.match_url("/customers/new").unwrap();
        assert_eq!(static_match.route_path, "/customers/new");
        assert!(static_match.params.is_empty());

        let dyn_match = manifest
            .match_url("pingnative://app/customers/cust_42?tab=orders&filter=active%20vip")
            .unwrap();
        assert_eq!(dyn_match.route_path, "/customers/:id");
        assert_eq!(dyn_match.pathname, "/customers/cust_42");
        assert_eq!(
            dyn_match.params.get("id").map(String::as_str),
            Some("cust_42")
        );
        assert_eq!(
            dyn_match.search_params.get("tab").map(String::as_str),
            Some("orders")
        );
        assert_eq!(
            dyn_match.search_params.get("filter").map(String::as_str),
            Some("active vip")
        );

        let mut hist = RouterHistory::new("/");
        hist.push("/customers/cust_42?tab=orders");
        hist.push("/dashboard");
        assert!(hist.can_go_back());
        assert_eq!(
            hist.back().as_deref(),
            Some("/customers/cust_42?tab=orders")
        );
        hist.replace("/login");
        assert_eq!(hist.current(), "/login");

        let _ = fs::remove_dir_all(&temp_root);
    }
}
