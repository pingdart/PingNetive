use pingnative_compiler::{compile_tsx_file_for_target, IrNativeApp};
use pingnative_runtime::{CompileTarget, RenderNode, RuntimeHost};
use std::path::PathBuf;
use std::time::Instant;

fn json_esc(s: &str) -> String {
    let mut out = String::from("\"");
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn collect_texts(node: &RenderNode, out: &mut Vec<String>) {
    if let Some(t) = &node.text {
        if !t.is_empty() {
            out.push(t.clone());
        }
    }
    for ch in &node.children {
        collect_texts(ch, out);
    }
}

fn count_svgs(node: &RenderNode) -> usize {
    let mut n = usize::from(node.tag == "svg" || node.svg_markup.is_some());
    for ch in &node.children {
        n += count_svgs(ch);
    }
    n
}

fn main() {
    let Some(arg) = std::env::args().nth(1) else {
        eprintln!("Usage: aot-worker-135 <page.tsx>");
        std::process::exit(2);
    };
    let path = PathBuf::from(arg);
    let t0 = Instant::now();
    match compile_tsx_file_for_target(&path, CompileTarget::MacOS) {
        Ok(ir) => {
            let compile_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let js_fns = ir.js_bundle.functions.len();
            let mut host = RuntimeHost::new(IrNativeApp::new(ir));
            let tree = host.tree();
            let mut texts = Vec::new();
            collect_texts(&tree, &mut texts);
            let svgs = count_svgs(&tree);
            let json_texts: Vec<String> = texts.iter().map(|s| json_esc(s)).collect();
            println!(
                "{{\"ok\":true,\"compileMs\":{:.2},\"jsFns\":{},\"texts\":[{}],\"svgCount\":{}}}",
                compile_ms,
                js_fns,
                json_texts.join(","),
                svgs
            );
        }
        Err(e) => {
            let compile_ms = t0.elapsed().as_secs_f64() * 1000.0;
            println!(
                "{{\"ok\":false,\"compileMs\":{:.2},\"errorCode\":{},\"errorFile\":{},\"errorLine\":{},\"errorMsg\":{}}}",
                compile_ms,
                json_esc(&e.code),
                json_esc(e.file.as_deref().unwrap_or("")),
                e.line,
                json_esc(&e.message)
            );
        }
    }
}
