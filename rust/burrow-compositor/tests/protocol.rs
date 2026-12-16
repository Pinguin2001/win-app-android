//! Protocol conformance tests (SPEC §10.1): a pure-Rust Wayland client against the compositor,
//! which runs on its own thread with a recording presenter.

use std::collections::HashMap;
use std::fs::File;
use std::os::fd::AsFd;
use std::os::unix::fs::FileExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use burrow_compositor::{
    BufferCoords, Compositor, Config, Cursor, Layer, Physical, Presenter, Rectangle, ShmContent,
    Size,
};
use wayland_client::globals::{GlobalList, GlobalListContents, registry_queue_init};
use wayland_client::protocol::{
    wl_buffer, wl_callback, wl_compositor, wl_keyboard, wl_pointer, wl_registry, wl_seat, wl_shm,
    wl_shm_pool, wl_subcompositor, wl_subsurface, wl_surface,
};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1, wp_fractional_scale_v1,
};
use wayland_protocols::wp::presentation_time::client::{wp_presentation, wp_presentation_feedback};
use wayland_protocols::wp::single_pixel_buffer::v1::client::wp_single_pixel_buffer_manager_v1;
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

// ---------------------------------------------------------------- server side

/// What the presenter saw in one `layer` call.
#[derive(Clone, Debug)]
struct Seen {
    layer: Layer,
    damage: Option<Vec<Rectangle<i32, BufferCoords>>>,
    first_pixel: Option<[u8; 4]>,
}

#[derive(Default)]
struct Recorder {
    frames: Vec<Vec<Seen>>,
    current: Vec<Seen>,
    /// Decline every content update (a presenter with no free buffer).
    decline: bool,
    declined: u32,
}

impl Presenter for Recorder {
    fn begin(&mut self, _output: Size<i32, Physical>) {
        self.current.clear();
    }
    fn layer(&mut self, layer: &Layer, content: Option<ShmContent<'_>>) -> bool {
        if self.decline && content.is_some() {
            self.declined += 1;
            return false;
        }
        self.current.push(Seen {
            layer: *layer,
            damage: content.as_ref().map(|c| c.damage.to_vec()),
            first_pixel: content.as_ref().map(|c| c.data[..4].try_into().unwrap()),
        });
        true
    }
    fn end(&mut self) -> bool {
        self.frames.push(std::mem::take(&mut self.current));
        true
    }
}

type Job = Box<dyn FnOnce(&mut Compositor, &mut Recorder) + Send>;

/// The compositor on its own thread; jobs run between dispatches.
struct Server {
    jobs: mpsc::Sender<Option<Job>>,
    thread: Option<thread::JoinHandle<()>>,
    socket: PathBuf,
}

static NEXT: AtomicU32 = AtomicU32::new(0);

impl Server {
    fn start(size: (i32, i32), scale: f64) -> Self {
        let socket = std::env::temp_dir().join(format!(
            "burrow-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let mut config = Config::new(&socket, size);
        config.scale = scale;
        let (tx, rx) = mpsc::channel::<Option<Job>>();
        let (ready_tx, ready_rx) = mpsc::channel();
        let thread = thread::spawn(move || {
            let mut comp = Compositor::new(&config).expect("compositor");
            let mut rec = Recorder::default();
            ready_tx.send(()).unwrap();
            loop {
                comp.dispatch().expect("dispatch");
                match rx.try_recv() {
                    Ok(Some(job)) => job(&mut comp, &mut rec),
                    Ok(None) | Err(mpsc::TryRecvError::Disconnected) => break,
                    Err(mpsc::TryRecvError::Empty) => thread::sleep(Duration::from_millis(1)),
                }
            }
        });
        ready_rx.recv().unwrap();
        Self {
            jobs: tx,
            thread: Some(thread),
            socket,
        }
    }

    /// Runs `f` on the compositor thread and returns its result.
    fn run<R: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Compositor, &mut Recorder) -> R + Send + 'static,
    ) -> R {
        let (tx, rx) = mpsc::channel();
        self.jobs
            .send(Some(Box::new(move |c, r| tx.send(f(c, r)).unwrap())))
            .unwrap();
        rx.recv().unwrap()
    }

    /// One vsync: render, then frame callbacks. Returns the layers the presenter saw.
    fn vsync(&self) -> Vec<Seen> {
        self.run(|c, r| {
            let rendered = c.render(r);
            if let Some(frame) = c.frame_done(None) {
                c.presented(frame, c.now(), false);
            }
            if rendered {
                r.frames.last().cloned().unwrap_or_default()
            } else {
                Vec::new()
            }
        })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.jobs.send(None);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

// ---------------------------------------------------------------- client side

#[derive(Default)]
struct App {
    configures: Vec<(i32, i32, Vec<xdg_toplevel::State>)>,
    xdg_serial: Option<u32>,
    preferred_scale: Option<u32>,
    frame_done: u32,
    released: u32,
    pointer_enter: Option<(f64, f64)>,
    pointer_serial: Option<u32>,
    /// The surface the pointer is on (enter/leave), and each button with the surface it went to.
    pointer_surface: Option<wl_surface::WlSurface>,
    buttons: Vec<(Option<wl_surface::WlSurface>, u32)>,
    /// `wl_pointer.motion` positions since the last enter.
    motions: Vec<(f64, f64)>,
    keys: Vec<(u32, bool)>,
    keymap_size: u32,
    keymaps: u32,
    seat_caps: Option<wl_seat::Capability>,
    /// `wp_presentation_feedback.presented`: time in ns and flags.
    presented: Vec<(u64, u32)>,
    discarded: u32,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for App {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(App: ignore wl_compositor::WlCompositor);
delegate_noop!(App: ignore wl_subcompositor::WlSubcompositor);
delegate_noop!(App: ignore wl_subsurface::WlSubsurface);
delegate_noop!(App: ignore wl_surface::WlSurface);
delegate_noop!(App: ignore wl_shm::WlShm);
delegate_noop!(App: ignore wl_shm_pool::WlShmPool);
delegate_noop!(App: ignore wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1);
delegate_noop!(App: ignore wp_presentation::WpPresentation);
delegate_noop!(App: ignore wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1);

impl Dispatch<wp_presentation_feedback::WpPresentationFeedback, ()> for App {
    fn event(
        app: &mut Self,
        _: &wp_presentation_feedback::WpPresentationFeedback,
        event: wp_presentation_feedback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wp_presentation_feedback::Event::Presented {
                tv_sec_hi,
                tv_sec_lo,
                tv_nsec,
                flags,
                ..
            } => {
                let secs = ((tv_sec_hi as u64) << 32) | tv_sec_lo as u64;
                let flags = match flags {
                    WEnum::Value(f) => f.bits(),
                    WEnum::Unknown(b) => b,
                };
                app.presented
                    .push((secs * 1_000_000_000 + tv_nsec as u64, flags));
            }
            wp_presentation_feedback::Event::Discarded => app.discarded += 1,
            _ => {}
        }
    }
}

impl Dispatch<wl_buffer::WlBuffer, ()> for App {
    fn event(
        app: &mut Self,
        _: &wl_buffer::WlBuffer,
        event: wl_buffer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event {
            app.released += 1;
        }
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for App {
    fn event(
        _: &mut Self,
        wm: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            wm.pong(serial);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for App {
    fn event(
        app: &mut Self,
        _: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            app.xdg_serial = Some(serial);
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for App {
    fn event(
        app: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_toplevel::Event::Configure {
            width,
            height,
            states,
        } = event
        {
            let states = states
                .chunks_exact(4)
                .filter_map(|b| {
                    xdg_toplevel::State::try_from(u32::from_ne_bytes(b.try_into().unwrap())).ok()
                })
                .collect();
            app.configures.push((width, height, states));
        }
    }
}

impl Dispatch<wp_fractional_scale_v1::WpFractionalScaleV1, ()> for App {
    fn event(
        app: &mut Self,
        _: &wp_fractional_scale_v1::WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            app.preferred_scale = Some(scale);
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for App {
    fn event(
        app: &mut Self,
        _: &wl_callback::WlCallback,
        event: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_callback::Event::Done { .. } = event {
            app.frame_done += 1;
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for App {
    fn event(
        app: &mut Self,
        _: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(c),
        } = event
        {
            app.seat_caps = Some(c);
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for App {
    fn event(
        app: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter {
                serial,
                surface,
                surface_x,
                surface_y,
            } => {
                app.pointer_enter = Some((surface_x, surface_y));
                app.pointer_serial = Some(serial);
                app.pointer_surface = Some(surface);
                app.motions.clear();
            }
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => app.motions.push((surface_x, surface_y)),
            wl_pointer::Event::Leave { .. } => app.pointer_surface = None,
            wl_pointer::Event::Button {
                button,
                state: WEnum::Value(wl_pointer::ButtonState::Pressed),
                ..
            } => app.buttons.push((app.pointer_surface.clone(), button)),
            _ => {}
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for App {
    fn event(
        app: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Keymap { size, .. } => {
                app.keymap_size = size;
                app.keymaps += 1;
            }
            wl_keyboard::Event::Key { key, state, .. } => app
                .keys
                .push((key, state == WEnum::Value(wl_keyboard::KeyState::Pressed))),
            _ => {}
        }
    }
}

struct Client {
    conn: Connection,
    queue: EventQueue<App>,
    qh: QueueHandle<App>,
    globals: GlobalList,
    app: App,
}

impl Client {
    fn connect(server: &Server) -> Self {
        let stream = UnixStream::connect(&server.socket).expect("connect");
        let conn = Connection::from_socket(stream).unwrap();
        let (globals, queue) = registry_queue_init::<App>(&conn).unwrap();
        let qh = queue.handle();
        Self {
            conn,
            queue,
            qh,
            globals,
            app: App::default(),
        }
    }

    fn roundtrip(&mut self) {
        self.queue.roundtrip(&mut self.app).unwrap();
    }

    /// Waits up to 2 s for `cond`.
    fn wait(&mut self, mut cond: impl FnMut(&App) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while !cond(&self.app) {
            assert!(Instant::now() < deadline, "timed out");
            self.roundtrip();
        }
    }

    fn bind<I: wayland_client::Proxy + 'static>(&self, max: u32) -> I
    where
        App: Dispatch<I, ()>,
    {
        self.globals
            .bind::<I, App, ()>(&self.qh, 1..=max, ())
            .unwrap()
    }
}

/// A `width × height` XRGB buffer filled with one colour (B, G, R, X bytes).
fn shm_buffer(client: &Client, width: i32, height: i32, bgrx: [u8; 4]) -> wl_buffer::WlBuffer {
    let shm: wl_shm::WlShm = client.bind(1);
    let path = std::env::temp_dir().join(format!(
        "burrow-test-pool-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let file = File::options()
        .create(true)
        .truncate(true)
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    std::fs::remove_file(&path).unwrap();
    let size = (width * height * 4) as usize;
    let pixels: Vec<u8> = bgrx.iter().copied().cycle().take(size).collect();
    file.write_all_at(&pixels, 0).unwrap();
    let pool = shm.create_pool(file.as_fd(), size as i32, &client.qh, ());
    let buffer = pool.create_buffer(
        0,
        width,
        height,
        width * 4,
        wl_shm::Format::Xrgb8888,
        &client.qh,
        (),
    );
    pool.destroy();
    buffer
}

/// A fullscreen xdg toplevel, configured and acked (not yet mapped).
fn toplevel(client: &mut Client) -> (wl_surface::WlSurface, xdg_surface::XdgSurface) {
    let compositor: wl_compositor::WlCompositor = client.bind(6);
    let wm: xdg_wm_base::XdgWmBase = client.bind(6);
    let surface = compositor.create_surface(&client.qh, ());
    let xdg = wm.get_xdg_surface(&surface, &client.qh, ());
    let _toplevel = xdg.get_toplevel(&client.qh, ());
    surface.commit();
    client.wait(|a| a.xdg_serial.is_some());
    xdg.ack_configure(client.app.xdg_serial.take().unwrap());
    (surface, xdg)
}

// ---------------------------------------------------------------- tests

#[test]
fn advertises_appendix_a_globals() {
    let server = Server::start((1280, 800), 1.0);
    let client = Client::connect(&server);
    let globals: HashMap<String, u32> = client
        .globals
        .contents()
        .clone_list()
        .into_iter()
        .map(|g| (g.interface, g.version))
        .collect();
    // SPEC Appendix A, M2 subset (input extensions and dmabuf come with later steps).
    let expected = [
        ("wl_compositor", 6),
        ("wl_subcompositor", 1),
        ("wl_shm", 2),
        ("wl_output", 4),
        ("zxdg_output_manager_v1", 3),
        ("xdg_wm_base", 6),
        ("wl_seat", 9),
        ("wl_data_device_manager", 3),
        ("wp_viewporter", 1),
        ("wp_fractional_scale_manager_v1", 1),
        ("wp_presentation", 1),
        // Required by KWin's nested backend (M3).
        ("wp_single_pixel_buffer_manager_v1", 1),
        ("zwp_pointer_constraints_v1", 1),
        ("zwp_relative_pointer_manager_v1", 1),
    ];
    for (name, min) in expected {
        let v = globals.get(name).copied();
        assert!(
            v.is_some_and(|v| v >= min),
            "{name}: got {v:?}, want >= {min}"
        );
    }
    // Exactly one output (§6.6 window model).
    let outputs = client
        .globals
        .contents()
        .clone_list()
        .iter()
        .filter(|g| g.interface == "wl_output")
        .count();
    assert_eq!(outputs, 1);
    // No dmabuf in Tier S (§6.6 Buffers).
    assert!(!globals.contains_key("zwp_linux_dmabuf_v1"));
}

#[test]
fn toplevel_is_fullscreen_in_logical_units() {
    // 2560×1600 at 1.5 → 1706×1066 logical (truncated so logical × scale fits).
    let server = Server::start((2560, 1600), 1.5);
    let mut client = Client::connect(&server);
    let compositor: wl_compositor::WlCompositor = client.bind(6);
    let fsm: wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1 = client.bind(1);
    let wm: xdg_wm_base::XdgWmBase = client.bind(6);
    let surface = compositor.create_surface(&client.qh, ());
    let _fs = fsm.get_fractional_scale(&surface, &client.qh, ());
    let xdg = wm.get_xdg_surface(&surface, &client.qh, ());
    let _toplevel = xdg.get_toplevel(&client.qh, ());
    surface.commit();
    client.wait(|a| !a.configures.is_empty() && a.preferred_scale.is_some());
    let (w, h, states) = &client.app.configures[0];
    assert_eq!((*w, *h), (1706, 1066));
    assert!(states.contains(&xdg_toplevel::State::Fullscreen));
    assert!(states.contains(&xdg_toplevel::State::Activated));
    // wp_fractional_scale_v1 uses 1/120 units: 1.5 → 180.
    assert_eq!(client.app.preferred_scale, Some(180));
}

#[test]
fn resize_sends_a_new_configure() {
    let server = Server::start((1280, 800), 1.0);
    let mut client = Client::connect(&server);
    let (_surface, _xdg) = toplevel(&mut client);
    server.run(|c, _| c.set_output((800, 1280), 2.0, 60_000));
    client.wait(|a| a.configures.len() >= 2);
    let (w, h, _) = client.app.configures.last().unwrap();
    assert_eq!((*w, *h), (400, 640));
}

#[test]
fn shm_commit_reaches_presenter_with_damage_only() {
    let server = Server::start((1280, 800), 1.0);
    let mut client = Client::connect(&server);
    let (surface, _xdg) = toplevel(&mut client);

    // First commit: the presenter gets the whole buffer.
    let red = shm_buffer(&client, 64, 32, [0, 0, 255, 0]);
    surface.attach(Some(&red), 0, 0);
    surface.damage_buffer(0, 0, 64, 32);
    surface.frame(&client.qh, ());
    surface.commit();
    client.roundtrip();
    let seen = server.vsync();
    assert_eq!(seen.len(), 1);
    let first = &seen[0];
    assert_eq!(
        first.layer.dst,
        Rectangle::new((0, 0).into(), (64, 32).into())
    );
    assert_eq!(first.layer.buffer_size, (64, 32).into());
    assert!(first.layer.opaque, "XRGB is opaque");
    assert_eq!(
        first.damage.as_deref(),
        Some(&[Rectangle::new((0, 0).into(), (64, 32).into())][..])
    );
    assert_eq!(first.first_pixel, Some([0, 0, 255, 0]));
    client.wait(|a| a.frame_done == 1);

    // Second commit with a small damage rect: only that rect is passed on, and the first
    // buffer is released.
    let blue = shm_buffer(&client, 64, 32, [255, 0, 0, 0]);
    surface.attach(Some(&blue), 0, 0);
    surface.damage_buffer(10, 4, 5, 6);
    surface.frame(&client.qh, ());
    surface.commit();
    client.roundtrip();
    let seen = server.vsync();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].layer.id, first.layer.id, "same surface, same layer");
    assert_eq!(
        seen[0].damage.as_deref(),
        Some(&[Rectangle::new((10, 4).into(), (5, 6).into())][..])
    );
    client.wait(|a| a.frame_done == 2 && a.released == 1);

    // Nothing changed: no frame.
    assert!(server.vsync().is_empty());
}

#[test]
fn declined_content_comes_again_next_frame() {
    let server = Server::start((1280, 800), 1.0);
    let mut client = Client::connect(&server);
    let (surface, _xdg) = toplevel(&mut client);
    let buffer = shm_buffer(&client, 64, 32, [1, 2, 3, 0]);
    surface.attach(Some(&buffer), 0, 0);
    surface.damage_buffer(0, 0, 64, 32);
    surface.commit();
    client.roundtrip();
    server.run(|_, r| r.decline = true);
    assert!(
        server.vsync().is_empty(),
        "the declined layer is not in the frame"
    );
    // The compositor asks for another frame and passes the same damage again.
    assert!(server.run(|c, r| {
        r.decline = false;
        c.needs_frame() && r.declined == 1
    }));
    let seen = server.vsync();
    assert_eq!(
        seen[0].damage.as_deref(),
        Some(&[Rectangle::new((0, 0).into(), (64, 32).into())][..])
    );
}

#[test]
fn subsurfaces_are_separate_layers_in_stacking_order() {
    let server = Server::start((1280, 800), 1.0);
    let mut client = Client::connect(&server);
    let (parent, _xdg) = toplevel(&mut client);
    let compositor: wl_compositor::WlCompositor = client.bind(6);
    let subcompositor: wl_subcompositor::WlSubcompositor = client.bind(1);

    let child = compositor.create_surface(&client.qh, ());
    let sub = subcompositor.get_subsurface(&child, &parent, &client.qh, ());
    sub.set_position(100, 50);
    sub.set_desync();
    let small = shm_buffer(&client, 20, 10, [0, 255, 0, 0]);
    child.attach(Some(&small), 0, 0);
    child.damage_buffer(0, 0, 20, 10);
    child.commit();

    let big = shm_buffer(&client, 200, 100, [0, 0, 255, 0]);
    parent.attach(Some(&big), 0, 0);
    parent.damage_buffer(0, 0, 200, 100);
    parent.commit(); // also applies the subsurface position
    client.roundtrip();

    let seen = server.vsync();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(seen[0].layer.dst.size, (200, 100).into(), "parent below");
    assert_eq!(
        seen[1].layer.dst,
        Rectangle::new((100, 50).into(), (20, 10).into())
    );
    assert_ne!(seen[0].layer.id, seen[1].layer.id);

    // place_below moves the child under its parent.
    sub.place_below(&parent);
    parent.commit();
    client.roundtrip();
    let seen = server.vsync();
    assert_eq!(seen[0].layer.dst.size, (20, 10).into());
    assert_eq!(seen[1].layer.dst.size, (200, 100).into());
}

#[test]
fn fractional_scale_presents_buffer_one_to_one() {
    // A client at 1.5 renders 300×150 physical pixels and sets a 200×100 viewport; the layer
    // must cover exactly the buffer, without resampling.
    let server = Server::start((1280, 800), 1.5);
    let mut client = Client::connect(&server);
    let (surface, _xdg) = toplevel(&mut client);
    let viewporter: wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter =
        client.bind(1);
    let viewport = viewporter.get_viewport(&surface, &client.qh, ());
    viewport.set_destination(200, 100);
    let buffer = shm_buffer(&client, 300, 150, [9, 9, 9, 0]);
    surface.attach(Some(&buffer), 0, 0);
    surface.damage_buffer(0, 0, 300, 150);
    surface.commit();
    client.roundtrip();
    let seen = server.vsync();
    assert_eq!(
        seen[0].layer.dst,
        Rectangle::new((0, 0).into(), (300, 150).into())
    );
    assert_eq!(seen[0].layer.src.size, (300.0, 150.0).into());
}

delegate_noop!(App: ignore wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter);
delegate_noop!(App: ignore wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport);

#[test]
fn pointer_and_keyboard_reach_the_mapped_toplevel() {
    let server = Server::start((1280, 800), 2.0);
    let mut client = Client::connect(&server);
    let seat: wl_seat::WlSeat = client.bind(9);
    client.wait(|a| a.seat_caps.is_some());
    let caps = client.app.seat_caps.unwrap();
    assert!(caps.contains(wl_seat::Capability::Pointer));
    assert!(caps.contains(wl_seat::Capability::Touch));
    let _pointer = seat.get_pointer(&client.qh, ());
    let keyboard_present = caps.contains(wl_seat::Capability::Keyboard);
    let _keyboard = keyboard_present.then(|| seat.get_keyboard(&client.qh, ()));

    let (surface, _xdg) = toplevel(&mut client);
    let buffer = shm_buffer(&client, 640, 400, [1, 2, 3, 0]);
    surface.attach(Some(&buffer), 0, 0);
    surface.damage_buffer(0, 0, 640, 400);
    surface.commit();
    client.roundtrip();
    server.vsync();

    // Physical (300, 100) at scale 2 is logical (150, 50) on the surface.
    server.run(|c, _| c.pointer_motion(300.0, 100.0, 1));
    client.wait(|a| a.pointer_enter.is_some());
    assert_eq!(client.app.pointer_enter, Some((150.0, 50.0)));

    if keyboard_present {
        assert!(client.app.keymap_size > 0);
        // evdev KEY_A = 30.
        server.run(|c, _| {
            c.key(30, true, 2);
            c.key(30, false, 3);
        });
        client.wait(|a| a.keys.len() == 2);
        assert_eq!(client.app.keys, vec![(30, true), (30, false)]);
    }
    drop(client.conn);
}

/// Nested KWin puts its panel on an overlay subsurface. Entering it must come with a motion
/// (KWin ignores the enter position), and when the subsurface unmaps under a pointer that did
/// not move, a click must reach what is there now.
#[test]
fn entering_a_subsurface_sends_motion_and_a_click_after_it_unmaps_reaches_the_parent() {
    let server = Server::start((1280, 800), 1.0);
    let mut client = Client::connect(&server);
    let seat: wl_seat::WlSeat = client.bind(9);
    client.wait(|a| a.seat_caps.is_some());
    let _pointer = seat.get_pointer(&client.qh, ());
    let (parent, _xdg) = toplevel(&mut client);
    let compositor: wl_compositor::WlCompositor = client.bind(6);
    let subcompositor: wl_subcompositor::WlSubcompositor = client.bind(1);
    let child = compositor.create_surface(&client.qh, ());
    let sub = subcompositor.get_subsurface(&child, &parent, &client.qh, ());
    sub.set_position(100, 50);
    sub.set_desync();
    let small = shm_buffer(&client, 20, 10, [0, 255, 0, 0]);
    child.attach(Some(&small), 0, 0);
    child.damage_buffer(0, 0, 20, 10);
    child.commit();
    let big = shm_buffer(&client, 640, 400, [0, 0, 255, 0]);
    parent.attach(Some(&big), 0, 0);
    parent.damage_buffer(0, 0, 640, 400);
    parent.commit();
    client.roundtrip();
    server.vsync();

    server.run(|c, _| c.pointer_motion(105.0, 55.0, 1));
    client.wait(|a| a.pointer_surface.is_some() && !a.motions.is_empty());
    assert_eq!(client.app.pointer_surface.as_ref(), Some(&child));
    // Nested KWin reads positions from motion only: the enter is followed by one.
    assert_eq!(client.app.motions, vec![(5.0, 5.0)]);

    // The subsurface unmaps; the pointer stays where it is and clicks.
    child.attach(None, 0, 0);
    child.commit();
    client.roundtrip();
    server.vsync();
    server.run(|c, _| c.pointer_button(0x110, true, 2));
    client.wait(|a| !a.buttons.is_empty());
    assert_eq!(client.app.buttons, vec![(Some(parent.clone()), 0x110)]);
    drop(client.conn);
}

#[test]
fn cursor_surface_reaches_the_host_at_physical_size() {
    let server = Server::start((1280, 800), 2.0);
    let mut client = Client::connect(&server);
    let seat: wl_seat::WlSeat = client.bind(9);
    let pointer = seat.get_pointer(&client.qh, ());
    let (surface, _xdg) = toplevel(&mut client);
    let buffer = shm_buffer(&client, 640, 400, [1, 2, 3, 0]);
    surface.attach(Some(&buffer), 0, 0);
    surface.commit();
    client.roundtrip();
    server.vsync();
    // Before any client cursor: the host's arrow.
    assert_eq!(
        server.run(|c, _| c.take_cursor()),
        Some(Cursor::Named("default"))
    );
    assert_eq!(server.run(|c, _| c.take_cursor()), None);

    server.run(|c, _| c.pointer_motion(300.0, 100.0, 1));
    client.wait(|a| a.pointer_serial.is_some());
    assert_eq!(server.run(|c, _| c.pointer_location()), (300.0, 100.0));

    let compositor: wl_compositor::WlCompositor = client.bind(6);
    let cursor = compositor.create_surface(&client.qh, ());
    let image = shm_buffer(&client, 16, 16, [1, 2, 3, 0]);
    cursor.attach(Some(&image), 0, 0);
    cursor.commit();
    pointer.set_cursor(client.app.pointer_serial.unwrap(), Some(&cursor), 4, 5);
    client.roundtrip();
    let Some(Cursor::Image(img)) = server.run(|c, _| c.take_cursor()) else {
        panic!("no cursor image");
    };
    assert_eq!((img.width, img.height), (16, 16));
    // 16 logical at scale 2, hotspot (4, 5) logical.
    assert_eq!(img.size, (32, 32));
    assert_eq!(img.hotspot, (8, 10));
    assert_eq!(&img.rgba[..4], &[3, 2, 1, 255]);

    // A redraw of the cursor surface is a new image.
    let red = shm_buffer(&client, 16, 16, [0, 0, 255, 0]);
    cursor.attach(Some(&red), 0, 0);
    cursor.commit();
    client.roundtrip();
    let Some(Cursor::Image(img)) = server.run(|c, _| c.take_cursor()) else {
        panic!("no redrawn cursor");
    };
    assert_eq!(&img.rgba[..4], &[255, 0, 0, 255]);

    pointer.set_cursor(client.app.pointer_serial.unwrap(), None, 0, 0);
    client.roundtrip();
    assert_eq!(server.run(|c, _| c.take_cursor()), Some(Cursor::Hidden));
    drop(client.conn);
}

#[test]
fn keyboard_layout_switch_sends_a_new_keymap() {
    let server = Server::start((1280, 800), 1.0);
    let mut client = Client::connect(&server);
    let seat: wl_seat::WlSeat = client.bind(9);
    client.wait(|a| a.seat_caps.is_some());
    if !client
        .app
        .seat_caps
        .unwrap()
        .contains(wl_seat::Capability::Keyboard)
    {
        eprintln!("no XKB data on this host: skipped");
        return;
    }
    let _keyboard = seat.get_keyboard(&client.qh, ());
    client.wait(|a| a.keymaps == 1);
    let us = client.app.keymap_size;
    server
        .run(|c, _| c.set_keyboard_layout("de", ""))
        .expect("de keymap");
    client.wait(|a| a.keymaps == 2);
    assert_ne!(client.app.keymap_size, us);
    assert!(
        server
            .run(|c, _| c.set_keyboard_layout("no-such-layout", ""))
            .is_err()
    );
    drop(client.conn);
}

#[test]
fn presentation_feedback_waits_for_the_present_time() {
    let server = Server::start((1280, 800), 1.0);
    let mut client = Client::connect(&server);
    let (surface, _xdg) = toplevel(&mut client);
    let presentation: wp_presentation::WpPresentation = client.bind(1);
    let buffer = shm_buffer(&client, 64, 32, [1, 2, 3, 0]);

    let commit = |client: &mut Client| {
        surface.attach(Some(&buffer), 0, 0);
        surface.damage_buffer(0, 0, 64, 32);
        presentation.feedback(&surface, &client.qh, ());
        surface.frame(&client.qh, ());
        surface.commit();
        client.roundtrip();
    };

    // The frame callback comes at vsync; the feedback only once the host knows the time.
    commit(&mut client);
    let frame = server.run(|c, r| {
        assert!(c.render(r));
        c.frame_done(Some(Duration::from_millis(1000)))
    });
    let frame = frame.expect("a frame with feedback has an id");
    client.wait(|a| a.frame_done == 1);
    client.roundtrip();
    assert!(
        client.app.presented.is_empty(),
        "no feedback before the present time"
    );
    server.run(move |c, _| c.presented(frame, Duration::new(1, 16_500_000), true));
    client.wait(|a| !a.presented.is_empty());
    let (ns, flags) = client.app.presented[0];
    assert_eq!(
        ns, 1_016_500_000,
        "the real present time, not the vsync estimate"
    );
    let hw_clock = wp_presentation_feedback::Kind::HwClock.bits();
    assert_eq!(flags & hw_clock, hw_clock);

    // A frame that never reached the screen.
    commit(&mut client);
    let frame = server.run(|c, r| {
        assert!(c.render(r));
        c.frame_done(None)
    });
    server.run(move |c, _| c.discarded(frame.unwrap()));
    client.wait(|a| a.discarded == 1);

    // No feedback requested: no id.
    surface.attach(Some(&buffer), 0, 0);
    surface.damage_buffer(0, 0, 64, 32);
    surface.commit();
    client.roundtrip();
    let frame = server.run(|c, r| {
        assert!(c.render(r));
        c.frame_done(None)
    });
    assert!(frame.is_none());
}

/// KWin's nested output (6.7+): the toplevel is a 1×1 single-pixel black buffer stretched by a
/// viewport to the output, with the rendered layers as subsurfaces above it.
#[test]
fn single_pixel_buffer_is_a_solid_layer_under_the_subsurface() {
    let server = Server::start((1280, 800), 1.0);
    let mut client = Client::connect(&server);
    let (surface, _xdg) = toplevel(&mut client);
    let spb: wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1 = client.bind(1);
    let viewporter: wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter =
        client.bind(1);
    let black = spb.create_u32_rgba_buffer(0, 0, 0, u32::MAX, &client.qh, ());
    let viewport = viewporter.get_viewport(&surface, &client.qh, ());
    viewport.set_destination(1280, 800);

    let compositor: wl_compositor::WlCompositor = client.bind(6);
    let subcompositor: wl_subcompositor::WlSubcompositor = client.bind(1);
    let child = compositor.create_surface(&client.qh, ());
    let _sub = subcompositor.get_subsurface(&child, &surface, &client.qh, ());
    let content = shm_buffer(&client, 1280, 800, [9, 9, 9, 0]);
    child.attach(Some(&content), 0, 0);
    child.damage_buffer(0, 0, 1280, 800);
    child.commit();
    surface.attach(Some(&black), 0, 0);
    surface.commit();
    client.roundtrip();

    let seen = server.vsync();
    assert_eq!(seen.len(), 2, "{seen:?}");
    let bg = &seen[0];
    assert_eq!(bg.layer.solid, Some([0.0, 0.0, 0.0, 1.0]));
    assert!(bg.layer.opaque);
    assert!(bg.damage.is_none(), "a solid layer has no pixels to copy");
    assert_eq!(
        bg.layer.dst,
        Rectangle::new((0, 0).into(), (1280, 800).into())
    );
    assert_eq!(seen[1].layer.solid, None);
    assert_eq!(seen[1].first_pixel, Some([9, 9, 9, 0]));
}
