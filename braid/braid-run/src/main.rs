// Copyright (C) The Strand-Braid Authors
// SPDX-License-Identifier: MIT OR Apache-2.0

use clap::Parser;
use eyre::{self, Result, WrapErr};
use tracing::debug;

use braid_config_data::parse_config_file;
use braid_types::{BraidCameraConfig, RawCamName, StartCameraBackend, TriggerType};
use strand_bui_backend_session_types::BuiServerAddrInfo;

mod callback_handling;
mod mainbrain;
mod multicam_http_session_handler;

#[derive(Debug, Parser)]
#[command(author, version, about)]
struct BraidRunCliArgs {
    /// Input directory
    config_file: std::path::PathBuf,
    /// Flag if logging to console should be disabled.
    #[arg(short, long)]
    disable_console: bool,
}

/// The scenario file a camera with the `sim` backend renders, or `None` for
/// the other backends.
///
/// It is an error for a `sim` camera to have no scenario and for any other
/// camera to have one.
fn sim_scenario(camera: &BraidCameraConfig) -> Result<Option<&str>> {
    let name = &camera.name;
    match (&camera.start_backend, &camera.sim_scenario_filename) {
        (StartCameraBackend::Sim, Some(path)) => Ok(Some(path.to_str().ok_or_else(|| {
            eyre::eyre!(
                "camera \"{name}\": `sim_scenario_filename` \"{}\" is not valid UTF-8",
                path.display()
            )
        })?)),
        (StartCameraBackend::Sim, None) => Err(eyre::eyre!(
            "camera \"{name}\" uses the `sim` backend, which requires `sim_scenario_filename`"
        )),
        (_, Some(_)) => Err(eyre::eyre!(
            "camera \"{name}\" has a `sim_scenario_filename`, which is only for the `sim` backend"
        )),
        (_, None) => Ok(None),
    }
}

fn compute_strand_cam_args(
    camera: &BraidCameraConfig,
    mainbrain_internal_addr: &BuiServerAddrInfo,
) -> Result<Vec<String>> {
    let urls = strand_bui_backend_session::build_urls(mainbrain_internal_addr)?;
    let url = urls
        .first()
        .ok_or_else(|| eyre::eyre!("need at least one URL"))?;
    let url_string = format!("{url}");
    let mut args = vec![
        "--camera-name".into(),
        camera.name.clone(),
        "--braid-url".into(),
        url_string,
    ];
    // Tell the merged `strand-cam` executable which backend to load. This is
    // `None` for remote cameras, whose backend is chosen on the remote machine.
    if let Some(backend) = camera.start_backend.camera_backend_arg() {
        args.push("--camera-backend".into());
        args.push(backend.into());
    }
    if let Some(scenario) = sim_scenario(camera)? {
        args.push("--sim-scenario".into());
        args.push(scenario.into());
    }
    Ok(args)
}

/// The Strand Camera executable named `exe_name` beside this executable.
///
/// If this executable was started through a symbolic link, as a package
/// manager may install it, Strand Camera is also looked for beside the file
/// the link points to (see [exe_dirs::dirs]). If it is in neither place, the
/// path at which it was expected is returned, so that the error on starting it
/// names that path.
fn strand_cam_exe(exe_name: &str) -> std::path::PathBuf {
    exe_dirs::find(exe_name).unwrap_or_else(|| {
        let braid_run_exe = std::env::current_exe().unwrap();
        braid_run_exe
            .parent()
            .expect("Executable must be in some directory")
            .join(exe_name)
    })
}

fn launch_strand_cam(
    strand_cam_set: &mut tokio::task::JoinSet<()>,
    camera: &BraidCameraConfig,
    mainbrain_internal_addr: &BuiServerAddrInfo,
) -> Result<()> {
    // On initial startup strand cam queries for
    // [braid_types::RemoteCameraInfoResponse] and thus we do not need to
    // provide much info.

    let exe_name = format!(
        "{}{}",
        camera.start_backend.strand_cam_exe_name().unwrap(),
        std::env::consts::EXE_SUFFIX
    );
    let exe = strand_cam_exe(&exe_name);
    debug!("strand cam executable name: \"{}\"", exe.display());

    let cam_name = camera.name.clone();

    let mut exec = std::process::Command::new(&exe);
    let args = compute_strand_cam_args(camera, mainbrain_internal_addr)?;
    exec.args(&args);
    debug!("exec: {:?}", exec);
    let mut obj = exec.spawn().context(format!(
        "Starting Strand Cam executable \"{}\"",
        exe.display()
    ))?;

    let _abort_handle = strand_cam_set.spawn_blocking(move || {
        let exit_code = obj.wait().unwrap();
        if !exit_code.success() {
            tracing::error!(
                "Strand Cam executable for {cam_name} exited with exit code {:?}",
                exit_code.code()
            );
        } else {
            debug!("Strand Cam executable done.");
        }
    });
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    std::panic::set_hook(Box::new(tracing_panic::panic_hook));

    let args = BraidRunCliArgs::parse();
    let cfg = parse_config_file(&args.config_file).with_context(|| {
        format!(
            "when parsing configuration file {}",
            args.config_file.display()
        )
    })?;

    let log_file_name = jiff::ZonedDateTime::now()
        .strftime("~/.braid-%Y%m%d_%H%M%S.%9f.log")
        .to_string();

    let log_file_name = std::path::PathBuf::from(shellexpand::full(&log_file_name)?.to_string());
    // TODO: delete log files older than, e.g. one week.

    let _guard = env_tracing_logger::initiate_logging(
        Some(&log_file_name),
        args.disable_console,
        Some(braid::DEFAULT_LOG_FILTER),
    )
    .map_err(|e| eyre::eyre!("error initiating logging: {e}"))?;

    let version = format!("{} (git {})", env!("CARGO_PKG_VERSION"), env!("GIT_HASH"));
    tracing::info!("{} {}", "run", version);
    tracing::debug!("{:?}", cfg);

    let camera_configs = cfg
        .cameras
        .iter()
        .map(|cfg| {
            let raw_cam_name = RawCamName::new(cfg.name.to_string());
            (raw_cam_name, cfg.clone())
        })
        .collect();

    let trig_cfg = cfg.trigger;

    let (force_camera_sync_mode, software_limit_framerate) = match &trig_cfg {
        TriggerType::TriggerboxV1(_) => (true, braid_types::StartSoftwareFrameRateLimit::NoChange),
        TriggerType::FakeSync(cfg) => (
            false,
            braid_types::StartSoftwareFrameRateLimit::Enable(cfg.framerate),
        ),
        TriggerType::PtpSync(_) | TriggerType::DeviceTimestamp => {
            (false, braid_types::StartSoftwareFrameRateLimit::NoChange)
        }
    };
    let show_tracking_params = false;

    // let handle = runtime.handle().clone();
    let all_expected_cameras = cfg
        .cameras
        .iter()
        .map(|x| RawCamName::new(x.name.clone()))
        .collect();

    let address_string: String = cfg.mainbrain.http_api_server_addr.clone();
    // Load the persistent secret once: it both mints Braid's self-expiring
    // access token in `start_listener` and validates it in the auth layer.
    let persistent_secret = mainbrain::load_persistent_secret(cfg.mainbrain.secret_base64.clone())?;
    let (listener, mainbrain_server_info) =
        braid_types::start_listener(&address_string, &persistent_secret).await?;
    let mainbrain_internal_addr = mainbrain_server_info.clone();

    let cfg_cameras = cfg.cameras;
    let mut strand_cam_set = tokio::task::JoinSet::new();
    for camera in cfg_cameras.into_iter() {
        if camera.start_backend != StartCameraBackend::Remote {
            launch_strand_cam(&mut strand_cam_set, &camera, &mainbrain_internal_addr)?;
        } else {
            tracing::info!(
                "Not starting remote camera \"{}\". Use args: {}",
                camera.name,
                compute_strand_cam_args(&camera, &mainbrain_internal_addr)?.join(" ")
            );
            // Insert dummy future that never completes so that the JoinSet does
            // not complete.
            strand_cam_set.spawn(std::future::pending());
        }
    }

    debug!("done launching cameras");

    // This runs the whole thing and "blocks". Now wait for everything to end.
    mainbrain::do_run_forever(
        show_tracking_params,
        // Raising the mainbrain thread priority is currently disabled.
        // cfg.mainbrain.sched_policy_priority,
        camera_configs,
        trig_cfg,
        cfg.mainbrain,
        persistent_secret,
        all_expected_cameras,
        force_camera_sync_mode,
        software_limit_framerate.clone(),
        "braid",
        listener,
        mainbrain_server_info,
        strand_cam_set,
    )
    .await?;

    debug!("done {}:{}", file!(), line!());

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera(start_backend: StartCameraBackend, scenario: Option<&str>) -> BraidCameraConfig {
        let mut camera = BraidCameraConfig::default_absdiff_config("simcam0".to_string());
        camera.start_backend = start_backend;
        camera.sim_scenario_filename = scenario.map(Into::into);
        camera
    }

    #[test]
    fn sim_scenario_goes_with_the_sim_backend_only() -> eyre::Result<()> {
        use StartCameraBackend::{Pylon, Remote, Sim};
        assert_eq!(
            sim_scenario(&camera(Sim, Some("sim.toml")))?,
            Some("sim.toml")
        );
        assert!(sim_scenario(&camera(Sim, None)).is_err());
        assert_eq!(sim_scenario(&camera(Pylon, None))?, None);
        assert!(sim_scenario(&camera(Pylon, Some("sim.toml"))).is_err());
        assert!(sim_scenario(&camera(Remote, Some("sim.toml"))).is_err());
        Ok(())
    }
}
