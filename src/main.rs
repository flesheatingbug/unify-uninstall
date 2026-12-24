mod backends;
mod desktop;
mod integrate;
mod leftovers;
mod log;
mod model;
mod root;
mod self_update;
mod system;
mod ui;
mod util;

use adw::prelude::*;
use gtk::glib;
use std::io::Write;

use integrate::APP_ID;

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("--list") => return cli_list(),
        Some("--leftovers") => return cli_leftovers(),
        Some("--help" | "-h") => {
            println!("unify-uninstall [--list | --leftovers]\n\nWith no arguments, opens the app.\n  --list       print every installed package as TSV\n  --leftovers  print folders that look orphaned");
            return glib::ExitCode::SUCCESS;
        }
        _ => {}
    }
    integrate::appimage();
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_activate(ui::build);
    app.run_with_args(&args[..1])
}

fn cli_list() -> glib::ExitCode {
    let backends = backends::all();
    let mut pkgs = backends::list_all(&backends);
    pkgs.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "source\tid\tname\tversion\tsize\tapp\texplicit\tinstalled\tused");
    for p in pkgs {
        // Ignore errors so piping into `head` doesn't panic.
        let _ = writeln!(
            out,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            p.source.label(),
            p.id,
            p.name,
            p.version,
            p.size.map(util::human_size).unwrap_or_default(),
            p.is_app,
            p.explicit,
            p.installed.map(util::ago).unwrap_or_default(),
            p.last_used.map(util::ago).unwrap_or_default()
        );
    }
    glib::ExitCode::SUCCESS
}

fn cli_leftovers() -> glib::ExitCode {
    let backends = backends::all();
    let pkgs = backends::list_all(&backends);
    let mut out = std::io::stdout().lock();
    for l in leftovers::scan(&pkgs) {
        let _ = writeln!(
            out,
            "{}\t{}\t{}\t{}",
            if l.likely { "likely" } else { "possible" },
            util::human_size(l.size),
            util::tilde(&l.path),
            l.reason
        );
    }
    glib::ExitCode::SUCCESS
}
