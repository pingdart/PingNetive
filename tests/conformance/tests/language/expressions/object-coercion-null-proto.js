/*---
esid: sec-ordinarytoprimitive
description: Object.create(null) throws TypeError during primitive coercion
---*/
const bare = Object.create(null);
assert.throws(TypeError, () => Number(bare), "Number(Object.create(null))");
assert.throws(TypeError, () => String(bare), "String(Object.create(null))");
