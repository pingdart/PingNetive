import { callBridgeOrFallback, makeNativeModule, NativeApiError, permissionDeniedError, queryBrowserPermission, unavailableError, } from "./types.js";
let activeAudioEl = null;
let activeRecorder = null;
let recordedChunks = [];
async function captureWebCameraFrame(options = {}) {
    if (typeof navigator === "undefined" || !navigator.mediaDevices?.getUserMedia || typeof document === "undefined") {
        throw unavailableError("camera");
    }
    const facingMode = options.facing === "front" ? "user" : "environment";
    let stream;
    try {
        stream = await navigator.mediaDevices.getUserMedia({
            video: { facingMode },
            audio: false,
        });
    }
    catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        if (/NotAllowedError|Permission/i.test(msg)) {
            throw permissionDeniedError("camera", msg);
        }
        throw new NativeApiError("HARDWARE_ERROR", "camera", msg);
    }
    try {
        const video = document.createElement("video");
        video.srcObject = stream;
        video.playsInline = true;
        await video.play();
        const width = options.maxWidth ?? (video.videoWidth || 1280);
        const height = options.maxHeight ?? (video.videoHeight || 720);
        const canvas = document.createElement("canvas");
        canvas.width = width;
        canvas.height = height;
        const ctx = canvas.getContext("2d");
        if (!ctx) {
            throw new NativeApiError("HARDWARE_ERROR", "camera", "2D canvas context unavailable.");
        }
        ctx.drawImage(video, 0, 0, width, height);
        const format = options.format ?? "jpeg";
        const mimeType = `image/${format}`;
        const quality = Math.min(1, Math.max(0.05, (options.quality ?? 90) / 100));
        const uri = canvas.toDataURL(mimeType, quality);
        const base64 = uri.includes(",") ? uri.split(",")[1] : uri;
        return { uri, base64, width, height, format, mimeType };
    }
    finally {
        for (const track of stream.getTracks()) {
            track.stop();
        }
    }
}
export const camera = makeNativeModule("camera", {
    isAvailable: async () => typeof navigator !== "undefined" && Boolean(navigator.mediaDevices?.getUserMedia),
    checkPermissions: () => queryBrowserPermission("camera"),
    requestPermissions: async () => {
        if (typeof navigator === "undefined" || !navigator.mediaDevices?.getUserMedia) {
            return { state: "unavailable", granted: false, canAskAgain: false };
        }
        try {
            const stream = await navigator.mediaDevices.getUserMedia({ video: true });
            for (const t of stream.getTracks())
                t.stop();
            return { state: "granted", granted: true, canAskAgain: true };
        }
        catch {
            return { state: "denied", granted: false, canAskAgain: false };
        }
    },
    capture: (options) => callBridgeOrFallback("camera", "capture", options, () => captureWebCameraFrame(options)),
    hasFlash: () => callBridgeOrFallback("camera", "hasFlash", undefined, async () => false),
});
export const microphone = makeNativeModule("microphone", {
    isAvailable: async () => typeof navigator !== "undefined" && Boolean(navigator.mediaDevices?.getUserMedia),
    checkPermissions: () => queryBrowserPermission("microphone"),
    requestPermissions: async () => {
        if (typeof navigator === "undefined" || !navigator.mediaDevices?.getUserMedia) {
            return { state: "unavailable", granted: false, canAskAgain: false };
        }
        try {
            const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
            for (const t of stream.getTracks())
                t.stop();
            return { state: "granted", granted: true, canAskAgain: true };
        }
        catch {
            return { state: "denied", granted: false, canAskAgain: false };
        }
    },
    record: (options) => callBridgeOrFallback("microphone", "record", options, async () => {
        if (typeof navigator === "undefined" || !navigator.mediaDevices?.getUserMedia || typeof MediaRecorder === "undefined") {
            throw unavailableError("microphone");
        }
        const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
        recordedChunks = [];
        activeRecorder = new MediaRecorder(stream);
        const started = Date.now();
        return await new Promise((resolve, reject) => {
            if (!activeRecorder)
                return reject(unavailableError("microphone"));
            activeRecorder.ondataavailable = (ev) => {
                if (ev.data.size > 0)
                    recordedChunks.push(ev.data);
            };
            activeRecorder.onerror = () => reject(new NativeApiError("HARDWARE_ERROR", "microphone", "Recording failed"));
            activeRecorder.onstop = () => {
                for (const t of stream.getTracks())
                    t.stop();
                const blob = new Blob(recordedChunks, { type: "audio/webm" });
                resolve({
                    uri: URL.createObjectURL(blob),
                    durationMs: Date.now() - started,
                    mimeType: blob.type || "audio/webm",
                    sizeBytes: blob.size,
                });
            };
            activeRecorder.start();
            const maxDuration = options?.maxDurationMs ?? 5000;
            setTimeout(() => {
                if (activeRecorder && activeRecorder.state === "recording") {
                    activeRecorder.stop();
                }
            }, maxDuration);
        });
    }),
    stop: () => callBridgeOrFallback("microphone", "stop", undefined, async () => {
        if (activeRecorder && activeRecorder.state === "recording") {
            activeRecorder.stop();
        }
        return null;
    }),
});
export const photoLibrary = makeNativeModule("photoLibrary", {
    isAvailable: async () => typeof document !== "undefined",
    pick: (options) => callBridgeOrFallback("photoLibrary", "pick", options, async () => {
        if (typeof document === "undefined")
            throw unavailableError("photoLibrary");
        return await new Promise((resolve) => {
            const input = document.createElement("input");
            input.type = "file";
            input.multiple = Boolean(options?.multiple);
            input.accept =
                options?.mediaType === "video"
                    ? "video/*"
                    : options?.mediaType === "image"
                        ? "image/*"
                        : "image/*,video/*";
            input.onchange = () => {
                const items = Array.from(input.files ?? []).map((f) => ({
                    uri: URL.createObjectURL(f),
                    mimeType: f.type || "application/octet-stream",
                    fileName: f.name,
                    sizeBytes: f.size,
                }));
                resolve(items);
            };
            input.click();
        });
    }),
    save: (uri) => callBridgeOrFallback("photoLibrary", "save", { uri }, async () => {
        throw unavailableError("photoLibrary", "Saving directly to device gallery requires a native Android/iOS build.");
    }),
});
export const videoRecorder = makeNativeModule("videoRecorder", {
    isAvailable: async () => typeof navigator !== "undefined" && Boolean(navigator.mediaDevices?.getUserMedia) && typeof MediaRecorder !== "undefined",
    start: (options) => callBridgeOrFallback("videoRecorder", "start", options, async () => {
        if (typeof navigator === "undefined" || !navigator.mediaDevices?.getUserMedia || typeof MediaRecorder === "undefined") {
            throw unavailableError("videoRecorder");
        }
        const stream = await navigator.mediaDevices.getUserMedia({
            video: { facingMode: options?.facing === "front" ? "user" : "environment" },
            audio: true,
        });
        recordedChunks = [];
        activeRecorder = new MediaRecorder(stream);
        activeRecorder.ondataavailable = (ev) => {
            if (ev.data.size > 0)
                recordedChunks.push(ev.data);
        };
        activeRecorder.start();
    }),
    stop: () => callBridgeOrFallback("videoRecorder", "stop", undefined, async () => {
        if (!activeRecorder)
            throw unavailableError("videoRecorder", "No active video recording.");
        const recorder = activeRecorder;
        return await new Promise((resolve) => {
            recorder.onstop = () => {
                for (const t of recorder.stream.getTracks())
                    t.stop();
                const blob = new Blob(recordedChunks, { type: "video/webm" });
                resolve({
                    uri: URL.createObjectURL(blob),
                    durationMs: 0,
                    mimeType: blob.type || "video/webm",
                    sizeBytes: blob.size,
                });
            };
            recorder.stop();
        });
    }),
});
export const audioRecorder = makeNativeModule("audioRecorder", {
    isAvailable: async () => microphone.isAvailable(),
    start: (options) => callBridgeOrFallback("audioRecorder", "start", options, async () => {
        if (typeof navigator === "undefined" || !navigator.mediaDevices?.getUserMedia || typeof MediaRecorder === "undefined") {
            throw unavailableError("audioRecorder");
        }
        const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
        recordedChunks = [];
        activeRecorder = new MediaRecorder(stream);
        activeRecorder.ondataavailable = (ev) => {
            if (ev.data.size > 0)
                recordedChunks.push(ev.data);
        };
        activeRecorder.start();
    }),
    stop: () => callBridgeOrFallback("audioRecorder", "stop", undefined, async () => {
        if (!activeRecorder)
            throw unavailableError("audioRecorder", "No active audio recording.");
        const recorder = activeRecorder;
        return await new Promise((resolve) => {
            recorder.onstop = () => {
                for (const t of recorder.stream.getTracks())
                    t.stop();
                const blob = new Blob(recordedChunks, { type: "audio/webm" });
                resolve({
                    uri: URL.createObjectURL(blob),
                    durationMs: 0,
                    mimeType: blob.type || "audio/webm",
                    sizeBytes: blob.size,
                });
            };
            recorder.stop();
        });
    }),
});
export const audioPlayer = makeNativeModule("audioPlayer", {
    isAvailable: async () => typeof Audio !== "undefined",
    play: (source) => callBridgeOrFallback("audioPlayer", "play", { source }, async () => {
        if (typeof Audio === "undefined")
            throw unavailableError("audioPlayer");
        activeAudioEl?.pause();
        activeAudioEl = new Audio(source);
        await activeAudioEl.play();
    }),
    pause: () => callBridgeOrFallback("audioPlayer", "pause", undefined, async () => {
        activeAudioEl?.pause();
    }),
    stop: () => callBridgeOrFallback("audioPlayer", "stop", undefined, async () => {
        if (activeAudioEl) {
            activeAudioEl.pause();
            activeAudioEl.currentTime = 0;
        }
    }),
    seek: (positionMs) => callBridgeOrFallback("audioPlayer", "seek", { positionMs }, async () => {
        if (activeAudioEl)
            activeAudioEl.currentTime = Math.max(0, positionMs / 1000);
    }),
    setVolume: (volume) => callBridgeOrFallback("audioPlayer", "setVolume", { volume }, async () => {
        if (activeAudioEl)
            activeAudioEl.volume = Math.min(1, Math.max(0, volume));
    }),
});
export const videoPlayer = makeNativeModule("videoPlayer", {
    isAvailable: async () => typeof document !== "undefined",
    play: (source) => callBridgeOrFallback("videoPlayer", "play", { source }, async () => {
        throw unavailableError("videoPlayer", "Full-screen native video player requires Android/iOS native target or <video> element.");
    }),
    pause: () => callBridgeOrFallback("videoPlayer", "pause", undefined, async () => { }),
    stop: () => callBridgeOrFallback("videoPlayer", "stop", undefined, async () => { }),
    seek: (positionMs) => callBridgeOrFallback("videoPlayer", "seek", { positionMs }, async () => { }),
});
export const mediaSession = makeNativeModule("mediaSession", {
    isAvailable: async () => typeof navigator !== "undefined" && "mediaSession" in navigator,
    setMetadata: (metadata) => callBridgeOrFallback("mediaSession", "setMetadata", metadata, async () => {
        if (typeof navigator !== "undefined" && "mediaSession" in navigator && typeof MediaMetadata !== "undefined") {
            navigator.mediaSession.metadata = new MediaMetadata({
                title: metadata.title,
                artist: metadata.artist,
                album: metadata.album,
                artwork: metadata.artwork ? [{ src: metadata.artwork }] : undefined,
            });
        }
    }),
    setPlaybackState: (state) => callBridgeOrFallback("mediaSession", "setPlaybackState", { state }, async () => {
        if (typeof navigator !== "undefined" && "mediaSession" in navigator) {
            navigator.mediaSession.playbackState = state === "stopped" ? "none" : state;
        }
    }),
});
export const screenRecorder = makeNativeModule("screenRecorder", {
    isAvailable: async () => typeof navigator !== "undefined" && Boolean(navigator.mediaDevices?.getDisplayMedia),
    start: (options) => callBridgeOrFallback("screenRecorder", "start", options, async () => {
        if (typeof navigator === "undefined" || !navigator.mediaDevices?.getDisplayMedia || typeof MediaRecorder === "undefined") {
            throw unavailableError("screenRecorder");
        }
        const stream = await navigator.mediaDevices.getDisplayMedia({
            video: true,
            audio: Boolean(options?.includeAudio),
        });
        recordedChunks = [];
        activeRecorder = new MediaRecorder(stream);
        activeRecorder.ondataavailable = (ev) => {
            if (ev.data.size > 0)
                recordedChunks.push(ev.data);
        };
        activeRecorder.start();
    }),
    stop: () => callBridgeOrFallback("screenRecorder", "stop", undefined, async () => {
        if (!activeRecorder)
            throw unavailableError("screenRecorder", "No active screen recording.");
        const recorder = activeRecorder;
        return await new Promise((resolve) => {
            recorder.onstop = () => {
                for (const t of recorder.stream.getTracks())
                    t.stop();
                const blob = new Blob(recordedChunks, { type: "video/webm" });
                resolve({
                    uri: URL.createObjectURL(blob),
                    durationMs: 0,
                    mimeType: blob.type || "video/webm",
                    sizeBytes: blob.size,
                });
            };
            recorder.stop();
        });
    }),
});
export const screenshot = makeNativeModule("screenshot", {
    isAvailable: async () => typeof navigator !== "undefined" && Boolean(navigator.mediaDevices?.getDisplayMedia),
    capture: () => callBridgeOrFallback("screenshot", "capture", undefined, async () => {
        throw unavailableError("screenshot", "Direct programmatic screenshot capture requires a native PingNative runtime.");
    }),
});
export const screenCapture = makeNativeModule("screenCapture", {
    isAvailable: async () => false,
    prevent: (prevent) => callBridgeOrFallback("screenCapture", "prevent", { prevent }, async () => {
        throw unavailableError("screenCapture", "FLAG_SECURE / screen-capture protection is only supported on Android/iOS native builds.");
    }),
});
//# sourceMappingURL=media.js.map