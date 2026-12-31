// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! While the acquisition thread of a [`ci2_async::ThreadedAsyncCamera`] grabs
//! frames, the camera must stay reachable from other threads: this is how
//! Strand Camera reads and changes camera settings during acquisition.

use std::time::Duration;

use ci2::Camera;
use ci2_async::AsyncCamera;

/// The acquisition thread holds the camera lock for a whole frame period and
/// asks for it again right after releasing it. Another thread must get the lock
/// in between, however long that thread takes to wake up.
#[test]
fn camera_is_reachable_while_acquiring() -> eyre::Result<()> {
    // The sim camera paces itself to its frame rate inside `next_frame()`, so
    // it holds the lock nearly all of the time, as a real camera does.
    let scenario = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../braid/braid-sim/example-sim.toml"
    );
    let module = ci2_sim::new_module(std::path::Path::new(scenario))?;
    let module_ref = &module;
    let guard = ci2_sim::make_singleton_guard(&module_ref)?;
    let mut async_module = ci2_async::into_threaded_async(module_ref, &guard);
    let mut cam = async_module.threaded_async_camera("simcam0")?;
    cam.acquisition_start()?;
    // Nobody reads the frames. The acquisition thread drops them and goes on.
    let _frames = cam.frames(1)?;

    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for _ in 0..10 {
            if tx.send(cam.width()).is_err() {
                return;
            }
        }
    });
    for _ in 0..10 {
        let width = rx
            .recv_timeout(Duration::from_secs(10))
            .map_err(|_| eyre::eyre!("the acquisition thread never lets go of the camera"))??;
        assert_eq!(width, 640);
    }
    Ok(())
}
