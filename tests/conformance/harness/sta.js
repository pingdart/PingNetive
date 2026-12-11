function Test262Error(message) {
  this.name = "Test262Error";
  this.message = message || "";
}
Test262Error.prototype = {};
Test262Error.prototype.toString = function () {
  return "Test262Error: " + this.message;
};
function $DONE(err) {
  if (err) {
    console.log("TEST262_ASYNC_FAIL:" + String(err));
  } else {
    console.log("TEST262_ASYNC_PASS");
  }
}
