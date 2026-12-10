//! The JavaScript value model.

use crate::handle::{ObjectId, SymbolId};
use crate::number::{number_to_string, string_to_number};
use crate::string::JsString;

/// A JavaScript value.
///
/// `JsValue` deliberately does **not** implement `PartialEq`. JavaScript has four different
/// equality operations (`===`, `==`, `Object.is`, SameValueZero) and none of them is structural;
/// callers must pick one from [`crate::equality`]. Leaving `PartialEq` out turns every accidental
/// structural comparison into a compile error.
///
/// There is no BigInt variant: BigInt is unsupported until implemented, and the compiler must
/// reject it with a diagnostic rather than approximate it.
/// Compact 8-byte-aligned 128-bit signed integer for `JsValue::BigInt`,
/// keeping `size_of::<JsValue>() == 24`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct JsBigInt([u64; 2]);

impl JsBigInt {
    pub const fn from_i128(v: i128) -> Self {
        Self([v as u64, (v >> 64) as u64])
    }

    pub const fn get(self) -> i128 {
        (((self.0[1] as u128) << 64) | (self.0[0] as u128)) as i128
    }
}

impl std::fmt::Display for JsBigInt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.get())
    }
}

/// Every JavaScript value that generated native code can hold.
///
/// The size is tested to remain compact (24 bytes on 64-bit targets, forced by `ObjectId`). Any
/// representation change that blows this up should be caught immediately.
///
/// Note on unsupported features: this enum represents the language values. Operations that are
/// not yet supported (such as `Proxy` or `ToPrimitive` on objects with custom hooks) must
/// reject it with a diagnostic rather than approximate it.
#[derive(Clone, Debug)]
pub enum JsValue {
    Undefined,
    Null,
    Bool(bool),
    /// The single JavaScript numeric type: an IEEE-754 double.
    Number(f64),
    String(JsString),
    BigInt(JsBigInt),
    Symbol(SymbolId),
    /// Any object: ordinary objects, arrays, functions, collections, host objects.
    Object(ObjectId),
}

/// The `hint` passed to `ToPrimitive`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrimitiveHint {
    Default,
    Number,
    String,
}

/// Why a primitive conversion could not be completed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConversionError {
    /// `ToNumber`/`ToString` of a Symbol throws a `TypeError`.
    SymbolConversion,
    /// Implicit `ToNumber` of a BigInt throws a `TypeError`.
    BigIntToNumber,
    /// The operand is an object; the caller must run `ToPrimitive` through the heap first.
    ObjectRequiresToPrimitive,
}

impl JsValue {
    pub fn string(text: &str) -> JsValue {
        JsValue::String(JsString::new(text))
    }

    pub fn is_nullish(&self) -> bool {
        matches!(self, JsValue::Undefined | JsValue::Null)
    }

    pub fn is_object(&self) -> bool {
        matches!(self, JsValue::Object(_))
    }

    /// `typeof` for primitives. Objects return `None`: whether an object is `"function"` or
    /// `"object"` depends on the heap.
    pub fn type_of_primitive(&self) -> Option<&'static str> {
        Some(match self {
            JsValue::Undefined => "undefined",
            JsValue::Null => "object",
            JsValue::Bool(_) => "boolean",
            JsValue::Number(_) => "number",
            JsValue::String(_) => "string",
            JsValue::BigInt(_) => "bigint",
            JsValue::Symbol(_) => "symbol",
            JsValue::Object(_) => return None,
        })
    }

    /// `ToBoolean`. Every object is truthy.
    pub fn to_boolean(&self) -> bool {
        match self {
            JsValue::Undefined | JsValue::Null => false,
            JsValue::Bool(b) => *b,
            JsValue::Number(n) => !(n.is_nan() || *n == 0.0),
            JsValue::String(s) => !s.is_empty(),
            JsValue::BigInt(n) => n.get() != 0,
            JsValue::Symbol(_) | JsValue::Object(_) => true,
        }
    }

    /// `ToNumber` for primitive operands.
    pub fn to_number_primitive(&self) -> Result<f64, ConversionError> {
        match self {
            JsValue::Undefined => Ok(f64::NAN),
            JsValue::Null => Ok(0.0),
            JsValue::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
            JsValue::Number(n) => Ok(*n),
            JsValue::String(s) => Ok(string_to_number(s)),
            JsValue::BigInt(_) => Err(ConversionError::BigIntToNumber),
            JsValue::Symbol(_) => Err(ConversionError::SymbolConversion),
            JsValue::Object(_) => Err(ConversionError::ObjectRequiresToPrimitive),
        }
    }

    /// `ToString` for primitive operands.
    pub fn to_string_primitive(&self) -> Result<JsString, ConversionError> {
        match self {
            JsValue::Undefined => Ok(JsString::new("undefined")),
            JsValue::Null => Ok(JsString::new("null")),
            JsValue::Bool(b) => Ok(JsString::new(if *b { "true" } else { "false" })),
            JsValue::Number(n) => Ok(JsString::new(&number_to_string(*n))),
            JsValue::String(s) => Ok(s.clone()),
            JsValue::BigInt(n) => Ok(JsString::new(&n.to_string())),
            JsValue::Symbol(_) => Err(ConversionError::SymbolConversion),
            JsValue::Object(_) => Err(ConversionError::ObjectRequiresToPrimitive),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handle::RealmId;

    fn oid(index: u32) -> ObjectId {
        ObjectId::new(RealmId::from_raw(0), index, 0)
    }

    #[test]
    fn undefined_and_null_are_distinct_values() {
        assert!(JsValue::Undefined.is_nullish() && JsValue::Null.is_nullish());
        assert_eq!(JsValue::Undefined.type_of_primitive(), Some("undefined"));
        assert_eq!(JsValue::Null.type_of_primitive(), Some("object"));
        assert_eq!(JsValue::Object(oid(0)).type_of_primitive(), None);
    }

    #[test]
    fn to_boolean_follows_the_truthiness_table() {
        assert!(!JsValue::Number(0.0).to_boolean());
        assert!(!JsValue::Number(-0.0).to_boolean());
        assert!(!JsValue::Number(f64::NAN).to_boolean());
        assert!(JsValue::Number(f64::INFINITY).to_boolean());
        assert!(!JsValue::string("").to_boolean());
        assert!(JsValue::string("0").to_boolean());
        assert!(JsValue::Object(oid(1)).to_boolean());
        assert!(!JsValue::Undefined.to_boolean() && !JsValue::Null.to_boolean());
    }

    #[test]
    fn primitive_conversions_report_symbols_and_objects_explicitly() {
        assert!(JsValue::Undefined.to_number_primitive().unwrap().is_nan());
        assert_eq!(JsValue::Null.to_number_primitive(), Ok(0.0));
        assert_eq!(JsValue::Bool(true).to_number_primitive(), Ok(1.0));
        assert_eq!(JsValue::string(" 7 ").to_number_primitive(), Ok(7.0));
        assert_eq!(
            JsValue::Symbol(SymbolId(1)).to_number_primitive(),
            Err(ConversionError::SymbolConversion)
        );
        assert_eq!(
            JsValue::Object(oid(0)).to_string_primitive().unwrap_err(),
            ConversionError::ObjectRequiresToPrimitive
        );
        assert_eq!(
            JsValue::Number(1e21)
                .to_string_primitive()
                .unwrap()
                .to_string_lossy(),
            "1e+21"
        );
        assert_eq!(
            JsValue::Undefined
                .to_string_primitive()
                .unwrap()
                .to_string_lossy(),
            "undefined"
        );
    }

    #[test]
    fn value_is_compact_and_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<JsValue>();
        assert_send_sync::<ObjectId>();
        assert_eq!(std::mem::size_of::<JsValue>(), 24);
        assert_eq!(std::mem::size_of::<ObjectId>(), 16);
    }
}
