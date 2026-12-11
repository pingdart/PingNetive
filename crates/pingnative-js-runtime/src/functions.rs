//! Function objects, closure scopes and native calls.
//!
//! A function object stores only *which compiled body to run* ([`CodeId`]) and *which scope it
//! closed over*. Bodies are static native Rust code in the generated crate and are invoked
//! through a registered [`NativeDispatch`] function pointer; the realm never interprets source.
//! Function identity is the object's [`ObjectId`], so aliases are equal and two functions created
//! from the same code are not.
//!
//! Closures share captured bindings by reference because they share the same heap `Scope` object.

use crate::error::{codes, Abrupt, ErrorKind, JsResult};
use crate::handle::ObjectId;
use crate::object::{CodeId, FunctionData, FunctionKind, HeapObject, ObjectKind, ScopeData};
use crate::property::{PropKey, PropertyDescriptor};
use crate::realm::{NativeDispatch, Realm};
use crate::string::JsString;
use crate::value::JsValue;

/// Describes a function to create.
#[derive(Clone, Debug)]
pub struct FunctionSpec {
    pub code: CodeId,
    pub env: Option<ObjectId>,
    pub name: JsString,
    /// The `length` property (number of declared parameters).
    pub length: u32,
    pub kind: FunctionKind,
}

/// What a native function body receives.
pub struct CallContext<'a> {
    /// The function object being called (for reading its properties).
    pub function: ObjectId,
    pub code: CodeId,
    /// The closure scope the function captured.
    pub env: Option<ObjectId>,
    pub this: &'a JsValue,
    pub args: &'a [JsValue],
}

impl Realm {
    /// Creates a function object with `length` and `name` own properties (non-writable,
    /// non-enumerable, configurable, in that order).
    ///
    /// Not yet provided: an automatic `prototype` object for non-arrow functions, which arrives
    /// with `new`/class support.
    pub fn new_function(&mut self, spec: FunctionSpec) -> JsResult<ObjectId> {
        if let Some(env) = spec.env {
            self.scope_data(env)?;
        }
        let proto = Some(self.intrinsics.function_prototype);
        let id = self.alloc(HeapObject::new(
            proto,
            ObjectKind::Function(FunctionData {
                code: spec.code,
                env: spec.env,
                kind: spec.kind,
            }),
        ))?;
        let mark = self.roots.push_frame_mark();
        self.roots.push_frame_value(JsValue::Object(id));
        let res = (|| {
            for (key, value) in [
                ("length", JsValue::Number(f64::from(spec.length))),
                ("name", JsValue::String(spec.name)),
            ] {
                self.define_own_property(
                    id,
                    PropKey::named(key),
                    PropertyDescriptor {
                        value: Some(value),
                        writable: Some(false),
                        enumerable: Some(false),
                        configurable: Some(true),
                        ..Default::default()
                    },
                )?;
            }
            Ok(id)
        })();
        self.roots.pop_frame_mark(mark);
        res
    }

    pub fn is_callable(&self, value: &JsValue) -> JsResult<bool> {
        match value {
            JsValue::Object(id) => Ok(self.heap.get(*id)?.is_callable()),
            _ => Ok(false),
        }
    }

    /// The native half of a function object.
    pub fn function_data(&self, id: ObjectId) -> JsResult<&FunctionData> {
        match &self.heap.get(id)?.kind {
            ObjectKind::Function(f) => Ok(f),
            _ => Err(Abrupt::unsupported(
                "function operation on a non-function object",
            )),
        }
    }

    /// Registers the function that runs native bodies. Generated code installs it once.
    pub fn set_dispatcher(&mut self, dispatcher: NativeDispatch) {
        self.dispatcher = Some(dispatcher);
    }

    /// Calls a function. Throws `TypeError` for a non-callable value and `RangeError`
    /// (`PING-E1315`) when the call depth limit is exceeded; reports `Unsupported` when no
    /// dispatcher has been registered.
    pub fn call(&mut self, callee: &JsValue, this: JsValue, args: &[JsValue]) -> JsResult<JsValue> {
        if let JsValue::Object(pid) = callee {
            if let Some((target, handler)) = self.proxy_parts(*pid)? {
                let trap = self.get(handler, &crate::property::PropKey::named("apply"))?;
                if !matches!(trap, JsValue::Undefined | JsValue::Null) {
                    let arg_arr = self.new_array_from(args.to_vec())?;
                    return self.call(
                        &trap,
                        JsValue::Object(handler),
                        &[JsValue::Object(target), this, JsValue::Object(arg_arr)],
                    );
                }
                return self.call(&JsValue::Object(target), this, args);
            }
        }
        let function = match callee {
            JsValue::Object(id) if self.heap.get(*id)?.is_callable() => *id,
            _ => return Err(self.throw_type_error("value is not a function")),
        };
        let (code, env) = {
            let data = self.function_data(function)?;
            (data.code, data.env)
        };
        if self.call_depth >= self.max_call_depth {
            return Err(self.throw_with_code(
                ErrorKind::RangeError,
                "Maximum call stack size exceeded",
                codes::CALL_DEPTH,
            ));
        }
        let Some(dispatch) = self.dispatcher else {
            return Err(Abrupt::unsupported(
                "calling a function before a native dispatcher is registered",
            ));
        };
        let mark = self.roots.push_frame_mark();
        self.roots.push_frame_value(JsValue::Object(function));
        self.roots.push_frame_value(this.clone());
        for a in args {
            self.roots.push_frame_value(a.clone());
        }
        self.call_depth += 1;
        let result = dispatch(
            self,
            &CallContext {
                function,
                code,
                env,
                this: &this,
                args,
            },
        );
        self.call_depth -= 1;
        self.roots.pop_frame_mark(mark);
        result
    }

    /// Current nesting of native calls.
    pub fn call_depth(&self) -> u32 {
        self.call_depth
    }

    // ---- closure scopes --------------------------------------------------------------------

    /// Creates a scope with `slots` uninitialized bindings whose enclosing scope is `parent`.
    pub fn new_scope(&mut self, parent: Option<ObjectId>, slots: usize) -> JsResult<ObjectId> {
        if let Some(p) = parent {
            self.scope_data(p)?;
        }
        self.alloc(HeapObject::new(
            None,
            ObjectKind::Scope(ScopeData {
                parent,
                slots: vec![None; slots],
            }),
        ))
    }

    fn scope_data(&self, id: ObjectId) -> JsResult<&ScopeData> {
        match &self.heap.get(id)?.kind {
            ObjectKind::Scope(s) => Ok(s),
            _ => Err(Abrupt::unsupported("scope operation on a non-scope object")),
        }
    }

    fn scope_at(&self, scope: ObjectId, depth: usize) -> JsResult<ObjectId> {
        let mut current = scope;
        for _ in 0..depth {
            current = self
                .scope_data(current)?
                .parent
                .ok_or_else(|| Abrupt::unsupported("scope depth exceeds the scope chain"))?;
        }
        Ok(current)
    }

    fn slot_mut(&mut self, scope: ObjectId, slot: usize) -> JsResult<&mut Option<JsValue>> {
        match &mut self.heap.get_mut(scope)?.kind {
            ObjectKind::Scope(s) => s
                .slots
                .get_mut(slot)
                .ok_or_else(|| Abrupt::unsupported("scope slot index out of range")),
            _ => Err(Abrupt::unsupported("scope operation on a non-scope object")),
        }
    }

    /// Initializes a binding (ends its temporal dead zone).
    pub fn scope_initialize(
        &mut self,
        scope: ObjectId,
        slot: usize,
        value: JsValue,
    ) -> JsResult<()> {
        *self.slot_mut(scope, slot)? = Some(value);
        Ok(())
    }

    /// Reads a binding `depth` scopes up. Reading an uninitialized binding throws
    /// `ReferenceError`.
    pub fn scope_get(&mut self, scope: ObjectId, depth: usize, slot: usize) -> JsResult<JsValue> {
        let target = self.scope_at(scope, depth)?;
        match self.slot_mut(target, slot)?.clone() {
            Some(v) => Ok(v),
            None => Err(self.throw_error(
                ErrorKind::ReferenceError,
                "Cannot access binding before initialization",
            )),
        }
    }

    /// Writes a binding `depth` scopes up. Writing an uninitialized binding throws
    /// `ReferenceError`.
    pub fn scope_set(
        &mut self,
        scope: ObjectId,
        depth: usize,
        slot: usize,
        value: JsValue,
    ) -> JsResult<()> {
        let target = self.scope_at(scope, depth)?;
        if self.slot_mut(target, slot)?.is_none() {
            return Err(self.throw_error(
                ErrorKind::ReferenceError,
                "Cannot access binding before initialization",
            ));
        }
        *self.slot_mut(target, slot)? = Some(value);
        Ok(())
    }
}
