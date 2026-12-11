/*---
esid: sec-symbol-objects
description: Symbol uniqueness and Symbol.for global registry
features: [Symbol]
---*/
const a = Symbol("ping");
const b = Symbol("ping");
assert.sameValue(a === b, false, "distinct symbols");
assert.sameValue(Symbol.for("k") === Symbol.for("k"), true, "global registry");
assert.sameValue(Symbol.keyFor(Symbol.for("k")), "k", "keyFor");
