/*---
esid: sec-assignment-operators
description: Nullish coalescing and logical assignment operators evaluate base once
features: [nullish-coalescing-operator, logical-assignment-operators]
---*/
let n = 0;
const holder = { val: null };
function getHolder() { n++; return holder; }
getHolder().val ??= 10;
getHolder().val ??= 20;
assert.sameValue(holder.val, 10, "??= assigns only when nullish");
assert.sameValue(n, 2, "base evaluated once per assignment");
assert.sameValue(0 ?? 99, 0, "0 is not nullish");
