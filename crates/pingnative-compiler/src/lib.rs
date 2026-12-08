//! PingCompiler: TypeScript/TSX -> ComponentIr -> Native Rust/LLVM AOT compiler.

pub mod adapters;
pub mod codegen;
pub mod interpreter;
pub mod ir;
pub mod lexer;
pub mod parser;
pub mod resolver;

pub use codegen::{emit_full_app_crate, emit_native_crate, emit_rust_module, AppRouteCodegen};
pub use interpreter::IrNativeApp;
pub use ir::{ComponentIr, ExprIr, JsxNodeIr, StateHookIr};
pub use lexer::CompileError;
pub use parser::{
    compile_tsx, compile_tsx_file, compile_tsx_file_for_target, compile_tsx_for_target,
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
    }
}
