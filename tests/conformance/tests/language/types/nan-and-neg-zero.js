/*---
esid: sec-ecmascript-language-types-number-type
description: NaN and signed zero SameValue and strict equality semantics
flags: [onlyStrict]
---*/
assert.sameValue(NaN === NaN, false, "NaN strict inequality");
assert.sameValue(Object.is(NaN, NaN), true, "Object.is NaN");
assert.sameValue(0 === -0, true, "+0 === -0");
assert.sameValue(Object.is(+0, -0), false, "Object.is +0 -0");
assert.sameValue(1 / -0, -Infinity, "1 / -0");
