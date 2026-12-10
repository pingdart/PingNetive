//! Stable handles that identify heap objects and symbols.
//!
//! The heap itself arrives in a later milestone; the handle type is defined now because equality
//! and `JsValue` need it. An `ObjRef` is an index plus a generation counter: when a slot is
//! freed and reused its generation changes, so a stale handle can be detected instead of
//! silently aliasing a different object.

/// Identity of a heap object. Two values refer to the same object exactly when their `ObjRef`s
/// are equal. 8 bytes, `Copy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ObjRef {
    index: u32,
    generation: u32,
}

impl ObjRef {
    pub const fn new(index: u32, generation: u32) -> Self {
        Self { index, generation }
    }

    pub const fn index(self) -> u32 {
        self.index
    }

    pub const fn generation(self) -> u32 {
        self.generation
    }
}

/// Identity of a `Symbol` value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SymbolId(pub u32);
