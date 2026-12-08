#define _DEFAULT_SOURCE
#define _POSIX_C_SOURCE 200809L
#include <dlfcn.h>
#include <math.h>
#ifndef M_PI
#define M_PI 3.14159265358979323846
#endif
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

typedef struct {
    void *ctx;
    void (*on_resize)(void *ctx, float w, float h, float scale);
    uint8_t (*on_click)(void *ctx, float x, float y);
    uint8_t (*on_scroll)(void *ctx, float delta_y);
    uint8_t (*on_text_input)(void *ctx, const char *utf8);
    uint8_t (*on_key_down)(void *ctx, const char *key_name);
    uint8_t (*has_focused_input)(void *ctx);
    uint8_t (*on_poll_reload)(void *ctx);
    void (*on_draw)(void *ctx, void *cairo_ctx, float w, float h);
    void (*on_destroy)(void *ctx);
} PnLinuxHostCallbacks;

/* ---------------- Cairo / Pango / Fontconfig / GdkPixbuf / X11 via dlopen ---------------- */

typedef void (*FnVoidPtr)(void *);
typedef void *(*FnCreateSurf)(int, int, int);
typedef void *(*FnCreateCairo)(void *);
typedef void (*FnCairoSetRgba)(void *, double, double, double, double);
typedef void (*FnCairoSetWidth)(void *, double);
typedef void (*FnCairoRect)(void *, double, double, double, double);
typedef void (*FnCairoArc)(void *, double, double, double, double, double);
typedef void (*FnCairoMoveLine)(void *, double, double);
typedef void (*FnCairoVoid)(void *);
typedef void (*FnCairoSurfScale)(void *, double, double);
typedef int (*FnFcAddFile)(void *, const unsigned char *);
typedef void *(*FnFcConfigGet)(void);

typedef struct {
    int loaded;
    int available;
    void *cairo_lib;
    void *pango_lib;
    void *fc_lib;
    void *pixbuf_lib;

    void *(*cairo_image_surface_create)(int, int, int);
    void *(*cairo_image_surface_create_for_data)(unsigned char *, int, int, int, int);
    void *(*cairo_xlib_surface_create)(void *, unsigned long, void *, int, int);
    void (*cairo_xlib_surface_set_size)(void *, int, int);
    void (*cairo_surface_destroy)(void *);
    void (*cairo_surface_set_device_scale)(void *, double, double);
    void *(*cairo_create)(void *);
    void (*cairo_destroy)(void *);
    void (*cairo_save)(void *);
    void (*cairo_restore)(void *);
    void (*cairo_clip)(void *);
    void (*cairo_new_path)(void *);
    void (*cairo_close_path)(void *);
    void (*cairo_set_source_rgba)(void *, double, double, double, double);
    void (*cairo_set_line_width)(void *, double);
    void (*cairo_rectangle)(void *, double, double, double, double);
    void (*cairo_arc)(void *, double, double, double, double, double);
    void (*cairo_move_to)(void *, double, double);
    void (*cairo_line_to)(void *, double, double);
    void (*cairo_fill)(void *);
    void (*cairo_stroke)(void *);
    void (*cairo_set_source_surface)(void *, void *, double, double);
    void (*cairo_paint)(void *);
    void (*cairo_scale)(void *, double, double);
    void (*cairo_translate)(void *, double, double);

    void *(*pango_cairo_create_layout)(void *);
    void (*pango_layout_set_text)(void *, const char *, int);
    void (*pango_layout_set_font_description)(void *, void *);
    void (*pango_layout_get_pixel_size)(void *, int *, int *);
    void (*pango_cairo_show_layout)(void *, void *);
    void *(*pango_font_description_from_string)(const char *);
    void (*pango_font_description_free)(void *);
    void (*g_object_unref)(void *);

    FnFcConfigGet fc_get_current;
    FnFcAddFile fc_add_file;
} PnGfx;

static PnGfx g_gfx = {0};
static char g_custom_font_family[128] = {0};
static int g_clip_depth = 0;

static int pn_ensure_gfx(void) {
    if (g_gfx.loaded) return g_gfx.available;
    g_gfx.loaded = 1;

    g_gfx.cairo_lib = dlopen("libcairo.so.2", RTLD_LAZY | RTLD_LOCAL);
    g_gfx.pango_lib = dlopen("libpangocairo-1.0.so.0", RTLD_LAZY | RTLD_LOCAL);
    g_gfx.fc_lib = dlopen("libfontconfig.so.1", RTLD_LAZY | RTLD_LOCAL);

    if (g_gfx.cairo_lib) {
        *(void **)&g_gfx.cairo_image_surface_create = dlsym(g_gfx.cairo_lib, "cairo_image_surface_create");
        *(void **)&g_gfx.cairo_image_surface_create_for_data = dlsym(g_gfx.cairo_lib, "cairo_image_surface_create_for_data");
        *(void **)&g_gfx.cairo_xlib_surface_create = dlsym(g_gfx.cairo_lib, "cairo_xlib_surface_create");
        *(void **)&g_gfx.cairo_xlib_surface_set_size = dlsym(g_gfx.cairo_lib, "cairo_xlib_surface_set_size");
        *(void **)&g_gfx.cairo_surface_destroy = dlsym(g_gfx.cairo_lib, "cairo_surface_destroy");
        *(void **)&g_gfx.cairo_surface_set_device_scale = dlsym(g_gfx.cairo_lib, "cairo_surface_set_device_scale");
        *(void **)&g_gfx.cairo_create = dlsym(g_gfx.cairo_lib, "cairo_create");
        *(void **)&g_gfx.cairo_destroy = dlsym(g_gfx.cairo_lib, "cairo_destroy");
        *(void **)&g_gfx.cairo_save = dlsym(g_gfx.cairo_lib, "cairo_save");
        *(void **)&g_gfx.cairo_restore = dlsym(g_gfx.cairo_lib, "cairo_restore");
        *(void **)&g_gfx.cairo_clip = dlsym(g_gfx.cairo_lib, "cairo_clip");
        *(void **)&g_gfx.cairo_new_path = dlsym(g_gfx.cairo_lib, "cairo_new_path");
        *(void **)&g_gfx.cairo_close_path = dlsym(g_gfx.cairo_lib, "cairo_close_path");
        *(void **)&g_gfx.cairo_set_source_rgba = dlsym(g_gfx.cairo_lib, "cairo_set_source_rgba");
        *(void **)&g_gfx.cairo_set_line_width = dlsym(g_gfx.cairo_lib, "cairo_set_line_width");
        *(void **)&g_gfx.cairo_rectangle = dlsym(g_gfx.cairo_lib, "cairo_rectangle");
        *(void **)&g_gfx.cairo_arc = dlsym(g_gfx.cairo_lib, "cairo_arc");
        *(void **)&g_gfx.cairo_move_to = dlsym(g_gfx.cairo_lib, "cairo_move_to");
        *(void **)&g_gfx.cairo_line_to = dlsym(g_gfx.cairo_lib, "cairo_line_to");
        *(void **)&g_gfx.cairo_fill = dlsym(g_gfx.cairo_lib, "cairo_fill");
        *(void **)&g_gfx.cairo_stroke = dlsym(g_gfx.cairo_lib, "cairo_stroke");
        *(void **)&g_gfx.cairo_set_source_surface = dlsym(g_gfx.cairo_lib, "cairo_set_source_surface");
        *(void **)&g_gfx.cairo_paint = dlsym(g_gfx.cairo_lib, "cairo_paint");
        *(void **)&g_gfx.cairo_scale = dlsym(g_gfx.cairo_lib, "cairo_scale");
        *(void **)&g_gfx.cairo_translate = dlsym(g_gfx.cairo_lib, "cairo_translate");
    }

    if (g_gfx.pango_lib) {
        *(void **)&g_gfx.pango_cairo_create_layout = dlsym(g_gfx.pango_lib, "pango_cairo_create_layout");
        *(void **)&g_gfx.pango_layout_set_text = dlsym(g_gfx.pango_lib, "pango_layout_set_text");
        *(void **)&g_gfx.pango_layout_set_font_description = dlsym(g_gfx.pango_lib, "pango_layout_set_font_description");
        *(void **)&g_gfx.pango_layout_get_pixel_size = dlsym(g_gfx.pango_lib, "pango_layout_get_pixel_size");
        *(void **)&g_gfx.pango_cairo_show_layout = dlsym(g_gfx.pango_lib, "pango_cairo_show_layout");
        *(void **)&g_gfx.pango_font_description_from_string = dlsym(g_gfx.pango_lib, "pango_font_description_from_string");
        *(void **)&g_gfx.pango_font_description_free = dlsym(g_gfx.pango_lib, "pango_font_description_free");
        *(void **)&g_gfx.g_object_unref = dlsym(g_gfx.pango_lib, "g_object_unref");
    }

    if (g_gfx.fc_lib) {
        *(void **)&g_gfx.fc_get_current = dlsym(g_gfx.fc_lib, "FcConfigGetCurrent");
        *(void **)&g_gfx.fc_add_file = dlsym(g_gfx.fc_lib, "FcConfigAppFontAddFile");
    }

    if (g_gfx.cairo_create && g_gfx.cairo_destroy && g_gfx.cairo_fill) {
        g_gfx.available = 1;
    }
    return g_gfx.available;
}

int32_t pn_linux_register_font_file(const char *path) {
    if (!path || !path[0]) return 0;
    pn_ensure_gfx();
    if (!g_gfx.fc_get_current || !g_gfx.fc_add_file) return 0;
    void *cfg = g_gfx.fc_get_current();
    if (!cfg) return 0;
    return g_gfx.fc_add_file(cfg, (const unsigned char *)path) ? 1 : 0;
}

void pn_linux_set_custom_font_family(const char *family) {
    if (!family) {
        g_custom_font_family[0] = '\0';
        return;
    }
    snprintf(g_custom_font_family, sizeof(g_custom_font_family), "%s", family);
}

static void pn_format_pango_desc(const char *font_family, float size, uint8_t bold, char *out, size_t cap) {
    const char *fam = (font_family && font_family[0])
        ? font_family
        : (g_custom_font_family[0] ? g_custom_font_family : "Sans");
    if (strcmp(fam, "mono") == 0) fam = "Monospace";
    else if (strcmp(fam, "serif") == 0) fam = "Serif";
    else if (strcmp(fam, "sans") == 0) fam = "Sans";
    int px = (int)roundf(size * 0.75f);
    if (px < 6) px = 6;
    snprintf(out, cap, "%s %s%d", fam, bold ? "Bold " : "", px);
}

int32_t pn_linux_measure_text(
    const char *text,
    float font_size,
    uint8_t bold,
    const char *font_family,
    float *out_w,
    float *out_h
) {
    if (!pn_ensure_gfx() || !g_gfx.cairo_image_surface_create || !g_gfx.pango_cairo_create_layout) {
        return 0;
    }
    void *surf = g_gfx.cairo_image_surface_create(0, 1, 1);
    if (!surf) return 0;
    void *cr = g_gfx.cairo_create(surf);
    if (!cr) {
        g_gfx.cairo_surface_destroy(surf);
        return 0;
    }
    void *layout = g_gfx.pango_cairo_create_layout(cr);
    if (!layout) {
        g_gfx.cairo_destroy(cr);
        g_gfx.cairo_surface_destroy(surf);
        return 0;
    }
    char desc_str[256];
    pn_format_pango_desc(font_family, font_size, bold, desc_str, sizeof(desc_str));
    void *desc = g_gfx.pango_font_description_from_string(desc_str);
    if (desc) {
        g_gfx.pango_layout_set_font_description(layout, desc);
        g_gfx.pango_font_description_free(desc);
    }
    g_gfx.pango_layout_set_text(layout, text ? text : "", -1);
    int w = 0, h = 0;
    g_gfx.pango_layout_get_pixel_size(layout, &w, &h);
    if (out_w) *out_w = (float)w;
    if (out_h) *out_h = (float)h;
    if (g_gfx.g_object_unref) g_gfx.g_object_unref(layout);
    g_gfx.cairo_destroy(cr);
    g_gfx.cairo_surface_destroy(surf);
    return 1;
}

static void pn_cairo_rounded_rect(void *cr, float x, float y, float w, float h, float r) {
    float rad = r;
    if (rad > w * 0.5f) rad = w * 0.5f;
    if (rad > h * 0.5f) rad = h * 0.5f;
    g_gfx.cairo_new_path(cr);
    if (rad <= 0.5f) {
        g_gfx.cairo_rectangle(cr, x, y, w, h);
    } else {
        const double deg = M_PI / 180.0;
        g_gfx.cairo_arc(cr, x + w - rad, y + rad, rad, -90.0 * deg, 0.0);
        g_gfx.cairo_arc(cr, x + w - rad, y + h - rad, rad, 0.0, 90.0 * deg);
        g_gfx.cairo_arc(cr, x + rad, y + h - rad, rad, 90.0 * deg, 180.0 * deg);
        g_gfx.cairo_arc(cr, x + rad, y + rad, rad, 180.0 * deg, 270.0 * deg);
        g_gfx.cairo_close_path(cr);
    }
}

void pn_linux_cairo_fill_rect(void *cr, float x, float y, float w, float h, float radius, uint8_t r, uint8_t g, uint8_t b, uint8_t a) {
    if (!cr || !g_gfx.available || a == 0) return;
    pn_cairo_rounded_rect(cr, x, y, w, h, radius);
    g_gfx.cairo_set_source_rgba(cr, r / 255.0, g / 255.0, b / 255.0, a / 255.0);
    g_gfx.cairo_fill(cr);
}

void pn_linux_cairo_stroke_rect(void *cr, float x, float y, float w, float h, float stroke_w, float radius, uint8_t r, uint8_t g, uint8_t b, uint8_t a) {
    if (!cr || !g_gfx.available || a == 0 || stroke_w <= 0.0f) return;
    pn_cairo_rounded_rect(cr, x, y, w, h, radius);
    g_gfx.cairo_set_source_rgba(cr, r / 255.0, g / 255.0, b / 255.0, a / 255.0);
    g_gfx.cairo_set_line_width(cr, stroke_w);
    g_gfx.cairo_stroke(cr);
}

void pn_linux_cairo_draw_text(
    void *cr,
    float x,
    float y,
    float box_x,
    float box_y,
    float box_w,
    float box_h,
    uint8_t center_x,
    uint8_t center_y,
    const char *text,
    const char *font_family,
    float font_size,
    uint8_t bold,
    uint8_t r,
    uint8_t g,
    uint8_t b,
    uint8_t a
) {
    if (!cr || !g_gfx.available || !text || !text[0] || !g_gfx.pango_cairo_create_layout) return;
    void *layout = g_gfx.pango_cairo_create_layout(cr);
    if (!layout) return;
    char desc_str[256];
    pn_format_pango_desc(font_family, font_size, bold, desc_str, sizeof(desc_str));
    void *desc = g_gfx.pango_font_description_from_string(desc_str);
    if (desc) {
        g_gfx.pango_layout_set_font_description(layout, desc);
        g_gfx.pango_font_description_free(desc);
    }
    g_gfx.pango_layout_set_text(layout, text, -1);
    int tw = 0, th = 0;
    g_gfx.pango_layout_get_pixel_size(layout, &tw, &th);
    double dx = center_x ? (box_x + (box_w - tw) * 0.5) : x;
    double dy = center_y ? (box_y + (box_h - th) * 0.5) : y;
    g_gfx.cairo_save(cr);
    g_gfx.cairo_set_source_rgba(cr, r / 255.0, g / 255.0, b / 255.0, a / 255.0);
    g_gfx.cairo_move_to(cr, dx, dy);
    g_gfx.pango_cairo_show_layout(cr, layout);
    g_gfx.cairo_restore(cr);
    if (g_gfx.g_object_unref) g_gfx.g_object_unref(layout);
}

void pn_linux_cairo_push_clip(void *cr, float x, float y, float w, float h) {
    if (!cr || !g_gfx.available) return;
    g_gfx.cairo_save(cr);
    g_gfx.cairo_new_path(cr);
    g_gfx.cairo_rectangle(cr, x, y, w, h);
    g_gfx.cairo_clip(cr);
    g_clip_depth++;
}

void pn_linux_cairo_pop_clip(void *cr) {
    if (!cr || !g_gfx.available || g_clip_depth <= 0) return;
    g_gfx.cairo_restore(cr);
    g_clip_depth--;
}

void pn_linux_cairo_fill_circle(void *cr, float cx, float cy, float rad, uint8_t r, uint8_t g, uint8_t b, uint8_t a) {
    if (!cr || !g_gfx.available || a == 0) return;
    g_gfx.cairo_new_path(cr);
    g_gfx.cairo_arc(cr, cx, cy, rad, 0.0, 2.0 * M_PI);
    g_gfx.cairo_set_source_rgba(cr, r / 255.0, g / 255.0, b / 255.0, a / 255.0);
    g_gfx.cairo_fill(cr);
}

void pn_linux_cairo_stroke_circle(void *cr, float cx, float cy, float rad, float stroke_w, uint8_t r, uint8_t g, uint8_t b, uint8_t a) {
    if (!cr || !g_gfx.available || a == 0) return;
    g_gfx.cairo_new_path(cr);
    g_gfx.cairo_arc(cr, cx, cy, rad, 0.0, 2.0 * M_PI);
    g_gfx.cairo_set_source_rgba(cr, r / 255.0, g / 255.0, b / 255.0, a / 255.0);
    g_gfx.cairo_set_line_width(cr, stroke_w);
    g_gfx.cairo_stroke(cr);
}

void pn_linux_cairo_draw_line(void *cr, float x1, float y1, float x2, float y2, float stroke_w, uint8_t r, uint8_t g, uint8_t b, uint8_t a) {
    if (!cr || !g_gfx.available || a == 0) return;
    g_gfx.cairo_new_path(cr);
    g_gfx.cairo_move_to(cr, x1, y1);
    g_gfx.cairo_line_to(cr, x2, y2);
    g_gfx.cairo_set_source_rgba(cr, r / 255.0, g / 255.0, b / 255.0, a / 255.0);
    g_gfx.cairo_set_line_width(cr, stroke_w);
    g_gfx.cairo_stroke(cr);
}

void pn_linux_cairo_draw_polyline(
    void *cr,
    const float *xs,
    const float *ys,
    size_t count,
    uint8_t closed,
    uint8_t has_fill,
    uint8_t fr,
    uint8_t fg,
    uint8_t fb,
    uint8_t fa,
    uint8_t has_stroke,
    float stroke_w,
    uint8_t sr,
    uint8_t sg,
    uint8_t sb,
    uint8_t sa
) {
    if (!cr || !g_gfx.available || !xs || !ys || count < 2) return;
    g_gfx.cairo_new_path(cr);
    g_gfx.cairo_move_to(cr, xs[0], ys[0]);
    for (size_t i = 1; i < count; i++) {
        g_gfx.cairo_line_to(cr, xs[i], ys[i]);
    }
    if (closed) g_gfx.cairo_close_path(cr);
    if (has_fill && fa > 0) {
        g_gfx.cairo_set_source_rgba(cr, fr / 255.0, fg / 255.0, fb / 255.0, fa / 255.0);
        if (has_stroke) {
            void (*fill_pres)(void *) = dlsym(g_gfx.cairo_lib, "cairo_fill_preserve");
            if (fill_pres) fill_pres(cr);
            else g_gfx.cairo_fill(cr);
        } else {
            g_gfx.cairo_fill(cr);
        }
    }
    if (has_stroke && sa > 0) {
        g_gfx.cairo_set_source_rgba(cr, sr / 255.0, sg / 255.0, sb / 255.0, sa / 255.0);
        g_gfx.cairo_set_line_width(cr, stroke_w > 0.0f ? stroke_w : 1.5);
        g_gfx.cairo_stroke(cr);
    }
}

void pn_linux_cairo_draw_image_rgba(
    void *cr,
    float x,
    float y,
    float w,
    float h,
    float radius,
    const uint8_t *rgba_pixels,
    int32_t img_w,
    int32_t img_h
) {
    if (!cr || !g_gfx.available || !g_gfx.cairo_image_surface_create_for_data || !rgba_pixels || img_w <= 0 || img_h <= 0) {
        return;
    }
    /* Convert RGBA to Cairo pre-multiplied ARGB32 */
    size_t px_count = (size_t)img_w * (size_t)img_h;
    uint32_t *argb = (uint32_t *)malloc(px_count * 4);
    if (!argb) return;
    for (size_t i = 0; i < px_count; i++) {
        uint8_t r = rgba_pixels[i * 4 + 0];
        uint8_t g = rgba_pixels[i * 4 + 1];
        uint8_t b = rgba_pixels[i * 4 + 2];
        uint8_t a = rgba_pixels[i * 4 + 3];
        argb[i] = ((uint32_t)a << 24)
            | (((uint32_t)r * a / 255) << 16)
            | (((uint32_t)g * a / 255) << 8)
            | ((uint32_t)b * a / 255);
    }
    void *surf = g_gfx.cairo_image_surface_create_for_data((unsigned char *)argb, 0, img_w, img_h, img_w * 4);
    if (surf) {
        g_gfx.cairo_save(cr);
        if (radius > 0.5f) {
            pn_cairo_rounded_rect(cr, x, y, w, h, radius);
            g_gfx.cairo_clip(cr);
        }
        g_gfx.cairo_translate(cr, x, y);
        g_gfx.cairo_scale(cr, w / (double)img_w, h / (double)img_h);
        g_gfx.cairo_set_source_surface(cr, surf, 0.0, 0.0);
        g_gfx.cairo_paint(cr);
        g_gfx.cairo_restore(cr);
        g_gfx.cairo_surface_destroy(surf);
    }
    free(argb);
}

void pn_linux_cairo_draw_image_file(
    void *cr,
    float x,
    float y,
    float w,
    float h,
    float radius,
    const char *file_path
) {
    if (!cr || !g_gfx.available || !file_path || !file_path[0]) {
        pn_linux_cairo_stroke_rect(cr, x, y, w, h, 1.0f, radius, 203, 213, 225, 255);
        return;
    }
    static int pixbuf_tried = 0;
    static void *pixbuf_lib = NULL;
    static void *(*pb_new_from_file)(const char *, void **) = NULL;
    static int (*pb_get_width)(const void *) = NULL;
    static int (*pb_get_height)(const void *) = NULL;
    static int (*pb_get_n_channels)(const void *) = NULL;
    static int (*pb_get_has_alpha)(const void *) = NULL;
    static int (*pb_get_rowstride)(const void *) = NULL;
    static const uint8_t *(*pb_get_pixels)(const void *) = NULL;

    if (!pixbuf_tried) {
        pixbuf_tried = 1;
        pixbuf_lib = dlopen("libgdk_pixbuf-2.0.so.0", RTLD_LAZY | RTLD_LOCAL);
        if (pixbuf_lib) {
            *(void **)&pb_new_from_file = dlsym(pixbuf_lib, "gdk_pixbuf_new_from_file");
            *(void **)&pb_get_width = dlsym(pixbuf_lib, "gdk_pixbuf_get_width");
            *(void **)&pb_get_height = dlsym(pixbuf_lib, "gdk_pixbuf_get_height");
            *(void **)&pb_get_n_channels = dlsym(pixbuf_lib, "gdk_pixbuf_get_n_channels");
            *(void **)&pb_get_has_alpha = dlsym(pixbuf_lib, "gdk_pixbuf_get_has_alpha");
            *(void **)&pb_get_rowstride = dlsym(pixbuf_lib, "gdk_pixbuf_get_rowstride");
            *(void **)&pb_get_pixels = dlsym(pixbuf_lib, "gdk_pixbuf_get_pixels");
        }
    }

    if (!pixbuf_lib || !pb_new_from_file || !pb_get_width || !pb_get_height || !pb_get_pixels) {
        pn_linux_cairo_stroke_rect(cr, x, y, w, h, 1.0f, radius, 203, 213, 225, 255);
        return;
    }

    void *err = NULL;
    void *pb = pb_new_from_file(file_path, &err);
    if (!pb) {
        pn_linux_cairo_stroke_rect(cr, x, y, w, h, 1.0f, radius, 203, 213, 225, 255);
        return;
    }
    int iw = pb_get_width(pb);
    int ih = pb_get_height(pb);
    int ch = pb_get_n_channels ? pb_get_n_channels(pb) : 4;
    int has_a = pb_get_has_alpha ? pb_get_has_alpha(pb) : (ch == 4);
    int stride = pb_get_rowstride ? pb_get_rowstride(pb) : iw * ch;
    const uint8_t *src = pb_get_pixels(pb);
    if (iw > 0 && ih > 0 && src) {
        uint8_t *rgba = (uint8_t *)malloc((size_t)iw * (size_t)ih * 4);
        if (rgba) {
            for (int py = 0; py < ih; py++) {
                const uint8_t *row = src + (size_t)py * (size_t)stride;
                for (int px = 0; px < iw; px++) {
                    size_t dst_i = ((size_t)py * (size_t)iw + (size_t)px) * 4;
                    rgba[dst_i + 0] = row[px * ch + 0];
                    rgba[dst_i + 1] = row[px * ch + 1];
                    rgba[dst_i + 2] = row[px * ch + 2];
                    rgba[dst_i + 3] = (has_a && ch >= 4) ? row[px * ch + 3] : 255;
                }
            }
            pn_linux_cairo_draw_image_rgba(cr, x, y, w, h, radius, rgba, iw, ih);
            free(rgba);
        }
    }
    if (g_gfx.g_object_unref) g_gfx.g_object_unref(pb);
}

static float pn_detect_linux_hidpi_scale(void) {
    const char *gdk_scale = getenv("GDK_SCALE");
    if (gdk_scale && gdk_scale[0]) {
        double v = atof(gdk_scale);
        if (v >= 1.0 && v <= 4.0) return (float)v;
    }
    const char *qt_scale = getenv("QT_SCALE_FACTOR");
    if (qt_scale && qt_scale[0]) {
        double v = atof(qt_scale);
        if (v >= 1.0 && v <= 4.0) return (float)v;
    }
    return 1.0f;
}

typedef struct {
    int type;
    unsigned long serial;
    int send_event;
    void *display;
    unsigned long window;
    unsigned long root;
    unsigned long subwindow;
    unsigned long time;
    int x, y;
    int x_root, y_root;
    unsigned int state;
    unsigned int detail;
    int same_screen;
} PnXPointerOrKeyEvent;

typedef union {
    int type;
    PnXPointerOrKeyEvent xany;
    struct {
        int type;
        unsigned long serial;
        int send_event;
        void *display;
        unsigned long window;
        int x, y;
        int width, height;
    } xconfigure;
    struct {
        int type;
        unsigned long serial;
        int send_event;
        void *display;
        unsigned long window;
        unsigned long message_type;
        int format;
        union {
            long l[5];
        } data;
    } xclient;
    long pad[24];
} PnXEvent;

/* Minimal Wayland client ABI structs for dlopen("libwayland-client.so.0") without requiring wayland-dev headers */
struct wl_message {
    const char *name;
    const char *signature;
    const void **types;
};

struct wl_interface {
    const char *name;
    int version;
    int method_count;
    const struct wl_message *methods;
    int event_count;
    const struct wl_message *events;
};

typedef struct {
    void *wl_lib;
    void *xkb_lib;
    void *display;
    void *registry;
    void *compositor;
    void *shm;
    void *seat;
    void *xdg_wm_base;
    void *surface;
    void *xdg_surface;
    void *xdg_toplevel;
    void *pointer;
    void *keyboard;
    int cur_w;
    int cur_h;
    int configured;
    int closed;
    int dirty;
    float ptr_x;
    float ptr_y;
    float scale;
    PnLinuxHostCallbacks cb;
    void *(*proxy_marshal_constructor)(void *, uint32_t, const struct wl_interface *, ...);
    int (*proxy_add_listener)(void *, void (**)(void), void *);
    void (*proxy_destroy)(void *);
    void (*proxy_marshal)(void *, uint32_t, ...);
    const struct wl_interface *iface_compositor;
    const struct wl_interface *iface_shm;
    const struct wl_interface *iface_shm_pool;
    const struct wl_interface *iface_buffer;
    const struct wl_interface *iface_surface;
    const struct wl_interface *iface_seat;
    const struct wl_interface *iface_pointer;
    const struct wl_interface *iface_keyboard;
    void *xkb_ctx;
    void *xkb_keymap;
    void *xkb_state;
    void *(*xkb_context_new)(int);
    void *(*xkb_keymap_new_from_string)(void *, const char *, int, int);
    void *(*xkb_state_new)(void *);
    uint32_t (*xkb_state_key_get_one_sym)(void *, uint32_t);
    int (*xkb_state_key_get_utf8)(void *, uint32_t, char *, size_t);
    int (*xkb_state_update_mask)(void *, uint32_t, uint32_t, uint32_t, uint32_t, uint32_t, uint32_t);
    void (*xkb_state_unref)(void *);
    void (*xkb_keymap_unref)(void *);
    void (*xkb_context_unref)(void *);
} PnWaylandState;

static const struct wl_message g_pn_xdg_wm_req[] = {
    {"destroy", "", NULL},
    {"create_positioner", "n", NULL},
    {"get_xdg_surface", "no", NULL},
    {"pong", "u", NULL},
};
static const struct wl_message g_pn_xdg_wm_ev[] = {
    {"ping", "u", NULL},
};
static const struct wl_interface g_pn_xdg_wm_base_iface = {
    "xdg_wm_base", 1, 4, g_pn_xdg_wm_req, 1, g_pn_xdg_wm_ev,
};
static const struct wl_message g_pn_xdg_surf_req[] = {
    {"destroy", "", NULL},
    {"get_toplevel", "n", NULL},
    {"get_popup", "n?oo", NULL},
    {"set_window_geometry", "iiii", NULL},
    {"ack_configure", "u", NULL},
};
static const struct wl_message g_pn_xdg_surf_ev[] = {
    {"configure", "u", NULL},
};
static const struct wl_interface g_pn_xdg_surface_iface = {
    "xdg_surface", 1, 5, g_pn_xdg_surf_req, 1, g_pn_xdg_surf_ev,
};
static const struct wl_message g_pn_xdg_top_req[] = {
    {"destroy", "", NULL},
    {"set_parent", "?o", NULL},
    {"set_title", "s", NULL},
};
static const struct wl_message g_pn_xdg_top_ev[] = {
    {"configure", "iia", NULL},
    {"close", "", NULL},
};
static const struct wl_interface g_pn_xdg_toplevel_iface = {
    "xdg_toplevel", 1, 3, g_pn_xdg_top_req, 2, g_pn_xdg_top_ev,
};

static void pn_wl_xdg_ping(void *data, void *xdg_wm, uint32_t serial) {
    PnWaylandState *st = (PnWaylandState *)data;
    if (st && st->proxy_marshal) st->proxy_marshal(xdg_wm, 3 /* pong */, serial);
}

static void pn_wl_xdg_surf_configure(void *data, void *xdg_surf, uint32_t serial) {
    PnWaylandState *st = (PnWaylandState *)data;
    if (st && st->proxy_marshal) {
        st->proxy_marshal(xdg_surf, 4 /* ack_configure */, serial);
        st->configured = 1;
        st->dirty = 1;
    }
}

static void pn_wl_xdg_top_configure(void *data, void *top, int32_t w, int32_t h, void *states) {
    (void)top;
    (void)states;
    PnWaylandState *st = (PnWaylandState *)data;
    if (!st || w <= 0 || h <= 0) return;
    if (w != st->cur_w || h != st->cur_h) {
        st->cur_w = w;
        st->cur_h = h;
        if (st->cb.on_resize) st->cb.on_resize(st->cb.ctx, (float)w, (float)h, st->scale);
        st->dirty = 1;
    }
}

static void pn_wl_xdg_top_close(void *data, void *top) {
    (void)top;
    PnWaylandState *st = (PnWaylandState *)data;
    if (st) st->closed = 1;
}

static void pn_wl_ptr_enter(void *d, void *p, uint32_t s, void *surf, int32_t sx, int32_t sy) {
    (void)p; (void)s; (void)surf;
    PnWaylandState *st = (PnWaylandState *)d;
    if (st) { st->ptr_x = (float)(sx / 256.0); st->ptr_y = (float)(sy / 256.0); }
}
static void pn_wl_ptr_leave(void *d, void *p, uint32_t s, void *surf) { (void)d;(void)p;(void)s;(void)surf; }
static void pn_wl_ptr_motion(void *d, void *p, uint32_t t, int32_t sx, int32_t sy) {
    (void)p; (void)t;
    PnWaylandState *st = (PnWaylandState *)d;
    if (st) { st->ptr_x = (float)(sx / 256.0); st->ptr_y = (float)(sy / 256.0); }
}
static void pn_wl_ptr_button(void *d, void *p, uint32_t ser, uint32_t t, uint32_t btn, uint32_t state) {
    (void)p; (void)ser; (void)t;
    PnWaylandState *st = (PnWaylandState *)d;
    if (st && btn == 0x110 /* BTN_LEFT */ && state == 1 && st->cb.on_click) {
        st->cb.on_click(st->cb.ctx, st->ptr_x, st->ptr_y);
        st->dirty = 1;
    }
}
static void pn_wl_ptr_axis(void *d, void *p, uint32_t t, uint32_t axis, int32_t val) {
    (void)p; (void)t;
    PnWaylandState *st = (PnWaylandState *)d;
    if (st && axis == 0 && st->cb.on_scroll) {
        st->cb.on_scroll(st->cb.ctx, (float)(val / 256.0));
        st->dirty = 1;
    }
}
static void pn_wl_ptr_frame(void *d, void *p) { (void)d; (void)p; }
static void pn_wl_ptr_axis_source(void *d, void *p, uint32_t src) { (void)d; (void)p; (void)src; }
static void pn_wl_ptr_axis_stop(void *d, void *p, uint32_t t, uint32_t axis) { (void)d; (void)p; (void)t; (void)axis; }
static void pn_wl_ptr_axis_discrete(void *d, void *p, uint32_t axis, int32_t disc) { (void)d; (void)p; (void)axis; (void)disc; }

static void pn_wl_kbd_keymap(void *d, void *k, uint32_t fmt, int32_t fd, uint32_t sz) {
    (void)k;
    PnWaylandState *st = (PnWaylandState *)d;
    if (!st || fmt != 1 || fd < 0) { if (fd >= 0) close(fd); return; }
    if (st->xkb_keymap_new_from_string && st->xkb_state_new && st->xkb_ctx && sz > 0 && sz < (1u << 20)) {
        char *buf = (char *)malloc((size_t)sz + 1);
        if (buf) {
            ssize_t n = read(fd, buf, sz);
            if (n > 0) {
                buf[n] = '\0';
                if (st->xkb_state && st->xkb_state_unref) st->xkb_state_unref(st->xkb_state);
                if (st->xkb_keymap && st->xkb_keymap_unref) st->xkb_keymap_unref(st->xkb_keymap);
                st->xkb_keymap = st->xkb_keymap_new_from_string(st->xkb_ctx, buf, 1 /* XKB_KEYMAP_FORMAT_TEXT_V1 */, 0);
                st->xkb_state = st->xkb_keymap ? st->xkb_state_new(st->xkb_keymap) : NULL;
            }
            free(buf);
        }
    }
    close(fd);
}
static void pn_wl_kbd_enter(void *d, void *k, uint32_t s, void *surf, void *keys) { (void)d;(void)k;(void)s;(void)surf;(void)keys; }
static void pn_wl_kbd_leave(void *d, void *k, uint32_t s, void *surf) { (void)d;(void)k;(void)s;(void)surf; }
static void pn_wl_kbd_key(void *d, void *k, uint32_t ser, uint32_t t, uint32_t key, uint32_t state) {
    (void)k; (void)ser; (void)t;
    PnWaylandState *st = (PnWaylandState *)d;
    if (!st || state != 1 || !st->xkb_state || !st->xkb_state_key_get_one_sym) return;
    uint32_t code = key + 8;
    uint32_t sym = st->xkb_state_key_get_one_sym(st->xkb_state, code);
    if (sym == 0xff08 && st->cb.on_key_down) {
        st->cb.on_key_down(st->cb.ctx, "Backspace");
    } else if (sym == 0xff0d && st->cb.on_key_down) {
        st->cb.on_key_down(st->cb.ctx, "Enter");
    } else if (sym == 0xff1b && st->cb.on_key_down) {
        st->cb.on_key_down(st->cb.ctx, "Escape");
    } else if (st->xkb_state_key_get_utf8 && st->cb.on_text_input && (!st->cb.has_focused_input || st->cb.has_focused_input(st->cb.ctx))) {
        char utf8[64] = {0};
        int len = st->xkb_state_key_get_utf8(st->xkb_state, code, utf8, sizeof(utf8) - 1);
        if (len > 0 && (unsigned char)utf8[0] >= 0x20) {
            st->cb.on_text_input(st->cb.ctx, utf8);
        }
    }
    st->dirty = 1;
}
static void pn_wl_kbd_mods(void *d, void *k, uint32_t ser, uint32_t dep, uint32_t lat, uint32_t lck, uint32_t grp) {
    (void)k; (void)ser;
    PnWaylandState *st = (PnWaylandState *)d;
    if (st && st->xkb_state && st->xkb_state_update_mask) {
        st->xkb_state_update_mask(st->xkb_state, dep, lat, lck, 0, 0, grp);
    }
}
static void pn_wl_kbd_repeat_info(void *d, void *k, int32_t rate, int32_t delay) { (void)d; (void)k; (void)rate; (void)delay; }

static void pn_wl_seat_caps(void *d, void *seat, uint32_t caps) {
    PnWaylandState *st = (PnWaylandState *)d;
    if (!st || !st->proxy_marshal_constructor || !st->proxy_add_listener) return;
    if ((caps & 1u) && !st->pointer && st->iface_pointer) {
        st->pointer = st->proxy_marshal_constructor(seat, 0 /* get_pointer */, st->iface_pointer, NULL);
        static void (*ptr_l[9])(void) = {
            (void (*)(void))pn_wl_ptr_enter,
            (void (*)(void))pn_wl_ptr_leave,
            (void (*)(void))pn_wl_ptr_motion,
            (void (*)(void))pn_wl_ptr_button,
            (void (*)(void))pn_wl_ptr_axis,
            (void (*)(void))pn_wl_ptr_frame,
            (void (*)(void))pn_wl_ptr_axis_source,
            (void (*)(void))pn_wl_ptr_axis_stop,
            (void (*)(void))pn_wl_ptr_axis_discrete,
        };
        if (st->pointer) st->proxy_add_listener(st->pointer, ptr_l, st);
    }
    if ((caps & 2u) && !st->keyboard && st->iface_keyboard) {
        st->keyboard = st->proxy_marshal_constructor(seat, 1 /* get_keyboard */, st->iface_keyboard, NULL);
        static void (*kbd_l[6])(void) = {
            (void (*)(void))pn_wl_kbd_keymap,
            (void (*)(void))pn_wl_kbd_enter,
            (void (*)(void))pn_wl_kbd_leave,
            (void (*)(void))pn_wl_kbd_key,
            (void (*)(void))pn_wl_kbd_mods,
            (void (*)(void))pn_wl_kbd_repeat_info,
        };
        if (st->keyboard) st->proxy_add_listener(st->keyboard, kbd_l, st);
    }
}
static void pn_wl_seat_name(void *d, void *s, const char *n) { (void)d;(void)s;(void)n; }

static void pn_wl_reg_global(void *data, void *reg, uint32_t name, const char *iface, uint32_t ver) {
    PnWaylandState *st = (PnWaylandState *)data;
    if (!st || !iface || !st->proxy_marshal_constructor) return;
    if (strcmp(iface, "wl_compositor") == 0 && st->iface_compositor) {
        st->compositor = st->proxy_marshal_constructor(reg, 0, st->iface_compositor, name, iface, ver < 4 ? ver : 4, NULL);
    } else if (strcmp(iface, "wl_shm") == 0 && st->iface_shm) {
        st->shm = st->proxy_marshal_constructor(reg, 0, st->iface_shm, name, iface, 1, NULL);
    } else if (strcmp(iface, "xdg_wm_base") == 0) {
        st->xdg_wm_base = st->proxy_marshal_constructor(reg, 0, &g_pn_xdg_wm_base_iface, name, iface, 1, NULL);
    } else if (strcmp(iface, "wl_seat") == 0 && st->iface_seat) {
        st->seat = st->proxy_marshal_constructor(reg, 0, st->iface_seat, name, iface, ver < 5 ? ver : 5, NULL);
    }
}
static void pn_wl_reg_remove(void *d, void *r, uint32_t name) { (void)d;(void)r;(void)name; }

static int pn_try_run_wayland(const char *title, int32_t width, int32_t height, float scale, uint64_t smoke_exit_ms, PnLinuxHostCallbacks cb) {
    void *wl_lib = dlopen("libwayland-client.so.0", RTLD_LAZY | RTLD_LOCAL);
    if (!wl_lib || !g_gfx.available || !g_gfx.cairo_image_surface_create_for_data) {
        if (wl_lib) dlclose(wl_lib);
        return -1;
    }
    void *(*wl_display_connect)(const char *) = dlsym(wl_lib, "wl_display_connect");
    void (*wl_display_disconnect)(void *) = dlsym(wl_lib, "wl_display_disconnect");
    int (*wl_display_roundtrip)(void *) = dlsym(wl_lib, "wl_display_roundtrip");
    int (*wl_display_dispatch_pending)(void *) = dlsym(wl_lib, "wl_display_dispatch_pending");
    int (*wl_display_flush)(void *) = dlsym(wl_lib, "wl_display_flush");

    PnWaylandState st;
    memset(&st, 0, sizeof(st));
    st.wl_lib = wl_lib;
    st.cur_w = width > 0 ? width : 960;
    st.cur_h = height > 0 ? height : 680;
    st.scale = scale;
    st.cb = cb;
    *(void **)&st.proxy_marshal_constructor = dlsym(wl_lib, "wl_proxy_marshal_constructor");
    *(void **)&st.proxy_add_listener = dlsym(wl_lib, "wl_proxy_add_listener");
    *(void **)&st.proxy_destroy = dlsym(wl_lib, "wl_proxy_destroy");
    *(void **)&st.proxy_marshal = dlsym(wl_lib, "wl_proxy_marshal");

    st.iface_compositor = (const struct wl_interface *)dlsym(wl_lib, "wl_compositor_interface");
    st.iface_shm = (const struct wl_interface *)dlsym(wl_lib, "wl_shm_interface");
    st.iface_shm_pool = (const struct wl_interface *)dlsym(wl_lib, "wl_shm_pool_interface");
    st.iface_buffer = (const struct wl_interface *)dlsym(wl_lib, "wl_buffer_interface");
    st.iface_surface = (const struct wl_interface *)dlsym(wl_lib, "wl_surface_interface");
    st.iface_seat = (const struct wl_interface *)dlsym(wl_lib, "wl_seat_interface");
    st.iface_pointer = (const struct wl_interface *)dlsym(wl_lib, "wl_pointer_interface");
    st.iface_keyboard = (const struct wl_interface *)dlsym(wl_lib, "wl_keyboard_interface");
    const struct wl_interface *iface_registry = (const struct wl_interface *)dlsym(wl_lib, "wl_registry_interface");

    if (!wl_display_connect || !wl_display_roundtrip || !wl_display_dispatch_pending || !st.proxy_marshal_constructor || !iface_registry) {
        dlclose(wl_lib);
        return -1;
    }

    st.display = wl_display_connect(NULL);
    if (!st.display) {
        dlclose(wl_lib);
        return -1;
    }

    st.xkb_lib = dlopen("libxkbcommon.so.0", RTLD_LAZY | RTLD_LOCAL);
    if (st.xkb_lib) {
        *(void **)&st.xkb_context_new = dlsym(st.xkb_lib, "xkb_context_new");
        *(void **)&st.xkb_keymap_new_from_string = dlsym(st.xkb_lib, "xkb_keymap_new_from_string");
        *(void **)&st.xkb_state_new = dlsym(st.xkb_lib, "xkb_state_new");
        *(void **)&st.xkb_state_key_get_one_sym = dlsym(st.xkb_lib, "xkb_state_key_get_one_sym");
        *(void **)&st.xkb_state_key_get_utf8 = dlsym(st.xkb_lib, "xkb_state_key_get_utf8");
        *(void **)&st.xkb_state_update_mask = dlsym(st.xkb_lib, "xkb_state_update_mask");
        *(void **)&st.xkb_state_unref = dlsym(st.xkb_lib, "xkb_state_unref");
        *(void **)&st.xkb_keymap_unref = dlsym(st.xkb_lib, "xkb_keymap_unref");
        *(void **)&st.xkb_context_unref = dlsym(st.xkb_lib, "xkb_context_unref");
        if (st.xkb_context_new) st.xkb_ctx = st.xkb_context_new(0);
    }

    st.registry = st.proxy_marshal_constructor(st.display, 1 /* get_registry */, iface_registry, NULL);
    static void (*reg_l[2])(void) = { (void (*)(void))pn_wl_reg_global, (void (*)(void))pn_wl_reg_remove };
    st.proxy_add_listener(st.registry, reg_l, &st);
    wl_display_roundtrip(st.display);

    if (!st.compositor || !st.shm || !st.xdg_wm_base || !st.iface_surface || !st.iface_shm_pool || !st.iface_buffer) {
        if (st.xkb_ctx && st.xkb_context_unref) st.xkb_context_unref(st.xkb_ctx);
        if (st.xkb_lib) dlclose(st.xkb_lib);
        if (wl_display_disconnect) wl_display_disconnect(st.display);
        dlclose(wl_lib);
        return -1;
    }

    static void (*wm_l[1])(void) = { (void (*)(void))pn_wl_xdg_ping };
    st.proxy_add_listener(st.xdg_wm_base, wm_l, &st);
    if (st.seat) {
        static void (*seat_l[2])(void) = { (void (*)(void))pn_wl_seat_caps, (void (*)(void))pn_wl_seat_name };
        st.proxy_add_listener(st.seat, seat_l, &st);
    }

    st.surface = st.proxy_marshal_constructor(st.compositor, 0 /* create_surface */, st.iface_surface, NULL);
    st.xdg_surface = st.proxy_marshal_constructor(st.xdg_wm_base, 2 /* get_xdg_surface */, &g_pn_xdg_surface_iface, NULL, st.surface);
    static void (*xsurf_l[1])(void) = { (void (*)(void))pn_wl_xdg_surf_configure };
    st.proxy_add_listener(st.xdg_surface, xsurf_l, &st);
    st.xdg_toplevel = st.proxy_marshal_constructor(st.xdg_surface, 1 /* get_toplevel */, &g_pn_xdg_toplevel_iface, NULL);
    static void (*xtop_l[2])(void) = { (void (*)(void))pn_wl_xdg_top_configure, (void (*)(void))pn_wl_xdg_top_close };
    st.proxy_add_listener(st.xdg_toplevel, xtop_l, &st);
    st.proxy_marshal(st.xdg_toplevel, 2 /* set_title */, title ? title : "PingNative");
    const char *bundle_id = getenv("PINGNATIVE_BUNDLE_ID");
    if (bundle_id && bundle_id[0]) {
        st.proxy_marshal(st.xdg_toplevel, 3 /* set_app_id */, bundle_id);
    }
    st.proxy_marshal(st.surface, 6 /* commit */);
    wl_display_roundtrip(st.display);

    if (cb.on_resize) cb.on_resize(cb.ctx, (float)st.cur_w, (float)st.cur_h, scale);

    uint64_t elapsed_ms = 0;
    st.dirty = 1;
    while (!st.closed) {
        wl_display_roundtrip(st.display);
        wl_display_dispatch_pending(st.display);
        if (cb.on_poll_reload && cb.on_poll_reload(cb.ctx)) st.dirty = 1;
        if (st.dirty && st.configured) {
            int pw = (int)(st.cur_w * scale);
            int ph = (int)(st.cur_h * scale);
            int stride = pw * 4;
            size_t size = (size_t)stride * (size_t)ph;
            char shm_path[64];
            snprintf(shm_path, sizeof(shm_path), "/tmp/pn_wl_shm_%d.bin", (int)getpid());
            FILE *fp = fopen(shm_path, "w+b");
            if (fp) {
                int fd = fileno(fp);
                if (ftruncate(fd, (off_t)size) == 0) {
                    uint8_t *px = (uint8_t *)calloc(1, size);
                    if (px) {
                        void *surf = g_gfx.cairo_image_surface_create_for_data(px, 0, pw, ph, stride);
                        if (surf) {
                            if (g_gfx.cairo_surface_set_device_scale) g_gfx.cairo_surface_set_device_scale(surf, scale, scale);
                            void *cr = g_gfx.cairo_create(surf);
                            if (cr && cb.on_draw) {
                                cb.on_draw(cb.ctx, cr, (float)st.cur_w, (float)st.cur_h);
                                g_gfx.cairo_destroy(cr);
                            }
                            g_gfx.cairo_surface_destroy(surf);
                        }
                        fwrite(px, 1, size, fp);
                        fflush(fp);
                        free(px);
                        void *pool = st.proxy_marshal_constructor(st.shm, 0 /* create_pool */, st.iface_shm_pool, NULL, fd, (int32_t)size);
                        if (pool) {
                            void *buf = st.proxy_marshal_constructor(pool, 0 /* create_buffer */, st.iface_buffer, NULL, 0, pw, ph, stride, 0 /* ARGB8888 */);
                            if (buf) {
                                st.proxy_marshal(st.surface, 1 /* attach */, buf, 0, 0);
                                st.proxy_marshal(st.surface, 2 /* damage */, 0, 0, pw, ph);
                                st.proxy_marshal(st.surface, 6 /* commit */);
                                st.proxy_destroy(buf);
                            }
                            st.proxy_destroy(pool);
                        }
                    }
                }
                fclose(fp);
                unlink(shm_path);
            }
            if (wl_display_flush) wl_display_flush(st.display);
            st.dirty = 0;
        }
        if (smoke_exit_ms > 0 && elapsed_ms >= smoke_exit_ms) break;
        usleep(16000);
        elapsed_ms += 16;
    }

    if (st.xkb_state && st.xkb_state_unref) st.xkb_state_unref(st.xkb_state);
    if (st.xkb_keymap && st.xkb_keymap_unref) st.xkb_keymap_unref(st.xkb_keymap);
    if (st.xkb_ctx && st.xkb_context_unref) st.xkb_context_unref(st.xkb_ctx);
    if (st.xkb_lib) dlclose(st.xkb_lib);
    if (wl_display_disconnect) wl_display_disconnect(st.display);
    dlclose(wl_lib);
    if (cb.on_destroy) cb.on_destroy(cb.ctx);
    return 0;
}

static void pn_linux_atspi_register(const char *app_name) {
    void *lib = dlopen("libdbus-1.so.3", RTLD_LAZY | RTLD_LOCAL);
    if (!lib) return;
    typedef struct { char *name; char *message; void *dummy[4]; } PnErr;
    void (*err_init)(PnErr *) = dlsym(lib, "dbus_error_init");
    void (*err_free)(PnErr *) = dlsym(lib, "dbus_error_free");
    void *(*bus_get)(int, PnErr *) = dlsym(lib, "dbus_bus_get");
    int (*bus_req)(void *, const char *, unsigned int, PnErr *) = dlsym(lib, "dbus_bus_request_name");
    if (err_init && bus_get && bus_req) {
        PnErr derr;
        memset(&derr, 0, sizeof(derr));
        err_init(&derr);
        void *conn = bus_get(0 /* DBUS_BUS_SESSION */, &derr);
        if (conn) {
            char svc[128];
            snprintf(svc, sizeof(svc), "org.pingnative.a11y.p%d", (int)getpid());
            (void)app_name;
            bus_req(conn, svc, 0, &derr);
        }
        if (err_free) err_free(&derr);
    }
    dlclose(lib);
}

static void pn_x11_set_window_icon(
    void *dpy,
    unsigned long win,
    unsigned long (*XInternAtom)(void *, const char *, int),
    void *xlib
) {
    if (!dpy || !win || !XInternAtom || !xlib) return;
    int (*XChangeProperty)(void *, unsigned long, unsigned long, unsigned long, int, int, const unsigned char *, int) =
        dlsym(xlib, "XChangeProperty");
    if (!XChangeProperty) return;
    unsigned long net_wm_icon = XInternAtom(dpy, "_NET_WM_ICON", 0);
    if (!net_wm_icon) return;

    const int w = 48;
    const int h = 48;
    unsigned long data[2 + 48 * 48];
    data[0] = (unsigned long)w;
    data[1] = (unsigned long)h;
    for (int y = 0; y < h; y++) {
        for (int x = 0; x < w; x++) {
            float fx = (float)x + 0.5f;
            float fy = (float)y + 0.5f;
            float dx = fabsf(fx - 24.0f) - 11.0f;
            float dy = fabsf(fy - 24.0f) - 11.0f;
            float ox = dx > 0.0f ? dx : 0.0f;
            float oy = dy > 0.0f ? dy : 0.0f;
            float sd = sqrtf(ox * ox + oy * oy) + ((dx > dy ? dx : dy) < 0.0f ? (dx > dy ? dx : dy) : 0.0f) - 10.5f;
            float bg_a = 1.0f - sd;
            if (bg_a < 0.0f) bg_a = 0.0f;
            if (bg_a > 1.0f) bg_a = 1.0f;
            if (bg_a <= 0.0f) {
                data[2 + y * w + x] = 0;
                continue;
            }
            float t = (fx + fy) / 96.0f;
            float boost = 1.08f - t * 0.20f;
            unsigned long r = (unsigned long)(37.0f * boost);
            unsigned long g = (unsigned long)(99.0f * boost);
            unsigned long b = (unsigned long)(235.0f * boost);
            if (r > 255) r = 255;
            if (g > 255) g = 255;
            if (b > 255) b = 255;
            float dist_c = sqrtf((fx - 24.0f) * (fx - 24.0f) + (fy - 24.0f) * (fy - 24.0f));
            if (dist_c >= 6.0f && dist_c <= 10.5f) {
                r = 255; g = 255; b = 255;
            } else if (dist_c <= 3.5f) {
                r = 255; g = 255; b = 255;
            }
            unsigned long a = (unsigned long)(bg_a * 255.0f);
            data[2 + y * w + x] = (a << 24) | (r << 16) | (g << 8) | b;
        }
    }
    /* XA_CARDINAL = 6, PropModeReplace = 0 */
    XChangeProperty(dpy, win, net_wm_icon, 6, 32, 0, (const unsigned char *)data, 2 + w * h);
}

int32_t pn_linux_run_window(
    const char *title,
    int32_t width,
    int32_t height,
    uint64_t smoke_exit_ms,
    PnLinuxHostCallbacks cb
) {
    float scale = pn_detect_linux_hidpi_scale();
    pn_ensure_gfx();
    pn_linux_atspi_register(title);

    const char *headless = getenv("PINGNATIVE_HEADLESS");
    const char *display_env = getenv("DISPLAY");
    const char *wayland_env = getenv("WAYLAND_DISPLAY");

    /* Strictly refuse headless fallback unless PINGNATIVE_HEADLESS=1 is explicitly opted in. */
    if (headless && strcmp(headless, "1") == 0) {
        int w = width > 0 ? width : 960;
        int h = height > 0 ? height : 680;
        if (!g_gfx.available || !g_gfx.cairo_image_surface_create) {
            if (cb.on_destroy) cb.on_destroy(cb.ctx);
            return -1;
        }
        if (cb.on_resize) cb.on_resize(cb.ctx, (float)w, (float)h, scale);
        void *surf = g_gfx.cairo_image_surface_create(0, w, h);
        if (!surf) {
            if (cb.on_destroy) cb.on_destroy(cb.ctx);
            return -1;
        }
        void *cr = g_gfx.cairo_create(surf);
        if (cr && cb.on_draw) {
            cb.on_draw(cb.ctx, cr, (float)w, (float)h);
            g_gfx.cairo_destroy(cr);
        }
        g_gfx.cairo_surface_destroy(surf);
        if (smoke_exit_ms > 0) usleep((useconds_t)(smoke_exit_ms > 2000 ? 2000 : smoke_exit_ms) * 1000);
        if (cb.on_destroy) cb.on_destroy(cb.ctx);
        return 0;
    }

    if (wayland_env && wayland_env[0]) {
        if (pn_try_run_wayland(title, width, height, scale, smoke_exit_ms, cb) == 0) {
            return 0;
        }
    }

    void *xlib = (display_env && display_env[0]) ? dlopen("libX11.so.6", RTLD_LAZY | RTLD_LOCAL) : NULL;
    if (xlib && g_gfx.available) {
        void *(*XOpenDisplay)(const char *) = dlsym(xlib, "XOpenDisplay");
        int (*XCloseDisplay)(void *) = dlsym(xlib, "XCloseDisplay");
        int (*XDefaultScreen)(void *) = dlsym(xlib, "XDefaultScreen");
        unsigned long (*XRootWindow)(void *, int) = dlsym(xlib, "XRootWindow");
        void *(*XDefaultVisual)(void *, int) = dlsym(xlib, "XDefaultVisual");
        unsigned long (*XCreateSimpleWindow)(void *, unsigned long, int, int, unsigned int, unsigned int, unsigned int, unsigned long, unsigned long) = dlsym(xlib, "XCreateSimpleWindow");
        int (*XStoreName)(void *, unsigned long, const char *) = dlsym(xlib, "XStoreName");
        int (*XSelectInput)(void *, unsigned long, long) = dlsym(xlib, "XSelectInput");
        int (*XMapWindow)(void *, unsigned long) = dlsym(xlib, "XMapWindow");
        int (*XPending)(void *) = dlsym(xlib, "XPending");
        int (*XNextEvent)(void *, PnXEvent *) = dlsym(xlib, "XNextEvent");
        unsigned long (*XInternAtom)(void *, const char *, int) = dlsym(xlib, "XInternAtom");
        int (*XSetWMProtocols)(void *, unsigned long, unsigned long *, int) = dlsym(xlib, "XSetWMProtocols");
        int (*XFlush)(void *) = dlsym(xlib, "XFlush");
        int (*XLookupString)(void *, char *, int, unsigned long *, void *) = dlsym(xlib, "XLookupString");
        void *(*XOpenIM)(void *, void *, char *, char *) = dlsym(xlib, "XOpenIM");
        int (*XCloseIM)(void *) = dlsym(xlib, "XCloseIM");
        void *(*XCreateIC)(void *, ...) = dlsym(xlib, "XCreateIC");
        void (*XDestroyIC)(void *) = dlsym(xlib, "XDestroyIC");
        int (*Xutf8LookupString)(void *, void *, char *, int, unsigned long *, int *) = dlsym(xlib, "Xutf8LookupString");
        int (*XFilterEvent)(PnXEvent *, unsigned long) = dlsym(xlib, "XFilterEvent");

        void *dpy = XOpenDisplay ? XOpenDisplay(NULL) : NULL;
        if (dpy && XCreateSimpleWindow && g_gfx.cairo_xlib_surface_create) {
            int scr = XDefaultScreen(dpy);
            unsigned long root = XRootWindow(dpy, scr);
            void *vis = XDefaultVisual(dpy, scr);
            int cur_w = width > 0 ? width : 960;
            int cur_h = height > 0 ? height : 680;
            unsigned long win = XCreateSimpleWindow(
                dpy, root, 0, 0,
                (unsigned int)(cur_w * scale), (unsigned int)(cur_h * scale),
                0, 0, 0xFFFFFF
            );
            if (XStoreName) XStoreName(dpy, win, title ? title : "PingNative");
            pn_x11_set_window_icon(dpy, win, XInternAtom, xlib);
            unsigned long wm_delete = XInternAtom ? XInternAtom(dpy, "WM_DELETE_WINDOW", 0) : 0;
            if (wm_delete && XSetWMProtocols) XSetWMProtocols(dpy, win, &wm_delete, 1);

            void *xim = XOpenIM ? XOpenIM(dpy, NULL, NULL, NULL) : NULL;
            void *xic = (xim && XCreateIC)
                ? XCreateIC(xim, "inputStyle", 0x0400 | 0x0008 /* XIMPreeditNothing | XIMStatusNothing */, "clientWindow", win, "focusWindow", win, NULL)
                : NULL;

            long mask = (1L << 15) | (1L << 0) | (1L << 2) | (1L << 17);
            if (XSelectInput) XSelectInput(dpy, win, mask);
            if (XMapWindow) XMapWindow(dpy, win);
            if (XFlush) XFlush(dpy);

            void *surf = g_gfx.cairo_xlib_surface_create(dpy, win, vis, (int)(cur_w * scale), (int)(cur_h * scale));
            if (surf && g_gfx.cairo_surface_set_device_scale) {
                g_gfx.cairo_surface_set_device_scale(surf, scale, scale);
            }
            if (cb.on_resize) cb.on_resize(cb.ctx, (float)cur_w, (float)cur_h, scale);

            /* Draw an immediate initial frame right after map so Xvfb / compositors receive pixels immediately */
            if (surf && cb.on_draw) {
                void *cr = g_gfx.cairo_create(surf);
                if (cr) {
                    cb.on_draw(cb.ctx, cr, (float)cur_w, (float)cur_h);
                    g_gfx.cairo_destroy(cr);
                }
                if (XFlush) XFlush(dpy);
            }

            uint64_t elapsed_ms = 0;
            int running = 1;
            while (running) {
                while (XPending && XPending(dpy) > 0) {
                    PnXEvent ev;
                    memset(&ev, 0, sizeof(ev));
                    XNextEvent(dpy, &ev);
                    if (XFilterEvent && XFilterEvent(&ev, win)) {
                        continue;
                    }
                    if (ev.type == 12 /* Expose */) {
                        if (surf && cb.on_draw) {
                            void *cr = g_gfx.cairo_create(surf);
                            if (cr) {
                                cb.on_draw(cb.ctx, cr, (float)cur_w, (float)cur_h);
                                g_gfx.cairo_destroy(cr);
                            }
                            if (XFlush) XFlush(dpy);
                        }
                    } else if (ev.type == 22 /* ConfigureNotify */) {
                        int nw = (int)(ev.xconfigure.width / scale);
                        int nh = (int)(ev.xconfigure.height / scale);
                        if (nw > 0 && nh > 0 && (nw != cur_w || nh != cur_h)) {
                            cur_w = nw;
                            cur_h = nh;
                            if (surf && g_gfx.cairo_xlib_surface_set_size) {
                                g_gfx.cairo_xlib_surface_set_size(surf, ev.xconfigure.width, ev.xconfigure.height);
                            }
                            if (cb.on_resize) cb.on_resize(cb.ctx, (float)cur_w, (float)cur_h, scale);
                        }
                    } else if (ev.type == 4 /* ButtonPress */) {
                        float px = (float)ev.xany.x / scale;
                        float py = (float)ev.xany.y / scale;
                        if (ev.xany.detail == 4 && cb.on_scroll) {
                            cb.on_scroll(cb.ctx, -40.0f);
                        } else if (ev.xany.detail == 5 && cb.on_scroll) {
                            cb.on_scroll(cb.ctx, 40.0f);
                        } else if (ev.xany.detail == 1 && cb.on_click) {
                            cb.on_click(cb.ctx, px, py);
                        }
                        if (surf && cb.on_draw) {
                            void *cr = g_gfx.cairo_create(surf);
                            if (cr) {
                                cb.on_draw(cb.ctx, cr, (float)cur_w, (float)cur_h);
                                g_gfx.cairo_destroy(cr);
                            }
                        }
                    } else if (ev.type == 2 /* KeyPress */) {
                        char buf[64] = {0};
                        unsigned long keysym = 0;
                        int len = 0;
                        if (xic && Xutf8LookupString) {
                            int status_im = 0;
                            len = Xutf8LookupString(xic, &ev, buf, (int)sizeof(buf) - 1, &keysym, &status_im);
                        } else if (XLookupString) {
                            len = XLookupString(&ev, buf, (int)sizeof(buf) - 1, &keysym, NULL);
                        }
                        if (keysym == 0xff08 /* XK_BackSpace */ && cb.on_key_down) {
                            cb.on_key_down(cb.ctx, "Backspace");
                        } else if (keysym == 0xff0d /* XK_Return */ && cb.on_key_down) {
                            cb.on_key_down(cb.ctx, "Enter");
                        } else if (keysym == 0xff1b /* XK_Escape */ && cb.on_key_down) {
                            cb.on_key_down(cb.ctx, "Escape");
                        } else if (len > 0 && cb.on_text_input && (!cb.has_focused_input || cb.has_focused_input(cb.ctx))) {
                            buf[len] = '\0';
                            cb.on_text_input(cb.ctx, buf);
                        }
                        if (surf && cb.on_draw) {
                            void *cr = g_gfx.cairo_create(surf);
                            if (cr) {
                                cb.on_draw(cb.ctx, cr, (float)cur_w, (float)cur_h);
                                g_gfx.cairo_destroy(cr);
                            }
                        }
                    } else if (ev.type == 33 /* ClientMessage */) {
                        if ((unsigned long)ev.xclient.data.l[0] == wm_delete) {
                            running = 0;
                        }
                    }
                }
                if (cb.on_poll_reload && cb.on_poll_reload(cb.ctx)) {
                    if (surf && cb.on_draw) {
                        void *cr = g_gfx.cairo_create(surf);
                        if (cr) {
                            cb.on_draw(cb.ctx, cr, (float)cur_w, (float)cur_h);
                            g_gfx.cairo_destroy(cr);
                        }
                        if (XFlush) XFlush(dpy);
                    }
                }
                if (smoke_exit_ms > 0 && elapsed_ms >= smoke_exit_ms) {
                    running = 0;
                    break;
                }
                usleep(16000);
                elapsed_ms += 16;
            }
            if (xic && XDestroyIC) XDestroyIC(xic);
            if (xim && XCloseIM) XCloseIM(xim);
            if (surf) g_gfx.cairo_surface_destroy(surf);
            if (XCloseDisplay) XCloseDisplay(dpy);
            dlclose(xlib);
            if (cb.on_destroy) cb.on_destroy(cb.ctx);
            return 0;
        }
        if (dpy && XCloseDisplay) XCloseDisplay(dpy);
        dlclose(xlib);
    }

    fprintf(stderr, "PingNative Linux error: could not open a Wayland or X11 window (set DISPLAY / Xvfb or WAYLAND_DISPLAY).\n");
    if (cb.on_destroy) cb.on_destroy(cb.ctx);
    return -1;
}
