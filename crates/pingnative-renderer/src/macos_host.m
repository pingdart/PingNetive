#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#import <CoreText/CoreText.h>
#import <Foundation/Foundation.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>

typedef void (*PnResizeCb)(void *ctx, float width, float height, float scale);
typedef bool (*PnClickCb)(void *ctx, float x, float y);
typedef bool (*PnScrollCb)(void *ctx, float delta_y);
typedef bool (*PnTextInputCb)(void *ctx, const char *utf8);
typedef bool (*PnKeyDownCb)(void *ctx, const char *key_name);
typedef bool (*PnHasFocusedInputCb)(void *ctx);
typedef bool (*PnPollReloadCb)(void *ctx);
typedef void (*PnDrawCb)(void *ctx, void *cg_ctx, void *ns_view, float width, float height);
typedef void (*PnDestroyCb)(void *ctx);

typedef struct {
    void *ctx;
    PnResizeCb on_resize;
    PnClickCb on_click;
    PnScrollCb on_scroll;
    PnTextInputCb on_text_input;
    PnKeyDownCb on_key_down;
    PnHasFocusedInputCb has_focused_input;
    PnPollReloadCb on_poll_reload;
    PnDrawCb on_draw;
    PnDestroyCb on_destroy;
} PnMacHostCallbacks;

static NSString *g_customFontFamily = nil;
static NSMutableArray<NSString *> *g_registeredFontNames = nil;
static NSMutableDictionary<NSString *, id> *g_ctfontCache = nil;
static NSMutableDictionary<NSString *, NSFont *> *g_nsfontCache = nil;

static void pn_invalidate_font_caches_locked(void) {
    [g_ctfontCache removeAllObjects];
    [g_nsfontCache removeAllObjects];
}

static id pn_font_lock(void) {
    static NSObject *lock = nil;
    static dispatch_once_t onceToken;
    dispatch_once(&onceToken, ^{
        lock = [[NSObject alloc] init];
    });
    return lock;
}

static NSString *pn_normalize_font_token(NSString *s) {
    if (!s) return @"";
    NSMutableString *out = [NSMutableString string];
    for (NSUInteger i = 0; i < s.length; i++) {
        unichar c = [s characterAtIndex:i];
        if ((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9')) {
            [out appendFormat:@"%c", (char)(c >= 'A' && c <= 'Z' ? c + 32 : c)];
        }
    }
    return out;
}

int32_t pn_macos_register_font_file(const char *path_c) {
    if (!path_c) return 0;
    @autoreleasepool {
        NSString *path = [NSString stringWithUTF8String:path_c];
        if (!path.length) return 0;
        NSURL *url = [NSURL fileURLWithPath:path];
        if (!url) return 0;
        CFErrorRef err = NULL;
        BOOL ok = CTFontManagerRegisterFontsForURL((__bridge CFURLRef)url, kCTFontManagerScopeProcess, &err);
        if (err) {
            CFRelease(err);
        }
        NSArray *descs = (__bridge_transfer NSArray *)CTFontManagerCreateFontDescriptorsFromURL((__bridge CFURLRef)url);
        @synchronized(pn_font_lock()) {
            if (!g_registeredFontNames) {
                g_registeredFontNames = [NSMutableArray array];
            }
            for (id item in descs) {
                CTFontDescriptorRef desc = (__bridge CTFontDescriptorRef)item;
                CFStringRef psName = CTFontDescriptorCopyAttribute(desc, kCTFontNameAttribute);
                if (psName) {
                    NSString *ns = (__bridge_transfer NSString *)psName;
                    if (ns.length && ![g_registeredFontNames containsObject:ns]) {
                        [g_registeredFontNames addObject:ns];
                    }
                }
                CFStringRef famName = CTFontDescriptorCopyAttribute(desc, kCTFontFamilyNameAttribute);
                if (famName) {
                    NSString *fn = (__bridge_transfer NSString *)famName;
                    if (fn.length && !g_customFontFamily.length) {
                        g_customFontFamily = fn;
                    }
                }
            }
            pn_invalidate_font_caches_locked();
        }
        return ok || descs.count > 0 ? 1 : 0;
    }
}

void pn_macos_set_custom_font_family(const char *family_c) {
    @autoreleasepool {
        @synchronized(pn_font_lock()) {
            if (family_c && family_c[0]) {
                g_customFontFamily = [NSString stringWithUTF8String:family_c];
            } else {
                g_customFontFamily = nil;
            }
            pn_invalidate_font_caches_locked();
        }
    }
}

static NSString *pn_pick_font_name(bool bold, const char *family_c, BOOL *out_is_mono, BOOL *out_is_serif, BOOL *out_is_sans) {
    if (out_is_mono) *out_is_mono = NO;
    if (out_is_serif) *out_is_serif = NO;
    if (out_is_sans) *out_is_sans = NO;

    NSString *req = (family_c && family_c[0]) ? [NSString stringWithUTF8String:family_c] : @"";
    if (!req) req = @"";

    if ([req isEqualToString:@"sans"]) {
        if (out_is_sans) *out_is_sans = YES;
        return nil;
    }
    if ([req isEqualToString:@"serif"]) {
        if (out_is_serif) *out_is_serif = YES;
        return bold ? @"Georgia-Bold" : @"Georgia";
    }
    if ([req isEqualToString:@"mono"]) {
        if (out_is_mono) *out_is_mono = YES;
        return bold ? @"Menlo-Bold" : @"Menlo-Regular";
    }

    NSString *customFam = nil;
    NSArray<NSString *> *regNames = nil;
    @synchronized(pn_font_lock()) {
        customFam = g_customFontFamily;
        regNames = [g_registeredFontNames copy];
    }

    BOOL wantCustom = !req.length ||
                      [req isEqualToString:@"default"] ||
                      [req isEqualToString:@"custom"] ||
                      [req isEqualToString:@"display"];
    if (!wantCustom) {
        NSString *needle = pn_normalize_font_token(req);
        NSString *activeNorm = pn_normalize_font_token(customFam);
        if (needle.length && activeNorm.length && [activeNorm containsString:needle]) {
            wantCustom = YES;
        } else {
            return req;
        }
    }

    if (wantCustom && regNames.count > 0) {
        NSString *chosen = nil;
        for (NSString *ps in regNames) {
            NSString *low = [ps lowercaseString];
            BOOL looksBold = [low containsString:@"bold"] || [low containsString:@"semibold"] || [low containsString:@"heavy"];
            if (bold && looksBold) {
                chosen = ps;
                break;
            }
            if (!bold && !looksBold) {
                chosen = ps;
                break;
            }
        }
        return chosen ?: regNames.firstObject;
    }

    if (wantCustom && customFam.length) {
        return customFam;
    }
    if (out_is_sans) *out_is_sans = YES;
    return nil;
}

static CTFontRef pn_create_ctfont(float size_pt, bool bold, const char *family_c) {
    CGFloat sz = (CGFloat)(size_pt > 1.0f ? size_pt : 12.0f);
    NSString *cacheKey = [NSString stringWithFormat:@"%.1f|%d|%s", sz, bold ? 1 : 0, (family_c && family_c[0]) ? family_c : ""];
    @synchronized(pn_font_lock()) {
        if (!g_ctfontCache) {
            g_ctfontCache = [NSMutableDictionary dictionary];
        }
        id cached = g_ctfontCache[cacheKey];
        if (cached) {
            return (CTFontRef)CFRetain((__bridge CFTypeRef)cached);
        }
    }

    CTFontRef resolved = NULL;
    BOOL isMono = NO, isSerif = NO, isSans = NO;
    NSString *name = pn_pick_font_name(bold, family_c, &isMono, &isSerif, &isSans);
    if (name.length) {
        CTFontRef f = CTFontCreateWithName((__bridge CFStringRef)name, sz, NULL);
        if (f) {
            if (bold && !isMono && !isSerif && !([[name lowercaseString] containsString:@"bold"])) {
                CTFontRef boldF = CTFontCreateCopyWithSymbolicTraits(f, sz, NULL, kCTFontTraitBold, kCTFontTraitBold);
                if (boldF) {
                    CFRelease(f);
                    resolved = boldF;
                } else {
                    resolved = f;
                }
            } else {
                resolved = f;
            }
        }
    }
    if (!resolved) {
        CTFontRef sys = CTFontCreateUIFontForLanguage(kCTFontUIFontSystem, sz, NULL);
        if (sys && bold) {
            CTFontRef boldSys = CTFontCreateCopyWithSymbolicTraits(sys, sz, NULL, kCTFontTraitBold, kCTFontTraitBold);
            if (boldSys) {
                CFRelease(sys);
                resolved = boldSys;
            } else {
                resolved = sys;
            }
        } else {
            resolved = sys;
        }
    }

    if (resolved) {
        @synchronized(pn_font_lock()) {
            if (g_ctfontCache.count >= 256) {
                [g_ctfontCache removeAllObjects];
            }
            g_ctfontCache[cacheKey] = (__bridge id)resolved;
        }
    }
    return resolved;
}

static NSFont *pn_resolve_nsfont(float size_pt, bool bold, const char *family_c) {
    CGFloat sz = (CGFloat)(size_pt > 1.0f ? size_pt : 12.0f);
    NSString *cacheKey = [NSString stringWithFormat:@"%.1f|%d|%s", sz, bold ? 1 : 0, (family_c && family_c[0]) ? family_c : ""];
    @synchronized(pn_font_lock()) {
        if (!g_nsfontCache) {
            g_nsfontCache = [NSMutableDictionary dictionary];
        }
        NSFont *cached = g_nsfontCache[cacheKey];
        if (cached) return cached;
    }

    NSFontWeight weight = bold ? NSFontWeightBold : NSFontWeightRegular;
    BOOL isMono = NO, isSerif = NO, isSans = NO;
    NSString *name = pn_pick_font_name(bold, family_c, &isMono, &isSerif, &isSans);
    NSFont *resolved = nil;
    if (isMono) {
        resolved = [NSFont monospacedSystemFontOfSize:sz weight:weight];
    } else if (name.length) {
        resolved = [NSFont fontWithName:name size:sz];
    }
    if (!resolved) {
        resolved = [NSFont systemFontOfSize:sz weight:weight];
    }
    if (resolved) {
        @synchronized(pn_font_lock()) {
            if (g_nsfontCache.count >= 256) {
                [g_nsfontCache removeAllObjects];
            }
            g_nsfontCache[cacheKey] = resolved;
        }
    }
    return resolved;
}

int32_t pn_macos_measure_text(
    const char *text_c,
    float font_size,
    uint8_t bold,
    const char *font_family_c,
    float *out_w,
    float *out_h
) {
    if (!text_c) return 0;
    @autoreleasepool {
        NSString *str = [NSString stringWithUTF8String:text_c];
        if (!str) return 0;
        CTFontRef font = pn_create_ctfont(font_size, bold != 0, font_family_c);
        if (!font) return 0;
        NSString *sample = str.length > 0 ? str : @" ";
        NSDictionary *attrs = @{(__bridge id)kCTFontAttributeName : (__bridge id)font};
        NSAttributedString *attrStr = [[NSAttributedString alloc] initWithString:sample attributes:attrs];
        CTLineRef line = CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)attrStr);
        CGFloat ascent = 0.0, descent = 0.0, leading = 0.0;
        double width = line ? CTLineGetTypographicBounds(line, &ascent, &descent, &leading) : 0.0;
        if (line) CFRelease(line);
        CFRelease(font);
        if (out_w) *out_w = (float)(str.length > 0 ? width : 0.0);
        if (out_h) *out_h = (float)fmax(ascent + descent + leading, (CGFloat)font_size * 1.2);
        return 1;
    }
}

void pn_macos_cg_fill_rect(
    void *cg_ctx_ptr,
    float x,
    float y,
    float w,
    float h,
    float radius,
    uint8_t r,
    uint8_t g,
    uint8_t b,
    uint8_t a
) {
    CGContextRef ctx = (CGContextRef)cg_ctx_ptr;
    if (!ctx || w <= 0.0f || h <= 0.0f) return;
    CGContextSaveGState(ctx);
    CGContextSetRGBFillColor(ctx, r / 255.0, g / 255.0, b / 255.0, a / 255.0);
    CGFloat maxR = fmin(w * 0.5, h * 0.5);
    CGFloat effR = fmax(0.0, fmin((CGFloat)radius, maxR));
    CGRect rect = CGRectMake(x, y, w, h);
    if (effR > 0.5) {
        CGPathRef path = CGPathCreateWithRoundedRect(rect, effR, effR, NULL);
        CGContextAddPath(ctx, path);
        CGContextFillPath(ctx);
        CGPathRelease(path);
    } else {
        CGContextFillRect(ctx, rect);
    }
    CGContextRestoreGState(ctx);
}

void pn_macos_cg_stroke_rect(
    void *cg_ctx_ptr,
    float x,
    float y,
    float w,
    float h,
    float stroke_w,
    float radius,
    uint8_t r,
    uint8_t g,
    uint8_t b,
    uint8_t a
) {
    CGContextRef ctx = (CGContextRef)cg_ctx_ptr;
    if (!ctx || w <= 0.0f || h <= 0.0f) return;
    CGContextSaveGState(ctx);
    CGContextSetRGBStrokeColor(ctx, r / 255.0, g / 255.0, b / 255.0, a / 255.0);
    CGContextSetLineWidth(ctx, fmax(1.0, (CGFloat)stroke_w));
    CGFloat maxR = fmin(w * 0.5, h * 0.5);
    CGFloat effR = fmax(0.0, fmin((CGFloat)radius, maxR));
    CGRect rect = CGRectMake(x, y, w, h);
    if (effR > 0.5) {
        CGPathRef path = CGPathCreateWithRoundedRect(rect, effR, effR, NULL);
        CGContextAddPath(ctx, path);
        CGContextStrokePath(ctx);
        CGPathRelease(path);
    } else {
        CGContextStrokeRect(ctx, rect);
    }
    CGContextRestoreGState(ctx);
}

void pn_macos_cg_draw_text(
    float x,
    float y,
    float box_x,
    float box_y,
    float box_w,
    float box_h,
    uint8_t center_x,
    uint8_t center_y,
    const char *text_c,
    const char *font_family_c,
    float font_size,
    uint8_t bold,
    uint8_t r,
    uint8_t g,
    uint8_t b,
    uint8_t a
) {
    if (!text_c || !text_c[0]) return;
    @autoreleasepool {
        NSString *str = [NSString stringWithUTF8String:text_c];
        if (!str.length) return;
        NSFont *font = pn_resolve_nsfont(font_size, bold != 0, font_family_c);
        NSColor *color = [NSColor colorWithSRGBRed:r / 255.0 green:g / 255.0 blue:b / 255.0 alpha:a / 255.0];
        NSDictionary *attrs = @{
            NSFontAttributeName : font,
            NSForegroundColorAttributeName : color,
        };
        NSSize sz = [str sizeWithAttributes:attrs];
        CGFloat drawX = (center_x && box_w > 0.0f) ? (box_x + (box_w - sz.width) * 0.5) : x;
        CGFloat drawY = (center_y && box_h > 0.0f) ? (box_y + (box_h - sz.height) * 0.5) : y;
        [str drawAtPoint:NSMakePoint(drawX, drawY) withAttributes:attrs];
    }
}

void pn_macos_cg_push_clip(void *cg_ctx_ptr, float x, float y, float w, float h) {
    CGContextRef ctx = (CGContextRef)cg_ctx_ptr;
    if (!ctx) return;
    CGContextSaveGState(ctx);
    CGContextClipToRect(ctx, CGRectMake(x, y, fmax(0.0f, w), fmax(0.0f, h)));
}

void pn_macos_cg_pop_clip(void *cg_ctx_ptr) {
    CGContextRef ctx = (CGContextRef)cg_ctx_ptr;
    if (!ctx) return;
    CGContextRestoreGState(ctx);
}

void pn_macos_cg_fill_circle(
    void *cg_ctx_ptr,
    float cx,
    float cy,
    float rad,
    uint8_t r,
    uint8_t g,
    uint8_t b,
    uint8_t a
) {
    CGContextRef ctx = (CGContextRef)cg_ctx_ptr;
    if (!ctx || rad <= 0.0f) return;
    CGContextSaveGState(ctx);
    CGContextSetRGBFillColor(ctx, r / 255.0, g / 255.0, b / 255.0, a / 255.0);
    CGContextFillEllipseInRect(ctx, CGRectMake(cx - rad, cy - rad, rad * 2.0f, rad * 2.0f));
    CGContextRestoreGState(ctx);
}

void pn_macos_cg_stroke_circle(
    void *cg_ctx_ptr,
    float cx,
    float cy,
    float rad,
    float stroke_w,
    uint8_t r,
    uint8_t g,
    uint8_t b,
    uint8_t a
) {
    CGContextRef ctx = (CGContextRef)cg_ctx_ptr;
    if (!ctx || rad <= 0.0f) return;
    CGContextSaveGState(ctx);
    CGContextSetRGBStrokeColor(ctx, r / 255.0, g / 255.0, b / 255.0, a / 255.0);
    CGContextSetLineWidth(ctx, fmax(1.0, (CGFloat)stroke_w));
    CGContextStrokeEllipseInRect(ctx, CGRectMake(cx - rad, cy - rad, rad * 2.0f, rad * 2.0f));
    CGContextRestoreGState(ctx);
}

void pn_macos_cg_draw_line(
    void *cg_ctx_ptr,
    float x1,
    float y1,
    float x2,
    float y2,
    float stroke_w,
    uint8_t r,
    uint8_t g,
    uint8_t b,
    uint8_t a
) {
    CGContextRef ctx = (CGContextRef)cg_ctx_ptr;
    if (!ctx) return;
    CGContextSaveGState(ctx);
    CGContextSetRGBStrokeColor(ctx, r / 255.0, g / 255.0, b / 255.0, a / 255.0);
    CGContextSetLineWidth(ctx, fmax(1.0, (CGFloat)stroke_w));
    CGContextMoveToPoint(ctx, x1, y1);
    CGContextAddLineToPoint(ctx, x2, y2);
    CGContextStrokePath(ctx);
    CGContextRestoreGState(ctx);
}

void pn_macos_cg_draw_polyline(
    void *cg_ctx_ptr,
    const float *xs,
    const float *ys,
    size_t count,
    bool closed,
    bool has_fill,
    uint8_t fr,
    uint8_t fg,
    uint8_t fb,
    uint8_t fa,
    bool has_stroke,
    float stroke_w,
    uint8_t sr,
    uint8_t sg,
    uint8_t sb,
    uint8_t sa
) {
    CGContextRef ctx = (CGContextRef)cg_ctx_ptr;
    if (!ctx || !xs || !ys || count < 2) return;
    CGMutablePathRef path = CGPathCreateMutable();
    CGPathMoveToPoint(path, NULL, xs[0], ys[0]);
    for (size_t i = 1; i < count; i++) {
        CGPathAddLineToPoint(path, NULL, xs[i], ys[i]);
    }
    if (closed) {
        CGPathCloseSubpath(path);
    }
    if (has_fill) {
        CGContextSaveGState(ctx);
        CGContextSetRGBFillColor(ctx, fr / 255.0, fg / 255.0, fb / 255.0, fa / 255.0);
        CGContextAddPath(ctx, path);
        CGContextFillPath(ctx);
        CGContextRestoreGState(ctx);
    }
    if (has_stroke) {
        CGContextSaveGState(ctx);
        CGContextSetRGBStrokeColor(ctx, sr / 255.0, sg / 255.0, sb / 255.0, sa / 255.0);
        CGContextSetLineWidth(ctx, fmax(1.0, (CGFloat)stroke_w));
        CGContextAddPath(ctx, path);
        CGContextStrokePath(ctx);
        CGContextRestoreGState(ctx);
    }
    CGPathRelease(path);
}

@interface PingNativeMacView : NSView <NSTextInputClient>
@property (nonatomic, assign) PnMacHostCallbacks cb;
@property (nonatomic, strong) NSMutableString *markedText;
@property (nonatomic, assign) NSRange markedRangeValue;
@property (nonatomic, strong) NSCache<NSString *, NSImage *> *imageCache;
@property (nonatomic, strong) NSMutableSet<NSString *> *pendingImages;
@property (nonatomic, assign) BOOL didNotifySmoke;
@property (nonatomic, assign) uint64_t smokeExitMs;
@property (nonatomic, assign) CFAbsoluteTime startSec;
@property (nonatomic, assign) BOOL loggedFirstFrame;
@property (nonatomic, assign) int fpsFramesRemaining;
@property (nonatomic, assign) double fpsTargetEndSec;
@property (nonatomic, assign) CFAbsoluteTime fpsStartSec;
@property (nonatomic, assign) CFAbsoluteTime fpsLastFrameSec;
@property (nonatomic, assign) double fpsAccumDrawMs;
@property (nonatomic, assign) int fpsPresentedCount;
@property (nonatomic, assign) int fpsDroppedCount;
@property (nonatomic, strong) NSMutableArray<NSNumber *> *fpsDrawSamples;
@property (nonatomic, strong) NSArray<NSDictionary *> *accessibilityItems;
@property (nonatomic, strong) NSTimer *reloadTimer;
@property (nonatomic, strong) NSTimer *smokeTimer;
@property (nonatomic, strong) NSTimer *fpsTickTimer;
@end

void pn_macos_set_accessibility_json(void *ns_view_ptr, const char *json_utf8) {
    PingNativeMacView *view = (__bridge PingNativeMacView *)ns_view_ptr;
    if (!view || !json_utf8) return;
    NSData *data = [NSData dataWithBytes:json_utf8 length:strlen(json_utf8)];
    if (!data) return;
    id parsed = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
    if ([parsed isKindOfClass:[NSArray class]]) {
        view.accessibilityItems = (NSArray<NSDictionary *> *)parsed;
    }
}

static NSImage *pn_resolve_image(PingNativeMacView *view, NSString *src) {
    if (!src.length) return nil;
    NSImage *cached = [view.imageCache objectForKey:src];
    if (cached) return cached;

    if (![src hasPrefix:@"http://"] && ![src hasPrefix:@"https://"]) {
        NSString *clean = [src stringByReplacingOccurrencesOfString:@"\\" withString:@"/"];
        while (clean.length > 0) {
            if ([clean hasPrefix:@"/"]) {
                clean = [clean substringFromIndex:1];
            } else if ([clean hasPrefix:@"./"]) {
                clean = [clean substringFromIndex:2];
            } else if ([clean hasPrefix:@"../"]) {
                clean = [clean substringFromIndex:3];
            } else if ([[clean lowercaseString] hasPrefix:@"public/"]) {
                clean = [clean substringFromIndex:7];
            } else {
                break;
            }
        }
        NSMutableArray<NSString *> *candidates = [NSMutableArray array];
        const char *assetRootEnv = getenv("PINGNATIVE_ASSET_ROOT");
        if (assetRootEnv && assetRootEnv[0]) {
            NSString *root = [NSString stringWithUTF8String:assetRootEnv];
            [candidates addObject:[[root stringByAppendingPathComponent:@"public"] stringByAppendingPathComponent:clean]];
            [candidates addObject:[root stringByAppendingPathComponent:clean]];
        }
        NSString *resPath = [NSBundle mainBundle].resourcePath;
        if (resPath.length) {
            [candidates addObject:[[resPath stringByAppendingPathComponent:@"public"] stringByAppendingPathComponent:clean]];
            [candidates addObject:[resPath stringByAppendingPathComponent:clean]];
        }
        NSString *exeDir = [[NSBundle mainBundle].executablePath stringByDeletingLastPathComponent];
        if (exeDir.length) {
            [candidates addObject:[[exeDir stringByAppendingPathComponent:@"public"] stringByAppendingPathComponent:clean]];
        }
        for (NSString *path in candidates) {
            if ([[NSFileManager defaultManager] fileExistsAtPath:path]) {
                NSImage *img = [[NSImage alloc] initWithContentsOfFile:path];
                if (img) {
                    [view.imageCache setObject:img forKey:src];
                    return img;
                }
            }
        }
        return nil;
    }

    if ([view.pendingImages containsObject:src]) return nil;
    NSURL *url = [NSURL URLWithString:src];
    if (!url) return nil;
    [view.pendingImages addObject:src];
    __weak PingNativeMacView *weakView = view;
    [[[NSURLSession sharedSession] dataTaskWithURL:url completionHandler:^(NSData *data, NSURLResponse *resp, NSError *err) {
        (void)resp;
        dispatch_async(dispatch_get_main_queue(), ^{
            PingNativeMacView *strongView = weakView;
            if (!strongView) return;
            [strongView.pendingImages removeObject:src];
            if (!err && data.length > 0) {
                NSImage *img = [[NSImage alloc] initWithData:data];
                if (img) {
                    [strongView.imageCache setObject:img forKey:src];
                    [strongView setNeedsDisplay:YES];
                }
            }
        });
    }] resume];
    return nil;
}

void pn_macos_cg_draw_image(
    void *ns_view_ptr,
    void *cg_ctx_ptr,
    float x,
    float y,
    float w,
    float h,
    float radius,
    const char *src_c
) {
    PingNativeMacView *view = (__bridge PingNativeMacView *)ns_view_ptr;
    CGContextRef ctx = (CGContextRef)cg_ctx_ptr;
    if (!view || !ctx || !src_c) return;
    @autoreleasepool {
        NSString *src = [NSString stringWithUTF8String:src_c];
        NSImage *img = pn_resolve_image(view, src);
        CGRect box = CGRectMake(x, y, w, h);
        CGFloat effR = fmax(0.0, fmin((CGFloat)radius, fmin(w * 0.5, h * 0.5)));
        if (img) {
            CGContextSaveGState(ctx);
            if (effR > 0.5) {
                CGPathRef path = CGPathCreateWithRoundedRect(box, effR, effR, NULL);
                CGContextAddPath(ctx, path);
                CGContextClip(ctx);
                CGPathRelease(path);
            }
            [img drawInRect:NSRectFromCGRect(box)
                   fromRect:NSZeroRect
                  operation:NSCompositingOperationSourceOver
                   fraction:1.0
             respectFlipped:YES
                      hints:nil];
            CGContextRestoreGState(ctx);
        } else {
            pn_macos_cg_fill_rect(cg_ctx_ptr, x, y, w, h, radius, 226, 232, 240, 255);
        }
    }
}

@interface PingNativeWindowDelegate : NSObject <NSWindowDelegate>
@property (nonatomic, weak) PingNativeMacView *hostView;
@end

@implementation PingNativeWindowDelegate
- (void)windowDidResize:(NSNotification *)notification {
    (void)notification;
    PingNativeMacView *v = self.hostView;
    if (!v || !v.cb.on_resize) return;
    CGFloat scale = v.window ? v.window.backingScaleFactor : 2.0;
    v.cb.on_resize(v.cb.ctx, (float)v.bounds.size.width, (float)v.bounds.size.height, (float)scale);
    [v setNeedsDisplay:YES];
}

- (void)windowWillClose:(NSNotification *)notification {
    (void)notification;
    PingNativeMacView *v = self.hostView;
    if (v) {
        [v.reloadTimer invalidate];
        v.reloadTimer = nil;
        [v.smokeTimer invalidate];
        v.smokeTimer = nil;
        if (v.cb.on_destroy && v.cb.ctx) {
            v.cb.on_destroy(v.cb.ctx);
            PnMacHostCallbacks cleared = {0};
            v.cb = cleared;
        }
    }
    [NSApp terminate:nil];
}
@end

@implementation PingNativeMacView

- (instancetype)initWithFrame:(NSRect)frame callbacks:(PnMacHostCallbacks)cb smokeExitMs:(uint64_t)smokeMs {
    self = [super initWithFrame:frame];
    if (self) {
        _cb = cb;
        _markedText = [NSMutableString string];
        _markedRangeValue = NSMakeRange(NSNotFound, 0);
        _imageCache = [[NSCache alloc] init];
        _imageCache.countLimit = 128;
        _pendingImages = [NSMutableSet set];
        _didNotifySmoke = NO;
        _smokeExitMs = smokeMs;
        _startSec = CFAbsoluteTimeGetCurrent();
        _loggedFirstFrame = NO;
    }
    return self;
}

- (BOOL)isFlipped {
    return YES;
}

- (BOOL)acceptsFirstResponder {
    return YES;
}

- (void)viewDidChangeBackingProperties {
    [super viewDidChangeBackingProperties];
    if (self.cb.on_resize && self.cb.ctx) {
        CGFloat scale = self.window ? self.window.backingScaleFactor : 2.0;
        self.cb.on_resize(self.cb.ctx, (float)self.bounds.size.width, (float)self.bounds.size.height, (float)scale);
    }
    [self setNeedsDisplay:YES];
}

- (void)setFrameSize:(NSSize)newSize {
    [super setFrameSize:newSize];
    if (self.cb.on_resize && self.cb.ctx) {
        CGFloat scale = self.window ? self.window.backingScaleFactor : 2.0;
        self.cb.on_resize(self.cb.ctx, (float)newSize.width, (float)newSize.height, (float)scale);
    }
    [self setNeedsDisplay:YES];
}

- (void)drawRect:(NSRect)dirtyRect {
    (void)dirtyRect;
    NSGraphicsContext *nsCtx = [NSGraphicsContext currentContext];
    if (!nsCtx || !self.cb.on_draw || !self.cb.ctx) return;
    CGContextRef cg = [nsCtx CGContext];
    [[NSColor whiteColor] setFill];
    NSRectFill(self.bounds);
    CFAbsoluteTime drawStart = CFAbsoluteTimeGetCurrent();
    self.cb.on_draw(
        self.cb.ctx,
        (void *)cg,
        (__bridge void *)self,
        (float)self.bounds.size.width,
        (float)self.bounds.size.height
    );
    CFAbsoluteTime drawEnd = CFAbsoluteTimeGetCurrent();
    double drawMs = (drawEnd - drawStart) * 1000.0;
    if (!self.loggedFirstFrame) {
        self.loggedFirstFrame = YES;
        const char *perfEnv = getenv("PINGNATIVE_PERF_LOG");
        if (perfEnv && strcmp(perfEnv, "1") == 0) {
            double ttffMs = (drawEnd - self.startSec) * 1000.0;
            fprintf(stderr, "[pingnative-perf] ttff_ms=%.2f first_draw_ms=%.2f\n", ttffMs, drawMs);
        }
        const char *fpsEnv = getenv("PINGNATIVE_PERF_FPS");
        const char *sustainedEnv = getenv("PINGNATIVE_SUSTAINED_SECS");
        int sustainedSecs = sustainedEnv ? atoi(sustainedEnv) : 0;
        if (fpsEnv && strcmp(fpsEnv, "1") == 0) {
            self.fpsStartSec = drawStart;
            self.fpsLastFrameSec = drawEnd;
            self.fpsAccumDrawMs = drawMs;
            self.fpsPresentedCount = 1;
            self.fpsDroppedCount = 0;
            self.fpsDrawSamples = [NSMutableArray arrayWithObject:@(drawMs)];
            if (sustainedSecs > 0) {
                self.fpsTargetEndSec = drawStart + (double)sustainedSecs;
                self.fpsFramesRemaining = -1; // time-bounded sustained run
                __weak PingNativeMacView *weakSelf = self;
                self.fpsTickTimer = [NSTimer scheduledTimerWithTimeInterval:(1.0 / 60.0) repeats:YES block:^(NSTimer *timer) {
                    (void)timer;
                    PingNativeMacView *s = weakSelf;
                    if (s) [s setNeedsDisplay:YES];
                }];
            } else {
                self.fpsFramesRemaining = 20;
            }
        }
    } else if (self.fpsFramesRemaining != 0) {
        double intervalMs = (drawEnd - self.fpsLastFrameSec) * 1000.0;
        self.fpsLastFrameSec = drawEnd;
        self.fpsAccumDrawMs += drawMs;
        self.fpsPresentedCount += 1;
        [self.fpsDrawSamples addObject:@(drawMs)];
        if (drawMs > 16.67 || (self.fpsFramesRemaining < 0 && intervalMs > 25.0)) {
            self.fpsDroppedCount += 1;
        }
        BOOL done = NO;
        if (self.fpsFramesRemaining > 0) {
            self.fpsFramesRemaining -= 1;
            done = (self.fpsFramesRemaining == 0);
        } else if (self.fpsFramesRemaining < 0 && drawEnd >= self.fpsTargetEndSec) {
            self.fpsFramesRemaining = 0;
            done = YES;
        }
        if (done) {
            [self.fpsTickTimer invalidate];
            self.fpsTickTimer = nil;
            double elapsedMs = (drawEnd - self.fpsStartSec) * 1000.0;
            double count = (double)self.fpsPresentedCount;
            double fps = elapsedMs > 0.01 ? (count * 1000.0 / elapsedMs) : 0.0;
            NSArray<NSNumber *> *sorted = [self.fpsDrawSamples sortedArrayUsingSelector:@selector(compare:)];
            NSUInteger sc = sorted.count;
            double p50 = sc > 0 ? sorted[(sc - 1) * 50 / 100].doubleValue : drawMs;
            double p95 = sc > 0 ? sorted[(sc - 1) * 95 / 100].doubleValue : drawMs;
            double p99 = sc > 0 ? sorted[(sc - 1) * 99 / 100].doubleValue : drawMs;
            struct rusage ru;
            memset(&ru, 0, sizeof(ru));
            getrusage(RUSAGE_SELF, &ru);
            double cpuMs = ((double)ru.ru_utime.tv_sec + (double)ru.ru_stime.tv_sec) * 1000.0 +
                           ((double)ru.ru_utime.tv_usec + (double)ru.ru_stime.tv_usec) / 1000.0;
            long rssKib = (long)(ru.ru_maxrss / 1024L);
            fprintf(
                stderr,
                "[pingnative-perf] presented_frames=%d elapsed_ms=%.2f actual_fps=%.2f avg_draw_ms=%.2f p50_draw_ms=%.2f p95_draw_ms=%.2f p99_draw_ms=%.2f dropped_frames=%d cpu_ms=%.2f max_rss_kib=%ld\n",
                self.fpsPresentedCount,
                elapsedMs,
                fps,
                self.fpsAccumDrawMs / fmax(1.0, count),
                p50,
                p95,
                p99,
                self.fpsDroppedCount,
                cpuMs,
                rssKib
            );
            if (self.window) {
                [self.window close];
            } else {
                [NSApp terminate:nil];
            }
            return;
        }
    }
    if (self.fpsFramesRemaining > 0) {
        dispatch_async(dispatch_get_main_queue(), ^{
            [self setNeedsDisplay:YES];
        });
    }
    if (!self.didNotifySmoke && self.smokeExitMs > 0 && self.fpsFramesRemaining == 0) {
        self.didNotifySmoke = YES;
        NSTimeInterval delay = fmax(0.05, ((double)self.smokeExitMs) / 1000.0);
        __weak PingNativeMacView *weakSelf = self;
        self.smokeTimer = [NSTimer scheduledTimerWithTimeInterval:delay repeats:NO block:^(NSTimer *timer) {
            (void)timer;
            PingNativeMacView *strongSelf = weakSelf;
            if (strongSelf && strongSelf.window) {
                [strongSelf.window close];
            } else {
                [NSApp terminate:nil];
            }
        }];
    }
}

- (void)mouseDown:(NSEvent *)event {
    if (!self.cb.on_click || !self.cb.ctx) return;
    NSPoint pt = [self convertPoint:event.locationInWindow fromView:nil];
    if (self.window) {
        [self.window makeFirstResponder:self];
    }
    if (self.cb.on_click(self.cb.ctx, (float)pt.x, (float)pt.y)) {
        [self setNeedsDisplay:YES];
    }
}

- (void)scrollWheel:(NSEvent *)event {
    if (!self.cb.on_scroll || !self.cb.ctx) return;
    CGFloat dy = event.hasPreciseScrollingDeltas ? -event.scrollingDeltaY : (-event.scrollingDeltaY * 48.0);
    if (fabs(dy) > 0.1 && self.cb.on_scroll(self.cb.ctx, (float)dy)) {
        [self setNeedsDisplay:YES];
    }
}

- (void)keyDown:(NSEvent *)event {
    [self interpretKeyEvents:@[event]];
}

- (void)doCommandBySelector:(SEL)selector {
    if (!self.cb.on_key_down || !self.cb.ctx) {
        [super doCommandBySelector:selector];
        return;
    }
    const char *mapped = NULL;
    if (selector == @selector(deleteBackward:)) mapped = "Backspace";
    else if (selector == @selector(deleteForward:)) mapped = "Delete";
    else if (selector == @selector(moveLeft:)) mapped = "ArrowLeft";
    else if (selector == @selector(moveRight:)) mapped = "ArrowRight";
    else if (selector == @selector(moveToBeginningOfLine:) || selector == @selector(moveToBeginningOfDocument:)) mapped = "Home";
    else if (selector == @selector(moveToEndOfLine:) || selector == @selector(moveToEndOfDocument:)) mapped = "End";
    else if (selector == @selector(insertNewline:) || selector == @selector(insertLineBreak:)) mapped = "Enter";
    else if (selector == @selector(insertTab:)) mapped = "Tab";
    else if (selector == @selector(cancelOperation:)) mapped = "Escape";

    if (mapped) {
        if (self.cb.on_key_down(self.cb.ctx, mapped)) {
            [self setNeedsDisplay:YES];
        }
    } else {
        [super doCommandBySelector:selector];
    }
}

- (void)insertText:(id)string replacementRange:(NSRange)replacementRange {
    (void)replacementRange;
    NSString *plain = [string isKindOfClass:[NSAttributedString class]]
        ? [(NSAttributedString *)string string]
        : ([string isKindOfClass:[NSString class]] ? (NSString *)string : @"");
    [self.markedText setString:@""];
    self.markedRangeValue = NSMakeRange(NSNotFound, 0);
    if (!plain.length || !self.cb.on_text_input || !self.cb.ctx) return;
    if (self.cb.on_text_input(self.cb.ctx, [plain UTF8String])) {
        [self setNeedsDisplay:YES];
    }
}

- (void)setMarkedText:(id)string selectedRange:(NSRange)selectedRange replacementRange:(NSRange)replacementRange {
    (void)selectedRange;
    (void)replacementRange;
    NSString *plain = [string isKindOfClass:[NSAttributedString class]]
        ? [(NSAttributedString *)string string]
        : ([string isKindOfClass:[NSString class]] ? (NSString *)string : @"");
    [self.markedText setString:plain];
    self.markedRangeValue = plain.length > 0 ? NSMakeRange(0, plain.length) : NSMakeRange(NSNotFound, 0);
}

- (void)unmarkText {
    [self.markedText setString:@""];
    self.markedRangeValue = NSMakeRange(NSNotFound, 0);
}

- (NSRange)selectedRange {
    return NSMakeRange(0, 0);
}

- (NSRange)markedRange {
    return self.markedRangeValue;
}

- (BOOL)hasMarkedText {
    return self.markedText.length > 0;
}

- (nullable NSAttributedString *)attributedSubstringForProposedRange:(NSRange)proposedRange actualRange:(nullable NSRangePointer)actualRange {
    (void)proposedRange;
    (void)actualRange;
    return nil;
}

- (NSArray<NSAttributedStringKey> *)validAttributesForMarkedText {
    return @[];
}

- (NSRect)firstRectForCharacterRange:(NSRange)range actualRange:(nullable NSRangePointer)actualRange {
    (void)range;
    if (actualRange) *actualRange = NSMakeRange(0, 0);
    NSRect local = NSMakeRect(24.0, 24.0, 1.0, 20.0);
    NSRect winRect = [self convertRect:local toView:nil];
    return self.window ? [self.window convertRectToScreen:winRect] : winRect;
}

- (NSUInteger)characterIndexForPoint:(NSPoint)point {
    (void)point;
    return 0;
}

- (BOOL)isAccessibilityElement {
    return NO;
}

- (NSAccessibilityRole)accessibilityRole {
    return NSAccessibilityGroupRole;
}

- (nullable NSString *)accessibilityLabel {
    return self.window.title ?: @"PingNative";
}

- (nullable NSArray *)accessibilityChildren {
    if (!self.accessibilityItems.count) return @[];
    NSMutableArray *children = [NSMutableArray arrayWithCapacity:self.accessibilityItems.count];
    for (NSDictionary *item in self.accessibilityItems) {
        NSString *name = [item[@"name"] isKindOfClass:[NSString class]] ? item[@"name"] : @"";
        if (!name.length) continue;
        NSString *roleName = [item[@"role"] isKindOfClass:[NSString class]] ? item[@"role"] : @"Text";
        NSAccessibilityRole role = NSAccessibilityStaticTextRole;
        if ([roleName isEqualToString:@"Button"] || [roleName isEqualToString:@"Hyperlink"]) {
            role = NSAccessibilityButtonRole;
        } else if ([roleName isEqualToString:@"Edit"]) {
            role = NSAccessibilityTextFieldRole;
        } else if ([roleName isEqualToString:@"List"]) {
            role = NSAccessibilityListRole;
        } else if ([roleName isEqualToString:@"DataGrid"]) {
            role = NSAccessibilityGridRole;
        } else if ([roleName isEqualToString:@"ListItem"]) {
            role = NSAccessibilityRowRole;
        }
        NSRect local = NSMakeRect(
            [item[@"x"] doubleValue],
            [item[@"y"] doubleValue],
            fmax(1.0, [item[@"w"] doubleValue]),
            fmax(1.0, [item[@"h"] doubleValue])
        );
        NSRect winRect = [self convertRect:local toView:nil];
        NSRect screenRect = self.window ? [self.window convertRectToScreen:winRect] : winRect;
        NSAccessibilityElement *elem = [NSAccessibilityElement accessibilityElementWithRole:role
                                                                                       frame:screenRect
                                                                                       label:name
                                                                                      parent:self];
        [children addObject:elem];
    }
    return children;
}

@end

static void pn_build_app_menu(NSString *appName) {
    NSMenu *menubar = [[NSMenu alloc] init];
    NSMenuItem *appMenuItem = [[NSMenuItem alloc] init];
    [menubar addItem:appMenuItem];
    [NSApp setMainMenu:menubar];

    NSMenu *appMenu = [[NSMenu alloc] initWithTitle:appName];
    NSString *quitTitle = [NSString stringWithFormat:@"Quit %@", appName];
    NSMenuItem *quitItem = [[NSMenuItem alloc] initWithTitle:quitTitle action:@selector(terminate:) keyEquivalent:@"q"];
    [appMenu addItem:quitItem];
    [appMenuItem setSubmenu:appMenu];

    NSMenuItem *winMenuItem = [[NSMenuItem alloc] init];
    [menubar addItem:winMenuItem];
    NSMenu *winMenu = [[NSMenu alloc] initWithTitle:@"Window"];
    [winMenu addItem:[[NSMenuItem alloc] initWithTitle:@"Close" action:@selector(performClose:) keyEquivalent:@"w"]];
    [winMenu addItem:[[NSMenuItem alloc] initWithTitle:@"Minimize" action:@selector(performMiniaturize:) keyEquivalent:@"m"]];
    [winMenuItem setSubmenu:winMenu];
}

static const uint8_t *g_pn_default_icon_png = NULL;
static size_t g_pn_default_icon_png_len = 0;

void pn_macos_set_default_icon_png(const uint8_t *bytes, size_t len) {
    g_pn_default_icon_png = bytes;
    g_pn_default_icon_png_len = len;
}

void pn_macos_run_window(
    const char *title_c,
    int32_t width,
    int32_t height,
    uint64_t smoke_exit_ms,
    PnMacHostCallbacks callbacks
) {
    @autoreleasepool {
        CFAbsoluteTime windowInitStart = CFAbsoluteTimeGetCurrent();
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];

        NSString *title = title_c ? [NSString stringWithUTF8String:title_c] : @"PingNative";
        pn_build_app_menu(title);

        NSImage *dockIcon = nil;
        const char *envIcon = getenv("PINGNATIVE_APP_ICON");
        if (envIcon && envIcon[0]) {
            dockIcon = [[NSImage alloc] initWithContentsOfFile:[NSString stringWithUTF8String:envIcon]];
        }
        if (!dockIcon) {
            NSString *exeDir = [[NSBundle mainBundle].executablePath stringByDeletingLastPathComponent];
            NSArray<NSString *> *cands = @[
                [exeDir stringByAppendingPathComponent:@"app-icon.png"],
                [[exeDir stringByDeletingLastPathComponent] stringByAppendingPathComponent:@"Resources/app-icon.png"]
            ];
            for (NSString *cand in cands) {
                if ([[NSFileManager defaultManager] fileExistsAtPath:cand]) {
                    dockIcon = [[NSImage alloc] initWithContentsOfFile:cand];
                    if (dockIcon) break;
                }
            }
        }
        if (!dockIcon && g_pn_default_icon_png && g_pn_default_icon_png_len > 0) {
            NSData *iconData = [NSData dataWithBytesNoCopy:(void *)g_pn_default_icon_png
                                                    length:g_pn_default_icon_png_len
                                              freeWhenDone:NO];
            if (iconData) {
                dockIcon = [[NSImage alloc] initWithData:iconData];
            }
        }
        if (dockIcon) {
            [NSApp setApplicationIconImage:dockIcon];
        }

        NSRect frame = NSMakeRect(0, 0, (CGFloat)(width > 200 ? width : 960), (CGFloat)(height > 150 ? height : 680));
        NSWindowStyleMask style = NSWindowStyleMaskTitled |
                                  NSWindowStyleMaskClosable |
                                  NSWindowStyleMaskMiniaturizable |
                                  NSWindowStyleMaskResizable;
        NSWindow *window = [[NSWindow alloc] initWithContentRect:frame
                                                       styleMask:style
                                                         backing:NSBackingStoreBuffered
                                                           defer:NO];
        [window setTitle:title];
        [window center];

        PingNativeMacView *view = [[PingNativeMacView alloc] initWithFrame:frame
                                                                 callbacks:callbacks
                                                               smokeExitMs:smoke_exit_ms];
        view.startSec = windowInitStart;
        [view setAutoresizingMask:(NSViewWidthSizable | NSViewHeightSizable)];
        [window setContentView:view];

        PingNativeWindowDelegate *delegate = [[PingNativeWindowDelegate alloc] init];
        delegate.hostView = view;
        [window setDelegate:delegate];

        if (callbacks.on_resize && callbacks.ctx) {
            CGFloat scale = window.backingScaleFactor > 0 ? window.backingScaleFactor : 2.0;
            callbacks.on_resize(callbacks.ctx, (float)frame.size.width, (float)frame.size.height, (float)scale);
        }

        __weak PingNativeMacView *weakView = view;
        view.reloadTimer = [NSTimer scheduledTimerWithTimeInterval:0.25 repeats:YES block:^(NSTimer *timer) {
            (void)timer;
            PingNativeMacView *strongView = weakView;
            if (!strongView || !strongView.cb.on_poll_reload || !strongView.cb.ctx) return;
            if (strongView.cb.on_poll_reload(strongView.cb.ctx)) {
                [strongView setNeedsDisplay:YES];
            }
        }];

        [window makeKeyAndOrderFront:nil];
        [window makeFirstResponder:view];
        [NSApp activateIgnoringOtherApps:YES];
        [NSApp run];
    }
}
