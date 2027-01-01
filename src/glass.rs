//! Matglas: vervaagt wat er al op het scherm staat, op de grafische kaart.

use eframe::egui::{Color32, PaintCallback, Rect, Shape, Stroke, StrokeKind, epaint::RectShape};
use eframe::egui_glow::{CallbackFn, Painter};
use eframe::glow::{self, HasContext};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

struct Program {
    program: glow::Program,
    texture: glow::Texture,
    vertices: glow::VertexArray,
}

static PROGRAM: Mutex<Option<Program>> = Mutex::new(None);
/// Old graphics drivers get a plain see-through panel instead.
static UNAVAILABLE: AtomicBool = AtomicBool::new(false);

const VERTEX: &str = "
out vec2 at;
void main() {
    at = vec2(gl_VertexID & 1, gl_VertexID >> 1);
    gl_Position = vec4(at * 2.0 - 1.0, 0.0, 1.0);
}";
const FRAGMENT: &str = "
in vec2 at;
out vec4 result;
uniform sampler2D behind;
uniform vec2 size;    // of the panel, in pixels
uniform vec2 origin;  // of the panel within the copied part
uniform vec2 copied;  // size of the copied part
uniform vec4 tint;
uniform float radius;
uniform float blur;
uniform float line;
uniform float opacity;
void main() {
    vec2 p = at * size;
    vec3 sum = vec3(0.0);
    for (int i = 0; i < 24; i++) {
        float r = sqrt((float(i) + 0.5) / 24.0) * blur;
        float a = float(i) * 2.39996;
        sum += textureLod(behind, (origin + p + r * vec2(cos(a), sin(a))) / copied, log2(max(blur * 0.3, 1.0))).rgb;
    }
    vec3 color = sum / 24.0;
    color = mix(vec3(dot(color, vec3(0.3, 0.59, 0.11))), color, 1.35);
    color = mix(clamp(color, 0.0, 1.0), tint.rgb, tint.a);
    vec2 q = abs(p - size * 0.5) - size * 0.5 + radius;
    float edge = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
    // The light comes from above.
    color += smoothstep(-line - 0.5, -line + 0.5, edge) * mix(0.10, 0.30, at.y);
    float mask = clamp(0.5 - edge, 0.0, 1.0) * opacity;
    result = vec4(min(color, 1.0) * mask, mask);
}";

/// A glass panel over everything drawn before it.
pub fn shape(rect: Rect, radius: f32, tint: Color32, opacity: f32) -> Shape {
    if UNAVAILABLE.load(Ordering::Relaxed) {
        let fill = tint.gamma_multiply(opacity);
        return RectShape::new(rect, radius, fill, Stroke::new(1.0, Color32::from_white_alpha(40).gamma_multiply(opacity)), StrokeKind::Inside).into();
    }
    let paint = move |info: eframe::egui::PaintCallbackInfo, painter: &Painter| {
        let view = info.viewport_in_pixels();
        let scale = info.pixels_per_point;
        let blur = 20.0 * scale;
        let pad = blur as i32;
        let (left, bottom) = ((view.left_px - pad).max(0), (view.from_bottom_px - pad).max(0));
        let right = (view.left_px + view.width_px + pad).min(info.screen_size_px[0] as i32);
        let top = (view.from_bottom_px + view.height_px + pad).min(info.screen_size_px[1] as i32);
        if right <= left || top <= bottom || view.width_px <= 0 || view.height_px <= 0 {
            return;
        }
        let gl = painter.gl();
        let mut program = PROGRAM.lock().unwrap();
        if program.is_none() {
            match unsafe { create(gl) } {
                Ok(new) => *program = Some(new),
                Err(error) => {
                    log::warn!("glass: {error}");
                    UNAVAILABLE.store(true, Ordering::Relaxed);
                    return;
                }
            }
        }
        let Some(p) = program.as_ref() else { return };
        // SAFETY: only valid objects of the current context; egui sets its own state again after a callback.
        unsafe {
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(p.texture));
            gl.copy_tex_image_2d(glow::TEXTURE_2D, 0, glow::RGB, left, bottom, right - left, top - bottom, 0);
            gl.generate_mipmap(glow::TEXTURE_2D);
            gl.use_program(Some(p.program));
            let at = |name| gl.get_uniform_location(p.program, name);
            gl.uniform_1_i32(at("behind").as_ref(), 0);
            gl.uniform_2_f32(at("size").as_ref(), view.width_px as f32, view.height_px as f32);
            gl.uniform_2_f32(at("origin").as_ref(), (view.left_px - left) as f32, (view.from_bottom_px - bottom) as f32);
            gl.uniform_2_f32(at("copied").as_ref(), (right - left) as f32, (top - bottom) as f32);
            let [r, g, b, a] = tint.to_srgba_unmultiplied().map(|c| c as f32 / 255.0);
            gl.uniform_4_f32(at("tint").as_ref(), r, g, b, a);
            gl.uniform_1_f32(at("radius").as_ref(), (radius * scale).min(view.width_px.min(view.height_px) as f32 / 2.0));
            gl.uniform_1_f32(at("blur").as_ref(), blur);
            gl.uniform_1_f32(at("line").as_ref(), scale);
            gl.uniform_1_f32(at("opacity").as_ref(), opacity);
            gl.bind_vertex_array(Some(p.vertices));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        }
    };
    PaintCallback { rect, callback: Arc::new(CallbackFn::new(paint)) }.into()
}

/// A program that fills the viewport with `fragment`.
pub unsafe fn compile(gl: &glow::Context, fragment: &str) -> Result<glow::Program, String> {
    let header = if gl.version().is_embedded { "#version 300 es\nprecision highp float;" } else { "#version 330" };
    // SAFETY: called with the current context.
    unsafe {
        let program = gl.create_program()?;
        for (kind, source) in [(glow::VERTEX_SHADER, VERTEX), (glow::FRAGMENT_SHADER, fragment)] {
            let shader = gl.create_shader(kind)?;
            gl.shader_source(shader, &format!("{header}\n{source}"));
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                return Err(gl.get_shader_info_log(shader));
            }
            gl.attach_shader(program, shader);
            gl.delete_shader(shader);
        }
        gl.link_program(program);
        if !gl.get_program_link_status(program) {
            return Err(gl.get_program_info_log(program));
        }
        Ok(program)
    }
}

unsafe fn create(gl: &glow::Context) -> Result<Program, String> {
    // SAFETY: called with the current context.
    unsafe {
        let program = compile(gl, FRAGMENT)?;
        let texture = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        for (name, value) in [
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
        }
        Ok(Program { program, texture, vertices: gl.create_vertex_array()? })
    }
}
