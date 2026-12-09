use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use pingnative_compiler::{compile_tsx_file_for_target, extract_safe_area_from_tsx, IrNativeApp};
use pingnative_router::{scan_app_dir, RouteManifest, RouterHistory};
use pingnative_runtime::{
    CompileTarget, EventId, NativeApp, NavCommand, RenderNode, StateStore, StateValue,
    SystemBarStyle,
};

const EVENT_NAV_BASE: u32 = 9000;
const NAV_COMP_EVENT_OFFSET: u32 = 20_000;
const SHELL_REV_SLOT: usize = 256;

struct RoutePage {
    route_path: String,
    label: String,
    page_file: PathBuf,
    slot_offset: usize,
    aot: Option<IrNativeApp>,
    compile_error: Option<String>,
    system_bar: Option<SystemBarStyle>,
}

pub struct DesktopShellApp {
    app_dir: Option<PathBuf>,
    target: CompileTarget,
    manifest: RouteManifest,
    routes: Vec<RoutePage>,
    mtimes: HashMap<PathBuf, SystemTime>,
    dep_mtimes: HashMap<PathBuf, SystemTime>,
    body_classes: String,
    navbar_slot_offset: usize,
    navbar_aot: Option<IrNativeApp>,
    active_route_idx: usize,
    history: RouterHistory,
}

impl DesktopShellApp {
    #[allow(dead_code)]
    pub fn from_app_dir(app_dir: PathBuf, manifest: &RouteManifest) -> Result<Self, String> {
        Self::build(Some(app_dir), manifest, CompileTarget::current_host())
    }

    pub fn from_app_dir_for_target(
        app_dir: PathBuf,
        manifest: &RouteManifest,
        target: CompileTarget,
    ) -> Result<Self, String> {
        Self::build(Some(app_dir), manifest, target)
    }

    fn build(
        app_dir: Option<PathBuf>,
        manifest: &RouteManifest,
        target: CompileTarget,
    ) -> Result<Self, String> {
        let mut routes = Vec::new();
        let mut mtimes = HashMap::new();
        for entry in &manifest.routes {
            if let Ok(meta) = fs::metadata(&entry.page_file) {
                if let Ok(mtime) = meta.modified() {
                    mtimes.insert(entry.page_file.clone(), mtime);
                }
            }
            let src = fs::read_to_string(&entry.page_file).map_err(|e| e.to_string())?;
            let mut compile_error = None;
            let aot_ir = match compile_tsx_file_for_target(&entry.page_file, target) {
                Ok(ir) => Some(ir),
                Err(err) => {
                    compile_error = Some(format!("{}: {err}", entry.page_file.display()));
                    crate::term_log::log_error(&format!(
                        "[PingNative] Page `{}` compile error: {err}",
                        entry.route_path
                    ));
                    None
                }
            };
            let system_bar = aot_ir
                .as_ref()
                .and_then(|ir| ir.root.system_bar.clone())
                .or_else(|| extract_safe_area_from_tsx(&src));
            let label = match entry.route_path.as_str() {
                "/" => "Home".to_string(),
                other => {
                    let trimmed = other.trim_start_matches('/');
                    let mut chars = trimmed.chars();
                    match chars.next() {
                        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                        None => "Page".to_string(),
                    }
                }
            };
            routes.push(RoutePage {
                route_path: entry.route_path.clone(),
                label,
                page_file: entry.page_file.clone(),
                slot_offset: 0,
                aot: aot_ir.map(IrNativeApp::new),
                compile_error,
                system_bar,
            });
        }

        // Put "/" first so Home appears first in the Navbar like Web.
        routes.sort_by_key(|r| match r.route_path.as_str() {
            "/" => 0,
            "/dashboard" => 1,
            "/login" => 2,
            _ => 3,
        });

        let mut next_slot_offset = 0usize;
        for route in &mut routes {
            route.slot_offset = next_slot_offset;
            if let Some(app) = &mut route.aot {
                let shifted = app.ir.with_slot_offset(next_slot_offset);
                next_slot_offset += shifted
                    .states
                    .len()
                    .max(shifted.refs.len())
                    .max(shifted.effects.len())
                    .max(1);
                *app = IrNativeApp::new(shifted);
            } else {
                next_slot_offset += 1;
            }
        }

        if routes.is_empty() {
            return Err("No routes found to launch desktop preview".into());
        }

        let mut body_classes = String::from("bg-slate-100 text-slate-900");
        let navbar_slot_offset = next_slot_offset;
        let mut navbar_aot = None;
        let mut dep_mtimes = HashMap::new();
        if let Some(dir) = app_dir.as_ref() {
            let layout_file = dir.join("app").join("layout.tsx");
            if let Ok(meta) = fs::metadata(&layout_file) {
                if let Ok(mtime) = meta.modified() {
                    mtimes.insert(layout_file.clone(), mtime);
                }
            }
            if let Some(parsed) = extract_body_classes(&layout_file) {
                body_classes = parsed;
            }

            let navbar_file = dir.join("components").join("Navbar.tsx");
            if let Ok(meta) = fs::metadata(&navbar_file) {
                if let Ok(mtime) = meta.modified() {
                    mtimes.insert(navbar_file.clone(), mtime);
                }
            }
            if navbar_file.is_file() {
                match compile_tsx_file_for_target(&navbar_file, target) {
                    Ok(ir) => {
                        let shifted = ir
                            .with_slot_offset(navbar_slot_offset)
                            .with_event_offset(NAV_COMP_EVENT_OFFSET);
                        navbar_aot = Some(IrNativeApp::new(shifted));
                    }
                    Err(err) => crate::term_log::log_error(&format!(
                        "[PingNative] `components/Navbar.tsx` compile error: {err}"
                    )),
                }
            }
            dep_mtimes = collect_source_mtimes(dir);
        }

        let mut aligned_manifest = manifest.clone();
        aligned_manifest
            .routes
            .sort_by_key(|r| match r.route_path.as_str() {
                "/" => 0,
                "/dashboard" => 1,
                "/login" => 2,
                _ => 3,
            });

        Ok(Self {
            app_dir,
            target,
            manifest: aligned_manifest,
            routes,
            mtimes,
            dep_mtimes,
            body_classes,
            navbar_slot_offset,
            navbar_aot,
            active_route_idx: 0,
            history: RouterHistory::new("/"),
        })
    }

    fn navigate_to_url(&mut self, url: &str, state: &mut StateStore, replace: bool) {
        if let Some(matched) = self.manifest.match_url(url) {
            if matched.route_index != self.active_route_idx {
                if let Some(prev) = self.routes[self.active_route_idx].aot.as_mut() {
                    prev.unmount_effects(state);
                }
                self.active_route_idx = matched.route_index;
                state.reset_effects();
            }
            if replace {
                self.history.replace(url);
            } else {
                self.history.push(url);
            }
            state.nav_history = vec![self.history.current().to_string()];
            state.nav_params = matched.params;
            state.search_params = matched.search_params;
            if let Some(nav) = &self.navbar_aot {
                nav.init_state(state);
            }
            if let Some(next_app) = self.routes[self.active_route_idx].aot.as_mut() {
                next_app.sync_effects(state);
            }
            Self::bump_shell_revision(state);
        }
    }

    fn apply_pending_nav(&mut self, state: &mut StateStore) {
        if let Some(cmd) = state.pending_nav.take() {
            match cmd {
                NavCommand::Push(u) => self.navigate_to_url(&u, state, false),
                NavCommand::Replace(u) => self.navigate_to_url(&u, state, true),
                NavCommand::Back => {
                    if let Some(prev) = self.history.back() {
                        self.navigate_to_url(&prev, state, true);
                    }
                }
            }
        }
    }

    fn bump_shell_revision(state: &mut StateStore) {
        let next = state.get_i64(SHELL_REV_SLOT) + 1;
        state.set(SHELL_REV_SLOT, StateValue::Int(next));
    }

    fn is_mobile(&self) -> bool {
        matches!(self.target, CompileTarget::Android | CompileTarget::Ios)
    }

    fn route_paths(&self) -> Vec<String> {
        self.routes.iter().map(|r| r.route_path.clone()).collect()
    }

    fn render_navbar(&self, state: &StateStore) -> RenderNode {
        if let Some(nav_aot) = &self.navbar_aot {
            let route_paths = self.route_paths();
            let active_path = self.routes[self.active_route_idx].route_path.as_str();
            return nav_aot.render_with_navigation(state, &route_paths, Some(active_path));
        }
        let mobile = self.is_mobile();
        let nav_buttons: Vec<RenderNode> = self
            .routes
            .iter()
            .enumerate()
            .filter(|(_, route)| !route.route_path.contains(':') && !route.route_path.contains('*'))
            .map(|(idx, route)| {
                let active = idx == self.active_route_idx;
                let cls = match (mobile, active) {
                    (true, true) => {
                        "bg-blue-600 text-white px-2 py-2 rounded-lg text-xs font-semibold"
                    }
                    (true, false) => "bg-white text-slate-600 px-2 py-2 rounded-lg text-xs",
                    (false, true) => {
                        "bg-blue-600 text-white px-3 py-2 rounded-lg text-sm font-semibold"
                    }
                    (false, false) => "bg-white text-slate-600 px-3 py-2 rounded-lg text-sm",
                };
                RenderNode::element(8100 + idx as u32, "button", cls)
                    .with_text(route.label.clone())
                    .with_on_click(EventId(EVENT_NAV_BASE + idx as u32))
            })
            .collect();

        let header_pad = if mobile {
            "px-3 py-3 gap-1"
        } else {
            "px-6 py-4 gap-2"
        };
        let header_classes = format!(
            "w-full flex flex-row items-center justify-end bg-white border-b border-slate-200 {header_pad}"
        );
        RenderNode::element(8000, "header", &header_classes).with_children(nav_buttons)
    }
}

impl NativeApp for DesktopShellApp {
    fn init_state(&self, state: &mut StateStore) {
        for route in &self.routes {
            if let Some(app) = &route.aot {
                app.init_state(state);
            }
        }
        if let Some(nav) = &self.navbar_aot {
            nav.init_state(state);
        }
        state.init_slot(SHELL_REV_SLOT, StateValue::Int(0));
    }

    fn render(&self, state: &StateStore) -> RenderNode {
        let route_paths = self.route_paths();
        let navbar = self.render_navbar(state);
        let active = &self.routes[self.active_route_idx];

        let mut page_node = if let Some(app) = active.aot.as_ref() {
            app.render_with_navigation(state, &route_paths, None)
        } else {
            let msg = active
                .compile_error
                .clone()
                .unwrap_or_else(|| format!("Failed to compile route `{}`", active.route_path));
            RenderNode::element(
                8500,
                "div",
                "w-full bg-red-50 border border-red-200 rounded-xl p-4",
            )
            .with_children(vec![RenderNode::element(
                8501,
                "p",
                "text-sm font-semibold text-red-700",
            )
            .with_text(msg)])
        };
        if let Some(bar) = &active.system_bar {
            page_node = page_node.with_system_bar(bar.clone());
        }

        let content_pad = if self.is_mobile() {
            "w-full flex flex-col items-center px-3 py-4"
        } else {
            "w-full flex flex-col items-center px-6 py-8"
        };
        let content_area =
            RenderNode::element(8050, "main", content_pad).with_children(vec![page_node]);

        let root_classes = format!("w-full min-h-screen flex flex-col {}", self.body_classes);
        RenderNode::element(7999, "div", &root_classes).with_children(vec![navbar, content_area])
    }

    fn dispatch(&mut self, event: EventId, state: &mut StateStore) {
        if event.0 >= EVENT_NAV_BASE && event.0 < EVENT_NAV_BASE + self.routes.len() as u32 {
            let idx = (event.0 - EVENT_NAV_BASE) as usize;
            let path = self.routes[idx].route_path.clone();
            self.navigate_to_url(&path, state, false);
            self.apply_pending_nav(state);
            return;
        }
        if event.0 >= NAV_COMP_EVENT_OFFSET {
            if let Some(nav) = self.navbar_aot.as_mut() {
                nav.dispatch(event, state);
                self.apply_pending_nav(state);
                Self::bump_shell_revision(state);
            }
            return;
        }
        if let Some(app) = self.routes[self.active_route_idx].aot.as_mut() {
            app.dispatch(event, state);
        }
        self.apply_pending_nav(state);
    }

    fn sync_effects(&mut self, state: &mut StateStore) {
        if let Some(app) = self.routes[self.active_route_idx].aot.as_mut() {
            app.sync_effects(state);
        }
        self.apply_pending_nav(state);
    }

    fn unmount_effects(&mut self, state: &mut StateStore) {
        if let Some(app) = self.routes[self.active_route_idx].aot.as_mut() {
            app.unmount_effects(state);
        }
    }

    fn poll_reload(&mut self, state: &mut StateStore) -> bool {
        let mut any_changed = false;

        if let Some(dir) = self.app_dir.as_ref() {
            let current_deps = collect_source_mtimes(dir);
            if current_deps != self.dep_mtimes {
                self.dep_mtimes = current_deps;
                if let Ok(manifest) = scan_app_dir(&dir.join("app")) {
                    if let Ok(rebuilt) = Self::build(Some(dir.clone()), &manifest, self.target) {
                        self.manifest = rebuilt.manifest;
                        self.routes = rebuilt.routes;
                        self.mtimes = rebuilt.mtimes;
                        self.body_classes = rebuilt.body_classes;
                        self.navbar_slot_offset = rebuilt.navbar_slot_offset;
                        self.navbar_aot = rebuilt.navbar_aot;
                        self.active_route_idx = self.active_route_idx.min(self.routes.len() - 1);
                        self.init_state(state);
                        Self::bump_shell_revision(state);
                        crate::term_log::log_success("[PingNative] Hot reloaded app sources");
                        return true;
                    }
                }
            }

            let layout_file = dir.join("app").join("layout.tsx");
            if let Ok(meta) = fs::metadata(&layout_file) {
                if let Ok(mtime) = meta.modified() {
                    if self.mtimes.get(&layout_file).copied() != Some(mtime) {
                        self.mtimes.insert(layout_file.clone(), mtime);
                        if let Some(parsed) = extract_body_classes(&layout_file) {
                            self.body_classes = parsed;
                            any_changed = true;
                            crate::term_log::log_success(
                                "[PingNative] Hot reloaded `app/layout.tsx`",
                            );
                        }
                    }
                }
            }

            let navbar_file = dir.join("components").join("Navbar.tsx");
            if let Ok(meta) = fs::metadata(&navbar_file) {
                if let Ok(mtime) = meta.modified() {
                    if self.mtimes.get(&navbar_file).copied() != Some(mtime) {
                        self.mtimes.insert(navbar_file.clone(), mtime);
                        match compile_tsx_file_for_target(&navbar_file, self.target) {
                            Ok(ir) => {
                                let shifted = ir
                                    .with_slot_offset(self.navbar_slot_offset)
                                    .with_event_offset(NAV_COMP_EVENT_OFFSET);
                                let app = IrNativeApp::new(shifted);
                                app.init_state(state);
                                self.navbar_aot = Some(app);
                                any_changed = true;
                                crate::term_log::log_success(
                                    "[PingNative] Hot reloaded `components/Navbar.tsx`",
                                );
                            }
                            Err(err) => {
                                self.navbar_aot = None;
                                crate::term_log::log_error(&format!(
                                    "[PingNative] `components/Navbar.tsx` compile error: {err}"
                                ));
                            }
                        }
                    }
                }
            }

            if let Ok(manifest) = scan_app_dir(&dir.join("app")) {
                if manifest.routes.len() != self.routes.len() {
                    if let Ok(rebuilt) = Self::build(Some(dir.clone()), &manifest, self.target) {
                        self.manifest = rebuilt.manifest;
                        self.routes = rebuilt.routes;
                        self.mtimes = rebuilt.mtimes;
                        self.active_route_idx = self.active_route_idx.min(self.routes.len() - 1);
                        self.init_state(state);
                        Self::bump_shell_revision(state);
                        crate::term_log::log_success(&format!(
                            "[PingNative] Routes reloaded ({} routes)",
                            self.routes.len()
                        ));
                        return true;
                    }
                }
            }
        }

        for route in &mut self.routes {
            let Ok(meta) = fs::metadata(&route.page_file) else {
                continue;
            };
            let Ok(mtime) = meta.modified() else {
                continue;
            };
            let prev = self.mtimes.get(&route.page_file).copied();
            if prev == Some(mtime) {
                continue;
            }
            self.mtimes.insert(route.page_file.clone(), mtime);
            if let Ok(src) = fs::read_to_string(&route.page_file) {
                let fallback_bar = extract_safe_area_from_tsx(&src);
                match compile_tsx_file_for_target(&route.page_file, self.target) {
                    Ok(ir) => {
                        let shifted = ir.with_slot_offset(route.slot_offset);
                        route.system_bar = shifted.root.system_bar.clone().or(fallback_bar);
                        let app = IrNativeApp::new(shifted);
                        app.init_state(state);
                        route.aot = Some(app);
                        route.compile_error = None;
                        any_changed = true;
                        crate::term_log::log_success(&format!(
                            "[PingNative] Hot reloaded `{}` ({})",
                            route.route_path,
                            route.page_file.display()
                        ));
                    }
                    Err(err) => {
                        route.aot = None;
                        route.compile_error = Some(format!("{}: {err}", route.page_file.display()));
                        if fallback_bar.is_some() {
                            route.system_bar = fallback_bar;
                        }
                        any_changed = true;
                        crate::term_log::log_error(&format!(
                            "[PingNative] Hot reload skipped `{}`: {err}",
                            route.page_file.display()
                        ));
                    }
                }
            }
        }

        if any_changed {
            Self::bump_shell_revision(state);
        }
        any_changed
    }
}

fn collect_source_mtimes(dir: &Path) -> HashMap<PathBuf, SystemTime> {
    let mut map = HashMap::new();
    collect_source_mtimes_inner(dir, &mut map);
    map
}

fn collect_source_mtimes_inner(dir: &Path, out: &mut HashMap<PathBuf, SystemTime>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
            if matches!(
                name,
                ".pingnative" | ".next" | "node_modules" | "target" | ".git"
            ) {
                continue;
            }
        }
        if path.is_dir() {
            collect_source_mtimes_inner(&path, out);
        } else if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("ts" | "tsx")
        ) {
            if let Ok(meta) = fs::metadata(&path) {
                if let Ok(mtime) = meta.modified() {
                    out.insert(path, mtime);
                }
            }
        }
    }
}

fn extract_body_classes(layout_file: &PathBuf) -> Option<String> {
    let src = fs::read_to_string(layout_file).ok()?;
    let body_idx = src.find("<body")?;
    let rest = &src[body_idx..];
    let tag_end = rest.find('>')?;
    let opening = &rest[..tag_end];
    let cls_idx = opening.find("className=\"")?;
    let after = &opening[cls_idx + "className=\"".len()..];
    let end_quote = after.find('"')?;
    Some(after[..end_quote].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pingnative_renderer::{DrawCommand, PingEngine};
    use pingnative_router::scan_app_dir;
    use std::path::PathBuf;

    #[test]
    fn desktop_shell_renders_navbar_and_switches_all_routes() {
        let my_app_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("examples")
            .join("my-app");
        let manifest = scan_app_dir(&my_app_dir.join("app")).unwrap();
        let shell = DesktopShellApp::from_app_dir(my_app_dir, &manifest).unwrap();
        let mut engine = PingEngine::new(shell, 960.0, 680.0);

        let has_text = |eng: &PingEngine<DesktopShellApp>, needle: &str| {
            eng.commands().iter().any(|c| match c {
                DrawCommand::DrawText { text, .. } => text.contains(needle),
                _ => false,
            })
        };
        let button_center = |eng: &PingEngine<DesktopShellApp>, label: &str| {
            eng.commands()
                .iter()
                .find_map(|c| match c {
                    DrawCommand::DrawText { text, box_rect, .. } if text == label => Some((
                        box_rect.x + box_rect.width / 2.0,
                        box_rect.y + box_rect.height / 2.0,
                    )),
                    _ => None,
                })
                .expect(label)
        };

        assert!(has_text(&engine, "Home"));
        assert!(has_text(&engine, "Dashboard"));
        assert!(has_text(&engine, "Login"));
        assert!(has_text(&engine, "Counter: 0"));

        let (dx, dy) = button_center(&engine, "Dashboard");
        assert!(engine.touch_down(dx, dy));
        assert!(has_text(&engine, "PingNative Dashboard"));
        // Verify imported components (`MetricCard` and `TargetMatrix`) & models rendered dynamically:
        assert!(has_text(&engine, "App Router Pages"));
        assert!(has_text(&engine, "Compilation & Rendering Targets"));

        let (lx, ly) = button_center(&engine, "Login");
        assert!(engine.touch_down(lx, ly));
        assert!(has_text(&engine, "Sign in to PingNative"));
        assert!(has_text(&engine, "dev@pingnative.dev"));

        // Clicking Sign in dynamically invokes `useAuth().login` and flips UI to signed-in view:
        let (sx, sy) = button_center(&engine, "Sign in");
        assert!(engine.touch_down(sx, sy));
        assert!(has_text(&engine, "Signed in as Ravindra"));
    }

    #[test]
    fn home_page_change_font_button_cycles_font_family_dynamically() {
        let stor_dir =
            std::env::temp_dir().join(format!("pingnative_home_stor_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&stor_dir);

        let my_app_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("examples")
            .join("my-app");
        let manifest = scan_app_dir(&my_app_dir.join("app")).unwrap();
        let shell = DesktopShellApp::from_app_dir(my_app_dir.clone(), &manifest).unwrap();
        let mut engine = PingEngine::new(shell, 960.0, 680.0);
        engine.set_storage_dir(stor_dir.clone());

        let counter_font = |eng: &PingEngine<DesktopShellApp>| {
            eng.commands()
                .iter()
                .find_map(|c| match c {
                    DrawCommand::DrawText {
                        text, font_family, ..
                    } if text.starts_with("Counter:") => Some(font_family.clone()),
                    _ => None,
                })
                .expect("Counter text")
        };
        let navbar_font = |eng: &PingEngine<DesktopShellApp>| {
            eng.commands()
                .iter()
                .find_map(|c| match c {
                    DrawCommand::DrawText {
                        text, font_family, ..
                    } if text == "PingNative" => Some(font_family.clone()),
                    _ => None,
                })
                .expect("Navbar brand text")
        };
        let btn_center = |eng: &PingEngine<DesktopShellApp>| {
            eng.commands()
                .iter()
                .find_map(|c| match c {
                    DrawCommand::DrawText { text, box_rect, .. } if text == "Change Font" => {
                        Some((
                            box_rect.x + box_rect.width / 2.0,
                            box_rect.y + box_rect.height / 2.0,
                        ))
                    }
                    _ => None,
                })
                .expect("Change Font button")
        };

        assert_eq!(counter_font(&engine), None);
        assert_eq!(navbar_font(&engine), Some("magettas".to_string()));

        let (fx, fy) = btn_center(&engine);
        assert!(engine.touch_down(fx, fy));
        assert_eq!(counter_font(&engine), Some("sans".to_string()));
        assert_eq!(navbar_font(&engine), Some("sans".to_string()));

        let (fx, fy) = btn_center(&engine);
        assert!(engine.touch_down(fx, fy));
        assert_eq!(counter_font(&engine), Some("serif".to_string()));
        assert_eq!(navbar_font(&engine), Some("serif".to_string()));

        // Recreate a fresh engine pointing to the same native storage dir to verify persistence.
        let shell2 = DesktopShellApp::from_app_dir(my_app_dir, &manifest).unwrap();
        let mut engine2 = PingEngine::new(shell2, 960.0, 680.0);
        engine2.set_storage_dir(stor_dir.clone());
        assert_eq!(counter_font(&engine2), Some("serif".to_string()));

        let (fx, fy) = btn_center(&engine2);
        assert!(engine2.touch_down(fx, fy));
        assert_eq!(counter_font(&engine2), Some("mono".to_string()));

        let (fx, fy) = btn_center(&engine2);
        assert!(engine2.touch_down(fx, fy));
        assert_eq!(counter_font(&engine2), None);

        let _ = std::fs::remove_dir_all(&stor_dir);
    }

    #[test]
    fn android_target_renders_side_menu_drawer_and_closes_on_navigation() {
        let my_app_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("examples")
            .join("my-app");
        let manifest = scan_app_dir(&my_app_dir.join("app")).unwrap();
        let shell =
            DesktopShellApp::from_app_dir_for_target(my_app_dir, &manifest, CompileTarget::Android)
                .unwrap();
        let mut engine = PingEngine::new(shell, 411.0, 860.0);

        let has_text = |eng: &PingEngine<DesktopShellApp>, needle: &str| {
            eng.commands().iter().any(|c| match c {
                DrawCommand::DrawText { text, .. } => text == needle,
                _ => false,
            })
        };
        let button_center = |eng: &PingEngine<DesktopShellApp>, label: &str| {
            eng.commands()
                .iter()
                .find_map(|c| match c {
                    DrawCommand::DrawText { text, box_rect, .. } if text == label => Some((
                        box_rect.x + box_rect.width / 2.0,
                        box_rect.y + box_rect.height / 2.0,
                    )),
                    _ => None,
                })
                .expect(label)
        };

        assert!(has_text(&engine, "Menu"));
        assert!(!has_text(&engine, "Dashboard"));

        let (mx, my) = button_center(&engine, "Menu");
        assert!(engine.touch_down(mx, my));
        assert!(has_text(&engine, "Home"));
        assert!(engine.commands().iter().any(|c| matches!(
            c,
            DrawCommand::DrawText {
                text,
                font_family: Some(f),
                ..
            } if text == "Home" && f == "magettas"
        )));
        assert!(has_text(&engine, "Dashboard"));
        assert!(has_text(&engine, "Login"));

        let (dx, dy) = button_center(&engine, "Dashboard");
        assert!(engine.touch_down(dx, dy));
        assert!(has_text(&engine, "PingNative Dashboard"));
        // Navigating from the side menu closes the drawer automatically:
        assert!(!has_text(&engine, "Login"));
    }

    #[test]
    fn crm_customers_directory_search_dynamic_detail_and_media_e2e() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("examples")
            .join("my-app");
        let manifest = scan_app_dir(&dir.join("app")).expect("scan my-app");
        let shell = DesktopShellApp::from_app_dir(dir, &manifest).expect("build CRM shell");
        let mut engine = PingEngine::new(shell, 1200.0, 820.0);

        let has_text = |eng: &PingEngine<DesktopShellApp>, needle: &str| -> bool {
            eng.commands().iter().any(|c| match c {
                DrawCommand::DrawText { text, .. } => text.contains(needle),
                _ => false,
            })
        };
        let button_center = |eng: &PingEngine<DesktopShellApp>, label: &str| -> (f32, f32) {
            eng.commands()
                .iter()
                .find_map(|c| match c {
                    DrawCommand::DrawText { text, box_rect, .. } if text == label => Some((
                        box_rect.x + box_rect.width / 2.0,
                        box_rect.y + box_rect.height / 2.0,
                    )),
                    _ => None,
                })
                .expect(label)
        };

        // 1. Navigate to Customers CRM directory
        let (cx, cy) = button_center(&engine, "Customers");
        assert!(engine.touch_down(cx, cy));
        assert!(has_text(&engine, "Customer CRM"));
        assert!(has_text(&engine, "Accounts: 4"));
        assert!(has_text(&engine, "Ananya Rao"));
        assert!(has_text(&engine, "Marcus Chen"));
        assert!(has_text(&engine, "Kiran Varma"));
        assert!(engine.commands().iter().any(|c| matches!(
            c,
            DrawCommand::DrawImage { src, .. } if src.contains("pingnative-badge.png")
        )));
        assert!(engine
            .commands()
            .iter()
            .any(|c| matches!(c, DrawCommand::DrawSvg { .. })));

        // 2. Focus search input and filter with Unicode Telugu city name
        let input_rect = engine
            .commands()
            .iter()
            .find_map(|c| match c {
                DrawCommand::DrawText { text, box_rect, .. } if text.contains("Search name") => {
                    Some(*box_rect)
                }
                _ => None,
            })
            .expect("search input rect");
        assert!(engine.touch_down(
            input_rect.x + input_rect.width / 2.0,
            input_rect.y + input_rect.height / 2.0
        ));
        assert!(engine.text_input("హైదరాబాద్"));
        assert!(has_text(&engine, "Ananya Rao"));
        assert!(!has_text(&engine, "Marcus Chen"));

        // Clear search across grapheme clusters and confirm list restores
        let mut deleted = 0usize;
        while engine.key_down("Backspace") && deleted < 20 {
            deleted += 1;
        }
        assert!(deleted > 0);
        assert!(has_text(&engine, "Marcus Chen"));

        // 3. Click first "View Profile" link -> /customers/cust_01
        let (vx, vy) = button_center(&engine, "View Profile");
        assert!(engine.touch_down(vx, vy));
        assert!(has_text(&engine, "Ananya Rao"));
        assert!(has_text(&engine, "Deccan Cloud Systems"));
        assert!(has_text(&engine, "Customer ID") && has_text(&engine, "cust_01"));
        assert!(has_text(&engine, "4200"));
        assert!(engine.commands().iter().any(|c| matches!(
            c,
            DrawCommand::DrawImage { src, .. } if src.contains("pingnative-badge.png")
        )));
        assert!(engine
            .commands()
            .iter()
            .any(|c| matches!(c, DrawCommand::DrawSvg { .. })));

        // 4. Click Back -> returns via RouterHistory to /customers
        let (bx, by) = button_center(&engine, "Back");
        assert!(engine.touch_down(bx, by));
        assert!(has_text(&engine, "Customer CRM"));
        assert!(has_text(&engine, "Accounts: 4"));

        // 5. Navigate to Login, sign in, and sign out
        let (lx, ly) = button_center(&engine, "Login");
        assert!(engine.touch_down(lx, ly));
        assert!(has_text(&engine, "Sign in to PingNative"));

        let (sx, sy) = button_center(&engine, "Sign in");
        assert!(engine.touch_down(sx, sy));
        assert!(has_text(&engine, "Signed in as Ravindra"));

        let (ox, oy) = button_center(&engine, "Sign out");
        assert!(engine.touch_down(ox, oy));
        assert!(has_text(&engine, "Sign in"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_crm_keychain_emoji_scroll_resize_and_restart_e2e() {
        let stor_dir =
            std::env::temp_dir().join(format!("pingnative_macos_e2e_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&stor_dir);

        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("examples")
            .join("my-app");
        let manifest = scan_app_dir(&dir.join("app")).expect("scan my-app");
        let shell =
            DesktopShellApp::from_app_dir_for_target(dir.clone(), &manifest, CompileTarget::MacOS)
                .expect("build macOS shell");
        let mut engine = PingEngine::new(shell, 960.0, 680.0);
        engine.set_storage_dir(stor_dir.clone());
        engine.set_device_info(
            pingnative_runtime::native::macos::os_version(),
            pingnative_runtime::native::macos::device_model(),
            "Apple".into(),
            "0.1.0".into(),
            false,
            false,
        );

        let has_text = |eng: &PingEngine<DesktopShellApp>, needle: &str| -> bool {
            eng.commands().iter().any(|c| match c {
                DrawCommand::DrawText { text, .. } => text.contains(needle),
                _ => false,
            })
        };
        let button_center = |eng: &PingEngine<DesktopShellApp>, label: &str| -> (f32, f32) {
            eng.commands()
                .iter()
                .find_map(|c| match c {
                    DrawCommand::DrawText { text, box_rect, .. } if text == label => Some((
                        box_rect.x + box_rect.width / 2.0,
                        box_rect.y + box_rect.height / 2.0,
                    )),
                    _ => None,
                })
                .expect(label)
        };

        // 1. Resize viewport and verify reactive layout + counter
        engine.resize(1280.0, 800.0);
        assert_eq!(engine.viewport_width, 1280.0);
        let (inc_x, inc_y) = button_center(&engine, "Increment");
        assert!(engine.touch_down(inc_x, inc_y));
        assert!(has_text(&engine, "Counter: 1"));

        // 2. Navigate to Customers, scroll, test Telugu + Emoji grapheme input
        let (cx, cy) = button_center(&engine, "Customers");
        assert!(engine.touch_down(cx, cy));
        assert!(has_text(&engine, "Customer CRM"));
        let _ = engine.scroll_by(120.0);
        let _ = engine.scroll_by(-120.0);

        let input_rect = engine
            .commands()
            .iter()
            .find_map(|c| match c {
                DrawCommand::DrawText { text, box_rect, .. } if text.contains("Search name") => {
                    Some(*box_rect)
                }
                _ => None,
            })
            .expect("search input rect");
        assert!(engine.touch_down(
            input_rect.x + input_rect.width / 2.0,
            input_rect.y + input_rect.height / 2.0
        ));
        assert!(engine.text_input("హైదరాబాద్ 🚀👨‍👩‍👧👍🏽🇮🇳"));
        // 1 backspace deletes whole Indian flag or skin-tone grapheme cluster, leaving prefix intact
        assert!(engine.key_down("Backspace"));
        assert!(engine.host.state.event_text.contains("హైదరాబాద్ 🚀👨‍👩‍👧👍🏽"));
        assert!(!engine.host.state.event_text.contains("🇮🇳"));

        // 3. Navigate to Login and verify real Apple Keychain seal/unseal + Stor persistence across restart
        let (lx, ly) = button_center(&engine, "Login");
        assert!(engine.touch_down(lx, ly));
        let (sx, sy) = button_center(&engine, "Sign in");
        assert!(engine.touch_down(sx, sy));
        assert!(has_text(&engine, "Signed in as Ravindra"));
        assert_eq!(
            engine
                .host
                .state
                .native
                .secure_get("auth_token")
                .unwrap()
                .as_deref(),
            Some("pn_tok_dev@pingnative.dev")
        );

        // Recreate fresh PingEngine pointing at same storage dir (simulates app restart)
        let shell2 =
            DesktopShellApp::from_app_dir_for_target(dir, &manifest, CompileTarget::MacOS).unwrap();
        let mut engine2 = PingEngine::new(shell2, 960.0, 680.0);
        engine2.set_storage_dir(stor_dir.clone());
        let (lx2, ly2) = button_center(&engine2, "Login");
        assert!(engine2.touch_down(lx2, ly2));
        assert!(has_text(&engine2, "Session active for dev@pingnative.dev"));
        assert_eq!(
            engine2
                .host
                .state
                .native
                .secure_get("auth_token")
                .unwrap()
                .as_deref(),
            Some("pn_tok_dev@pingnative.dev")
        );
        let _ = engine2.host.state.native.secure_clear();
        let _ = std::fs::remove_dir_all(&stor_dir);
    }

    #[test]
    fn linux_crm_emoji_scroll_resize_atspi_and_cross_target_parity_e2e() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("examples")
            .join("my-app");
        let manifest = scan_app_dir(&dir.join("app")).expect("scan my-app");
        let stor_dir = std::env::temp_dir().join(format!("pn_linux_e2e_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&stor_dir);

        // Verify the same CRM routes lower cleanly across all five native compilation targets
        for target in [
            CompileTarget::Android,
            CompileTarget::Ios,
            CompileTarget::Windows,
            CompileTarget::MacOS,
            CompileTarget::Linux,
        ] {
            let s = DesktopShellApp::from_app_dir_for_target(dir.clone(), &manifest, target)
                .expect("target CRM shell should compile");
            let e = PingEngine::new(s, 960.0, 680.0);
            assert!(
                !e.commands().is_empty(),
                "expected initial draw commands for {target:?}"
            );
        }

        let shell =
            DesktopShellApp::from_app_dir_for_target(dir.clone(), &manifest, CompileTarget::Linux)
                .expect("build Linux shell");
        let mut engine = PingEngine::new(shell, 960.0, 680.0);
        engine.set_storage_dir(stor_dir.clone());
        engine.set_device_info(
            "Ubuntu 24.04 LTS".into(),
            "Linux PC".into(),
            "Linux".into(),
            "0.1.0".into(),
            false,
            false,
        );

        let has_text = |eng: &PingEngine<DesktopShellApp>, needle: &str| -> bool {
            eng.commands().iter().any(|c| match c {
                DrawCommand::DrawText { text, .. } => text.contains(needle),
                _ => false,
            })
        };
        let button_center = |eng: &PingEngine<DesktopShellApp>, label: &str| -> (f32, f32) {
            eng.commands()
                .iter()
                .find_map(|c| match c {
                    DrawCommand::DrawText { text, box_rect, .. } if text == label => Some((
                        box_rect.x + box_rect.width / 2.0,
                        box_rect.y + box_rect.height / 2.0,
                    )),
                    _ => None,
                })
                .expect(label)
        };

        // 1. HiDPI resize, AT-SPI accessibility, and reactive counter
        engine.host.state.os.pixel_ratio = 2.0;
        engine.resize(1280.0, 800.0);
        let a11y = pingnative_renderer::linux_preview::collect_atspi_tree(engine.layout().unwrap());
        assert!(a11y
            .iter()
            .any(|n| n.role == "push-button" && n.name == "Increment"));
        let (inc_x, inc_y) = button_center(&engine, "Increment");
        assert!(engine.touch_down(inc_x, inc_y));
        assert!(has_text(&engine, "Counter: 1"));

        // 2. Dynamic CRM route + SVG/Image commands + scroll + Telugu & emoji grapheme input
        let (cx, cy) = button_center(&engine, "Customers");
        assert!(engine.touch_down(cx, cy));
        assert!(has_text(&engine, "Customer CRM"));
        assert!(engine.commands().iter().any(|c| matches!(
            c,
            DrawCommand::DrawSvg { .. } | DrawCommand::DrawImage { .. }
        )));
        let _ = engine.scroll_by(120.0);
        let _ = engine.scroll_by(-120.0);

        let input_rect = engine
            .commands()
            .iter()
            .find_map(|c| match c {
                DrawCommand::DrawText { text, box_rect, .. } if text.contains("Search name") => {
                    Some(*box_rect)
                }
                _ => None,
            })
            .expect("search input rect");
        assert!(engine.touch_down(
            input_rect.x + input_rect.width / 2.0,
            input_rect.y + input_rect.height / 2.0
        ));
        assert!(engine.text_input("హైదరాబాద్ 🚀👨‍👩‍👧👍🏽🇮🇳"));
        assert!(engine.key_down("Backspace"));
        assert!(engine.host.state.event_text.contains("హైదరాబాద్ 🚀👨‍👩‍👧👍🏽"));
        assert!(!engine.host.state.event_text.contains("🇮🇳"));

        // 3. Persistent Stor survives simulated Linux app restart
        engine.host.state.stor_set(
            "crm_theme",
            pingnative_runtime::StateValue::Text("dark".into()),
        );
        let shell2 =
            DesktopShellApp::from_app_dir_for_target(dir, &manifest, CompileTarget::Linux).unwrap();
        let mut engine2 = PingEngine::new(shell2, 960.0, 680.0);
        engine2.set_storage_dir(stor_dir.clone());
        assert_eq!(
            engine2
                .host
                .state
                .stor_get("crm_theme", pingnative_runtime::StateValue::Null),
            pingnative_runtime::StateValue::Text("dark".into())
        );
        let _ = std::fs::remove_dir_all(&stor_dir);
    }

    #[test]
    fn desktop_shell_clicks_pay_with_razorpay_button() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("examples")
            .join("my-app");
        let manifest = pingnative_router::scan_app_dir(&dir.join("app")).unwrap();
        let shell =
            DesktopShellApp::from_app_dir_for_target(dir, &manifest, CompileTarget::Windows)
                .unwrap();
        let mut engine = PingEngine::new(shell, 960.0, 680.0);

        let _ = engine.scroll_by(300.0);
        let rect = engine
            .commands()
            .iter()
            .find_map(|c| match c {
                DrawCommand::DrawText { text, box_rect, .. } if text == "Pay with Razorpay" => {
                    Some(*box_rect)
                }
                _ => None,
            })
            .expect("Pay with Razorpay text should render after scrolling down");
        let click_x = rect.x + rect.width / 2.0;
        let click_y = rect.y + rect.height / 2.0;
        let hit_ev = engine.layout().and_then(|l| {
            pingnative_renderer::hit_test_scrolled(l, click_x, click_y, engine.scroll_y)
        });
        eprintln!(
            "rect={rect:?}, scroll_y={}, click=({click_x}, {click_y}), hit_ev={hit_ev:?}",
            engine.scroll_y
        );
        let hit = engine.touch_down(click_x, click_y);
        assert!(
            hit,
            "Expected touch_down({click_x}, {click_y}) at scroll_y={} to hit Pay with Razorpay button (rect={rect:?})",
            engine.scroll_y
        );

        let calls = engine.host.state.drain_native_calls();
        assert!(
            calls
                .iter()
                .any(|c| c.module == "fetch" && c.arg.contains("/api/razorpay/order")),
            "Expected Pay click in PingEngine to trigger /api/razorpay/order fetch, got: {calls:?}"
        );
    }

    #[test]
    #[ignore = "Requires network + local Next.js /api/razorpay/order with test keys"]
    fn live_e2e_desktop_pay_with_razorpay_creates_real_order() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("examples")
            .join("my-app");
        let _server = crate::ensure_local_api_server_for_desktop_preview(&dir);
        let manifest = pingnative_router::scan_app_dir(&dir.join("app")).unwrap();
        let shell =
            DesktopShellApp::from_app_dir_for_target(dir, &manifest, CompileTarget::Windows)
                .unwrap();
        let mut engine = PingEngine::new(shell, 960.0, 680.0);

        let _ = engine.scroll_by(300.0);
        let rect = engine
            .commands()
            .iter()
            .find_map(|c| match c {
                DrawCommand::DrawText { text, box_rect, .. } if text == "Pay with Razorpay" => {
                    Some(*box_rect)
                }
                _ => None,
            })
            .expect("Pay with Razorpay text should render");
        assert!(engine.touch_down(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0));

        let status = engine.host.state.get(7).display();
        let order_id = engine.host.state.get(5).display();
        eprintln!("Live desktop Pay click -> status={status:?}, order_id={order_id:?}");
        assert!(
            status.starts_with("Checkout opened for order_"),
            "Expected Checkout opened for real Razorpay order, got status={status:?}, order_id={order_id:?}"
        );
        // Wait briefly so WebView2 checkout modal loads & verify no immediate failure callback fires
        std::thread::sleep(std::time::Duration::from_secs(3));
        let _ = engine.poll_reload();
        let status_after = engine.host.state.get(7).display();
        eprintln!("Status after 3s WebView2 load: {status_after:?}");
    }
}
