//! The app's window: its events, when it is drawn, and how it closes.
//!
//! The interface is drawn when something about it changes, and a video frame only draws the video.
use media_player::engine::{Area, Layers, VideoSurface, input_waits, run_due_timers};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    event::{DeviceEvent, DeviceId, StartCause, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    platform::windows::{IconExtWindows, WindowAttributesExtWindows},
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::{Icon, Window, WindowId},
};

/// Windows asks a hidden window for no picture, so its app logic runs this often instead.
const HIDDEN_INTERVAL: Duration = Duration::from_millis(100);
/// Draw without being asked after this long: Windows does not ask a window that others cover, even
/// when those are see-through, nor one that is always busy with other messages.
const MISSED_PICTURE: Duration = Duration::from_millis(30);
/// The longest a video frame lets waiting input go first.
const INPUT_FIRST: Duration = Duration::from_millis(8);
/// Time between attempts to use the graphics chip again after its driver restarted.
const GRAPHICS_RETRY: Duration = Duration::from_millis(500);
/// The display paces the pictures that are drawn. After one that was not, wait about as long.
const UNCHANGED_PAUSE: Duration = Duration::from_millis(10);
/// Largest picture side of every Direct3D 11 chip.
const TEXTURE_SIDE: usize = 16384;
/// The icon's number in the program file; build.rs puts it there.
const ICON: u16 = 1;

type Failure = Box<dyn std::error::Error>;

/// What the window shows and does.
pub trait Program {
    fn raw_input_hook(&mut self, input: &mut egui::RawInput);
    /// Runs before each picture, and alone while the window is hidden.
    fn logic(&mut self, ctx: &egui::Context);
    fn ui(&mut self, root: &mut egui::Ui);
    /// The engine's video, and where the last picture left room for it.
    fn video(&self) -> Option<(&Arc<VideoSurface>, Option<egui::Rect>)>;
    /// The color around the video and the radius of its corners in points, if it is a film.
    fn surroundings(&self) -> Option<(egui::Color32, f32)>;
    /// Every picture on the graphics chip is gone. Load them again.
    fn graphics_lost(&mut self);
    /// The window closes. The program's own data is still there.
    fn on_exit(&mut self);
}

/// The new window, for a program that starts.
pub struct Created {
    pub ctx: egui::Context,
    /// Its handle in Windows.
    pub handle: isize,
}

pub enum Message {
    Repaint {
        when: Instant,
        pass: u64,
    },
    Frame,
    /// The display can take a picture that had to wait for it.
    Ready,
    Access(egui_winit::accesskit_winit::Event),
}
impl From<egui_winit::accesskit_winit::Event> for Message {
    fn from(event: egui_winit::accesskit_winit::Event) -> Self {
        Self::Access(event)
    }
}

/// Runs on the main thread. Made before the window, so that other threads can already send to it.
pub struct Host {
    events: EventLoop<Message>,
    frame: Arc<AtomicBool>,
}
impl Host {
    pub fn new() -> Result<Self, Failure> {
        Ok(Self {
            events: EventLoop::with_user_event().build()?,
            frame: Arc::default(),
        })
    }
    /// Says that the engine has a new video frame. Several before the window answers count as one.
    pub fn frame_signal(&self) -> impl Fn() + Clone + Send + Sync + 'static {
        let proxy = Arc::new(Mutex::new(self.events.create_proxy()));
        let waiting = self.frame.clone();
        move || {
            if !waiting.swap(true, Ordering::AcqRel)
                && let Ok(proxy) = proxy.lock()
            {
                let _ = proxy.send_event(Message::Frame);
            }
        }
    }
    /// Open the window and return once it is closed.
    pub fn run<P: Program>(
        self,
        builder: egui::ViewportBuilder,
        create: impl FnOnce(&Created) -> Result<P, Failure>,
    ) -> Result<(), Failure> {
        let mut runner = Runner {
            proxy: self.events.create_proxy(),
            frame: self.frame,
            start: Some((builder, create)),
            open: None,
            next: None,
            overdue: None,
            result: Ok(()),
        };
        self.events.run_app(&mut runner)?;
        runner.result
    }
}

struct Runner<P, C> {
    proxy: EventLoopProxy<Message>,
    frame: Arc<AtomicBool>,
    start: Option<(egui::ViewportBuilder, C)>,
    open: Option<Open<P>>,
    /// When to draw next.
    next: Option<Instant>,
    /// When a picture that was asked for counts as missed.
    overdue: Option<Instant>,
    result: Result<(), Failure>,
}

/// Fields drop in this order: the layers go before their window.
struct Open<P> {
    program: P,
    layers: Option<Layers>,
    layers_tried: Instant,
    state: egui_winit::State,
    info: egui::ViewportInfo,
    requested: Vec<egui_winit::ActionRequested>,
    /// Input that the interface has not seen so far.
    input: egui::RawInput,
    /// Where the video is, in pixels.
    area: Option<Area>,
    /// Stands for the interface's picture on the screen, to draw only what differs from it.
    drawn: Option<u64>,
    /// Since when the engine has a frame to draw.
    frame: Option<Instant>,
    /// That frame waits for the display.
    frame_waits: bool,
    /// The last pass changed nothing on the screen.
    unchanged: bool,
    began: Instant,
    shown: bool,
    closing: bool,
    ctx: egui::Context,
    window: Arc<Window>,
}

/// Whether the interface shows nothing but one color around the video and its rounded corners.
fn only_video(primitives: &[egui::ClippedPrimitive], color: egui::Color32, radius: f32) -> bool {
    use egui::epaint::Primitive;
    // Edges are smoothed over about a point.
    const EDGE: f32 = 1.5;
    let Some((at, hole)) =
        primitives
            .iter()
            .enumerate()
            .find_map(|(at, clipped)| match clipped.primitive {
                Primitive::Clear(rect) => Some((at, rect)),
                _ => None,
            })
    else {
        return false;
    };
    let near = hole.expand(EDGE);
    let corners = [
        near.left_top(),
        near.right_top(),
        near.left_bottom(),
        near.right_bottom(),
    ]
    .map(|corner| {
        egui::Rect::from_center_size(corner, egui::Vec2::splat(2.0 * (radius + 2.0 * EDGE)))
    });
    primitives.iter().enumerate().all(|(index, clipped)| {
        let mesh = match &clipped.primitive {
            Primitive::Mesh(mesh) => mesh,
            Primitive::Clear(_) => return index == at,
            Primitive::Callback(_) => return false,
        };
        mesh.indices.as_chunks::<3>().0.iter().all(|triangle| {
            let points = triangle.map(|index| mesh.vertices[index as usize]);
            if points.iter().all(|point| point.color.a() == 0) {
                return true;
            }
            let same = points
                .iter()
                .all(|point| point.color == color || point.color.a() == 0);
            let area = egui::Rect::from_points(&points.map(|point| point.pos))
                .intersect(clipped.clip_rect);
            if !area.is_positive() {
                return true;
            }
            if index < at {
                // The video replaces what was painted before inside its area.
                same || near.contains_rect(area)
            } else {
                same && corners.iter().any(|corner| corner.contains_rect(area))
            }
        })
    })
}
/// Equal for the same picture of the same size.
fn fingerprint(primitives: &[egui::ClippedPrimitive], size: [u32; 2], scale: f32) -> u64 {
    use egui::epaint::Primitive;
    use std::hash::{DefaultHasher, Hash, Hasher};
    fn place(rect: egui::Rect, hash: &mut DefaultHasher) {
        for side in [rect.min.x, rect.min.y, rect.max.x, rect.max.y] {
            side.to_bits().hash(hash);
        }
    }
    let mut hash = DefaultHasher::new();
    (size, scale.to_bits()).hash(&mut hash);
    for clipped in primitives {
        place(clipped.clip_rect, &mut hash);
        match &clipped.primitive {
            Primitive::Mesh(mesh) => {
                (mesh.texture_id, &mesh.indices, mesh.vertices.len()).hash(&mut hash);
                for corner in &mesh.vertices {
                    let place = [corner.pos.x, corner.pos.y, corner.uv.x, corner.uv.y];
                    (place.map(f32::to_bits), corner.color).hash(&mut hash);
                }
            }
            Primitive::Clear(rect) => place(*rect, &mut hash),
            Primitive::Callback(_) => {}
        }
    }
    hash.finish()
}
/// The layers of a window. They send a message once the display can take a picture that waits.
fn layers(window: &Window, proxy: &EventLoopProxy<Message>) -> Result<Layers, Failure> {
    let proxy = Mutex::new(proxy.clone());
    let wake = move || {
        if let Ok(proxy) = proxy.lock() {
            let _ = proxy.send_event(Message::Ready);
        }
    };
    Ok(Layers::new(handle(window)?, Arc::new(wake))?)
}
/// Take the events that belong to a later pass out of `events`.
///
/// A touchpad sends press and release together. A slider moves only while the button is down, so it
/// would never notice such a tap. It also takes the pointer's last place in a pass for the one of
/// the click, so nothing follows a release in the same pass.
fn hold_later_events(events: &mut Vec<egui::Event>) -> Vec<egui::Event> {
    let mut pressed_here = false;
    for (at, event) in events.iter().enumerate() {
        if let egui::Event::PointerButton {
            button: egui::PointerButton::Primary,
            pressed,
            ..
        } = event
        {
            if !pressed {
                return events.split_off(if pressed_here { at } else { at + 1 });
            }
            pressed_here = true;
        }
    }
    Vec::new()
}
fn hidden(window: &Window) -> bool {
    window.is_visible() == Some(false) || window.is_minimized() == Some(true)
}
fn handle(window: &Window) -> Result<isize, Failure> {
    match window.window_handle()?.as_raw() {
        RawWindowHandle::Win32(handle) => Ok(handle.hwnd.get()),
        _ => Err(winit::raw_window_handle::HandleError::NotSupported.into()),
    }
}

impl<P: Program> Open<P> {
    fn create(
        events: &ActiveEventLoop,
        proxy: &EventLoopProxy<Message>,
        builder: egui::ViewportBuilder,
        create: impl FnOnce(&Created) -> Result<P, Failure>,
    ) -> Result<Self, Failure> {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        ctx.options_mut(|options| {
            options.max_passes = std::num::NonZeroUsize::MIN.saturating_add(1)
        });
        ctx.add_font_provider(Arc::new(
            egui_system_font_provider::SystemFontProvider::new(),
        ));
        let largest = events
            .available_monitors()
            .map(|monitor| monitor.size().to_logical::<f32>(monitor.scale_factor()))
            .fold(egui::Vec2::ZERO, |most, size| {
                most.max(egui::vec2(size.width, size.height))
            });
        let builder = match builder.inner_size {
            Some(size) if largest != egui::Vec2::ZERO => builder.with_inner_size(size.min(largest)),
            _ => builder,
        };
        let icon = |size: u32| Icon::from_resource(ICON, Some((size, size).into())).ok();
        let scale = events
            .primary_monitor()
            .map_or(1.0, |monitor| monitor.scale_factor());
        let pixels = |points: f64| (points * scale).round() as u32;
        // Hidden until the first picture. Windows keeps no picture of its own of this window; the
        // layers are all it shows.
        let attributes = egui_winit::create_winit_window_attributes(&ctx, builder.clone())
            .with_visible(false)
            .with_no_redirection_bitmap(true)
            .with_window_icon(icon(pixels(16.0)))
            .with_taskbar_icon(icon(pixels(32.0)));
        let window = Arc::new(events.create_window(attributes)?);
        egui_winit::apply_viewport_builder_to_window(&ctx, &window, &builder);
        let mut info = egui::ViewportInfo::default();
        egui_winit::update_viewport_info(&mut info, &ctx, &window, true);
        let mut state = egui_winit::State::new(
            ctx.clone(),
            egui::ViewportId::ROOT,
            &*window,
            Some(window.scale_factor() as f32),
            window.theme(),
            Some(TEXTURE_SIDE),
        );
        state.init_accesskit(events, &window, proxy.clone());
        let repaint = Mutex::new(proxy.clone());
        ctx.set_request_repaint_callback(move |request| {
            if let Ok(proxy) = repaint.lock() {
                let _ = proxy.send_event(Message::Repaint {
                    when: Instant::now() + request.delay,
                    pass: request.current_cumulative_pass_nr,
                });
            }
        });
        let layers = layers(&window, proxy)?;
        let program = create(&Created {
            ctx: ctx.clone(),
            handle: handle(&window)?,
        })?;
        Ok(Self {
            program,
            layers: Some(layers),
            layers_tried: Instant::now(),
            state,
            info,
            requested: Vec::new(),
            input: egui::RawInput::default(),
            area: None,
            drawn: None,
            frame: None,
            frame_waits: false,
            unchanged: false,
            began: Instant::now(),
            shown: false,
            closing: false,
            ctx,
            window,
        })
    }
    /// Run the program and draw what it shows. Only its logic runs while the window is hidden.
    fn pass(&mut self, events: &ActiveEventLoop) {
        egui_winit::update_viewport_info(&mut self.info, &self.ctx, &self.window, false);
        let visible = !self.shown
            || !hidden(&self.window)
            || self
                .requested
                .iter()
                .any(egui_winit::ActionRequested::wants_paint);
        let mut input = std::mem::take(&mut self.input);
        input.append(self.state.take_egui_input(&self.window));
        input.time = Some(self.began.elapsed().as_secs_f64());
        input.viewports = std::iter::once((egui::ViewportId::ROOT, self.info.clone())).collect();
        self.program.raw_input_hook(&mut input);
        self.closing |= input.viewport().close_requested();
        self.info.events.clear();
        if !visible {
            let output = self.ctx.run_logic(&input, |ctx| self.program.logic(ctx));
            self.input = input;
            self.state.handle_platform_output_with_event_loop(
                &self.window,
                events,
                output.platform_output,
            );
            for (_, commands) in output.viewport_commands {
                self.carry_out(commands);
            }
            if let (Some(layers), Some((surface, _))) = (&mut self.layers, self.program.video())
                && !surface.ready()
            {
                // A file can open while the window is hidden.
                surface.show(layers, None);
            }
            return;
        }
        let later = hold_later_events(&mut input.events);
        if !later.is_empty() {
            self.input.events = later;
            self.ctx.request_repaint();
        }
        let output = self.ctx.run_ui(input, |root| {
            self.program.logic(root.ctx());
            self.program.ui(root);
        });
        self.state.handle_platform_output_with_event_loop(
            &self.window,
            events,
            output.platform_output,
        );
        let scale = output.pixels_per_point;
        let primitives = self.ctx.tessellate(output.shapes, scale);
        self.area = self
            .program
            .video()
            .and_then(|(_, rect)| Area::from_points(rect?, scale));
        self.draw(&primitives, &output.textures_delta, scale);
        for output in output.viewport_output.into_values() {
            self.carry_out(output.commands);
        }
        if !std::mem::replace(&mut self.shown, true) {
            self.window.set_visible(true);
        }
    }
    fn draw(
        &mut self,
        primitives: &[egui::ClippedPrimitive],
        textures: &egui::TexturesDelta,
        scale: f32,
    ) {
        let size = self.window.inner_size();
        let size = [size.width, size.height];
        let Some(layers) = &mut self.layers else {
            return;
        };
        let video = self.program.video().map(|(surface, _)| surface);
        let mut drawn = layers.update_textures(textures);
        let picture = fingerprint(primitives, size, scale);
        self.unchanged =
            textures.set.is_empty() && self.drawn == Some(picture) && self.requested.is_empty();
        if size[0] > 0 && size[1] > 0 {
            if let Some(surface) = video {
                // A frame that waited may be drawn here. Its message finds nothing new then.
                self.frame_waits = surface.show(layers, self.area);
            }
            if !self.unchanged {
                let plain = self
                    .program
                    .surroundings()
                    .filter(|(color, radius)| only_video(primitives, *color, *radius));
                drawn = drawn.and_then(|()| match plain {
                    Some((color, radius)) => layers.show_only_video(size, color, radius * scale),
                    None => layers.paint(size, scale, primitives),
                });
            }
            drawn = drawn.and_then(|()| layers.commit());
            self.drawn = drawn.is_ok().then_some(picture);
        }
        if let Err(error) = drawn {
            tracing::warn!(code = error.code().0, "window_paint_failed");
        }
        for action in std::mem::take(&mut self.requested) {
            use egui_winit::ActionRequested as Asked;
            let events = &mut self.state.egui_input_mut().events;
            match action {
                Asked::Screenshot(_) if size.contains(&0) => {}
                Asked::Screenshot(callback) => {
                    let video = self.area.zip(video.map(|surface| &**surface));
                    if let Ok(picture) = layers.screenshot(size, scale, primitives, video) {
                        callback.complete(Arc::new(egui::ColorImage::from_rgba_unmultiplied(
                            size.map(|side| side as usize),
                            &picture.rgba,
                        )));
                    }
                }
                Asked::PaintWhileHidden => {}
                Asked::Cut => events.push(egui::Event::Cut),
                Asked::Copy => events.push(egui::Event::Copy),
                Asked::Paste => {
                    if let Some(text) = self.state.clipboard_text() {
                        let text = text.replace("\r\n", "\n");
                        if !text.is_empty() {
                            let events = &mut self.state.egui_input_mut().events;
                            events.push(egui::Event::Paste(text));
                        }
                    }
                }
            }
        }
        layers.free_textures(textures);
        self.check_graphics();
    }
    /// A video frame is due. The interface stays as it is.
    fn frame(&mut self) {
        let Some((surface, _)) = self.program.video() else {
            return;
        };
        let area = self.area.filter(|_| !hidden(&self.window));
        if let Some(layers) = &mut self.layers {
            self.frame_waits = surface.show(layers, area);
            if let Err(error) = layers.commit() {
                tracing::warn!(code = error.code().0, "window_paint_failed");
            }
        }
        self.check_graphics();
    }
    /// Start again on the graphics chip after its driver restarted.
    fn check_graphics(&mut self) {
        if self.layers.as_ref().is_some_and(Layers::gone) {
            tracing::warn!("graphics_lost");
            if let Some((surface, _)) = self.program.video() {
                surface.interrupt();
            }
            self.layers = None;
            self.drawn = None;
            self.layers_tried = Instant::now();
            self.ctx.request_repaint_after(GRAPHICS_RETRY);
        }
    }
    /// Whether the interface can be drawn without waiting for the display.
    fn may_draw(&mut self) -> bool {
        self.layers.as_mut().is_none_or(Layers::interface_ready)
    }
    fn restore_graphics(&mut self, proxy: &EventLoopProxy<Message>) {
        if self.layers.is_some() || self.layers_tried.elapsed() < GRAPHICS_RETRY {
            return;
        }
        self.layers_tried = Instant::now();
        match layers(&self.window, proxy) {
            Ok(mut layers) => {
                // The glyphs drawn so far. New ones follow with each picture.
                let glyphs = egui::ImageData::from(self.ctx.fonts(|fonts| fonts.image()));
                let mut textures = egui::TexturesDelta::default();
                textures.push(
                    egui::TextureId::default(),
                    egui::epaint::ImageDelta::full(glyphs, egui::TextureOptions::LINEAR),
                );
                let _ = layers.update_textures(&textures);
                textures.clear();
                self.layers = Some(layers);
                self.program.graphics_lost();
                self.ctx.request_repaint();
            }
            Err(_) => self.ctx.request_repaint_after(GRAPHICS_RETRY),
        }
    }
    fn carry_out(&mut self, commands: Vec<egui::ViewportCommand>) {
        if commands.contains(&egui::ViewportCommand::CancelClose) {
            self.closing = false;
        }
        egui_winit::process_viewport_commands(
            &self.ctx,
            &mut self.info,
            commands,
            &self.window,
            &mut self.requested,
        );
        if !self.info.events.is_empty() || !self.requested.is_empty() {
            // Such as the wish to close, which the next pass reports to the program.
            self.ctx.request_repaint();
        }
    }
}

impl<P: Program, C: FnOnce(&Created) -> Result<P, Failure>> Runner<P, C> {
    fn pass(&mut self, events: &ActiveEventLoop) {
        self.overdue = None;
        if let Some(open) = &mut self.open {
            open.restore_graphics(&self.proxy);
            open.pass(events);
        }
        self.close_if_asked(events);
    }
    fn close_if_asked(&mut self, events: &ActiveEventLoop) {
        if self.open.as_ref().is_some_and(|open| open.closing)
            && let Some(mut open) = self.open.take()
        {
            open.program.on_exit();
            if let Some((surface, _)) = open.program.video() {
                surface.close();
            }
            // The program's own end can take a moment. Do not show a window that no longer answers.
            open.window.set_visible(false);
            drop(open);
            events.exit();
        }
    }
    fn draw_at(&mut self, when: Instant) {
        self.next = Some(self.next.map_or(when, |next| next.min(when)));
    }
    /// Ask Windows for the pictures that are due, and say when to wake up again.
    fn schedule(&mut self, events: &ActiveEventLoop) {
        let now = Instant::now();
        if let Some(open) = &mut self.open
            && let Some(since) = open.frame
            && (since + INPUT_FIRST <= now || !input_waits())
        {
            open.frame = None;
            open.frame();
        }
        // The display still shows the last picture. Its message comes when it can take another.
        let mut waits = false;
        if self.next.is_some_and(|next| next <= now)
            && let Some(open) = &mut self.open
        {
            if !open.requested.is_empty() {
                // Such as a picture of the window, which has to show this moment.
                self.next = None;
                self.pass(events);
            } else if hidden(&open.window) {
                self.next = None;
                self.pass(events);
                if let Some(next) = &mut self.next {
                    *next = (*next).max(now + HIDDEN_INTERVAL);
                }
            } else if open.may_draw() {
                self.next = None;
                open.window.request_redraw();
                self.overdue.get_or_insert(now + MISSED_PICTURE);
            } else {
                waits = true;
            }
        }
        if self.overdue.is_some_and(|overdue| overdue <= now) {
            self.pass(events);
        }
        let frame = self.open.as_ref().and_then(|open| open.frame);
        let next = self.next.filter(|_| !waits);
        let next = next
            .into_iter()
            .chain(self.overdue)
            .chain(frame.map(|since| since + INPUT_FIRST))
            .min();
        events.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

impl<P: Program, C: FnOnce(&Created) -> Result<P, Failure>> ApplicationHandler<Message>
    for Runner<P, C>
{
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if let Some((builder, create)) = self.start.take() {
            match Open::create(events, &self.proxy, builder, create) {
                Ok(open) => {
                    self.open = Some(open);
                    // A hidden window is asked for no picture, so draw the first one directly.
                    self.pass(events);
                }
                Err(error) => {
                    self.result = Err(error);
                    events.exit();
                }
            }
        }
        self.schedule(events);
    }
    fn new_events(&mut self, events: &ActiveEventLoop, _: StartCause) {
        self.schedule(events);
    }
    fn user_event(&mut self, events: &ActiveEventLoop, message: Message) {
        match message {
            Message::Frame => {
                self.frame.store(false, Ordering::Release);
                if let Some(open) = &mut self.open {
                    open.frame.get_or_insert_with(Instant::now);
                }
            }
            Message::Ready => {
                if let Some(open) = &mut self.open
                    && std::mem::take(&mut open.frame_waits)
                {
                    open.frame.get_or_insert_with(Instant::now);
                }
            }
            Message::Repaint { when, pass } => {
                if let Some(open) = &self.open {
                    // An older request was answered by a picture since then.
                    let current = open.ctx.cumulative_pass_nr();
                    if current == pass || current == pass + 1 {
                        let earliest = if hidden(&open.window) {
                            HIDDEN_INTERVAL
                        } else if open.unchanged {
                            UNCHANGED_PAUSE
                        } else {
                            Duration::ZERO
                        };
                        let when = when.max(Instant::now() + earliest);
                        self.draw_at(when);
                    }
                }
            }
            Message::Access(event) => {
                use egui_winit::accesskit_winit::WindowEvent as Access;
                if let Some(open) = &mut self.open {
                    match event.window_event {
                        Access::InitialTreeRequested => {
                            open.ctx.enable_accesskit();
                            self.draw_at(Instant::now());
                        }
                        Access::ActionRequested(request) => {
                            open.state.on_accesskit_action_request(request);
                            self.draw_at(Instant::now());
                        }
                        Access::AccessibilityDeactivated => open.ctx.disable_accesskit(),
                    }
                }
            }
        }
        self.schedule(events);
    }
    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if matches!(event, WindowEvent::RedrawRequested) {
            run_due_timers();
            if self.open.as_mut().is_none_or(Open::may_draw) {
                self.pass(events);
            } else {
                self.draw_at(Instant::now());
            }
            self.schedule(events);
            return;
        }
        if let Some(open) = &mut self.open {
            let mut at_once = false;
            match &event {
                WindowEvent::Resized(_) => {
                    // The event can be older than the window's size, and minimizing reports none.
                    let size = open.window.inner_size();
                    at_once = size.width > 0 && size.height > 0;
                }
                WindowEvent::Occluded(occluded) => open.info.occluded = Some(*occluded),
                WindowEvent::CloseRequested => {
                    open.info.events.push(egui::ViewportEvent::Close);
                    open.ctx.request_repaint();
                }
                _ => {}
            }
            let response = open.state.on_window_event(&open.window, &event);
            if at_once && response.repaint {
                // Windows shows the window at its new size right after this event.
                self.pass(events);
            } else if response.repaint {
                self.draw_at(Instant::now());
            }
        }
        self.schedule(events);
    }
    fn device_event(&mut self, events: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = event
            && let Some(open) = &mut self.open
            && open.state.on_mouse_motion(delta)
        {
            self.draw_at(Instant::now());
        }
        self.schedule(events);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, Rect, Shape, pos2, vec2};

    const AROUND: Color32 = Color32::from_rgb(15, 17, 21);

    /// The player's own picture without controls, followed by `more`.
    fn shows_only_video(more: impl Fn(&egui::Painter, Rect)) -> bool {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 500.0))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |root| {
            let window = root.max_rect();
            let stage = window.shrink(10.0);
            let painter = root.painter();
            painter.rect_filled(window, 0.0, AROUND);
            painter.rect_filled(stage, 18.0, Color32::BLACK);
            painter.add(Shape::Clear(stage));
            crate::ui::cover_corners(painter, stage, 18.0, AROUND);
            more(painter, stage);
        });
        output.textures_delta.clear();
        let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
        only_video(&primitives, AROUND, 18.0)
    }

    #[test]
    fn the_interface_is_let_go_only_when_it_shows_nothing() {
        assert!(shows_only_video(|_, _| {}));
        let spot = Rect::from_center_size(pos2(400.0, 250.0), vec2(4.0, 4.0));
        assert!(!shows_only_video(|painter, _| {
            painter.rect_filled(spot, 0.0, Color32::WHITE);
        }));
        // Around the video, as the queue would be, and over everything, as a dimmed window.
        assert!(!shows_only_video(|painter, _| {
            painter.rect_filled(spot.translate(vec2(-397.0, 0.0)), 0.0, Color32::WHITE);
        }));
        assert!(!shows_only_video(|painter, stage| {
            painter.rect_filled(stage.expand(10.0), 0.0, Color32::from_black_alpha(90));
        }));
        // In the color around the video, but inside it.
        assert!(!shows_only_video(|painter, _| {
            painter.rect_filled(spot, 0.0, AROUND);
        }));
        assert!(shows_only_video(|painter, _| {
            painter.rect_filled(spot, 0.0, Color32::TRANSPARENT);
        }));
    }

    /// One slider from 0 to 100 in a window; returns its value after each round of events.
    fn slide(rounds: &[&[egui::Event]]) -> Vec<f64> {
        let ctx = egui::Context::default();
        let mut value = 0.0;
        let mut held = Vec::new();
        let mut frame = |events: &[egui::Event]| {
            held.extend_from_slice(events);
            let later = hold_later_events(&mut held);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::Vec2::splat(400.0),
                )),
                events: std::mem::replace(&mut held, later),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                ui.spacing_mut().slider_width = 200.0;
                let area =
                    egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(220.0, 40.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
                    crate::ui::slim_slider(ui, &mut value, 100.0, true);
                });
            });
            output.textures_delta.clear();
            value
        };
        frame(&[]);
        let shown: Vec<f64> = rounds.iter().map(|events| frame(events)).collect();
        // What was held back follows by itself.
        shown.into_iter().chain([frame(&[]), frame(&[])]).collect()
    }
    fn button(x: f32, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos: pos2(x, 12.0),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }
    #[test]
    fn a_slider_follows_taps_however_fast_they_are() {
        let there = egui::Event::PointerMoved(pos2(100.0, 12.0));
        let away = egui::Event::PointerMoved(pos2(180.0, 12.0));
        let (down, up) = (button(100.0, true), button(100.0, false));
        let one = std::slice::from_ref;
        let slow = slide(&[one(&there), one(&down), one(&up)]);
        let expected = slow[1];
        assert!((40.0..60.0).contains(&expected), "{slow:?}");
        assert_eq!(slow.last(), Some(&expected));
        // Touchpads send both at once, also when the pointer has only just arrived or moves on.
        for tap in [
            slide(&[one(&there), &[down.clone(), up.clone()]]),
            slide(&[&[there.clone(), down.clone(), up.clone()]]),
            slide(&[one(&there), &[down.clone(), up.clone(), away.clone()]]),
        ] {
            assert_eq!(tap.last(), Some(&expected), "{tap:?}");
        }
    }
    #[test]
    fn press_and_release_get_a_pass_of_their_own() {
        let (down, up) = (button(1.0, true), button(1.0, false));
        let split = |events: &[egui::Event]| {
            let mut now = events.to_vec();
            let later = hold_later_events(&mut now);
            (now.len(), later.len())
        };
        assert_eq!(split(&[]), (0, 0));
        assert_eq!(split(std::slice::from_ref(&up)), (1, 0));
        assert_eq!(split(&[up.clone(), down.clone()]), (1, 1));
        let taps = [down.clone(), up.clone(), down, up];
        assert_eq!(split(&taps), (1, 3));
        assert_eq!(split(&taps[1..]), (1, 2));
    }
}
