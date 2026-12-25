//! Audited subset of mpv client.h/render.h at the pinned revision (client API 2.7). The corresponding header URLs are
//! pinned in packaging/mpv-runtime.json. No render context or native callback exists in M0.
use std::{
    ffi::{CStr, CString, c_char, c_int, c_ulong, c_void},
    marker::PhantomData,
    path::Path,
    ptr::NonNull,
    rc::Rc,
};

use libloading::Library;

use super::{EngineError, EngineInfo, VerifiedRuntime};

#[cfg(windows)]
mod com;
pub(super) mod credentials;
pub(super) mod dialog;
pub(super) mod display;
pub(super) mod exit;
pub(super) mod hotkeys;
pub(super) mod instance;
pub(super) mod layers;
pub(super) mod message;
mod pace;
pub(super) mod playback;
pub(super) mod taskbar;
pub(super) mod thumbnails;
pub(super) mod tray;
mod turn;
pub(super) mod web;

#[repr(C)]
struct MpvHandle {
    _opaque: [u8; 0],
}
#[repr(C)]
struct RenderContext {
    _opaque: [u8; 0],
}
#[repr(C)]
struct RenderParam {
    kind: c_int,
    data: *mut c_void,
}

type ApiVersion = unsafe extern "C" fn() -> c_ulong;
type Create = unsafe extern "C" fn() -> *mut MpvHandle;
type SetOption = unsafe extern "C" fn(*mut MpvHandle, *const c_char, *const c_char) -> c_int;
type Initialize = unsafe extern "C" fn(*mut MpvHandle) -> c_int;
type Destroy = unsafe extern "C" fn(*mut MpvHandle);
type GetString = unsafe extern "C" fn(*mut MpvHandle, *const c_char) -> *mut c_char;
type Free = unsafe extern "C" fn(*mut c_void);
type RenderCreate =
    unsafe extern "C" fn(*mut *mut RenderContext, *mut MpvHandle, *mut RenderParam) -> c_int;
type RenderFree = unsafe extern "C" fn(*mut RenderContext);

#[derive(Clone, Copy)]
struct Functions {
    create: Create,
    set_option: SetOption,
    initialize: Initialize,
    destroy: Destroy,
}

struct OwnedHandle {
    pointer: NonNull<MpvHandle>,
    destroy: Destroy,
    // Deliberately !Send/!Sync: creation, client calls and destruction share one owner thread.
    _thread_bound: PhantomData<Rc<()>>,
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: This is the unique owner returned by create. It is dropped once, on its
        // creating thread, before Core's library. No callbacks, renders or other clients exist
        // in M0, including on failed initialization. terminate_destroy waits for native teardown.
        unsafe { (self.destroy)(self.pointer.as_ptr()) };
    }
}

pub(super) struct Core {
    // Rust drops fields in declaration order: the native core must die before unloading code.
    _handle: OwnedHandle,
    _library: Library,
    info: EngineInfo,
}

impl Core {
    /// `shaders` is a folder where the engine keeps the drawing programs it has compiled.
    pub fn open(runtime: &VerifiedRuntime, shaders: Option<&Path>) -> Result<Self, EngineError> {
        let library = load_library(&runtime.library)?;
        // SAFETY: Signatures use the pinned C headers and platform C integer widths. The library
        // is an explicitly verified private artifact and stays alive for every symbol call.
        let (version, functions, get_string, free) = unsafe {
            let version = *library
                .get::<ApiVersion>(b"mpv_client_api_version\0")
                .map_err(|_| EngineError::MissingSymbol("mpv_client_api_version"))?;
            let functions = Functions {
                create: *library
                    .get::<Create>(b"mpv_create\0")
                    .map_err(|_| EngineError::MissingSymbol("mpv_create"))?,
                set_option: *library
                    .get::<SetOption>(b"mpv_set_option_string\0")
                    .map_err(|_| EngineError::MissingSymbol("mpv_set_option_string"))?,
                initialize: *library
                    .get::<Initialize>(b"mpv_initialize\0")
                    .map_err(|_| EngineError::MissingSymbol("mpv_initialize"))?,
                destroy: *library
                    .get::<Destroy>(b"mpv_terminate_destroy\0")
                    .map_err(|_| EngineError::MissingSymbol("mpv_terminate_destroy"))?,
            };
            let get_string = *library
                .get::<GetString>(b"mpv_get_property_string\0")
                .map_err(|_| EngineError::MissingSymbol("mpv_get_property_string"))?;
            let free = *library
                .get::<Free>(b"mpv_free\0")
                .map_err(|_| EngineError::MissingSymbol("mpv_free"))?;
            // Check render entry points now. They are called once the window has a device.
            let _ = library
                .get::<RenderCreate>(b"mpv_render_context_create\0")
                .map_err(|_| EngineError::MissingSymbol("mpv_render_context_create"))?;
            let _ = library
                .get::<RenderFree>(b"mpv_render_context_free\0")
                .map_err(|_| EngineError::MissingSymbol("mpv_render_context_free"))?;
            (version(), functions, get_string, free)
        };
        let (api_major, api_minor) = compatible_api(version)?;
        let shaders = shaders.and_then(|folder| CString::new(folder.to_str()?).ok());
        let handle = initialize_handle(functions, shaders.as_deref())?;
        // SAFETY: The initialized core is live, called only by its owning thread. The property
        // name is a static NUL-terminated string. mpv allocates the returned string for the caller.
        let raw_version = unsafe { get_string(handle.pointer.as_ptr(), c"mpv-version".as_ptr()) };
        let engine_version = if raw_version.is_null() {
            "Version unavailable".to_owned()
        } else {
            // SAFETY: A successful mpv_get_property_string returns a NUL-terminated allocation.
            // Copy it before freeing through the same library; never retain a borrowed C string.
            let text = unsafe { CStr::from_ptr(raw_version) }
                .to_string_lossy()
                .chars()
                .filter(|ch| !ch.is_control())
                .take(128)
                .collect();
            // SAFETY: raw_version is the owned allocation above, freed exactly once with mpv_free.
            unsafe { free(raw_version.cast()) };
            text
        };
        Ok(Self {
            _handle: handle,
            _library: library,
            info: EngineInfo {
                version: engine_version,
                api_major,
                api_minor,
            },
        })
    }

    pub fn info(&self) -> &EngineInfo {
        &self.info
    }
}

fn compatible_api(version: c_ulong) -> Result<(u64, u64), EngineError> {
    let major = (version >> 16) as u64;
    let minor = (version & 0xffff) as u64;
    if major != 2 || minor < 7 {
        return Err(EngineError::IncompatibleApi { major, minor });
    }
    Ok((major, minor))
}

fn initialize_handle(
    functions: Functions,
    shaders: Option<&CStr>,
) -> Result<OwnedHandle, EngineError> {
    // SAFETY: Functions come from the retained pinned library (or controlled unit-test stubs).
    // No process locale changes are made; Rust starts with LC_NUMERIC=C as required by libmpv.
    let pointer = NonNull::new(unsafe { (functions.create)() }).ok_or(EngineError::Create)?;
    let handle = OwnedHandle {
        pointer,
        destroy: functions.destroy,
        _thread_bound: PhantomData,
    };
    let options = [
        ("config", c"config", c"no"),
        ("access-references", c"access-references", c"no"),
        ("autoload-files", c"autoload-files", c"no"),
        ("load-scripts", c"load-scripts", c"no"),
        ("ytdl", c"ytdl", c"no"),
        ("osc", c"osc", c"no"),
        ("terminal", c"terminal", c"no"),
        ("input-default-bindings", c"input-default-bindings", c"no"),
        ("input-vo-keyboard", c"input-vo-keyboard", c"no"),
        ("osd-level", c"osd-level", c"0"),
        ("idle", c"idle", c"yes"),
        // Hold the final frame at end of file. The worker reads `eof-reached` to end playback;
        // leaving `pause` alone keeps it a record of what the user asked for.
        ("keep-open", c"keep-open", c"yes"),
        ("keep-open-pause", c"keep-open-pause", c"no"),
        ("vo", c"vo", c"libmpv"),
        // Only Windows' own output. When a device refuses a format, the engine would try SDL next,
        // and its SDL output can wait for itself forever while closing.
        ("ao", c"ao", c"wasapi"),
        // interaction::MAX_VOLUME
        ("volume-max", c"volume-max", c"150"),
        ("volume", c"volume", c"70"),
        ("pause", c"pause", c"yes"),
        // adjust::Deinterlace::Auto: only frames the file marks as interlaced.
        ("deinterlace", c"deinterlace", c"auto"),
        // The default enlarges color with a wide filter at the video's full size. In 4K that alone
        // takes about 40% of an integrated graphics chip, and frames drop when anything else draws.
        ("cscale", c"cscale", c"bilinear"),
        // By default every way to share decoded frames with the graphics card is loaded at startup.
        // On laptops with two chips that wakes the NVIDIA one, and closing then waits about two
        // seconds for it. Only this one is used: the engine draws with Direct3D.
        ("gpu-hwdec-interop", c"gpu-hwdec-interop", c"d3d11va"),
        // `worker::COPYLESS` explains these. Most files have H.264 video.
        ("d3d11va-zero-copy", c"d3d11va-zero-copy", c"yes"),
        ("vd-lavc-o", c"vd-lavc-o", c"apply_cropping=0"),
        // Every frame that a decoder could need at once is reserved, 3 MB each in 1080p. The engine
        // adds one for each thread, although the chip does the work, and six to spare. With three to
        // spare, jumps in videos that refer to 16 frames sometimes ran out; four were enough.
        ("hwdec-threads", c"hwdec-threads", c"1"),
        ("hwdec-extra-frames", c"hwdec-extra-frames", c"5"),
        // The engine would draw each frame up to 50 ms early, and the window could do nothing else until
        // the frame is due. This way its own thread waits.
        ("video-timing-offset", c"video-timing-offset", c"0"),
        // The engine would measure the brightest point of every HDR frame and darken the picture to
        // fit it. Use the brightness the file states.
        ("hdr-compute-peak", c"hdr-compute-peak", c"no"),
    ];
    for (label, name, value) in options {
        // SAFETY: The live uninitialized handle has one owner. The strings are static C strings;
        // set_option_string copies their values and does not retain application-owned pointers.
        let code =
            unsafe { (functions.set_option)(pointer.as_ptr(), name.as_ptr(), value.as_ptr()) };
        if code < 0 {
            return Err(EngineError::Option {
                option: label,
                code,
            });
        }
    }
    if let Some(folder) = shaders {
        // SAFETY: As above; the engine copies the string. Without it every start compiles again.
        let code = unsafe {
            (functions.set_option)(
                pointer.as_ptr(),
                c"gpu-shader-cache-dir".as_ptr(),
                folder.as_ptr(),
            )
        };
        if code < 0 {
            tracing::warn!(code, "shader_folder_refused");
        }
    }
    // SAFETY: All options are set, the handle is live and uniquely used on this thread. No media
    // or renderer is attached. Failure drops the handle before the library is unloaded.
    let code = unsafe { (functions.initialize)(pointer.as_ptr()) };
    if code < 0 {
        return Err(EngineError::Initialize(code));
    }
    Ok(handle)
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn load_library(path: &Path) -> Result<Library, EngineError> {
    use libloading::os::windows::{
        LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, Library as WindowsLibrary,
    };
    // SAFETY: Verification supplied an absolute canonical path to the pinned private runtime.
    // Initialization code executes on the engine worker. Dependency lookup is scoped to that
    // DLL's directory and System32; no global PATH/current-directory lookup is introduced.
    unsafe {
        WindowsLibrary::load_with_flags(
            path,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    }
    .map(Library::from)
    .map_err(EngineError::Load)
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn load_library(_path: &Path) -> Result<Library, EngineError> {
    Err(EngineError::UnsupportedPlatform)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Default)]
    struct Mock {
        destroyed: usize,
        fail_option: bool,
        fail_init: bool,
        options: Vec<String>,
    }
    thread_local! { static MOCK: RefCell<Mock> = RefCell::new(Mock::default()); }

    unsafe extern "C" fn create() -> *mut MpvHandle {
        Box::into_raw(Box::new(0_u8)).cast()
    }
    unsafe extern "C" fn option(
        _handle: *mut MpvHandle,
        name: *const c_char,
        _value: *const c_char,
    ) -> c_int {
        // SAFETY: initialize_handle passes a static NUL-terminated option name.
        let name = unsafe { CStr::from_ptr(name) }.to_str().unwrap();
        MOCK.with_borrow_mut(|mock| {
            mock.options.push(name.into());
            if mock.fail_option { -5 } else { 0 }
        })
    }
    unsafe extern "C" fn initialize(_handle: *mut MpvHandle) -> c_int {
        MOCK.with_borrow(|mock| if mock.fail_init { -3 } else { 0 })
    }
    unsafe extern "C" fn destroy(handle: *mut MpvHandle) {
        // SAFETY: The mock create allocated this u8; OwnedHandle transfers it here exactly once.
        drop(unsafe { Box::from_raw(handle.cast::<u8>()) });
        MOCK.with_borrow_mut(|mock| mock.destroyed += 1);
    }
    fn functions() -> Functions {
        Functions {
            create,
            set_option: option,
            initialize,
            destroy,
        }
    }

    #[test]
    fn failed_option_and_initialization_destroy_the_core_once() {
        for fail_option in [true, false] {
            MOCK.set(Mock {
                fail_option,
                fail_init: !fail_option,
                ..Mock::default()
            });
            assert!(initialize_handle(functions(), None).is_err());
            MOCK.with_borrow(|mock| assert_eq!(mock.destroyed, 1));
        }
    }

    #[test]
    fn successful_core_uses_app_owned_configuration_and_destroys_once() {
        MOCK.set(Mock::default());
        let handle = initialize_handle(functions(), None).unwrap();
        MOCK.with_borrow(|mock| {
            assert_eq!(mock.destroyed, 0);
            assert!(mock.options.iter().any(|value| value == "config"));
            assert!(mock.options.iter().any(|value| value == "load-scripts"));
        });
        drop(handle);
        MOCK.with_borrow(|mock| assert_eq!(mock.destroyed, 1));
    }

    #[test]
    fn refuses_old_minor_and_different_major_apis() {
        assert!(compatible_api((2 << 16) | 6).is_err());
        assert!(compatible_api(3 << 16).is_err());
        assert_eq!(compatible_api((2 << 16) | 7).unwrap(), (2, 7));
        assert_eq!(compatible_api((2 << 16) | 8).unwrap(), (2, 8));
    }
}
