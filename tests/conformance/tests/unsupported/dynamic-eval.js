/*---
esid: sec-eval-x
description: Dynamic eval() (explicitly unsupported feature)
features: [eval]
---*/
assert.sameValue(eval("1 + 2"), 3);
