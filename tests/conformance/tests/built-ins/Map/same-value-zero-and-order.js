/*---
esid: sec-map-objects
description: Map SameValueZero key matching, object identity keys, and insertion order
features: [Map]
---*/
const m = new Map();
const k1 = { id: 1 };
const k2 = { id: 1 };
m.set(NaN, "nan");
m.set(-0, "zero");
m.set(k1, "first");
m.set(k2, "second");
assert.sameValue(m.get(NaN), "nan", "NaN key");
assert.sameValue(m.get(+0), "zero", "-0/+0 SameValueZero");
assert.sameValue(m.get(k1), "first", "object identity k1");
assert.sameValue(m.get(k2), "second", "object identity k2");
assert.sameValue(m.size, 4, "map size");
