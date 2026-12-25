//! Native M1 boundary. All client calls are worker-only; render calls belong to the window's thread.
use super::layers::{Area, Layers};
use super::pace::{Pace, Rush};
use super::*;
use std::{
    ffi::CString,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, Thread, ThreadId},
};
use windows::{Win32::Graphics::Direct3D11::ID3D11Texture2D, core::Interface};

pub struct FrameCapture {
    pub width: i32,
    pub height: i32,
    pub rgba: Vec<u8>,
}
type Notify = Arc<dyn Fn() + Send + Sync>;
type Callback = Option<unsafe extern "C" fn(*mut c_void)>;
type HookAdd = unsafe extern "C" fn(*mut MpvHandle, u64, *const c_char, c_int) -> c_int;
type HookContinue = unsafe extern "C" fn(*mut MpvHandle, u64) -> c_int;
type SetProperty = unsafe extern "C" fn(*mut MpvHandle, *const c_char, *const c_char) -> c_int;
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
#[derive(Clone, Copy)]
struct Api {
    command: Command,
    wait: Wait,
    property: Property,
    wakeup: Wakeup,
    hook_add: HookAdd,
    hook_continue: HookContinue,
    set_property: SetProperty,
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
            hook_add: get!("mpv_hook_add", HookAdd),
            hook_continue: get!("mpv_hook_continue", HookContinue),
            set_property: get!("mpv_set_property_string", SetProperty),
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

struct Graphics {
    owner: ThreadId,
    /// Keeps its own reference to the window's Direct3D device.
    context: NonNull<RenderContext>,
    _pace: Option<Pace>,
}
pub struct VideoSurface {
    core: NonNull<MpvHandle>,
    api: Api,
    graphics: Mutex<Option<Graphics>>,
    wake: Box<Wake>,
    closing: Arc<AtomicBool>,
    closed: AtomicBool,
    initialized: AtomicBool,
    /// The engine's drawing has to start again, with its new settings.
    restart: AtomicBool,
    rush: Arc<Rush>,
    error: Mutex<Option<String>>,
    /// Times the video was drawn.
    pub frames: AtomicU64,
    /// Renders whose context update reported a new video frame (MPV_RENDER_UPDATE_FRAME).
    pub new_frames: AtomicU64,
    /// When the latest new frame was handed to Windows; not when the display showed it. Written
    /// and read on the UI thread only.
    last_new_frame: Mutex<Option<std::time::Instant>>,
    capture_requested: AtomicBool,
    capture: Mutex<Option<FrameCapture>>,
}
// SAFETY: Native pointers never leave this adapter. Client access remains on the worker.
// Graphics are serialized and checked against the owner ThreadId; no render function is
// called by another thread. Worker retains Core/library until close() frees the render context and
// marks closed, or confirms that none was created. No lock spans a client call on the worker.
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
    /// A file was opened: an interruption is over.
    pub(crate) fn opened(&self) {
        if let Ok(mut error) = self.error.lock() {
            *error = None;
        }
    }
    fn discard_uninitialized(&self) {
        if let Ok(graphics) = self.graphics.try_lock()
            && graphics.is_none()
        {
            self.closed.store(true, Ordering::Release);
        }
    }
    /// Start the engine's drawing again on the window's thread. Only while no video is attached.
    /// Returns whether there is anything to wait for.
    pub(crate) fn restart(&self) -> bool {
        if !self.ready() {
            return false;
        }
        self.restart.store(true, Ordering::Release);
        (self.wake.repaint)();
        true
    }
    pub(crate) fn restarting(&self) -> bool {
        self.restart.load(Ordering::Acquire)
    }
    /// Bring the video layer up to date: draw a new frame, or the same one at a new size. Without
    /// an area no video is shown, and the engine's frames pass unseen.
    ///
    /// Only for the window's thread, always with its current `Layers`. Returns whether a new frame
    /// still waits for the display. The layers then say when to call this again.
    pub fn show(&self, layers: &mut Layers, area: Option<Area>) -> bool {
        if self.closing.load(Ordering::Acquire) || self.closed.load(Ordering::Acquire) {
            return false;
        }
        let Ok(mut graphics) = self.graphics.try_lock() else {
            return false;
        };
        if self.closing.load(Ordering::Acquire) {
            return false;
        }
        self.show_inner(layers, area, &mut graphics)
            .unwrap_or_else(|error| {
                if let Ok(mut slot) = self.error.lock() {
                    *slot = Some(error);
                }
                false
            })
    }
    fn show_inner(
        &self,
        layers: &mut Layers,
        area: Option<Area>,
        slot: &mut Option<Graphics>,
    ) -> Result<bool, String> {
        let graphics = match slot {
            Some(graphics) if graphics.owner != thread::current().id() => {
                return Err("Wrong graphics thread".into());
            }
            Some(graphics) if !self.restarting() => graphics,
            _ => {
                if let Some(graphics) = slot.take() {
                    self.free(graphics);
                }
                let started = self.start(layers);
                self.restart.store(false, Ordering::Release);
                self.initialized.store(true, Ordering::Release);
                self.wake.worker.unpark();
                slot.insert(started?)
            }
        };
        let Some(area) = area else {
            self.skip(graphics);
            layers.hide_video().map_err(|error| error.to_string())?;
            return Ok(false);
        };
        // SAFETY: Live render context on its owner thread.
        let flags = unsafe { (self.api.update)(graphics.context.as_ptr()) };
        let new = flags & UPDATE_FRAME != 0;
        let capture = self.capture_requested.load(Ordering::Acquire);
        // At a new size the picture has to follow the window at once.
        if !capture && layers.video_size() == Some([area.width, area.height]) {
            let waits = new && !layers.video_ready();
            if !new || waits {
                layers.move_video(area).map_err(|error| error.to_string())?;
                return Ok(waits);
            }
        }
        layers.paint_video(area, |layers, target| {
            self.draw(graphics, target)?;
            if self.capture_requested.swap(false, Ordering::AcqRel)
                && let Ok(picture) = layers.read(target)
                && let Ok(mut capture) = self.capture.lock()
            {
                *capture = Some(FrameCapture {
                    width: picture.size[0] as i32,
                    height: picture.size[1] as i32,
                    rgba: picture.rgba,
                });
            }
            Ok(())
        })?;
        if new {
            self.new_frames.fetch_add(1, Ordering::Relaxed);
            if let Ok(mut last) = self.last_new_frame.lock() {
                *last = Some(std::time::Instant::now());
            }
        }
        self.frames.fetch_add(1, Ordering::Relaxed);
        Ok(false)
    }
    /// Have the engine draw its current frame into a texture of the window's device.
    fn draw(&self, graphics: &Graphics, texture: &ID3D11Texture2D) -> Result<(), String> {
        let mut target = Direct3dTarget {
            texture: texture.as_raw(),
        };
        let mut params = [
            RenderParam {
                kind: DIRECT3D_TARGET,
                data: (&mut target as *mut Direct3dTarget).cast(),
            },
            RenderParam {
                kind: 0,
                data: std::ptr::null_mut(),
            },
        ];
        // SAFETY: Live render context on its owner thread. The texture belongs to the context's
        // device and, like the parameters, outlives the call.
        let code = unsafe { (self.api.render)(graphics.context.as_ptr(), params.as_mut_ptr()) };
        if code < 0 {
            return Err(format!("Video rendering failed (code {code})."));
        }
        Ok(())
    }
    /// Draw the shown frame once more, for a picture of the window.
    pub(super) fn draw_again(&self, texture: &ID3D11Texture2D) -> bool {
        let Ok(slot) = self.graphics.try_lock() else {
            return false;
        };
        slot.as_ref()
            .filter(|graphics| graphics.owner == thread::current().id())
            .is_some_and(|graphics| self.draw(graphics, texture).is_ok())
    }
    /// The engine's render context on the window's device. The engine has no other.
    fn start(&self, layers: &Layers) -> Result<Graphics, String> {
        let mut init = Direct3dInit {
            device: layers.device(),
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
        // SAFETY: Live core without another render context; the slot was empty. Parameters outlive
        // the call, and the engine takes its own reference to the device. The wake box outlives
        // the render context.
        unsafe {
            let code = (self.api.create)(&mut context, self.core.as_ptr(), params.as_mut_ptr());
            let context = NonNull::new(context)
                .filter(|_| code >= 0)
                .ok_or_else(|| format!("Video output could not start (code {code})."))?;
            (self.api.notify)(
                context.as_ptr(),
                Some(frame_wake),
                (&*self.wake as *const Wake).cast_mut().cast(),
            );
            Ok(Graphics {
                owner: thread::current().id(),
                context,
                _pace: Pace::new(layers.context(), self.rush.clone()),
            })
        }
    }
    /// The engine hurries to a place in the file, or has arrived there.
    pub(crate) fn rush(&self, on: bool) {
        if on {
            self.rush.begin();
        } else {
            self.rush.end();
        }
    }
    /// Let a frame count as shown without drawing it.
    fn skip(&self, graphics: &Graphics) {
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
        // SAFETY: Live render context on its owner thread. The parameters outlive the calls, and a
        // skipped render needs no target.
        unsafe {
            if (self.api.update)(graphics.context.as_ptr()) & UPDATE_FRAME != 0 {
                (self.api.render)(graphics.context.as_ptr(), params.as_mut_ptr());
            }
        }
    }
    /// Answer the engine while nothing is painted: it waits for its frames to be taken before it
    /// goes on to the next request, such as a snapshot. Draws nothing.
    pub fn serve(&self) {
        let Ok(slot) = self.graphics.lock() else {
            return;
        };
        if let Some(graphics) = slot.as_ref()
            && graphics.owner == thread::current().id()
        {
            self.skip(graphics);
        }
    }
    /// The window's graphics device is gone. The engine lets go of the video that used it, and the
    /// next `show` starts on the new device.
    pub fn interrupt(&self) {
        self.release();
        if let Ok(mut error) = self.error.lock() {
            *error = Some(INTERRUPTED.into());
        }
    }
    /// Free the render context, on the window's thread. False when another thread owns it.
    fn release(&self) -> bool {
        let Ok(mut slot) = self.graphics.lock() else {
            return false;
        };
        if slot
            .as_ref()
            .is_some_and(|graphics| graphics.owner != thread::current().id())
        {
            return false;
        }
        if let Some(graphics) = slot.take() {
            self.free(graphics);
        }
        true
    }
    /// Callers checked that this is the thread that owns it.
    fn free(&self, graphics: Graphics) {
        // SAFETY: Unique owner on its thread; core and library are retained by the worker until
        // `closed`. The callback's userdata lives on through core Drop.
        unsafe {
            (self.api.notify)(graphics.context.as_ptr(), None, std::ptr::null_mut());
            (self.api.destroy)(graphics.context.as_ptr());
        }
    }
    /// The host calls this on the window's thread when the app exits. Never free it in Drop.
    pub fn close(&self) {
        if self.release() {
            self.closed.store(true, Ordering::Release);
            self.wake.worker.unpark();
        }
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
        frame: Notify,
        shaders: Option<&std::path::Path>,
    ) -> Result<Self, EngineError> {
        if let Some(folder) = shaders {
            limit_shaders(folder);
        }
        let core = Core::open(runtime, shaders)?;
        let api = Api::load(&core._library)?;
        // SAFETY: Live core on its owner thread; the engine copies the static name. The hook ends
        // with the core.
        let code = unsafe { (api.hook_add)(core._handle.pointer.as_ptr(), 0, OPENED.as_ptr(), 0) };
        if code < 0 {
            tracing::warn!(code, "opened_hook_refused");
        }
        let wake = Box::new(Wake {
            worker: thread::current(),
            repaint,
        });
        let surface = Arc::new(VideoSurface {
            core: core._handle.pointer,
            api,
            graphics: Mutex::new(None),
            wake: Box::new(Wake {
                worker: thread::current(),
                repaint: frame,
            }),
            closing,
            closed: AtomicBool::new(false),
            initialized: AtomicBool::new(false),
            restart: AtomicBool::new(false),
            rush: Arc::default(),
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
    /// Change a setting at once. Only while the engine waits with an opened file: it answers right
    /// away then, and the commands of the worker stay in order.
    pub fn set_now(&self, name: &CStr, value: &CStr) {
        // SAFETY: Live worker-owned core; the engine copies both strings during the call.
        let code = unsafe {
            (self.api.set_property)(
                self.core._handle.pointer.as_ptr(),
                name.as_ptr(),
                value.as_ptr(),
            )
        };
        if code < 0 {
            tracing::warn!(code, "opened_setting_refused");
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
