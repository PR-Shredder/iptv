//! Vergroot het beeld scherper dan gewoon uitrekken, op elke grafische kaart.
//!
//! Based on AMD FidelityFX Super Resolution 1.0 (MIT, see licenses/FSR.txt): first enlarge along the edges, then sharpen.

use crate::glass::compile;
use eframe::egui::{PaintCallback, Rect, Shape, TextureId};
use eframe::egui_glow::{CallbackFn, Painter};
use eframe::glow::{self, HasContext};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

struct Programs {
    enlarge: glow::Program,
    sharpen: glow::Program,
    vertices: glow::VertexArray,
    target: glow::Framebuffer,
    enlarged: glow::Texture,
    size: [i32; 2],
}

static PROGRAMS: Mutex<Option<Programs>> = Mutex::new(None);
/// Old graphics drivers keep the plain picture.
static UNAVAILABLE: AtomicBool = AtomicBool::new(false);

const ENLARGE: &str = "
in vec2 at;
out vec4 result;
uniform sampler2D picture;
uniform vec2 from;

vec3 pixel(ivec2 p) { return texelFetch(picture, clamp(p, ivec2(0), ivec2(from) - 1), 0).rgb; }
float luma(vec3 c) { return c.r * 0.5 + c.g + c.b * 0.5; }

void direction(inout vec2 dir, inout float len, float w, float top, float left, float mid, float right, float bottom) {
    vec2 change = vec2(right - left, bottom - top);
    vec2 most = max(abs(vec2(right, bottom) - mid), abs(mid - vec2(left, top)));
    vec2 part = clamp(abs(change) / max(most, vec2(1e-5)), 0.0, 1.0);
    dir += change * w;
    len += dot(part, part) * w;
}

void tap(inout vec3 sum, inout float total, vec2 off, vec2 dir, vec2 len, float lobe, float limit, vec3 c) {
    vec2 v = vec2(dot(off, dir), dot(off, vec2(-dir.y, dir.x))) * len;
    float d = min(dot(v, v), limit);
    float b = 0.4 * d - 1.0;
    float a = lobe * d - 1.0;
    float w = (25.0 / 16.0 * b * b - 9.0 / 16.0) * a * a;
    sum += c * w;
    total += w;
}

void main() {
    vec2 p = vec2(at.x, 1.0 - at.y) * from - 0.5;
    ivec2 o = ivec2(floor(p));
    p -= floor(p);
    //     b c
    //   e f g h
    //   i j k l
    //     n o
    vec3 b = pixel(o + ivec2(0, -1)), c = pixel(o + ivec2(1, -1));
    vec3 e = pixel(o + ivec2(-1, 0)), f = pixel(o), g = pixel(o + ivec2(1, 0)), h = pixel(o + ivec2(2, 0));
    vec3 i = pixel(o + ivec2(-1, 1)), j = pixel(o + ivec2(0, 1)), k = pixel(o + ivec2(1, 1)), l = pixel(o + ivec2(2, 1));
    vec3 n = pixel(o + ivec2(0, 2)), q = pixel(o + ivec2(1, 2));
    float fl = luma(f), gl = luma(g), jl = luma(j), kl = luma(k);
    vec2 dir = vec2(0.0);
    float len = 0.0;
    direction(dir, len, (1.0 - p.x) * (1.0 - p.y), luma(b), luma(e), fl, gl, jl);
    direction(dir, len, p.x * (1.0 - p.y), luma(c), fl, gl, luma(h), kl);
    direction(dir, len, (1.0 - p.x) * p.y, fl, luma(i), jl, kl, luma(n));
    direction(dir, len, p.x * p.y, gl, jl, kl, luma(l), luma(q));
    dir = dot(dir, dir) < 1.0 / 32768.0 ? vec2(1.0, 0.0) : normalize(dir);
    len = 0.25 * len * len;
    float stretch = 1.0 / max(abs(dir.x), abs(dir.y));
    vec2 shape = vec2(1.0 + (stretch - 1.0) * len, 1.0 - 0.5 * len);
    float lobe = 0.5 - 0.29 * len;
    float limit = 1.0 / lobe;
    vec3 sum = vec3(0.0);
    float total = 0.0;
    tap(sum, total, vec2(0.0, -1.0) - p, dir, shape, lobe, limit, b);
    tap(sum, total, vec2(1.0, -1.0) - p, dir, shape, lobe, limit, c);
    tap(sum, total, vec2(-1.0, 0.0) - p, dir, shape, lobe, limit, e);
    tap(sum, total, vec2(0.0, 0.0) - p, dir, shape, lobe, limit, f);
    tap(sum, total, vec2(1.0, 0.0) - p, dir, shape, lobe, limit, g);
    tap(sum, total, vec2(2.0, 0.0) - p, dir, shape, lobe, limit, h);
    tap(sum, total, vec2(-1.0, 1.0) - p, dir, shape, lobe, limit, i);
    tap(sum, total, vec2(0.0, 1.0) - p, dir, shape, lobe, limit, j);
    tap(sum, total, vec2(1.0, 1.0) - p, dir, shape, lobe, limit, k);
    tap(sum, total, vec2(2.0, 1.0) - p, dir, shape, lobe, limit, l);
    tap(sum, total, vec2(0.0, 2.0) - p, dir, shape, lobe, limit, n);
    tap(sum, total, vec2(1.0, 2.0) - p, dir, shape, lobe, limit, q);
    // Without these limits, hard edges get halos.
    result = vec4(clamp(sum / total, min(min(f, g), min(j, k)), max(max(f, g), max(j, k))), 1.0);
}";

const SHARPEN: &str = "
in vec2 at;
out vec4 result;
uniform sampler2D picture;
uniform vec2 from;
// From 0 to 1, and how many pixels on the screen one of the stream takes.
uniform float strength;
uniform float scale;

vec3 pixel(ivec2 p) { return texelFetch(picture, clamp(p, ivec2(0), ivec2(from) - 1), 0).rgb; }
float luma(vec3 c) { return c.r * 0.5 + c.g + c.b * 0.5; }

// The average around a pixel, and the darkest and lightest there.
float around(ivec2 p, float far, inout float low, inout float high) {
    int a = max(int(far + 0.5), 1), b = max(int(far * 0.7 + 0.5), 1);
    float sum = 0.0;
    for (int i = 0; i < 8; i++) {
        ivec2 o = i < 4 ? ivec2(i == 0 ? a : i == 1 ? -a : 0, i == 2 ? a : i == 3 ? -a : 0) : ivec2((i & 1) == 0 ? b : -b, i < 6 ? b : -b);
        float l = luma(pixel(p + o));
        low = min(low, l);
        high = max(high, l);
        sum += l;
    }
    return sum / 8.0;
}

void main() {
    ivec2 p = ivec2(at * from);
    vec3 b = pixel(p + ivec2(0, 1)), d = pixel(p - ivec2(1, 0)), e = pixel(p), f = pixel(p + ivec2(1, 0)), h = pixel(p - ivec2(0, 1));
    vec3 low = min(min(b, d), min(f, h)), high = max(max(b, d), max(f, h));
    vec3 down = min(low, e) / max(4.0 * high, vec3(1e-4));
    vec3 up = (1.0 - max(high, e)) / min(4.0 * low - 4.0, vec3(-1e-4));
    vec3 most = max(-down, up);
    float lobe = max(-0.1875, min(max(most.r, max(most.g, most.b)), 0.0)) * (0.5 + 0.5 * strength);
    // Noise, such as compression blocks, is sharpened less.
    float bl = luma(b), dl = luma(d), el = luma(e), fl = luma(f), hl = luma(h);
    float range = max(max(max(bl, dl), max(fl, hl)), el) - min(min(min(bl, dl), min(fl, hl)), el);
    lobe *= 1.0 - 0.5 * clamp(abs(0.25 * (bl + dl + fl + hl) - el) / max(range, 1e-4), 0.0, 1.0);
    vec3 sharp = clamp((lobe * (b + d + f + h) + e) / (4.0 * lobe + 1.0), 0.0, 1.0);
    // Most streams are softer than their size: bring back detail a little further away too, and some depth.
    float darkest = el, lightest = el, unused = 0.0;
    float fine = el - around(p, scale * 1.2, darkest, lightest);
    float coarse = el - around(p, scale * 5.0, unused, unused);
    // Hardly visible differences are noise.
    fine *= smoothstep(0.006, 0.04, abs(fine));
    float more = (fine * 1.5 + clamp(coarse, -0.25, 0.25) * 0.22) * strength;
    float margin = (lightest - darkest) * 0.18;
    more = clamp(el + more, darkest - margin, lightest + margin) - el;
    result = vec4(clamp(sharp + more * 0.5, 0.0, 1.0), 1.0);
}";

/// The picture, enlarged to `rect` and sharpened by 0 to 1. `source` is its size in the stream. Nothing when this graphics driver can't do it.
pub fn shape(rect: Rect, texture: TextureId, from: [usize; 2], source: [usize; 2], strength: f32) -> Option<Shape> {
    if UNAVAILABLE.load(Ordering::Relaxed) {
        return None;
    }
    let paint = move |info: eframe::egui::PaintCallbackInfo, painter: &Painter| {
        let view = info.viewport_in_pixels();
        let Some(texture) = painter.texture(texture).filter(|_| view.width_px > 0 && view.height_px > 0) else { return };
        let gl = painter.gl();
        let mut programs = PROGRAMS.lock().unwrap();
        // SAFETY: only valid objects of the current context; egui sets its own state again after a callback.
        unsafe {
            if programs.is_none() {
                match create(gl) {
                    Ok(new) => *programs = Some(new),
                    Err(error) => {
                        log::warn!("upscale: {error}");
                        UNAVAILABLE.store(true, Ordering::Relaxed);
                        return;
                    }
                }
            }
            let Some(p) = programs.as_mut() else { return };
            let size = [view.width_px, view.height_px];
            gl.active_texture(glow::TEXTURE0);
            if p.size != size {
                gl.bind_texture(glow::TEXTURE_2D, Some(p.enlarged));
                gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, size[0], size[1], 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
                p.size = size;
            }
            gl.bind_vertex_array(Some(p.vertices));
            let draw = |program, picture, from: [f32; 2]| {
                gl.use_program(Some(program));
                gl.bind_texture(glow::TEXTURE_2D, Some(picture));
                gl.uniform_1_i32(gl.get_uniform_location(program, "picture").as_ref(), 0);
                gl.uniform_2_f32(gl.get_uniform_location(program, "from").as_ref(), from[0], from[1]);
                gl.uniform_1_f32(gl.get_uniform_location(program, "strength").as_ref(), strength);
                gl.uniform_1_f32(gl.get_uniform_location(program, "scale").as_ref(), (size[1] as f32 / source[1].max(1) as f32).max(1.0));
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            };
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(p.target));
            gl.disable(glow::SCISSOR_TEST);
            gl.viewport(0, 0, size[0], size[1]);
            draw(p.enlarge, texture, from.map(|n| n as f32));
            gl.bind_framebuffer(glow::FRAMEBUFFER, painter.intermediate_fbo());
            gl.enable(glow::SCISSOR_TEST);
            gl.viewport(view.left_px, view.from_bottom_px, size[0], size[1]);
            draw(p.sharpen, p.enlarged, size.map(|n| n as f32));
        }
    };
    Some(PaintCallback { rect, callback: Arc::new(CallbackFn::new(paint)) }.into())
}

unsafe fn create(gl: &glow::Context) -> Result<Programs, String> {
    // SAFETY: called with the current context.
    unsafe {
        let (enlarge, sharpen) = (compile(gl, ENLARGE)?, compile(gl, SHARPEN)?);
        let enlarged = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(enlarged));
        // Without mipmaps, the default filter would make the texture unusable.
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
        gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, 1, 1, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
        let target = gl.create_framebuffer()?;
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target));
        gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(enlarged), 0);
        let complete = gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
        gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        if !complete {
            return Err("framebuffer".into());
        }
        Ok(Programs { enlarge, sharpen, vertices: gl.create_vertex_array()?, target, enlarged, size: [1; 2] })
    }
}
