//! Automatic Native Adapter Registry (`PingBridge`).
//!
//! Maps standard NPM package imports (`axios`, `lodash`, `zod`, `zustand`, `react-icons`,
//! `react-hook-form`, `socket.io-client`, `firebase`, `razorpay`, `framer-motion`, etc.)
//! internally to PingNative's native engine without requiring `@pingnative/*` replacement packages.

use std::collections::{HashMap, HashSet};

use pingnative_runtime::StateValue;

#[derive(Debug, Clone)]
pub struct ZustandActionUpdate {
    pub field: String,
    pub value: StateValue,
    pub is_delta: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ZustandStoreDef {
    pub fields: Vec<(String, StateValue)>,
    pub actions: HashMap<String, Vec<ZustandActionUpdate>>,
}

#[derive(Debug, Clone, Default)]
pub struct AxiosInstanceConfig {
    pub base_url: Option<String>,
    pub default_headers: Vec<(String, String)>,
    pub timeout_ms: Option<i64>,
}

#[derive(Debug, Clone, Default)]
pub struct RhfRule {
    pub required: bool,
    pub min_length: Option<usize>,
}

#[derive(Debug, Clone, Default)]
pub struct RhfFormDef {
    pub default_values: HashMap<String, String>,
    pub field_slots: HashMap<String, usize>,
    pub error_slots: HashMap<String, usize>,
    pub rules: HashMap<String, RhfRule>,
    pub errors_var: Option<String>,
    pub register_var: Option<String>,
    pub handle_submit_var: Option<String>,
    pub watch_var: Option<String>,
    pub reset_var: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct NpmAdapterContext {
    pub axios_vars: HashMap<String, AxiosInstanceConfig>,
    pub zod_vars: HashSet<String>,
    pub zod_schemas: HashMap<String, String>,
    pub lodash_ns_vars: HashSet<String>,
    pub lodash_fn_vars: HashMap<String, String>,
    pub zustand_create_vars: HashSet<String>,
    pub zustand_stores: HashMap<String, ZustandStoreDef>,
    pub zustand_bound_slots: HashMap<String, usize>,
    pub react_icon_vars: HashSet<String>,
    pub rhf_use_form_vars: HashSet<String>,
    pub rhf_forms: Vec<RhfFormDef>,
    pub framer_motion_vars: HashSet<String>,
    pub socket_io_vars: HashSet<String>,
    pub firebase_vars: HashSet<String>,
    pub razorpay_vars: HashSet<String>,
}

/// Returns native `<svg>` vector markup for `react-icons/*` and `lucide-react` JSX components.
pub fn react_icon_svg_markup(icon_name: &str, color: &str) -> String {
    let lower = icon_name.to_ascii_lowercase();
    let body = if lower.contains("home") {
        r#"<path d="M3 10 L12 3 L21 10 L21 20 L14 20 L14 14 L10 14 L10 20 L3 20 Z" fill="CURRENT"/>"#
    } else if lower.contains("check") {
        r#"<circle cx="12" cy="12" r="9" fill="none" stroke="CURRENT" stroke-width="2"/><path d="M7 12 L10.5 15.5 L17 8.5" fill="none" stroke="CURRENT" stroke-width="2.2"/>"#
    } else if lower.contains("search") {
        r#"<circle cx="10.5" cy="10.5" r="6.5" fill="none" stroke="CURRENT" stroke-width="2"/><line x1="15.5" y1="15.5" x2="21" y2="21" stroke="CURRENT" stroke-width="2.2"/>"#
    } else if lower.contains("user") {
        r#"<circle cx="12" cy="8" r="4" fill="none" stroke="CURRENT" stroke-width="2"/><path d="M4 20 L8 15 L16 15 L20 20" fill="none" stroke="CURRENT" stroke-width="2"/>"#
    } else if lower.contains("plus") || lower.contains("add") {
        r#"<line x1="12" y1="5" x2="12" y2="19" stroke="CURRENT" stroke-width="2.2"/><line x1="5" y1="12" x2="19" y2="12" stroke="CURRENT" stroke-width="2.2"/>"#
    } else if lower.contains("minus") {
        r#"<line x1="5" y1="12" x2="19" y2="12" stroke="CURRENT" stroke-width="2.2"/>"#
    } else if lower.contains("cart") || lower.contains("bag") {
        r#"<rect x="4" y="8" width="16" height="12" rx="2" fill="none" stroke="CURRENT" stroke-width="2"/><path d="M8 8 L10 4 L14 4 L16 8" fill="none" stroke="CURRENT" stroke-width="2"/>"#
    } else if lower.contains("bell") {
        r#"<rect x="6" y="6" width="12" height="11" rx="5" fill="none" stroke="CURRENT" stroke-width="2"/><line x1="4" y1="17" x2="20" y2="17" stroke="CURRENT" stroke-width="2"/>"#
    } else {
        r#"<rect x="4" y="4" width="16" height="16" rx="4" fill="none" stroke="CURRENT" stroke-width="2"/><circle cx="12" cy="12" r="3" fill="CURRENT"/>"#
    };
    let resolved = body.replace("CURRENT", color);
    format!(r#"<svg viewBox="0 0 24 24">{resolved}</svg>"#)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DepCompatClass {
    AotCompatible,
    NativeAdapter,
    PartiallyCompatible,
    WebOnly,
    ServerOnly,
    Unsupported,
}

impl DepCompatClass {
    pub fn as_str(self) -> &'static str {
        match self {
            DepCompatClass::AotCompatible => "aot-compatible",
            DepCompatClass::NativeAdapter => "native-adapter",
            DepCompatClass::PartiallyCompatible => "partial",
            DepCompatClass::WebOnly => "web-only",
            DepCompatClass::ServerOnly => "server-only",
            DepCompatClass::Unsupported => "unsupported",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeAdapterSpec {
    pub package: &'static str,
    pub compat_class: DepCompatClass,
    pub engine: &'static str,
    pub supported_apis: &'static [&'static str],
    pub unsupported_apis: &'static [&'static str],
    pub notes: &'static str,
}

static ADAPTER_REGISTRY: &[NativeAdapterSpec] = &[
    // Core framework built-ins
    NativeAdapterSpec {
        package: "react",
        compat_class: DepCompatClass::AotCompatible,
        engine: "PingReact -> PingRuntime",
        supported_apis: &[
            "useState",
            "useEffect",
            "useRef",
            "useReducer",
            "useMemo",
            "useCallback",
            "createContext",
            "useContext",
        ],
        unsupported_apis: &["lazy", "Suspense (streaming SSR)", "forwardRef (imperative DOM)"],
        notes: "Compiles React hooks & JSX directly into Rust StateStore slots and RenderNode trees.",
    },
    NativeAdapterSpec {
        package: "next",
        compat_class: DepCompatClass::AotCompatible,
        engine: "PingRouter + PingRenderer",
        supported_apis: &[
            "next/link (Link)",
            "next/image (Image)",
            "next/navigation (useRouter, useParams, useSearchParams, usePathname)",
        ],
        unsupported_apis: &["next/headers", "next/server (native binary)"],
        notes: "App Router routes & navigation map natively; Route Handlers stay on Web server.",
    },
    NativeAdapterSpec {
        package: "react-dom",
        compat_class: DepCompatClass::WebOnly,
        engine: "Next.js Web Engine",
        supported_apis: &["Web SSR & Hydration"],
        unsupported_apis: &["createPortal", "flushSync", "findDOMNode"],
        notes: "Used on Web; native builds use PingEngine without DOM/WebView.",
    },
    // Standard NPM packages with Automatic Native Adapters
    NativeAdapterSpec {
        package: "axios",
        compat_class: DepCompatClass::NativeAdapter,
        engine: "PingRuntime::NativeHttp + web_apis::axios_response_with_headers",
        supported_apis: &[
            "axios.get(url, config?)",
            "axios.post(url, data?, config?)",
            "axios.put(url, data?, config?)",
            "axios.patch(url, data?, config?)",
            "axios.delete(url, config?)",
            "axios.create({ baseURL, headers, timeout })",
            "axios.interceptors.request / response",
            "response.data / status / statusText / headers",
            "AxiosError (4xx/5xx catch semantics & cancellation)",
        ],
        unsupported_apis: &["custom binary adapters", "CancelToken (legacy deprecated)"],
        notes: "Maps Axios HTTP calls cleanly onto OS-native TLS networking preserving headers, interceptors, and 4xx/5xx catch errors.",
    },
    NativeAdapterSpec {
        package: "lodash",
        compat_class: DepCompatClass::NativeAdapter,
        engine: "PingRuntime::web_apis::lodash_* + ArrayMethod AOT",
        supported_apis: &[
            "uniq",
            "compact",
            "flatten",
            "chunk",
            "capitalize",
            "camelCase",
            "kebabCase",
            "snakeCase",
            "truncate",
            "pick",
            "omit",
            "groupBy",
            "sortBy",
            "get",
            "clamp",
        ],
        unsupported_apis: &["template (uses Function)", "mixin (prototype mutation)"],
        notes: "Compiles lodash & lodash-es collection/string/object/math helpers cleanly to Rust without bundling JS.",
    },
    NativeAdapterSpec {
        package: "lodash-es",
        compat_class: DepCompatClass::NativeAdapter,
        engine: "PingRuntime::web_apis::lodash_* + ArrayMethod AOT",
        supported_apis: &[
            "uniq",
            "compact",
            "flatten",
            "chunk",
            "capitalize",
            "camelCase",
            "kebabCase",
            "snakeCase",
            "pick",
            "omit",
            "groupBy",
            "sortBy",
            "get",
            "clamp",
        ],
        unsupported_apis: &["template", "mixin"],
        notes: "ESM sibling of lodash mapped cleanly to the same Rust helpers.",
    },
    NativeAdapterSpec {
        package: "zod",
        compat_class: DepCompatClass::NativeAdapter,
        engine: "PingRuntime::web_apis::zod_safe_parse_json_spec",
        supported_apis: &[
            "z.object({...})",
            "z.string().min().max().email().url().uuid().regex()",
            "z.number().min().max()",
            "z.boolean()",
            "z.array(...) / z.enum([...]) / z.literal(...) / z.union([...])",
            ".optional() / .nullable() / .default(...)",
            ".safeParse(val) / .parse(val) / error.issues",
        ],
        unsupported_apis: &["superRefine (arbitrary JS closures)", "z.custom() arbitrary predicates"],
        notes: "Lowers declarative Zod schemas into zero-JS Rust validation rules returning { success, data, error: { message, issues } }.",
    },
    NativeAdapterSpec {
        package: "zustand",
        compat_class: DepCompatClass::NativeAdapter,
        engine: "PingRuntime::StateStore + EventId dispatch",
        supported_apis: &[
            "create((set) => ({ ... }))",
            "useStore((s) => s.field)",
            "useStore() destructuring",
            "useStore.subscribe(...)",
            "set((state) => ({ ... })) partial merge",
            "set({ key: val })",
        ],
        unsupported_apis: &["temporal/custom prototype middlewares"],
        notes: "Maps Zustand stores, selectors & partial state merges directly onto shared PingRuntime StateStore slots.",
    },
    NativeAdapterSpec {
        package: "react-icons",
        compat_class: DepCompatClass::NativeAdapter,
        engine: "PingJS NodeModules SVG Extractor + PingRenderer::DrawSvg",
        supported_apis: &[
            "node_modules GenIcon SVG tree compilation across all packs (fa, fi, md, lu, io5, bs, hi...)",
            "size / color / className props",
        ],
        unsupported_apis: &["dynamic runtime IconContext.Provider SVG string injection"],
        notes: "Extracts real GenIcon SVG geometry from installed node_modules/react-icons into native DrawSvg primitives.",
    },
    NativeAdapterSpec {
        package: "lucide-react",
        compat_class: DepCompatClass::NativeAdapter,
        engine: "PingJS NodeModules SVG Extractor + PingRenderer::DrawSvg",
        supported_apis: &[
            "node_modules createLucideIcon SVG node extraction",
            "size / color / className props",
        ],
        unsupported_apis: &["dynamic icon lookup via string table"],
        notes: "Extracts authentic SVG paths/circles/lines from installed node_modules/lucide-react into native DrawSvg primitives.",
    },
    NativeAdapterSpec {
        package: "react-hook-form",
        compat_class: DepCompatClass::NativeAdapter,
        engine: "PingReact Form Hooks + StateStore",
        supported_apis: &[
            "useForm({ defaultValues })",
            "{...register(fieldName, { required, minLength })}",
            "handleSubmit(fn)",
            "watch(fieldName)",
            "formState.errors",
        ],
        unsupported_apis: &["useFieldArray dynamic nested refs", "imperative DOM focus refs"],
        notes: "Compiles useForm, register spread props, validation rules, watch, errors, and handleSubmit onto native StateStore slots.",
    },
    NativeAdapterSpec {
        package: "socket.io-client",
        compat_class: DepCompatClass::NativeAdapter,
        engine: "PingRuntime::SocketIoClient (RFC-6455 + Engine.IO v4)",
        supported_apis: &[
            "io(url, { auth, extraHeaders })",
            "Namespaces & persistent reconnect backoff",
            "Heartbeat PING/PONG & connect/disconnect events",
            "socket.emit(event, payload) & emit_with_ack",
            "socket.on(event, handler)",
            "socket.disconnect()",
        ],
        unsupported_apis: &["HTTP long-polling transport fallback", "binary custom parsers"],
        notes: "Persistent pure-Rust SocketIoClient implementing RFC-6455 WebSocket + Engine.IO v4 over TCP/TLS.",
    },
    NativeAdapterSpec {
        package: "firebase",
        compat_class: DepCompatClass::PartiallyCompatible,
        engine: "PingBridge::Firebase (Modular Auth/Firestore HTTPS REST)",
        supported_apis: &[
            "firebase/app (initializeApp)",
            "firebase/auth (signInWithEmailAndPassword REST)",
            "firebase/firestore (getDoc, getDocs, addDoc REST)",
        ],
        unsupported_apis: &["firebase-admin in client bundle", "firebase/analytics Web gtag", "IndexedDB persistence inside native binary"],
        notes: "Maps modular Firebase client APIs onto HTTPS REST while rejecting server/admin secrets in client builds.",
    },
    NativeAdapterSpec {
        package: "razorpay",
        compat_class: DepCompatClass::PartiallyCompatible,
        engine: "PingBridge::Payments / OS Browser Checkout Handoff",
        supported_apis: &[
            "External OS browser checkout modal handoff (zero WebView)",
            "Order fetch + test checkout status without key_secret in client",
        ],
        unsupported_apis: &["In-process Node SDK (key_secret) in client binary"],
        notes: "Server order signing stays on Next.js backend (PING-E1306 blocks key_secret in client); native client uses OS checkout handoff.",
    },
    NativeAdapterSpec {
        package: "framer-motion",
        compat_class: DepCompatClass::NativeAdapter,
        engine: "PingRuntime ActiveMotion + PingRenderer Transitions",
        supported_apis: &[
            "motion.div / motion.button / motion.section / motion.span",
            "initial / animate (opacity, y, scale) / transition ({ duration })",
        ],
        unsupported_apis: &["SVG path morphing", "layoutId FLIP across portals", "useScroll DOM targets"],
        notes: "Interpolates initial -> animate transitions over duration via PingRuntime ActiveMotion slots and RenderNode opacity/layout.",
    },
    // Server-only dependencies (stay on Next.js backend / API routes)
    NativeAdapterSpec {
        package: "prisma",
        compat_class: DepCompatClass::ServerOnly,
        engine: "Next.js Backend / Route Handlers",
        supported_apis: &["Next.js /api/* routes & Server Components"],
        unsupported_apis: &["Client native AOT bundle"],
        notes: "ORM/CLI stays on Next.js server; native apps communicate with /api/* routes via axios/fetch.",
    },
    NativeAdapterSpec {
        package: "@prisma/client",
        compat_class: DepCompatClass::ServerOnly,
        engine: "Next.js Backend / Route Handlers",
        supported_apis: &["Next.js /api/* routes & Server Actions"],
        unsupported_apis: &["Client native AOT bundle"],
        notes: "Database client executes strictly on the Next.js backend.",
    },
    NativeAdapterSpec {
        package: "pg",
        compat_class: DepCompatClass::ServerOnly,
        engine: "Next.js Backend",
        supported_apis: &["Next.js /api/* routes"],
        unsupported_apis: &["Client native AOT bundle"],
        notes: "PostgreSQL driver stays on the Next.js backend.",
    },
    NativeAdapterSpec {
        package: "mongoose",
        compat_class: DepCompatClass::ServerOnly,
        engine: "Next.js Backend",
        supported_apis: &["Next.js /api/* routes"],
        unsupported_apis: &["Client native AOT bundle"],
        notes: "Database ODM stays on the Next.js backend.",
    },
    // Material UI / heavy DOM libraries
    NativeAdapterSpec {
        package: "@mui/material",
        compat_class: DepCompatClass::WebOnly,
        engine: "Next.js Web Engine",
        supported_apis: &["Web React DOM SSR & hydration"],
        unsupported_apis: &["Emotion DOM style injection inside zero-JS native binary"],
        notes: "Web UI kit; guard with os.isWeb or build shared UI with Tailwind CSS / PingCSS.",
    },
    // PingNative ecosystem packages (still supported seamlessly if present)
    NativeAdapterSpec {
        package: "@pingnative/core",
        compat_class: DepCompatClass::AotCompatible,
        engine: "PingRuntime + PingRenderer",
        supported_apis: &["os", "stor", "native", "SafeArea", "VirtualList", "VirtualGrid", "SectionList"],
        unsupported_apis: &[],
        notes: "Optional PingNative runtime helper package.",
    },
    NativeAdapterSpec {
        package: "@pingnative/next",
        compat_class: DepCompatClass::WebOnly,
        engine: "Next.js Web Adapter",
        supported_apis: &["withPingNative", "syncWebFonts", "syncWebIcons"],
        unsupported_apis: &[],
        notes: "Build-time Next.js configuration wrapper.",
    },
];

pub fn all_native_adapters() -> &'static [NativeAdapterSpec] {
    ADAPTER_REGISTRY
}

pub fn normalize_package_name(specifier: &str) -> &str {
    let trimmed = specifier.trim();
    if let Some(after_at) = trimmed.strip_prefix('@') {
        if let Some(slash1) = after_at.find('/') {
            let rest = &after_at[slash1 + 1..];
            if let Some(slash2) = rest.find('/') {
                return &trimmed[..1 + slash1 + 1 + slash2];
            }
        }
        return trimmed;
    }
    trimmed.split('/').next().unwrap_or(trimmed)
}

pub fn lookup_native_adapter(specifier: &str) -> Option<&'static NativeAdapterSpec> {
    let top = normalize_package_name(specifier);
    ADAPTER_REGISTRY.iter().find(|spec| spec.package == top)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_subpath_imports_to_registered_adapters() {
        assert_eq!(
            lookup_native_adapter("axios").map(|a| a.compat_class),
            Some(DepCompatClass::NativeAdapter)
        );
        assert_eq!(
            lookup_native_adapter("react-icons/fa").map(|a| a.package),
            Some("react-icons")
        );
        assert_eq!(
            lookup_native_adapter("firebase/auth").map(|a| a.compat_class),
            Some(DepCompatClass::PartiallyCompatible)
        );
        assert_eq!(
            lookup_native_adapter("@prisma/client").map(|a| a.compat_class),
            Some(DepCompatClass::ServerOnly)
        );
    }
}
