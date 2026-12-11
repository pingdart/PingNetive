/*---
esid: sec-json.stringify
description: JSON.stringify throws TypeError on BigInt values
features: [BigInt]
---*/
assert.throws(TypeError, () => JSON.stringify({ x: 1n }), "BigInt throws TypeError");
