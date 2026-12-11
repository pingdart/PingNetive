/*---
esid: sec-set-objects
description: Set SameValueZero deduplication
features: [Set]
---*/
const s = new Set([NaN, NaN, +0, -0, 1, 1]);
assert.sameValue(s.size, 3, "Set deduplicates NaN and signed zero");
assert.sameValue(s.has(NaN), true, "has(NaN)");
