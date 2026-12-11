/*---
esid: sec-optional-chains
description: Optional chaining short-circuiting, receiver binding, and grouped boundaries
features: [optional-chaining]
---*/
let calls = 0;
const nil = null;
assert.sameValue(nil?.[++calls], undefined, "short-circuit bracket");
assert.sameValue(nil?.(++calls), undefined, "short-circuit call");
assert.sameValue(calls, 0, "no side effects on short-circuit");
const box = { v: 7, getV() { return this.v; } };
assert.sameValue(box.getV?.(), 7, "preserves receiver this");
assert.throws(TypeError, () => (nil?.a).b, "grouped boundary throws");
