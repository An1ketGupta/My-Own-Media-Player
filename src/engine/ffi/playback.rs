//! Native M1 boundary. All client calls are worker-only; render calls are GL-thread-only.
use super::*;
use eframe::{
    egui,
    glow::{self, HasContext},
};
use std::{
    ffi::CString,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, Thread, ThreadId},
};

pub type GlResolver = Arc<dyn Fn(&CStr) -> *const c_void + Send + Sync>;
pub struct FrameCapture {
    pub width: i32,
    pub height: i32,
    pub rgba: Vec<u8>,
}
type Notify = Arc<dyn Fn() + Send + Sync>;
type Callback = Option<unsafe extern "C" fn(*mut c_void)>;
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

struct Graphics {
    owner: ThreadId,
    context: NonNull<RenderContext>,
    fbo: glow::Framebuffer,
    texture: glow::Texture,
    size: [i32; 2],
    _resolver: Box<GlResolver>,
}
pub struct VideoSurface {
    core: NonNull<MpvHandle>,
    api: Api,
    graphics: Mutex<Option<Graphics>>,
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
                if slot.is_none() {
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
                        // MPV_RENDER_PARAM_RENDERER, new in client API 2.7. The engine now
                        // prefers "gpu-next"; the effects were built and checked with "gpu".
                        RenderParam {
                            kind: 23,
                            data: c"gpu".as_ptr().cast_mut().cast(),
                        },
                        RenderParam {
                            kind: 0,
                            data: std::ptr::null_mut(),
                        },
                    ];
                    let code =
                        (self.api.create)(&mut context, self.core.as_ptr(), params.as_mut_ptr());
                    if code < 0 {
                        return Err(format!("Video output could not start (code {code})."));
                    }
                    let context =
                        NonNull::new(context).ok_or("Video output returned no context")?;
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
                    *slot = Some(Graphics {
                        owner: thread::current().id(),
                        context,
                        fbo,
                        texture,
                        size: [0, 0],
                        _resolver: retained_resolver,
                    });
                    (self.api.notify)(
                        context.as_ptr(),
                        Some(frame_wake),
                        (&*self.wake as *const Wake).cast_mut().cast(),
                    );
                }
                let graphics = slot.as_mut().ok_or("Video output missing")?;
                if graphics.owner != thread::current().id() {
                    return Err("Wrong graphics thread".into());
                }
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(graphics.fbo));
                if graphics.size != size {
                    gl.bind_texture(glow::TEXTURE_2D, Some(graphics.texture));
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
                if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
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
                let mut params = [
                    RenderParam {
                        kind: 3,
                        data: (&mut fbo as *mut Fbo).cast(),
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
    /// eframe calls App::on_exit with the correct current GL context. Never free GPU objects in Drop.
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
            // SAFETY: Unique current-context owner; core/library are retained by worker until
            // closed is released below. Native callback userdata remains alive through core Drop.
            unsafe {
                (self.api.notify)(graphics.context.as_ptr(), None, std::ptr::null_mut());
                (self.api.destroy)(graphics.context.as_ptr());
                gl.delete_framebuffer(graphics.fbo);
                gl.delete_texture(graphics.texture);
            }
        }
        self.closed.store(true, Ordering::Release);
        self.wake.worker.unpark();
    }
}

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
}
impl Backend {
    pub fn open(
        runtime: &VerifiedRuntime,
        closing: Arc<AtomicBool>,
        repaint: Notify,
    ) -> Result<Self, EngineError> {
        let core = Core::open(runtime)?;
        let api = Api::load(&core._library)?;
        let wake = Box::new(Wake {
            worker: thread::current(),
            repaint: repaint.clone(),
        });
        let surface = Arc::new(VideoSurface {
            core: core._handle.pointer,
            api,
            graphics: Mutex::new(None),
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
