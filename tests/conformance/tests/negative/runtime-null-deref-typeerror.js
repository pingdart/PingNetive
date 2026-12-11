/*---
esid: sec-requireobjectcoercible
description: Negative runtime test for reading property of null
negative:
  phase: runtime
  type: TypeError
---*/
const x = null;
x.prop;
