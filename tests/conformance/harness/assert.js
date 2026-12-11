function assert(mustBeTrue, message) {
  if (mustBeTrue === true) {
    return;
  }
  throw new Test262Error(message || "Expected true, got " + String(mustBeTrue));
}
assert.sameValue = function (actual, expected, message) {
  if (Object.is(actual, expected)) {
    return;
  }
  throw new Test262Error(
    (message ? message + " " : "") +
      "Expected SameValue(" +
      String(actual) +
      ", " +
      String(expected) +
      ")"
  );
};
assert.notSameValue = function (actual, unexpected, message) {
  if (!Object.is(actual, unexpected)) {
    return;
  }
  throw new Test262Error(
    (message ? message + " " : "") +
      "Expected not SameValue(" +
      String(actual) +
      ", " +
      String(unexpected) +
      ")"
  );
};
assert.throws = function (expectedErrorConstructor, fn, message) {
  let threw = false;
  try {
    fn();
  } catch (e) {
    threw = true;
    if (
      expectedErrorConstructor &&
      expectedErrorConstructor.name &&
      e &&
      e.name !== expectedErrorConstructor.name
    ) {
      throw new Test262Error(
        (message ? message + " " : "") +
          "Expected " +
          expectedErrorConstructor.name +
          ", got " +
          String(e.name)
      );
    }
  }
  if (!threw) {
    throw new Test262Error(
      (message ? message + " " : "") + "Expected function to throw"
    );
  }
};
