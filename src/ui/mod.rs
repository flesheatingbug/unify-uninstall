mod console;
mod installed;
mod leftovers;
mod updates;

use crate::backends::{self, Backend, UpdateGroup};
use crate::model::Source;
use crate::model::Package;
use crate::self_update;
use adw::prelude::*;
use gtk::glib;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

/// State shared by all pages.
pub struct Shared {
    pub window: adw::ApplicationWindow,
    pub toasts: adw::ToastOverlay,
    pub backends: Arc<Vec<Box<dyn Backend>>>,
    pub packages: RefCell<Vec<Package>>,
    /// Result of the last update check, for the Updates tab.
    pub update_groups: RefCell<Vec<UpdateGroup>>,
    pub checking_updates: Cell<bool>,
    update_listeners: RefCell<Vec<Box<dyn Fn()>>>,
}

impl Shared {
    pub fn toast(&self, text: &str) {
        self.toasts.add_toast(adw::Toast::new(text));
    }

    /// Run `f` whenever update information changes.
    pub fn on_updates(&self, f: impl Fn() + 'static) {
        self.update_listeners.borrow_mut().push(Box::new(f));
    }

    pub fn notify_updates(&self) {
        // Keep the Updates tab in line with packages updated from the list.
        {
            let pkgs = self.packages.borrow();
            for g in self.update_groups.borrow_mut().iter_mut() {
                if let Some(items) = g.items.as_mut() {
                    items.retain(|u| {
                        pkgs.iter()
                            .any(|p| p.source == g.source && p.id == u.id && p.update.is_some() && !p.removed)
                    });
                }
            }
        }
        for f in self.update_listeners.borrow().iter() {
            f();
        }
    }
}

/// Ask every source for pending updates and mark the packages that have one.
pub async fn check_updates(shared: &Rc<Shared>) {
    if shared.checking_updates.replace(true) {
        return;
    }
    shared.notify_updates();
    let backends = shared.backends.clone();
    let groups = background(move || backends::updates_all(&backends)).await;
    {
        let mut pkgs = shared.packages.borrow_mut();
        for p in pkgs.iter_mut() {
            p.update = None;
        }
        for g in &groups {
            for u in g.items.iter().flatten() {
                let target = |p: &Package| {
                    p.id == u.id
                        && (p.source == g.source
                            // pacman's repo list can't tell AUR packages apart.
                            || (g.source == Source::Pacman && p.source == Source::Aur))
                };
                if let Some(p) = pkgs.iter_mut().find(|p| target(p)) {
                    p.update = Some(u.new.clone());
                }
            }
        }
    }
    *shared.update_groups.borrow_mut() = groups;
    shared.checking_updates.set(false);
    shared.notify_updates();
}

pub fn build(app: &adw::Application) {
    // X11 window managers read the icon from the window; Wayland compositors
    // match the app id to the launcher installed by `integrate`.
    gtk::Window::set_default_icon_name(crate::integrate::APP_ID);
    if let Some(display) = gtk::gdk::Display::default() {
        let theme = gtk::IconTheme::for_display(&display);
        let local = crate::util::home().join(".local/share/icons");
        theme.add_search_path(local);
    }
    let toasts = adw::ToastOverlay::new();
    let stack = adw::ViewStack::new();
    let header = adw::HeaderBar::new();
    let switcher = adw::ViewSwitcher::builder()
        .stack(&stack)
        .policy(adw::ViewSwitcherPolicy::Wide)
        .build();
    header.set_title_widget(Some(&switcher));

    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    let banner = adw::Banner::new("");
    view.add_top_bar(&banner);
    let console = console::Console::new();
    let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
    stack.set_vexpand(true);
    body.append(&stack);
    body.append(&console.revealer);
    toasts.set_child(Some(&body));
    view.set_content(Some(&toasts));

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Unify Uninstall")
        .default_width(1000)
        .default_height(740)
        .content(&view)
        .build();

    let shared = Rc::new(Shared {
        window: window.clone(),
        toasts,
        backends: Arc::new(backends::all()),
        packages: RefCell::new(Vec::new()),
        update_groups: RefCell::new(Vec::new()),
        checking_updates: Cell::new(false),
        update_listeners: RefCell::new(Vec::new()),
    });

    let installed = installed::InstalledPage::new(shared.clone());
    stack.add_titled_with_icon(&installed.root, Some("installed"), "Installed", "view-list-symbolic");
    stack.add_titled_with_icon(
        &updates::page(shared.clone()),
        Some("updates"),
        "Updates",
        "software-update-available-symbolic",
    );
    stack.add_titled_with_icon(
        &leftovers::page(shared.clone()),
        Some("leftovers"),
        "Leftovers",
        "user-trash-symbolic",
    );

    let refresh = gtk::Button::from_icon_name("view-refresh-symbolic");
    refresh.set_tooltip_text(Some("Reload installed apps and check for updates"));
    let inst = installed.clone();
    refresh.connect_clicked(move |_| inst.reload());
    header.pack_start(&refresh);
    header.pack_end(&console.toggle);

    crate::log::line(format!("Unify Uninstall {}", self_update::VERSION));
    crate::log::line("");
    window.present();
    installed.reload();
    check_for_app_update(&shared, &banner, app);
}

/// Keep this app up to date. As an AppImage it downloads the new release by itself
/// and offers a restart; otherwise it links to the release.
fn check_for_app_update(shared: &Rc<Shared>, banner: &adw::Banner, app: &adw::Application) {
    let (shared, banner, app) = (shared.clone(), banner.clone(), app.clone());
    spawn(async move {
        let Some(release) = background(self_update::check).await else {
            return;
        };
        let release = Rc::new(release);
        let new_path: Rc<RefCell<Option<std::path::PathBuf>>> = Rc::default();
        let in_place = self_update::appimage_path().is_some() && release.appimage.is_some();

        {
            let (shared, release, new_path) = (shared.clone(), release.clone(), new_path.clone());
            banner.connect_button_clicked(move |b| {
                if let Some(path) = new_path.borrow().clone() {
                    match self_update::relaunch(&path) {
                        Ok(()) => app.quit(),
                        Err(e) => show_error(&shared.window, "Couldn't restart", &e.to_string()),
                    }
                } else if in_place {
                    install_update(&shared, b, &release, &new_path);
                } else {
                    if !crate::util::open_uri(&release.page) {
                        show_error(&shared.window, "Couldn't open your browser", &release.page);
                    }
                }
            });
        }
        if in_place {
            install_update(&shared, &banner, &release, &new_path);
        } else {
            banner.set_title(&format!("Unify Uninstall {} is available", release.version));
            banner.set_button_label(Some("Download"));
        }
        banner.set_revealed(true);
    });
}

fn install_update(
    shared: &Rc<Shared>,
    banner: &adw::Banner,
    release: &Rc<self_update::Release>,
    new_path: &Rc<RefCell<Option<std::path::PathBuf>>>,
) {
    let (shared, banner, release, new_path) = (shared.clone(), banner.clone(), release.clone(), new_path.clone());
    banner.set_title(&format!("Downloading Unify Uninstall {}…", release.version));
    banner.set_button_label(None);
    spawn(async move {
        let r = (*release).clone();
        match background(move || self_update::install(&r)).await {
            Ok(path) => {
                *new_path.borrow_mut() = Some(path);
                banner.set_title(&format!("Updated to {}. Restart to use it.", release.version));
                banner.set_button_label(Some("Restart"));
            }
            Err(e) => {
                banner.set_title(&format!("Couldn't update to {}: {e}", release.version));
                banner.set_button_label(Some("Try again"));
                let _ = &shared;
            }
        }
    });
}

/// Show an error with selectable, scrollable details.
pub fn show_error(parent: &impl IsA<gtk::Widget>, heading: &str, details: &str) {
    let dialog = adw::AlertDialog::new(Some(heading), None);
    let label = gtk::Label::builder()
        .label(details)
        .selectable(true)
        .wrap(true)
        .xalign(0.0)
        .css_classes(["monospace"])
        .build();
    let scroll = gtk::ScrolledWindow::builder()
        .child(&label)
        .min_content_height(80)
        .max_content_height(320)
        .propagate_natural_height(true)
        .build();
    dialog.set_extra_child(Some(&scroll));
    dialog.add_response("ok", "Close");
    dialog.present(Some(parent));
}

/// Run blocking work on a thread pool and get the result back on the main loop.
pub async fn background<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    gtk::gio::spawn_blocking(f)
        .await
        .unwrap_or_else(|e| std::panic::resume_unwind(e))
}

pub fn spawn(fut: impl std::future::Future<Output = ()> + 'static) {
    glib::spawn_future_local(fut);
}
