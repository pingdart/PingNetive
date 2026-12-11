/*---
esid: sec-arrow-function-definitions
description: Multi-level curried arrow closures and mutable lexical bindings
---*/
const add3 = (a) => (b) => (c) => a + b + c;
assert.sameValue(add3(1)(2)(3), 6, "3-level curried arrow");
function makeCounter(start = 0) {
  let c = start;
  return () => ++c;
}
const c1 = makeCounter(10);
assert.sameValue(c1(), 11, "first increment");
assert.sameValue(c1(), 12, "second increment");
