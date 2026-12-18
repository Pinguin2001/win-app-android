//! `burrow-gpu-probe SOCKET`: SPIKE-8 Stage B step 2 in the guest. Connects to the host's
//! socket, receives one graphics buffer (a dmabuf) with its [`Offer`], imports it with EGL
//! on the surfaceless platform (Zink on Turnip under G1), checks the host's pattern through
//! the GPU, clears it to a known colour and answers. The host then checks that colour with
//! the CPU: if it matches, a host buffer can be rendered into by the guest's GPU driver.

mod fdpass;
mod gl;

use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;

use burrow_proto::hwbuffer::{Answer, Offer, Status};

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: burrow-gpu-probe SOCKET");
        std::process::exit(2);
    };
    let code = match run(&path) {
        Ok(a) if a.status == Status::Drawn => 0,
        Ok(_) => 1,
        Err(e) => {
            eprintln!("burrow-gpu-probe: {e}");
            2
        }
    };
    std::process::exit(code);
}

fn run(path: &str) -> Result<Answer, String> {
    let sock = UnixStream::connect(path).map_err(|e| format!("connect {path}: {e}"))?;
    let mut buf = [0u8; Offer::LEN];
    let (n, fds) = fdpass::recv(&sock, &mut buf).map_err(|e| format!("receive: {e}"))?;
    let offer = Offer::decode(&buf[..n])?;
    let fd = fds.first().ok_or("the offer came without a buffer fd")?;
    eprintln!(
        "burrow-gpu-probe: buffer {}x{}, stride {}, fourcc {:08x}, modifier 0x{:x}, {} fd(s)",
        offer.width,
        offer.height,
        offer.stride,
        offer.fourcc,
        offer.modifier,
        fds.len()
    );
    let answer = gl::probe(&offer, fd.as_raw_fd(), &mut |l| {
        eprintln!("burrow-gpu-probe: {l}")
    });
    fdpass::send(&sock, &answer.encode(), &[]).map_err(|e| format!("answer: {e}"))?;
    Ok(answer)
}
