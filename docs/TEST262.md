# TC39 Test262 Integration

PingNative includes an opt-in Test262 harness at
[`scripts/test262/run.mjs`](../scripts/test262/run.mjs). It converts a
conservative subset of Test262 into the same differential-corpus format used by
the production AOT pipeline, then executes every case twice:

1. Node.js executes the test source as the reference.
2. The generated native binary executes the same source through the heap-mode
   AOT compiler.

A case is reported as `PASS` only when Node.js and the native binary agree and
the native binary exits successfully. Compilation failures, runtime throws, and
output mismatches are reported as failures — they are never skipped silently.

## Pinned revision

The harness pins Test262 at:

```
977f7a26fbec6d09b7cf2eb9181fb1eae0fa02a6
```

The checkout is downloaded into a temporary cache on first use. It is not
vendored in this repository. Override the location with `TEST262_DIR` or
`--dir`, and the revision with `--rev`.

## Usage

```sh
# Build the CLI first.
cargo build -p pingnative-cli

# Run up to 25 tests that need no optional Test262 features.
node scripts/test262/run.mjs --limit 25

# Filter by path and write a JSON report.
node scripts/test262/run.mjs --filter language/statements/let --limit 10 \
  --report target/test262-report.json

# Allow a specific feature set.
node scripts/test262/run.mjs --features Array.prototype.push,Symbol --limit 20

# List the selected tests without running them.
node scripts/test262/run.mjs --limit 10 --list
```

`--platform` defaults to the current host name understood by the differential
harness (`macos` on Apple silicon). Cross-platform execution is only claimed for
a host on which the suite was actually run; other platforms remain
`UNVERIFIED_ON_HOST`.

## Selection rules

The harness deliberately skips tests that depend on mechanisms the current AOT
pipeline does not implement, rather than turning them into false passes:

- negative/parse-error tests (`negative:` frontmatter);
- async tests (`async: true`, `flags: [async]`, `$DONE`);
- module tests (`flags: [module]`);
- strict-only and raw tests;
- non-deterministic tests;
- tests with optional `features` unless every feature is listed with
  `--features`;
- tests using `$DONOTEVALUATE`.

`assert.js` and `sta.js` are always prepended, together with any `includes`
requested by the test metadata.

## Scope and honesty

This harness is a conformance *measurement* tool, not a claim of full ECMAScript
conformance. The current compiler supports a subset of the language and the
runtime exposes a subset of the standard library. The harness therefore reports
the genuine pass/fail counts for the selected subset and records the number of
skipped tests and the reason for each skip in its JSON report.

See [`COMPATIBILITY.md`](../COMPATIBILITY.md) for the current measured result
and the list of unverified platforms.
