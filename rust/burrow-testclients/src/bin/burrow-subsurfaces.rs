//! `burrow-subsurfaces`: a fullscreen shm toplevel with two subsurfaces, shaped like nested
//! KWin's output (SPEC §6.6 overlay layers): a static background, an animated desynchronized
//! subsurface redrawn every frame callback (a video or a scrolling view), and a static
//! translucent overlay. Every surface renders at physical resolution through
//! `wp_fractional_scale_v1` + `wp_viewporter`, as KWin does.
//!
//! Each surface should become its own layer (`ASurfaceControl` on Android). Prints the
//! animation's frame rate every 2 s. `--seconds N` exits after N seconds.

use std::fs::File;
use std::os::fd::AsFd;
use std::os::unix::fs::FileExt;
use std::time::{Duration, Instant};

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{
    wl_buffer, wl_callback, wl_compositor, wl_registry, wl_shm, wl_shm_pool, wl_subcompositor,
    wl_subsurface, wl_surface,
};
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1, wp_fractional_scale_v1,
};
use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

/// Logical sizes and positions (scaled by the output scale).
const ANIM: (i32, i32) = (480, 300);
const ANIM_POS: (i32, i32) = (40, 40);
const OVERLAY: (i32, i32) = (220, 120);

#[derive(Default)]
struct App {
    /// Logical size from the last toplevel configure.
    size: Option<(i32, i32)>,
    xdg_serial: Option<u32>,
    /// Preferred scale × 120.
    scale120: u32,
    rebuild: bool,
    frame_ready: bool,
    /// Animation buffers the compositor released.
    free: [bool; 2],
    closed: bool,
}

/// One shm pool backed by an unlinked file, written with `pwrite` (no mmap: no libc needed).
struct Pool {
    file: File,
    pool: wl_shm_pool::WlShmPool,
}

impl Pool {
    fn new(shm: &wl_shm::WlShm, size: usize, qh: &QueueHandle<App>) -> Self {
        let dir = std::env::var_os("XDG_RUNTIME_DIR").unwrap_or_else(|| "/tmp".into());
        let path =
            std::path::Path::new(&dir).join(format!("burrow-subsurfaces-{}", std::process::id()));
        let file = File::options()
            .create(true)
            .truncate(true)
            .read(true)
            .write(true)
            .open(&path)
            .expect("shm file");
        let _ = std::fs::remove_file(&path);
        file.set_len(size as u64).expect("shm size");
        let pool = shm.create_pool(file.as_fd(), size as i32, qh, ());
        Self { file, pool }
    }
}

fn phys(v: i32, scale120: u32) -> i32 {
    ((v as i64 * scale120 as i64 + 60) / 120).max(1) as i32
}

/// Solid ARGB8888 rows (little-endian B G R A).
fn fill(w: i32, h: i32, argb: u32) -> Vec<u8> {
    argb.to_le_bytes()
        .iter()
        .copied()
        .cycle()
        .take((w * h * 4) as usize)
        .collect()
}

/// Frame `n` of the animation: diagonal colour bands moving 6 px per frame. Each row is a
/// window into one precomputed stripe, so a frame is a few memcpys per row.
fn anim_frame(w: i32, h: i32, n: u32) -> Vec<u8> {
    const BAND: usize = 24;
    let period = BAND * 3;
    let (w, h) = (w as usize, h as usize);
    let stripe: Vec<u8> = (0..w + period)
        .flat_map(|i| match (i / BAND) % 3 {
            0 => [60, 80, 230, 0xff],
            1 => [230, 160, 60, 0xff],
            _ => [60, 210, 250, 0xff],
        })
        .collect();
    let mut px = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        // The stripe repeats every `period`, so the row's offset wraps.
        let start = (y + n as usize * 6) % period;
        px.extend_from_slice(&stripe[start * 4..(start + w) * 4]);
    }
    px
}

struct Surfaces {
    shm: wl_shm::WlShm,
    main: wl_surface::WlSurface,
    main_vp: wp_viewport::WpViewport,
    anim: wl_surface::WlSurface,
    anim_vp: wp_viewport::WpViewport,
    overlay: wl_surface::WlSurface,
    overlay_sub: wl_subsurface::WlSubsurface,
    overlay_vp: wp_viewport::WpViewport,
    anim_buffers: Vec<(wl_buffer::WlBuffer, u64)>,
    anim_pool: Option<Pool>,
    anim_size: (i32, i32),
}

impl Surfaces {
    /// (Re)draws the static surfaces and reallocates the animation buffers for the current
    /// size and scale.
    fn build(&mut self, app: &mut App, qh: &QueueHandle<App>) {
        let (lw, lh) = app.size.unwrap_or((800, 600));
        let s = app.scale120.max(120);
        // Background.
        let (bw, bh) = (phys(lw, s), phys(lh, s));
        let bg = Pool::new(&self.shm, (bw * bh * 4) as usize, qh);
        bg.file.write_all_at(&fill(bw, bh, 0xff20_2430), 0).unwrap();
        let buffer = bg
            .pool
            .create_buffer(0, bw, bh, bw * 4, wl_shm::Format::Xrgb8888, qh, None);
        self.main.attach(Some(&buffer), 0, 0);
        self.main.damage_buffer(0, 0, bw, bh);
        self.main_vp.set_destination(lw, lh);
        bg.pool.destroy();

        // Overlay: translucent, bottom right.
        let (ow, oh) = (phys(OVERLAY.0, s), phys(OVERLAY.1, s));
        let ov = Pool::new(&self.shm, (ow * oh * 4) as usize, qh);
        // Premultiplied 50 % white.
        ov.file.write_all_at(&fill(ow, oh, 0x8080_8080), 0).unwrap();
        let obuf = ov
            .pool
            .create_buffer(0, ow, oh, ow * 4, wl_shm::Format::Argb8888, qh, None);
        self.overlay.attach(Some(&obuf), 0, 0);
        self.overlay.damage_buffer(0, 0, ow, oh);
        self.overlay_vp.set_destination(OVERLAY.0, OVERLAY.1);
        self.overlay_sub
            .set_position((lw - OVERLAY.0 - 40).max(0), (lh - OVERLAY.1 - 40).max(0));
        self.overlay.commit();
        ov.pool.destroy();

        // Animation: two buffers, alternated as the compositor releases them.
        for (b, _) in self.anim_buffers.drain(..) {
            b.destroy();
        }
        let (aw, ah) = (phys(ANIM.0, s), phys(ANIM.1, s));
        let one = (aw * ah * 4) as usize;
        let pool = Pool::new(&self.shm, one * 2, qh);
        self.anim_buffers = (0..2)
            .map(|i| {
                let b = pool.pool.create_buffer(
                    (one * i) as i32,
                    aw,
                    ah,
                    aw * 4,
                    wl_shm::Format::Xrgb8888,
                    qh,
                    Some(i),
                );
                (b, (one * i) as u64)
            })
            .collect();
        self.anim_pool = Some(pool);
        self.anim_size = (aw, ah);
        self.anim_vp.set_destination(ANIM.0, ANIM.1);
        app.free = [true, true];
        app.frame_ready = true;
        // Subsurface state (positions) applies with the parent's commit.
        self.main.commit();
    }
}

fn main() {
    let seconds: Option<u64> = std::env::args()
        .skip_while(|a| a != "--seconds")
        .nth(1)
        .and_then(|s| s.parse().ok());
    let conn = Connection::connect_to_env().expect("no Wayland display (WAYLAND_DISPLAY)");
    let (globals, mut queue) = registry_queue_init::<App>(&conn).expect("registry");
    let qh = queue.handle();
    let compositor: wl_compositor::WlCompositor =
        globals.bind(&qh, 4..=6, ()).expect("wl_compositor");
    let subcompositor: wl_subcompositor::WlSubcompositor =
        globals.bind(&qh, 1..=1, ()).expect("wl_subcompositor");
    let shm: wl_shm::WlShm = globals.bind(&qh, 1..=1, ()).expect("wl_shm");
    let wm: xdg_wm_base::XdgWmBase = globals.bind(&qh, 1..=6, ()).expect("xdg_wm_base");
    let viewporter: wp_viewporter::WpViewporter =
        globals.bind(&qh, 1..=1, ()).expect("wp_viewporter");
    let fractional: Option<wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1> =
        globals.bind(&qh, 1..=1, ()).ok();

    let main = compositor.create_surface(&qh, ());
    let xdg = wm.get_xdg_surface(&main, &qh, ());
    let toplevel = xdg.get_toplevel(&qh, ());
    toplevel.set_title("burrow-subsurfaces".into());
    toplevel.set_app_id("dev.burrow.subsurfaces".into());
    let _fs = fractional
        .as_ref()
        .map(|f| f.get_fractional_scale(&main, &qh, ()));
    let main_vp = viewporter.get_viewport(&main, &qh, ());

    let anim = compositor.create_surface(&qh, ());
    let anim_sub = subcompositor.get_subsurface(&anim, &main, &qh, ());
    anim_sub.set_position(ANIM_POS.0, ANIM_POS.1);
    anim_sub.set_desync();
    let anim_vp = viewporter.get_viewport(&anim, &qh, ());
    let overlay = compositor.create_surface(&qh, ());
    let overlay_sub = subcompositor.get_subsurface(&overlay, &main, &qh, ());
    let overlay_vp = viewporter.get_viewport(&overlay, &qh, ());
    main.commit();

    let mut app = App {
        scale120: 120,
        ..App::default()
    };
    while app.size.is_none() {
        queue.blocking_dispatch(&mut app).expect("dispatch");
    }
    let mut s = Surfaces {
        shm,
        main,
        main_vp,
        anim,
        anim_vp,
        overlay,
        overlay_sub,
        overlay_vp,
        anim_buffers: Vec::new(),
        anim_pool: None,
        anim_size: (0, 0),
    };

    let start = Instant::now();
    let mut window = Instant::now();
    let mut frames = 0u32;
    let mut n = 0u32;
    loop {
        if let Some(serial) = app.xdg_serial.take() {
            xdg.ack_configure(serial);
            app.rebuild = true;
        }
        if app.rebuild {
            app.rebuild = false;
            s.build(&mut app, &qh);
        }
        if app.frame_ready
            && let Some(i) = app.free.iter().position(|f| *f)
            && let Some(pool) = &s.anim_pool
        {
            let (aw, ah) = s.anim_size;
            let (buffer, offset) = &s.anim_buffers[i];
            pool.file
                .write_all_at(&anim_frame(aw, ah, n), *offset)
                .unwrap();
            s.anim.attach(Some(buffer), 0, 0);
            s.anim.damage_buffer(0, 0, aw, ah);
            s.anim.frame(&qh, ());
            s.anim.commit();
            app.free[i] = false;
            app.frame_ready = false;
            n += 1;
            frames += 1;
        }
        if window.elapsed() >= Duration::from_secs(2) {
            println!(
                "burrow-subsurfaces: {:.1} fps at {}x{} (scale {:.3})",
                frames as f64 / window.elapsed().as_secs_f64(),
                s.anim_size.0,
                s.anim_size.1,
                app.scale120 as f64 / 120.0
            );
            frames = 0;
            window = Instant::now();
        }
        if app.closed || seconds.is_some_and(|t| start.elapsed() >= Duration::from_secs(t)) {
            break;
        }
        queue.blocking_dispatch(&mut app).expect("dispatch");
    }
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
delegate_noop!(App: ignore wp_viewporter::WpViewporter);
delegate_noop!(App: ignore wp_viewport::WpViewport);
delegate_noop!(App: ignore wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1);

impl Dispatch<wl_buffer::WlBuffer, Option<usize>> for App {
    fn event(
        app: &mut Self,
        _: &wl_buffer::WlBuffer,
        event: wl_buffer::Event,
        index: &Option<usize>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let (wl_buffer::Event::Release, Some(i)) = (event, index) {
            app.free[*i] = true;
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
            app.frame_ready = true;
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
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event
            && scale != app.scale120
        {
            app.scale120 = scale;
            app.rebuild = app.size.is_some();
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
        match event {
            xdg_toplevel::Event::Configure { width, height, .. } if width > 0 && height > 0 => {
                app.size = Some((width, height));
            }
            xdg_toplevel::Event::Close => app.closed = true,
            _ => {}
        }
    }
}
