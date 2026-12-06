import test from "node:test";
import assert from "node:assert/strict";
import {
  os,
  stor,
  storage,
  defineConfig,
  native,
  NativeApiError,
} from "../dist/index.js";

test("defineConfig returns valid PingNativeConfig untouched", () => {
  const cfg = defineConfig({
    appName: "CRM Demo",
    packageName: "dev.pingnative.crm",
    targets: ["web", "desktop", "android", "ios"],
    native: {
      renderer: "skia",
      permissions: ["camera", "notifications"],
    },
  });
  assert.equal(cfg.appName, "CRM Demo");
  assert.equal(cfg.packageName, "dev.pingnative.crm");
  assert.deepEqual(cfg.targets, ["web", "desktop", "android", "ios"]);
});

test("os reports consistent Node/server runtime flags", () => {
  assert.equal(typeof os.platform, "string");
  assert.equal(os.isSSR, true);
  assert.equal(os.isServer, true);
  assert.equal(os.isNative, false);
});

test("stor persists primitives, JSON objects, has, keys, and remove in memory fallback", () => {
  stor.clear();
  stor.set("token", "tok_123");
  stor.set("count", 42);
  stor.set("active", true);
  stor.set("profile", { name: "Ravindra", roles: ["admin"] });

  assert.equal(stor.get("token"), "tok_123");
  assert.equal(stor.getNumber("count", 0), 42);
  assert.equal(stor.getBool("active", false), true);
  assert.deepEqual(stor.getJson("profile", {}), {
    name: "Ravindra",
    roles: ["admin"],
  });
  assert.equal(storage.has("token"), true);
  assert.ok(stor.keys().includes("token"));

  stor.remove("token");
  assert.equal(stor.has("token"), false);
  stor.clear();
  assert.equal(stor.keys().length, 0);
});

test("native.secureStorage fails closed without bridge and never falls back to plaintext", async () => {
  const avail = await native.secureStorage.isAvailable();
  assert.equal(avail, false);

  const caps = await native.secureStorage.getCapabilities("set");
  assert.equal(caps.implemented, false);
  assert.equal(caps.available, false);
  assert.equal(caps.support, "unavailable");

  await assert.rejects(
    () => native.secureStorage.set("auth_token", "secret"),
    (err) => err instanceof NativeApiError && err.code === "UNAVAILABLE",
  );
  await assert.rejects(
    () => native.secureStorage.get("auth_token"),
    (err) => err instanceof NativeApiError && err.code === "UNAVAILABLE",
  );
});

test("native modules expose accurate capabilities and bridge invocation", async () => {
  const bleCaps = await native.bluetoothLE.getCapabilities("scan");
  assert.equal(bleCaps.module, "bluetoothLE");
  assert.equal(bleCaps.available, false);

  const fsAvail = await native.filesystem.isAvailable();
  assert.equal(fsAvail, true);
  await native.filesystem.writeFile("note.txt", "hello");
  assert.equal(await native.filesystem.exists("note.txt"), true);
  assert.equal(await native.filesystem.readFile("note.txt"), "hello");
  await native.filesystem.deleteFile("note.txt");
  assert.equal(await native.filesystem.exists("note.txt"), false);

  const dbAvail = await native.database.isAvailable();
  assert.equal(dbAvail, false);

  const camCaps = await native.camera.getCapabilities("takePhoto");
  assert.equal(camCaps.module, "camera");

  globalThis.__PINGNATIVE_NATIVE__ = {
    isAvailable: (mod) => mod === "secureStorage",
    invoke: async (mod, method, args) => {
      if (mod === "secureStorage" && method === "get") {
        return args?.key === "jwt" ? "encrypted-jwt" : null;
      }
      return { ok: true };
    },
  };
  try {
    assert.equal(await native.secureStorage.isAvailable(), true);
    assert.equal(await native.secureStorage.get("jwt"), "encrypted-jwt");
  } finally {
    delete globalThis.__PINGNATIVE_NATIVE__;
  }
});
