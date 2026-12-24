//! A Direct3D 11 device for the engine and a texture that OpenGL can read.
//!
//! The engine decodes and draws on this device, so frames stay on the graphics chip. The window is
//! drawn with OpenGL, which borrows the finished picture through `WGL_NV_DX_interop`. Every step can
//! fail on some driver; the caller then draws with OpenGL alone.
use super::playback::GlResolver;
use eframe::glow;
use libloading::Library;
use std::{
    ffi::c_void,
    ptr::{NonNull, null, null_mut},
};

type Raw = *mut c_void;
type CreateDevice = unsafe extern "system" fn(
    Raw,
    i32,
    Raw,
    u32,
    *const u32,
    u32,
    u32,
    *mut Raw,
    *mut u32,
    *mut Raw,
) -> i32;
type CreateTexture =
    unsafe extern "system" fn(Raw, *const TextureDescription, *const c_void, *mut Raw) -> i32;
type Release = unsafe extern "system" fn(Raw) -> u32;

/// D3D11_TEXTURE2D_DESC.
#[repr(C)]
struct TextureDescription {
    width: u32,
    height: u32,
    mip_levels: u32,
    array_size: u32,
    format: u32,
    sample_count: u32,
    sample_quality: u32,
    usage: u32,
    bind_flags: u32,
    cpu_access: u32,
    misc: u32,
}
const DRIVER_HARDWARE: i32 = 1;
/// BGRA_SUPPORT and VIDEO_SUPPORT. Never SINGLETHREADED: the engine decodes on its own thread.
const DEVICE_FLAGS: u32 = 0x20 | 0x800;
const SDK_VERSION: u32 = 7;
const FORMAT_RGBA8: u32 = 28;
/// SHADER_RESOURCE and RENDER_TARGET.
const BIND_FLAGS: u32 = 0x8 | 0x20;
/// Positions in the COM tables of IUnknown and ID3D11Device.
const RELEASE: usize = 2;
const CREATE_TEXTURE_2D: usize = 5;

/// One owned reference to a COM object.
struct Com(NonNull<c_void>);
impl Com {
    /// # Safety
    /// The object must be alive and entry `index` of its table must have type `F`.
    unsafe fn method<F: Copy>(&self, index: usize) -> F {
        const { assert!(size_of::<F>() == size_of::<*const c_void>()) };
        // SAFETY: Every COM object starts with a pointer to its function table. The caller
        // guarantees that the entry exists and has this function type.
        unsafe {
            let table = *self.0.as_ptr().cast::<*const *const c_void>();
            std::mem::transmute_copy(&*table.add(index))
        }
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: This value owns exactly one reference, which ends here.
        unsafe { self.method::<Release>(RELEASE)(self.0.as_ptr()) };
    }
}

pub(super) struct Device {
    device: Com,
}
impl Device {
    pub fn create() -> Result<Self, &'static str> {
        // Never unloaded: the engine keeps its own references to the device.
        let library = std::mem::ManuallyDrop::new(load()?);
        let mut device = null_mut();
        // SAFETY: The signature is that of D3D11CreateDevice. Null selects the default adapter,
        // no software module, the default feature levels and no immediate-context output.
        let result = unsafe {
            let create = library
                .get::<CreateDevice>(b"D3D11CreateDevice\0")
                .map_err(|_| "device_function")?;
            create(
                null_mut(),
                DRIVER_HARDWARE,
                null_mut(),
                DEVICE_FLAGS,
                null(),
                0,
                SDK_VERSION,
                &mut device,
                null_mut(),
                null_mut(),
            )
        };
        let device = NonNull::new(device).ok_or("device")?;
        let device = Com(device);
        if result < 0 {
            return Err("device");
        }
        Ok(Self { device })
    }
    pub fn as_ptr(&self) -> Raw {
        self.device.0.as_ptr()
    }
    fn texture(&self, size: [i32; 2]) -> Result<Com, &'static str> {
        let description = TextureDescription {
            width: size[0].max(1) as u32,
            height: size[1].max(1) as u32,
            mip_levels: 1,
            array_size: 1,
            format: FORMAT_RGBA8,
            sample_count: 1,
            sample_quality: 0,
            usage: 0,
            bind_flags: BIND_FLAGS,
            cpu_access: 0,
            misc: 0,
        };
        let mut texture = null_mut();
        // SAFETY: Live device, matching ID3D11Device::CreateTexture2D signature, a complete
        // description without initial data, and writable output storage.
        let result = unsafe {
            self.device.method::<CreateTexture>(CREATE_TEXTURE_2D)(
                self.as_ptr(),
                &description,
                null(),
                &mut texture,
            )
        };
        let texture = NonNull::new(texture).map(Com).ok_or("texture")?;
        if result < 0 {
            return Err("texture");
        }
        Ok(texture)
    }
}

#[cfg(windows)]
fn load() -> Result<Library, &'static str> {
    use libloading::os::windows::{LOAD_LIBRARY_SEARCH_SYSTEM32, Library as WindowsLibrary};
    // SAFETY: Windows' own library, searched in System32 only.
    unsafe { WindowsLibrary::load_with_flags("d3d11.dll", LOAD_LIBRARY_SEARCH_SYSTEM32) }
        .map(Library::from)
        .map_err(|_| "library")
}
#[cfg(not(windows))]
fn load() -> Result<Library, &'static str> {
    Err("platform")
}

// WGL_NV_DX_interop.
type Open = unsafe extern "system" fn(Raw) -> Raw;
type Close = unsafe extern "system" fn(Raw) -> i32;
type Register = unsafe extern "system" fn(Raw, Raw, u32, u32, u32) -> Raw;
type Unregister = unsafe extern "system" fn(Raw, Raw) -> i32;
type Access = unsafe extern "system" fn(Raw, i32, *mut Raw) -> i32;
struct Functions {
    close: Close,
    register: Register,
    unregister: Unregister,
    lock: Access,
    unlock: Access,
}
const ACCESS_READ_ONLY: u32 = 0;

/// The texture both sides use. Every method needs the window's OpenGL context current.
pub(super) struct Bridge {
    functions: Functions,
    /// The device as OpenGL knows it.
    shared: NonNull<c_void>,
    texture: Option<(Com, NonNull<c_void>)>,
    locked: bool,
    device: Device,
}
impl Bridge {
    pub fn open(resolver: &GlResolver, device: Device) -> Result<Self, &'static str> {
        macro_rules! function {
            ($name:literal, $kind:ty) => {{
                let pointer = resolver($name);
                if pointer.is_null() {
                    return Err("sharing_unsupported");
                }
                // SAFETY: The driver returned this WGL_NV_DX_interop function by its name. The
                // target type is its documented signature.
                unsafe { std::mem::transmute::<*const c_void, $kind>(pointer) }
            }};
        }
        let open = function!(c"wglDXOpenDeviceNV", Open);
        let functions = Functions {
            close: function!(c"wglDXCloseDeviceNV", Close),
            register: function!(c"wglDXRegisterObjectNV", Register),
            unregister: function!(c"wglDXUnregisterObjectNV", Unregister),
            lock: function!(c"wglDXLockObjectsNV", Access),
            unlock: function!(c"wglDXUnlockObjectsNV", Access),
        };
        // SAFETY: Current OpenGL context and a live device, which outlives the returned handle.
        let shared = NonNull::new(unsafe { open(device.as_ptr()) }).ok_or("sharing_refused")?;
        Ok(Self {
            functions,
            shared,
            texture: None,
            locked: false,
            device,
        })
    }
    /// Give `texture` new storage of this size that the engine can draw into.
    pub fn resize(&mut self, texture: glow::Texture, size: [i32; 2]) -> Result<(), &'static str> {
        self.release_texture();
        let storage = self.device.texture(size)?;
        // SAFETY: Live shared device, a texture of that device and an OpenGL texture name that
        // belongs to the current context. Both stay alive until the object is unregistered.
        let object = unsafe {
            (self.functions.register)(
                self.shared.as_ptr(),
                storage.0.as_ptr(),
                texture.0.get(),
                glow::TEXTURE_2D,
                ACCESS_READ_ONLY,
            )
        };
        let object = NonNull::new(object).ok_or("texture_refused")?;
        self.texture = Some((storage, object));
        Ok(())
    }
    /// The Direct3D texture to draw into while OpenGL does not hold it.
    pub fn target(&self) -> Option<Raw> {
        let (texture, _) = self.texture.as_ref().filter(|_| !self.locked)?;
        Some(texture.0.as_ptr())
    }
    /// Lend the texture to OpenGL. This also orders the two sides' work.
    pub fn lock(&mut self) -> Result<(), &'static str> {
        if !self.locked {
            let (_, object) = self.texture.as_ref().ok_or("no_texture")?;
            let mut object = object.as_ptr();
            // SAFETY: Registered object of this live shared device, one array entry.
            if unsafe { (self.functions.lock)(self.shared.as_ptr(), 1, &mut object) } == 0 {
                return Err("lock");
            }
            self.locked = true;
        }
        Ok(())
    }
    pub fn unlock(&mut self) {
        if self.locked
            && let Some((_, object)) = &self.texture
        {
            let mut object = object.as_ptr();
            // SAFETY: The object was locked by this bridge and OpenGL no longer uses it.
            unsafe { (self.functions.unlock)(self.shared.as_ptr(), 1, &mut object) };
            self.locked = false;
        }
    }
    fn release_texture(&mut self) {
        self.unlock();
        if let Some((_storage, object)) = self.texture.take() {
            // SAFETY: Registered once, unlocked above; the storage is released afterwards.
            unsafe { (self.functions.unregister)(self.shared.as_ptr(), object.as_ptr()) };
        }
    }
}
impl Drop for Bridge {
    /// The owner drops this on the thread where the OpenGL context is current.
    fn drop(&mut self) {
        self.release_texture();
        // SAFETY: No object is registered any more. The device is released after this.
        unsafe { (self.functions.close)(self.shared.as_ptr()) };
    }
}
