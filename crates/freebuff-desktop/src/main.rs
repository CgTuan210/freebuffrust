use std::path::PathBuf;
use std::sync::Arc;

use freebuff_desktop::app::FreebuffApp;
use freebuff_desktop::runtime::{
    BridgeConfig, BridgeRuntime, NativeConfig, NativeRuntime, RepaintCoalescer, RuntimeBackend,
};
use freebuff_desktop::theme::LowCpuSettings;

#[derive(Clone, Copy, PartialEq, Eq)]
enum BackendChoice {
    Native,
    Bridge,
}

struct CliArgs {
    cwd: PathBuf,
    backend: BackendChoice,
    bridge_script: Option<PathBuf>,
    continue_chat: bool,
    low_cpu: bool,
}

fn parse_args() -> CliArgs {
    let mut cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut backend: Option<BackendChoice> = None;
    let mut bridge_script = None;
    let mut continue_chat = false;
    let mut low_cpu = true;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--cwd" => {
                if let Some(v) = args.next() {
                    cwd = PathBuf::from(v);
                }
            }
            "--backend" => {
                if let Some(v) = args.next() {
                    backend = match v.to_ascii_lowercase().as_str() {
                        "bridge" | "bun" => Some(BackendChoice::Bridge),
                        "native" | "rust" => Some(BackendChoice::Native),
                        other => {
                            eprintln!("Unknown --backend value '{other}', expected 'native' or 'bridge'");
                            std::process::exit(2);
                        }
                    };
                }
            }
            "--bridge-script" => {
                if let Some(v) = args.next() {
                    bridge_script = Some(PathBuf::from(v));
                }
            }
            "--continue" => continue_chat = true,
            "--no-low-cpu" => low_cpu = false,
            "--low-cpu" => low_cpu = true,
            "--help" | "-h" => {
                println!(
                    "Freebuff Desktop (Pure Rust)\n\n\
                     USAGE:\n  freebuff-desktop [OPTIONS]\n\n\
                     OPTIONS:\n  \
                     --backend <MODE>        Runtime backend: 'native' (default, zero Bun) or 'bridge'\n  \
                     --cwd <DIR>             Working directory/project to open\n  \
                     --bridge-script <PATH>  Path to cli/src/bridge/server.ts (implies --backend bridge)\n  \
                     --continue              Resume the most recent chat\n  \
                     --low-cpu               Enable Low-CPU Mode (default: on)\n  \
                     --no-low-cpu            Disable Low-CPU Mode (60 FPS cap)"
                );
                std::process::exit(0);
            }
            _ => {}
        }
    }

    let backend = backend.unwrap_or(if bridge_script.is_some() {
        BackendChoice::Bridge
    } else {
        BackendChoice::Native
    });

    CliArgs {
        cwd,
        backend,
        bridge_script,
        continue_chat,
        low_cpu,
    }
}

fn main() -> eframe::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let args = parse_args();
    let low_cpu_settings = LowCpuSettings {
        enabled: args.low_cpu,
        ..LowCpuSettings::default()
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Freebuff Desktop (Pure Rust)")
            .with_inner_size([1240.0, 820.0])
            .with_min_inner_size([900.0, 600.0]),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    eframe::run_native(
        "Freebuff Desktop (Pure Rust)",
        options,
        Box::new(move |cc| {
            let coalescer =
                RepaintCoalescer::new(cc.egui_ctx.clone(), low_cpu_settings.repaint_interval());
            let on_event = {
                let c = Arc::clone(&coalescer);
                Arc::new(move || c.request()) as Arc<dyn Fn() + Send + Sync>
            };

            let runtime = match args.backend {
                BackendChoice::Native => {
                    let cfg = NativeConfig::new(
                        args.cwd.clone(),
                        args.low_cpu,
                        low_cpu_settings.max_io_threads,
                        args.continue_chat,
                    );
                    match NativeRuntime::start(cfg, Some(on_event)) {
                        Ok(rt) => Some(RuntimeBackend::Native(rt)),
                        Err(err) => {
                            tracing::error!("Failed to start pure Rust runtime: {err}");
                            None
                        }
                    }
                }
                BackendChoice::Bridge => match BridgeConfig::discover(
                    args.cwd.clone(),
                    args.bridge_script.clone(),
                    args.low_cpu,
                    low_cpu_settings.max_io_threads,
                    args.continue_chat,
                )
                .and_then(|cfg| BridgeRuntime::start(cfg, Some(on_event)))
                {
                    Ok(rt) => Some(RuntimeBackend::Bridge(rt)),
                    Err(err) => {
                        tracing::error!("Failed to start Freebuff Bun bridge: {err}");
                        None
                    }
                },
            };

            let mut app = FreebuffApp::new(Some(cc), runtime, args.low_cpu);
            app.state.cwd = args.cwd.display().to_string();
            Ok(Box::new(app))
        }),
    )
}
