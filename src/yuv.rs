//! Tekent het beeld zoals de decoder het maakt: helderheid en kleur apart. De grafische kaart maakt er kleuren van.
//!
//! A picture as RGBA is 8 MB in Full HD, and VLC would compute every pixel of it on the processor. This way it is 3 MB and
//! nothing is computed, which a television box can keep up with at 50 pictures a second.

use crate::glass::compile;
use eframe::egui::{PaintCallback, Rect, Shape};
use eframe::egui_glow::{CallbackFn, Painter};
use eframe::glow::{self, HasContext};
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Length of a line in memory. The converters of VLC write in steps of 32, also in the color at half the width.
pub fn pitch(width: usize) -> usize {
    width.next_multiple_of(64)
}

/// Where brightness and both colors are in memory.
pub fn parts([width, height]: [usize; 2]) -> [Range<usize>; 3] {
    let light = pitch(width) * height;
    let color = pitch(width) / 2 * height.div_ceil(2);
    [0..light, light..light + color, light + color..light + 2 * color]
}

type Upload = Box<dyn Fn(&mut dyn FnMut([usize; 2], &[u8])) + Send + Sync>;

/// The newest picture of a player; `fetch` hands it over only when it is new.
pub struct Picture {
    size: [usize; 2],
    fetch: Upload,
}

impl Picture {
    pub fn new(size: [usize; 2], fetch: impl Fn(&mut dyn FnMut([usize; 2], &[u8])) + Send + Sync + 'static) -> Self {
        Self { size, fetch: Box::new(fetch) }
    }
}

struct Program {
    program: glow::Program,
    vertices: glow::VertexArray,
    planes: [glow::Texture; 3],
    size: [usize; 2],
}

static PROGRAM: Mutex<Option<Program>> = Mutex::new(None);
/// An old graphics driver: then pictures come as RGBA again.
static UNAVAILABLE: AtomicBool = AtomicBool::new(false);

pub fn available() -> bool {
    !UNAVAILABLE.load(Ordering::Relaxed)
}

const FRAGMENT: &str = "
in vec2 at;
out vec4 result;
uniform sampler2D light;
uniform sampler2D blue;
uniform sampler2D red;
uniform vec2 part;    // of a line in memory that is picture
uniform vec2 size;    // on the screen, in pixels
uniform float radius;
uniform bool sharp;   // high definition has other colors than the old television
void main() {
    vec2 p = vec2(at.x, 1.0 - at.y) * part;
    float y = 1.1644 * (texture(light, p).r - 0.0627);
    float u = texture(blue, p).r - 0.502, v = texture(red, p).r - 0.502;
    vec3 color = sharp ? vec3(y + 1.7927 * v, y - 0.2132 * u - 0.5329 * v, y + 2.1124 * u) : vec3(y + 1.596 * v, y - 0.3918 * u - 0.813 * v, y + 2.0172 * u);
    vec2 q = abs((at - 0.5) * size) - size * 0.5 + radius;
    float mask = clamp(0.5 - (length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius), 0.0, 1.0);
    result = vec4(clamp(color, 0.0, 1.0) * mask, mask);
}";

/// The picture, stretched to `rect`.
pub fn shape(rect: Rect, radius: f32, picture: Picture) -> Shape {
    let paint = move |info: eframe::egui::PaintCallbackInfo, painter: &Painter| {
        let view = info.viewport_in_pixels();
        let gl = painter.gl();
        let mut program = PROGRAM.lock().unwrap();
        // SAFETY: only valid objects of the current context; egui sets its own state again after a callback.
        unsafe {
            if program.is_none() {
                match create(gl) {
                    Ok(new) => *program = Some(new),
                    Err(error) => {
                        log::warn!("yuv: {error}");
                        UNAVAILABLE.store(true, Ordering::Relaxed);
                        return;
                    }
                }
            }
            let Some(p) = program.as_mut() else { return };
            (picture.fetch)(&mut |size, pixels| upload(gl, p, size, pixels));
            if p.size[0] == 0 {
                return;
            }
            gl.use_program(Some(p.program));
            let at = |name| gl.get_uniform_location(p.program, name);
            for (i, name) in ["light", "blue", "red"].into_iter().enumerate() {
                gl.active_texture(glow::TEXTURE0 + i as u32);
                gl.bind_texture(glow::TEXTURE_2D, Some(p.planes[i]));
                gl.uniform_1_i32(at(name).as_ref(), i as i32);
            }
            gl.active_texture(glow::TEXTURE0);
            gl.uniform_2_f32(at("part").as_ref(), p.size[0] as f32 / pitch(p.size[0]) as f32, 1.0);
            gl.uniform_2_f32(at("size").as_ref(), view.width_px as f32, view.height_px as f32);
            gl.uniform_1_f32(at("radius").as_ref(), radius * info.pixels_per_point);
            gl.uniform_1_i32(at("sharp").as_ref(), i32::from(picture.size[1] > 576));
            gl.bind_vertex_array(Some(p.vertices));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        }
    };
    PaintCallback { rect, callback: Arc::new(CallbackFn::new(paint)) }.into()
}

unsafe fn upload(gl: &glow::Context, p: &mut Program, size: [usize; 2], pixels: &[u8]) {
    let (new, parts) = (p.size != size, parts(size));
    // SAFETY: called with the current context; every part is as long as its texture.
    unsafe {
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        for (i, part) in parts.into_iter().enumerate() {
            let half = if i == 0 { 1 } else { 2 };
            let [w, h] = [(pitch(size[0]) / half) as i32, size[1].div_ceil(half) as i32];
            let data = glow::PixelUnpackData::Slice(Some(&pixels[part]));
            gl.bind_texture(glow::TEXTURE_2D, Some(p.planes[i]));
            if new {
                gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::R8 as i32, w, h, 0, glow::RED, glow::UNSIGNED_BYTE, data);
            } else {
                gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, w, h, glow::RED, glow::UNSIGNED_BYTE, data);
            }
        }
    }
    p.size = size;
}

unsafe fn create(gl: &glow::Context) -> Result<Program, String> {
    // SAFETY: called with the current context.
    unsafe {
        let program = compile(gl, FRAGMENT)?;
        let planes = [gl.create_texture()?, gl.create_texture()?, gl.create_texture()?];
        for plane in planes {
            gl.bind_texture(glow::TEXTURE_2D, Some(plane));
            for (name, value) in [(glow::TEXTURE_MIN_FILTER, glow::LINEAR), (glow::TEXTURE_MAG_FILTER, glow::LINEAR), (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE)] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
            }
        }
        Ok(Program { program, vertices: gl.create_vertex_array()?, planes, size: [0; 2] })
    }
}

#[cfg(test)]
mod tests {
    use super::{parts, pitch};

    #[test]
    fn the_planes_lie_behind_each_other() {
        for size in [[1920, 1080], [720, 576], [1366, 767], [1, 1]] {
            let [light, blue, red] = parts(size);
            assert!(pitch(size[0]) >= size[0] && pitch(size[0]) / 2 * 2 == pitch(size[0]));
            assert_eq!((light.end, blue.end), (blue.start, red.start));
            assert!(blue.len() >= size[0].div_ceil(2) * size[1].div_ceil(2) && blue.len() == red.len());
        }
        // Less than half of what RGBA takes.
        assert!(parts([1920, 1080])[2].end * 2 < 1920 * 1080 * 4);
    }
}
