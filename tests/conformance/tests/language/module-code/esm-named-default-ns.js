/*---
esid: sec-modules
description: ES module named, default, alias, and namespace imports
flags: [module]
---*/
import defFn, { add as sum, PI } from "./_helper.mjs";
import * as ns from "./_helper.mjs";
assert.sameValue(defFn(2), 4, "default import");
assert.sameValue(sum(3, 4), 7, "aliased named import");
assert.sameValue(PI, 3, "named constant");
assert.sameValue(ns.add(1, 2), 3, "namespace import call");
