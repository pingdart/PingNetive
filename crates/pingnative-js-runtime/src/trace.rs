//! Reference enumeration, the interface the M3 tracing collector will use.
//!
//! Every type that can hold an [`ObjectId`] implements [`Trace`] and reports each handle it
//! holds to a visitor. The collector (M3) walks the graph from the roots by calling `trace` on
//! the root set and on each reachable [`HeapObject`](crate::object::HeapObject). Circular
//! references need no special handling: they are only edges.

use crate::handle::ObjectId;
use crate::value::JsValue;

pub trait Trace {
    fn trace(&self, visitor: &mut dyn FnMut(ObjectId));
}

impl Trace for JsValue {
    fn trace(&self, visitor: &mut dyn FnMut(ObjectId)) {
        if let JsValue::Object(id) = self {
            visitor(*id);
        }
    }
}

impl<T: Trace> Trace for Option<T> {
    fn trace(&self, visitor: &mut dyn FnMut(ObjectId)) {
        if let Some(inner) = self {
            inner.trace(visitor);
        }
    }
}

impl Trace for ObjectId {
    fn trace(&self, visitor: &mut dyn FnMut(ObjectId)) {
        visitor(*self);
    }
}

impl<T: Trace> Trace for [T] {
    fn trace(&self, visitor: &mut dyn FnMut(ObjectId)) {
        for item in self {
            item.trace(visitor);
        }
    }
}
