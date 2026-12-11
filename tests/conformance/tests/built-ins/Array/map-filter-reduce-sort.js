/*---
esid: sec-array.prototype.map
description: Array higher-order methods and numeric sort comparator
---*/
const arr = [5, 2, 8, 1, 10];
const res = arr.filter((x) => x > 2).map((x) => x * 2).sort((a, b) => a - b);
assert.sameValue(JSON.stringify(res), "[10,16,20]", "chained filter/map/sort");
assert.sameValue(arr.reduce((a, b) => a + b, 0), 26, "reduce sum");
