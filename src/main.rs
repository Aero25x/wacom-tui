mod action;
mod app;
mod area;
mod config;
mod daemon;
mod device;
mod evdev;
mod hypr;
mod presets;
mod ring;
mod tablet;
mod ui;

use std::process::ExitCode;

const HELP: &str = "\
wacom-tui: map graphics tablet buttons, ring and area on Hyprland

USAGE
  wacom-tui              open the configuration TUI
  wacom-tui daemon [-v]  run the background service (put it in Hyprland's exec-once)
  wacom-tui devices      list detected tablet devices
  wacom-tui doctor       check devices, permissions, Hyprland and the daemon
  wacom-tui path         print the config file path
  wacom-tui --help | --version
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        None | Some("tui") => app::run(),
        Some("daemon") => daemon::run(args.iter().any(|a| a == "-v" || a == "--verbose")),
        Some("devices") => {
            let devs = device::discover();
            if devs.is_empty() {
                println!("no tablet found");
            }
            for d in devs {
                let node = d.event.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "-".into());
                println!("{:<34} {:<14} {:<18} {:04x}:{:04x}", d.name, d.kind.label(), node, d.vendor, d.product);
            }
            Ok(())
        }
        Some("doctor") => {
            doctor();
            Ok(())
        }
        Some("path") => {
            println!("{}", config::config_path().display());
            Ok(())
        }
        Some("-h" | "--help" | "help") => {
            print!("{HELP}");
            Ok(())
        }
        Some("-V" | "--version") => {
            println!("wacom-tui {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some(other) => Err(format!("unknown command `{other}`\n\n{HELP}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("wacom-tui: {e}");
            ExitCode::FAILURE
        }
    }
}

fn doctor() {
    let mark = |ok: bool| if ok { "ok  " } else { "FAIL" };
    let devs = device::discover();
    println!("{} tablet devices found: {}", mark(!devs.is_empty()), devs.len());
    for d in devs.iter().filter(|d| d.kind == device::Kind::Pad) {
        let readable = d.event.as_ref().is_some_and(|p| std::fs::File::open(p).is_ok());
        let node = d.event.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
        println!("{} pad {} readable by you ({node}); {} buttons, ring: {}", mark(readable), d.name, d.buttons.len(), d.has_ring);
        if !readable {
            println!("     -> add your user to the `input` group and log in again");
        }
    }
    let hy = hypr::available();
    println!("{} Hyprland socket", mark(hy));
    if hy {
        let mons = hypr::monitors();
        println!("{} monitors: {}", mark(!mons.is_empty()), mons.iter().map(|m| format!("{} {}x{}", m.name, m.width, m.height)).collect::<Vec<_>>().join(", "));
        let tabs = hypr::tablet_sizes();
        println!("{} tablets known to Hyprland: {}", mark(!tabs.is_empty()), tabs.iter().map(|(n, w, h)| format!("{n} {w}x{h}mm")).collect::<Vec<_>>().join(", "));
        println!("     focused window class: {}", hypr::active_class().unwrap_or_else(|| "none".into()));
    }
    println!("     daemon running: {}", app::daemon_running());
    let path = config::config_path();
    match config::Config::load(&path) {
        Ok(c) => {
            let (_, problems) = c.compile();
            println!("{} config {} ({} default inputs, {} app profiles)", mark(problems.is_empty()), path.display(), c.buttons.len(), c.apps.len());
            for p in problems {
                println!("     -> {p}");
            }
        }
        Err(e) => println!("FAIL config: {e}"),
    }
}
