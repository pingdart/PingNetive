//! Next.js-compatible `app/` directory filesystem router for PingNative.

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteEntry {
    pub route_path: String,
    pub page_file: PathBuf,
    pub layout_files: Vec<PathBuf>,
}

#[derive(Debug, Clone, Default)]
pub struct RouteManifest {
    pub routes: Vec<RouteEntry>,
}

pub fn scan_app_dir(app_dir: &Path) -> std::io::Result<RouteManifest> {
    let mut routes = Vec::new();
    let mut layouts = Vec::new();
    if app_dir.exists() {
        walk_dir(app_dir, app_dir, &mut layouts, &mut routes)?;
    }
    routes.sort_by(|a, b| a.route_path.cmp(&b.route_path));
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
        routes.push(RouteEntry {
            route_path: to_route_path(root, dir),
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

fn to_route_path(root: &Path, dir: &Path) -> String {
    let rel = dir.strip_prefix(root).unwrap_or(Path::new(""));
    let mut segments = Vec::new();
    for comp in rel.components() {
        let s = comp.as_os_str().to_string_lossy();
        // Route groups `(group)` are omitted from URL paths like Next.js.
        if s.starts_with('(') && s.ends_with(')') {
            continue;
        }
        if let Some(param) = s.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
            segments.push(format!(":{param}"));
        } else {
            segments.push(s.to_string());
        }
    }
    if segments.is_empty() {
        "/".to_string()
    } else {
        format!("/{}", segments.join("/"))
    }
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

        let _ = fs::remove_dir_all(&temp_root);
    }
}
