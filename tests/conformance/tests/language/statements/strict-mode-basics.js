/*---
esid: sec-strict-mode-code
description: Strict mode execution preserves lexical scope and object semantics
flags: [onlyStrict]
---*/
let x = 10;
{
  let x = 20;
  assert.sameValue(x, 20, "inner block let");
}
assert.sameValue(x, 10, "outer let preserved");
