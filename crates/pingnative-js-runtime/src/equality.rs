//! The four JavaScript equality operations.
//!
//! | Operands                       | `===` | `Object.is` | SameValueZero |
//! |--------------------------------|-------|-------------|---------------|
//! | `NaN`, `NaN`                   | false | true        | true          |
//! | `+0`, `-0`                     | true  | false       | true          |
//! | `1`, `1.0`                     | true  | true        | true          |
//! | distinct equal-content objects | false | false       | false         |
//! | the same object                | true  | true        | true          |
//!
//! `Map`/`Set`/`includes` use SameValueZero; React dependency arrays and state bail-out use
//! `Object.is`. None of them is structural.

use crate::value::{JsValue, PrimitiveHint};
use crate::{handle::ObjectId, number::string_to_number};

/// `===` (IsStrictlyEqual).
pub fn strict_equals(a: &JsValue, b: &JsValue) -> bool {
    use JsValue::*;
    match (a, b) {
        (Undefined, Undefined) | (Null, Null) => true,
        (Bool(x), Bool(y)) => x == y,
        (Number(x), Number(y)) => x == y,
        (String(x), String(y)) => x == y,
        (BigInt(x), BigInt(y)) => x == y,
        (Symbol(x), Symbol(y)) => x == y,
        (Object(x), Object(y)) => x == y,
        _ => false,
    }
}

/// `Object.is` (SameValue).
pub fn same_value(a: &JsValue, b: &JsValue) -> bool {
    match (a, b) {
        (JsValue::Number(x), JsValue::Number(y)) => {
            if x.is_nan() && y.is_nan() {
                true
            } else if *x == 0.0 && *y == 0.0 {
                x.is_sign_negative() == y.is_sign_negative()
            } else {
                x == y
            }
        }
        _ => strict_equals(a, b),
    }
}

/// SameValueZero: like `Object.is`, except `+0` and `-0` are equal.
pub fn same_value_zero(a: &JsValue, b: &JsValue) -> bool {
    match (a, b) {
        (JsValue::Number(x), JsValue::Number(y)) => (x.is_nan() && y.is_nan()) || x == y,
        _ => strict_equals(a, b),
    }
}

/// Supplies `ToPrimitive` for object operands of `==`. The realm implements this once the heap
/// exists; it must return a primitive (never `JsValue::Object`).
pub trait ObjectCoercion {
    type Error;
    fn to_primitive(
        &mut self,
        object: ObjectId,
        hint: PrimitiveHint,
    ) -> Result<JsValue, Self::Error>;
}

fn same_type(a: &JsValue, b: &JsValue) -> bool {
    std::mem::discriminant(a) == std::mem::discriminant(b)
}

/// `==` (IsLooselyEqual) without BigInt, which is unsupported.
pub fn loose_equals<C: ObjectCoercion>(
    ctx: &mut C,
    a: &JsValue,
    b: &JsValue,
) -> Result<bool, C::Error> {
    use JsValue::*;
    match (a, b) {
        (Undefined | Null, Undefined | Null) => Ok(true),
        (Undefined | Null, _) | (_, Undefined | Null) => Ok(false),
        _ if same_type(a, b) => Ok(strict_equals(a, b)),
        (Number(x), String(s)) => Ok(*x == string_to_number(s)),
        (String(s), Number(y)) => Ok(string_to_number(s) == *y),
        (BigInt(x), Number(y)) | (Number(y), BigInt(x)) => Ok(y.is_finite()
            && y.fract() == 0.0
            && *y >= (i128::MIN as f64)
            && *y <= (i128::MAX as f64)
            && (*y as i128) == x.get()),
        (BigInt(x), String(s)) | (String(s), BigInt(x)) => {
            Ok(s.trim().to_string_lossy().parse::<i128>().ok() == Some(x.get()))
        }
        (Bool(x), _) => loose_equals(ctx, &Number(if *x { 1.0 } else { 0.0 }), b),
        (_, Bool(y)) => loose_equals(ctx, a, &Number(if *y { 1.0 } else { 0.0 })),
        (Object(o), Number(_) | String(_) | Symbol(_) | BigInt(_)) => {
            let p = ctx.to_primitive(*o, PrimitiveHint::Default)?;
            debug_assert!(!p.is_object(), "ToPrimitive must return a primitive");
            if p.is_object() {
                return Ok(false);
            }
            loose_equals(ctx, &p, b)
        }
        (Number(_) | String(_) | Symbol(_) | BigInt(_), Object(o)) => {
            let p = ctx.to_primitive(*o, PrimitiveHint::Default)?;
            debug_assert!(!p.is_object(), "ToPrimitive must return a primitive");
            if p.is_object() {
                return Ok(false);
            }
            loose_equals(ctx, a, &p)
        }
        _ => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handle::{RealmId, SymbolId};

    fn n(x: f64) -> JsValue {
        JsValue::Number(x)
    }
    fn s(x: &str) -> JsValue {
        JsValue::string(x)
    }
    fn obj(i: u32) -> JsValue {
        JsValue::Object(ObjectId::new(RealmId::from_raw(0), i, 0))
    }

    /// Coercion stub: object 100 is `"1"`, object 101 is `1`, everything else is `"[object]"`.
    struct Stub;
    impl ObjectCoercion for Stub {
        type Error = ();
        fn to_primitive(&mut self, o: ObjectId, _: PrimitiveHint) -> Result<JsValue, ()> {
            Ok(match o.index() {
                100 => JsValue::string("1"),
                101 => JsValue::Number(1.0),
                _ => JsValue::string("[object]"),
            })
        }
    }

    #[test]
    fn the_three_non_coercing_equalities_match_the_specification_table() {
        let nan = n(f64::NAN);
        assert!(!strict_equals(&nan, &nan));
        assert!(same_value(&nan, &nan));
        assert!(same_value_zero(&nan, &nan));

        let (pz, nz) = (n(0.0), n(-0.0));
        assert!(strict_equals(&pz, &nz));
        assert!(!same_value(&pz, &nz));
        assert!(same_value_zero(&pz, &nz));

        assert!(strict_equals(&n(1.0), &n(1.0)));
        assert!(same_value(&n(1.0), &n(1.0)) && same_value_zero(&n(1.0), &n(1.0)));

        let (a, b) = (obj(1), obj(2));
        assert!(!strict_equals(&a, &b) && !same_value(&a, &b) && !same_value_zero(&a, &b));
        assert!(strict_equals(&a, &a.clone()) && same_value(&a, &a.clone()));
    }

    #[test]
    fn a_stale_generation_is_a_different_object() {
        let realm = RealmId::from_raw(0);
        let live = JsValue::Object(ObjectId::new(realm, 7, 1));
        let reused = JsValue::Object(ObjectId::new(realm, 7, 2));
        assert!(!strict_equals(&live, &reused));
    }

    #[test]
    fn the_same_index_in_another_realm_is_a_different_object() {
        let a = JsValue::Object(ObjectId::new(RealmId::from_raw(1), 7, 1));
        let b = JsValue::Object(ObjectId::new(RealmId::from_raw(2), 7, 1));
        assert!(!strict_equals(&a, &b));
    }

    #[test]
    fn undefined_and_null_are_not_strictly_equal_but_loosely_equal() {
        assert!(!strict_equals(&JsValue::Undefined, &JsValue::Null));
        assert!(loose_equals(&mut Stub, &JsValue::Undefined, &JsValue::Null).unwrap());
        assert!(!loose_equals(&mut Stub, &JsValue::Null, &n(0.0)).unwrap());
        assert!(!loose_equals(&mut Stub, &JsValue::Undefined, &obj(1)).unwrap());
    }

    #[test]
    fn strict_equality_never_converts_types() {
        assert!(!strict_equals(&n(1.0), &s("1")));
        assert!(!strict_equals(&JsValue::Bool(true), &n(1.0)));
        assert!(!strict_equals(&s("a"), &JsValue::Symbol(SymbolId(0))));
        assert!(strict_equals(&s("é"), &s("é")));
    }

    #[test]
    fn loose_equality_coerces_per_the_specification() {
        let mut c = Stub;
        assert!(loose_equals(&mut c, &n(1.0), &s("1")).unwrap());
        assert!(loose_equals(&mut c, &s(" 1 "), &n(1.0)).unwrap());
        assert!(loose_equals(&mut c, &n(0.0), &s("")).unwrap());
        assert!(!loose_equals(&mut c, &n(f64::NAN), &n(f64::NAN)).unwrap());
        assert!(loose_equals(&mut c, &JsValue::Bool(true), &n(1.0)).unwrap());
        assert!(loose_equals(&mut c, &JsValue::Bool(true), &s("1")).unwrap());
        assert!(!loose_equals(&mut c, &JsValue::Bool(false), &JsValue::Null).unwrap());
        assert!(!loose_equals(&mut c, &s("a"), &s("b")).unwrap());
        assert!(
            loose_equals(&mut c, &obj(100), &n(1.0)).unwrap(),
            "object -> \"1\" == 1"
        );
        assert!(
            loose_equals(&mut c, &s("1"), &obj(101)).unwrap(),
            "\"1\" == object -> 1"
        );
        assert!(loose_equals(&mut c, &JsValue::Bool(true), &obj(101)).unwrap());
        assert!(
            !loose_equals(&mut c, &obj(1), &obj(2)).unwrap(),
            "objects compare by identity"
        );
        assert!(loose_equals(&mut c, &obj(1), &obj(1)).unwrap());
        assert!(!loose_equals(&mut c, &JsValue::Symbol(SymbolId(0)), &s("a")).unwrap());
    }
}
