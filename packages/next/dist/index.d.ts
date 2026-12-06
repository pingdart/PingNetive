export interface NextConfigLike {
  reactStrictMode?: boolean;
  transpilePackages?: string[];
  pingnativeDir?: string;
  [key: string]: unknown;
}
export declare function syncWebFontsCss(projectDir?: string): string;
export declare function ensureGlobalsCssFontImport(projectDir?: string, webFontsCssPath?: string): string | undefined;
export declare function withPingNative<T extends NextConfigLike>(nextConfig: T): T;
