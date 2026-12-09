#import <AVFoundation/AVFoundation.h>
#import <AppKit/AppKit.h>
#import <Contacts/Contacts.h>
#import <CoreBluetooth/CoreBluetooth.h>
#import <CoreLocation/CoreLocation.h>
#import <Foundation/Foundation.h>
#import <IOKit/ps/IOPowerSources.h>
#import <IOKit/ps/IOPSKeys.h>
#import <LocalAuthentication/LocalAuthentication.h>
#import <Network/Network.h>
#import <Security/Security.h>
#import <UserNotifications/UserNotifications.h>
#import <WebKit/WebKit.h>
#include <dispatch/dispatch.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/sysctl.h>

static char *pn_dup_nsstring(NSString *str) {
    if (!str) {
        return NULL;
    }
    const char *utf8 = [str UTF8String];
    if (!utf8) {
        return NULL;
    }
    return strdup(utf8);
}

static void pn_set_err(char **err_out, NSString *msg) {
    if (err_out) {
        *err_out = pn_dup_nsstring(msg ?: @"Unknown macOS error");
    }
}

void pn_macos_free_str(char *ptr) {
    free(ptr);
}

void pn_macos_free_bytes(uint8_t *ptr) {
    free(ptr);
}

static void pn_apply_keychain_scope(NSMutableDictionary *dict, BOOL for_write) {
    NSString *bundleId = [NSBundle mainBundle].bundleIdentifier;
    const char *envGroup = getenv("PINGNATIVE_KEYCHAIN_ACCESS_GROUP");
    if (envGroup && envGroup[0]) {
        NSString *groupStr = [NSString stringWithUTF8String:envGroup];
        if (groupStr.length > 0) {
            dict[(__bridge id)kSecAttrAccessGroup] = groupStr;
        }
    }
    if (for_write) {
        dict[(__bridge id)kSecAttrAccessible] = (__bridge id)kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly;
        if (bundleId.length > 0) {
            dict[(__bridge id)kSecAttrDescription] = bundleId;
        }
    }
}

char *pn_macos_bundle_id(void) {
    @autoreleasepool {
        NSString *bundleId = [NSBundle mainBundle].bundleIdentifier;
        return bundleId.length ? pn_dup_nsstring(bundleId) : NULL;
    }
}

int32_t pn_macos_keychain_set(
    const char *service_c,
    const char *account_c,
    const uint8_t *data_ptr,
    size_t data_len,
    char **err_out
) {
    if (!service_c || !account_c) {
        pn_set_err(err_out, @"INVALID_ARGUMENT: Keychain service/account missing");
        return -1;
    }
    @autoreleasepool {
        NSString *service = [NSString stringWithUTF8String:service_c];
        NSString *account = [NSString stringWithUTF8String:account_c];
        if (!service.length || !account.length) {
            pn_set_err(err_out, @"INVALID_ARGUMENT: Keychain key must not be empty");
            return -1;
        }
        NSData *valueData = data_ptr && data_len > 0
            ? [NSData dataWithBytes:data_ptr length:data_len]
            : [NSData data];

        NSMutableDictionary *query = [@{
            (__bridge id)kSecClass : (__bridge id)kSecClassGenericPassword,
            (__bridge id)kSecAttrService : service,
            (__bridge id)kSecAttrAccount : account,
        } mutableCopy];
        pn_apply_keychain_scope(query, NO);
        NSDictionary *updateAttrs = @{
            (__bridge id)kSecValueData : valueData,
            (__bridge id)kSecAttrAccessible : (__bridge id)kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        };
        OSStatus status = SecItemUpdate((__bridge CFDictionaryRef)query, (__bridge CFDictionaryRef)updateAttrs);
        if (status == errSecItemNotFound) {
            NSMutableDictionary *insert = [query mutableCopy];
            insert[(__bridge id)kSecValueData] = valueData;
            pn_apply_keychain_scope(insert, YES);
            status = SecItemAdd((__bridge CFDictionaryRef)insert, NULL);
        }
        if (status != errSecSuccess) {
            pn_set_err(err_out, [NSString stringWithFormat:@"HARDWARE_ERROR: Keychain write OSStatus %d", (int)status]);
            return -1;
        }
        return 0;
    }
}

uint8_t *pn_macos_keychain_get(
    const char *service_c,
    const char *account_c,
    size_t *out_len,
    int32_t *out_found,
    char **err_out
) {
    if (out_len) *out_len = 0;
    if (out_found) *out_found = 0;
    if (!service_c || !account_c) {
        pn_set_err(err_out, @"INVALID_ARGUMENT: Keychain service/account missing");
        return NULL;
    }
    @autoreleasepool {
        NSString *service = [NSString stringWithUTF8String:service_c];
        NSString *account = [NSString stringWithUTF8String:account_c];
        NSMutableDictionary *query = [@{
            (__bridge id)kSecClass : (__bridge id)kSecClassGenericPassword,
            (__bridge id)kSecAttrService : service,
            (__bridge id)kSecAttrAccount : account,
            (__bridge id)kSecReturnData : @YES,
            (__bridge id)kSecMatchLimit : (__bridge id)kSecMatchLimitOne,
        } mutableCopy];
        pn_apply_keychain_scope(query, NO);
        CFTypeRef result = NULL;
        OSStatus status = SecItemCopyMatching((__bridge CFDictionaryRef)query, &result);
        if (status == errSecItemNotFound) {
            return NULL;
        }
        if (status != errSecSuccess) {
            if (result) CFRelease(result);
            pn_set_err(err_out, [NSString stringWithFormat:@"HARDWARE_ERROR: Keychain read OSStatus %d", (int)status]);
            return NULL;
        }
        NSData *data = (__bridge_transfer NSData *)result;
        if (out_found) *out_found = 1;
        size_t len = (size_t)data.length;
        if (out_len) *out_len = len;
        uint8_t *buf = (uint8_t *)malloc(len > 0 ? len : 1);
        if (!buf) {
            pn_set_err(err_out, @"HARDWARE_ERROR: Out of memory reading Keychain item");
            return NULL;
        }
        if (len > 0) {
            memcpy(buf, data.bytes, len);
        }
        return buf;
    }
}

int32_t pn_macos_keychain_has(const char *service_c, const char *account_c) {
    if (!service_c || !account_c) return 0;
    @autoreleasepool {
        NSString *service = [NSString stringWithUTF8String:service_c];
        NSString *account = [NSString stringWithUTF8String:account_c];
        if (!service.length || !account.length) return 0;
        NSMutableDictionary *query = [@{
            (__bridge id)kSecClass : (__bridge id)kSecClassGenericPassword,
            (__bridge id)kSecAttrService : service,
            (__bridge id)kSecAttrAccount : account,
            (__bridge id)kSecMatchLimit : (__bridge id)kSecMatchLimitOne,
        } mutableCopy];
        pn_apply_keychain_scope(query, NO);
        OSStatus status = SecItemCopyMatching((__bridge CFDictionaryRef)query, NULL);
        return status == errSecSuccess ? 1 : 0;
    }
}

int32_t pn_macos_keychain_remove(const char *service_c, const char *account_c, char **err_out) {
    if (!service_c || !account_c) return 0;
    @autoreleasepool {
        NSString *service = [NSString stringWithUTF8String:service_c];
        NSString *account = [NSString stringWithUTF8String:account_c];
        NSMutableDictionary *query = [@{
            (__bridge id)kSecClass : (__bridge id)kSecClassGenericPassword,
            (__bridge id)kSecAttrService : service,
            (__bridge id)kSecAttrAccount : account,
        } mutableCopy];
        pn_apply_keychain_scope(query, NO);
        OSStatus status = SecItemDelete((__bridge CFDictionaryRef)query);
        if (status == errSecSuccess || status == errSecItemNotFound) {
            return 0;
        }
        pn_set_err(err_out, [NSString stringWithFormat:@"HARDWARE_ERROR: Keychain remove OSStatus %d", (int)status]);
        return -1;
    }
}

int32_t pn_macos_keychain_clear(const char *service_c, char **err_out) {
    if (!service_c) return 0;
    @autoreleasepool {
        NSString *service = [NSString stringWithUTF8String:service_c];
        NSMutableDictionary *query = [@{
            (__bridge id)kSecClass : (__bridge id)kSecClassGenericPassword,
            (__bridge id)kSecAttrService : service,
        } mutableCopy];
        pn_apply_keychain_scope(query, NO);
        OSStatus status = SecItemDelete((__bridge CFDictionaryRef)query);
        if (status == errSecSuccess || status == errSecItemNotFound) {
            return 0;
        }
        pn_set_err(err_out, [NSString stringWithFormat:@"HARDWARE_ERROR: Keychain clear OSStatus %d", (int)status]);
        return -1;
    }
}

uint8_t *pn_macos_urlsession_fetch(
    const char *method_c,
    const char *url_c,
    const char *headers_json_c,
    const uint8_t *body_ptr,
    size_t body_len,
    uint64_t timeout_ms,
    int32_t *out_status,
    size_t *out_len,
    char **err_out
) {
    if (out_status) *out_status = 0;
    if (out_len) *out_len = 0;
    if (!url_c) {
        pn_set_err(err_out, @"INVALID_ARGUMENT: Missing URL");
        return NULL;
    }
    @autoreleasepool {
        NSString *urlStr = [NSString stringWithUTF8String:url_c];
        NSURL *url = urlStr ? [NSURL URLWithString:urlStr] : nil;
        if (!url) {
            pn_set_err(err_out, [NSString stringWithFormat:@"INVALID_ARGUMENT: Invalid URL `%s`", url_c]);
            return NULL;
        }
        NSString *method = method_c && method_c[0]
            ? [[NSString stringWithUTF8String:method_c] uppercaseString]
            : @"GET";
        NSTimeInterval timeoutSec = ((double)(timeout_ms < 100 ? 100 : timeout_ms)) / 1000.0;
        NSMutableURLRequest *req = [NSMutableURLRequest requestWithURL:url
                                                           cachePolicy:NSURLRequestReloadIgnoringLocalCacheData
                                                       timeoutInterval:timeoutSec];
        req.HTTPMethod = method;

        BOOL hasContentType = NO;
        if (headers_json_c && headers_json_c[0]) {
            NSData *hdrData = [NSData dataWithBytes:headers_json_c length:strlen(headers_json_c)];
            id obj = [NSJSONSerialization JSONObjectWithData:hdrData options:0 error:nil];
            if ([obj isKindOfClass:[NSDictionary class]]) {
                NSDictionary *dict = (NSDictionary *)obj;
                for (id k in dict) {
                    if ([k isKindOfClass:[NSString class]]) {
                        NSString *ks = (NSString *)k;
                        NSString *vs = [NSString stringWithFormat:@"%@", dict[k]];
                        if ([[ks lowercaseString] isEqualToString:@"content-type"]) {
                            hasContentType = YES;
                        }
                        [req setValue:vs forHTTPHeaderField:ks];
                    }
                }
            }
        }
        if (body_ptr && body_len > 0) {
            if (!hasContentType) {
                [req setValue:@"application/json" forHTTPHeaderField:@"Content-Type"];
            }
            req.HTTPBody = [NSData dataWithBytes:body_ptr length:body_len];
        }

        NSURLSessionConfiguration *cfg = [NSURLSessionConfiguration ephemeralSessionConfiguration];
        cfg.timeoutIntervalForRequest = timeoutSec;
        cfg.timeoutIntervalForResource = timeoutSec + 5.0;
        NSURLSession *session = [NSURLSession sessionWithConfiguration:cfg];

        __block NSData *respData = nil;
        __block NSURLResponse *respObj = nil;
        __block NSError *respErr = nil;
        dispatch_semaphore_t sem = dispatch_semaphore_create(0);

        NSURLSessionDataTask *task = [session dataTaskWithRequest:req
                                                completionHandler:^(NSData *data, NSURLResponse *response, NSError *error) {
            respData = data;
            respObj = response;
            respErr = error;
            dispatch_semaphore_signal(sem);
        }];
        [task resume];

        int64_t waitNs = (int64_t)((timeoutSec + 2.0) * (double)NSEC_PER_SEC);
        long waited = dispatch_semaphore_wait(sem, dispatch_time(DISPATCH_TIME_NOW, waitNs));
        [session finishTasksAndInvalidate];

        if (waited != 0) {
            [task cancel];
            pn_set_err(err_out, [NSString stringWithFormat:@"TIMEOUT: URLSession request timed out after %llu ms", (unsigned long long)timeout_ms]);
            return NULL;
        }
        if (respErr) {
            NSString *prefix = (respErr.code == NSURLErrorTimedOut) ? @"TIMEOUT" : @"HARDWARE_ERROR";
            pn_set_err(err_out, [NSString stringWithFormat:@"%@: %@", prefix, respErr.localizedDescription]);
            return NULL;
        }
        NSInteger status = 0;
        if ([respObj isKindOfClass:[NSHTTPURLResponse class]]) {
            status = ((NSHTTPURLResponse *)respObj).statusCode;
        }
        if (out_status) *out_status = (int32_t)status;
        size_t len = respData ? (size_t)respData.length : 0;
        if (out_len) *out_len = len;
        uint8_t *buf = (uint8_t *)malloc(len > 0 ? len : 1);
        if (!buf) {
            pn_set_err(err_out, @"HARDWARE_ERROR: Out of memory copying URLSession response");
            return NULL;
        }
        if (len > 0) {
            memcpy(buf, respData.bytes, len);
        }
        return buf;
    }
}

char *pn_macos_clipboard_read(void) {
    @autoreleasepool {
        NSPasteboard *pb = [NSPasteboard generalPasteboard];
        NSString *txt = [pb stringForType:NSPasteboardTypeString];
        return pn_dup_nsstring(txt ?: @"");
    }
}

int32_t pn_macos_clipboard_write(const char *text_c) {
    @autoreleasepool {
        NSString *txt = text_c ? [NSString stringWithUTF8String:text_c] : @"";
        NSPasteboard *pb = [NSPasteboard generalPasteboard];
        [pb clearContents];
        BOOL ok = [pb setString:(txt ?: @"") forType:NSPasteboardTypeString];
        return ok ? 0 : -1;
    }
}

void pn_macos_alert(const char *title_c, const char *msg_c) {
    @autoreleasepool {
        NSString *title = title_c ? [NSString stringWithUTF8String:title_c] : @"PingNative";
        NSString *msg = msg_c ? [NSString stringWithUTF8String:msg_c] : @"";
        void (^showBlock)(void) = ^{
            if (!NSApp) {
                return;
            }
            NSAlert *alert = [[NSAlert alloc] init];
            alert.messageText = title ?: @"PingNative";
            alert.informativeText = msg ?: @"";
            [alert addButtonWithTitle:@"OK"];
            [alert runModal];
        };
        if ([NSThread isMainThread]) {
            showBlock();
        } else if (NSApp) {
            dispatch_sync(dispatch_get_main_queue(), showBlock);
        }
    }
}

char *pn_macos_pick_file(int32_t is_save) {
    @autoreleasepool {
        if (!NSApp) {
            return NULL;
        }
        __block char *selected = NULL;
        void (^pickBlock)(void) = ^{
            if (is_save) {
                NSSavePanel *panel = [NSSavePanel savePanel];
                if ([panel runModal] == NSModalResponseOK && panel.URL) {
                    selected = pn_dup_nsstring(panel.URL.path);
                }
            } else {
                NSOpenPanel *panel = [NSOpenPanel openPanel];
                panel.canChooseFiles = YES;
                panel.canChooseDirectories = NO;
                panel.allowsMultipleSelection = NO;
                if ([panel runModal] == NSModalResponseOK && panel.URL) {
                    selected = pn_dup_nsstring(panel.URL.path);
                }
            }
        };
        if ([NSThread isMainThread]) {
            pickBlock();
        } else {
            dispatch_sync(dispatch_get_main_queue(), pickBlock);
        }
        return selected;
    }
}

int32_t pn_macos_battery_status(double *out_pct, bool *out_charging) {
    if (out_pct) *out_pct = 1.0;
    if (out_charging) *out_charging = true;
    @autoreleasepool {
        CFTypeRef blob = IOPSCopyPowerSourcesInfo();
        if (!blob) return 0;
        CFArrayRef sources = IOPSCopyPowerSourcesList(blob);
        if (!sources) {
            CFRelease(blob);
            return 0;
        }
        CFIndex count = CFArrayGetCount(sources);
        int32_t found = 0;
        for (CFIndex i = 0; i < count; i++) {
            CFDictionaryRef desc = IOPSGetPowerSourceDescription(blob, CFArrayGetValueAtIndex(sources, i));
            if (!desc) continue;
            NSDictionary *dict = (__bridge NSDictionary *)desc;
            NSNumber *cur = dict[@kIOPSCurrentCapacityKey];
            NSNumber *max = dict[@kIOPSMaxCapacityKey];
            NSString *state = dict[@kIOPSPowerSourceStateKey];
            NSNumber *isCharging = dict[@kIOPSIsChargingKey];
            if (cur && max && max.doubleValue > 0.0) {
                if (out_pct) {
                    double pct = cur.doubleValue / max.doubleValue;
                    if (pct < 0.0) pct = 0.0;
                    if (pct > 1.0) pct = 1.0;
                    *out_pct = pct;
                }
                if (out_charging) {
                    BOOL chg = (isCharging && isCharging.boolValue) ||
                               (state && [state isEqualToString:@kIOPSACPowerValue]);
                    *out_charging = chg ? true : false;
                }
                found = 1;
                break;
            }
        }
        CFRelease(sources);
        CFRelease(blob);
        return found;
    }
}

static nw_path_monitor_t g_pn_monitor = nil;
static dispatch_queue_t g_pn_net_queue = nil;
static BOOL g_pn_net_connected = YES;
static char g_pn_net_type[32] = "wifi";

static void pn_update_nw_path(nw_path_t path) {
    if (!path) return;
    nw_path_status_t st = nw_path_get_status(path);
    BOOL conn = (st == nw_path_status_satisfied);
    g_pn_net_connected = conn;
    const char *kind = "none";
    if (conn) {
        if (nw_path_uses_interface_type(path, nw_interface_type_wifi)) {
            kind = "wifi";
        } else if (nw_path_uses_interface_type(path, nw_interface_type_wired)) {
            kind = "ethernet";
        } else if (nw_path_uses_interface_type(path, nw_interface_type_cellular)) {
            kind = "cellular";
        } else {
            kind = "other";
        }
    }
    strlcpy(g_pn_net_type, kind, sizeof(g_pn_net_type));
}

static void pn_ensure_network_monitor(void) {
    static dispatch_once_t onceToken;
    dispatch_once(&onceToken, ^{
        g_pn_net_queue = dispatch_queue_create("dev.pingnative.nwmonitor", DISPATCH_QUEUE_SERIAL);
        g_pn_monitor = nw_path_monitor_create();
        nw_path_monitor_set_queue(g_pn_monitor, g_pn_net_queue);
        nw_path_monitor_set_update_handler(g_pn_monitor, ^(nw_path_t path) {
            pn_update_nw_path(path);
        });
        nw_path_monitor_start(g_pn_monitor);
    });
}

char *pn_macos_network_status(bool *out_connected) {
    pn_ensure_network_monitor();
    if (out_connected) {
        *out_connected = g_pn_net_connected ? true : false;
    }
    return strdup(g_pn_net_type);
}

char *pn_macos_os_version(void) {
    @autoreleasepool {
        NSOperatingSystemVersion v = [NSProcessInfo processInfo].operatingSystemVersion;
        NSString *s = [NSString stringWithFormat:@"%ld.%ld.%ld",
                       (long)v.majorVersion, (long)v.minorVersion, (long)v.patchVersion];
        return pn_dup_nsstring(s);
    }
}

char *pn_macos_device_model(void) {
    char buf[128] = {0};
    size_t sz = sizeof(buf) - 1;
    if (sysctlbyname("hw.model", buf, &sz, NULL, 0) == 0 && buf[0] != '\0') {
        return strdup(buf);
    }
    return strdup("Mac");
}

int32_t pn_macos_notify(const char *title_c, const char *body_c, char **err_out) {
    @autoreleasepool {
        if (![NSBundle mainBundle].bundleIdentifier) {
            pn_set_err(err_out, @"UNAVAILABLE: UserNotifications requires a bundled macOS .app");
            return -1;
        }
        NSString *title = title_c ? [NSString stringWithUTF8String:title_c] : @"PingNative";
        NSString *body = body_c ? [NSString stringWithUTF8String:body_c] : @"";
        UNUserNotificationCenter *center = [UNUserNotificationCenter currentNotificationCenter];
        [center requestAuthorizationWithOptions:(UNAuthorizationOptionAlert | UNAuthorizationOptionSound)
                              completionHandler:^(BOOL granted, NSError * _Nullable error) {
            if (!granted || error) {
                return;
            }
            UNMutableNotificationContent *content = [[UNMutableNotificationContent alloc] init];
            content.title = title ?: @"PingNative";
            content.body = body ?: @"";
            NSString *ident = [[NSUUID UUID] UUIDString];
            UNNotificationRequest *req = [UNNotificationRequest requestWithIdentifier:ident
                                                                              content:content
                                                                              trigger:nil];
            [center addNotificationRequest:req withCompletionHandler:nil];
        }];
        return 0;
    }
}

static NSString *pn_json_serialize(id obj) {
    if (!obj) return @"{}";
    NSData *data = [NSJSONSerialization dataWithJSONObject:obj options:0 error:nil];
    if (!data) return @"{}";
    NSString *s = [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
    return s ?: @"{}";
}

char *pn_macos_pick_files(int32_t mode) {
    @autoreleasepool {
        if (!NSApp) {
            return NULL;
        }
        __block char *selected = NULL;
        void (^pickBlock)(void) = ^{
            if (mode == 1) {
                NSSavePanel *panel = [NSSavePanel savePanel];
                if ([panel runModal] == NSModalResponseOK && panel.URL) {
                    selected = pn_dup_nsstring(panel.URL.path);
                }
            } else if (mode == 2) {
                NSOpenPanel *panel = [NSOpenPanel openPanel];
                panel.canChooseFiles = YES;
                panel.canChooseDirectories = NO;
                panel.allowsMultipleSelection = YES;
                if ([panel runModal] == NSModalResponseOK) {
                    NSMutableArray<NSString *> *paths = [NSMutableArray array];
                    for (NSURL *u in panel.URLs) {
                        if (u.path.length) [paths addObject:u.path];
                    }
                    selected = pn_dup_nsstring(pn_json_serialize(paths));
                }
            } else if (mode == 3) {
                NSOpenPanel *panel = [NSOpenPanel openPanel];
                panel.canChooseFiles = NO;
                panel.canChooseDirectories = YES;
                panel.allowsMultipleSelection = NO;
                if ([panel runModal] == NSModalResponseOK && panel.URL) {
                    selected = pn_dup_nsstring(panel.URL.path);
                }
            } else {
                NSOpenPanel *panel = [NSOpenPanel openPanel];
                panel.canChooseFiles = YES;
                panel.canChooseDirectories = NO;
                panel.allowsMultipleSelection = NO;
                if ([panel runModal] == NSModalResponseOK && panel.URL) {
                    selected = pn_dup_nsstring(panel.URL.path);
                }
            }
        };
        if ([NSThread isMainThread]) {
            pickBlock();
        } else {
            dispatch_sync(dispatch_get_main_queue(), pickBlock);
        }
        return selected;
    }
}

int32_t pn_macos_share(const char *text_c, const char *url_c, char **err_out) {
    @autoreleasepool {
        if (!NSApp) {
            pn_set_err(err_out, @"UNAVAILABLE: System share sheet requires an active macOS GUI window");
            return -1;
        }
        NSMutableArray *items = [NSMutableArray array];
        if (text_c && text_c[0]) {
            NSString *t = [NSString stringWithUTF8String:text_c];
            if (t.length) [items addObject:t];
        }
        if (url_c && url_c[0]) {
            NSString *us = [NSString stringWithUTF8String:url_c];
            NSURL *u = us.length ? [NSURL URLWithString:us] : nil;
            if (u) [items addObject:u];
        }
        if (items.count == 0) {
            pn_set_err(err_out, @"INVALID_ARGUMENT: Nothing to share");
            return -1;
        }
        __block BOOL launched = NO;
        void (^shareBlock)(void) = ^{
            NSWindow *win = NSApp.keyWindow ?: NSApp.mainWindow;
            NSView *anchor = win.contentView;
            if (!anchor) return;
            NSSharingServicePicker *picker = [[NSSharingServicePicker alloc] initWithItems:items];
            NSRect rect = NSMakeRect(NSMidX(anchor.bounds), NSMidY(anchor.bounds), 1, 1);
            [picker showRelativeToRect:rect ofView:anchor preferredEdge:NSRectEdgeMinY];
            launched = YES;
        };
        if ([NSThread isMainThread]) {
            shareBlock();
        } else {
            dispatch_sync(dispatch_get_main_queue(), shareBlock);
        }
        if (!launched) {
            pn_set_err(err_out, @"UNAVAILABLE: No active macOS window view for share sheet");
            return -1;
        }
        return 0;
    }
}

/* ---------------- Permission Checks (OS TCC) ---------------- */
/* Returns: 0=unavailable, 1=prompt, 2=granted, 3=denied */
int32_t pn_macos_permission_status(const char *perm_c) {
    if (!perm_c) return 0;
    @autoreleasepool {
        NSString *p = [[NSString stringWithUTF8String:perm_c] lowercaseString];
        if ([p isEqualToString:@"camera"]) {
            AVAuthorizationStatus st = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeVideo];
            if (st == AVAuthorizationStatusAuthorized) return 2;
            if (st == AVAuthorizationStatusDenied || st == AVAuthorizationStatusRestricted) return 3;
            return 1;
        }
        if ([p isEqualToString:@"microphone"] || [p isEqualToString:@"audiorecorder"]) {
            AVAuthorizationStatus st = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio];
            if (st == AVAuthorizationStatusAuthorized) return 2;
            if (st == AVAuthorizationStatusDenied || st == AVAuthorizationStatusRestricted) return 3;
            return 1;
        }
        if ([p isEqualToString:@"location"] || [p isEqualToString:@"geolocation"]) {
            if (![CLLocationManager locationServicesEnabled]) return 0;
            CLLocationManager *mgr = [[CLLocationManager alloc] init];
            CLAuthorizationStatus st = mgr.authorizationStatus;
            if (st == kCLAuthorizationStatusAuthorizedAlways) return 2;
            if (st == kCLAuthorizationStatusDenied || st == kCLAuthorizationStatusRestricted) return 3;
            return 1;
        }
        if ([p isEqualToString:@"bluetooth"] || [p isEqualToString:@"bluetoothle"]) {
            CBManagerAuthorization auth = [CBCentralManager authorization];
            if (auth == CBManagerAuthorizationAllowedAlways) return 2;
            if (auth == CBManagerAuthorizationDenied || auth == CBManagerAuthorizationRestricted) return 3;
            return 1;
        }
        if ([p isEqualToString:@"contacts"]) {
            CNAuthorizationStatus st = [CNContactStore authorizationStatusForEntityType:CNEntityTypeContacts];
            if (st == CNAuthorizationStatusAuthorized) return 2;
            if (st == CNAuthorizationStatusDenied || st == CNAuthorizationStatusRestricted) return 3;
            return 1;
        }
        if ([p isEqualToString:@"notifications"] || [p isEqualToString:@"localnotifications"]) {
            if (![NSBundle mainBundle].bundleIdentifier) return 0;
            __block int32_t res = 1;
            dispatch_semaphore_t sem = dispatch_semaphore_create(0);
            [[UNUserNotificationCenter currentNotificationCenter] getNotificationSettingsWithCompletionHandler:^(UNNotificationSettings *settings) {
                if (settings.authorizationStatus == UNAuthorizationStatusAuthorized ||
                    settings.authorizationStatus == UNAuthorizationStatusProvisional) {
                    res = 2;
                } else if (settings.authorizationStatus == UNAuthorizationStatusDenied) {
                    res = 3;
                } else {
                    res = 1;
                }
                dispatch_semaphore_signal(sem);
            }];
            dispatch_semaphore_wait(sem, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(1.0 * NSEC_PER_SEC)));
            return res;
        }
        if ([p isEqualToString:@"biometrics"] || [p isEqualToString:@"touchid"] || [p isEqualToString:@"faceid"]) {
            LAContext *ctx = [[LAContext alloc] init];
            NSError *err = nil;
            if ([ctx canEvaluatePolicy:LAPolicyDeviceOwnerAuthenticationWithBiometrics error:&err]) {
                return 2;
            }
            if (err && err.code == LAErrorBiometryNotEnrolled) return 1;
            return 0;
        }
        return 0;
    }
}

/* ---------------- Biometrics (LocalAuthentication) ---------------- */

char *pn_macos_biometrics_type(void) {
    @autoreleasepool {
        LAContext *ctx = [[LAContext alloc] init];
        NSError *err = nil;
        if (![ctx canEvaluatePolicy:LAPolicyDeviceOwnerAuthenticationWithBiometrics error:&err]) {
            return strdup("none");
        }
        if (ctx.biometryType == LABiometryTypeTouchID) return strdup("touchID");
        if (ctx.biometryType == LABiometryTypeFaceID) return strdup("faceID");
        return strdup("none");
    }
}

int32_t pn_macos_biometrics_authenticate(const char *reason_c, char **err_out) {
    @autoreleasepool {
        if (!NSApp) {
            pn_set_err(err_out, @"UNAVAILABLE: Biometric prompt requires an interactive macOS GUI app session");
            return -1;
        }
        LAContext *ctx = [[LAContext alloc] init];
        NSError *availErr = nil;
        if (![ctx canEvaluatePolicy:LAPolicyDeviceOwnerAuthenticationWithBiometrics error:&availErr]) {
            pn_set_err(err_out, [NSString stringWithFormat:@"UNAVAILABLE: %@", availErr.localizedDescription ?: @"Biometrics unavailable on this Mac"]);
            return -1;
        }
        NSString *reason = (reason_c && reason_c[0]) ? [NSString stringWithUTF8String:reason_c] : @"Authenticate to continue";
        __block BOOL ok = NO;
        __block NSError *authErr = nil;
        dispatch_semaphore_t sem = dispatch_semaphore_create(0);
        [ctx evaluatePolicy:LAPolicyDeviceOwnerAuthenticationWithBiometrics
            localizedReason:reason
                      reply:^(BOOL success, NSError * _Nullable error) {
            ok = success;
            authErr = error;
            dispatch_semaphore_signal(sem);
        }];
        long waited = dispatch_semaphore_wait(sem, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(30.0 * NSEC_PER_SEC)));
        if (waited != 0) {
            [ctx invalidate];
            pn_set_err(err_out, @"TIMEOUT: Biometric authentication timed out");
            return -1;
        }
        if (!ok) {
            NSInteger code = authErr ? authErr.code : 0;
            NSString *prefix = (code == LAErrorUserCancel || code == LAErrorAppCancel || code == LAErrorSystemCancel)
                ? @"CANCELLED"
                : @"PERMISSION_DENIED";
            pn_set_err(err_out, [NSString stringWithFormat:@"%@: %@", prefix, authErr.localizedDescription ?: @"Biometric verification failed"]);
            return -1;
        }
        return 0;
    }
}

/* ---------------- Camera, Microphone, AudioPlayer (AVFoundation) ---------------- */

int32_t pn_macos_camera_has_flash(void) {
    @autoreleasepool {
        AVCaptureDeviceDiscoverySession *session = [AVCaptureDeviceDiscoverySession
            discoverySessionWithDeviceTypes:@[AVCaptureDeviceTypeBuiltInWideAngleCamera]
                                  mediaType:AVMediaTypeVideo
                                   position:AVCaptureDevicePositionUnspecified];
        for (AVCaptureDevice *dev in session.devices) {
            if (dev.hasFlash || dev.hasTorch) return 1;
        }
        return 0;
    }
}

@interface PnMacPhotoCaptureDelegate : NSObject <AVCapturePhotoCaptureDelegate>
@property (nonatomic, copy) NSString *outPath;
@property (nonatomic, strong) NSError *captureErr;
@property (nonatomic, assign) BOOL finished;
@property (nonatomic, strong) dispatch_semaphore_t sem;
@end

@implementation PnMacPhotoCaptureDelegate
- (void)captureOutput:(AVCapturePhotoOutput *)output didFinishProcessingPhoto:(AVCapturePhoto *)photo error:(nullable NSError *)error {
    (void)output;
    if (error) {
        self.captureErr = error;
    } else if (photo) {
        NSData *jpeg = [photo fileDataRepresentation];
        if (jpeg && self.outPath) {
            NSError *writeErr = nil;
            if (![jpeg writeToFile:self.outPath options:NSDataWritingAtomic error:&writeErr]) {
                self.captureErr = writeErr;
            } else {
                self.finished = YES;
            }
        }
    }
    if (self.sem) dispatch_semaphore_signal(self.sem);
}
@end

char *pn_macos_camera_capture(const char *dest_path_c, char **err_out) {
    @autoreleasepool {
        AVAuthorizationStatus st = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeVideo];
        if (st == AVAuthorizationStatusDenied || st == AVAuthorizationStatusRestricted) {
            pn_set_err(err_out, @"PERMISSION_DENIED: macOS Camera permission denied in System Settings");
            return NULL;
        }
        if (st == AVAuthorizationStatusNotDetermined) {
            if (!NSApp) {
                pn_set_err(err_out, @"PERMISSION_DENIED: Camera permission not yet granted");
                return NULL;
            }
            __block BOOL granted = NO;
            dispatch_semaphore_t psem = dispatch_semaphore_create(0);
            [AVCaptureDevice requestAccessForMediaType:AVMediaTypeVideo completionHandler:^(BOOL g) {
                granted = g;
                dispatch_semaphore_signal(psem);
            }];
            dispatch_semaphore_wait(psem, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(15.0 * NSEC_PER_SEC)));
            if (!granted) {
                pn_set_err(err_out, @"PERMISSION_DENIED: User declined macOS Camera access");
                return NULL;
            }
        }
        AVCaptureDeviceDiscoverySession *disc = [AVCaptureDeviceDiscoverySession
            discoverySessionWithDeviceTypes:@[AVCaptureDeviceTypeBuiltInWideAngleCamera]
                                  mediaType:AVMediaTypeVideo
                                   position:AVCaptureDevicePositionUnspecified];
        AVCaptureDevice *device = disc.devices.firstObject;
        if (!device) {
            pn_set_err(err_out, @"UNAVAILABLE: No video capture camera available on this Mac");
            return NULL;
        }
        NSError *inputErr = nil;
        AVCaptureDeviceInput *input = [AVCaptureDeviceInput deviceInputWithDevice:device error:&inputErr];
        if (!input || inputErr) {
            pn_set_err(err_out, [NSString stringWithFormat:@"HARDWARE_ERROR: %@", inputErr.localizedDescription ?: @"Failed opening camera device"]);
            return NULL;
        }
        AVCaptureSession *session = [[AVCaptureSession alloc] init];
        session.sessionPreset = AVCaptureSessionPresetPhoto;
        if (![session canAddInput:input]) {
            pn_set_err(err_out, @"HARDWARE_ERROR: Cannot attach camera input");
            return NULL;
        }
        [session addInput:input];
        AVCapturePhotoOutput *photoOut = [[AVCapturePhotoOutput alloc] init];
        if (![session canAddOutput:photoOut]) {
            pn_set_err(err_out, @"HARDWARE_ERROR: Cannot attach photo capture output");
            return NULL;
        }
        [session addOutput:photoOut];
        NSString *outPath = (dest_path_c && dest_path_c[0])
            ? [NSString stringWithUTF8String:dest_path_c]
            : [NSTemporaryDirectory() stringByAppendingPathComponent:[NSString stringWithFormat:@"pingnative_photo_%@.jpg", [[NSUUID UUID] UUIDString]]];

        [session startRunning];
        PnMacPhotoCaptureDelegate *del = [[PnMacPhotoCaptureDelegate alloc] init];
        del.outPath = outPath;
        del.sem = dispatch_semaphore_create(0);
        AVCapturePhotoSettings *settings = [AVCapturePhotoSettings photoSettings];
        [photoOut capturePhotoWithSettings:settings delegate:del];
        long waited = dispatch_semaphore_wait(del.sem, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(5.0 * NSEC_PER_SEC)));
        [session stopRunning];
        if (waited != 0) {
            pn_set_err(err_out, @"TIMEOUT: Camera capture timed out");
            return NULL;
        }
        if (del.captureErr || !del.finished) {
            pn_set_err(err_out, [NSString stringWithFormat:@"HARDWARE_ERROR: %@", del.captureErr.localizedDescription ?: @"Camera capture failed"]);
            return NULL;
        }
        NSNumber *fileSize = [[NSFileManager defaultManager] attributesOfItemAtPath:outPath error:nil][NSFileSize] ?: @0;
        return pn_dup_nsstring(pn_json_serialize(@{
            @"uri": outPath,
            @"format": @"jpeg",
            @"mimeType": @"image/jpeg",
            @"sizeBytes": fileSize
        }));
    }
}

static id pn_media_lock(void) {
    static NSObject *lock = nil;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ lock = [[NSObject alloc] init]; });
    return lock;
}

static AVAudioRecorder *g_pn_recorder = nil;
static NSString *g_pn_record_path = nil;
static CFAbsoluteTime g_pn_record_start = 0;
static AVAudioPlayer *g_pn_player = nil;

int32_t pn_macos_audio_record_start(const char *path_c, char **err_out) {
    @autoreleasepool {
        AVAuthorizationStatus st = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio];
        if (st == AVAuthorizationStatusDenied || st == AVAuthorizationStatusRestricted) {
            pn_set_err(err_out, @"PERMISSION_DENIED: macOS Microphone permission denied in System Settings");
            return -1;
        }
        if (st == AVAuthorizationStatusNotDetermined) {
            if (!NSApp) {
                pn_set_err(err_out, @"PERMISSION_DENIED: Microphone permission not yet granted");
                return -1;
            }
            __block BOOL granted = NO;
            dispatch_semaphore_t psem = dispatch_semaphore_create(0);
            [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio completionHandler:^(BOOL g) {
                granted = g;
                dispatch_semaphore_signal(psem);
            }];
            dispatch_semaphore_wait(psem, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(15.0 * NSEC_PER_SEC)));
            if (!granted) {
                pn_set_err(err_out, @"PERMISSION_DENIED: User declined macOS Microphone access");
                return -1;
            }
        }
        NSString *outPath = (path_c && path_c[0])
            ? [NSString stringWithUTF8String:path_c]
            : [NSTemporaryDirectory() stringByAppendingPathComponent:[NSString stringWithFormat:@"pingnative_rec_%@.m4a", [[NSUUID UUID] UUIDString]]];
        NSURL *url = [NSURL fileURLWithPath:outPath];
        NSDictionary *settings = @{
            AVFormatIDKey: @(kAudioFormatMPEG4AAC),
            AVSampleRateKey: @44100.0,
            AVNumberOfChannelsKey: @1,
            AVEncoderAudioQualityKey: @(AVAudioQualityMedium)
        };
        @synchronized(pn_media_lock()) {
            if (g_pn_recorder.isRecording) {
                [g_pn_recorder stop];
            }
            NSError *err = nil;
            AVAudioRecorder *rec = [[AVAudioRecorder alloc] initWithURL:url settings:settings error:&err];
            if (!rec || err || ![rec prepareToRecord] || ![rec record]) {
                pn_set_err(err_out, [NSString stringWithFormat:@"HARDWARE_ERROR: %@", err.localizedDescription ?: @"Failed starting audio recorder"]);
                return -1;
            }
            g_pn_recorder = rec;
            g_pn_record_path = outPath;
            g_pn_record_start = CFAbsoluteTimeGetCurrent();
        }
        return 0;
    }
}

char *pn_macos_audio_record_stop(char **err_out) {
    @autoreleasepool {
        @synchronized(pn_media_lock()) {
            if (!g_pn_recorder) {
                pn_set_err(err_out, @"INVALID_ARGUMENT: No active microphone recording");
                return NULL;
            }
            [g_pn_recorder stop];
            double durationMs = (CFAbsoluteTimeGetCurrent() - g_pn_record_start) * 1000.0;
            NSString *path = g_pn_record_path ?: @"";
            NSNumber *sz = [[NSFileManager defaultManager] attributesOfItemAtPath:path error:nil][NSFileSize] ?: @0;
            g_pn_recorder = nil;
            g_pn_record_path = nil;
            return pn_dup_nsstring(pn_json_serialize(@{
                @"uri": path,
                @"durationMs": @((long long)(durationMs > 0 ? durationMs : 0)),
                @"mimeType": @"audio/mp4",
                @"sizeBytes": sz
            }));
        }
    }
}

int32_t pn_macos_audio_play(const char *path_or_url_c, double volume, char **err_out) {
    @autoreleasepool {
        @synchronized(pn_media_lock()) {
            if (!path_or_url_c || !path_or_url_c[0]) {
                if (g_pn_player) {
                    [g_pn_player play];
                    return 0;
                }
                pn_set_err(err_out, @"INVALID_ARGUMENT: Audio URI is required");
                return -1;
            }
            NSString *raw = [NSString stringWithUTF8String:path_or_url_c];
            NSURL *url = ([raw hasPrefix:@"file://"] ? [NSURL URLWithString:raw] : [NSURL fileURLWithPath:raw]);
            if (!url || ![[NSFileManager defaultManager] fileExistsAtPath:url.path]) {
                pn_set_err(err_out, [NSString stringWithFormat:@"INVALID_ARGUMENT: Audio file not found at %@", raw]);
                return -1;
            }
            NSError *err = nil;
            AVAudioPlayer *player = [[AVAudioPlayer alloc] initWithContentsOfURL:url error:&err];
            if (!player || err) {
                pn_set_err(err_out, [NSString stringWithFormat:@"HARDWARE_ERROR: %@", err.localizedDescription ?: @"Failed loading audio"]);
                return -1;
            }
            player.volume = (float)(volume >= 0.0 && volume <= 1.0 ? volume : 1.0);
            if (![player prepareToPlay] || ![player play]) {
                pn_set_err(err_out, @"HARDWARE_ERROR: Failed starting audio playback");
                return -1;
            }
            g_pn_player = player;
            return 0;
        }
    }
}

int32_t pn_macos_audio_pause(void) {
    @synchronized(pn_media_lock()) {
        if (!g_pn_player) return -1;
        [g_pn_player pause];
        return 0;
    }
}

int32_t pn_macos_audio_stop(void) {
    @synchronized(pn_media_lock()) {
        if (!g_pn_player) return 0;
        [g_pn_player stop];
        g_pn_player = nil;
        return 0;
    }
}

int32_t pn_macos_audio_seek(double seconds) {
    @synchronized(pn_media_lock()) {
        if (!g_pn_player) return -1;
        g_pn_player.currentTime = seconds >= 0.0 ? seconds : 0.0;
        return 0;
    }
}

int32_t pn_macos_audio_set_volume(double volume) {
    @synchronized(pn_media_lock()) {
        if (!g_pn_player) return -1;
        g_pn_player.volume = (float)(volume < 0.0 ? 0.0 : (volume > 1.0 ? 1.0 : volume));
        return 0;
    }
}

/* ---------------- Geolocation (CoreLocation) ---------------- */

@interface PnMacLocationHelper : NSObject <CLLocationManagerDelegate>
@property (nonatomic, strong) CLLocationManager *mgr;
@property (nonatomic, strong) CLLocation *location;
@property (nonatomic, strong) NSError *locError;
@property (nonatomic, strong) dispatch_semaphore_t sem;
@end

@implementation PnMacLocationHelper
- (void)locationManager:(CLLocationManager *)manager didUpdateLocations:(NSArray<CLLocation *> *)locations {
    if (locations.lastObject) {
        self.location = locations.lastObject;
        [manager stopUpdatingLocation];
        dispatch_semaphore_signal(self.sem);
    }
}
- (void)locationManager:(CLLocationManager *)manager didFailWithError:(NSError *)error {
    (void)manager;
    self.locError = error;
    dispatch_semaphore_signal(self.sem);
}
@end

char *pn_macos_geolocation_current(uint64_t timeout_ms, char **err_out) {
    @autoreleasepool {
        if (![CLLocationManager locationServicesEnabled]) {
            pn_set_err(err_out, @"UNAVAILABLE: macOS Location Services disabled");
            return NULL;
        }
        __block PnMacLocationHelper *helper = [[PnMacLocationHelper alloc] init];
        helper.sem = dispatch_semaphore_create(0);
        __block CLAuthorizationStatus authSt = kCLAuthorizationStatusNotDetermined;
        dispatch_block_t startLoc = ^{
            helper.mgr = [[CLLocationManager alloc] init];
            helper.mgr.delegate = helper;
            helper.mgr.desiredAccuracy = kCLLocationAccuracyHundredMeters;
            authSt = helper.mgr.authorizationStatus;
            if (authSt == kCLAuthorizationStatusAuthorizedAlways) {
                [helper.mgr startUpdatingLocation];
            } else if (authSt == kCLAuthorizationStatusNotDetermined && NSApp) {
                [helper.mgr requestWhenInUseAuthorization];
                [helper.mgr startUpdatingLocation];
            }
        };
        if ([NSThread isMainThread]) {
            startLoc();
        } else if (NSApp) {
            dispatch_sync(dispatch_get_main_queue(), startLoc);
        } else {
            startLoc();
        }
        if (authSt == kCLAuthorizationStatusDenied || authSt == kCLAuthorizationStatusRestricted) {
            pn_set_err(err_out, @"PERMISSION_DENIED: macOS Location permission denied");
            return NULL;
        }
        if (authSt == kCLAuthorizationStatusNotDetermined && !NSApp) {
            pn_set_err(err_out, @"PERMISSION_DENIED: Location authorization requires interactive macOS app prompt");
            return NULL;
        }
        uint64_t effMs = timeout_ms < 500 ? 500 : (timeout_ms > 10000 ? 10000 : timeout_ms);
        long waited = dispatch_semaphore_wait(helper.sem, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(effMs * NSEC_PER_MSEC)));
        dispatch_block_t stopLoc = ^{ [helper.mgr stopUpdatingLocation]; };
        if ([NSThread isMainThread]) { stopLoc(); } else if (NSApp) { dispatch_sync(dispatch_get_main_queue(), stopLoc); } else { stopLoc(); }

        if (waited != 0) {
            pn_set_err(err_out, @"TIMEOUT: Timed out waiting for CoreLocation fix");
            return NULL;
        }
        if (helper.locError) {
            NSString *prefix = (helper.locError.code == kCLErrorDenied) ? @"PERMISSION_DENIED" : @"HARDWARE_ERROR";
            pn_set_err(err_out, [NSString stringWithFormat:@"%@: %@", prefix, helper.locError.localizedDescription]);
            return NULL;
        }
        if (!helper.location) {
            pn_set_err(err_out, @"UNAVAILABLE: No location coordinate available");
            return NULL;
        }
        CLLocation *loc = helper.location;
        return pn_dup_nsstring(pn_json_serialize(@{
            @"latitude": @(loc.coordinate.latitude),
            @"longitude": @(loc.coordinate.longitude),
            @"accuracy": @(loc.horizontalAccuracy),
            @"altitude": @(loc.altitude),
            @"altitudeAccuracy": @(loc.verticalAccuracy),
            @"speed": @(loc.speed),
            @"timestamp": @((long long)([loc.timestamp timeIntervalSince1970] * 1000.0))
        }));
    }
}

/* ---------------- Bluetooth LE (CoreBluetooth) ---------------- */

@interface PnMacBleScanner : NSObject <CBCentralManagerDelegate>
@property (nonatomic, strong) CBCentralManager *central;
@property (nonatomic, strong) NSMutableDictionary<NSString *, NSDictionary *> *discovered;
@property (nonatomic, strong) dispatch_semaphore_t stateSem;
@property (nonatomic, assign) CBManagerState lastState;
@property (nonatomic, assign) BOOL scanning;
@end

@implementation PnMacBleScanner
- (instancetype)init {
    self = [super init];
    if (self) {
        _discovered = [NSMutableDictionary dictionary];
        _stateSem = dispatch_semaphore_create(0);
        _lastState = CBManagerStateUnknown;
    }
    return self;
}
- (void)centralManagerDidUpdateState:(CBCentralManager *)central {
    self.lastState = central.state;
    if (central.state != CBManagerStateUnknown) {
        dispatch_semaphore_signal(self.stateSem);
    }
}
- (void)centralManager:(CBCentralManager *)central
 didDiscoverPeripheral:(CBPeripheral *)peripheral
     advertisementData:(NSDictionary<NSString *,id> *)advertisementData
                  RSSI:(NSNumber *)RSSI {
    (void)central;
    NSString *uuid = peripheral.identifier.UUIDString ?: @"unknown";
    NSString *localName = peripheral.name ?: advertisementData[CBAdvertisementDataLocalNameKey];
    @synchronized(self.discovered) {
        self.discovered[uuid] = @{
            @"id": uuid,
            @"name": localName ?: @"Unknown BLE Device",
            @"rssi": RSSI ?: @0,
            @"connected": @NO
        };
    }
}
@end

int32_t pn_macos_ble_is_enabled(void) {
    @autoreleasepool {
        if ([CBCentralManager authorization] == CBManagerAuthorizationDenied) return 0;
        dispatch_queue_t q = dispatch_queue_create("dev.pingnative.ble.check", DISPATCH_QUEUE_SERIAL);
        PnMacBleScanner *helper = [[PnMacBleScanner alloc] init];
        helper.central = [[CBCentralManager alloc] initWithDelegate:helper queue:q options:@{CBCentralManagerOptionShowPowerAlertKey: @NO}];
        dispatch_semaphore_wait(helper.stateSem, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(800 * NSEC_PER_MSEC)));
        return helper.lastState == CBManagerStatePoweredOn ? 1 : 0;
    }
}

char *pn_macos_ble_scan(uint64_t timeout_ms, char **err_out) {
    @autoreleasepool {
        CBManagerAuthorization auth = [CBCentralManager authorization];
        if (auth == CBManagerAuthorizationDenied || auth == CBManagerAuthorizationRestricted) {
            pn_set_err(err_out, @"PERMISSION_DENIED: macOS Bluetooth permission denied in System Settings");
            return NULL;
        }
        if (auth == CBManagerAuthorizationNotDetermined && !NSApp) {
            pn_set_err(err_out, @"PERMISSION_DENIED: Bluetooth authorization requires interactive macOS app prompt");
            return NULL;
        }
        dispatch_queue_t q = dispatch_queue_create("dev.pingnative.ble.scan", DISPATCH_QUEUE_SERIAL);
        PnMacBleScanner *helper = [[PnMacBleScanner alloc] init];
        helper.central = [[CBCentralManager alloc] initWithDelegate:helper queue:q options:@{CBCentralManagerOptionShowPowerAlertKey: @NO}];
        dispatch_semaphore_wait(helper.stateSem, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(1200 * NSEC_PER_MSEC)));
        if (helper.lastState == CBManagerStateUnauthorized) {
            pn_set_err(err_out, @"PERMISSION_DENIED: CoreBluetooth unauthorized");
            return NULL;
        }
        if (helper.lastState == CBManagerStateUnsupported) {
            pn_set_err(err_out, @"UNAVAILABLE: Bluetooth LE hardware unsupported on this Mac");
            return NULL;
        }
        if (helper.lastState != CBManagerStatePoweredOn) {
            pn_set_err(err_out, @"UNAVAILABLE: Bluetooth adapter is powered off or unavailable");
            return NULL;
        }
        [helper.central scanForPeripheralsWithServices:nil options:@{CBCentralManagerScanOptionAllowDuplicatesKey: @NO}];
        uint64_t scanMs = timeout_ms < 250 ? 250 : (timeout_ms > 5000 ? 5000 : timeout_ms);
        usleep((useconds_t)(scanMs * 1000));
        [helper.central stopScan];
        NSArray *list = nil;
        @synchronized(helper.discovered) {
            list = [helper.discovered allValues];
        }
        return pn_dup_nsstring(pn_json_serialize(list ?: @[]));
    }
}

/* ---------------- Contacts (Contacts.framework) ---------------- */

char *pn_macos_contacts_get_all(char **err_out) {
    @autoreleasepool {
        CNAuthorizationStatus st = [CNContactStore authorizationStatusForEntityType:CNEntityTypeContacts];
        if (st == CNAuthorizationStatusDenied || st == CNAuthorizationStatusRestricted) {
            pn_set_err(err_out, @"PERMISSION_DENIED: macOS Contacts permission denied in System Settings");
            return NULL;
        }
        CNContactStore *store = [[CNContactStore alloc] init];
        if (st == CNAuthorizationStatusNotDetermined) {
            if (!NSApp) {
                pn_set_err(err_out, @"PERMISSION_DENIED: Contacts authorization not yet granted");
                return NULL;
            }
            __block BOOL granted = NO;
            dispatch_semaphore_t sem = dispatch_semaphore_create(0);
            [store requestAccessForEntityType:CNEntityTypeContacts completionHandler:^(BOOL g, NSError * _Nullable err) {
                (void)err;
                granted = g;
                dispatch_semaphore_signal(sem);
            }];
            dispatch_semaphore_wait(sem, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(15.0 * NSEC_PER_SEC)));
            if (!granted) {
                pn_set_err(err_out, @"PERMISSION_DENIED: User declined macOS Contacts access");
                return NULL;
            }
        }
        NSArray *keys = @[CNContactIdentifierKey, CNContactGivenNameKey, CNContactFamilyNameKey, CNContactPhoneNumbersKey, CNContactEmailAddressesKey];
        CNContactFetchRequest *req = [[CNContactFetchRequest alloc] initWithKeysToFetch:keys];
        NSMutableArray *out = [NSMutableArray array];
        NSError *fetchErr = nil;
        BOOL ok = [store enumerateContactsWithFetchRequest:req error:&fetchErr usingBlock:^(CNContact *contact, BOOL *stop) {
            NSMutableArray *phones = [NSMutableArray array];
            for (CNLabeledValue<CNPhoneNumber *> *p in contact.phoneNumbers) {
                if (p.value.stringValue.length) [phones addObject:p.value.stringValue];
            }
            NSMutableArray *emails = [NSMutableArray array];
            for (CNLabeledValue<NSString *> *e in contact.emailAddresses) {
                if (e.value.length) [emails addObject:e.value];
            }
            NSString *full = [[NSString stringWithFormat:@"%@ %@", contact.givenName ?: @"", contact.familyName ?: @""]
                              stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceCharacterSet]];
            [out addObject:@{
                @"id": contact.identifier ?: @"",
                @"name": full.length ? full : @"Contact",
                @"phones": phones,
                @"emails": emails
            }];
            if (out.count >= 200) *stop = YES;
        }];
        if (!ok && fetchErr) {
            pn_set_err(err_out, [NSString stringWithFormat:@"HARDWARE_ERROR: %@", fetchErr.localizedDescription]);
            return NULL;
        }
        return pn_dup_nsstring(pn_json_serialize(out));
    }
}

/* ---------------- Background Task (NSProcessInfo Activity) ---------------- */

static NSMutableDictionary<NSString *, id<NSObject>> *pn_bg_activities(void) {
    static NSMutableDictionary<NSString *, id<NSObject>> *dict = nil;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ dict = [NSMutableDictionary dictionary]; });
    return dict;
}

int32_t pn_macos_background_begin(const char *task_id_c, char **err_out) {
    if (!task_id_c || !task_id_c[0]) {
        pn_set_err(err_out, @"INVALID_ARGUMENT: Background task ID required");
        return -1;
    }
    @autoreleasepool {
        NSString *tid = [NSString stringWithUTF8String:task_id_c];
        id<NSObject> token = [[NSProcessInfo processInfo]
            beginActivityWithOptions:NSActivityUserInitiatedAllowingIdleSystemSleep
                              reason:[NSString stringWithFormat:@"PingNative background task %@", tid]];
        NSMutableDictionary *dict = pn_bg_activities();
        @synchronized(dict) {
            dict[tid] = token;
        }
        return 0;
    }
}

int32_t pn_macos_background_end(const char *task_id_c) {
    if (!task_id_c || !task_id_c[0]) return 0;
    @autoreleasepool {
        NSString *tid = [NSString stringWithUTF8String:task_id_c];
        NSMutableDictionary *dict = pn_bg_activities();
        id<NSObject> token = nil;
        @synchronized(dict) {
            token = dict[tid];
            if (token) [dict removeObjectForKey:tid];
        }
        if (token) {
            [[NSProcessInfo processInfo] endActivity:token];
        }
        return 0;
    }
}

/* ---------------- Embedded Checkout WKWebView Modal ---------------- */

typedef void (*PnMacWebViewCloseCb)(void *ctx);

@interface PnMacWebViewModal : NSObject <NSWindowDelegate>
@property (nonatomic, strong) NSWindow *window;
@property (nonatomic, assign) BOOL closed;
@property (nonatomic, assign) PnMacWebViewCloseCb onClose;
@property (nonatomic, assign) void *ctx;
@end

@implementation PnMacWebViewModal
- (void)windowWillClose:(NSNotification *)notification {
    (void)notification;
    @synchronized(self) {
        if (!self.closed) {
            self.closed = YES;
            if (self.onClose) {
                self.onClose(self.ctx);
            }
        }
    }
}
@end

void *pn_macos_open_webview_modal(
    const char *title_c,
    const char *url_c,
    int32_t width,
    int32_t height,
    PnMacWebViewCloseCb on_close_cb,
    void *ctx
) {
    if (!url_c || !url_c[0] || !NSApp) {
        return NULL;
    }
    @autoreleasepool {
        NSString *title = title_c ? [NSString stringWithUTF8String:title_c] : @"Checkout";
        NSString *urlStr = [NSString stringWithUTF8String:url_c];
        NSURL *url = [NSURL URLWithString:urlStr];
        if (!url) {
            return NULL;
        }
        PnMacWebViewModal *modal = [[PnMacWebViewModal alloc] init];
        modal.onClose = on_close_cb;
        modal.ctx = ctx;
        modal.closed = NO;

        CGFloat w = (CGFloat)(width > 320 ? width : 540);
        CGFloat h = (CGFloat)(height > 320 ? height : 760);

        dispatch_async(dispatch_get_main_queue(), ^{
            @synchronized(modal) {
                if (modal.closed) {
                    return;
                }
                NSWindowStyleMask style = NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskResizable;
                NSWindow *win = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, w, h)
                                                            styleMask:style
                                                              backing:NSBackingStoreBuffered
                                                                defer:NO];
                [win setTitle:title ?: @"Checkout"];
                [win setReleasedWhenClosed:NO];
                [win center];
                [win setDelegate:modal];

                WKWebViewConfiguration *cfg = [[WKWebViewConfiguration alloc] init];
                cfg.preferences.javaScriptCanOpenWindowsAutomatically = YES;
                WKWebView *wv = [[WKWebView alloc] initWithFrame:win.contentView.bounds configuration:cfg];
                wv.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
                [win setContentView:wv];
                [wv loadRequest:[NSURLRequest requestWithURL:url]];

                modal.window = win;
                [win makeKeyAndOrderFront:nil];
                [NSApp activateIgnoringOtherApps:YES];
            }
        });
        return (void *)CFBridgingRetain(modal);
    }
}

void pn_macos_close_webview_modal(void *modal_ptr) {
    if (!modal_ptr) return;
    @autoreleasepool {
        PnMacWebViewModal *modal = (__bridge PnMacWebViewModal *)modal_ptr;
        dispatch_async(dispatch_get_main_queue(), ^{
            @synchronized(modal) {
                if (!modal.closed) {
                    modal.closed = YES;
                    if (modal.window) {
                        [modal.window close];
                    }
                    if (modal.onClose) {
                        modal.onClose(modal.ctx);
                    }
                }
            }
        });
    }
}

void pn_macos_free_webview_modal(void *modal_ptr) {
    if (!modal_ptr) return;
    @autoreleasepool {
        (void)CFBridgingRelease(modal_ptr);
    }
}
