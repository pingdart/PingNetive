//! JavaScript semantics for PingNative native AOT output.
//!
//! This crate provides **semantics**, not source evaluation: it has no parser, no evaluator, no
//! bytecode and no `eval`, and it must never depend on `pingnative-compiler`. Generated native
//! code calls into it. It has no dependencies and forbids `unsafe`.
//!
//! Milestone M1 contents: the value model ([`JsValue`]), UTF-16 strings ([`JsString`]), Number
//! semantics ([`number`]) and the four equality operations ([`equality`]). The object heap,
//! garbage collector and collections arrive in later milestones.
//!
//! Everything here is `Send + Sync`: the realm that will own these values migrates between
//! threads across calls (see `docs/PHASE_13_9B_M0_AUDIT.md`, section 1), so nothing uses `Rc`.

#![forbid(unsafe_code)]

pub mod equality;
pub mod handle;
pub mod number;
pub mod string;
pub mod value;

pub use equality::{loose_equals, same_value, same_value_zero, strict_equals, ObjectCoercion};
pub use handle::{ObjRef, SymbolId};
pub use string::JsString;
pub use value::{ConversionError, JsValue, PrimitiveHint};
