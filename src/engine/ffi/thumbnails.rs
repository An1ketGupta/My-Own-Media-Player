//! Small pictures of media files, made by Windows in the same way as in Explorer. A thread of its
//! own asks for them, because a slow disk or a broken file can hold a request up.
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, SyncSender};

/// Longest side of a picture, in pixels.
const SIZE: i32 = 256;
/// Requests waiting at most; more are refused and can be repeated later.
const WAITING: usize = 32;

/// Opaque RGBA pixels, top row first.
pub struct Thumbnail {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// Dropping this ends the thread after its current request, without waiting for it: closing the
/// app must not depend on a file that does not answer.
pub struct Thumbnails {
    requests: SyncSender<PathBuf>,
    results: Receiver<(PathBuf, Option<Thumbnail>)>,
}
impl Thumbnails {
    /// `notify` runs on the thread after each result.
    pub fn start(notify: impl Fn() + Send + 'static) -> std::io::Result<Self> {
        let (requests, inbox) = mpsc::sync_channel::<PathBuf>(WAITING);
        let (outbox, results) = mpsc::channel();
        std::thread::Builder::new()
            .name("thumbnails".into())
            .spawn(move || {
                let _apartment = native::Apartment::enter();
                while let Ok(path) = inbox.recv() {
                    let picture = native::picture(&path);
                    if outbox.send((path, picture)).is_err() {
                        return;
                    }
                    notify();
                }
            })?;
        Ok(Self { requests, results })
    }
    /// Whether the request was accepted.
    pub fn request(&self, path: PathBuf) -> bool {
        self.requests.try_send(path).is_ok()
    }
    /// A finished request; `None` for the picture when Windows has none.
    pub fn try_result(&self) -> Option<(PathBuf, Option<Thumbnail>)> {
        self.results.try_recv().ok()
    }
}

/// Windows bitmaps are blue first, and leave the fourth byte unset for pictures without
/// transparency.
#[cfg_attr(not(windows), allow(dead_code))]
fn opaque_rgba(mut pixels: Vec<u8>) -> Vec<u8> {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    pixels
}

#[cfg(windows)]
mod native {
    use super::{SIZE, Thumbnail, opaque_rgba};
    use crate::engine::ffi::com::{Object, method, release};
    use std::{marker::PhantomData, os::windows::ffi::OsStrExt, path::Path, ptr::null_mut};
    use windows_sys::{
        Win32::{
            Foundation::SIZE as Extent,
            Graphics::Gdi::{
                BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC,
                GetDIBits, GetObjectW, HBITMAP, ReleaseDC,
            },
            System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            UI::Shell::SHCreateItemFromParsingName,
        },
        core::GUID,
    };

    const IMAGE_FACTORY: GUID = GUID::from_u128(0xbcc18b79_ba16_442f_80c4_8a59c30c463b);
    /// Slot of IShellItemImageFactory::GetImage from shobjidl_core.h, counted from IUnknown.
    const GET_IMAGE: usize = 3;
    /// A real picture of the contents, never the icon of the file type.
    const THUMBNAIL_ONLY: i32 = 8;

    /// COM on the current thread until dropped; not movable to another thread.
    pub struct Apartment(bool, PhantomData<*const ()>);
    impl Apartment {
        pub fn enter() -> Self {
            // SAFETY: No pointers are kept. Each success is balanced by `drop` on this thread.
            let code = unsafe { CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32) };
            Self(code >= 0, PhantomData)
        }
    }
    impl Drop for Apartment {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: Balances the successful call in `enter`, on the same thread.
                unsafe { CoUninitialize() }
            }
        }
    }

    pub fn picture(path: &Path) -> Option<Thumbnail> {
        let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut factory: Object = null_mut();
        // SAFETY: `name` is NUL-terminated and outlives the call; `factory` is a live out-pointer
        // for the interface that the GUID names.
        let code = unsafe {
            SHCreateItemFromParsingName(name.as_ptr(), null_mut(), &IMAGE_FACTORY, &mut factory)
        };
        if code < 0 || factory.is_null() {
            return None;
        }
        let mut bitmap: HBITMAP = null_mut();
        // SAFETY: `factory` is a live IShellItemImageFactory whose slot 3 has this documented
        // signature. The one reference is released once, after its last use.
        let code = unsafe {
            let call: unsafe extern "system" fn(Object, Extent, i32, *mut HBITMAP) -> i32 =
                std::mem::transmute(method(factory, GET_IMAGE));
            let extent = Extent { cx: SIZE, cy: SIZE };
            let code = call(factory, extent, THUMBNAIL_ONLY, &mut bitmap);
            release(factory);
            code
        };
        if code < 0 || bitmap.is_null() {
            return None;
        }
        let result = read(bitmap);
        // SAFETY: GetImage gave this bitmap to the caller, and nothing uses it any more.
        unsafe { DeleteObject(bitmap) };
        result
    }

    fn read(bitmap: HBITMAP) -> Option<Thumbnail> {
        let mut info = BITMAP::default();
        // SAFETY: `bitmap` is live, and the size passed is that of the structure written to.
        let written =
            unsafe { GetObjectW(bitmap, size_of::<BITMAP>() as i32, (&raw mut info).cast()) };
        let (width, height) = (info.bmWidth, info.bmHeight.abs());
        if written == 0 || !(1..=2 * SIZE).contains(&width) || !(1..=2 * SIZE).contains(&height) {
            return None;
        }
        let mut pixels = vec![0_u8; width as usize * height as usize * 4];
        let mut format = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // Negative: the first row is the top one.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: The buffer holds `height` rows of `width` 32-bit pixels, exactly what this
        // format describes. The screen's device context is released on the thread that got it.
        let rows = unsafe {
            let screen = GetDC(null_mut());
            let rows = GetDIBits(
                screen,
                bitmap,
                0,
                height as u32,
                pixels.as_mut_ptr().cast(),
                &mut format,
                DIB_RGB_COLORS,
            );
            ReleaseDC(null_mut(), screen);
            rows
        };
        (rows == height).then(|| Thumbnail {
            width: width as usize,
            height: height as usize,
            rgba: opaque_rgba(pixels),
        })
    }
}
#[cfg(not(windows))]
mod native {
    pub struct Apartment;
    impl Apartment {
        pub fn enter() -> Self {
            Self
        }
    }
    pub fn picture(_: &std::path::Path) -> Option<super::Thumbnail> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn colors_are_reordered_and_opaque() {
        assert_eq!(
            opaque_rgba(vec![1, 2, 3, 0, 4, 5, 6, 9]),
            [3, 2, 1, 255, 6, 5, 4, 255]
        );
    }
    #[test]
    fn a_missing_file_answers_without_a_picture() {
        let (sender, notified) = mpsc::channel();
        let thumbnails = Thumbnails::start(move || {
            let _ = sender.send(());
        })
        .unwrap();
        let path = std::env::temp_dir().join("hushframe-no-such-file.mp4");
        assert!(thumbnails.request(path.clone()));
        notified
            .recv_timeout(std::time::Duration::from_secs(20))
            .unwrap();
        let (answered, picture) = thumbnails.try_result().unwrap();
        assert_eq!(answered, path);
        assert!(picture.is_none());
    }
}
