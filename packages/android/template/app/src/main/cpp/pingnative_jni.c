#include <android/log.h>
#include <jni.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>

#define PING_LOG_TAG "PingNative"
#define LOGI(...) __android_log_print(ANDROID_LOG_INFO, PING_LOG_TAG, __VA_ARGS__)

// Convert standard UTF-8 (including 4-byte astral emoji) to UTF-16 so ART CheckJNI
// never aborts on NewStringUTF rejecting non-Modified-UTF-8 sequences.
static jstring pn_utf8_to_jstring(JNIEnv *env, const char *utf8) {
    if (!utf8) return NULL;
    const uint8_t *p = (const uint8_t *)utf8;
    size_t utf16_cap = 0;
    for (const uint8_t *scan = p; *scan;) {
        uint8_t b = *scan;
        if (b < 0x80) {
            utf16_cap += 1;
            scan += 1;
        } else if ((b & 0xE0) == 0xC0 && scan[1]) {
            utf16_cap += 1;
            scan += 2;
        } else if ((b & 0xF0) == 0xE0 && scan[1] && scan[2]) {
            utf16_cap += 1;
            scan += 3;
        } else if ((b & 0xF8) == 0xF0 && scan[1] && scan[2] && scan[3]) {
            utf16_cap += 2;
            scan += 4;
        } else {
            utf16_cap += 1;
            scan += 1;
        }
    }
    jchar stack_buf[256];
    jchar *buf = utf16_cap <= 256 ? stack_buf : (jchar *)malloc(utf16_cap * sizeof(jchar));
    if (!buf) return (*env)->NewStringUTF(env, "");
    size_t out_len = 0;
    while (*p) {
        uint8_t b = *p;
        if (b < 0x80) {
            buf[out_len++] = (jchar)b;
            p += 1;
        } else if ((b & 0xE0) == 0xC0 && (p[1] & 0xC0) == 0x80) {
            uint32_t cp = ((uint32_t)(b & 0x1F) << 6) | (uint32_t)(p[1] & 0x3F);
            buf[out_len++] = (jchar)cp;
            p += 2;
        } else if ((b & 0xF0) == 0xE0 && (p[1] & 0xC0) == 0x80 && (p[2] & 0xC0) == 0x80) {
            uint32_t cp = ((uint32_t)(b & 0x0F) << 12) | ((uint32_t)(p[1] & 0x3F) << 6) | (uint32_t)(p[2] & 0x3F);
            buf[out_len++] = (jchar)cp;
            p += 3;
        } else if ((b & 0xF8) == 0xF0 && (p[1] & 0xC0) == 0x80 && (p[2] & 0xC0) == 0x80 && (p[3] & 0xC0) == 0x80) {
            uint32_t cp = ((uint32_t)(b & 0x07) << 18) | ((uint32_t)(p[1] & 0x3F) << 12) | ((uint32_t)(p[2] & 0x3F) << 6) | (uint32_t)(p[3] & 0x3F);
            if (cp >= 0x10000 && cp <= 0x10FFFF) {
                cp -= 0x10000;
                buf[out_len++] = (jchar)(0xD800 + (cp >> 10));
                buf[out_len++] = (jchar)(0xDC00 + (cp & 0x3FF));
            } else {
                buf[out_len++] = (jchar)0xFFFD;
            }
            p += 4;
        } else {
            buf[out_len++] = (jchar)0xFFFD;
            p += 1;
        }
    }
    jstring result = (*env)->NewString(env, buf, (jsize)out_len);
    if (buf != stack_buf) free(buf);
    return result;
}

typedef struct EngineHandle EngineHandle;

typedef struct {
    uint8_t r, g, b, a;
} CColor;

typedef struct {
    int32_t kind;
    float x, y, width, height;
    float border_radius;
    float stroke_width;
    float font_size;
    uint8_t bold;
    uint8_t center_x;
    uint8_t center_y;
    float box_x, box_y, box_width, box_height;
    CColor color;
    const char *text;
    const char *font_family;
} CDisplayCommand;

typedef struct {
    int8_t top_enabled;
    int8_t bottom_enabled;
    uint8_t has_top_bg;
    uint32_t top_bg_argb;
    uint8_t has_bottom_bg;
    uint32_t bottom_bg_argb;
    uint8_t icon_style;
} CSystemBarStyle;

extern EngineHandle *pingnative_create_app(float width, float height);
extern void pingnative_engine_resize(EngineHandle *handle, float width, float height);
extern bool pingnative_engine_touch_down(EngineHandle *handle, float x, float y);
extern bool pingnative_engine_scroll_by(EngineHandle *handle, float delta_y);
extern size_t pingnative_engine_command_count(const EngineHandle *handle);
extern const CDisplayCommand *pingnative_engine_command_at(const EngineHandle *handle, size_t index);
extern CSystemBarStyle pingnative_engine_system_bar(const EngineHandle *handle);
extern void pingnative_engine_set_device_info(
    EngineHandle *handle,
    const char *os_version,
    const char *device_model,
    const char *device_manufacturer,
    const char *sdk_version,
    bool is_emulator,
    bool is_tablet
);
extern void pingnative_engine_set_storage_dir(EngineHandle *handle, const char *dir);
extern size_t pingnative_engine_native_call_count(const EngineHandle *handle);
extern uint64_t pingnative_engine_native_call_id(const EngineHandle *handle, size_t index);
extern const char *pingnative_engine_native_call_module(const EngineHandle *handle, size_t index);
extern const char *pingnative_engine_native_call_method(const EngineHandle *handle, size_t index);
extern const char *pingnative_engine_native_call_arg(const EngineHandle *handle, size_t index);
extern bool pingnative_engine_resolve_native_call(
    EngineHandle *handle,
    uint64_t request_id,
    bool ok,
    const char *value_text,
    const char *error_text
);
extern void pingnative_engine_set_native_telemetry(
    EngineHandle *handle,
    float battery_level,
    bool battery_charging,
    bool network_connected,
    const char *network_type,
    const char *clipboard_text
);
extern bool pingnative_engine_has_focused_input(const EngineHandle *handle);
extern bool pingnative_engine_text_input(EngineHandle *handle, const char *text);
extern bool pingnative_engine_key_down(EngineHandle *handle, const char *key);
extern char *pingnative_engine_accessibility_json(const EngineHandle *handle);
extern void pingnative_free_string(char *ptr);
extern void pingnative_engine_destroy(EngineHandle *handle);

JNIEXPORT jlong JNICALL
Java_dev_pingnative_PingNativeBridge_nativeCreate(JNIEnv *env, jclass clazz, jfloat width, jfloat height) {
    (void)env;
    (void)clazz;
    EngineHandle *handle = pingnative_create_app(width, height);
    LOGI("nativeCreate logical=%.1fx%.1f commands=%zu", width, height, pingnative_engine_command_count(handle));
    return (jlong)(intptr_t)handle;
}

JNIEXPORT void JNICALL
Java_dev_pingnative_PingNativeBridge_nativeResize(JNIEnv *env, jclass clazz, jlong handle, jfloat width, jfloat height) {
    (void)env;
    (void)clazz;
    LOGI("nativeResize logical=%.1fx%.1f", width, height);
    pingnative_engine_resize((EngineHandle *)(intptr_t)handle, width, height);
}

JNIEXPORT jboolean JNICALL
Java_dev_pingnative_PingNativeBridge_nativeTouchDown(JNIEnv *env, jclass clazz, jlong handle, jfloat x, jfloat y) {
    (void)env;
    (void)clazz;
    bool changed = pingnative_engine_touch_down((EngineHandle *)(intptr_t)handle, x, y);
    LOGI("nativeTouchDown x=%.1f y=%.1f stateChanged=%s", x, y, changed ? "true" : "false");
    return changed ? JNI_TRUE : JNI_FALSE;
}

JNIEXPORT jint JNICALL
Java_dev_pingnative_PingNativeBridge_nativeCommandCount(JNIEnv *env, jclass clazz, jlong handle) {
    (void)env;
    (void)clazz;
    return (jint)pingnative_engine_command_count((const EngineHandle *)(intptr_t)handle);
}

JNIEXPORT jint JNICALL
Java_dev_pingnative_PingNativeBridge_nativeCommandKind(JNIEnv *env, jclass clazz, jlong handle, jint index) {
    (void)env;
    (void)clazz;
    const CDisplayCommand *cmd = pingnative_engine_command_at((const EngineHandle *)(intptr_t)handle, (size_t)index);
    return cmd ? (jint)cmd->kind : -1;
}

JNIEXPORT void JNICALL
Java_dev_pingnative_PingNativeBridge_nativeCommandMetrics(JNIEnv *env, jclass clazz, jlong handle, jint index, jfloatArray outMetrics) {
    (void)clazz;
    const CDisplayCommand *cmd = pingnative_engine_command_at((const EngineHandle *)(intptr_t)handle, (size_t)index);
    if (!cmd || !outMetrics) return;
    jfloat buf[13] = {
        cmd->x,
        cmd->y,
        cmd->width,
        cmd->height,
        cmd->border_radius,
        cmd->stroke_width,
        cmd->font_size,
        cmd->box_x,
        cmd->box_y,
        cmd->box_width,
        cmd->box_height,
        (jfloat)cmd->center_x,
        (jfloat)cmd->center_y,
    };
    (*env)->SetFloatArrayRegion(env, outMetrics, 0, 13, buf);
}

JNIEXPORT jint JNICALL
Java_dev_pingnative_PingNativeBridge_nativeCommandColor(JNIEnv *env, jclass clazz, jlong handle, jint index) {
    (void)env;
    (void)clazz;
    const CDisplayCommand *cmd = pingnative_engine_command_at((const EngineHandle *)(intptr_t)handle, (size_t)index);
    if (!cmd) return 0;
    return ((jint)cmd->color.a << 24) |
           ((jint)cmd->color.r << 16) |
           ((jint)cmd->color.g << 8) |
           ((jint)cmd->color.b);
}

JNIEXPORT jboolean JNICALL
Java_dev_pingnative_PingNativeBridge_nativeCommandBold(JNIEnv *env, jclass clazz, jlong handle, jint index) {
    (void)env;
    (void)clazz;
    const CDisplayCommand *cmd = pingnative_engine_command_at((const EngineHandle *)(intptr_t)handle, (size_t)index);
    return (cmd && cmd->bold != 0) ? JNI_TRUE : JNI_FALSE;
}

JNIEXPORT jstring JNICALL
Java_dev_pingnative_PingNativeBridge_nativeCommandText(JNIEnv *env, jclass clazz, jlong handle, jint index) {
    (void)clazz;
    const CDisplayCommand *cmd = pingnative_engine_command_at((const EngineHandle *)(intptr_t)handle, (size_t)index);
    if (!cmd || !cmd->text) return NULL;
    return pn_utf8_to_jstring(env, cmd->text);
}

JNIEXPORT jstring JNICALL
Java_dev_pingnative_PingNativeBridge_nativeCommandFontFamily(JNIEnv *env, jclass clazz, jlong handle, jint index) {
    (void)clazz;
    const CDisplayCommand *cmd = pingnative_engine_command_at((const EngineHandle *)(intptr_t)handle, (size_t)index);
    if (!cmd || !cmd->font_family) return NULL;
    return pn_utf8_to_jstring(env, cmd->font_family);
}

JNIEXPORT void JNICALL
Java_dev_pingnative_PingNativeBridge_nativeSystemBar(JNIEnv *env, jclass clazz, jlong handle, jintArray outBar) {
    (void)clazz;
    if (!outBar) return;
    CSystemBarStyle bar = pingnative_engine_system_bar((const EngineHandle *)(intptr_t)handle);
    jint buf[7] = {
        (jint)bar.top_enabled,
        (jint)bar.bottom_enabled,
        (jint)bar.has_top_bg,
        (jint)bar.top_bg_argb,
        (jint)bar.has_bottom_bg,
        (jint)bar.bottom_bg_argb,
        (jint)bar.icon_style,
    };
    (*env)->SetIntArrayRegion(env, outBar, 0, 7, buf);
}

JNIEXPORT void JNICALL
Java_dev_pingnative_PingNativeBridge_nativeSetDeviceInfo(
    JNIEnv *env,
    jclass clazz,
    jlong handle,
    jstring osVersion,
    jstring deviceModel,
    jstring deviceManufacturer,
    jstring sdkVersion,
    jboolean isEmulator,
    jboolean isTablet
) {
    (void)clazz;
    const char *os_ver = osVersion ? (*env)->GetStringUTFChars(env, osVersion, NULL) : "";
    const char *model = deviceModel ? (*env)->GetStringUTFChars(env, deviceModel, NULL) : "";
    const char *mfr = deviceManufacturer ? (*env)->GetStringUTFChars(env, deviceManufacturer, NULL) : "";
    const char *sdk = sdkVersion ? (*env)->GetStringUTFChars(env, sdkVersion, NULL) : "";
    pingnative_engine_set_device_info(
        (EngineHandle *)(intptr_t)handle,
        os_ver,
        model,
        mfr,
        sdk,
        isEmulator == JNI_TRUE,
        isTablet == JNI_TRUE
    );
    if (osVersion && os_ver) (*env)->ReleaseStringUTFChars(env, osVersion, os_ver);
    if (deviceModel && model) (*env)->ReleaseStringUTFChars(env, deviceModel, model);
    if (deviceManufacturer && mfr) (*env)->ReleaseStringUTFChars(env, deviceManufacturer, mfr);
    if (sdkVersion && sdk) (*env)->ReleaseStringUTFChars(env, sdkVersion, sdk);
}

JNIEXPORT void JNICALL
Java_dev_pingnative_PingNativeBridge_nativeSetStorageDir(
    JNIEnv *env,
    jclass clazz,
    jlong handle,
    jstring dir
) {
    (void)clazz;
    if (dir) {
        const char *path = (*env)->GetStringUTFChars(env, dir, NULL);
        if (path) {
            pingnative_engine_set_storage_dir((EngineHandle *)(intptr_t)handle, path);
            (*env)->ReleaseStringUTFChars(env, dir, path);
        }
    }
}

JNIEXPORT jint JNICALL
Java_dev_pingnative_PingNativeBridge_nativeCallCount(JNIEnv *env, jclass clazz, jlong handle) {
    (void)env;
    (void)clazz;
    return (jint)pingnative_engine_native_call_count((const EngineHandle *)(intptr_t)handle);
}

JNIEXPORT jlong JNICALL
Java_dev_pingnative_PingNativeBridge_nativeCallId(JNIEnv *env, jclass clazz, jlong handle, jint index) {
    (void)env;
    (void)clazz;
    return (jlong)pingnative_engine_native_call_id((const EngineHandle *)(intptr_t)handle, (size_t)index);
}

JNIEXPORT jstring JNICALL
Java_dev_pingnative_PingNativeBridge_nativeCallModule(JNIEnv *env, jclass clazz, jlong handle, jint index) {
    (void)clazz;
    const char *s = pingnative_engine_native_call_module((const EngineHandle *)(intptr_t)handle, (size_t)index);
    return s ? (*env)->NewStringUTF(env, s) : NULL;
}

JNIEXPORT jstring JNICALL
Java_dev_pingnative_PingNativeBridge_nativeCallMethod(JNIEnv *env, jclass clazz, jlong handle, jint index) {
    (void)clazz;
    const char *s = pingnative_engine_native_call_method((const EngineHandle *)(intptr_t)handle, (size_t)index);
    return s ? (*env)->NewStringUTF(env, s) : NULL;
}

JNIEXPORT jstring JNICALL
Java_dev_pingnative_PingNativeBridge_nativeCallArg(JNIEnv *env, jclass clazz, jlong handle, jint index) {
    (void)clazz;
    const char *s = pingnative_engine_native_call_arg((const EngineHandle *)(intptr_t)handle, (size_t)index);
    return s ? (*env)->NewStringUTF(env, s) : NULL;
}

JNIEXPORT void JNICALL
Java_dev_pingnative_PingNativeBridge_nativeSetTelemetry(
    JNIEnv *env,
    jclass clazz,
    jlong handle,
    jfloat batteryLevel,
    jboolean batteryCharging,
    jboolean networkConnected,
    jstring networkType,
    jstring clipboardText
) {
    (void)clazz;
    const char *net = networkType ? (*env)->GetStringUTFChars(env, networkType, NULL) : "";
    const char *clip = clipboardText ? (*env)->GetStringUTFChars(env, clipboardText, NULL) : "";
    pingnative_engine_set_native_telemetry(
        (EngineHandle *)(intptr_t)handle,
        batteryLevel,
        batteryCharging == JNI_TRUE,
        networkConnected == JNI_TRUE,
        net,
        clip
    );
    if (networkType && net) (*env)->ReleaseStringUTFChars(env, networkType, net);
    if (clipboardText && clip) (*env)->ReleaseStringUTFChars(env, clipboardText, clip);
}

JNIEXPORT jboolean JNICALL
Java_dev_pingnative_PingNativeBridge_nativeResolveCall(
    JNIEnv *env,
    jclass clazz,
    jlong handle,
    jlong requestId,
    jboolean ok,
    jstring valueText,
    jstring errorText
) {
    (void)clazz;
    const char *val = valueText ? (*env)->GetStringUTFChars(env, valueText, NULL) : "";
    const char *err = errorText ? (*env)->GetStringUTFChars(env, errorText, NULL) : NULL;
    bool changed = pingnative_engine_resolve_native_call(
        (EngineHandle *)(intptr_t)handle,
        (uint64_t)requestId,
        ok == JNI_TRUE,
        val,
        err
    );
    if (valueText && val) (*env)->ReleaseStringUTFChars(env, valueText, val);
    if (errorText && err) (*env)->ReleaseStringUTFChars(env, errorText, err);
    return changed ? JNI_TRUE : JNI_FALSE;
}

JNIEXPORT jboolean JNICALL
Java_dev_pingnative_PingNativeBridge_nativeScrollBy(JNIEnv *env, jclass clazz, jlong handle, jfloat deltaY) {
    (void)env;
    (void)clazz;
    return pingnative_engine_scroll_by((EngineHandle *)(intptr_t)handle, deltaY) ? JNI_TRUE : JNI_FALSE;
}

JNIEXPORT jboolean JNICALL
Java_dev_pingnative_PingNativeBridge_nativeHasFocusedInput(JNIEnv *env, jclass clazz, jlong handle) {
    (void)env;
    (void)clazz;
    return pingnative_engine_has_focused_input((const EngineHandle *)(intptr_t)handle) ? JNI_TRUE : JNI_FALSE;
}

JNIEXPORT jboolean JNICALL
Java_dev_pingnative_PingNativeBridge_nativeTextInput(JNIEnv *env, jclass clazz, jlong handle, jstring text) {
    (void)clazz;
    if (!text) return JNI_FALSE;
    const char *cstr = (*env)->GetStringUTFChars(env, text, NULL);
    bool changed = cstr ? pingnative_engine_text_input((EngineHandle *)(intptr_t)handle, cstr) : false;
    if (cstr) (*env)->ReleaseStringUTFChars(env, text, cstr);
    return changed ? JNI_TRUE : JNI_FALSE;
}

JNIEXPORT jboolean JNICALL
Java_dev_pingnative_PingNativeBridge_nativeKeyDown(JNIEnv *env, jclass clazz, jlong handle, jstring key) {
    (void)clazz;
    if (!key) return JNI_FALSE;
    const char *cstr = (*env)->GetStringUTFChars(env, key, NULL);
    bool changed = cstr ? pingnative_engine_key_down((EngineHandle *)(intptr_t)handle, cstr) : false;
    if (cstr) (*env)->ReleaseStringUTFChars(env, key, cstr);
    return changed ? JNI_TRUE : JNI_FALSE;
}

JNIEXPORT jstring JNICALL
Java_dev_pingnative_PingNativeBridge_nativeAccessibilityJson(JNIEnv *env, jclass clazz, jlong handle) {
    (void)clazz;
    char *json = pingnative_engine_accessibility_json((const EngineHandle *)(intptr_t)handle);
    jstring out = json ? pn_utf8_to_jstring(env, json) : (*env)->NewStringUTF(env, "[]");
    if (json) pingnative_free_string(json);
    return out;
}

JNIEXPORT void JNICALL
Java_dev_pingnative_PingNativeBridge_nativeDestroy(JNIEnv *env, jclass clazz, jlong handle) {
    (void)env;
    (void)clazz;
    LOGI("nativeDestroy");
    pingnative_engine_destroy((EngineHandle *)(intptr_t)handle);
}
