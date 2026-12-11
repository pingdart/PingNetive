/*---
esid: sec-generator-function-definitions
description: Generator function* (explicitly unsupported feature)
features: [generators]
---*/
function* gen() { yield 1; yield 2; }
assert.sameValue(gen().next().value, 1);
