/*---
esid: sec-toprimitive
description: Symbol.toPrimitive, valueOf, and toString coercion order
features: [Symbol.toPrimitive]
---*/
const log = [];
const obj = {
  [Symbol.toPrimitive](hint) {
    log.push(hint);
    return hint === "number" ? 42 : "ok";
  },
  valueOf() {
    log.push("valueOf");
    return 99;
  }
};
assert.sameValue(+obj, 42, "unary plus uses number hint");
assert.sameValue(String(obj), "ok", "String() uses string hint");
assert.sameValue(log.join(","), "number,string", "Symbol.toPrimitive precedes valueOf");
