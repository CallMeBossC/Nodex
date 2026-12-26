#pragma once

#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    uint32_t display_id;
    int32_t origin_x;
    int32_t origin_y;
    uint32_t pixel_width;
    uint32_t pixel_height;
    uint32_t logical_width;
    uint32_t logical_height;
    int32_t is_primary;
    int32_t is_virtual;
} NodeXDisplayInfo;

// Permissions & Displays
int32_t nodex_macos_has_screen_permission(void);
int32_t nodex_macos_request_screen_permission(void);
int32_t nodex_macos_has_accessibility_permission(void);
int32_t nodex_macos_request_accessibility_permission(void);
int32_t nodex_macos_open_settings(int32_t kind); // 0 = screen recording, 1 = accessibility
int32_t nodex_macos_list_displays(NodeXDisplayInfo *out, int32_t max_count);
void nodex_macos_lock_screen(void);
int32_t nodex_macos_is_screen_locked(void);
void nodex_macos_wake_display(void);
int32_t nodex_macos_has_physical_display(void);
uint32_t nodex_macos_ensure_virtual_display(uint32_t width, uint32_t height, uint32_t fps);
void nodex_macos_destroy_virtual_display(void);
uint32_t nodex_macos_virtual_display_id(void);
int64_t nodex_macos_clipboard_change_count(void);

// ScreenCaptureKit
typedef void (*NodeXFrameCallback)(
    void *user_data,
    const uint8_t *bgra,
    uint32_t width,
    uint32_t height,
    uint64_t pts_us
);

void *nodex_sc_start(
    uint32_t display_id,
    uint32_t width,
    uint32_t height,
    uint32_t fps,
    int32_t show_cursor,
    NodeXFrameCallback cb,
    void *user_data,
    char *err_buf,
    size_t err_buf_len
);
int32_t nodex_sc_is_stopped(void *handle, char *err_buf, size_t err_buf_len);
void nodex_sc_stop(void *handle);

// VideoToolbox Encoder (codec_type: 1 = H.264, 2 = HEVC)
typedef void (*NodeXEncodedCallback)(
    void *user_data,
    const uint8_t *annexb_data,
    size_t len,
    uint64_t pts_us,
    int32_t is_keyframe
);

void *nodex_vt_enc_create(
    uint32_t width,
    uint32_t height,
    int32_t codec_type,
    uint32_t fps,
    uint32_t bitrate_bps,
    int32_t chroma_444,
    NodeXEncodedCallback cb,
    void *user_data
);
int32_t nodex_vt_enc_encode(
    void *handle,
    const uint8_t *bgra,
    uint32_t width,
    uint32_t height,
    uint32_t stride,
    uint64_t pts_us,
    int32_t force_keyframe
);
int32_t nodex_vt_enc_set_bitrate(void *handle, uint32_t bitrate_bps);
void nodex_vt_enc_destroy(void *handle);

// VideoToolbox Decoder (codec_type: 1 = H.264, 2 = HEVC)
void *nodex_vt_dec_create(
    int32_t codec_type,
    NodeXFrameCallback cb,
    void *user_data
);
int32_t nodex_vt_dec_decode(
    void *handle,
    const uint8_t *annexb_data,
    size_t len,
    uint64_t pts_us
);
void nodex_vt_dec_destroy(void *handle);

// CGEvent Input Injection
void nodex_input_mouse_move(double x, double y, uint32_t button_mask);
void nodex_input_mouse_button(double x, double y, uint32_t button, int32_t pressed, int32_t click_count);
void nodex_input_scroll(double dx, double dy);
void nodex_input_key(uint16_t vk_code, int32_t pressed, uint32_t modifiers_mask);
void nodex_input_key_unicode(uint16_t vk_code, uint16_t utf16_char, int32_t pressed, uint32_t modifiers_mask);
void nodex_input_unicode_str(const uint16_t *chars, size_t len);

#ifdef __cplusplus
}
#endif
