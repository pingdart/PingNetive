import { NativeModuleBase } from "./types.js";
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
    record(options?: {
        maxDurationMs?: number;
        sampleRate?: number;
    }): Promise<MediaCaptureResult>;
    stop(): Promise<MediaCaptureResult | null>;
}
export interface PhotoLibraryModule extends NativeModuleBase {
    pick(options?: {
        multiple?: boolean;
        mediaType?: "image" | "video" | "all";
    }): Promise<PhotoLibraryItem[]>;
    save(uri: string): Promise<void>;
}
export interface VideoRecorderModule extends NativeModuleBase {
    start(options?: {
        facing?: "front" | "back";
        maxDurationMs?: number;
    }): Promise<void>;
    stop(): Promise<MediaCaptureResult>;
}
export interface AudioRecorderModule extends NativeModuleBase {
    start(options?: {
        sampleRate?: number;
        bitRate?: number;
    }): Promise<void>;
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
    setMetadata(metadata: {
        title?: string;
        artist?: string;
        album?: string;
        artwork?: string;
    }): Promise<void>;
    setPlaybackState(state: "playing" | "paused" | "stopped" | "none"): Promise<void>;
}
export interface ScreenRecorderModule extends NativeModuleBase {
    start(options?: {
        includeAudio?: boolean;
    }): Promise<void>;
    stop(): Promise<MediaCaptureResult>;
}
export interface ScreenshotModule extends NativeModuleBase {
    capture(): Promise<CapturedPhoto>;
}
export interface ScreenCaptureModule extends NativeModuleBase {
    prevent(prevent: boolean): Promise<void>;
}
export declare const camera: CameraModule;
export declare const microphone: MicrophoneModule;
export declare const photoLibrary: PhotoLibraryModule;
export declare const videoRecorder: VideoRecorderModule;
export declare const audioRecorder: AudioRecorderModule;
export declare const audioPlayer: AudioPlayerModule;
export declare const videoPlayer: VideoPlayerModule;
export declare const mediaSession: MediaSessionModule;
export declare const screenRecorder: ScreenRecorderModule;
export declare const screenshot: ScreenshotModule;
export declare const screenCapture: ScreenCaptureModule;
//# sourceMappingURL=media.d.ts.map