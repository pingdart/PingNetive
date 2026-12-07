import test from "node:test";
import assert from "node:assert/strict";
import {
  os,
  stor,
  storage,
  defineConfig,
  native,
  NativeApiError,
  computeVirtualWindow,
  VirtualList,
  VirtualGrid,
  SectionList,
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

test("P0/P1 hardware SDK modules reject cleanly without bridge and route through native bridge when present", async () => {
  await assert.rejects(
    () => native.camera.capture(),
    (err) => err instanceof NativeApiError && err.code === "UNAVAILABLE",
  );
  await assert.rejects(
    () => native.geolocation.getCurrentPosition(),
    (err) => err instanceof NativeApiError && err.code === "UNAVAILABLE",
  );
  await assert.rejects(
    () => native.filePicker.pickSaveFile("report.csv"),
    (err) => err instanceof NativeApiError && err.code === "UNAVAILABLE",
  );

  const recordedCalls = [];
  globalThis.__PINGNATIVE_NATIVE__ = {
    isAvailable: (mod) =>
      [
        "camera",
        "microphone",
        "audioPlayer",
        "geolocation",
        "bluetoothLE",
        "biometrics",
        "contacts",
        "filePicker",
        "share",
        "backgroundTask",
      ].includes(mod),
    invoke: async (mod, method, args) => {
      recordedCalls.push({ mod, method, args });
      if (mod === "biometrics" && method === "getBiometryType") return "touchID";
      if (mod === "geolocation" && method === "getCurrentPosition") {
        return { latitude: 17.385, longitude: 78.4867, accuracy: 12, timestamp: 1700000000000 };
      }
      if (mod === "bluetoothLE" && method === "scan") {
        return [{ id: "BLE-01", name: "PingSensor", rssi: -55, connected: false }];
      }
      if (mod === "filePicker" && method === "pickMultiple") {
        return [{ name: "invoice.pdf", uri: "/tmp/invoice.pdf", mimeType: "application/pdf", sizeBytes: 1024 }];
      }
      if (mod === "contacts" && method === "getAll") {
        return [{ id: "c1", name: "Aarav", phones: ["+919999999999"], emails: [] }];
      }
      return true;
    },
  };
  try {
    assert.equal(await native.biometrics.getBiometryType(), "touchID");
    const pos = await native.geolocation.getCurrentPosition({ timeout: 2000 });
    assert.equal(pos.latitude, 17.385);
    const devs = await native.bluetoothLE.scan({ timeout: 1000 });
    assert.equal(devs.length, 1);
    assert.equal(devs[0].name, "PingSensor");
    const picked = await native.filePicker.pickMultiple();
    assert.equal(picked[0].name, "invoice.pdf");
    const contacts = await native.contacts.getAll();
    assert.equal(contacts[0].name, "Aarav");
    await native.audioPlayer.play("/tmp/sample.m4a");
    await native.backgroundTask.register("sync_01");
    await native.backgroundTask.finish("sync_01");
    assert.ok(recordedCalls.some((c) => c.mod === "audioPlayer" && c.method === "play"));
    assert.ok(recordedCalls.some((c) => c.mod === "backgroundTask" && c.method === "finish"));
  } finally {
    delete globalThis.__PINGNATIVE_NATIVE__;
  }
});

test("Universal native contract handles AbortSignal cancellation, timeouts, and bridge permissions", async () => {
  const ac = new AbortController();
  ac.abort();
  await assert.rejects(
    () => native.geolocation.getCurrentPosition({ signal: ac.signal } ),
    (err) => err instanceof NativeApiError && err.code === "CANCELLED",
  );

  const cancelledCalls = [];
  globalThis.__PINGNATIVE_NATIVE__ = {
    isAvailable: () => true,
    invoke: async (mod, method) => {
      if (method === "checkPermissions") return "granted";
      if (mod === "bluetoothLE" && method === "scan") {
        return await new Promise((resolve) => setTimeout(() => resolve([]), 200));
      }
      return true;
    },
    cancel: (requestId, mod, method) => {
      cancelledCalls.push({ requestId, mod, method });
    },
  };
  try {
    const perm = await native.camera.checkPermissions();
    assert.equal(perm.granted, true);

    const ac2 = new AbortController();
    const scanPromise = native.bluetoothLE.scan({ signal: ac2.signal });
    setTimeout(() => ac2.abort(), 15);
    await assert.rejects(
      () => scanPromise,
      (err) => err instanceof NativeApiError && err.code === "CANCELLED",
    );

    await assert.rejects(
      () => native.bluetoothLE.scan({ timeout: 25 }),
      (err) => err instanceof NativeApiError && err.code === "TIMEOUT",
    );
    assert.equal(cancelledCalls.length, 2, "Both AbortSignal and timeout must propagate cancel() to native bridge");
    assert.equal(cancelledCalls[0].mod, "bluetoothLE");
  } finally {
    delete globalThis.__PINGNATIVE_NATIVE__;
  }
});

test("VirtualList, VirtualGrid, and SectionList compute O(1)/sparse windows up to 100,000 items", () => {
  for (const total of [500, 5000, 50000, 100000]) {
    const win = computeVirtualWindow({
      totalItems: total,
      estimatedItemSize: 64,
      overscan: 5,
      scrollOffset: total > 1000 ? 32000 : 0,
      viewportExtent: 640,
    });
    assert.ok(win.endRow - win.startRow <= 22, `Only visible + overscan materialized for ${total}`);
    assert.equal(win.totalExtent, total * 64);
  }

  const deltas = new Map([[2, 36], [3, -16]]);
  const gridWin = computeVirtualWindow({
    totalItems: 100000,
    columns: 4,
    estimatedItemSize: 80,
    gap: 8,
    overscan: 2,
    scrollOffset: 440,
    viewportExtent: 400,
    measuredDeltaByRow: deltas,
  });
  assert.equal(gridWin.totalRows, 25000);
  assert.ok(gridWin.startRow >= 2 && gridWin.endRow < 20);
  assert.equal(typeof VirtualList, "function");
  assert.equal(typeof VirtualGrid, "function");
  assert.equal(typeof SectionList, "function");
});
