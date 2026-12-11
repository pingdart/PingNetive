/*---
esid: sec-promise.resolve
description: Asynchronous Promise.resolve and .then microtask execution
flags: [async]
features: [Promise]
---*/
Promise.resolve({ ok: true })
  .then((o) => {
    assert.sameValue(o.ok, true, "resolved object preserved");
    $DONE();
  });
