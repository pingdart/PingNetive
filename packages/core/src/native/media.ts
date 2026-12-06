import {
  callBridgeOrFallback,
  makeNativeModule,
  NativeApiError,
  NativeModuleBase,
  permissionDeniedError,
  queryBrowserPermission,
  unavailableError,
} from "./types.js";

export interface CameraCaptureOptions {
  quality?: number;
  facing?: "front" | "back";
  format?: "jpeg" | "png" | "webp";
  maxWidth?: number;
  maxHeight?: number;
  saveToGallery?: boolean;
}

export interface CapturedPhoto {
  uri: string;
  base64?: string;
  width: number;
  height: number;
  format: string;
  mimeType: string;
}

export interface MediaCaptureResult {
  uri: string;
  durationMs: number;
  mimeType: string;
  sizeBytes?: number;
}

export interface PhotoLibraryItem {
  uri: string;
  width?: number;
  height?: number;
  mimeType: string;
  fileName?: string;
  sizeBytes?: number;
}

export interface CameraModule extends NativeModuleBase {
  capture(options?: CameraCaptureOptions): Promise<CapturedPhoto>;
  hasFlash(): Promise<boolean>;
}

export interface MicrophoneModule extends NativeModuleBase {
  record(options?: { maxDurationMs?: number; sampleRate?: number }): Promise<MediaCaptureResult>;
  stop(): Promise<MediaCaptureResult | null>;
}

export interface PhotoLibraryModule extends NativeModuleBase {
  pick(options?: { multiple?: boolean; mediaType?: "image" | "video" | "all" }): Promise<PhotoLibraryItem[]>;
  save(uri: string): Promise<void>;
}

export interface VideoRecorderModule extends NativeModuleBase {
  start(options?: { facing?: "front" | "back"; maxDurationMs?: number }): Promise<void>;
  stop(): Promise<MediaCaptureResult>;
}

export interface AudioRecorderModule extends NativeModuleBase {
  start(options?: { sampleRate?: number; bitRate?: number }): Promise<void>;
  stop(): Promise<MediaCaptureResult>;
}

export interface AudioPlayerModule extends NativeModuleBase {
  play(source: string): Promise<void>;
  pause(): Promise<void>;
  stop(): Promise<void>;
  seek(positionMs: number): Promise<void>;
  setVolume(volume: number): Promise<void>;
}

export interface VideoPlayerModule extends NativeModuleBase {
  play(source: string): Promise<void>;
  pause(): Promise<void>;
  stop(): Promise<void>;
  seek(positionMs: number): Promise<void>;
}

export interface MediaSessionModule extends NativeModuleBase {
  setMetadata(metadata: { title?: string; artist?: string; album?: string; artwork?: string }): Promise<void>;
  setPlaybackState(state: "playing" | "paused" | "stopped" | "none"): Promise<void>;
}

export interface ScreenRecorderModule extends NativeModuleBase {
  start(options?: { includeAudio?: boolean }): Promise<void>;
  stop(): Promise<MediaCaptureResult>;
}

export interface ScreenshotModule extends NativeModuleBase {
  capture(): Promise<CapturedPhoto>;
}

export interface ScreenCaptureModule extends NativeModuleBase {
  prevent(prevent: boolean): Promise<void>;
}

let activeAudioEl: HTMLAudioElement | null = null;
let activeRecorder: MediaRecorder | null = null;
let recordedChunks: Blob[] = [];

async function captureWebCameraFrame(options: CameraCaptureOptions = {}): Promise<CapturedPhoto> {
  if (typeof navigator === "undefined" || !navigator.mediaDevices?.getUserMedia || typeof document === "undefined") {
    throw unavailableError("camera");
  }
  const facingMode = options.facing === "front" ? "user" : "environment";
  let stream: MediaStream;
  try {
    stream = await navigator.mediaDevices.getUserMedia({
      video: { facingMode },
      audio: false,
    });
  } catch (err) {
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
  } finally {
    for (const track of stream.getTracks()) {
      track.stop();
    }
  }
}

export const camera: CameraModule = makeNativeModule("camera", {
  isAvailable: async () =>
    typeof navigator !== "undefined" && Boolean(navigator.mediaDevices?.getUserMedia),
  checkPermissions: () => queryBrowserPermission("camera" as PermissionName),
  requestPermissions: async () => {
    if (typeof navigator === "undefined" || !navigator.mediaDevices?.getUserMedia) {
      return { state: "unavailable", granted: false, canAskAgain: false };
    }
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ video: true });
      for (const t of stream.getTracks()) t.stop();
      return { state: "granted", granted: true, canAskAgain: true };
    } catch {
      return { state: "denied", granted: false, canAskAgain: false };
    }
  },
  capture: (options?: CameraCaptureOptions) =>
    callBridgeOrFallback("camera", "capture", options as Record<string, unknown>, () =>
      captureWebCameraFrame(options),
    ),
  hasFlash: () =>
    callBridgeOrFallback("camera", "hasFlash", undefined, async () => false),
});

export const microphone: MicrophoneModule = makeNativeModule("microphone", {
  isAvailable: async () =>
    typeof navigator !== "undefined" && Boolean(navigator.mediaDevices?.getUserMedia),
  checkPermissions: () => queryBrowserPermission("microphone" as PermissionName),
  requestPermissions: async () => {
    if (typeof navigator === "undefined" || !navigator.mediaDevices?.getUserMedia) {
      return { state: "unavailable", granted: false, canAskAgain: false };
    }
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      for (const t of stream.getTracks()) t.stop();
      return { state: "granted", granted: true, canAskAgain: true };
    } catch {
      return { state: "denied", granted: false, canAskAgain: false };
    }
  },
  record: (options) =>
    callBridgeOrFallback("microphone", "record", options, async () => {
      if (typeof navigator === "undefined" || !navigator.mediaDevices?.getUserMedia || typeof MediaRecorder === "undefined") {
        throw unavailableError("microphone");
      }
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      recordedChunks = [];
      activeRecorder = new MediaRecorder(stream);
      const started = Date.now();
      return await new Promise<MediaCaptureResult>((resolve, reject) => {
        if (!activeRecorder) return reject(unavailableError("microphone"));
        activeRecorder.ondataavailable = (ev) => {
          if (ev.data.size > 0) recordedChunks.push(ev.data);
        };
        activeRecorder.onerror = () => reject(new NativeApiError("HARDWARE_ERROR", "microphone", "Recording failed"));
        activeRecorder.onstop = () => {
          for (const t of stream.getTracks()) t.stop();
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
  stop: () =>
    callBridgeOrFallback("microphone", "stop", undefined, async () => {
      if (activeRecorder && activeRecorder.state === "recording") {
        activeRecorder.stop();
      }
      return null;
    }),
});

export const photoLibrary: PhotoLibraryModule = makeNativeModule("photoLibrary", {
  isAvailable: async () => typeof document !== "undefined",
  pick: (options) =>
    callBridgeOrFallback("photoLibrary", "pick", options, async () => {
      if (typeof document === "undefined") throw unavailableError("photoLibrary");
      return await new Promise<PhotoLibraryItem[]>((resolve) => {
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
  save: (uri: string) =>
    callBridgeOrFallback("photoLibrary", "save", { uri }, async () => {
      throw unavailableError("photoLibrary", "Saving directly to device gallery requires a native Android/iOS build.");
    }),
});

export const videoRecorder: VideoRecorderModule = makeNativeModule("videoRecorder", {
  isAvailable: async () =>
    typeof navigator !== "undefined" && Boolean(navigator.mediaDevices?.getUserMedia) && typeof MediaRecorder !== "undefined",
  start: (options) =>
    callBridgeOrFallback("videoRecorder", "start", options, async () => {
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
        if (ev.data.size > 0) recordedChunks.push(ev.data);
      };
      activeRecorder.start();
    }),
  stop: () =>
    callBridgeOrFallback("videoRecorder", "stop", undefined, async () => {
      if (!activeRecorder) throw unavailableError("videoRecorder", "No active video recording.");
      const recorder = activeRecorder;
      return await new Promise<MediaCaptureResult>((resolve) => {
        recorder.onstop = () => {
          for (const t of recorder.stream.getTracks()) t.stop();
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

export const audioRecorder: AudioRecorderModule = makeNativeModule("audioRecorder", {
  isAvailable: async () => microphone.isAvailable(),
  start: (options) =>
    callBridgeOrFallback("audioRecorder", "start", options, async () => {
      if (typeof navigator === "undefined" || !navigator.mediaDevices?.getUserMedia || typeof MediaRecorder === "undefined") {
        throw unavailableError("audioRecorder");
      }
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      recordedChunks = [];
      activeRecorder = new MediaRecorder(stream);
      activeRecorder.ondataavailable = (ev) => {
        if (ev.data.size > 0) recordedChunks.push(ev.data);
      };
      activeRecorder.start();
    }),
  stop: () =>
    callBridgeOrFallback("audioRecorder", "stop", undefined, async () => {
      if (!activeRecorder) throw unavailableError("audioRecorder", "No active audio recording.");
      const recorder = activeRecorder;
      return await new Promise<MediaCaptureResult>((resolve) => {
        recorder.onstop = () => {
          for (const t of recorder.stream.getTracks()) t.stop();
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

export const audioPlayer: AudioPlayerModule = makeNativeModule("audioPlayer", {
  isAvailable: async () => typeof Audio !== "undefined",
  play: (source: string) =>
    callBridgeOrFallback("audioPlayer", "play", { source }, async () => {
      if (typeof Audio === "undefined") throw unavailableError("audioPlayer");
      activeAudioEl?.pause();
      activeAudioEl = new Audio(source);
      await activeAudioEl.play();
    }),
  pause: () =>
    callBridgeOrFallback("audioPlayer", "pause", undefined, async () => {
      activeAudioEl?.pause();
    }),
  stop: () =>
    callBridgeOrFallback("audioPlayer", "stop", undefined, async () => {
      if (activeAudioEl) {
        activeAudioEl.pause();
        activeAudioEl.currentTime = 0;
      }
    }),
  seek: (positionMs: number) =>
    callBridgeOrFallback("audioPlayer", "seek", { positionMs }, async () => {
      if (activeAudioEl) activeAudioEl.currentTime = Math.max(0, positionMs / 1000);
    }),
  setVolume: (volume: number) =>
    callBridgeOrFallback("audioPlayer", "setVolume", { volume }, async () => {
      if (activeAudioEl) activeAudioEl.volume = Math.min(1, Math.max(0, volume));
    }),
});

export const videoPlayer: VideoPlayerModule = makeNativeModule("videoPlayer", {
  isAvailable: async () => typeof document !== "undefined",
  play: (source: string) =>
    callBridgeOrFallback("videoPlayer", "play", { source }, async () => {
      throw unavailableError("videoPlayer", "Full-screen native video player requires Android/iOS native target or <video> element.");
    }),
  pause: () => callBridgeOrFallback("videoPlayer", "pause", undefined, async () => {}),
  stop: () => callBridgeOrFallback("videoPlayer", "stop", undefined, async () => {}),
  seek: (positionMs: number) => callBridgeOrFallback("videoPlayer", "seek", { positionMs }, async () => {}),
});

export const mediaSession: MediaSessionModule = makeNativeModule("mediaSession", {
  isAvailable: async () =>
    typeof navigator !== "undefined" && "mediaSession" in navigator,
  setMetadata: (metadata) =>
    callBridgeOrFallback("mediaSession", "setMetadata", metadata, async () => {
      if (typeof navigator !== "undefined" && "mediaSession" in navigator && typeof MediaMetadata !== "undefined") {
        navigator.mediaSession.metadata = new MediaMetadata({
          title: metadata.title,
          artist: metadata.artist,
          album: metadata.album,
          artwork: metadata.artwork ? [{ src: metadata.artwork }] : undefined,
        });
      }
    }),
  setPlaybackState: (state) =>
    callBridgeOrFallback("mediaSession", "setPlaybackState", { state }, async () => {
      if (typeof navigator !== "undefined" && "mediaSession" in navigator) {
        navigator.mediaSession.playbackState = state === "stopped" ? "none" : state;
      }
    }),
});

export const screenRecorder: ScreenRecorderModule = makeNativeModule("screenRecorder", {
  isAvailable: async () =>
    typeof navigator !== "undefined" && Boolean(navigator.mediaDevices?.getDisplayMedia),
  start: (options) =>
    callBridgeOrFallback("screenRecorder", "start", options, async () => {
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
        if (ev.data.size > 0) recordedChunks.push(ev.data);
      };
      activeRecorder.start();
    }),
  stop: () =>
    callBridgeOrFallback("screenRecorder", "stop", undefined, async () => {
      if (!activeRecorder) throw unavailableError("screenRecorder", "No active screen recording.");
      const recorder = activeRecorder;
      return await new Promise<MediaCaptureResult>((resolve) => {
        recorder.onstop = () => {
          for (const t of recorder.stream.getTracks()) t.stop();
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

export const screenshot: ScreenshotModule = makeNativeModule("screenshot", {
  isAvailable: async () =>
    typeof navigator !== "undefined" && Boolean(navigator.mediaDevices?.getDisplayMedia),
  capture: () =>
    callBridgeOrFallback("screenshot", "capture", undefined, async () => {
      throw unavailableError("screenshot", "Direct programmatic screenshot capture requires a native PingNative runtime.");
    }),
});

export const screenCapture: ScreenCaptureModule = makeNativeModule("screenCapture", {
  isAvailable: async () => false,
  prevent: (prevent: boolean) =>
    callBridgeOrFallback("screenCapture", "prevent", { prevent }, async () => {
      throw unavailableError("screenCapture", "FLAG_SECURE / screen-capture protection is only supported on Android/iOS native builds.");
    }),
});
