/*---
esid: sec-function-definitions
description: Object and array destructuring parameters with defaults
features: [destructuring-binding, default-parameters]
---*/
function fmt({ name, role = "dev" }) {
  return name + ":" + role;
}
function dot([x1, y1], [x2, y2]) {
  return x1 * x2 + y1 * y2;
}
assert.sameValue(fmt({ name: "Ada" }), "Ada:dev", "object param default");
assert.sameValue(dot([2, 3], [4, 5]), 23, "array param destructuring");
