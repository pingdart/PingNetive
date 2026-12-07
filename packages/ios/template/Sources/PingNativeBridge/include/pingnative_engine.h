#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct EngineHandle EngineHandle;

typedef struct {
    uint8_t r;
    uint8_t g;
    uint8_t b;
    uint8_t a;
} CColor;

typedef enum {
    PING_CMD_FILL_RECT = 0,
    PING_CMD_STROKE_RECT = 1,
    PING_CMD_DRAW_TEXT = 2,
    PING_CMD_PUSH_CLIP = 3,
    PING_CMD_POP_CLIP = 4,
    PING_CMD_DRAW_IMAGE = 5,
    PING_CMD_DRAW_SVG = 6,
} CCommandKind;

typedef struct {
    CCommandKind kind;
    float x;
    float y;
    float width;
    float height;
    float border_radius;
    float stroke_width;
    float font_size;
    uint8_t bold;
    uint8_t center_x;
    uint8_t center_y;
    float box_x;
    float box_y;
    float box_width;
    float box_height;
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

EngineHandle *pingnative_create_app(float width, float height);
void pingnative_engine_resize(EngineHandle *handle, float width, float height);
bool pingnative_engine_touch_down(EngineHandle *handle, float x, float y);
bool pingnative_engine_scroll_by(EngineHandle *handle, float delta_y);
size_t pingnative_engine_command_count(const EngineHandle *handle);
const CDisplayCommand *pingnative_engine_command_at(const EngineHandle *handle, size_t index);
CSystemBarStyle pingnative_engine_system_bar(const EngineHandle *handle);
void pingnative_engine_set_device_info(
    EngineHandle *handle,
    const char *os_version,
    const char *device_model,
    const char *device_manufacturer,
    const char *sdk_version,
    bool is_emulator,
    bool is_tablet
);
void pingnative_engine_set_storage_dir(EngineHandle *handle, const char *dir);
size_t pingnative_engine_native_call_count(const EngineHandle *handle);
uint64_t pingnative_engine_native_call_id(const EngineHandle *handle, size_t index);
const char *pingnative_engine_native_call_module(const EngineHandle *handle, size_t index);
const char *pingnative_engine_native_call_method(const EngineHandle *handle, size_t index);
const char *pingnative_engine_native_call_arg(const EngineHandle *handle, size_t index);
bool pingnative_engine_resolve_native_call(
    EngineHandle *handle,
    uint64_t request_id,
    bool ok,
    const char *value_text,
    const char *error_text
);
void pingnative_engine_set_native_telemetry(
    EngineHandle *handle,
    float battery_level,
    bool battery_charging,
    bool network_connected,
    const char *network_type,
    const char *clipboard_text
);
bool pingnative_engine_has_focused_input(const EngineHandle *handle);
bool pingnative_engine_text_input(EngineHandle *handle, const char *text);
bool pingnative_engine_key_down(EngineHandle *handle, const char *key);
char *pingnative_engine_accessibility_json(const EngineHandle *handle);
void pingnative_free_string(char *ptr);
void pingnative_engine_destroy(EngineHandle *handle);
