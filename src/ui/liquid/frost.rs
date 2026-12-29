//! Blur and bend the player's own pixels under open menus. All samples stay
//! on the GPU. The desktop underneath the player is handled by the system compositor.
use super::{Canvas, Rect};
use eframe::{egui, egui_glow, glow as gl};
use gl::HasContext;
use parking_lot::Mutex;
use std::sync::Arc;

const VERTEX: &str = r#"#version 330 core
void main() {
    vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
"#;

const FRAGMENT: &str = r#"#version 330 core
uniform sampler2D image;
uniform vec4 bounds;
uniform vec2 lens;
out vec4 out_color;
void main() {
    vec2 size = bounds.zw;
    vec2 pt = gl_FragCoord.xy - bounds.xy;
    vec2 p = pt - size * 0.5;
    vec2 q = abs(p) - size * 0.5 + lens.x;
    float depth = lens.x - length(max(q, 0.0)) - min(max(q.x,q.y),0.0);
    if (depth < 0.9) discard;
    // Pull the reflection gently into the meniscus at the glass edge.
    vec2 normal = sign(p) * max(q,0.0);
    float edge = 1.0 - smoothstep(0.0, max(1.0,lens.x), depth);
    pt -= normal / max(1.0, length(normal)) * (edge * 8.0 * lens.y);
    // A tent filter at fractional mip level gives a soft, isotropic blur
    // without a large kernel at high DPI. The framebuffer is premultiplied.
    float lod = max(0.0,log2(6.0*lens.y));
    vec4 sum = vec4(0.0);
    for (int y = -1; y <= 1; ++y) {
        for (int x = -1; x <= 1; ++x) {
            float weight = float((2 - abs(x)) * (2 - abs(y)));
            vec2 delta = vec2(x,y) * (6.0*lens.y);
            sum += weight * textureLod(image,(pt + delta) / size,lod);
        }
    }
    out_color = sum / 16.0;
}
"#;

#[derive(Clone, Default)]
pub(crate) struct Frost(Arc<Mutex<State>>);

#[derive(Default)]
enum State {
    #[default]
    Cold,
    Unavailable,
    Ready(Pass),
}

impl Frost {
    #[cfg(debug_assertions)]
    pub(crate) fn allocated(&self) -> bool {
        matches!(*self.0.lock(), State::Ready(_))
    }

    pub(crate) fn paint(&self, c: &Canvas, area: Rect, radius: f32) -> bool {
        let rect = c.rect(area);
        if !c.p.clip_rect().contains_rect(rect) || !c.ctx().screen_rect().contains_rect(rect) {
            return false;
        }
        let ready = match &*self.0.lock() {
            State::Unavailable => return false,
            State::Cold => false,
            State::Ready(_) => true,
        };
        let scale = c.s * c.ctx().pixels_per_point();
        let state = self.clone();
        let ctx = c.ctx().clone();
        let callback = egui_glow::CallbackFn::new(move |info, painter| {
            let gl = painter.gl();
            let mut data = state.0.lock();
            // SAFETY: the callback runs in the root viewport with its GL
            // context current. egui restores program, VAO and blend state.
            unsafe {
                if matches!(*data, State::Cold) {
                    *data = Pass::create(gl).map_or(State::Unavailable, State::Ready);
                    ctx.request_repaint();
                }
                if let State::Ready(pass) = &mut *data {
                    if !pass.draw(gl, info, radius * scale, scale) {
                        pass.destroy(gl);
                        *data = State::Unavailable;
                        ctx.request_repaint();
                    }
                }
            }
        });
        c.p.add(egui::PaintCallback {
            rect,
            callback: Arc::new(callback),
        });
        ready
    }

    pub(crate) fn release_after_frame(&self, c: &Canvas) {
        let state = self.clone();
        let callback = egui_glow::CallbackFn::new(move |_, painter| state.release(painter.gl()));
        c.p.add(egui::PaintCallback {
            rect: c.ctx().screen_rect(),
            callback: Arc::new(callback),
        });
    }

    pub(crate) fn release(&self, gl: &gl::Context) {
        if let State::Ready(pass) = std::mem::take(&mut *self.0.lock()) {
            // SAFETY: called during the main render pass or eframe shutdown.
            unsafe { pass.destroy(gl) }
        }
    }
}

struct Pass {
    program: gl::Program,
    texture: gl::Texture,
    vao: gl::VertexArray,
    size: [i32; 2],
}
impl Pass {
    unsafe fn create(gl: &gl::Context) -> Option<Self> {
        let version = gl.version();
        if version.is_embedded || (version.major, version.minor) < (3, 3) {
            return None;
        }
        let program = gl.create_program().ok()?;
        for (kind, code) in [(gl::VERTEX_SHADER, VERTEX), (gl::FRAGMENT_SHADER, FRAGMENT)] {
            let Ok(shader) = gl.create_shader(kind) else {
                gl.delete_program(program);
                return None;
            };
            gl.shader_source(shader, code);
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                gl.delete_shader(shader);
                gl.delete_program(program);
                return None;
            }
            gl.attach_shader(program, shader);
            gl.delete_shader(shader);
        }
        gl.link_program(program);
        if !gl.get_program_link_status(program) {
            gl.delete_program(program);
            return None;
        }
        let Ok(vao) = gl.create_vertex_array() else {
            gl.delete_program(program);
            return None;
        };
        let Ok(texture) = gl.create_texture() else {
            gl.delete_vertex_array(vao);
            gl.delete_program(program);
            return None;
        };
        Some(Self {
            program,
            texture,
            vao,
            size: [0, 0],
        })
    }

    unsafe fn draw(
        &mut self,
        gl: &gl::Context,
        info: egui::PaintCallbackInfo,
        radius: f32,
        scale: f32,
    ) -> bool {
        let view = info.viewport_in_pixels();
        let (x, y) = (view.left_px, view.from_bottom_px);
        let (w, h) = (view.width_px, view.height_px);
        if w < 2 || h < 2 {
            return true;
        }
        // This pass is only used with the native default framebuffer, whose
        // samples are resolved by the GL implementation on copy.
        if gl
            .get_parameter_framebuffer(gl::READ_FRAMEBUFFER_BINDING)
            .is_some()
        {
            return false;
        }
        let prev = gl.get_parameter_texture(gl::TEXTURE_BINDING_2D);
        gl.bind_texture(gl::TEXTURE_2D, Some(self.texture));
        if self.size != [w, h] {
            self.size = [w, h];
            for (key, value) in [
                (gl::TEXTURE_WRAP_S, gl::CLAMP_TO_EDGE),
                (gl::TEXTURE_WRAP_T, gl::CLAMP_TO_EDGE),
                (gl::TEXTURE_MIN_FILTER, gl::LINEAR_MIPMAP_LINEAR),
                (gl::TEXTURE_MAG_FILTER, gl::LINEAR),
            ] {
                gl.tex_parameter_i32(gl::TEXTURE_2D, key, value as i32);
            }
            gl.copy_tex_image_2d(gl::TEXTURE_2D, 0, gl::RGBA8, x, y, w, h, 0);
        } else {
            gl.copy_tex_sub_image_2d(gl::TEXTURE_2D, 0, 0, 0, x, y, w, h);
        }
        if gl.get_error() != gl::NO_ERROR {
            gl.bind_texture(gl::TEXTURE_2D, prev);
            return false;
        }
        gl.generate_mipmap(gl::TEXTURE_2D);
        gl.use_program(Some(self.program));
        gl.bind_vertex_array(Some(self.vao));
        gl.uniform_1_i32(gl.get_uniform_location(self.program, "image").as_ref(), 0);
        gl.uniform_4_f32(
            gl.get_uniform_location(self.program, "bounds").as_ref(),
            x as f32,
            y as f32,
            w as f32,
            h as f32,
        );
        gl.uniform_2_f32(
            gl.get_uniform_location(self.program, "lens").as_ref(),
            radius,
            scale,
        );
        gl.disable(gl::BLEND);
        gl.draw_arrays(gl::TRIANGLES, 0, 3);
        gl.bind_texture(gl::TEXTURE_2D, prev);
        gl.get_error() == gl::NO_ERROR
    }

    unsafe fn destroy(&self, gl: &gl::Context) {
        gl.delete_vertex_array(self.vao);
        gl.delete_texture(self.texture);
        gl.delete_program(self.program);
    }
}
