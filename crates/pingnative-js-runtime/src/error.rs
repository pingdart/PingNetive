//! Error representations.
//!
//! Five situations are kept strictly apart and are never converted into `Null` or `Undefined`:
//!
//! | Situation | Representation |
//! |---|---|
//! | missing property / absent value | `JsValue::Undefined` (valid JavaScript) |
//! | explicit `null` | `JsValue::Null` (valid JavaScript) |
//! | a JavaScript exception | [`Abrupt::Throw`] carrying the thrown value |
//! | an operation PingNative does not implement | [`Abrupt::Unsupported`] with a `PING-E13xx` code |
//! | an invalid or foreign handle (an engine bug) | [`Abrupt::InvalidHandle`] — never catchable by JS |
//! | the heap limit was reached | [`Abrupt::MemoryLimit`] |
//!
//! `Unsupported` and `MemoryLimit` become catchable JavaScript exceptions only when generated
//! code asks for it through `Realm::into_exception`; `InvalidHandle` never does.

use std::fmt;

use crate::handle::{ObjectId, RealmId};
use crate::value::JsValue;

/// Diagnostic codes. `PING-E1311` (BigInt) and `PING-E1312` (unsupported iterable) are reserved
/// for later milestones.
pub mod codes {
    /// An operation that PingNative does not implement.
    pub const UNSUPPORTED_OPERATION: &str = "PING-E1310";
    /// A stale or foreign object handle (internal error).
    pub const INVALID_HANDLE: &str = "PING-E1313";
    /// The heap object-count or byte limit was reached.
    pub const MEMORY_LIMIT: &str = "PING-E1314";
    /// The maximum call depth was exceeded.
    pub const CALL_DEPTH: &str = "PING-E1315";
}

/// The built-in error constructors supported by the realm.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorKind {
    Error,
    TypeError,
    RangeError,
    ReferenceError,
    SyntaxError,
}

impl ErrorKind {
    pub fn name(self) -> &'static str {
        match self {
            ErrorKind::Error => "Error",
            ErrorKind::TypeError => "TypeError",
            ErrorKind::RangeError => "RangeError",
            ErrorKind::ReferenceError => "ReferenceError",
            ErrorKind::SyntaxError => "SyntaxError",
        }
    }
}

/// A feature PingNative does not implement, with the operation that was attempted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsupported {
    pub code: &'static str,
    pub operation: String,
}

/// A handle that cannot be resolved to a live object in the realm it was used with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeapError {
    /// The slot was freed (or never existed) or has been reused with a newer generation.
    Stale(ObjectId),
    /// The handle was issued by a different realm.
    Foreign { handle: ObjectId, realm: RealmId },
}

/// Which limit was hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitKind {
    Objects,
    Bytes,
}

/// The heap refused an allocation because a configured limit would be exceeded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryLimit {
    pub kind: LimitKind,
    pub limit: usize,
    pub in_use: usize,
    pub requested: usize,
}

/// Anything that interrupts normal evaluation.
#[derive(Clone, Debug)]
pub enum Abrupt {
    Throw(JsValue),
    Unsupported(Unsupported),
    InvalidHandle(HeapError),
    MemoryLimit(MemoryLimit),
}

pub type JsResult<T> = Result<T, Abrupt>;

impl Abrupt {
    pub fn unsupported(operation: impl Into<String>) -> Abrupt {
        Abrupt::Unsupported(Unsupported {
            code: codes::UNSUPPORTED_OPERATION,
            operation: operation.into(),
        })
    }

    /// `true` when JavaScript code can observe this as an exception once converted.
    pub fn is_catchable(&self) -> bool {
        !matches!(self, Abrupt::InvalidHandle(_))
    }
}

impl From<HeapError> for Abrupt {
    fn from(e: HeapError) -> Self {
        Abrupt::InvalidHandle(e)
    }
}

impl From<MemoryLimit> for Abrupt {
    fn from(e: MemoryLimit) -> Self {
        Abrupt::MemoryLimit(e)
    }
}

impl fmt::Display for HeapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HeapError::Stale(h) => write!(
                f,
                "{}: stale object handle (index {}, generation {})",
                codes::INVALID_HANDLE,
                h.index(),
                h.generation()
            ),
            HeapError::Foreign { handle, realm } => write!(
                f,
                "{}: object handle from realm {} used in realm {}",
                codes::INVALID_HANDLE,
                handle.realm().raw(),
                realm.raw()
            ),
        }
    }
}

impl fmt::Display for MemoryLimit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.kind {
            LimitKind::Objects => "objects",
            LimitKind::Bytes => "bytes",
        };
        write!(
            f,
            "{}: heap limit reached ({what}: limit {}, in use {}, requested {})",
            codes::MEMORY_LIMIT,
            self.limit,
            self.in_use,
            self.requested
        )
    }
}

impl fmt::Display for Abrupt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Abrupt::Throw(_) => f.write_str("uncaught JavaScript exception"),
            Abrupt::Unsupported(u) => {
                write!(f, "{}: unsupported operation: {}", u.code, u.operation)
            }
            Abrupt::InvalidHandle(e) => e.fmt(f),
            Abrupt::MemoryLimit(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for HeapError {}
impl std::error::Error for MemoryLimit {}
impl std::error::Error for Abrupt {}
