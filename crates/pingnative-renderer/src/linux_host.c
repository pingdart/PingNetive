#define _POSIX_C_SOURCE 200809L
#include <dlfcn.h>
#include <math.h>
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

void pn_linux_run_window(
    const char *title,
    int32_t width,
    int32_t height,
    uint64_t smoke_exit_ms,
    PnLinuxHostCallbacks cb
) {
    float scale = pn_detect_linux_hidpi_scale();
    pn_ensure_gfx();

    const char *headless = getenv("PINGNATIVE_HEADLESS");
    const char *display_env = getenv("DISPLAY");
    const char *wayland_env = getenv("WAYLAND_DISPLAY");

    void *xlib = (!headless && (display_env || !wayland_env))
        ? dlopen("libX11.so.6", RTLD_LAZY | RTLD_LOCAL)
        : NULL;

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
            unsigned long wm_delete = XInternAtom ? XInternAtom(dpy, "WM_DELETE_WINDOW", 0) : 0;
            if (wm_delete && XSetWMProtocols) XSetWMProtocols(dpy, win, &wm_delete, 1);

            /* Expose | KeyPress | ButtonPress | StructureNotify */
            long mask = (1L << 15) | (1L << 0) | (1L << 2) | (1L << 17);
            if (XSelectInput) XSelectInput(dpy, win, mask);
            if (XMapWindow) XMapWindow(dpy, win);
            if (XFlush) XFlush(dpy);

            void *surf = g_gfx.cairo_xlib_surface_create(dpy, win, vis, (int)(cur_w * scale), (int)(cur_h * scale));
            if (surf && g_gfx.cairo_surface_set_device_scale) {
                g_gfx.cairo_surface_set_device_scale(surf, scale, scale);
            }
            if (cb.on_resize) cb.on_resize(cb.ctx, (float)cur_w, (float)cur_h, scale);

            uint64_t elapsed_ms = 0;
            int running = 1;
            while (running) {
                while (XPending && XPending(dpy) > 0) {
                    PnXEvent ev;
                    memset(&ev, 0, sizeof(ev));
                    XNextEvent(dpy, &ev);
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
                    } else if (ev.type == 2 /* KeyPress */ && XLookupString) {
                        char buf[64] = {0};
                        unsigned long keysym = 0;
                        int len = XLookupString(&ev, buf, (int)sizeof(buf) - 1, &keysym, NULL);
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
            if (surf) g_gfx.cairo_surface_destroy(surf);
            if (XCloseDisplay) XCloseDisplay(dpy);
            dlclose(xlib);
            if (cb.on_destroy) cb.on_destroy(cb.ctx);
            return;
        }
        if (dpy && XCloseDisplay) XCloseDisplay(dpy);
        dlclose(xlib);
    }

    /* Headless / Wayland shm offscreen render fallback (ensures smoke tests & CI headless render cleanly) */
    int w = width > 0 ? width : 960;
    int h = height > 0 ? height : 680;
    if (cb.on_resize) cb.on_resize(cb.ctx, (float)w, (float)h, scale);
    if (g_gfx.available && g_gfx.cairo_image_surface_create) {
        void *surf = g_gfx.cairo_image_surface_create(0, w, h);
        if (surf) {
            void *cr = g_gfx.cairo_create(surf);
            if (cr && cb.on_draw) {
                cb.on_draw(cb.ctx, cr, (float)w, (float)h);
                g_gfx.cairo_destroy(cr);
            }
            g_gfx.cairo_surface_destroy(surf);
        }
    } else if (cb.on_draw) {
        cb.on_draw(cb.ctx, NULL, (float)w, (float)h);
    }
    if (smoke_exit_ms > 0) {
        usleep((useconds_t)(smoke_exit_ms > 2000 ? 2000 : smoke_exit_ms) * 1000);
    }
    if (cb.on_destroy) cb.on_destroy(cb.ctx);
}
