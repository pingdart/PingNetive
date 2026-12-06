#import <AppKit/AppKit.h>
#import <Foundation/Foundation.h>
#import <IOKit/ps/IOPowerSources.h>
#import <IOKit/ps/IOPSKeys.h>
#import <Network/Network.h>
#import <Security/Security.h>
#import <UserNotifications/UserNotifications.h>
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
