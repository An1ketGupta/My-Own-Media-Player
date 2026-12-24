//! Native M1 boundary. All client calls are worker-only; render calls are GL-thread-only.
use super::direct3d::{Bridge, Device};
use super::*;
use eframe::{
    egui,
    glow::{self, HasContext},
};
use std::{
    ffi::CString,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
    },
    thread::{self, Thread, ThreadId},
};

pub type GlResolver = Arc<dyn Fn(&CStr) -> *const c_void + Send + Sync>;
pub struct FrameCapture {
    pub width: i32,
    pub height: i32,
    pub rgba: Vec<u8>,
}
/// How the engine draws the video.
#[derive(Clone, Debug, Default)]
pub struct Drawing {
    /// Draw large videos with Direct3D. OpenGL draws the others, and all of them when Direct3D
    /// does not work here.
    pub direct: bool,
    /// Folder for compiled drawing programs, so that only the first start compiles them.
    pub shaders: Option<std::path::PathBuf>,
}
type Notify = Arc<dyn Fn() + Send + Sync>;
type Callback = Option<unsafe extern "C" fn(*mut c_void)>;
type HookAdd = unsafe extern "C" fn(*mut MpvHandle, u64, *const c_char, c_int) -> c_int;
type HookContinue = unsafe extern "C" fn(*mut MpvHandle, u64) -> c_int;
type Command = unsafe extern "C" fn(*mut MpvHandle, u64, *const *const c_char) -> c_int;
type Wait = unsafe extern "C" fn(*mut MpvHandle, f64) -> *const RawEvent;
type Property = unsafe extern "C" fn(*mut MpvHandle, *const c_char, c_int, *mut c_void) -> c_int;
type Wakeup = unsafe extern "C" fn(*mut MpvHandle, Callback, *mut c_void);
type Render = unsafe extern "C" fn(*mut RenderContext, *mut RenderParam) -> c_int;
type RenderNotify = unsafe extern "C" fn(*mut RenderContext, Callback, *mut c_void);
type Update = unsafe extern "C" fn(*mut RenderContext) -> u64;
/// MPV_RENDER_UPDATE_FRAME from the pinned render.h: a new video frame must be rendered.
const UPDATE_FRAME: u64 = 1;
/// MPV_RENDER_PARAM_SKIP_RENDERING from the pinned render.h: a frame counts as shown undrawn.
const SKIP_RENDERING: c_int = 13;

#[repr(C)]
struct RawEvent {
    id: c_int,
    error: c_int,
    request: u64,
    data: *mut c_void,
}
#[repr(C)]
struct Hook {
    name: *const c_char,
    id: u64,
}
#[repr(C)]
struct EndFile {
    reason: c_int,
    error: c_int,
    entry: i64,
    insert: i64,
    count: c_int,
}
#[repr(C)]
struct GlInit {
    resolve: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    context: *mut c_void,
}
#[repr(C)]
struct Fbo {
    id: c_int,
    width: c_int,
    height: c_int,
    format: c_int,
}

#[derive(Clone, Copy)]
struct Api {
    command: Command,
    wait: Wait,
    property: Property,
    wakeup: Wakeup,
    string: GetString,
    free: Free,
    create: RenderCreate,
    render: Render,
    notify: RenderNotify,
    update: Update,
    destroy: RenderFree,
    hook_add: HookAdd,
    hook_continue: HookContinue,
}

impl Api {
    fn load(library: &Library) -> Result<Self, EngineError> {
        macro_rules! get { ($name:literal, $ty:ty) => {{
            // SAFETY: Exact v0.42.0 header signature; Core retains this library until every call,
            // callback and render context has ceased. Only named exported functions are loaded.
            *unsafe { library.get::<$ty>(concat!($name, "\0").as_bytes()) }
                .map_err(|_| EngineError::MissingSymbol($name))?
        }}; }
        Ok(Self {
            command: get!("mpv_command_async", Command),
            wait: get!("mpv_wait_event", Wait),
            property: get!("mpv_get_property", Property),
            wakeup: get!("mpv_set_wakeup_callback", Wakeup),
            string: get!("mpv_get_property_string", GetString),
            free: get!("mpv_free", Free),
            create: get!("mpv_render_context_create", RenderCreate),
            render: get!("mpv_render_context_render", Render),
            notify: get!("mpv_render_context_set_update_callback", RenderNotify),
            update: get!("mpv_render_context_update", Update),
            destroy: get!("mpv_render_context_free", RenderFree),
            hook_add: get!("mpv_hook_add", HookAdd),
            hook_continue: get!("mpv_hook_continue", HookContinue),
        })
    }
}

struct Wake {
    worker: Thread,
    repaint: Notify,
}
unsafe extern "C" fn client_wake(data: *mut c_void) {
    // SAFETY: Box<Wake> is stable until AFTER core destruction. Callback only signals a thread.
    let wake = unsafe { &*data.cast::<Wake>() };
    wake.worker.unpark();
}
unsafe extern "C" fn frame_wake(data: *mut c_void) {
    // SAFETY: Surface's boxed Wake outlives render/core teardown. Catch any Rust notification
    // panic rather than unwinding through C; never render or call mpv from this callback.
    let wake = unsafe { &*data.cast::<Wake>() };
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (wake.repaint)()));
}
unsafe extern "C" fn resolve_gl(data: *mut c_void, name: *const c_char) -> *mut c_void {
    // SAFETY: Graphics retains a boxed resolver for the complete native render-context lifetime.
    // libmpv supplies a live C function name; the callback never unwinds into C.
    let resolver = unsafe { &*data.cast::<GlResolver>() };
    // SAFETY: libmpv supplies a NUL-terminated OpenGL symbol name for this callback invocation.
    let name = unsafe { CStr::from_ptr(name) };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| resolver(name).cast_mut()))
        .unwrap_or(std::ptr::null_mut())
}

/// MPV_RENDER_PARAM_D3D11_INIT_PARAMS, mpv_d3d11_init_params.
const DIRECT3D_INIT: c_int = 21;
#[repr(C)]
struct Direct3dInit {
    device: *mut c_void,
}
/// MPV_RENDER_PARAM_D3D11_FBO, mpv_d3d11_fbo.
const DIRECT3D_TARGET: c_int = 22;
#[repr(C)]
struct Direct3dTarget {
    texture: *mut c_void,
}
/// MPV_RENDER_PARAM_RENDERER, new in client API 2.7. The engine now prefers "gpu-next"; the effects
/// were built and checked with "gpu".
const RENDERER: c_int = 23;

/// Shown until a video is opened again.
pub const INTERRUPTED: &str = "Video output was interrupted. Open the video again.";

/// Values of `VideoSurface::asked`. The worker asks, the UI thread answers when it next paints.
const NOTHING: u8 = 0;
const OPENGL: u8 = 1;
const DIRECT3D: u8 = 2;
const CHANGING: u8 = 3;

struct Graphics {
    owner: ThreadId,
    context: NonNull<RenderContext>,
    /// Present when the engine draws with Direct3D.
    bridge: Option<Bridge>,
    fbo: glow::Framebuffer,
    texture: glow::Texture,
    size: [i32; 2],
    /// Called by an OpenGL render context for its whole life.
    _resolver: Option<Box<GlResolver>>,
}
pub struct VideoSurface {
    core: NonNull<MpvHandle>,
    api: Api,
    graphics: Mutex<Option<Graphics>>,
    /// Direct3D draws, instead of OpenGL.
    direct: AtomicBool,
    /// Direct3D failed on this computer and is not tried again.
    refused: AtomicBool,
    asked: AtomicU8,
    wake: Box<Wake>,
    closing: Arc<AtomicBool>,
    closed: AtomicBool,
    initialized: AtomicBool,
    error: Mutex<Option<String>>,
    pub frames: AtomicU64,
    /// Renders whose context update reported a new video frame (MPV_RENDER_UPDATE_FRAME).
    pub new_frames: AtomicU64,
    /// When the latest new frame was submitted to OpenGL; a render-submission proxy, not
    /// on-screen presentation. Written and read on the UI thread only.
    last_new_frame: Mutex<Option<std::time::Instant>>,
    capture_requested: AtomicBool,
    capture: Mutex<Option<FrameCapture>>,
}
// SAFETY: Native pointers never leave this adapter. Client access remains on the worker.
// Graphics are serialized and checked against the GL owner ThreadId; no render function is
// called by another thread. Worker retains Core/library until close() frees GL resources and
// marks closed, or confirms no graphics were created. No lock spans a client call on the worker.
unsafe impl Send for VideoSurface {}
// SAFETY: Same protocol as Send; immutable API pointers refer to the retained library. Atomics
// communicate shutdown; graphics mutex guards only UI-owned resources, never normal client calls.
unsafe impl Sync for VideoSurface {}

impl std::fmt::Debug for VideoSurface {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("VideoSurface")
    }
}
impl VideoSurface {
    pub fn callback(self: &Arc<Self>, resolver: GlResolver) -> eframe::egui_glow::CallbackFn {
        let surface = self.clone();
        eframe::egui_glow::CallbackFn::new(move |info, painter| {
            surface.paint(painter.gl(), &resolver, info)
        })
    }
    /// Explicit verification only: a single GPU readback, never the playback pipeline.
    pub fn request_capture(&self) {
        self.capture_requested.store(true, Ordering::Release);
    }
    pub fn take_capture(&self) -> Option<FrameCapture> {
        self.capture.lock().ok()?.take()
    }
    /// Submission time of the latest render that drew a new video frame.
    pub fn last_new_frame(&self) -> Option<std::time::Instant> {
        self.last_new_frame.lock().ok().and_then(|last| *last)
    }
    /// Ask the UI thread to draw the next video with Direct3D or with OpenGL. Only while no video
    /// is attached. Returns whether there is anything to wait for.
    pub(crate) fn ask(&self, direct: bool) -> bool {
        let direct = direct && !self.refused.load(Ordering::Acquire);
        if !self.ready() || direct == self.direct() {
            return false;
        }
        let wanted = if direct { DIRECT3D } else { OPENGL };
        self.asked.store(wanted, Ordering::Release);
        (self.wake.repaint)();
        true
    }
    pub(crate) fn answered(&self) -> bool {
        self.asked.load(Ordering::Acquire) == NOTHING
    }
    /// Take the question back, for a window that is not painted. False while the UI thread is
    /// already changing over.
    pub(crate) fn withdraw(&self) -> bool {
        self.asked
            .try_update(Ordering::AcqRel, Ordering::Acquire, |asked| {
                (asked != CHANGING).then_some(NOTHING)
            })
            .is_ok()
    }
    /// The engine draws with Direct3D.
    pub fn direct(&self) -> bool {
        self.direct.load(Ordering::Acquire)
    }
    pub fn ready(&self) -> bool {
        self.initialized.load(Ordering::Acquire)
    }
    pub fn error(&self) -> Option<String> {
        self.error.try_lock().ok()?.clone()
    }
    fn discard_uninitialized(&self) {
        if let Ok(graphics) = self.graphics.try_lock()
            && graphics.is_none()
        {
            self.closed.store(true, Ordering::Release);
        }
    }
    /// Called ONLY from eframe's current-context paint callback. Paint to an owned FBO, then GPU
    /// blit into the actual egui target/clip, avoiding assumptions about framebuffer zero or DPI.
    fn paint(&self, gl: &glow::Context, resolver: &GlResolver, info: egui::PaintCallbackInfo) {
        if self.closing.load(Ordering::Acquire) || self.closed.load(Ordering::Acquire) {
            return;
        }
        let Ok(mut graphics) = self.graphics.try_lock() else {
            return;
        };
        if self.closing.load(Ordering::Acquire) {
            return;
        }
        let result = self.paint_inner(gl, resolver, info, &mut graphics);
        if let Err(error) = result
            && let Ok(mut slot) = self.error.lock()
        {
            *slot = Some(error);
        }
    }
    fn paint_inner(
        &self,
        gl: &glow::Context,
        resolver: &GlResolver,
        info: egui::PaintCallbackInfo,
        slot: &mut Option<Graphics>,
    ) -> Result<(), String> {
        let viewport = info.viewport_in_pixels();
        let clip = info.clip_rect_in_pixels();
        let size = [viewport.width_px, viewport.height_px];
        if size[0] <= 0 || size[1] <= 0 {
            return Ok(());
        }
        // SAFETY: eframe's glow callback has its owning context current. All objects below are
        // created/used/freed exclusively on this same thread. Shared GL state is restored even
        // if mpv reports an error; egui also reapplies its own painter state after the callback.
        unsafe {
            let draw = gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
            let read = gl.get_parameter_framebuffer(glow::READ_FRAMEBUFFER_BINDING);
            let texture = gl.get_parameter_texture(glow::TEXTURE_BINDING_2D);
            let active_texture = gl.get_parameter_i32(glow::ACTIVE_TEXTURE) as u32;
            gl.active_texture(glow::TEXTURE0);
            let texture_zero = gl.get_parameter_texture(glow::TEXTURE_BINDING_2D);
            let program = gl.get_parameter_program(glow::CURRENT_PROGRAM);
            let vao = gl.get_parameter_vertex_array(glow::VERTEX_ARRAY_BINDING);
            let buffer = gl.get_parameter_buffer(glow::ARRAY_BUFFER_BINDING);
            let mut clear_color = [0.0; 4];
            gl.get_parameter_f32_slice(glow::COLOR_CLEAR_VALUE, &mut clear_color);
            let blend_src_rgb = gl.get_parameter_i32(glow::BLEND_SRC_RGB) as u32;
            let blend_dst_rgb = gl.get_parameter_i32(glow::BLEND_DST_RGB) as u32;
            let blend_src_alpha = gl.get_parameter_i32(glow::BLEND_SRC_ALPHA) as u32;
            let blend_dst_alpha = gl.get_parameter_i32(glow::BLEND_DST_ALPHA) as u32;
            let blend_equation_rgb = gl.get_parameter_i32(glow::BLEND_EQUATION_RGB) as u32;
            let blend_equation_alpha = gl.get_parameter_i32(glow::BLEND_EQUATION_ALPHA) as u32;
            let dither = gl.is_enabled(glow::DITHER);
            let scissor = gl.is_enabled(glow::SCISSOR_TEST);
            let blend = gl.is_enabled(glow::BLEND);
            let mut old_viewport = [0; 4];
            gl.get_parameter_i32_slice(glow::VIEWPORT, &mut old_viewport);
            let mut old_scissor = [0; 4];
            gl.get_parameter_i32_slice(glow::SCISSOR_BOX, &mut old_scissor);
            let result = (|| -> Result<(), String> {
                let asked = self
                    .asked
                    .try_update(Ordering::AcqRel, Ordering::Acquire, |asked| {
                        (asked != NOTHING).then_some(CHANGING)
                    })
                    .ok();
                if asked.is_some() || slot.is_none() {
                    if let Some(graphics) = slot.take() {
                        if graphics.owner != thread::current().id() {
                            *slot = Some(graphics);
                            return Err("Wrong graphics thread".into());
                        }
                        self.release(gl, graphics);
                    }
                    let started = self.start(gl, resolver, size, asked == Some(DIRECT3D));
                    if let Ok(graphics) = &started {
                        self.direct
                            .store(graphics.bridge.is_some(), Ordering::Release);
                        // A new start also ends an interruption.
                        if let Ok(mut error) = self.error.lock() {
                            *error = None;
                        }
                    }
                    if asked.is_some() {
                        self.asked.store(NOTHING, Ordering::Release);
                        self.wake.worker.unpark();
                    }
                    *slot = Some(started?);
                }
                let graphics = slot.as_mut().ok_or("Video output missing")?;
                if graphics.owner != thread::current().id() {
                    return Err("Wrong graphics thread".into());
                }
                let resized = graphics.size != size;
                // A shared texture belongs to the engine now. Lending it only to look at it would
                // make both sides wait for each other twice per frame.
                if resized || graphics.bridge.is_none() {
                    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(graphics.fbo));
                }
                if resized {
                    // Nothing valid is attached if a step below fails.
                    graphics.size = [0, 0];
                    gl.bind_texture(glow::TEXTURE_2D, Some(graphics.texture));
                    if let Some(bridge) = &mut graphics.bridge {
                        bridge
                            .resize(graphics.texture, size)
                            .and_then(|()| bridge.lock())
                            .map_err(|step| self.sharing_failed(step))?;
                    } else {
                        gl.tex_image_2d(
                            glow::TEXTURE_2D,
                            0,
                            glow::RGBA8 as i32,
                            size[0],
                            size[1],
                            0,
                            glow::RGBA,
                            glow::UNSIGNED_BYTE,
                            glow::PixelUnpackData::Slice(None),
                        );
                    }
                    gl.tex_parameter_i32(
                        glow::TEXTURE_2D,
                        glow::TEXTURE_MIN_FILTER,
                        glow::LINEAR as i32,
                    );
                    gl.tex_parameter_i32(
                        glow::TEXTURE_2D,
                        glow::TEXTURE_MAG_FILTER,
                        glow::LINEAR as i32,
                    );
                    gl.framebuffer_texture_2d(
                        glow::FRAMEBUFFER,
                        glow::COLOR_ATTACHMENT0,
                        glow::TEXTURE_2D,
                        Some(graphics.texture),
                        0,
                    );
                    graphics.size = size;
                }
                if (resized || graphics.bridge.is_none())
                    && gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE
                {
                    return Err("The video framebuffer is incomplete.".into());
                }
                gl.disable(glow::SCISSOR_TEST);
                gl.disable(glow::BLEND);
                let mut fbo = Fbo {
                    id: graphics.fbo.0.get() as i32,
                    width: size[0],
                    height: size[1],
                    format: glow::RGBA8 as i32,
                };
                let mut flip = 1_i32;
                let mut target = Direct3dTarget {
                    texture: std::ptr::null_mut(),
                };
                if let Some(bridge) = &mut graphics.bridge {
                    // OpenGL gives the texture back while the engine draws into it.
                    gl.bind_framebuffer(glow::FRAMEBUFFER, None);
                    bridge.unlock();
                    target.texture = bridge.target().ok_or("Video output has no texture")?;
                }
                let mut params = [
                    if graphics.bridge.is_some() {
                        RenderParam {
                            kind: DIRECT3D_TARGET,
                            data: (&mut target as *mut Direct3dTarget).cast(),
                        }
                    } else {
                        RenderParam {
                            kind: 3,
                            data: (&mut fbo as *mut Fbo).cast(),
                        }
                    },
                    RenderParam {
                        kind: 4,
                        data: (&mut flip as *mut i32).cast(),
                    },
                    RenderParam {
                        kind: 0,
                        data: std::ptr::null_mut(),
                    },
                ];
                let flags = (self.api.update)(graphics.context.as_ptr());
                let code = (self.api.render)(graphics.context.as_ptr(), params.as_mut_ptr());
                if let Some(bridge) = &mut graphics.bridge {
                    bridge.lock().map_err(|step| self.sharing_failed(step))?;
                }
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(graphics.fbo));
                if self.capture_requested.swap(false, Ordering::AcqRel) {
                    let mut rgba = vec![0; (size[0] as usize) * (size[1] as usize) * 4];
                    gl.read_pixels(
                        0,
                        0,
                        size[0],
                        size[1],
                        glow::RGBA,
                        glow::UNSIGNED_BYTE,
                        glow::PixelPackData::Slice(Some(&mut rgba)),
                    );
                    if let Ok(mut capture) = self.capture.lock() {
                        *capture = Some(FrameCapture {
                            width: size[0],
                            height: size[1],
                            rgba,
                        });
                    }
                }
                gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, draw);
                gl.enable(glow::SCISSOR_TEST);
                gl.scissor(
                    clip.left_px,
                    clip.from_bottom_px,
                    clip.width_px,
                    clip.height_px,
                );
                gl.blit_framebuffer(
                    0,
                    0,
                    size[0],
                    size[1],
                    viewport.left_px,
                    viewport.from_bottom_px,
                    viewport.left_px + size[0],
                    viewport.from_bottom_px + size[1],
                    glow::COLOR_BUFFER_BIT,
                    glow::LINEAR,
                );
                if code < 0 {
                    return Err(format!("Video rendering failed (code {code})."));
                }
                if flags & UPDATE_FRAME != 0 {
                    self.new_frames.fetch_add(1, Ordering::Relaxed);
                    if let Ok(mut last) = self.last_new_frame.lock() {
                        *last = Some(std::time::Instant::now());
                    }
                }
                Ok(())
            })();
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, draw);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, read);
            // OpenGL no longer uses the shared texture, also after an error.
            if let Some(bridge) = slot.as_mut().and_then(|graphics| graphics.bridge.as_mut()) {
                bridge.unlock();
            }
            gl.use_program(program);
            gl.bind_vertex_array(vao);
            gl.bind_buffer(glow::ARRAY_BUFFER, buffer);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, texture_zero);
            gl.active_texture(active_texture);
            gl.bind_texture(glow::TEXTURE_2D, texture);
            gl.clear_color(
                clear_color[0],
                clear_color[1],
                clear_color[2],
                clear_color[3],
            );
            gl.blend_func_separate(
                blend_src_rgb,
                blend_dst_rgb,
                blend_src_alpha,
                blend_dst_alpha,
            );
            gl.blend_equation_separate(blend_equation_rgb, blend_equation_alpha);
            if dither {
                gl.enable(glow::DITHER)
            } else {
                gl.disable(glow::DITHER)
            }
            gl.viewport(
                old_viewport[0],
                old_viewport[1],
                old_viewport[2],
                old_viewport[3],
            );
            gl.scissor(
                old_scissor[0],
                old_scissor[1],
                old_scissor[2],
                old_scissor[3],
            );
            if !scissor {
                gl.disable(glow::SCISSOR_TEST)
            }
            if blend {
                gl.enable(glow::BLEND)
            } else {
                gl.disable(glow::BLEND)
            }
            result?;
        }
        self.initialized.store(true, Ordering::Release);
        self.frames.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
    /// # Safety
    /// The window's OpenGL context is current, the caller holds the graphics lock and the engine
    /// has no other render context.
    unsafe fn start(
        &self,
        gl: &glow::Context,
        resolver: &GlResolver,
        size: [i32; 2],
        direct: bool,
    ) -> Result<Graphics, String> {
        // SAFETY: Passed on from the caller. The wake box outlives the render context.
        unsafe {
            let graphics = match direct {
                true => self.start_direct(gl, resolver, size),
                false => None,
            };
            let graphics = match graphics {
                Some(graphics) => graphics,
                None => {
                    self.refused.fetch_or(direct, Ordering::AcqRel);
                    self.start_opengl(gl, resolver)?
                }
            };
            (self.api.notify)(
                graphics.context.as_ptr(),
                Some(frame_wake),
                (&*self.wake as *const Wake).cast_mut().cast(),
            );
            Ok(graphics)
        }
    }
    /// The driver took the shared texture away, for example because it restarted. The next file is
    /// drawn with OpenGL.
    fn sharing_failed(&self, step: &'static str) -> String {
        tracing::warn!(step, "video_sharing_failed");
        self.refused.store(true, Ordering::Release);
        INTERRUPTED.into()
    }
    /// Frees the render context first; the engine lets go of any video that still uses it.
    ///
    /// # Safety
    /// The window's OpenGL context is current on the thread that created `graphics`.
    unsafe fn release(&self, gl: &glow::Context, graphics: Graphics) {
        // SAFETY: Unique current-context owner; core/library are retained by the worker until
        // `closed`. Native callback userdata remains alive through core Drop.
        unsafe {
            (self.api.notify)(graphics.context.as_ptr(), None, std::ptr::null_mut());
            (self.api.destroy)(graphics.context.as_ptr());
            gl.delete_framebuffer(graphics.fbo);
            // Ends the sharing while the OpenGL context is current.
            drop(graphics.bridge);
            gl.delete_texture(graphics.texture);
        }
    }
    /// A Direct3D device and the engine's render context on it.
    fn direct_context(&self) -> Result<(NonNull<RenderContext>, Device), &'static str> {
        let device = Device::create()?;
        let mut init = Direct3dInit {
            device: device.as_ptr(),
        };
        let mut params = [
            RenderParam {
                kind: 1,
                data: c"d3d11".as_ptr().cast_mut().cast(),
            },
            RenderParam {
                kind: DIRECT3D_INIT,
                data: (&mut init as *mut Direct3dInit).cast(),
            },
            RenderParam {
                kind: RENDERER,
                data: c"gpu".as_ptr().cast_mut().cast(),
            },
            RenderParam {
                kind: 0,
                data: std::ptr::null_mut(),
            },
        ];
        let mut context = std::ptr::null_mut();
        // SAFETY: Live core; the engine refuses a second render context. Parameters outlive the
        // call, and the engine takes its own reference to the device.
        let code =
            unsafe { (self.api.create)(&mut context, self.core.as_ptr(), params.as_mut_ptr()) };
        match NonNull::new(context) {
            Some(context) if code >= 0 => Ok((context, device)),
            _ => Err("render_context"),
        }
    }
    /// Connect Direct3D to this window and try the whole path once. `None` means that OpenGL has
    /// to draw alone.
    ///
    /// # Safety
    /// The window's OpenGL context is current and the caller holds the graphics lock.
    unsafe fn start_direct(
        &self,
        gl: &glow::Context,
        resolver: &GlResolver,
        size: [i32; 2],
    ) -> Option<Graphics> {
        let (context, device) = self
            .direct_context()
            .map_err(|reason| tracing::info!(reason, "video_output_opengl_fallback"))
            .ok()?;
        // SAFETY: Objects are created, used and deleted here with the context current. A failure
        // frees all of them, then the unused render context, whose core is alive.
        unsafe {
            let texture = gl.create_texture().ok();
            let fbo = gl.create_framebuffer().ok();
            let connected = (|| {
                let (texture, fbo) = texture.zip(fbo).ok_or("objects")?;
                let mut bridge = Bridge::open(resolver, device)?;
                gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
                bridge.resize(texture, size)?;
                bridge.lock()?;
                gl.framebuffer_texture_2d(
                    glow::FRAMEBUFFER,
                    glow::COLOR_ATTACHMENT0,
                    glow::TEXTURE_2D,
                    Some(texture),
                    0,
                );
                let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
                gl.bind_framebuffer(glow::FRAMEBUFFER, None);
                bridge.unlock();
                if status != glow::FRAMEBUFFER_COMPLETE {
                    return Err("framebuffer");
                }
                Ok((texture, fbo, bridge))
            })();
            match connected {
                Ok((texture, fbo, bridge)) => {
                    tracing::info!("video_output_direct3d");
                    Some(Graphics {
                        owner: thread::current().id(),
                        context,
                        bridge: Some(bridge),
                        fbo,
                        texture,
                        size: [0, 0],
                        _resolver: None,
                    })
                }
                Err(reason) => {
                    tracing::info!(reason, "video_output_opengl_fallback");
                    gl.bind_framebuffer(glow::FRAMEBUFFER, None);
                    if let Some(fbo) = fbo {
                        gl.delete_framebuffer(fbo);
                    }
                    if let Some(texture) = texture {
                        gl.delete_texture(texture);
                    }
                    (self.api.destroy)(context.as_ptr());
                    None
                }
            }
        }
    }
    /// # Safety
    /// The window's OpenGL context is current and the caller holds the graphics lock.
    unsafe fn start_opengl(
        &self,
        gl: &glow::Context,
        resolver: &GlResolver,
    ) -> Result<Graphics, String> {
        let mut context = std::ptr::null_mut();
        let retained_resolver = Box::new(resolver.clone());
        let mut init = GlInit {
            resolve: resolve_gl,
            context: (&*retained_resolver as *const GlResolver).cast_mut().cast(),
        };
        let mut params = [
            RenderParam {
                kind: 1,
                data: c"opengl".as_ptr().cast_mut().cast(),
            },
            RenderParam {
                kind: 2,
                data: (&mut init as *mut GlInit).cast(),
            },
            RenderParam {
                kind: RENDERER,
                data: c"gpu".as_ptr().cast_mut().cast(),
            },
            RenderParam {
                kind: 0,
                data: std::ptr::null_mut(),
            },
        ];
        // SAFETY: Live core without another render context, parameters and strings that outlive
        // the call, and a boxed resolver that Graphics keeps for the context's lifetime.
        unsafe {
            let code = (self.api.create)(&mut context, self.core.as_ptr(), params.as_mut_ptr());
            if code < 0 {
                return Err(format!("Video output could not start (code {code})."));
            }
            let context = NonNull::new(context).ok_or("Video output returned no context")?;
            let fbo = match gl.create_framebuffer() {
                Ok(value) => value,
                Err(error) => {
                    (self.api.destroy)(context.as_ptr());
                    return Err(error);
                }
            };
            let texture = match gl.create_texture() {
                Ok(value) => value,
                Err(error) => {
                    gl.delete_framebuffer(fbo);
                    (self.api.destroy)(context.as_ptr());
                    return Err(error);
                }
            };
            Ok(Graphics {
                owner: thread::current().id(),
                context,
                bridge: None,
                fbo,
                texture,
                size: [0, 0],
                _resolver: Some(retained_resolver),
            })
        }
    }
    /// Answer the engine while nothing is painted any more: it waits for its frames to be taken
    /// before it goes on to the next request, such as a snapshot. Draws nothing.
    pub fn serve(&self, _current: &glow::Context) {
        let Ok(slot) = self.graphics.lock() else {
            return;
        };
        if let Some(graphics) = slot.as_ref()
            && graphics.owner == thread::current().id()
        {
            let mut skip = 1_i32;
            let mut params = [
                RenderParam {
                    kind: SKIP_RENDERING,
                    data: (&mut skip as *mut i32).cast(),
                },
                RenderParam {
                    kind: 0,
                    data: std::ptr::null_mut(),
                },
            ];
            // SAFETY: Owner thread with its GL context current, which the argument stands for. The
            // context lives until close() takes it under this lock. The parameters outlive the
            // calls, and a skipped render needs no target.
            unsafe {
                if (self.api.update)(graphics.context.as_ptr()) & UPDATE_FRAME != 0 {
                    (self.api.render)(graphics.context.as_ptr(), params.as_mut_ptr());
                }
            }
        }
    }
    /// eframe calls App::on_exit with the correct current GL context. Never free GPU objects in Drop.
    pub fn close(&self, gl: &glow::Context) {
        let Ok(mut slot) = self.graphics.lock() else {
            return;
        };
        if let Some(graphics) = slot.as_ref()
            && graphics.owner != thread::current().id()
        {
            return;
        }
        if let Some(graphics) = slot.take() {
            // SAFETY: Owner thread, checked above, with its GL context current in on_exit.
            unsafe { self.release(gl, graphics) };
        }
        self.closed.store(true, Ordering::Release);
        self.wake.worker.unpark();
    }
}

/// The engine never deletes compiled programs, and an engine update makes the old ones useless.
fn limit_shaders(folder: &std::path::Path) {
    const MOST: usize = 400;
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let files: Vec<_> = entries
        .flatten()
        .filter(|entry| {
            // Named by the engine: a SHA-256 in hexadecimal. Anything else is left alone.
            let name = entry.file_name();
            name.len() == 64
                && name
                    .to_string_lossy()
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit())
        })
        .collect();
    if files.len() > MOST {
        for file in files {
            let _ = std::fs::remove_file(file.path());
        }
    }
}
/// Runs when a file's tracks are known and before the first of them is decoded.
const OPENED: &CStr = c"on_preloaded";

pub(crate) struct NativeEvent {
    pub id: i32,
    pub error: i32,
    pub request: u64,
    pub reason: Option<i32>,
    pub entry: Option<i64>,
}
pub(crate) struct Backend {
    core: Core,
    pub surface: Arc<VideoSurface>,
    wake: Box<Wake>,
    api: Api,
    shutdown_started: std::cell::Cell<bool>,
    /// The engine waits here, with a file opened and nothing decoding yet.
    hook: std::cell::Cell<Option<u64>>,
}
impl Backend {
    pub fn open(
        runtime: &VerifiedRuntime,
        closing: Arc<AtomicBool>,
        repaint: Notify,
        drawing: &Drawing,
    ) -> Result<Self, EngineError> {
        if let Some(folder) = &drawing.shaders {
            limit_shaders(folder);
        }
        let core = Core::open(runtime, drawing.shaders.as_deref())?;
        let api = Api::load(&core._library)?;
        if drawing.direct {
            // SAFETY: Live core on its owner thread; the engine copies the static name. The hook
            // ends with the core.
            let code =
                unsafe { (api.hook_add)(core._handle.pointer.as_ptr(), 0, OPENED.as_ptr(), 0) };
            if code < 0 {
                tracing::warn!(code, "opened_hook_refused");
            }
        }
        let wake = Box::new(Wake {
            worker: thread::current(),
            repaint: repaint.clone(),
        });
        let surface = Arc::new(VideoSurface {
            core: core._handle.pointer,
            api,
            graphics: Mutex::new(None),
            direct: AtomicBool::new(false),
            refused: AtomicBool::new(false),
            asked: AtomicU8::new(NOTHING),
            wake: Box::new(Wake {
                worker: thread::current(),
                repaint,
            }),
            closing,
            closed: AtomicBool::new(false),
            initialized: AtomicBool::new(false),
            capture_requested: AtomicBool::new(false),
            capture: Mutex::new(None),
            error: Mutex::new(None),
            frames: AtomicU64::new(0),
            new_frames: AtomicU64::new(0),
            last_new_frame: Mutex::new(None),
        });
        // SAFETY: Stable userdata is kept after core in Backend's field-drop order. Only worker
        // invokes client APIs; callback performs no engine work and cannot unwind.
        unsafe {
            (api.wakeup)(
                core._handle.pointer.as_ptr(),
                Some(client_wake),
                (&*wake as *const Wake).cast_mut().cast(),
            )
        };
        Ok(Self {
            core,
            surface,
            wake,
            api,
            shutdown_started: std::cell::Cell::new(false),
            hook: std::cell::Cell::new(None),
        })
    }
    pub fn info(&self) -> EngineInfo {
        self.core.info().clone()
    }
    pub fn command(&self, id: u64, args: &[String]) -> Result<(), EngineError> {
        let strings: Result<Vec<_>, _> = args
            .iter()
            .map(|value| CString::new(value.as_bytes()))
            .collect();
        let strings = strings.map_err(|_| {
            EngineError::Playback("A command contains an unsupported NUL character.".into())
        })?;
        let mut pointers: Vec<_> = strings.iter().map(|value| value.as_ptr()).collect();
        pointers.push(std::ptr::null());
        // SAFETY: Live worker-owned core. mpv_command_async copies the NUL-terminated vector
        // and strings before returning; no shell parsing or retained Rust allocation is involved.
        let code = unsafe {
            (self.api.command)(self.core._handle.pointer.as_ptr(), id, pointers.as_ptr())
        };
        if code < 0 {
            Err(EngineError::Playback(format!(
                "Command rejected (code {code})."
            )))
        } else {
            Ok(())
        }
    }
    pub fn event(&self) -> Option<NativeEvent> {
        // SAFETY: Worker alone drains its live client. Copy event-owned data before the next wait.
        let raw = unsafe { &*(self.api.wait)(self.core._handle.pointer.as_ptr(), 0.0) };
        if raw.id == 0 {
            return None;
        }
        if raw.id == 25 && !raw.data.is_null() {
            // SAFETY: HOOK carries the pinned header structure, copied before next wait.
            self.hook
                .set(Some(unsafe { (*raw.data.cast::<Hook>()).id }));
        }
        let reason = if raw.id == 7 && !raw.data.is_null() {
            // SAFETY: END_FILE data is a pinned-header mpv_event_end_file, valid until next wait.
            Some(unsafe { (*raw.data.cast::<EndFile>()).reason })
        } else {
            None
        };
        let entry = if raw.id == 7 && !raw.data.is_null() {
            // SAFETY: END_FILE carries the pinned header structure, copied before next wait.
            Some(unsafe { (*raw.data.cast::<EndFile>()).entry })
        } else if raw.id == 6 && !raw.data.is_null() {
            // SAFETY: START_FILE's payload is a single int64_t playlist_entry_id.
            Some(unsafe { *raw.data.cast::<i64>() })
        } else {
            None
        };
        Some(NativeEvent {
            id: raw.id,
            error: raw.error,
            request: raw.request,
            reason,
            entry,
        })
    }
    /// Let the engine go on with the file it opened.
    pub fn go_on(&self) {
        if let Some(id) = self.hook.take() {
            // SAFETY: Live worker-owned core. The id came from its event and is used once.
            unsafe { (self.api.hook_continue)(self.core._handle.pointer.as_ptr(), id) };
        }
    }
    pub fn number(&self, name: &CStr) -> Option<f64> {
        let mut value = 0.0_f64;
        // SAFETY: Worker-only property call with matching DOUBLE storage, no borrowed output.
        let code = unsafe {
            (self.api.property)(
                self.core._handle.pointer.as_ptr(),
                name.as_ptr(),
                5,
                (&mut value as *mut f64).cast(),
            )
        };
        (code >= 0 && value.is_finite()).then_some(value)
    }
    pub fn flag(&self, name: &CStr) -> bool {
        let mut value = 0_i32;
        // SAFETY: Worker-only property call, matching FLAG storage and static property name.
        unsafe {
            (self.api.property)(
                self.core._handle.pointer.as_ptr(),
                name.as_ptr(),
                3,
                (&mut value as *mut i32).cast(),
            ) >= 0
                && value != 0
        }
    }
    pub fn text(&self, name: &CStr) -> Option<String> {
        // SAFETY: Live core, owned mpv allocation copied and freed exactly once on its owner thread.
        unsafe {
            let value = (self.api.string)(self.core._handle.pointer.as_ptr(), name.as_ptr());
            if value.is_null() {
                return None;
            }
            let result = CStr::from_ptr(value).to_string_lossy().into_owned();
            (self.api.free)(value.cast());
            Some(result)
        }
    }
    pub fn shutdown(&self) {
        if self.shutdown_started.replace(true) {
            return;
        }
        let _ = self.command(u64::MAX, &["stop".into()]);
        while !self.surface.closed.load(Ordering::Acquire) {
            self.surface.discard_uninitialized();
            while self.event().is_some() {}
            // The engine would wait for this answer before it stops.
            self.go_on();
            thread::park_timeout(std::time::Duration::from_millis(10));
        }
    }
}
impl Drop for Backend {
    fn drop(&mut self) {
        self.surface.closing.store(true, Ordering::Release);
        (self.wake.repaint)();
        self.shutdown();
        // SAFETY: Worker has finished servicing commands. Detach wake notifications, retaining
        // both userdata boxes until Core destruction synchronizes native thread termination.
        unsafe {
            (self.api.wakeup)(
                self.core._handle.pointer.as_ptr(),
                None,
                std::ptr::null_mut(),
            )
        };
        let _ = &self.wake;
    }
}
