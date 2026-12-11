/*---
esid: sec-switch-statement
description: Switch strict equality and fallthrough semantics
---*/
function run(v) {
  let out = "";
  switch (v) {
    case 1:
      out += "A";
    case 2:
      out += "B";
      break;
    default:
      out += "D";
  }
  return out;
}
assert.sameValue(run(1), "AB", "fallthrough");
assert.sameValue(run("1"), "D", "strict equality");
