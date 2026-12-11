//! JavaScript semantics for PingNative native AOT output.
//!
//! This crate provides **semantics**, not source evaluation: it has no parser, no evaluator, no
//! bytecode and no `eval`, and it must never depend on `pingnative-compiler`. Generated native
//! code calls into it. It has no production dependencies and forbids `unsafe`.
//!
//! Contents:
//! * **M1** — the value model ([`JsValue`]), UTF-16 strings ([`JsString`]), Number semantics
//!   ([`number`]) and the four equality operations ([`equality`]).
//! * **M2** — the object heap ([`JsHeap`]) with generational handles ([`ObjectId`]), objects with
//!   JavaScript property ordering and descriptors, arrays with holes and sparse storage, function
//!   objects and closure scopes, all behind a [`Realm`] that owns the heap and enforces exclusive
//!   access.
//!
//! Garbage collection (M3), `Map`/`Set`/weak collections (M4) and the connection to generated
//! code (M5) are not implemented. Until M3 there is no reclamation other than explicit
//! [`JsHeap::deallocate`]; the realm's allocation limits bound growth.
//!
//! Everything is `Send`; [`Realm`] is deliberately `!Sync` (see `realm.rs`). Nothing uses `Rc`.

#![forbid(unsafe_code)]

pub mod bigint;
pub mod collections;
pub mod equality;
pub mod error;
pub mod functions;
pub mod gc;
pub mod handle;
pub mod heap;
pub mod number;
pub mod object;
pub mod property;
pub mod realm;
pub mod string;
pub mod trace;
pub mod value;

mod arrays;
mod objects;

pub use bigint::JsBigInt;
pub use collections::{IteratorData, IteratorKind, MapData, SetData, WeakMapData, WeakSetData};
pub use equality::{loose_equals, same_value, same_value_zero, strict_equals, ObjectCoercion};
pub use error::{
    codes, Abrupt, ErrorKind, HeapError, JsResult, LimitKind, MemoryLimit, Unsupported,
};
pub use functions::{CallContext, FunctionSpec};
pub use gc::{
    GcConfig, GcError, GcReport, GcSuppressGuard, RootId, RootKind, RootScope, WeakTracer,
};
pub use handle::{ObjectId, RealmId, RealmIdentityExhausted, SymbolId};
pub use heap::{HeapStats, JsHeap, Limits};
pub use object::{
    ArrayData, CodeId, FunctionData, FunctionKind, HeapObject, ObjectKind, ScopeData,
};
pub use property::{PropKey, Property, PropertyDescriptor, PropertySlot};
pub use realm::{Intrinsics, NativeDispatch, Realm, RealmConfig};
pub use string::JsString;
pub use trace::Trace;
pub use value::{ConversionError, JsValue, PrimitiveHint};
