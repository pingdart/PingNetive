/*---
esid: sec-non-strict-mode
description: Non-strict mode execution handles var redeclaration and function scope
flags: [noStrict]
---*/
var a = 1;
var a = 2;
assert.sameValue(a, 2, "var redeclaration allowed in non-strict");
