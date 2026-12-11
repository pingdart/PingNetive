/*---
esid: sec-class-definitions
description: Class field initializers, methods, inheritance, and instanceof
features: [class, class-fields-public]
---*/
class Base {
  n = 1;
  inc() { this.n += 1; return this.n; }
}
class Sub extends Base {
  inc() { return super.inc() * 10; }
}
const s = new Sub();
assert.sameValue(s instanceof Base, true, "instanceof Base");
assert.sameValue(s.inc(), 20, "super.inc() + field init");
