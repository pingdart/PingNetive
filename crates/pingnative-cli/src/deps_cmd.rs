//! CLI `pingnative deps` subcommands (`check`, `list`, `inspect`, `report`).

use std::path::Path;

use pingnative_compiler::adapters::{all_native_adapters, lookup_native_adapter, DepCompatClass};
use pingnative_compiler::resolver::audit_project_dependencies;

fn esc_json(s: &str) -> String {
    format!(
        "\"{}\"",
        s.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
    )
}

pub fn run_deps_command(app_dir: &Path, sub_args: &[String], json: bool) -> Result<(), String> {
    let sub = sub_args.first().map(String::as_str).unwrap_or("check");
    match sub {
        "check" | "report" => {
            let audit = audit_project_dependencies(app_dir);
            if json {
                let pkgs: Vec<String> = audit
                    .packages
                    .iter()
                    .map(|p| {
                        format!(
                            "{{\"name\":{},\"version\":{},\"class\":{},\"adapter\":{},\"hazards\":[{}],\"notes\":{}}}",
                            esc_json(&p.name),
                            esc_json(p.installed_version.as_deref().or(p.declared_version.as_deref()).unwrap_or("uninstalled")),
                            esc_json(p.compat_class.as_str()),
                            esc_json(p.adapter_engine.as_deref().unwrap_or("none")),
                            p.hazards.iter().map(|h| esc_json(h)).collect::<Vec<_>>().join(","),
                            esc_json(&p.notes),
                        )
                    })
                    .collect();
                println!(
                    "{{\"appDir\":{},\"lockfile\":{},\"tsAliases\":{},\"circularCycles\":{},\"multiVersionPackages\":[{}],\"summary\":{{\"aotCompatible\":{},\"nativeAdapter\":{},\"partial\":{},\"webOnly\":{},\"serverOnly\":{},\"unsupported\":{}}},\"packages\":[{}]}}",
                    esc_json(&app_dir.display().to_string()),
                    audit.lockfile.as_deref().map(esc_json).unwrap_or_else(|| "null".into()),
                    audit.ts_aliases_loaded,
                    audit.circular_chains.len(),
                    audit.multi_version_packages.iter().map(|s| esc_json(s)).collect::<Vec<_>>().join(","),
                    audit.count_by(DepCompatClass::AotCompatible),
                    audit.count_by(DepCompatClass::NativeAdapter),
                    audit.count_by(DepCompatClass::PartiallyCompatible),
                    audit.count_by(DepCompatClass::WebOnly),
                    audit.count_by(DepCompatClass::ServerOnly),
                    audit.count_by(DepCompatClass::Unsupported),
                    pkgs.join(",")
                );
            } else {
                println!(
                    "PingNative Dependency Compatibility Report ({})",
                    app_dir.display()
                );
                println!(
                    "  Summary: aot-compatible={}, native-adapter={}, partial={}, web-only={}, server-only={}, unsupported={}",
                    audit.count_by(DepCompatClass::AotCompatible),
                    audit.count_by(DepCompatClass::NativeAdapter),
                    audit.count_by(DepCompatClass::PartiallyCompatible),
                    audit.count_by(DepCompatClass::WebOnly),
                    audit.count_by(DepCompatClass::ServerOnly),
                    audit.count_by(DepCompatClass::Unsupported),
                );
                println!(
                    "  Lockfile: {} | TS Path Aliases: {} | Circular Cycles: {} | Multi-version: {}",
                    audit.lockfile.as_deref().unwrap_or("none"),
                    audit.ts_aliases_loaded,
                    audit.circular_chains.len(),
                    audit.multi_version_packages.len()
                );
                if audit.packages.is_empty() {
                    println!("  No external NPM dependencies declared or imported.");
                } else {
                    for p in &audit.packages {
                        let ver = p
                            .installed_version
                            .as_deref()
                            .or(p.declared_version.as_deref())
                            .unwrap_or("uninstalled");
                        println!(
                            "  - {:<20} {:<10} [{}] {}",
                            p.name,
                            ver,
                            p.compat_class.as_str(),
                            p.notes
                        );
                        if !p.imported_symbols.is_empty() {
                            println!("      symbols: {}", p.imported_symbols.join(", "));
                        }
                        if !p.hazards.is_empty() {
                            println!("      hazards: {}", p.hazards.join(", "));
                        }
                    }
                }
            }
            if sub == "check" && audit.count_by(DepCompatClass::Unsupported) > 0 {
                return Err(format!(
                    "Found {} unsupported NPM dependency/hazard(s) in `{}`.",
                    audit.count_by(DepCompatClass::Unsupported),
                    app_dir.display()
                ));
            }
            Ok(())
        }
        "list" => {
            let adapters = all_native_adapters();
            if json {
                let items: Vec<String> = adapters
                    .iter()
                    .map(|a| {
                        format!(
                            "{{\"package\":{},\"class\":{},\"engine\":{},\"supportedApis\":[{}],\"unsupportedApis\":[{}]}}",
                            esc_json(a.package),
                            esc_json(a.compat_class.as_str()),
                            esc_json(a.engine),
                            a.supported_apis.iter().map(|s| esc_json(s)).collect::<Vec<_>>().join(","),
                            a.unsupported_apis.iter().map(|s| esc_json(s)).collect::<Vec<_>>().join(","),
                        )
                    })
                    .collect();
                println!("[{}]", items.join(","));
            } else {
                println!("PingNative Registered Compatibility Adapters ({}):", adapters.len());
                for a in adapters {
                    println!(
                        "  {:<20} [{}] -> {}",
                        a.package,
                        a.compat_class.as_str(),
                        a.engine
                    );
                }
            }
            Ok(())
        }
        "inspect" => {
            let pkg = sub_args
                .get(1)
                .filter(|s| !s.starts_with('-'))
                .ok_or_else(|| "Usage: pingnative deps inspect <package-name> [--app ...]".to_string())?;
            let audit = audit_project_dependencies(app_dir);
            let resolved = audit.packages.iter().find(|p| p.name == pkg.as_str());
            let spec = lookup_native_adapter(pkg);

            if json {
                println!(
                    "{{\"package\":{},\"registeredAdapter\":{},\"installed\":{},\"class\":{},\"engine\":{},\"supportedApis\":[{}],\"unsupportedApis\":[{}]}}",
                    esc_json(pkg),
                    spec.is_some(),
                    resolved.and_then(|r| r.installed_version.as_deref()).is_some(),
                    esc_json(
                        resolved
                            .map(|r| r.compat_class.as_str())
                            .or_else(|| spec.map(|s| s.compat_class.as_str()))
                            .unwrap_or("unknown")
                    ),
                    esc_json(spec.map(|s| s.engine).unwrap_or("none")),
                    spec.map(|s| s.supported_apis.iter().map(|x| esc_json(x)).collect::<Vec<_>>().join(",")).unwrap_or_default(),
                    spec.map(|s| s.unsupported_apis.iter().map(|x| esc_json(x)).collect::<Vec<_>>().join(",")).unwrap_or_default(),
                );
            } else {
                println!("Package Inspection: {pkg}");
                if let Some(s) = spec {
                    println!("  Classification  : {}", s.compat_class.as_str());
                    println!("  Native Engine   : {}", s.engine);
                    println!("  Supported APIs  : {}", s.supported_apis.join(", "));
                    println!(
                        "  Unsupported APIs: {}",
                        if s.unsupported_apis.is_empty() {
                            "none".into()
                        } else {
                            s.unsupported_apis.join(", ")
                        }
                    );
                    println!("  Notes           : {}", s.notes);
                } else {
                    println!("  No built-in adapter registered for `{pkg}`.");
                }
                if let Some(r) = resolved {
                    println!(
                        "  Installed Ver   : {}",
                        r.installed_version
                            .as_deref()
                            .or(r.declared_version.as_deref())
                            .unwrap_or("not in node_modules")
                    );
                    println!(
                        "  Used in Files   : {}",
                        if r.used_in_files.is_empty() {
                            "none (declared only)".into()
                        } else {
                            r.used_in_files.join(", ")
                        }
                    );
                }
            }
            Ok(())
        }
        other => Err(format!(
            "Unknown `pingnative deps` subcommand `{other}` (expected: check, list, inspect, report)"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn deps_check_and_list_audit_standard_npm_packages() {
        let tmp =
            std::env::temp_dir().join(format!("pingnative_deps_cli_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("app")).unwrap();
        fs::write(
            tmp.join("package.json"),
            r#"{"name":"npm-demo","dependencies":{"axios":"^1.7.0","zod":"^3.23.0","zustand":"^5.0.0","@prisma/client":"^5.0.0"}}"#,
        )
        .unwrap();
        fs::write(
            tmp.join("app/page.tsx"),
            "import axios from \"axios\";\nimport { z } from \"zod\";\nexport default function Page() { return <div>ok</div>; }\n",
        )
        .unwrap();

        assert!(run_deps_command(&tmp, &["check".into()], false).is_ok());
        assert!(run_deps_command(&tmp, &["list".into()], false).is_ok());
        assert!(run_deps_command(&tmp, &["inspect".into(), "axios".into()], false).is_ok());
        assert!(run_deps_command(&tmp, &["report".into()], true).is_ok());
        let _ = fs::remove_dir_all(&tmp);
    }
}
