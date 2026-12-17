//! Host-side runtime helpers (SPEC §6.3, §6.5), free of Android APIs so they are tested on
//! desktop Linux: the proot invocation, image verification and rootfs installation.

pub mod extract;
pub mod fakeproc;
pub mod freeze;
pub mod image;
pub mod proot;
mod sys;
