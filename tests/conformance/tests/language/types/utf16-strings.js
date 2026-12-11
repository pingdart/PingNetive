/*---
esid: sec-ecmascript-language-types-string-type
description: UTF-16 code unit length vs code point iteration
---*/
const s = "A😀B";
assert.sameValue(s.length, 4, "UTF-16 code unit length");
assert.sameValue(s.codePointAt(1), 128512, "surrogate pair codePointAt");
let count = 0;
for (const ch of s) {
  count++;
}
assert.sameValue(count, 3, "for-of iterates code points");
