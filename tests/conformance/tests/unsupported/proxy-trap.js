/*---
esid: sec-proxy-object-internal-methods-and-internal-slots
description: Proxy get trap (explicitly unsupported feature)
features: [Proxy]
---*/
const p = new Proxy({ a: 1 }, { get: () => 42 });
assert.sameValue(p.a, 42);
