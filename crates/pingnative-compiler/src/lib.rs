//! PingCompiler: TypeScript/TSX -> ComponentIr -> Native Rust/LLVM AOT compiler.

pub mod codegen;
pub mod interpreter;
pub mod ir;
pub mod lexer;
pub mod parser;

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
        assert!(android_rust.contains("state.native_call(\"haptics\", \"impact\""));
        assert!(android_rust.contains("state.native_call(\"toast\", \"show\""));
        assert!(android_rust.contains("state.native_call_async(\"clipboard\", \"read\""));

        // Verify async request/resolve flow updates state slot in interpreter runtime:
        use pingnative_runtime::NativeApp;
        let mut runtime_app = IrNativeApp::new(android_ir);
        let mut store = pingnative_runtime::StateStore::new();
        store.os.target = pingnative_runtime::CompileTarget::Android;
        runtime_app.init_state(&mut store);
        runtime_app.dispatch(pingnative_runtime::EventId(1), &mut store);
        let reqs = store.drain_native_calls();
        let clip_req = reqs
            .iter()
            .find(|r| r.module == "clipboard" && r.method == "read")
            .expect("expected async clipboard.read request");
        assert!(store.resolve_native_async(clip_req.request_id, true, "PingSecret", None));
        assert_eq!(store.get_text(0), "PingSecret");
    }

    #[test]
    fn rejects_unsupported_syntax_with_explicit_diagnostic_codes() {
        let try_catch_tsx = r#"
export default function BadTry() {
  const onSave = async () => {
    try {
      await native.toast.show({ text: "ok" });
    } catch (e) {}
  };
  return <button onClick={onSave}>Save</button>;
}
"#;
        let err = compile_tsx(try_catch_tsx).expect_err("try/catch must error explicitly");
        assert_eq!(err.code, "PING-E1001");

        let loop_tsx = r#"
export default function BadLoop() {
  for (let i = 0; i < 3; i += 1) {}
  return <div>Hi</div>;
}
"#;
        let loop_err = compile_tsx(loop_tsx).expect_err("for loop must error explicitly");
        assert_eq!(loop_err.code, "PING-E1003");

        let effect_tsx = r#"
export default function BadHook() {
  useEffect(() => {}, []);
  return <div>Hi</div>;
}
"#;
        let hook_err = compile_tsx(effect_tsx).expect_err("useEffect must error explicitly");
        assert_eq!(hook_err.code, "PING-E1004");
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
        assert!(rust.contains(".chars().count()"));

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
}
