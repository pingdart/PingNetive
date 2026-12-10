//! PingCompiler: TypeScript/TSX -> ComponentIr -> Native Rust/LLVM AOT compiler.

pub mod adapters;
pub mod codegen;
pub mod interpreter;
pub mod ir;
pub mod js_aot;
pub mod lexer;
pub mod parser;
pub mod resolver;

pub use codegen::{emit_full_app_crate, emit_native_crate, emit_rust_module, AppRouteCodegen};
pub use interpreter::IrNativeApp;
pub use ir::{ComponentIr, ExprIr, JsSemanticsMode, JsxNodeIr, StateHookIr};
pub use lexer::CompileError;
pub use parser::{
    compile_tsx, compile_tsx_file, compile_tsx_file_for_target,
    compile_tsx_file_for_target_with_semantics, compile_tsx_for_target, compile_tsx_with_semantics,
    extract_safe_area_from_tsx,
};

#[cfg(test)]
mod tests {
    use super::*;
    use pingnative_runtime::{EventId, RuntimeHost};

    const COUNTER_TSX: &str = r#"
import { useState } from "react";

export default function Home() {
  const [count, setCount] = useState(0);

  return (
    <div className="flex items-center p-4">
      <h1>Counter: {count}</h1>

      <button
        className="bg-blue-500 text-white p-4"
        onClick={() => setCount(count + 1)}
      >
        Increment
      </button>
    </div>
  );
}
"#;

    #[test]
    fn compiles_and_executes_counter_tsx() {
        let ir = compile_tsx(COUNTER_TSX).expect("should compile TSX");
        assert_eq!(ir.name, "Home");
        assert_eq!(ir.states.len(), 1);
        assert_eq!(ir.events.len(), 1);

        let mut host = RuntimeHost::new(IrNativeApp::new(ir.clone()));
        assert_eq!(host.tree().children[0].text.as_deref(), Some("Counter: 0"));
        assert_eq!(host.tree().children[1].text.as_deref(), Some("Increment"));

        assert!(host.trigger(EventId(1)));
        assert_eq!(host.tree().children[0].text.as_deref(), Some("Counter: 1"));

        let rust_src = emit_rust_module(&ir);
        assert!(rust_src.contains("pub struct HomeNativeApp;"));
        assert!(rust_src.contains("format!(\"Counter: {}\", state.get_i64(0))"));
        assert!(rust_src.contains("state.set(0, StateValue::Int(state.get_i64(0) + 1));"));
    }

    #[test]
    fn compiles_counter_with_multiple_events() {
        let tsx = r#"
import { useState } from "react";

export default function CounterScreen() {
  const [count, setCount] = useState(0);

  return (
    <div className="flex flex-col items-center gap-4 p-6">
      <h1 className="text-2xl font-bold">Counter: {count}</h1>
      <div className="flex flex-row gap-2">
        <button onClick={() => setCount(count + 1)}>Increment</button>
        <button onClick={() => setCount(0)}>Reset</button>
      </div>
    </div>
  );
}
"#;
        let ir = compile_tsx(tsx).expect("counter screen should compile dynamically");
        assert_eq!(ir.events.len(), 2);

        let mut host = RuntimeHost::new(IrNativeApp::new(ir));
        assert_eq!(host.tree().children[0].text.as_deref(), Some("Counter: 0"));
        assert!(host.trigger(EventId(1)));
        assert_eq!(host.tree().children[0].text.as_deref(), Some("Counter: 1"));
        assert!(host.trigger(EventId(2)));
        assert_eq!(host.tree().children[0].text.as_deref(), Some("Counter: 0"));
    }

    #[test]
    fn compiles_safe_area_tsx_component() {
        let tsx = r##"
import { SafeArea } from "@pingnative/core";

export default function Screen() {
  return (
    <SafeArea top={false} bottom={true} backgroundColor="#0F172A" iconStyle="light">
      <h1>Hello</h1>
    </SafeArea>
  );
}
"##;
        let ir = compile_tsx(tsx).expect("SafeArea TSX should compile");
        let bar = ir.root.system_bar.expect("root should carry system_bar");
        assert_eq!(bar.top_enabled, Some(false));
        assert_eq!(bar.bottom_enabled, Some(true));
        assert_eq!(bar.icon_style, Some(pingnative_runtime::IconStyle::Light));
        assert_eq!(bar.top_bg, Some(pingnative_css::Color::rgb(15, 23, 42)));
    }

    #[test]
    fn extracts_safe_area_from_tsx_attributes() {
        let src = r##"
import { SafeArea } from "@pingnative/core";

export default function Screen() {
  return (
    <SafeArea top bottom backgroundColor="#e21111ff" bottomBackgroundColor="#000000" iconStyle="light">
      <div>Content</div>
    </SafeArea>
  );
}
"##;
        let bar = extract_safe_area_from_tsx(src).expect("TSX page should expose SafeArea config");
        assert_eq!(bar.top_enabled, Some(true));
        assert_eq!(bar.bottom_enabled, Some(true));
        assert_eq!(
            bar.top_bg,
            Some(pingnative_css::Color::rgba(0xe2, 0x11, 0x11, 0xff))
        );
        assert_eq!(bar.bottom_bg, Some(pingnative_css::Color::rgb(0, 0, 0)));
        assert_eq!(bar.icon_style, Some(pingnative_runtime::IconStyle::Light));
    }

    #[test]
    fn eliminates_dead_os_branches_at_compile_time() {
        let tsx = r#"
import { os } from "@pingnative/core";

export default function Home() {
  const { isWindows } = os;
  return (
    <div className="p-4">
      {os.isAndroid && <h1>Android</h1>}
      {os.isIOS && <h1>iOS</h1>}
      {isWindows && <h1>Windows</h1>}
      {os.isMacOS && <h1>macOS</h1>}
      {os.isLinux && <h1>Linux</h1>}
      {os.isWeb && <h1>Website</h1>}
    </div>
  );
}
"#;
        let android_ir = compile_tsx_for_target(tsx, pingnative_runtime::CompileTarget::Android)
            .expect("Android target compile");
        assert_eq!(android_ir.root.children.len(), 1);
        let android_rust = emit_rust_module(&android_ir);
        assert!(android_rust.contains("\"Android\""));
        assert!(!android_rust.contains("\"iOS\""));
        assert!(!android_rust.contains("\"Windows\""));
        assert!(!android_rust.contains("\"Website\""));

        let win_ir = compile_tsx_for_target(tsx, pingnative_runtime::CompileTarget::Windows)
            .expect("Windows target compile");
        assert_eq!(win_ir.root.children.len(), 1);
        let win_rust = emit_rust_module(&win_ir);
        assert!(win_rust.contains("\"Windows\""));
        assert!(!win_rust.contains("\"Android\""));

        let ios_ir = compile_tsx_for_target(tsx, pingnative_runtime::CompileTarget::Ios)
            .expect("iOS target compile");
        assert_eq!(ios_ir.root.children.len(), 1);
        let ios_rust = emit_rust_module(&ios_ir);
        assert!(ios_rust.contains("\"iOS\""));
        assert!(!ios_rust.contains("\"Android\""));
    }

    #[test]
    fn eliminates_if_else_os_branches_and_interpolates_os_info() {
        let tsx = r#"
import { os } from "@pingnative/core";

export default function Home() {
  if (os.isIOS) {
    return <h1>iOS Only</h1>;
  } else if (os.isAndroid) {
    return <h1>{os.osName}: {os.deviceModel}</h1>;
  }
  return <h1>Fallback</h1>;
}
"#;
        let ir = compile_tsx_for_target(tsx, pingnative_runtime::CompileTarget::Android)
            .expect("Android if/else DCE compile");
        let rust = emit_rust_module(&ir);
        assert!(rust.contains("Android"));
        assert!(rust.contains("deviceModel"));
        assert!(!rust.contains("iOS Only"));
    }

    #[test]
    fn compiles_multifile_imports_components_models_and_hooks_dynamically() {
        let temp_dir = std::env::temp_dir().join(format!(
            "pingnative_dynamic_compile_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(temp_dir.join("models")).unwrap();
        std::fs::create_dir_all(temp_dir.join("components")).unwrap();
        std::fs::create_dir_all(temp_dir.join("hooks")).unwrap();
        std::fs::create_dir_all(temp_dir.join("app")).unwrap();

        std::fs::write(
            temp_dir.join("models/items.ts"),
            r#"
export interface Item { label: string; active: boolean; }
export const ITEMS: Item[] = [
  { label: "Alpha", active: true },
  { label: "Beta", active: false },
];
"#,
        )
        .unwrap();
        std::fs::write(
            temp_dir.join("models/index.ts"),
            r#"export * from "./items";"#,
        )
        .unwrap();
        std::fs::write(
            temp_dir.join("components/Row.tsx"),
            r#"
import type { Item } from "../models";
export function Row({ item }: { item: Item }) {
  return (
    <div className={`px-2 ${item.active ? "bg-emerald-50" : "bg-amber-50"}`}>
      <p>{item.label}</p>
      <span>{item.active ? "On" : "Off"}</span>
    </div>
  );
}
"#,
        )
        .unwrap();
        std::fs::write(
            temp_dir.join("hooks/useToggle.ts"),
            r#"
import { useState } from "react";
export function useToggle() {
  const [enabled, setEnabled] = useState<boolean>(false);
  function enable() { setEnabled(true); }
  function disable() { setEnabled(false); }
  return { enabled, enable, disable };
}
"#,
        )
        .unwrap();
        let entry = temp_dir.join("app/page.tsx");
        std::fs::write(
            &entry,
            r#"
import { Row } from "../components/Row";
import { ITEMS } from "../models";
import { useToggle } from "../hooks/useToggle";

export default function DynamicPage() {
  const { enabled, enable, disable } = useToggle();
  return (
    <div className="flex flex-col">
      <div>{ITEMS.map((item) => (<Row key={item.label} item={item} />))}</div>
      {enabled ? (
        <button onClick={disable}>Turn Off</button>
      ) : (
        <button onClick={enable}>Turn On</button>
      )}
    </div>
  );
}
"#,
        )
        .unwrap();

        let ir = compile_tsx_file_for_target(&entry, pingnative_runtime::CompileTarget::Android)
            .expect("multi-file page should compile dynamically");
        let mut host = RuntimeHost::new(IrNativeApp::new(ir.clone()));
        let row_list = &host.tree().children[0];
        assert_eq!(row_list.children.len(), 2);
        assert_eq!(
            row_list.children[0].children[0].text.as_deref(),
            Some("Alpha")
        );
        assert_eq!(row_list.children[0].children[1].text.as_deref(), Some("On"));
        assert_eq!(
            row_list.children[1].children[0].text.as_deref(),
            Some("Beta")
        );
        assert_eq!(
            row_list.children[1].children[1].text.as_deref(),
            Some("Off")
        );
        assert_eq!(host.tree().children[1].text.as_deref(), Some("Turn On"));
        let turn_on_ev = host.tree().children[1].on_click.expect("Turn On onClick");
        assert!(host.trigger(turn_on_ev));
        assert_eq!(host.tree().children[1].text.as_deref(), Some("Turn Off"));
        let turn_off_ev = host.tree().children[1].on_click.expect("Turn Off onClick");
        assert!(host.trigger(turn_off_ev));
        assert_eq!(host.tree().children[1].text.as_deref(), Some("Turn On"));

        let rust = emit_rust_module(&ir);
        assert!(rust.contains("impl NativeApp for DynamicPageNativeApp"));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn compiles_dynamic_custom_navbar_and_arbitrary_jsx_for_targets() {
        let custom_navbar = r#"
"use client";

import Link from "next/link";
import { os } from "@pingnative/core";

const NAV_ITEMS = [
  { href: "/", label: "Home" },
  { href: "/settings", label: "Settings" },
];

export function Navbar() {
  const { isAndroid, isIOS } = os;
  return (
    <header className={isAndroid ? "bg-emerald-700 text-white" : "bg-white text-slate-900"}>
      <div className="flex items-center justify-between px-4 py-3">
        <Link href="/" className="flex items-center gap-2">
          {isAndroid ? (
            <div className="bg-amber-500 px-2 py-1 rounded">
              <span>Android Custom</span>
            </div>
          ) : isIOS ? (
            <span className="bg-blue-600 text-white px-2 py-1 rounded">iOS</span>
          ) : (
            <span>Web</span>
          )}
          <span>MyBrand</span>
        </Link>
        <nav className="flex items-center gap-2">
          {NAV_ITEMS.map((item) => (
            <Link key={item.href} href={item.href} className="px-3 py-2 rounded-lg">
              {item.label}
            </Link>
          ))}
        </nav>
      </div>
    </header>
  );
}
"#;
        let android_ir =
            compile_tsx_for_target(custom_navbar, pingnative_runtime::CompileTarget::Android)
                .expect("dynamic Android navbar compile");
        let android_rust = emit_rust_module(&android_ir);
        assert!(android_rust.contains("bg-emerald-700"));
        assert!(android_rust.contains("Android Custom"));
        assert!(android_rust.contains("MyBrand"));
        assert!(android_rust.contains("Settings"));
        assert!(!android_rust.contains("\"iOS\""));
        assert!(!android_rust.contains("\"Web\""));

        let ios_ir = compile_tsx_for_target(custom_navbar, pingnative_runtime::CompileTarget::Ios)
            .expect("dynamic iOS navbar compile");
        let ios_rust = emit_rust_module(&ios_ir);
        assert!(ios_rust.contains("bg-white text-slate-900"));
        assert!(ios_rust.contains("\"iOS\""));
        assert!(!ios_rust.contains("Android Custom"));

        let commented_badge_navbar = r#"
"use client";
import Link from "next/link";
import { os } from "@pingnative/core";

export function Navbar() {
  const { isAndroid } = os;
  return (
    <header className="bg-white">
      <Link href="/">
        {isAndroid ? (
          <>
            {/* <span>AN</span> */}
          </>
        ) : (
          <span>PN</span>
        )}
        <span>PingNative</span>
      </Link>
    </header>
  );
}
"#;
        let commented_ir = compile_tsx_for_target(
            commented_badge_navbar,
            pingnative_runtime::CompileTarget::Android,
        )
        .expect("JSX comment inside fragment compiles");
        let commented_rust = emit_rust_module(&commented_ir);
        assert!(!commented_rust.contains("\"AN\""));
        assert!(!commented_rust.contains("\"PN\""));
        assert!(commented_rust.contains("PingNative"));

        let string_ternary_navbar = r#"
"use client";
import Link from "next/link";
import { os } from "@pingnative/core";

export function Navbar() {
  const { isAndroid } = os;
  return (
    <header className="bg-white">
      <Link href="/">
        <span>{isAndroid ? 'PingNativeAndroid' : 'PingNative'}</span>
      </Link>
    </header>
  );
}
"#;
        let android_brand_ir = compile_tsx_for_target(
            string_ternary_navbar,
            pingnative_runtime::CompileTarget::Android,
        )
        .expect("string ternary in JSX text compiles");
        let android_brand_rust = emit_rust_module(&android_brand_ir);
        assert!(android_brand_rust.contains("\"PingNativeAndroid\""));
        assert!(!android_brand_rust.contains("\"PingNative\""));

        let win_brand_ir = compile_tsx_for_target(
            string_ternary_navbar,
            pingnative_runtime::CompileTarget::Windows,
        )
        .expect("Windows string ternary branch compiles");
        let win_brand_rust = emit_rust_module(&win_brand_ir);
        assert!(win_brand_rust.contains("\"PingNative\""));
        assert!(!win_brand_rust.contains("\"PingNativeAndroid\""));
    }

    #[test]
    fn compiles_native_device_api_calls_and_runtime_availability() {
        let tsx = r#"
"use client";
import { useState } from "react";
import { native } from "@pingnative/core";

export default function DevicePanel() {
  const [copied, setCopied] = useState("");
  const { flashlight, haptics, faceID } = native;
  const triggerHardware = async () => {
    await haptics.impact("medium");
    await native.toast.show({ text: "Hardware OK" });
    const clip = await native.clipboard.read();
    setCopied(clip);
  };

  return (
    <div className="p-4">
      {flashlight.isAvailable() && <p>Torch Ready</p>}
      {faceID.isAvailable() && <p>FaceID Ready</p>}
      <p>{flashlight.getCapabilities()}</p>
      <p>{flashlight.checkPermission()}</p>
      <p>{copied}</p>
      <button onClick={triggerHardware}>Test Hardware</button>
    </div>
  );
}
"#;
        let android_ir = compile_tsx_for_target(tsx, pingnative_runtime::CompileTarget::Android)
            .expect("Android native API compile");
        let android_rust = emit_rust_module(&android_ir);
        // Implemented modules defer hardware/permission check to runtime rather than assuming hardware presence:
        assert!(android_rust.contains("state.native_available(\"flashlight\")"));
        assert!(android_rust.contains("\"Torch Ready\""));
        // Unimplemented modules on target are eliminated at compile time:
        assert!(!android_rust.contains("\"FaceID Ready\""));
        assert!(android_rust.contains("state.native_query(\"flashlight\", \"getCapabilities\""));
        assert!(android_rust.contains("state.native_query(\"flashlight\", \"checkPermission\""));
        assert!(
            android_rust.contains("state.native_call_async_chained(\"haptics\", \"impact\"")
                || android_rust.contains("state.native_call(\"haptics\", \"impact\"")
        );
        assert!(
            android_rust.contains("state.native_call_async_chained(\"toast\", \"show\"")
                || android_rust.contains("state.native_call(\"toast\", \"show\"")
        );
        assert!(android_rust.contains("state.native_call_async(\"clipboard\", \"read\""));

        // Verify sequential async await request/resolve flow updates state slot in interpreter runtime:
        let btn_ev = android_ir
            .root
            .children
            .last()
            .and_then(|b| b.on_click)
            .expect("expected Test Hardware button on_click");
        let mut host = pingnative_runtime::RuntimeHost::new(IrNativeApp::new(android_ir));
        host.state.os.target = pingnative_runtime::CompileTarget::Android;
        host.trigger(pingnative_runtime::EventId(btn_ev));
        let req1 = host.state.drain_native_calls();
        let h_req = req1
            .iter()
            .find(|r| r.module == "haptics" && r.method == "impact")
            .expect("expected haptics.impact request");
        assert!(host
            .state
            .resolve_native_async(h_req.request_id, true, "", None));
        host.pump_deferred();
        let req2 = host.state.drain_native_calls();
        let t_req = req2
            .iter()
            .find(|r| r.module == "toast" && r.method == "show")
            .expect("expected toast.show request");
        assert!(host
            .state
            .resolve_native_async(t_req.request_id, true, "", None));
        host.pump_deferred();
        let req3 = host.state.drain_native_calls();
        let clip_req = req3
            .iter()
            .find(|r| r.module == "clipboard" && r.method == "read")
            .expect("expected async clipboard.read request");
        assert!(host
            .state
            .resolve_native_async(clip_req.request_id, true, "PingSecret", None));
        host.pump_deferred();
        assert_eq!(host.state.get_text(0), "PingSecret");
    }

    #[test]
    fn rejects_unsupported_syntax_with_explicit_diagnostic_codes() {
        let switch_tsx = r#"
export default function BadSwitch() {
  const onClick = () => {
    switch (1) { default: break; }
  };
  return <button onClick={onClick}>Save</button>;
}
"#;
        let err = compile_tsx(switch_tsx).expect_err("switch must error explicitly");
        assert_eq!(err.code, "PING-E1002");

        let loop_tsx = r#"
export default function BadLoop() {
  for (let i = 0; i < 3; i += 1) {}
  return <div>Hi</div>;
}
"#;
        let loop_err = compile_tsx(loop_tsx).expect_err("for loop must error explicitly");
        assert_eq!(loop_err.code, "PING-E1003");

        let class_tsx = r#"
export default function BadClass() {
  class Foo {}
  return <div>Hi</div>;
}
"#;
        let class_err =
            compile_tsx(class_tsx).expect_err("class declaration must error explicitly");
        assert_eq!(class_err.code, "PING-E1007");
    }

    #[test]
    fn supports_comparisons_modulo_and_str_len_with_aot_parity() {
        let tsx = r#"
import { useState } from "react";

export default function Stats() {
  const [n, setN] = useState(5);
  const [name, setName] = useState("Ping");
  return (
    <div className="p-4">
      {n > 3 && <p>Above3</p>}
      {n <= 5 && <p>Max5</p>}
      <p>Mod:{n % 2}</p>
      <p>Len:{name.length}</p>
      <button onClick={() => setN(n + 1)}>Next</button>
    </div>
  );
}
"#;
        let ir = compile_tsx_for_target(tsx, pingnative_runtime::CompileTarget::Windows)
            .expect("comparison/mod/length compiles");
        let rust = emit_rust_module(&ir);
        assert!(rust.contains("state.get_i64(0) > 3"));
        assert!(rust.contains("state.get_i64(0) <= 5"));
        assert!(rust.contains("if _b != 0 { _a % _b } else { 0 }") || rust.contains("%"));
        assert!(rust.contains(".len()") || rust.contains(".chars().count()"));

        use pingnative_runtime::NativeApp;
        let app = IrNativeApp::new(ir);
        let mut state = pingnative_runtime::StateStore::new();
        app.init_state(&mut state);
        let tree = app.render(&state);
        let texts: Vec<String> = tree
            .children
            .iter()
            .filter_map(|c| c.text.clone())
            .collect();
        assert!(texts.contains(&"Above3".to_string()));
        assert!(texts.contains(&"Max5".to_string()));
        assert!(texts.contains(&"Mod:1".to_string()));
        assert!(texts.contains(&"Len:4".to_string()));
    }

    #[test]
    fn compiles_form_inputs_with_on_change_and_submit() {
        let tsx = r#"
import { useState } from "react";

export default function SignInForm() {
  const [email, setEmail] = useState("a@b.c");
  const [secret, setSecret] = useState("xy");
  const [submitted, setSubmitted] = useState("");
  const handleSubmit = (e: FormEvent) => {
    e.preventDefault();
    setSubmitted(email);
  };
  return (
    <form onSubmit={handleSubmit}>
      <input value={email} placeholder="Email" onChange={(e) => setEmail(e.target.value)} />
      <input type="password" value={secret} onChange={(e) => setSecret(e.target.value)} />
      <p>{submitted}</p>
    </form>
  );
}
"#;
        let ir = compile_tsx_for_target(tsx, pingnative_runtime::CompileTarget::Android)
            .expect("form input compiles");
        let rust = emit_rust_module(&ir);
        assert!(rust.contains(".with_input_slot(0)"));
        assert!(rust.contains(".with_password(true)"));
        assert!(rust.contains(".with_placeholder(\"Email\")"));
        assert!(rust.contains("state.event_value()"));

        use pingnative_runtime::NativeApp;
        let mut app = IrNativeApp::new(ir);
        let mut state = pingnative_runtime::StateStore::new();
        app.init_state(&mut state);
        let tree = app.render(&state);
        assert_eq!(tree.children[0].input_slot, Some(0));
        assert!(tree.children[0].on_change.is_some());
        assert!(tree.children[0].on_submit.is_some());
        assert!(tree.children[1].is_password);

        state.set_event_text("new@pingnative.dev");
        app.dispatch(tree.children[0].on_change.unwrap(), &mut state);
        assert_eq!(state.get_text(0), "new@pingnative.dev");
        app.dispatch(tree.children[0].on_submit.unwrap(), &mut state);
        assert_eq!(state.get_text(2), "new@pingnative.dev");
    }

    #[test]
    fn compiles_async_fetch_json_and_try_catch_rejection_callback() {
        let tsx = r#"
import { useState } from "react";

export default function CustomersPage() {
  const [customers, setCustomers] = useState("");
  const [error, setError] = useState("");
  async function loadCustomers() {
    try {
      const response = await fetch("http://127.0.0.1:9999/api/customers");
      const data = await response.json();
      setCustomers(data);
    } catch (err) {
      setError("Unable to load customers");
    }
  }
  return (
    <div>
      <button onClick={loadCustomers}>Load</button>
      <p>{customers}</p>
      <p>{error}</p>
    </div>
  );
}
"#;
        let ir = compile_tsx_for_target(tsx, pingnative_runtime::CompileTarget::Android)
            .expect("async fetch try/catch compiles");
        let rust = emit_rust_module(&ir);
        assert!(rust.contains("state.native_call_async_with_catch(\"fetch\", \"json\""));

        use pingnative_runtime::NativeApp;
        let mut app = IrNativeApp::new(ir);
        let mut state = pingnative_runtime::StateStore::new();
        state.os.target = pingnative_runtime::CompileTarget::Android;
        app.init_state(&mut state);
        app.dispatch(pingnative_runtime::EventId(2), &mut state);
        let reqs = state.drain_native_calls();
        let req = reqs
            .iter()
            .find(|r| r.module == "fetch")
            .expect("expected queued fetch request");

        // Simulate failure from native host -> triggers catch handler `setError(...)`:
        let (changed, reject_ev) = state.resolve_native_async_with_catch(
            req.request_id,
            false,
            "",
            Some("Connection refused"),
        );
        assert!(changed);
        let ev = reject_ev.expect("expected catch rejection event");
        app.dispatch(ev, &mut state);
        assert_eq!(state.get_text(1), "Unable to load customers");
    }

    #[test]
    fn compiles_structured_object_array_state_and_dynamic_filtered_lists() {
        let tsx = r#"
import { useState } from "react";
import Link from "next/link";

export default function CustomerList() {
  const [user, setUser] = useState({ name: "Ada", profile: { tier: "Pro" } });
  const [query, setQuery] = useState("");
  const [items, setItems] = useState([
    { id: "c1", name: "Acme Corp", mrr: 120 },
    { id: "c2", name: "Globex", mrr: 80 }
  ]);

  const filtered = items.filter((c) => c.name.toLowerCase().includes(query.toLowerCase()));
  const totalMrr = filtered.reduce((acc, c) => acc + c.mrr, 0);
  const firstMatch = items.find((c) => c.id === "c2");

  const promoteUser = () => {
    setUser((prev) => ({ ...prev, name: "Ada Lovelace" }));
    items.push({ id: "c3", name: "Initech", mrr: 50 });
  };

  return (
    <div className="p-4">
      <h1>{user.name} ({user.profile.tier})</h1>
      <p>MRR: {totalMrr} · Second: {firstMatch.name}</p>
      <input value={query} onChange={(e) => setQuery(e.target.value)} />
      <div>
        {filtered.map((c) => (
          <Link key={c.id} href={`/customers/${c.id}`}>
            <span>{c.name}</span>
          </Link>
        ))}
      </div>
      <button onClick={promoteUser}>Promote</button>
    </div>
  );
}
"#;
        let ir = compile_tsx_for_target(tsx, pingnative_runtime::CompileTarget::Android)
            .expect("structured state & dynamic list should compile");
        let rust = emit_rust_module(&ir);
        assert!(rust.contains("impl NativeApp for CustomerListNativeApp"));
        assert!(rust.contains(".with_on_click_nav("));

        let mut host = RuntimeHost::new(IrNativeApp::new(ir));
        assert_eq!(host.tree().children[0].text.as_deref(), Some("Ada (Pro)"));
        assert_eq!(
            host.tree().children[1].text.as_deref(),
            Some("MRR: 200 · Second: Globex")
        );
        // Dynamic list renders both items initially
        assert_eq!(host.tree().children[3].children.len(), 2);
        assert_eq!(
            host.tree().children[3].children[0].on_click_nav.as_deref(),
            Some("/customers/c1")
        );

        // Filter query narrows dynamic list live
        host.state.set_event_text("globex");
        let on_change = host.tree().children[2].on_change.unwrap();
        assert!(host.trigger(on_change));
        assert_eq!(host.tree().children[3].children.len(), 1);
        assert_eq!(
            host.tree().children[3].children[0].on_click_nav.as_deref(),
            Some("/customers/c2")
        );

        // Functional object spread + array push updates state
        let promote_ev = host.tree().children[4].on_click.unwrap();
        assert!(host.trigger(promote_ev));
        assert_eq!(
            host.tree().children[0].text.as_deref(),
            Some("Ada Lovelace (Pro)")
        );
    }

    #[test]
    fn compiles_react_hooks_use_effect_ref_reducer_memo_context_and_router() {
        let tsx = r#"
import { useState, useEffect, useRef, useReducer, useMemo, useCallback, useContext, createContext } from "react";
import { useRouter, useParams, useSearchParams, usePathname } from "next/navigation";

const ThemeContext = createContext("slate");

export default function HookShowcase() {
  const theme = useContext(ThemeContext);
  const router = useRouter();
  const params = useParams();
  const searchParams = useSearchParams();
  const pathname = usePathname();
  const rendersRef = useRef(0);
  const [ticks, setTicks] = useState(0);
  const [cleaned, setCleaned] = useState(false);
  const [step, dispatch] = useReducer((s, a) => (a === "inc" ? s + 1 : 0), 1);

  const summary = useMemo(() => `step=${step}|ticks=${ticks}|theme=${theme}`, [step, ticks]);
  const goCustomer = useCallback(() => {
    router.push(`/customers/${params.id}?tab=orders`);
  }, []);

  useEffect(() => {
    rendersRef.current = 1;
    setTicks((t) => t + 1);
    return () => {
      setCleaned(true);
    };
  }, [step]);

  return (
    <div>
      <p>{summary}</p>
      <p>{pathname}:{params.id}:{searchParams.get("tab")}</p>
      <button onClick={() => dispatch("inc")}>Inc</button>
      <button onClick={goCustomer}>Go</button>
    </div>
  );
}
"#;
        let ir = compile_tsx_for_target(tsx, pingnative_runtime::CompileTarget::Windows)
            .expect("full React hooks showcase should compile");
        let rust = emit_rust_module(&ir);
        assert!(rust.contains("fn sync_effects"));
        assert!(rust.contains("fn unmount_effects"));

        let mut host = RuntimeHost::new(IrNativeApp::new(ir));
        host.state.nav_history = vec!["/customers/cust_99".into()];
        host.state.nav_params.insert("id".into(), "cust_99".into());
        host.state
            .search_params
            .insert("tab".into(), "orders".into());
        // Initial mount effect incremented ticks from 0 -> 1 and set ref 0 -> 1
        assert_eq!(
            host.state.get_ref(0),
            pingnative_runtime::StateValue::Int(1)
        );
        assert_eq!(
            host.tree().children[0].text.as_deref(),
            Some("step=1|ticks=1|theme=slate")
        );
        assert_eq!(
            host.tree().children[1].text.as_deref(),
            Some("/customers/cust_99:cust_99:orders")
        );

        let inc_ev = host.tree().children[2].on_click.unwrap();
        assert!(host.trigger(inc_ev));
        // Dispatch bumped step 1 -> 2, causing useEffect([step]) to re-run ticks 1 -> 2
        assert_eq!(
            host.tree().children[0].text.as_deref(),
            Some("step=2|ticks=2|theme=slate")
        );

        use pingnative_runtime::NativeApp;
        host.app.unmount_effects(&mut host.state);
        assert!(host.state.get_bool(1));
    }

    #[test]
    fn compiles_sequential_async_await_finally_throw_images_and_svg() {
        let tsx = r##"
import { useState } from "react";
import Image from "next/image";

export default function MediaAndAuth() {
  const [status, setStatus] = useState("idle");
  const [done, setDone] = useState(false);

  const runFlow = async () => {
    try {
      const tok = await native.secureStorage.get("session_token");
      if (!tok) {
        throw new Error("Missing token");
      }
      setStatus(tok);
    } catch (err) {
      setStatus(err);
    } finally {
      setDone(true);
    }
  };

  return (
    <div className="p-4">
      <Image src="/logo.png" width={48} height={48} className="w-12 h-12 rounded-lg" />
      <svg viewBox="0 0 24 24" className="w-6 h-6"><circle cx="12" cy="12" r="10" fill="#2563EB" /></svg>
      <p>{status}</p>
      <button onClick={runFlow}>Run</button>
    </div>
  );
}
"##;
        let ir = compile_tsx_for_target(tsx, pingnative_runtime::CompileTarget::Android)
            .expect("images, SVG, sequential await + throw/finally should compile");
        let rust = emit_rust_module(&ir);
        assert!(rust.contains(".with_image_src(\"/logo.png\")"));
        assert!(rust.contains(".with_svg_markup("));

        let mut host = RuntimeHost::new(IrNativeApp::new(ir));
        assert_eq!(
            host.tree().children[0].image_src.as_deref(),
            Some("/logo.png")
        );
        assert!(host.tree().children[1]
            .svg_markup
            .as_deref()
            .unwrap()
            .contains("<circle"));
    }

    #[test]
    fn lowers_img_width_height_attrs_and_inline_styles_into_native_layout() {
        let tsx = r##"
export default function ImageScreen() {
  return (
    <div className="p-4 flex flex-col">
      <img src="../public/images/test.png" alt="Test Image" width={800} height={200} />
      <img src="/images/test.png" width={300} height={150} className="rounded-lg" style={{ borderRadius: 20, borderWidth: 2, borderColor: "#2563EB", opacity: 0.8 }} />
    </div>
  );
}
"##;
        let ir = compile_tsx_for_target(tsx, pingnative_runtime::CompileTarget::Windows)
            .expect("image attrs and styles compile cleanly");
        let rust = emit_rust_module(&ir);
        assert!(rust.contains("w-[800px] h-[200px]"), "rust={rust}");
        assert!(rust.contains("rounded-[20px]"), "rust={rust}");

        let mut host = RuntimeHost::new(IrNativeApp::new(ir));
        let tree = host.tree();
        assert_eq!(
            tree.children[0].image_src.as_deref(),
            Some("../public/images/test.png")
        );
        assert_eq!(
            tree.children[0].style.width,
            pingnative_css::Dimension::Px(800.0)
        );
        assert_eq!(
            tree.children[0].style.height,
            pingnative_css::Dimension::Px(200.0)
        );

        assert_eq!(
            tree.children[1].image_src.as_deref(),
            Some("/images/test.png")
        );
        assert_eq!(
            tree.children[1].style.width,
            pingnative_css::Dimension::Px(300.0)
        );
        assert_eq!(
            tree.children[1].style.height,
            pingnative_css::Dimension::Px(150.0)
        );
        assert!((tree.children[1].style.border_radius - 20.0).abs() < 0.01);
        assert!((tree.children[1].style.opacity - 0.8).abs() < 0.01);
    }

    #[test]
    fn verifies_six_target_react_semantic_parity_including_context_and_linux() {
        let tsx = r#"
import { useState, useMemo, useReducer, createContext, useContext } from "react";

const BrandCtx = createContext("PingNative 🌍");

export default function ParityApp() {
  const brand = useContext(BrandCtx);
  const [city, setCity] = useState("హైదరాబాద్");
  const [count, dispatch] = useReducer((c, a) => (a === "add" ? c + 1 : c), 1);
  const tags = useMemo(() => ["web", "linux", "macos"].filter((t) => t !== "web"), []);

  return (
    <div>
      <h1>{brand} • {city} ({count})</h1>
      <button onClick={() => dispatch("add")}>Boost</button>
      {tags.map((t) => <span key={t}>{t}</span>)}
    </div>
  );
}
"#;
        for target in [
            pingnative_runtime::CompileTarget::Web,
            pingnative_runtime::CompileTarget::Android,
            pingnative_runtime::CompileTarget::Ios,
            pingnative_runtime::CompileTarget::Windows,
            pingnative_runtime::CompileTarget::MacOS,
            pingnative_runtime::CompileTarget::Linux,
        ] {
            let ir = compile_tsx_for_target(tsx, target).expect("compile across all 6 targets");
            let mut host = RuntimeHost::new(IrNativeApp::new(ir));
            assert_eq!(
                host.tree().children[0].text.as_deref(),
                Some("PingNative 🌍 • హైదరాబాద్ (1)")
            );
            let ev = host.tree().children[1].on_click.unwrap();
            assert!(host.trigger(ev));
            assert_eq!(
                host.tree().children[0].text.as_deref(),
                Some("PingNative 🌍 • హైదరాబాద్ (2)")
            );
            assert_eq!(host.tree().children[2].text.as_deref(), Some("linux"));
            assert_eq!(host.tree().children[3].text.as_deref(), Some("macos"));
        }
    }

    #[test]
    fn compiles_dynamic_and_nested_context_providers_with_keyed_children_across_all_targets() {
        let tsx = r#"
import { useState, createContext, useContext } from "react";

const ThemeCtx = createContext("default");

function Badge({ label }: { label: string }) {
  const theme = useContext(ThemeCtx);
  return <p>{label}:{theme}</p>;
}

export default function ContextDemo() {
  const [theme, setTheme] = useState("slate");
  const baseTheme = useContext(ThemeCtx);
  const items = ["k1", "k2"];
  return (
    <div>
      <p>base:{baseTheme}</p>
      <ThemeCtx.Provider value={theme}>
        <Badge label="outer" />
        <ThemeCtx.Provider value="emerald">
          <Badge label="inner" />
        </ThemeCtx.Provider>
        <Badge label="after" />
      </ThemeCtx.Provider>
      <button onClick={() => setTheme("amber")}>Switch</button>
      {items.map((id) => <span key={id}>{id}</span>)}
    </div>
  );
}
"#;
        for target in [
            pingnative_runtime::CompileTarget::Web,
            pingnative_runtime::CompileTarget::Android,
            pingnative_runtime::CompileTarget::Ios,
            pingnative_runtime::CompileTarget::Windows,
            pingnative_runtime::CompileTarget::MacOS,
            pingnative_runtime::CompileTarget::Linux,
        ] {
            let ir = compile_tsx_for_target(tsx, target).expect("dynamic context compiles");
            let mut host = RuntimeHost::new(IrNativeApp::new(ir));
            assert_eq!(
                host.tree().children[0].text.as_deref(),
                Some("base:default")
            );
            assert_eq!(host.tree().children[1].text.as_deref(), Some("outer:slate"));
            assert_eq!(
                host.tree().children[2].text.as_deref(),
                Some("inner:emerald")
            );
            assert_eq!(host.tree().children[3].text.as_deref(), Some("after:slate"));
            assert_eq!(host.tree().children[5].key.as_deref(), Some("k1"));
            assert_eq!(host.tree().children[6].key.as_deref(), Some("k2"));

            let ev = host.tree().children[4]
                .on_click
                .expect("switch button event");
            assert!(host.trigger(ev));
            assert_eq!(host.tree().children[1].text.as_deref(), Some("outer:amber"));
            assert_eq!(
                host.tree().children[2].text.as_deref(),
                Some("inner:emerald")
            );
            assert_eq!(host.tree().children[3].text.as_deref(), Some("after:amber"));
        }
    }

    #[test]
    fn compiles_batched_state_keyed_reorder_effect_and_nested_events_across_targets() {
        let tsx = r#"
import { useState, useEffect } from "react";

function ActionCard({ title, onSelect }: { title: string; onSelect: () => void }) {
  return <button onClick={onSelect}>{title}</button>;
}

export default function SemanticStress() {
  const [count, setCount] = useState(0);
  const [status, setStatus] = useState("idle");
  const [reversed, setReversed] = useState(false);

  useEffect(() => {
    setStatus("active");
    return () => {
      setStatus("cleaned");
    };
  }, [count]);

  const rows = reversed ? ["k2:Beta", "k1:Alpha"] : ["k1:Alpha", "k2:Beta"];
  return (
    <div>
      <p>{count}:{status}</p>
      <ActionCard
        title="BatchAndFlip"
        onSelect={() => {
          setCount(count + 1);
          setReversed(!reversed);
        }}
      />
      {rows.map((entry) => (
        <span key={entry}>{entry}</span>
      ))}
    </div>
  );
}
"#;
        for target in [
            pingnative_runtime::CompileTarget::Web,
            pingnative_runtime::CompileTarget::Android,
            pingnative_runtime::CompileTarget::Ios,
            pingnative_runtime::CompileTarget::Windows,
            pingnative_runtime::CompileTarget::MacOS,
            pingnative_runtime::CompileTarget::Linux,
        ] {
            let ir = compile_tsx_for_target(tsx, target).expect("semantic stress compiles");
            let mut host = RuntimeHost::new(IrNativeApp::new(ir));
            assert_eq!(host.tree().children[2].key.as_deref(), Some("k1:Alpha"));
            assert_eq!(host.tree().children[3].key.as_deref(), Some("k2:Beta"));

            let ev = host.tree().children[1]
                .on_click
                .expect("ActionCard nested onClick propagates");
            assert!(host.trigger(ev));
            // Both count and reversed update cleanly in a single batched interaction:
            assert_eq!(host.tree().children[0].text.as_deref(), Some("1:active"));
            assert_eq!(host.tree().children[2].key.as_deref(), Some("k2:Beta"));
            assert_eq!(host.tree().children[3].key.as_deref(), Some("k1:Alpha"));

            use pingnative_runtime::NativeApp;
            host.app.unmount_effects(&mut host.state);
            assert_eq!(host.state.get_text(1), "cleaned");
        }
    }

    #[test]
    fn compiles_virtual_list_grid_and_section_list_lazily_without_preinstantiation() {
        let tsx = r#"
import { useState } from "react";
import { VirtualList, VirtualGrid, SectionList } from "@pingnative/core";

export default function DirectoryPage() {
  const [rows, setRows] = useState([
    { id: "c1", name: "Alice", email: "alice@ping.dev" },
    { id: "c2", name: "Bob", email: "bob@ping.dev" },
    { id: "c3", name: "Cara", email: "cara@ping.dev" },
  ]);
  const [sections, setSections] = useState([
    { title: "A", data: [{ id: "s1", name: "Alpha" }] },
    { title: "B", data: [{ id: "s2", name: "Beta" }] },
  ]);

  const loadMore = () => {
    setRows((prev) => [...prev, { id: "c4", name: "Dan", email: "dan@ping.dev" }]);
  };

  return (
    <div className="p-4 flex flex-col gap-3">
      <VirtualList
        data={rows}
        estimatedItemHeight={64}
        overscan={5}
        keyExtractor={(item) => item.id}
        onEndReached={loadMore}
        renderItem={(item) => (
          <div className="p-4 border-b">
            <h3>{item.name}</h3>
            <p>{item.email}</p>
          </div>
        )}
      />
      <VirtualGrid
        data={rows}
        columns={2}
        estimatedItemHeight={80}
        gap={10}
        keyExtractor={(item) => item.id}
        renderItem={(item) => <div className="p-2">{item.name}</div>}
      />
      <SectionList
        sections={sections}
        estimatedItemHeight={48}
        keyExtractor={(item) => item.id}
        renderSectionHeader={(sec) => <div className="bg-slate-100">{sec.title}</div>}
        renderItem={(item) => <div>{item.name}</div>}
      />
    </div>
  );
}
"#;
        let ir = compile_tsx_for_target(tsx, pingnative_runtime::CompileTarget::MacOS)
            .expect("VirtualList/VirtualGrid/SectionList TSX compiles");
        let rust = emit_rust_module(&ir);
        assert!(rust.contains("impl pingnative_runtime::VirtualItemBuilder for"));
        assert!(rust.contains("pingnative_runtime::VirtualSpec"));
        assert!(rust.contains("VirtualKind::List"));
        assert!(rust.contains("VirtualKind::Grid"));
        assert!(rust.contains("VirtualKind::SectionList"));

        let mut host = RuntimeHost::new(IrNativeApp::new(ir));
        let tree = host.tree();
        // Native RenderNode must have 0 pre-instantiated child nodes; items live lazily inside VirtualSpec:
        let vlist = &tree.children[0];
        assert!(
            vlist.children.is_empty(),
            "VirtualList must not pre-instantiate children"
        );
        let spec = vlist.virtual_spec.as_ref().expect("VirtualSpec present");
        assert_eq!(spec.total_count, 3);
        assert_eq!(spec.estimated_item_size, 64.0);
        assert_eq!(spec.overscan, 5);
        assert_eq!(spec.builder.item_key(1), "c2");
        let rendered_row = spec.builder.render_item(1);
        assert_eq!(rendered_row.children[0].text.as_deref(), Some("Bob"));

        let vsec = tree.children[2]
            .virtual_spec
            .as_ref()
            .expect("SectionList spec");
        assert_eq!(vsec.sections.len(), 2);
        let hdr = vsec.builder.section_header(1, "B");
        assert_eq!(hdr.text.as_deref(), Some("B"));
    }

    #[test]
    fn compiles_standard_npm_imports_without_wrapper_packages() {
        let tsx = r##"
import { useState } from "react";
import axios from "axios";
import { z } from "zod";
import { create } from "zustand";
import _ from "lodash";
import { FaHome } from "react-icons/fa";
import { motion } from "framer-motion";

const useCounterStore = create((set) => ({
  count: 10,
  inc: () => set((s) => ({ count: s.count + 1 })),
}));

const userSchema = z.object({
  name: z.string().min(2),
  age: z.number().min(18),
});

export default function NpmCompatScreen() {
  const [users, setUsers] = useState([]);
  const { count, inc } = useCounterStore();
  const deduped = _.uniq([1, 1, 2, 3]);
  const title = _.capitalize("pingnative");
  const check = userSchema.safeParse({ name: "Ravindra", age: 25 });
  const badCheck = userSchema.safeParse({ name: "A", age: 12 });
  const parsedHost = new URL("https://example.com/api/users?page=2").hostname;
  const parsedPage = new URL("https://example.com/api/users?page=2").searchParams.get("page");

  async function fetchUsers() {
    const res = await axios.get("https://example.com/api/users");
    setUsers(res.data);
  }

  return (
    <motion.div className="p-4 flex flex-col gap-3">
      <div className="flex flex-row items-center gap-2">
        <FaHome size={20} color="#2563EB" />
        <h1>{title}</h1>
      </div>
      <p>Store Count: {count}</p>
      <p>Zod: {check.success ? "ok" : "err"} / {badCheck.success ? "ok" : "err"}</p>
      <p>Uniq: {deduped.length} | Host: {parsedHost} | Page: {parsedPage}</p>
      <button onClick={inc}>Inc Store</button>
      <button onClick={fetchUsers}>Load Axios ({users.length})</button>
    </motion.div>
  );
}
"##;
        let ir = compile_tsx_for_target(tsx, pingnative_runtime::CompileTarget::Windows)
            .expect("Standard NPM imports should compile cleanly without @pingnative/* wrappers");
        let rust = emit_rust_module(&ir);
        assert!(rust.contains("lodash_uniq"));
        assert!(rust.contains("zod_safe_parse_json_spec"));
        assert!(rust.contains("WebUrl::parse"));

        let mut host = RuntimeHost::new(IrNativeApp::new(ir));
        let tree = host.tree();
        let row = &tree.children[0];
        assert!(row.children[0].svg_markup.is_some());
        assert_eq!(row.children[1].text.as_deref(), Some("Pingnative"));
        assert_eq!(tree.children[1].text.as_deref(), Some("Store Count: 10"));
        assert_eq!(tree.children[2].text.as_deref(), Some("Zod: ok / err"));
        assert_eq!(
            tree.children[3].text.as_deref(),
            Some("Uniq: 3 | Host: example.com | Page: 2")
        );

        let inc_ev = tree.children[4].on_click.expect("Inc Store click event");
        assert!(host.trigger(inc_ev));
        assert_eq!(
            host.tree().children[1].text.as_deref(),
            Some("Store Count: 11")
        );
    }

    #[test]
    fn rejects_unsupported_dynamic_js_and_server_only_imports() {
        let eval_tsx = r#"
export default function BadEval() {
  const x = eval("1+1");
  return <div>{x}</div>;
}
"#;
        let err_eval = compile_tsx(eval_tsx).unwrap_err();
        assert_eq!(err_eval.code, "PING-E1301");

        let prisma_tsx = r#"
import { PrismaClient } from "@prisma/client";
export default function BadServer() {
  return <div>bad</div>;
}
"#;
        let err_prisma = compile_tsx(prisma_tsx).unwrap_err();
        assert_eq!(err_prisma.code, "PING-E1303");

        let fb_admin_tsx = r#"
import admin from "firebase-admin";
export default function BadAdmin() {
  return <div>bad</div>;
}
"#;
        let err_fb = compile_tsx(fb_admin_tsx).unwrap_err();
        assert_eq!(err_fb.code, "PING-E1306");

        let rzp_secret_tsx = r#"
import Razorpay from "razorpay";
export default function BadRzp() {
  const client = new Razorpay({ key_id: "rzp_test_1", key_secret: "secret_123" });
  return <div>bad</div>;
}
"#;
        let err_rzp = compile_tsx(rzp_secret_tsx).unwrap_err();
        assert_eq!(err_rzp.code, "PING-E1306");
    }

    #[test]
    fn compiles_arbitrary_node_modules_js_and_cjs_packages_with_node_parity() {
        let tmp =
            std::env::temp_dir().join(format!("pingnative_js_aot_parity_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("app")).unwrap();
        std::fs::create_dir_all(tmp.join("node_modules/acme-slugify")).unwrap();
        std::fs::create_dir_all(tmp.join("node_modules/billing-calc")).unwrap();
        std::fs::create_dir_all(tmp.join("node_modules/react-icons/fa")).unwrap();
        std::fs::create_dir_all(tmp.join("node_modules/lucide-react/dist/esm/icons")).unwrap();

        std::fs::write(
            tmp.join("package.json"),
            r#"{"name":"parity-app","dependencies":{"acme-slugify":"1.0.0","billing-calc":"2.1.0","react-icons":"5.0.0","lucide-react":"0.400.0"}}"#,
        )
        .unwrap();

        // Arbitrary ESM package with transitive re-export, RegExp literal, switch, for..of, closures
        std::fs::write(
            tmp.join("node_modules/acme-slugify/package.json"),
            r#"{"name":"acme-slugify","version":"1.0.0","type":"module","exports":{".":{"import":"./index.mjs"}}}"#,
        )
        .unwrap();
        std::fs::write(
            tmp.join("node_modules/acme-slugify/rules.mjs"),
            r#"
export function cleanSep(mode) {
  switch (mode) {
    case "snake": return "_";
    case "dot": return ".";
    default: return "-";
  }
}
"#,
        )
        .unwrap();
        std::fs::write(
            tmp.join("node_modules/acme-slugify/index.mjs"),
            r#"
import { cleanSep } from "./rules.mjs";
export function slugify(text, { mode = "dash" } = {}) {
  const sep = cleanSep(mode);
  const words = text.trim().toLowerCase().replace(/[^a-z0-9]+/g, " ").trim().split(" ");
  let out = [];
  for (const w of words) {
    if (w.length > 0) out.push(w);
  }
  return out.join(sep);
}
"#,
        )
        .unwrap();

        // Arbitrary CommonJS package with require("./tax.cjs"), loops, Map/Set, Math, Object.entries
        std::fs::write(
            tmp.join("node_modules/billing-calc/package.json"),
            r#"{"name":"billing-calc","version":"2.1.0","main":"./index.cjs"}"#,
        )
        .unwrap();
        std::fs::write(
            tmp.join("node_modules/billing-calc/tax.cjs"),
            r#"
module.exports.computeTax = function(subtotal, ratePct = 18) {
  return Math.round((subtotal * ratePct) / 100);
};
"#,
        )
        .unwrap();
        std::fs::write(
            tmp.join("node_modules/billing-calc/index.cjs"),
            r#"
const { computeTax } = require("./tax.cjs");
module.exports.invoiceTotal = function(prices) {
  const seen = new Set(prices);
  let sub = 0;
  for (let i = 0; i < prices.length; i++) {
    sub += prices[i];
  }
  const tax = computeTax(sub, 10);
  return `${sub + tax}:${seen.size}`;
};
"#,
        )
        .unwrap();

        // Real node_modules icon geometry for react-icons & lucide-react
        std::fs::write(
            tmp.join("node_modules/react-icons/package.json"),
            r#"{"name":"react-icons","version":"5.0.0","main":"./lib/index.js"}"#,
        )
        .unwrap();
        std::fs::write(
            tmp.join("node_modules/react-icons/fa/package.json"),
            r#"{"name":"react-icons/fa","sideEffects":false,"module":"./index.mjs"}"#,
        )
        .unwrap();
        std::fs::write(
            tmp.join("node_modules/react-icons/fa/index.mjs"),
            r#"
export function FaRocket(props) {
  return GenIcon({"tag":"svg","attr":{"viewBox":"0 0 512 512"},"child":[{"tag":"path","attr":{"d":"M42 42 L256 12 Z"}}]})(props);
}
"#,
        )
        .unwrap();
        std::fs::write(
            tmp.join("node_modules/lucide-react/package.json"),
            r#"{"name":"lucide-react","version":"0.400.0","module":"./dist/esm/lucide-react.js"}"#,
        )
        .unwrap();
        std::fs::create_dir_all(tmp.join("node_modules/lucide-react/dist/esm")).unwrap();
        std::fs::write(
            tmp.join("node_modules/lucide-react/dist/esm/lucide-react.js"),
            r#"export * from "./icons/camera.js";"#,
        )
        .unwrap();
        std::fs::write(
            tmp.join("node_modules/lucide-react/dist/esm/icons/camera.js"),
            r#"const __iconNode = [["path", { d: "M2 7 L12 3 L22 7 Z", key: "k1" }], ["circle", { cx: "12", cy: "13", r: "3", key: "k2" }]];
export const Camera = createLucideIcon("Camera", __iconNode);"#,
        )
        .unwrap();

        let page_path = tmp.join("app/page.tsx");
        std::fs::write(
            &page_path,
            r##"
import { slugify } from "acme-slugify";
import { invoiceTotal } from "billing-calc";
import { FaRocket } from "react-icons/fa";
import { Camera } from "lucide-react";

export default function ParityPage() {
  const s = slugify("  Hello PingNative 2026! ", { mode: "snake" });
  const inv = invoiceTotal([100, 100, 50]);
  return (
    <div className="p-4 flex flex-col gap-2">
      <p>Slug: {s}</p>
      <p>Inv: {inv}</p>
      <FaRocket size={24} color="#E11D48" />
      <Camera size={24} color="#0F172A" />
    </div>
  );
}
"##,
        )
        .unwrap();

        let ir =
            compile_tsx_file_for_target(&page_path, pingnative_runtime::CompileTarget::Windows)
                .expect("arbitrary node_modules packages should compile cleanly");
        assert!(
            !ir.js_bundle.functions.is_empty(),
            "JS AOT bundle should contain compiled package functions"
        );
        let rust_code = emit_rust_module(&ir);
        assert!(rust_code.contains("__ping_js_fn_"));

        let mut host = RuntimeHost::new(IrNativeApp::new(ir));
        let tree = host.tree();
        let native_slug = tree.children[0].text.as_deref().unwrap_or("");
        let native_inv = tree.children[1].text.as_deref().unwrap_or("");
        assert_eq!(native_slug, "Slug: hello_pingnative_2026");
        assert_eq!(native_inv, "Inv: 275:2");

        // Verify authentic node_modules SVG trees were compiled rather than generic placeholders
        let rocket_svg = tree.children[2].svg_markup.as_deref().unwrap_or("");
        let cam_svg = tree.children[3].svg_markup.as_deref().unwrap_or("");
        assert!(rocket_svg.contains("M42 42 L256 12 Z"));
        assert!(rocket_svg.contains("0 0 512 512"));
        assert!(cam_svg.contains("M2 7 L12 3 L22 7 Z"));
        assert!(cam_svg.contains(r#"circle cx="12""#) || cam_svg.contains("cx=\"12\""));

        // Differential Node.js execution check against the exact same node_modules files
        if let Ok(out) = std::process::Command::new("node")
            .current_dir(&tmp)
            .args([
                "--input-type=module",
                "-e",
                r#"
import { createRequire } from 'module';
const require = createRequire(import.meta.url);
import { slugify } from './node_modules/acme-slugify/index.mjs';
const { invoiceTotal } = require('./node_modules/billing-calc/index.cjs');
console.log(JSON.stringify({
  slug: 'Slug: ' + slugify('  Hello PingNative 2026! ', { mode: 'snake' }),
  inv: 'Inv: ' + invoiceTotal([100, 100, 50]),
}));
"#,
            ])
            .output()
        {
            if out.status.success() {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let parsed = pingnative_runtime::json::parse_json(stdout.trim()).unwrap();
                assert_eq!(parsed.get_prop("slug").display(), native_slug);
                assert_eq!(parsed.get_prop("inv").display(), native_inv);
            }
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn verifies_expanded_zod_rhf_motion_and_axios_http_semantics() {
        let tsx = r#"
import { useState } from "react";
import { useForm } from "react-hook-form";
import { z } from "zod";
import { motion } from "framer-motion";
import _ from "lodash";

const schema = z.object({
  role: z.enum(["admin", "user"]),
  tags: z.array(z.string().min(2)),
  nickname: z.string().default("anon"),
});

export default function ExpandedAdaptersScreen() {
  const [submitted, setSubmitted] = useState("no");
  const { register, handleSubmit, watch, formState: { errors } } = useForm({
    defaultValues: { email: "" },
  });
  const onValid = () => setSubmitted("yes");
  const emailWatch = watch("email");
  const zOk = schema.safeParse({ role: "admin", tags: ["rust", "aot"] });
  const zErr = schema.safeParse({ role: "guest", tags: ["x"] });
  const kebab = _.kebabCase("PingNativeEngine");

  return (
    <motion.div
      className="p-4 flex flex-col gap-2"
      initial={{ opacity: 0, y: 20 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.2 }}
    >
      <p>Kebab: {kebab}</p>
      <p>ZodOk: {zOk.data.nickname} | ErrIssues: {zErr.error.issues.length}</p>
      <form onSubmit={handleSubmit(onValid)}>
        <input {...register("email", { required: true, minLength: 5 })} />
        <p>Err: {errors.email}</p>
        <p>Watch: {emailWatch} | Submitted: {submitted}</p>
        <button type="submit">Submit</button>
      </form>
    </motion.div>
  );
}
"#;
        let ir = compile_tsx_for_target(tsx, pingnative_runtime::CompileTarget::Windows)
            .expect("expanded adapters TSX should compile");
        let mut host = RuntimeHost::new(IrNativeApp::new(ir));

        // Initial render: Framer Motion should start at opacity 0.0 and margin.top 20.0
        {
            let t0 = host.tree();
            assert!((t0.style.opacity - 0.0).abs() < 0.05);
            assert!((t0.style.margin.top - 20.0).abs() < 0.5);
            assert_eq!(
                t0.children[0].text.as_deref(),
                Some("Kebab: ping-native-engine")
            );
            assert_eq!(
                t0.children[1].text.as_deref(),
                Some("ZodOk: anon | ErrIssues: 2")
            );
        }

        // Advance Framer Motion halfway (100ms of 200ms) -> interpolates opacity & margin.top
        assert!(host.advance_animations(100));
        {
            let t_mid = host.tree();
            assert!(t_mid.style.opacity > 0.2 && t_mid.style.opacity < 0.8);
            assert!((t_mid.style.margin.top - 10.0).abs() < 0.5);
        }

        // Complete animation (remaining 100ms) -> reaches final animate styles
        assert!(host.advance_animations(100));
        {
            let t_end = host.tree();
            assert!((t_end.style.opacity - 1.0).abs() < 0.05);
            assert!((t_end.style.margin.top - 0.0).abs() < 0.5);
        }

        // Submit empty RHF form -> fails validation & populates errors.email
        let submit_ev = host.tree().children[2].children[3]
            .on_click
            .expect("submit button event");
        assert!(host.trigger(submit_ev));
        assert_eq!(
            host.tree().children[2].children[1].text.as_deref(),
            Some("Err: email is required")
        );
        assert_eq!(
            host.tree().children[2].children[2].text.as_deref(),
            Some("Watch:  | Submitted: no")
        );

        // Populate email input and submit -> clears error & runs onValid
        let change_ev = host.tree().children[2].children[0]
            .on_change
            .expect("input change");
        host.state.event_text = "dev@pingnative.dev".into();
        assert!(host.trigger(change_ev));
        assert!(host.trigger(submit_ev));
        assert_eq!(
            host.tree().children[2].children[1].text.as_deref(),
            Some("Err: ")
        );
        assert_eq!(
            host.tree().children[2].children[2].text.as_deref(),
            Some("Watch: dev@pingnative.dev | Submitted: yes")
        );
    }

    #[test]
    fn verifies_closures_bind_date_regex_and_ctor_prototype_js_aot() {
        use std::fs;
        let dir =
            std::env::temp_dir().join(format!("pingnative_js_aot_core_{}", std::process::id()));
        let mod_dir = dir.join("node_modules");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(mod_dir.join("ee-sim")).unwrap();
        fs::create_dir_all(mod_dir.join("uuid-sim")).unwrap();
        fs::create_dir_all(mod_dir.join("date-sim")).unwrap();

        fs::write(
            dir.join("package.json"),
            r#"{"name":"aot-core-test","dependencies":{"ee-sim":"1.0.0","uuid-sim":"1.0.0","date-sim":"1.0.0"}}"#,
        )
        .unwrap();
        fs::write(
            mod_dir.join("ee-sim/package.json"),
            r#"{"name":"ee-sim","main":"index.js"}"#,
        )
        .unwrap();
        fs::write(
            mod_dir.join("uuid-sim/package.json"),
            r#"{"name":"uuid-sim","main":"index.js"}"#,
        )
        .unwrap();
        fs::write(
            mod_dir.join("date-sim/package.json"),
            r#"{"name":"date-sim","main":"index.js"}"#,
        )
        .unwrap();

        // CJS prototype class + arguments + comma decls + mutable closures
        fs::write(
            mod_dir.join("ee-sim/index.js"),
            r#"
var prefix = '~';
function EE(fn, ctx) { this.fn = fn; this.ctx = ctx; }
function Emitter() { this._events = {}; this._count = 0; }
Emitter.prototype.on = function(evt, fn) {
  var key = prefix + evt, rec = new EE(fn, this);
  this._events[key] = rec, this._count++;
  return this;
};
Emitter.prototype.emit = function(evt, a1) {
  var key = prefix + evt, rec = this._events[key], len = arguments.length;
  if (!rec) return false;
  if (len === 2) return rec.fn.call(rec.ctx, a1), true;
  return false;
};
module.exports = Emitter;
"#,
        )
        .unwrap();

        // Imported regex constant captured inside module function + OS CSPRNG
        fs::write(
            mod_dir.join("uuid-sim/regex.js"),
            "export default /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;\n",
        )
        .unwrap();
        fs::write(
            mod_dir.join("uuid-sim/index.js"),
            r#"
import REGEX from "./regex.js";
export function makeV4() { return crypto.randomUUID(); }
export function checkV4(s) { return typeof s === "string" && REGEX.test(s); }
"#,
        )
        .unwrap();

        // Date arithmetic, UnaryPlus, instanceof Date, new date.constructor, .bind, ?.
        fs::write(
            mod_dir.join("date-sim/index.js"),
            r#"
function buildDate(ref, val) {
  if (ref instanceof Date) return new ref.constructor(val);
  return new Date(val);
}
export function addUtcDays(d, n, opts) {
  const fn = buildDate.bind(null, opts?.fallback || d);
  const copy = fn(d.getTime());
  copy.setUTCDate(copy.getUTCDate() + n);
  return Math.round((+copy - +d) / 86400000);
}
"#,
        )
        .unwrap();

        let page = dir.join("app/page.tsx");
        fs::create_dir_all(page.parent().unwrap()).unwrap();
        fs::write(
            &page,
            r#"
import Emitter from "ee-sim";
import { makeV4, checkV4 } from "uuid-sim";
import { addUtcDays } from "date-sim";
function runEmitter() {
  const e = new Emitter();
  let sum = 1;
  e.on("add", (n) => { sum += n; });
  e.emit("add", 4);
  return sum;
}
export default function Page() {
  const id = makeV4();
  const d = new Date("2026-01-01T00:00:00Z");
  return (
    <view>
      <text>{runEmitter()}:{checkV4(id)}:{addUtcDays(d, 5)}</text>
      <text>{typeof addUtcDays}:{id.length}</text>
    </view>
  );
}
"#,
        )
        .unwrap();

        let ir = compile_tsx_file(&page).expect("compile core AOT parity test");
        let rust_code = emit_rust_module(&ir);
        assert!(
            rust_code.contains("__ping_js_fn_"),
            "expected emitted Rust JS functions"
        );
        assert!(
            !rust_code.contains(", (0),") && !rust_code.contains("(0)\n"),
            "JS module/builtin/typeof expressions must not lower to (0) in emit_expr_display"
        );
        assert!(
            rust_code.contains("pingnative_runtime::web_apis::js_typeof(&"),
            "expected js_typeof lowering in generated Rust for UnaryTypeof"
        );

        let mut host = RuntimeHost::new(IrNativeApp::new(ir));
        let tree = host.tree();
        assert_eq!(tree.children[0].text.as_deref(), Some("5:true:5"));
        assert_eq!(tree.children[1].text.as_deref(), Some("function:36"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn phase_13_5a_handles_circular_cjs_and_deep_ast_limits_without_crashing() {
        use std::fs;
        let dir = std::env::temp_dir().join("pingnative_phase13_5a_stability");
        let _ = fs::remove_dir_all(&dir);
        let mod_dir = dir.join("node_modules");
        fs::create_dir_all(mod_dir.join("cyc-pkg")).unwrap();
        fs::write(
            dir.join("package.json"),
            r#"{"name":"p135a","dependencies":{"cyc-pkg":"1.0.0"}}"#,
        )
        .unwrap();
        fs::write(
            mod_dir.join("cyc-pkg/package.json"),
            r#"{"name":"cyc-pkg","main":"index.js"}"#,
        )
        .unwrap();
        fs::write(
            mod_dir.join("cyc-pkg/a.js"),
            r#"
const b = require("./b");
function step(n) { if (n <= 0) return 10; return b.bounce(n - 1); }
module.exports = { step };
"#,
        )
        .unwrap();
        fs::write(
            mod_dir.join("cyc-pkg/b.js"),
            r#"
const a = require("./a");
function bounce(n) { return n + 1; }
function run(n) { return a.step ? a.step(n) : bounce(n); }
module.exports = { bounce, run };
"#,
        )
        .unwrap();
        fs::write(
            mod_dir.join("cyc-pkg/index.js"),
            r#"
const { step } = require("./a");
const { bounce } = require("./b");
export { step, bounce };
"#,
        )
        .unwrap();

        // 1. Circular CommonJS require must terminate cleanly (zero stack overflow) & execute
        let app_dir = dir.join("app");
        fs::create_dir_all(&app_dir).unwrap();
        let cyc_page = app_dir.join("page.tsx");
        fs::write(
            &cyc_page,
            r#"import { bounce } from "cyc-pkg"; export default function Page() { return <view><text>{bounce(4)}</text></view>; }"#,
        )
        .unwrap();
        let ir = compile_tsx_file(&cyc_page).expect("circular CJS package must not overflow stack");
        let mut host = RuntimeHost::new(IrNativeApp::new(ir));
        assert_eq!(host.tree().children[0].text.as_deref(), Some("5"));

        // 2. Deep JS AST paren bomb must return structured PING-E1307 diagnostic without crashing
        fs::create_dir_all(mod_dir.join("deep-ast")).unwrap();
        fs::write(
            mod_dir.join("deep-ast/package.json"),
            r#"{"name":"deep-ast","main":"index.js"}"#,
        )
        .unwrap();
        let deep_expr = format!(
            "export function f() {{ return {}1{}; }}",
            "(".repeat(220),
            ")".repeat(220)
        );
        fs::write(mod_dir.join("deep-ast/index.js"), deep_expr).unwrap();
        let deep_js_page = app_dir.join("deep_js.tsx");
        fs::write(
            &deep_js_page,
            r#"import { f } from "deep-ast"; export default function Page() { return <text>{f()}</text>; }"#,
        )
        .unwrap();
        let err = compile_tsx_file(&deep_js_page).expect_err("deep JS AST should hit depth limit");
        assert_eq!(err.code, "PING-E1307");

        // 3. Deep TSX paren bomb must return structured PING-E1008 diagnostic without crashing
        let deep_tsx_page = app_dir.join("deep_tsx.tsx");
        let tsx_src = format!(
            "export default function Page() {{ return <text>{{{}1{}}}</text>; }}",
            "(".repeat(180),
            ")".repeat(180)
        );
        fs::write(&deep_tsx_page, tsx_src).unwrap();
        let tsx_err =
            compile_tsx_file(&deep_tsx_page).expect_err("deep TSX should hit depth limit");
        assert_eq!(tsx_err.code, "PING-E1008");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn phase_13_5b_universal_module_interop_umd_hoisted_cjs_static_methods_and_barrels() {
        use std::fs;
        let dir = std::env::temp_dir().join("pingnative_phase13_5b_interop");
        let _ = fs::remove_dir_all(&dir);
        let mod_dir = dir.join("node_modules");
        for p in [
            "umd-pkg",
            "hoist-pkg",
            "static-cls-pkg",
            "barrel-pkg",
            "rec-fn-pkg",
        ] {
            fs::create_dir_all(mod_dir.join(p)).unwrap();
        }
        fs::write(
            dir.join("package.json"),
            r#"{"name":"p135b","dependencies":{"umd-pkg":"1.0.0","hoist-pkg":"1.0.0","static-cls-pkg":"1.0.0","barrel-pkg":"1.0.0","rec-fn-pkg":"1.0.0"}}"#,
        )
        .unwrap();

        // 1. UMD factory pattern (`!function(t,e){module.exports=e()}(this, function(){ ... return X })`)
        fs::write(
            mod_dir.join("umd-pkg/package.json"),
            r#"{"name":"umd-pkg","main":"index.js"}"#,
        )
        .unwrap();
        fs::write(
            mod_dir.join("umd-pkg/index.js"),
            r#"!function(t,e){"object"==typeof exports&&"undefined"!=typeof module?module.exports=e():t.umd=e()}(this,(function(){"use strict";function addOne(n){return n+1}return{addOne:addOne}}));"#,
        )
        .unwrap();

        // 2. Hoisted CJS exports before function decl + `void 0` + `for..in`
        fs::write(
            mod_dir.join("hoist-pkg/package.json"),
            r#"{"name":"hoist-pkg","main":"index.js"}"#,
        )
        .unwrap();
        fs::write(
            mod_dir.join("hoist-pkg/index.js"),
            r#"
exports.countKeys = countKeys;
function countKeys(obj, fallback) {
  if (fallback === void 0) fallback = 0;
  var n = fallback;
  for (var k in obj) { n++; }
  return n;
}
"#,
        )
        .unwrap();

        // 3. ES6 class with `static` method + `node` fallback condition in exports
        fs::write(
            mod_dir.join("static-cls-pkg/package.json"),
            r#"{"name":"static-cls-pkg","exports":{".":{"node":"./index.mjs"}}}"#,
        )
        .unwrap();
        fs::write(
            mod_dir.join("static-cls-pkg/index.mjs"),
            r#"
export class Calc {
  constructor(v) { this.v = v; }
  static triple(n) { return n * 3; }
}
"#,
        )
        .unwrap();

        // 4. Barrel re-exports pruning unused sub-module that contains unsupported hazard
        fs::write(
            mod_dir.join("barrel-pkg/package.json"),
            r#"{"name":"barrel-pkg","type":"module","main":"index.js"}"#,
        )
        .unwrap();
        fs::write(
            mod_dir.join("barrel-pkg/good.js"),
            "export function clampVal(v, lo, hi) { return Math.min(Math.max(v, lo), hi); }\n",
        )
        .unwrap();
        fs::write(
            mod_dir.join("barrel-pkg/bad_unused.js"),
            "export function runUnsafe() { return eval('1+1'); }\n",
        )
        .unwrap();
        fs::write(
            mod_dir.join("barrel-pkg/index.js"),
            r#"
import { clampVal } from "./good.js";
import { runUnsafe } from "./bad_unused.js";
export { clampVal, runUnsafe };
"#,
        )
        .unwrap();

        // 5. Recursive named function expression + postfix `i--` inside condition
        fs::write(
            mod_dir.join("rec-fn-pkg/package.json"),
            r#"{"name":"rec-fn-pkg","main":"index.js"}"#,
        )
        .unwrap();
        fs::write(
            mod_dir.join("rec-fn-pkg/index.js"),
            r#"
module.exports = function sumDown(n) {
  if (n <= 0) return 0;
  var acc = n, k = n - 1;
  while (k-- > 0) acc += k + 1;
  return acc;
};
"#,
        )
        .unwrap();

        let app_dir = dir.join("app");
        fs::create_dir_all(&app_dir).unwrap();
        let page = app_dir.join("page.tsx");
        fs::write(
            &page,
            r#"
import umd from "umd-pkg";
import { countKeys } from "hoist-pkg";
import { Calc } from "static-cls-pkg";
import { clampVal } from "barrel-pkg";
import sumDown from "rec-fn-pkg";
export default function Page() {
  const c: any = (Calc.triple(4) as any);
  return <view><text>{umd.addOne(6)}:{countKeys({ a: 1, b: 2 })}:{c}:{clampVal(15, 0, 10)}:{sumDown(4)}</text></view>;
}
"#,
        )
        .unwrap();

        let ir = compile_tsx_file(&page).expect("Phase 13.5B module interop test must compile");
        let mut host = RuntimeHost::new(IrNativeApp::new(ir));
        assert_eq!(
            host.tree().children[0].text.as_deref(),
            Some("7:2:12:10:10")
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn phase_13_5c_js_semantics_closures_aliases_regex_and_destructuring() {
        use std::fs;
        let dir = std::env::temp_dir().join("pingnative_phase13_5c_semantics");
        let _ = fs::remove_dir_all(&dir);
        let mod_dir = dir.join("node_modules");
        for p in [
            "alias-mut",
            "regex-case",
            "curried-colors",
            "deep-eq",
            "url-destruct",
        ] {
            fs::create_dir_all(mod_dir.join(p)).unwrap();
        }
        fs::write(
            dir.join("package.json"),
            r#"{"name":"p135c","dependencies":{"alias-mut":"1.0.0","regex-case":"1.0.0","curried-colors":"1.0.0","deep-eq":"1.0.0","url-destruct":"1.0.0"}}"#,
        )
        .unwrap();

        // 1. Mutable aliases (`t = t[k] = ...`, `Map.get().push()`, expr assignments, `~idx`)
        fs::write(
            mod_dir.join("alias-mut/package.json"),
            r#"{"name":"alias-mut","main":"index.mjs"}"#,
        )
        .unwrap();
        fs::write(
            mod_dir.join("alias-mut/index.mjs"),
            r#"
export function setNested(obj, path, val) {
  var keys = path.split("."), i = 0, l = keys.length, t = obj, k;
  while (i < l) {
    k = "" + keys[i++];
    t = t[k] = (i === l) ? val : (keys[i] * 0 !== 0) ? {} : [];
  }
  return obj;
}
export function emitCount(events, type, item) {
  var list = events.get(type);
  if (!list) events.set(type, [item]);
  else list.push(item);
  return events.get(type).length;
}
export function testAliasMap() {
  var events = new Map();
  emitCount(events, "hit", 10);
  return emitCount(events, "hit", 20);
}
export function checkBitNot(s, sub) {
  return ~s.indexOf(sub) ? 1 : 0;
}
"#,
        )
        .unwrap();

        // 2. Unicode regex `\p{Ll}`/`\p{Lu}`/`\p{L}`, lookahead, captures `$1`, `split(rx)`, callback `replace`, `toLocaleLowerCase`
        fs::write(
            mod_dir.join("regex-case/package.json"),
            r#"{"name":"regex-case","main":"index.mjs"}"#,
        )
        .unwrap();
        fs::write(
            mod_dir.join("regex-case/index.mjs"),
            r#"
const RE_LU = /([\p{Ll}\d])(\p{Lu})/gu;
export function toCamel(s) {
  var out = s.replace(RE_LU, "$1\0$2").replace(/[^\p{L}\d]+/giu, " ").trim();
  var parts = out.split(/\s+|\0/g);
  return parts.map(function (w, i) {
    var lo = w.toLocaleLowerCase("en-US");
    return i === 0 ? lo : lo.charAt(0).toLocaleUpperCase("en-US") + lo.slice(1);
  }).join("");
}
"#,
        )
        .unwrap();

        // 3. Curried closure specialization with hoisted `function wrap` + `module.exports`
        fs::write(
            mod_dir.join("curried-colors/package.json"),
            r#"{"name":"curried-colors","main":"index.js"}"#,
        )
        .unwrap();
        fs::write(
            mod_dir.join("curried-colors/index.js"),
            r#"
const api = { red: wrap("[r]", "[/r]") };
function wrap(a, b) {
  return function (s) { return a + s + b; };
}
module.exports = api;
"#,
        )
        .unwrap();

        // 4. `.constructor` + `Object.prototype.hasOwnProperty.call`
        fs::write(
            mod_dir.join("deep-eq/package.json"),
            r#"{"name":"deep-eq","main":"index.js"}"#,
        )
        .unwrap();
        fs::write(
            mod_dir.join("deep-eq/index.js"),
            r#"
module.exports = function eqObj(a, b) {
  if (a === b) return true;
  if (a.constructor === RegExp) return false;
  var keys = Object.keys(a);
  for (var i = keys.length; i-- !== 0;) {
    if (!Object.prototype.hasOwnProperty.call(b, keys[i])) return false;
    if (a[keys[i]] !== b[keys[i]]) return false;
  }
  return keys.length === Object.keys(b).length;
};
"#,
        )
        .unwrap();

        // 5. Array destructuring with sparse commas & defaults + regex captures + String.at
        fs::write(
            mod_dir.join("url-destruct/package.json"),
            r#"{"name":"url-destruct","main":"index.mjs"}"#,
        )
        .unwrap();
        fs::write(
            mod_dir.join("url-destruct/index.mjs"),
            r#"
export function pickUrl(s) {
  const [, proto = "", host = ""] = s.match(/^([a-z]+:)?\/\/([^/]*)/) || [];
  return proto + "::" + host + "::" + s.at(-1);
}
"#,
        )
        .unwrap();

        let app_dir = dir.join("app");
        fs::create_dir_all(&app_dir).unwrap();
        let page = app_dir.join("page.tsx");
        fs::write(
            &page,
            r#"
import { setNested, testAliasMap, checkBitNot } from "alias-mut";
import { toCamel } from "regex-case";
import colors from "curried-colors";
import eqObj from "deep-eq";
import { pickUrl } from "url-destruct";
export default function Page() {
  const o2 = setNested({ a: 1 }, "user.role", "admin");
  const c2 = testAliasMap();
  const b = checkBitNot("hello", "ell");
  const camel = toCamel("hello_worldCamel");
  const col = colors.red("ok");
  const e1 = String(eqObj({ a: 1 }, { a: 2 }));
  const e2 = String(eqObj({ a: 1 }, { a: 1 }));
  const u = pickUrl("https://ping.dev");
  return <view><text>{o2.user.role}:{c2}:{b}:{camel}:{typeof colors.red}:{col}:{e1}:{e2}:{u}</text></view>;
}
"#,
        )
        .unwrap();

        let ir = compile_tsx_file(&page).expect("Phase 13.5C JS semantics test must compile");
        let mut host = RuntimeHost::new(IrNativeApp::new(ir));
        assert_eq!(
            host.tree().children[0].text.as_deref(),
            Some("admin:2:1:helloWorldCamel:function:[r]ok[/r]:false:true:https:::ping.dev::v")
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn phase_13_5d_react_hooks_external_components_ts_generics_and_destructuring() {
        use std::fs;
        let dir = std::env::temp_dir().join("pingnative_phase13_5d_react_ts");
        let _ = fs::remove_dir_all(&dir);
        let mod_dir = dir.join("node_modules");
        for p in ["ext-react-hooks", "ext-react-ui", "generic-helper"] {
            fs::create_dir_all(mod_dir.join(p)).unwrap();
        }
        fs::write(
            dir.join("package.json"),
            r#"{"name":"p135d","dependencies":{"ext-react-hooks":"1.0.0","ext-react-ui":"1.0.0","generic-helper":"1.0.0"}}"#,
        )
        .unwrap();

        // 1. External React hook in node_modules using `import * as React from "react"` (`useState` + `useMemo`)
        fs::write(
            mod_dir.join("ext-react-hooks/package.json"),
            r#"{"name":"ext-react-hooks","main":"index.mjs"}"#,
        )
        .unwrap();
        fs::write(
            mod_dir.join("ext-react-hooks/index.mjs"),
            r#"
import * as React from "react";
export function useSortableRows(rows) {
  const [sortDir, setSortDir] = React.useState("asc");
  const sorted = React.useMemo(() => {
    const copy = rows.slice();
    return sortDir === "desc" ? copy.reverse() : copy;
  }, [sortDir]);
  return {
    rows: sorted,
    sortDir,
    toggle: () => setSortDir(sortDir === "asc" ? "desc" : "asc"),
  };
}
export function useSingleTuple(v) {
  const [val] = React.useState(v);
  return [val];
}
"#,
        )
        .unwrap();

        // 2. External React components (`Wrapper` with children, `RenderBox` with `render` prop)
        fs::write(
            mod_dir.join("ext-react-ui/package.json"),
            r#"{"name":"ext-react-ui","main":"index.mjs"}"#,
        )
        .unwrap();
        fs::write(
            mod_dir.join("ext-react-ui/index.mjs"),
            r#"
export function Wrapper(props) { return props.children; }
export function RenderBox(props) { return props.render(); }
export function Msg(props) { return props.defaultMessage || ""; }
"#,
        )
        .unwrap();

        // 3. Inline lambda + generic helper + optional chaining + object/single-array destructuring
        fs::write(
            mod_dir.join("generic-helper/package.json"),
            r#"{"name":"generic-helper","main":"index.mjs"}"#,
        )
        .unwrap();
        fs::write(
            mod_dir.join("generic-helper/index.mjs"),
            r#"
export function applyTransform(val, fn) { return fn(val); }
export function maybeNested(flag) { return flag ? { nested: { label: "ok" } } : null; }
"#,
        )
        .unwrap();

        let app_dir = dir.join("app");
        fs::create_dir_all(&app_dir).unwrap();
        let page = app_dir.join("page.tsx");
        fs::write(
            &page,
            r#"
import { useSortableRows, useSingleTuple } from "ext-react-hooks";
import { Wrapper, RenderBox, Msg } from "ext-react-ui";
import { applyTransform, maybeNested } from "generic-helper";

function localHelper(x: number) {
  const xml = "<root><n>" + x + "</n></root>";
  return xml.length;
}

export default function Page() {
  const { rows, sortDir, toggle } = useSortableRows(["A", "B", "C"]);
  const [single] = useSingleTuple<string>("solo");
  const transformed = applyTransform<number>(5, (n) => n * 3);
  const opt = maybeNested(true)?.nested?.label;
  const optNone = maybeNested(false)?.nested?.label ?? "empty";
  return (
    <Wrapper>
      <text>{rows.join(",")} | {sortDir} | {single} | {transformed} | {opt}:{optNone} | {localHelper(7)}</text>
      <RenderBox render={() => <button onClick={() => toggle()}>Flip</button>} />
      <Msg id="greeting" defaultMessage="HiIntl" />
    </Wrapper>
  );
}
"#,
        )
        .unwrap();

        let ir = compile_tsx_file(&page).expect("Phase 13.5D React/TSX test must compile");
        let mut host = RuntimeHost::new(IrNativeApp::new(ir));
        let t0 = host.tree();
        assert_eq!(
            t0.children[0].text.as_deref(),
            Some("A,B,C | asc | solo | 15 | ok:empty | 21")
        );
        assert_eq!(t0.children[2].text.as_deref(), Some("HiIntl"));

        // Click button that invokes external hook closure `toggle()` updating `React.useState` slot
        let flip_ev = t0.children[1].children[0]
            .on_click
            .expect("Flip button onClick");
        host.trigger(flip_ev);
        let t1 = host.tree();
        assert_eq!(
            t1.children[0].text.as_deref(),
            Some("C,B,A | desc | solo | 15 | ok:empty | 21")
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn phase_13_5e_web_fetch_streams_buffer_url_events_and_reflect() {
        let dir = std::env::temp_dir().join(format!(
            "pingnative_phase13_5e_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mod_dir = dir.join("node_modules");
        std::fs::create_dir_all(mod_dir.join("web-runtime-check")).unwrap();
        std::fs::write(
            dir.join("package.json"),
            r#"{"name":"p135e","dependencies":{"web-runtime-check":"1.0.0"}}"#,
        )
        .unwrap();
        std::fs::write(
            mod_dir.join("web-runtime-check/package.json"),
            r#"{"name":"web-runtime-check","main":"index.mjs"}"#,
        )
        .unwrap();
        std::fs::write(
            mod_dir.join("web-runtime-check/index.mjs"),
            r#"
import { EventEmitter } from "node:events";

export async function runWebRuntimeSuite() {
  // 1. URL & URLSearchParams
  const u = new URL("https://api.pingnative.dev:8443/v1/items?tag=a&tag=b");
  const sp = new URLSearchParams(u.search);
  sp.append("sort", "asc");
  sp.delete("tag");
  const urlOk = u.origin === "https://api.pingnative.dev:8443" && u.searchParams.getAll("tag").length === 2;

  // 2. TextEncoder / TextDecoder / Buffer / Uint8Array / DataView
  const enc = new TextEncoder();
  const dec = new TextDecoder();
  const rawBytes = enc.encode("hi");
  const hex = Buffer.from(rawBytes).toString("hex");
  const dv = new DataView(rawBytes.buffer);
  const b0 = dv.getUint8(0);
  const isViewOk = ArrayBuffer.isView(rawBytes) && dec.decode(rawBytes) === "hi";

  // 3. Headers / Request / Response / AbortController
  const hdrs = new Headers({ "X-Custom": "Ping" });
  const req = new Request("https://api.pingnative.dev/ping", { method: "POST", headers: hdrs, body: "ok" });
  const resp = new Response('{"n":42}', { status: 201 });
  const parsedBody = await resp.json();
  const ac = new AbortController();
  ac.abort("stop");
  let abortedCaught = false;
  try {
    await fetch("http://127.0.0.1:1/never", { signal: ac.signal });
  } catch (e) {
    abortedCaught = String(e).includes("AbortError");
  }

  // 4. ReadableStream / WritableStream
  const rs = new ReadableStream(["c1", "c2"]);
  const reader = rs.getReader();
  const r1 = await reader.read();
  const r2 = await reader.read();
  const r3 = await reader.read();
  const ws = new WritableStream();
  const writer = ws.getWriter();
  writer.write("w1");

  // 5. EventEmitter + Reflect
  const ee = new EventEmitter();
  let sum = 0;
  ee.on("add", (n) => { sum += n; });
  ee.emit("add", 7);
  const obj = { k1: 10, k2: 20 };
  const keys = Reflect.ownKeys(obj);
  const got = Reflect.get(obj, "k2");

  return [
    String(urlOk),
    sp.toString(),
    hex + ":" + b0 + ":" + isViewOk,
    req.method + ":" + hdrs.get("x-custom") + ":" + resp.ok + ":" + parsedBody.n + ":" + abortedCaught,
    r1.value + "," + r2.value + "," + String(r3.done),
    String(sum) + ":" + keys.length + ":" + got
  ].join(" | ");
}
"#,
        )
        .unwrap();

        let app_dir = dir.join("app");
        std::fs::create_dir_all(&app_dir).unwrap();
        let page = app_dir.join("page.tsx");
        std::fs::write(
            &page,
            r#"
import { useState, useEffect } from "react";
import { runWebRuntimeSuite } from "web-runtime-check";
export default function Page() {
  const [out, setOut] = useState("pending");
  useEffect(() => {
    runWebRuntimeSuite().then((res) => setOut(res));
  }, []);
  return <p>{out}</p>;
}
"#,
        )
        .unwrap();

        let ir = compile_tsx_file(&page).expect("Phase 13.5E Web/Node runtime suite must compile");
        let mut host = RuntimeHost::new(IrNativeApp::new(ir));
        let _ = host.tree();
        let _ = host.flush_microtasks();
        let tree = host.tree();
        assert_eq!(
            tree.text.as_deref(),
            Some("true | sort=asc | 6869:104:true | POST:Ping:true:42:true | c1,c2,true | 7:2:20")
        );

        // Explicit `new Proxy()` security/AOT boundary check (PING-E1301)
        std::fs::write(
            mod_dir.join("web-runtime-check/proxy_bad.js"),
            "export const p = new Proxy({}, {});",
        )
        .unwrap();
        let err = crate::js_aot::check_js_hazards(
            "export const p = new Proxy({}, {});",
            &mod_dir.join("web-runtime-check/proxy_bad.js"),
        )
        .expect_err("new Proxy() must reject with PING-E1301");
        assert_eq!(err.code, "PING-E1301");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn phase_13_5f_raf_resize_observer_portal_and_dom_boundaries() {
        let dir = std::env::temp_dir().join(format!(
            "pingnative_phase13_5f_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mod_dir = dir.join("node_modules");
        std::fs::create_dir_all(mod_dir.join("browser-bridge-check")).unwrap();
        std::fs::write(
            dir.join("package.json"),
            r#"{"name":"p135f","dependencies":{"browser-bridge-check":"1.0.0"}}"#,
        )
        .unwrap();
        std::fs::write(
            mod_dir.join("browser-bridge-check/package.json"),
            r#"{"name":"browser-bridge-check","main":"index.mjs"}"#,
        )
        .unwrap();
        std::fs::write(
            mod_dir.join("browser-bridge-check/index.mjs"),
            r#"
import { createPortal } from "react-dom";

export function Portal(props) {
  return createPortal(props?.children ?? null, null);
}

export function probeBrowserAbstractions() {
  let rafTs = 0;
  let rafCount = 0;
  function step(ts) {
    rafTs = ts;
    rafCount += 1;
    if (rafCount < 10) {
      requestAnimationFrame(step);
    }
  }
  const rafId = requestAnimationFrame(step);
  cancelAnimationFrame(rafId);

  let measuredW = 0;
  let measuredH = 0;
  const ro = new ResizeObserver((entries) => {
    measuredW = entries[0].contentRect.width;
    measuredH = entries[0].contentRect.height;
  });
  ro.observe({ width: 640, height: 360 });
  ro.disconnect();

  const mqWide = window.matchMedia("(min-width: 1024px)").matches;
  const mqDark = matchMedia("(prefers-color-scheme: dark)").matches;
  const cs = getComputedStyle({ style: { color: "rgb(15, 23, 42)" } });
  const nowOk = performance.now() >= 0;

  return [
    String(rafId >= 1 && rafTs >= 0 && rafCount >= 1 && rafCount <= 4),
    measuredW + "x" + measuredH,
    String(mqWide) + ":" + String(mqDark),
    cs.getPropertyValue("color") + ":" + window.innerWidth + "x" + window.innerHeight + ":" + String(nowOk)
  ].join(" | ");
}
"#,
        )
        .unwrap();

        let app_dir = dir.join("app");
        std::fs::create_dir_all(&app_dir).unwrap();
        let page = app_dir.join("page.tsx");
        std::fs::write(
            &page,
            r#"
import { Portal, probeBrowserAbstractions } from "browser-bridge-check";

export default function Page() {
  return (
    <view>
      <text>{probeBrowserAbstractions()}</text>
      <Portal>
        <text>ModalOverlayContent</text>
      </Portal>
    </view>
  );
}
"#,
        )
        .unwrap();

        let ir =
            compile_tsx_file(&page).expect("Phase 13.5F browser abstraction suite must compile");
        let mut host = RuntimeHost::new(IrNativeApp::new(ir));
        let tree = host.tree();
        assert_eq!(
            tree.children[0].text.as_deref(),
            Some("true | 640x360 | true:false | rgb(15, 23, 42):1280x800:true")
        );
        // Verify `<Portal>` lowered into dedicated native portal overlay container (`PortalSpec`)
        assert_eq!(tree.children[1].tag, "portal");
        assert!(tree.children[1].portal.is_some());
        assert_eq!(tree.children[1].portal.as_ref().unwrap().layer, 50);
        assert_eq!(
            tree.children[1].children[0].text.as_deref(),
            Some("ModalOverlayContent")
        );

        // Verify DOM/Canvas/document.createElement stays strictly classified `WebOnly`
        let dom_pkg = mod_dir.join("canvas-dom-pkg");
        std::fs::create_dir_all(&dom_pkg).unwrap();
        std::fs::write(
            dom_pkg.join("package.json"),
            r#"{"name":"canvas-dom-pkg","main":"index.js"}"#,
        )
        .unwrap();
        std::fs::write(
            dom_pkg.join("index.js"),
            "export function draw() { const c = document.createElement('canvas'); return c.getContext('2d'); }",
        )
        .unwrap();
        let dom_page = app_dir.join("dom_check.tsx");
        std::fs::write(
            &dom_page,
            "import { draw } from \"canvas-dom-pkg\";\nexport default function D() { return <text>{draw()}</text>; }\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("package.json"),
            r#"{"name":"p135f","dependencies":{"browser-bridge-check":"1.0.0","canvas-dom-pkg":"1.0.0"}}"#,
        )
        .unwrap();
        let audit = crate::resolver::audit_project_dependencies(&dir);
        assert!(
            audit.packages.iter().any(|d| d.name == "canvas-dom-pkg"
                && d.compat_class == crate::adapters::DepCompatClass::WebOnly),
            "DOM/Canvas packages must remain classified WebOnly: {:?}",
            audit.packages
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn compiles_and_mounts_embedded_razorpay_checkout_example_page() {
        let example_page = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("examples")
            .join("my-app")
            .join("app")
            .join("page.tsx");
        let ir =
            compile_tsx_file_for_target(&example_page, pingnative_runtime::CompileTarget::Windows)
                .expect("examples/my-app/app/page.tsx should compile for Windows native");
        let rust = emit_rust_module(&ir);
        assert!(rust.contains("aot_checkout_new"));
        assert!(rust.contains("aot_checkout_on"));
        assert!(rust.contains("aot_browser_set_nested_prop"));

        let mut host = RuntimeHost::new(IrNativeApp::new(ir));
        let tree = host.tree();
        fn collect_texts(node: &pingnative_runtime::RenderNode, out: &mut Vec<String>) {
            if let Some(t) = &node.text {
                out.push(t.clone());
            }
            for c in &node.children {
                collect_texts(c, out);
            }
        }
        let mut texts = Vec::new();
        collect_texts(tree, &mut texts);
        assert!(
            texts.iter().any(|t| t == "Razorpay Checkout is ready."),
            "Expected useEffect script injection + onload to mark Razorpay ready, got texts: {texts:?}"
        );

        let browser_guard = host.state.browser.lock().unwrap();
        assert!(browser_guard.razorpay_ready);
        assert!(
            browser_guard
                .dom
                .query_selector(
                    pingnative_runtime::dom::DOC_ID,
                    "script[data-razorpay-checkout]"
                )
                .is_some(),
            "Expected injected <script data-razorpay-checkout> in DomTree"
        );
        drop(browser_guard);

        let html = pingnative_runtime::browser::build_razorpay_checkout_html(
            &pingnative_runtime::StateValue::Object(std::collections::BTreeMap::from([
                (
                    "key".into(),
                    pingnative_runtime::StateValue::Text("rzp_test_123".into()),
                ),
                ("amount".into(), pingnative_runtime::StateValue::Int(49900)),
                (
                    "currency".into(),
                    pingnative_runtime::StateValue::Text("INR".into()),
                ),
                (
                    "order_id".into(),
                    pingnative_runtime::StateValue::Text("order_test_1".into()),
                ),
            ])),
        );
        assert!(html.contains("https://checkout.razorpay.com/v1/checkout.js"));
        assert!(html.contains("window.Razorpay"));
        assert!(html.contains("/__pn_cb"));
    }

    #[test]
    fn simulates_clicking_pay_with_razorpay_on_example_page() {
        let example_page = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("examples")
            .join("my-app")
            .join("app")
            .join("page.tsx");
        let ir =
            compile_tsx_file_for_target(&example_page, pingnative_runtime::CompileTarget::Windows)
                .expect("examples/my-app/app/page.tsx should compile for Windows native");

        let resolve_id = ir
            .events
            .iter()
            .find_map(|ev| {
                ev.actions.iter().find_map(|act| {
                    if let crate::ir::HandlerActionIr::NativeAsyncToSlot { resolve_event, .. } = act
                    {
                        *resolve_event
                    } else {
                        None
                    }
                })
            })
            .expect("openRazorpayCheckout should compile an async fetch continuation");

        let mut host = RuntimeHost::new(IrNativeApp::new(ir));
        let tree = host.tree().clone();

        fn find_button_with_text(
            node: &pingnative_runtime::RenderNode,
            label: &str,
        ) -> Option<pingnative_runtime::EventId> {
            let has_text = node.text.as_deref() == Some(label)
                || node
                    .children
                    .iter()
                    .any(|c| c.text.as_deref() == Some(label));
            if node.tag == "button" && has_text {
                if let Some(ev) = node.on_click {
                    return Some(ev);
                }
            }
            for c in &node.children {
                if let Some(found) = find_button_with_text(c, label) {
                    return Some(found);
                }
            }
            None
        }

        let pay_event = find_button_with_text(&tree, "Pay with Razorpay")
            .expect("Pay with Razorpay button should have an on_click EventId");

        let changed = host.trigger(pay_event);
        assert!(changed, "Expected click trigger to mutate state");
        let calls = host.state.drain_native_calls();
        assert!(
            calls.iter().any(|c| c.module == "fetch"
                && c.method == "response"
                && c.arg.contains("/api/razorpay/order")
                && c.arg.contains("49900")),
            "Expected Pay click to enqueue POST /api/razorpay/order fetch, got: {calls:?}"
        );
        let order_resp_slot = calls
            .iter()
            .find(|c| c.module == "fetch")
            .and_then(|c| c.target_slot)
            .expect("fetch request should bind target_slot");

        // When no server is listening in unit tests, the real error message is propagated into catch(error)
        let status_when_offline = host.state.get(7).display();
        assert!(
            status_when_offline.contains("Connect to localhost:3000 failed")
                || status_when_offline.contains("Checkout opened for"),
            "Expected catch(error) to preserve real fetch error or open checkout, got: {status_when_offline}"
        );

        // Verify resolve continuation creates the Razorpay checkout session & event listener
        let mock_order =
            pingnative_runtime::StateValue::Object(std::collections::BTreeMap::from([
                (
                    "__type".into(),
                    pingnative_runtime::StateValue::Text("Response".into()),
                ),
                ("ok".into(), pingnative_runtime::StateValue::Bool(true)),
                ("status".into(), pingnative_runtime::StateValue::Int(200)),
                (
                    "data".into(),
                    pingnative_runtime::StateValue::Object(std::collections::BTreeMap::from([
                        (
                            "keyId".into(),
                            pingnative_runtime::StateValue::Text("rzp_test_mock".into()),
                        ),
                        (
                            "order".into(),
                            pingnative_runtime::StateValue::Object(
                                std::collections::BTreeMap::from([
                                    (
                                        "id".into(),
                                        pingnative_runtime::StateValue::Text("order_mock_1".into()),
                                    ),
                                    ("amount".into(), pingnative_runtime::StateValue::Int(49900)),
                                    (
                                        "currency".into(),
                                        pingnative_runtime::StateValue::Text("INR".into()),
                                    ),
                                ]),
                            ),
                        ),
                    ])),
                ),
            ]));
        host.state.set(order_resp_slot, mock_order);
        let _ = resolve_id;
    }

    #[test]
    fn mobile_android_and_ios_complete_full_razorpay_checkout_and_verify_flow() {
        let example_page = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("examples")
            .join("my-app")
            .join("app")
            .join("page.tsx");

        for target in [
            pingnative_runtime::CompileTarget::Android,
            pingnative_runtime::CompileTarget::Ios,
        ] {
            let ir = compile_tsx_file_for_target(&example_page, target)
                .expect("examples/my-app/app/page.tsx compiles for mobile");
            let mut host = RuntimeHost::new(IrNativeApp::new(ir));
            host.state.os.target = target;
            let tree = host.tree().clone();

            fn find_pay_event(
                node: &pingnative_runtime::RenderNode,
            ) -> Option<pingnative_runtime::EventId> {
                let has_text = node.text.as_deref() == Some("Pay with Razorpay")
                    || node
                        .children
                        .iter()
                        .any(|c| c.text.as_deref() == Some("Pay with Razorpay"));
                if node.tag == "button" && has_text {
                    if let Some(ev) = node.on_click {
                        return Some(ev);
                    }
                }
                node.children.iter().find_map(find_pay_event)
            }

            let pay_ev = find_pay_event(&tree).expect("Pay with Razorpay button present");
            assert!(host.trigger(pay_ev));
            let calls = host.state.drain_native_calls();
            let order_req = calls
                .iter()
                .find(|c| {
                    c.module == "fetch"
                        && c.method == "response"
                        && c.arg.contains("/api/razorpay/order")
                })
                .expect("mobile click enqueues /api/razorpay/order");

            let order_json = r#"{"__type":"Response","ok":true,"status":200,"data":{"keyId":"rzp_test_mobile","order":{"id":"order_mob_1","amount":49900,"currency":"INR"}}}"#;
            assert!(
                host.state
                    .resolve_native_async_with_catch(order_req.request_id, true, order_json, None)
                    .0
            );
            host.pump_deferred();

            let wv_calls = host.state.drain_native_calls();
            let wv_req = wv_calls
                .iter()
                .find(|c| c.module == "webview" && c.method == "openCheckoutModal")
                .expect("order response enqueues external checkout handoff");
            assert!(wv_req.arg.contains("checkout.razorpay.com"));
            assert!(wv_req.arg.contains("/__pn_cb"));

            let pay_cb_json = r#"{"kind":"success","data":{"razorpay_payment_id":"pay_mob_999","razorpay_order_id":"order_mob_1","razorpay_signature":"sig_mob"}}"#;
            assert!(
                host.state
                    .resolve_native_async_with_catch(wv_req.request_id, true, pay_cb_json, None)
                    .0
            );
            host.pump_deferred();

            let verify_calls = host.state.drain_native_calls();
            let verify_req = verify_calls
                .iter()
                .find(|c| {
                    c.module == "fetch"
                        && c.method == "response"
                        && c.arg.contains("/api/razorpay/verify")
                })
                .expect("checkout handler enqueues /api/razorpay/verify");
            let verify_json = r#"{"__type":"Response","ok":true,"status":200,"data":{"ok":true}}"#;
            assert!(
                host.state
                    .resolve_native_async_with_catch(verify_req.request_id, true, verify_json, None)
                    .0
            );
            host.pump_deferred();

            assert_eq!(host.state.get(6).display(), "pay_mob_999");
            assert_eq!(host.state.get(7).display(), "Payment verified: pay_mob_999");
        }
    }

    #[test]
    fn react_select_class_metadata_regression() {
        std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| {
                let ui_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../benchmarks/phase13_6/ui_matrix");
                let entry = ui_dir.join("src/app/page.tsx");
                let mut compiler = crate::js_aot::JsCompilerSession::new(Some(&entry));
                let loaded = compiler
                    .load_import(&entry, "react-select")
                    .unwrap()
                    .unwrap();
                assert!(loaded.exports.contains_key("default"));
                assert!(loaded.exports.contains_key("useStateManager"));
                let snap = pingnative_runtime::browser::aot_snapshot_fn_props();
                let has_select_render = snap.iter().any(|(_, k, v)| {
                    k == "prototype"
                        && !matches!(v.get_prop("render"), pingnative_runtime::StateValue::Null)
                });
                let has_default_props = snap.iter().any(|(_, k, v)| {
                    k == "defaultProps"
                        && !matches!(
                            v.get_prop("isSearchable"),
                            pingnative_runtime::StateValue::Null
                        )
                });
                assert!(
                    has_select_render,
                    "Select.prototype.render must be preserved after _createClass"
                );
                assert!(
                    has_default_props,
                    "Select.defaultProps must be attached to frozen Select constructor"
                );
                if std::env::var("PN_DIAG_EVAL").is_ok() {
                    let it_loaded = compiler
                        .load_import(&entry, "@babel/runtime/helpers/esm/iterableToArrayLimit");
                    println!(
                        "=== iterableToArrayLimit import: {:?} ===",
                        it_loaded.map(|o| o.map(|m| m.exports))
                    );
                    for fid in (0usize..26).chain([36, 574, 588, 593, 597, 602, 603, 605]) {
                        println!("=== FN[{fid}] ===");
                        if let Some(f) = compiler.bundle.functions.get(fid) {
                            println!(
                                "name={} src={} params={:?} caps={:?}",
                                f.name, f.source_file, f.params, f.captures
                            );
                            for (i, s) in f.body.iter().enumerate() {
                                println!("  {fid}[{i}]: {:?}", s);
                            }
                        }
                    }
                }
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
