//! Stable handles that identify heap objects and symbols.
//!
//! An [`ObjectId`] is an index plus a generation counter plus the id of the realm that owns the
//! object. When a heap slot is freed and reused its generation changes, so a stale handle is
//! detected instead of silently aliasing a different object. The realm id lets a heap reject a
//! handle that was issued by another realm even when the index and generation coincide.
//!
//! Holding an `ObjectId` grants no access by itself: every operation goes through the owning
//! realm, which validates the handle first. Forging an `ObjectId` is therefore harmless.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};

/// Returned when the 64-bit monotonic realm identity counter reaches `u64::MAX`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RealmIdentityExhausted;

impl fmt::Display for RealmIdentityExhausted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "realm identity space exhausted")
    }
}

impl std::error::Error for RealmIdentityExhausted {}

/// Identity of a realm (an independent heap). 64 bits, monotonic, never reused.
///
/// Ids come from a process-wide atomic `u64` counter starting at `1`. Exhaustion at `u64::MAX`
/// is returned explicitly as [`RealmIdentityExhausted`] instead of wrapping around, so two realms
/// (even separated by destruction and recreation) can never share an id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RealmId(u64);

static NEXT_REALM_ID: AtomicU64 = AtomicU64::new(1);

impl RealmId {
    /// Allocates the next monotonic realm id, failing explicitly on counter exhaustion.
    pub fn try_fresh() -> Result<Self, RealmIdentityExhausted> {
        Self::try_fresh_from(&NEXT_REALM_ID)
    }

    /// Allocates from a caller-supplied atomic counter (used directly by exhaustion tests).
    pub fn try_fresh_from(counter: &AtomicU64) -> Result<Self, RealmIdentityExhausted> {
        counter
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |cur| {
                cur.checked_add(1)
            })
            .map(RealmId)
            .map_err(|_| RealmIdentityExhausted)
    }

    /// Allocates the next realm id, panicking only on 64-bit counter exhaustion.
    pub fn fresh() -> Self {
        Self::try_fresh().expect("realm identity space exhausted")
    }

    pub const fn from_raw(raw: u64) -> Self {
        RealmId(raw)
    }

    pub const fn raw(self) -> u64 {
        self.0
    }
}

/// Identity of a heap object. Two values refer to the same object exactly when their
/// `ObjectId`s are equal. 16 bytes, `Copy`.
///
/// The generation is 16 bits. A slot whose generation reaches `u16::MAX` is retired by the heap
/// rather than reused, so a handle can never be revived by generation wrap-around. The 64-bit
/// monotonic realm id prevents cross-realm collisions across >65,536 realm creations and
/// destructions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ObjectId {
    realm: RealmId,
    index: u32,
    generation: u16,
}

impl ObjectId {
    pub const fn new(realm: RealmId, index: u32, generation: u16) -> Self {
        Self {
            index,
            generation,
            realm,
        }
    }

    pub const fn index(self) -> u32 {
        self.index
    }

    pub const fn generation(self) -> u16 {
        self.generation
    }

    pub const fn realm(self) -> RealmId {
        self.realm
    }
}

/// Identity of a `Symbol` value, unique within the realm that created it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SymbolId(pub u32);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn realm_identity_exhaustion_is_explicit_and_never_wraps() {
        let counter = AtomicU64::new(u64::MAX - 1);
        let last = RealmId::try_fresh_from(&counter).expect("u64::MAX - 1 is still valid");
        assert_eq!(last.raw(), u64::MAX - 1);
        let err = RealmId::try_fresh_from(&counter).unwrap_err();
        assert_eq!(err, RealmIdentityExhausted);
        assert_eq!(
            RealmId::try_fresh_from(&counter).unwrap_err(),
            RealmIdentityExhausted,
            "counter stays saturated and never wraps to 0 or 1"
        );
    }
}
