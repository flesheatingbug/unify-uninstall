mod installed;
mod leftovers;
mod updates;

use crate::backends::{self, Backend};
use crate::model::Package;
use adw::prelude::*;
use gtk::glib;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// State shared by all pages.
pub struct Shared {
    pub window: adw::ApplicationWindow,
    pub toasts: adw::ToastOverlay,
    pub backends: Arc<Vec<Box<dyn Backend>>>,
    pub packages: RefCell<Vec<Package>>,
}

impl Shared {
    pub fn toast(&self, text: &str) {
        self.toasts.add_toast(adw::Toast::new(text));
    }
}

pub fn build(app: &adw::Application) {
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
    toasts.set_child(Some(&stack));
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
    refresh.set_tooltip_text(Some("Reload installed apps"));
    let inst = installed.clone();
    refresh.connect_clicked(move |_| inst.reload());
    header.pack_start(&refresh);

    window.present();
    installed.reload();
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
