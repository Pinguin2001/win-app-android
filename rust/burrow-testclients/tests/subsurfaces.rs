//! `burrow-subsurfaces` against the compositor with the devhost's headless presenter: three
//! layers (background, animated subsurface, overlay) at physical size, the animation keeps
//! updating only its own layer.

use std::process::{Child, Command};
use std::time::{Duration, Instant};

use burrow_compositor::Config;
use burrow_devhost::Devhost;

struct Kill(Child);
impl Drop for Kill {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn run_until(host: &mut Devhost, secs: u64, mut done: impl FnMut(&mut Devhost) -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    let mut next_vsync = Instant::now();
    while Instant::now() < end {
        host.compositor.dispatch().expect("dispatch");
        if Instant::now() >= next_vsync {
            host.vsync();
            next_vsync += Duration::from_millis(16);
            if done(host) {
                return true;
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    false
}

#[test]
fn three_layers_at_physical_size_and_only_the_animation_updates() {
    let dir = std::env::temp_dir().join(format!("burrow-subsurfaces-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let socket = dir.join("wayland-0");
    let mut config = Config::new(&socket, (1500, 900));
    config.scale = 1.5;
    let mut host = Devhost::new(&config).expect("compositor");
    let _client = Kill(
        Command::new(env!("CARGO_BIN_EXE_burrow-subsurfaces"))
            .env_clear()
            .env("WAYLAND_DISPLAY", &socket)
            .env("XDG_RUNTIME_DIR", &dir)
            .spawn()
            .expect("client"),
    );
    assert!(
        run_until(&mut host, 10, |h| h.presenter.last_frame.len() == 3),
        "three layers, got {:?}",
        host.presenter.last_frame
    );
    let layers = host.presenter.last_frame.clone();
    // Bottom to top: background (fills the output), animation at (40, 40) logical, overlay.
    assert_eq!((layers[0].dst.size.w, layers[0].dst.size.h), (1500, 900));
    assert_eq!(
        (layers[0].buffer_size.w, layers[0].buffer_size.h),
        (1500, 900)
    );
    assert_eq!((layers[1].dst.loc.x, layers[1].dst.loc.y), (60, 60));
    assert_eq!(
        (layers[1].buffer_size.w, layers[1].buffer_size.h),
        (720, 450)
    );
    assert_eq!((layers[1].dst.size.w, layers[1].dst.size.h), (720, 450));
    assert!(!layers[2].opaque);

    let before = host.compositor.stats();
    let mut frames = 0;
    run_until(&mut host, 2, |_| {
        frames += 1;
        frames >= 60
    });
    let after = host.compositor.stats();
    let updates = after.layer_updates - before.layer_updates;
    assert!(updates >= 30, "animation updates: {updates}");
    // Only the 720×450 animation is damaged: no full-output copies.
    assert!(
        after.damaged_px - before.damaged_px <= updates * 720 * 450,
        "damage beyond the animated layer"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
