/*---
esid: sec-ecmascript-language-types-bigint-type
description: Arbitrary-precision BigInt arithmetic and comparison beyond 128-bit
features: [BigInt]
---*/
const big = 2n ** 200n;
assert.sameValue(typeof big, "bigint", "typeof bigint");
assert.sameValue(String(big + 1n) !== String(big), true, "BigInt addition");
assert.sameValue(10n === 10, false, "strict equality with Number");
assert.sameValue(10n == 10, true, "abstract equality with Number");
