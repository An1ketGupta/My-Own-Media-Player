//! What the window shows: a Direct3D device and the layers that Windows combines.
//!
//! The video lies below, the interface above it with a transparent hole where the video shows. Each
//! layer is drawn only when it changes. A video frame therefore does not redraw the interface.
//!
//! While the interface shows nothing but the space around the video, its layer is let go: it is as
//! large as the window. Windows then fills that space and rounds the video's corners.
use super::turn::{Turn, Wake};
use egui::epaint::{ClippedPrimitive, Primitive, textures::TextureFilter};
use std::{collections::HashMap, ffi::c_void};
use windows::{
    Win32::{
        Foundation::{HMODULE, HWND, RECT},
        Graphics::{
            Direct3D::{
                D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP,
                D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
            },
            Direct3D11::*,
            DirectComposition::{
                DCOMPOSITION_BORDER_MODE_SOFT, DCompositionCreateDevice2,
                IDCompositionDesktopDevice, IDCompositionRectangleClip,
                IDCompositionScaleTransform, IDCompositionTarget, IDCompositionVisual2,
            },
            Dxgi::{Common::*, *},
        },
    },
    core::{Error, Interface, Owned, Result, s},
};

const CORNERS: &[u8] = include_bytes!("shaders/corners.cso");
const PIXELS: &[u8] = include_bytes!("shaders/pixels.cso");
const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;
/// Side of the picture that fills the space around the video. Windows enlarges it.
const PLAIN: u32 = 8;
/// Bytes of one `egui::epaint::Vertex`: position, texture coordinates and color.
const VERTEX: usize = size_of::<egui::epaint::Vertex>();

/// A rectangle in pixels, from the window's top left corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
}
impl Area {
    pub fn from_points(rect: egui::Rect, pixels_per_point: f32) -> Option<Self> {
        let pixel = |points: f32| (points * pixels_per_point).round() as i32;
        let (left, top) = (pixel(rect.min.x), pixel(rect.min.y));
        let (right, bottom) = (pixel(rect.max.x), pixel(rect.max.y));
        (right > left && bottom > top).then(|| Self {
            left,
            top,
            width: (right - left) as u32,
            height: (bottom - top) as u32,
        })
    }
}

/// Pictures in memory: RGBA rows from top to bottom.
pub struct Picture {
    pub size: [u32; 2],
    pub rgba: Vec<u8>,
}

/// One layer of the window and the buffers it is drawn into.
struct Layer {
    visual: IDCompositionVisual2,
    buffers: Option<(IDXGISwapChain1, [u32; 2])>,
    place: [i32; 2],
    /// Drawn since the buffers were made. Windows gets them only then, so nothing flashes.
    attached: bool,
    /// For layers that are drawn often: asks for a new look once the display can take a picture.
    wake: Option<Wake>,
    turn: Option<Turn>,
}
impl Layer {
    fn new(visual: IDCompositionVisual2, wake: Option<Wake>) -> Self {
        Self {
            visual,
            wake,
            turn: None,
            buffers: None,
            place: [0, 0],
            attached: false,
        }
    }
    /// Swap chains keep the flags they were made with.
    fn flags(&self) -> DXGI_SWAP_CHAIN_FLAG {
        if self.wake.is_some() {
            DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT
        } else {
            DXGI_SWAP_CHAIN_FLAG(0)
        }
    }
    /// Whether a picture can be presented without waiting for the display. If not, `wake` is
    /// called once it can.
    fn ready(&mut self) -> bool {
        self.turn.as_mut().is_none_or(Turn::ready)
    }
    /// The texture to draw the next picture into.
    fn target(
        &mut self,
        factory: &IDXGIFactory2,
        device: &ID3D11Device,
        size: [u32; 2],
        alpha: DXGI_ALPHA_MODE,
    ) -> Result<ID3D11Texture2D> {
        let flags = self.flags();
        if let Some((chain, current)) = &mut self.buffers
            && *current != size
        {
            // SAFETY: No texture of these buffers is alive here: every caller drops it after
            // presenting. Should the engine still hold one, the call fails and changes nothing.
            let resized =
                unsafe { chain.ResizeBuffers(0, size[0], size[1], DXGI_FORMAT_UNKNOWN, flags) };
            match resized {
                Ok(()) => *current = size,
                Err(error) if lost(&error) => return Err(error),
                Err(_) => self.buffers = None,
            }
        }
        if self.buffers.is_none() {
            let description = DXGI_SWAP_CHAIN_DESC1 {
                Width: size[0],
                Height: size[1],
                Format: FORMAT,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT | DXGI_USAGE_SHADER_INPUT,
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: alpha,
                Flags: flags.0 as u32,
                ..Default::default()
            };
            // SAFETY: Live factory and device; the description outlives the call.
            let chain =
                unsafe { factory.CreateSwapChainForComposition(device, &description, None) }?;
            self.turn = None;
            if let Some(wake) = &self.wake {
                let paced: IDXGISwapChain2 = chain.cast()?;
                // SAFETY: Live swap chain made with the flag for this. One waiting picture is
                // enough; more would only delay what a click does. Each call returns a new handle
                // that the caller has to close.
                let free = unsafe {
                    paced.SetMaximumFrameLatency(1)?;
                    Owned::new(paced.GetFrameLatencyWaitableObject())
                };
                self.turn = Some(Turn::new(free, wake.clone()));
            }
            self.buffers = Some((chain, size));
            self.attached = false;
        }
        let (chain, _) = self.buffers.as_ref().expect("made above");
        // SAFETY: Live swap chain; buffer 0 is the one to draw into.
        unsafe { chain.GetBuffer(0) }
    }
    /// Hand the drawn picture to Windows. The texture must have been dropped.
    fn present(&mut self, interval: u32) -> Result<()> {
        if let Some((chain, _)) = &self.buffers {
            if let Some(turn) = &mut self.turn {
                turn.take();
            }
            // SAFETY: Live swap chain on the thread that owns the device's context.
            unsafe { chain.Present(interval, DXGI_PRESENT(0)) }.ok()?;
            if !self.attached {
                // SAFETY: Live visual and swap chain; the visual keeps its own reference.
                unsafe { self.visual.SetContent(chain) }?;
                self.attached = true;
            }
        }
        Ok(())
    }
    fn hide(&mut self) -> Result<bool> {
        if self.buffers.take().is_none() {
            return Ok(false);
        }
        self.turn = None;
        self.attached = false;
        // SAFETY: Live visual; no content means that nothing is shown.
        unsafe { self.visual.SetContent(None) }?;
        Ok(true)
    }
    fn move_to(&mut self, place: [i32; 2]) -> Result<bool> {
        if self.place == place {
            return Ok(false);
        }
        // SAFETY: Live visual on its own thread.
        unsafe {
            self.visual.SetOffsetX2(place[0] as f32)?;
            self.visual.SetOffsetY2(place[1] as f32)?;
        }
        self.place = place;
        Ok(true)
    }
}

/// The graphics driver restarted or its chip was removed; everything on the device is gone.
pub fn lost(error: &Error) -> bool {
    [
        DXGI_ERROR_DEVICE_REMOVED,
        DXGI_ERROR_DEVICE_RESET,
        DXGI_ERROR_DEVICE_HUNG,
        DXGI_ERROR_DRIVER_INTERNAL_ERROR,
    ]
    .contains(&error.code())
}

/// Belongs to the window's thread, like every object in it.
pub struct Layers {
    device: ID3D11Device,
    context: ID3D11DeviceContext1,
    factory: IDXGIFactory2,
    composition: IDCompositionDesktopDevice,
    /// One color below the video, in place of the interface.
    plain: Layer,
    plain_color: Option<egui::Color32>,
    plain_scale: IDCompositionScaleTransform,
    rounding: IDCompositionRectangleClip,
    video: Layer,
    interface: Layer,
    painter: Painter,
    /// Something changed that Windows does not know yet.
    changed: bool,
    _root: IDCompositionVisual2,
    _target: IDCompositionTarget,
}
impl Layers {
    /// `window` is a live window of this thread that was made without a redirection bitmap. `wake`
    /// is called when a layer that was not ready can take a picture.
    pub fn new(window: isize, wake: Wake) -> Result<Self> {
        let (device, context) = device()?;
        // SAFETY: Live objects of this thread throughout. The window outlives `Layers`: the host
        // drops these before its window.
        unsafe {
            let dxgi: IDXGIDevice = device.cast()?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            // Without a device of its own: the layers only show swap chains.
            let composition: IDCompositionDesktopDevice = DCompositionCreateDevice2(None)?;
            let target = composition.CreateTargetForHwnd(HWND(window as *mut c_void), true)?;
            let root = composition.CreateVisual()?;
            let video = composition.CreateVisual()?;
            let interface = composition.CreateVisual()?;
            let plain = composition.CreateVisual()?;
            let plain_scale = composition.CreateScaleTransform()?;
            plain.SetTransform(&plain_scale)?;
            let rounding = composition.CreateRectangleClip()?;
            video.SetBorderMode(DCOMPOSITION_BORDER_MODE_SOFT)?;
            root.AddVisual(&plain, false, None)?;
            root.AddVisual(&video, true, &plain)?;
            root.AddVisual(&interface, true, &video)?;
            target.SetRoot(&root)?;
            let painter = Painter::new(&device)?;
            Ok(Self {
                context: context.cast()?,
                factory,
                composition,
                plain: Layer::new(plain, None),
                plain_color: None,
                plain_scale,
                rounding,
                video: Layer::new(video, Some(wake.clone())),
                interface: Layer::new(interface, Some(wake)),
                painter,
                changed: true,
                _root: root,
                _target: target,
                device,
            })
        }
    }
    pub(super) fn context(&self) -> &ID3D11DeviceContext {
        &self.context
    }
    /// The device for the engine, which takes its own reference.
    pub(super) fn device(&self) -> *mut c_void {
        self.device.as_raw()
    }
    /// Whether `paint` can draw now. The display takes one picture per refresh, so that animations
    /// run at its pace.
    pub fn interface_ready(&mut self) -> bool {
        self.interface.ready()
    }
    pub(super) fn video_ready(&mut self) -> bool {
        self.video.ready()
    }
    /// Draw the interface. Waits for the display only if `interface_ready` was not asked or false.
    pub fn paint(
        &mut self,
        size: [u32; 2],
        pixels_per_point: f32,
        primitives: &[ClippedPrimitive],
    ) -> Result<()> {
        let target = self.interface.target(
            &self.factory,
            &self.device,
            size,
            DXGI_ALPHA_MODE_PREMULTIPLIED,
        )?;
        let fresh = !self.interface.attached;
        self.painter.draw(
            &self.device,
            &self.context,
            &target,
            size,
            pixels_per_point,
            primitives,
        )?;
        drop(target);
        self.interface.present(1)?;
        self.changed |= fresh;
        if self.plain_color.take().is_some() {
            self.plain.hide()?;
            // SAFETY: Live visual of this thread; no clip shows all of it.
            unsafe { self.video.visual.SetClip(None) }?;
            self.changed = true;
        }
        Ok(())
    }
    /// Let go of the interface's layer. `color` surrounds the video, whose corners get `radius`.
    pub fn show_only_video(
        &mut self,
        size: [u32; 2],
        color: egui::Color32,
        radius: f32,
    ) -> Result<()> {
        if self.plain_color != Some(color) {
            let target = self.plain.target(
                &self.factory,
                &self.device,
                [PLAIN; 2],
                DXGI_ALPHA_MODE_IGNORE,
            )?;
            let mut view = None;
            let color = color.to_array().map(|part| f32::from(part) / 255.0);
            // SAFETY: Live texture of this device that can be drawn into.
            unsafe {
                self.device
                    .CreateRenderTargetView(&target, None, Some(&mut view))?;
                if let Some(view) = &view {
                    self.context.ClearRenderTargetView(view, &color);
                }
                self.context.ClearState();
            }
            drop((view, target));
            self.plain.present(0)?;
        }
        let video = self.video_size().unwrap_or_default();
        // SAFETY: Live composition objects of this thread. The clip is in the video's own pixels.
        unsafe {
            self.plain_scale.SetScaleX2(size[0] as f32 / PLAIN as f32)?;
            self.plain_scale.SetScaleY2(size[1] as f32 / PLAIN as f32)?;
            let clip = &self.rounding;
            clip.SetLeft2(0.0)?;
            clip.SetTop2(0.0)?;
            clip.SetRight2(video[0] as f32)?;
            clip.SetBottom2(video[1] as f32)?;
            clip.SetTopLeftRadiusX2(radius)?;
            clip.SetTopLeftRadiusY2(radius)?;
            clip.SetTopRightRadiusX2(radius)?;
            clip.SetTopRightRadiusY2(radius)?;
            clip.SetBottomLeftRadiusX2(radius)?;
            clip.SetBottomLeftRadiusY2(radius)?;
            clip.SetBottomRightRadiusX2(radius)?;
            clip.SetBottomRightRadiusY2(radius)?;
            self.video.visual.SetClip(clip)?;
        }
        self.plain_color = Some(color);
        if self.interface.hide()? {
            // SAFETY: Live context. Memory of released pictures returns once the chip is done.
            unsafe { self.context.Flush() };
        }
        self.changed = true;
        Ok(())
    }
    /// Take new pictures and glyphs. Once per pass, whether or not it is drawn.
    pub fn update_textures(&mut self, delta: &egui::TexturesDelta) -> Result<()> {
        self.painter.update(&self.device, &self.context, delta)
    }
    /// Forget pictures the interface no longer uses, after drawing.
    pub fn free_textures(&mut self, delta: &egui::TexturesDelta) {
        for id in &delta.free {
            self.painter.textures.remove(id);
        }
    }
    /// Draw the video layer with `draw`, which gets a live texture of the asked size.
    pub(super) fn paint_video(
        &mut self,
        area: Area,
        draw: impl FnOnce(&Self, &ID3D11Texture2D) -> std::result::Result<(), String>,
    ) -> std::result::Result<(), String> {
        let text = |error: Error| {
            tracing::warn!(code = error.code().0, "video_layer_failed");
            super::playback::INTERRUPTED.to_owned()
        };
        let target = self
            .video
            .target(
                &self.factory,
                &self.device,
                [area.width, area.height],
                DXGI_ALPHA_MODE_IGNORE,
            )
            .map_err(text)?;
        let fresh = !self.video.attached;
        draw(self, &target)?;
        drop(target);
        self.video.present(0).map_err(text)?;
        self.changed |= fresh;
        self.changed |= self.video.move_to([area.left, area.top]).map_err(text)?;
        Ok(())
    }
    /// Size of the video layer's picture, if it shows one.
    pub(super) fn video_size(&self) -> Option<[u32; 2]> {
        self.video.buffers.as_ref().map(|(_, size)| *size)
    }
    pub(super) fn move_video(&mut self, area: Area) -> Result<()> {
        self.changed |= self.video.move_to([area.left, area.top])?;
        Ok(())
    }
    /// Whether the graphics driver restarted or its chip was removed. Make new `Layers` then.
    pub fn gone(&self) -> bool {
        // SAFETY: Live device.
        unsafe { self.device.GetDeviceRemovedReason() }.is_err()
    }
    pub fn hide_video(&mut self) -> Result<()> {
        self.changed |= self.video.hide()?;
        Ok(())
    }
    /// Let Windows show what changed about the layers themselves. Their pictures need no commit.
    pub fn commit(&mut self) -> Result<()> {
        if std::mem::take(&mut self.changed) {
            // SAFETY: Live composition device of this thread.
            unsafe { self.composition.Commit() }?;
        }
        Ok(())
    }
    /// A texture that is not part of a layer, for reading pictures back.
    fn separate(&self, size: [u32; 2], staging: bool) -> Result<ID3D11Texture2D> {
        let bind = D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0;
        let description = D3D11_TEXTURE2D_DESC {
            Width: size[0].max(1),
            Height: size[1].max(1),
            MipLevels: 1,
            ArraySize: 1,
            Format: FORMAT,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: if staging {
                D3D11_USAGE_STAGING
            } else {
                D3D11_USAGE_DEFAULT
            },
            BindFlags: if staging { 0 } else { bind as u32 },
            CPUAccessFlags: if staging {
                D3D11_CPU_ACCESS_READ.0 as u32
            } else {
                0
            },
            MiscFlags: 0,
        };
        let mut texture = None;
        // SAFETY: Live device, complete description, no initial data, writable output.
        unsafe {
            self.device
                .CreateTexture2D(&description, None, Some(&mut texture))
        }?;
        texture.ok_or_else(Error::empty)
    }
    /// Copy a texture of this device into memory.
    pub(super) fn read(&self, texture: &ID3D11Texture2D) -> Result<Picture> {
        let mut description = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: Live texture and writable output.
        unsafe { texture.GetDesc(&mut description) };
        let size = [description.Width, description.Height];
        let copy = self.separate(size, true)?;
        let row = size[0] as usize * 4;
        let mut rgba = Vec::with_capacity(row * size[1] as usize);
        // SAFETY: Both textures have this size and format. The mapped memory holds `RowPitch` bytes
        // for each row, of which the first `row` are pixels, until it is unmapped.
        unsafe {
            self.context.CopyResource(&copy, texture);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            for y in 0..size[1] as usize {
                let start = mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize);
                rgba.extend_from_slice(std::slice::from_raw_parts(start, row));
            }
            self.context.Unmap(&copy, 0);
        }
        Ok(Picture { size, rgba })
    }
    /// The window as it looks, for the developer checks. `video` draws the video again.
    pub fn screenshot(
        &mut self,
        size: [u32; 2],
        pixels_per_point: f32,
        primitives: &[ClippedPrimitive],
        video: Option<(Area, &super::playback::VideoSurface)>,
    ) -> Result<Picture> {
        let target = self.separate(size, false)?;
        self.painter.draw(
            &self.device,
            &self.context,
            &target,
            size,
            pixels_per_point,
            primitives,
        )?;
        let mut picture = self.read(&target)?;
        let below = match video {
            Some((area, surface)) => {
                let target = self.separate([area.width, area.height], false)?;
                surface
                    .draw_again(&target)
                    .then(|| self.read(&target))
                    .transpose()?
                    .map(|below| (area, below))
            }
            None => None,
        };
        for (index, pixel) in picture.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let left = 255 - u32::from(pixel[3]);
            if left > 0
                && let Some((area, below)) = &below
            {
                let x = (index % size[0] as usize) as i64 - i64::from(area.left);
                let y = (index / size[0] as usize) as i64 - i64::from(area.top);
                if (0..i64::from(area.width)).contains(&x)
                    && (0..i64::from(area.height)).contains(&y)
                {
                    let at = (y as usize * area.width as usize + x as usize) * 4;
                    for (color, video) in pixel.iter_mut().zip(&below.rgba[at..at + 3]) {
                        *color = (u32::from(*color) + (u32::from(*video) * left + 127) / 255)
                            .min(255) as u8;
                    }
                }
            }
            pixel[3] = 255;
        }
        Ok(picture)
    }
}

/// A hardware device, or Windows' own software one where a driver is missing.
fn device() -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    // Never SINGLETHREADED: the engine decodes on its own thread. The driver needs no further
    // threads for this little work, and without them it holds about 10 MB less.
    const USUAL: D3D11_CREATE_DEVICE_FLAG = D3D11_CREATE_DEVICE_FLAG(
        D3D11_CREATE_DEVICE_BGRA_SUPPORT.0
            | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS.0,
    );
    let attempts = [
        (
            D3D_DRIVER_TYPE_HARDWARE,
            USUAL | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
        ),
        (D3D_DRIVER_TYPE_HARDWARE, USUAL),
        (D3D_DRIVER_TYPE_WARP, USUAL),
    ];
    let mut result = Err(Error::empty());
    for (index, (kind, flags)) in attempts.into_iter().enumerate() {
        let (mut device, mut context) = (None, None);
        // SAFETY: Default adapter and feature levels, no software module, writable outputs.
        let made = unsafe {
            D3D11CreateDevice(
                None,
                kind,
                HMODULE::default(),
                flags,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        };
        match (made, device, context) {
            (Ok(()), Some(device), Some(context)) => {
                if index > 0 {
                    tracing::warn!(attempt = index, "graphics_device_fallback");
                }
                return Ok((device, context));
            }
            (Err(error), ..) => result = Err(error),
            _ => {}
        }
    }
    result
}

/// Draws egui's triangles.
struct Painter {
    corners: ID3D11VertexShader,
    pixels: ID3D11PixelShader,
    layout: ID3D11InputLayout,
    blend: ID3D11BlendState,
    raster: ID3D11RasterizerState,
    smooth: ID3D11SamplerState,
    sharp: ID3D11SamplerState,
    screen: ID3D11Buffer,
    vertices: Upload,
    indices: Upload,
    textures: HashMap<egui::TextureId, Texture>,
}
struct Texture {
    texture: ID3D11Texture2D,
    view: ID3D11ShaderResourceView,
    smooth: bool,
}
/// A buffer that is written anew for each picture and grows when needed.
struct Upload {
    kind: D3D11_BIND_FLAG,
    buffer: Option<(ID3D11Buffer, usize)>,
}
impl Upload {
    /// Writes the pieces one after the other.
    fn write<'a>(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext1,
        bytes: usize,
        pieces: impl Iterator<Item = &'a [u8]>,
    ) -> Result<Option<ID3D11Buffer>> {
        if bytes == 0 {
            return Ok(None);
        }
        if self.buffer.as_ref().is_none_or(|(_, room)| *room < bytes) {
            let room = bytes.next_power_of_two().max(16 * 1024);
            let description = D3D11_BUFFER_DESC {
                ByteWidth: u32::try_from(room).map_err(|_| Error::empty())?,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: self.kind.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                ..Default::default()
            };
            let mut buffer = None;
            // SAFETY: Live device, complete description, writable output.
            unsafe { device.CreateBuffer(&description, None, Some(&mut buffer)) }?;
            self.buffer = buffer.map(|buffer| (buffer, room));
        }
        let (buffer, room) = self.buffer.as_ref().ok_or_else(Error::empty)?;
        // SAFETY: A dynamic buffer of `room` bytes on this thread's context. The copies stay inside
        // it, which is checked, and the memory is not used after unmapping.
        unsafe {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            context.Map(buffer, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))?;
            let mut at = 0;
            for piece in pieces {
                if at + piece.len() > *room {
                    break;
                }
                std::ptr::copy_nonoverlapping(
                    piece.as_ptr(),
                    mapped.pData.cast::<u8>().add(at),
                    piece.len(),
                );
                at += piece.len();
            }
            context.Unmap(buffer, 0);
        }
        Ok(Some(buffer.clone()))
    }
}
/// The memory of plain values, to copy it to the graphics chip.
fn bytes<T: Copy>(values: &[T]) -> &[u8] {
    // SAFETY: The callers pass `u32` and egui's `Vertex`: five 4-byte fields without padding, so
    // that every byte is initialized. The slice covers exactly the same memory.
    unsafe { std::slice::from_raw_parts(values.as_ptr().cast(), size_of_val(values)) }
}
impl Painter {
    fn new(device: &ID3D11Device) -> Result<Self> {
        const { assert!(VERTEX == 20) };
        let element = |name, format, offset| D3D11_INPUT_ELEMENT_DESC {
            SemanticName: name,
            SemanticIndex: 0,
            Format: format,
            InputSlot: 0,
            AlignedByteOffset: offset,
            InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
            InstanceDataStepRate: 0,
        };
        let elements = [
            element(s!("POSITION"), DXGI_FORMAT_R32G32_FLOAT, 0),
            element(s!("TEXCOORD"), DXGI_FORMAT_R32G32_FLOAT, 8),
            element(s!("COLOR"), DXGI_FORMAT_R8G8B8A8_UNORM, 16),
        ];
        let mut blending = D3D11_BLEND_DESC::default();
        // Premultiplied colors, also for the transparency that Windows uses.
        blending.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: true.into(),
            SrcBlend: D3D11_BLEND_ONE,
            DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOp: D3D11_BLEND_OP_ADD,
            SrcBlendAlpha: D3D11_BLEND_ONE,
            DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOpAlpha: D3D11_BLEND_OP_ADD,
            RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
        };
        let rasterizing = D3D11_RASTERIZER_DESC {
            FillMode: D3D11_FILL_SOLID,
            CullMode: D3D11_CULL_NONE,
            ScissorEnable: true.into(),
            DepthClipEnable: true.into(),
            ..Default::default()
        };
        let sampling = |filter| D3D11_SAMPLER_DESC {
            Filter: filter,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            ComparisonFunc: D3D11_COMPARISON_NEVER,
            MaxLOD: f32::MAX,
            ..Default::default()
        };
        let screen = D3D11_BUFFER_DESC {
            ByteWidth: 16,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        let mut made = (None, None, None, None, None, None, None, None);
        // SAFETY: Live device; the shaders are complete compiled programs, and the layout matches
        // the inputs of the first one. All descriptions and outputs outlive their calls.
        unsafe {
            device.CreateVertexShader(CORNERS, None, Some(&mut made.0))?;
            device.CreatePixelShader(PIXELS, None, Some(&mut made.1))?;
            device.CreateInputLayout(&elements, CORNERS, Some(&mut made.2))?;
            device.CreateBlendState(&blending, Some(&mut made.3))?;
            device.CreateRasterizerState(&rasterizing, Some(&mut made.4))?;
            device.CreateSamplerState(
                &sampling(D3D11_FILTER_MIN_MAG_MIP_LINEAR),
                Some(&mut made.5),
            )?;
            device
                .CreateSamplerState(&sampling(D3D11_FILTER_MIN_MAG_MIP_POINT), Some(&mut made.6))?;
            device.CreateBuffer(&screen, None, Some(&mut made.7))?;
        }
        Ok(Self {
            corners: made.0.ok_or_else(Error::empty)?,
            pixels: made.1.ok_or_else(Error::empty)?,
            layout: made.2.ok_or_else(Error::empty)?,
            blend: made.3.ok_or_else(Error::empty)?,
            raster: made.4.ok_or_else(Error::empty)?,
            smooth: made.5.ok_or_else(Error::empty)?,
            sharp: made.6.ok_or_else(Error::empty)?,
            screen: made.7.ok_or_else(Error::empty)?,
            vertices: Upload {
                kind: D3D11_BIND_VERTEX_BUFFER,
                buffer: None,
            },
            indices: Upload {
                kind: D3D11_BIND_INDEX_BUFFER,
                buffer: None,
            },
            textures: HashMap::new(),
        })
    }
    fn update(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext1,
        delta: &egui::TexturesDelta,
    ) -> Result<()> {
        for (id, change) in delta
            .set
            .iter()
            .flat_map(|(id, changes)| changes.iter().map(move |change| (id, change)))
        {
            let egui::ImageData::Color(image) = &change.image;
            let [width, height] = image.resolution();
            let pixels = image.pixels();
            if width == 0 || height == 0 || pixels.len() != width * height {
                continue;
            }
            let row = (width * 4) as u32;
            if let Some([x, y]) = change.pos {
                let Some(texture) = self.textures.get(id) else {
                    continue;
                };
                let mut whole = D3D11_TEXTURE2D_DESC::default();
                let place = D3D11_BOX {
                    left: x as u32,
                    top: y as u32,
                    front: 0,
                    right: (x + width) as u32,
                    bottom: (y + height) as u32,
                    back: 1,
                };
                // SAFETY: Live texture. The box lies inside it, which is checked, and the source
                // holds `height` rows of `row` bytes.
                unsafe {
                    texture.texture.GetDesc(&mut whole);
                    if place.right <= whole.Width && place.bottom <= whole.Height {
                        context.UpdateSubresource(
                            &texture.texture,
                            0,
                            Some(&place),
                            pixels.as_ptr().cast(),
                            row,
                            0,
                        );
                    }
                }
                continue;
            }
            let description = D3D11_TEXTURE2D_DESC {
                Width: width as u32,
                Height: height as u32,
                MipLevels: 1,
                ArraySize: 1,
                Format: FORMAT,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                ..Default::default()
            };
            let data = D3D11_SUBRESOURCE_DATA {
                pSysMem: pixels.as_ptr().cast(),
                SysMemPitch: row,
                SysMemSlicePitch: 0,
            };
            let (mut texture, mut view) = (None, None);
            // SAFETY: Live device. The source holds `height` rows of `row` bytes, checked above, and
            // is copied during the call.
            unsafe { device.CreateTexture2D(&description, Some(&data), Some(&mut texture)) }?;
            let texture: ID3D11Texture2D = texture.ok_or_else(Error::empty)?;
            // SAFETY: Live texture of this device that shaders may read.
            unsafe { device.CreateShaderResourceView(&texture, None, Some(&mut view)) }?;
            self.textures.insert(
                *id,
                Texture {
                    texture,
                    view: view.ok_or_else(Error::empty)?,
                    smooth: change.options.magnification == TextureFilter::Linear,
                },
            );
        }
        Ok(())
    }
    fn draw(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext1,
        target: &ID3D11Texture2D,
        size: [u32; 2],
        pixels_per_point: f32,
        primitives: &[ClippedPrimitive],
    ) -> Result<()> {
        let meshes = || {
            primitives
                .iter()
                .filter_map(|clipped| match &clipped.primitive {
                    Primitive::Mesh(mesh) => Some(mesh),
                    Primitive::Clear(_) | Primitive::Callback(_) => None,
                })
        };
        let vertices = self.vertices.write(
            device,
            context,
            meshes()
                .map(|mesh| size_of_val(mesh.vertices.as_slice()))
                .sum(),
            meshes().map(|mesh| bytes(&mesh.vertices)),
        )?;
        let indices = self.indices.write(
            device,
            context,
            meshes()
                .map(|mesh| size_of_val(mesh.indices.as_slice()))
                .sum(),
            meshes().map(|mesh| bytes(&mesh.indices)),
        )?;
        let mut view = None;
        // SAFETY: Live texture of this device that can be drawn into.
        unsafe { device.CreateRenderTargetView(target, None, Some(&mut view)) }?;
        let view = view.ok_or_else(Error::empty)?;
        let screen = [
            size[0] as f32 / pixels_per_point,
            size[1] as f32 / pixels_per_point,
            0.0,
            0.0,
        ];
        let viewport = D3D11_VIEWPORT {
            Width: size[0] as f32,
            Height: size[1] as f32,
            MaxDepth: 1.0,
            ..Default::default()
        };
        // SAFETY: All objects belong to this device and stay alive until the state is cleared at the
        // end. Offsets and counts describe the meshes written above, in the same order. egui's
        // indices stay inside their own mesh.
        unsafe {
            context.ClearRenderTargetView(&view, &[0.0; 4]);
            context.UpdateSubresource(&self.screen, 0, None, screen.as_ptr().cast(), 0, 0);
            context.OMSetRenderTargets(Some(&[Some(view.clone())]), None);
            context.OMSetBlendState(&self.blend, None, u32::MAX);
            context.RSSetState(&self.raster);
            context.RSSetViewports(Some(&[viewport]));
            context.IASetInputLayout(&self.layout);
            context.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.IASetVertexBuffers(0, 1, Some(&vertices), Some(&(VERTEX as u32)), Some(&0));
            context.IASetIndexBuffer(indices.as_ref(), DXGI_FORMAT_R32_UINT, 0);
            context.VSSetShader(&self.corners, None);
            context.VSSetConstantBuffers(0, Some(&[Some(self.screen.clone())]));
            context.PSSetShader(&self.pixels, None);
            let (mut first_index, mut first_vertex) = (0_u32, 0_i32);
            for clipped in primitives {
                let clip = pixels(clipped.clip_rect, pixels_per_point, size);
                match &clipped.primitive {
                    Primitive::Mesh(mesh) => {
                        let count = mesh.indices.len() as u32;
                        if let Some(texture) = self.textures.get(&mesh.texture_id)
                            && count > 0
                            && clip.right > clip.left
                            && clip.bottom > clip.top
                        {
                            let sampler = if texture.smooth {
                                &self.smooth
                            } else {
                                &self.sharp
                            };
                            context.RSSetScissorRects(Some(&[clip]));
                            context.PSSetSamplers(0, Some(&[Some(sampler.clone())]));
                            context.PSSetShaderResources(0, Some(&[Some(texture.view.clone())]));
                            context.DrawIndexed(count, first_index, first_vertex);
                        }
                        first_index += count;
                        first_vertex += mesh.vertices.len() as i32;
                    }
                    Primitive::Clear(rect) => {
                        let hole = pixels(*rect, pixels_per_point, size);
                        let hole = RECT {
                            left: hole.left.max(clip.left),
                            top: hole.top.max(clip.top),
                            right: hole.right.min(clip.right),
                            bottom: hole.bottom.min(clip.bottom),
                        };
                        if hole.right > hole.left && hole.bottom > hole.top {
                            context.ClearView(&view, &[0.0; 4], Some(&[hole]));
                        }
                    }
                    Primitive::Callback(_) => {}
                }
            }
            // The engine draws on the same context and expects nothing of this to be left.
            context.ClearState();
        }
        Ok(())
    }
}
/// Pixels of a rectangle in points, inside the window.
fn pixels(rect: egui::Rect, pixels_per_point: f32, size: [u32; 2]) -> RECT {
    let pixel =
        |points: f32, most: u32| (points * pixels_per_point).round().clamp(0.0, most as f32) as i32;
    RECT {
        left: pixel(rect.min.x, size[0]),
        top: pixel(rect.min.y, size[1]),
        right: pixel(rect.max.x, size[0]),
        bottom: pixel(rect.max.y, size[1]),
    }
}

/// Whether the mouse, a touchpad or the keyboard sent something that this thread did not take yet.
/// Windows hands over messages between threads first, however long input has been waiting.
pub fn input_waits() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetQueueStatus, QS_INPUT};
    // SAFETY: Only reads this thread's own message queue. The upper half tells what is in it.
    unsafe { GetQueueStatus(QS_INPUT) >> 16 != 0 }
}

/// Run timers that are due. Windows delivers the glide of a touchpad flick through one, and only
/// when nothing else waits. While the interface animates that would be never.
pub fn run_due_timers() {
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, PEEK_MESSAGE_REMOVE_TYPE, PM_QS_POSTMESSAGE, PM_REMOVE,
        PeekMessageW, WM_TIMER,
    };
    // A bound, because a timer can be due again at once.
    for _ in 0..16 {
        let mut message = MSG::default();
        let flags = PEEK_MESSAGE_REMOVE_TYPE(PM_REMOVE.0 | PM_QS_POSTMESSAGE.0);
        // SAFETY: Only timer messages of this thread's own windows, handled as its loop would.
        unsafe {
            if !PeekMessageW(&mut message, None, WM_TIMER, WM_TIMER, flags).as_bool() {
                break;
            }
            DispatchMessageW(&message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn areas_round_to_whole_pixels_and_skip_empty_ones() {
        let rect = egui::Rect::from_min_max(egui::pos2(10.0, 10.0), egui::pos2(110.4, 60.0));
        assert_eq!(
            Area::from_points(rect, 1.25),
            Some(Area {
                left: 13,
                top: 13,
                width: 125,
                height: 62
            })
        );
        assert_eq!(Area::from_points(egui::Rect::NOTHING, 1.0), None);
        assert_eq!(Area::from_points(egui::Rect::ZERO, 1.0), None);
    }

    #[test]
    fn clips_stay_inside_the_window() {
        let clip = pixels(egui::Rect::EVERYTHING, 1.5, [800, 600]);
        assert_eq!(
            (clip.left, clip.top, clip.right, clip.bottom),
            (0, 0, 800, 600)
        );
    }
}
