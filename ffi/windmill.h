/* C interface of windmill-ffi (build: cargo build -p windmill-ffi --release).
 * Frame layout constants: see `layout` in ffi/src/lib.rs (all values are float).
 * Pointers returned by wm_frame / wm_audio_ptr / wm_style_json stay valid until the next call on the
 * same handle. All functions accept NULL handles. */
#ifndef WINDMILL_H
#define WINDMILL_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct WmInstance WmInstance;

uint32_t     wm_layout_version(void);
uint32_t     wm_note_count(void);
uint32_t     wm_style_count(void);

/* start_mode: 0 balanced (proof), 1 random, 2 hull edge */
WmInstance*  wm_create(float width, float height, uint32_t num_points, uint32_t seed, uint32_t start_mode);
void         wm_destroy(WmInstance* h);
void         wm_reset(WmInstance* h, uint32_t num_points, uint32_t seed, uint32_t start_mode);
void         wm_resize(WmInstance* h, float width, float height);

void         wm_set_speed(WmInstance* h, float radians_per_sec);
void         wm_set_clockwise(WmInstance* h, uint32_t clockwise);
void         wm_set_trail_seconds(WmInstance* h, float seconds);
void         wm_set_max_sounds_per_sec(WmInstance* h, float rate);
/* applies a style preset's effect lifetimes (chords, ripples) */
void         wm_set_style(WmInstance* h, uint32_t index);

/* style preset as UTF-8 JSON (not NUL-terminated); length via wm_text_len */
const uint8_t* wm_style_json(WmInstance* h, uint32_t index);
uint32_t     wm_text_len(WmInstance* h);

/* >= 0: index of the new point; -1 out of bounds, -2 too close, -3 collinear, -4 full */
int32_t      wm_add_point(WmInstance* h, float x, float y);

/* returns number of hit events; call with dt = 0 while paused */
uint32_t     wm_step(WmInstance* h, float dt);
uint32_t     wm_step_to_next_hit(WmInstance* h);

const float* wm_frame(WmInstance* h);
uint32_t     wm_frame_len(WmInstance* h);

/* instrument: 0 pluck, 1 bell, 2 marimba, 3 click. Returns sample count (mono). */
uint32_t     wm_render_note(WmInstance* h, uint32_t instrument, uint32_t note, float sample_rate);
const float* wm_audio_ptr(WmInstance* h);

#ifdef __cplusplus
}
#endif

#endif /* WINDMILL_H */
