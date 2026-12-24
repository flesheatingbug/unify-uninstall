use super::{background, show_error, spawn, Shared};
use crate::leftovers::{self, Leftover};
use crate::util::{human_size, tilde};
use adw::prelude::*;
use gtk::gio;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

struct Item {
    check: gtk::CheckButton,
    row: adw::ActionRow,
    group: adw::PreferencesGroup,
    leftover: Leftover,
}

/// Move paths to the Trash. Returns one message per failure.
pub fn trash(paths: &[PathBuf]) -> Vec<String> {
    paths
        .iter()
        .filter_map(|p| match gio::File::for_path(p).trash(gio::Cancellable::NONE) {
            Ok(()) => {
                crate::log::line(format!("Moved {} to the Trash", tilde(p)));
                None
            }
            Err(e) => {
                let msg = format!("{}: {e}", tilde(p));
                crate::log::line(format!("✗ {msg}"));
                Some(msg)
            }
        })
        .collect()
}

pub fn page(shared: Rc<Shared>) -> gtk::Widget {
    let scan = gtk::Button::builder()
        .label("Scan for leftovers")
        .css_classes(["suggested-action", "pill"])
        .build();
    let remove = gtk::Button::builder()
        .label("Move selected to Trash")
        .css_classes(["destructive-action", "pill"])
        .sensitive(false)
        .build();
    let spinner = gtk::Spinner::new();
    let status = gtk::Label::builder().css_classes(["dim-label"]).build();
    let bar = gtk::Box::builder()
        .spacing(12)
        .margin_top(12)
        .halign(gtk::Align::Center)
        .build();
    bar.append(&scan);
    bar.append(&remove);
    bar.append(&spinner);
    bar.append(&status);

    let prefs = adw::PreferencesPage::new();
    prefs.set_vexpand(true);
    prefs.set_description(
        "Folders in ~/.config, ~/.local and ~/.cache that no installed app seems to own. \
         Everything goes to the Trash, so you can restore it.",
    );
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.append(&bar);
    root.append(&prefs);

    let items: Rc<RefCell<Vec<Item>>> = Rc::default();
    let groups: Rc<RefCell<Vec<adw::PreferencesGroup>>> = Rc::default();

    let update_remove = {
        let (items, remove) = (items.clone(), remove.clone());
        Rc::new(move || {
            let items = items.borrow();
            let sel: Vec<&Item> = items.iter().filter(|i| i.check.is_active()).collect();
            let size: u64 = sel.iter().map(|i| i.leftover.size).sum();
            remove.set_sensitive(!sel.is_empty());
            remove.set_label(&if sel.is_empty() {
                "Move selected to Trash".to_string()
            } else {
                format!("Move {} to Trash ({})", sel.len(), human_size(size))
            });
        })
    };

    {
        let (shared, items, groups, prefs, spinner, status, update_remove, scan2) = (
            shared.clone(),
            items.clone(),
            groups.clone(),
            prefs.clone(),
            spinner.clone(),
            status.clone(),
            update_remove.clone(),
            scan.clone(),
        );
        scan.connect_clicked(move |_| {
            let pkgs = shared.packages.borrow().clone();
            if pkgs.is_empty() {
                shared.toast("Still loading installed apps, try again in a moment");
                return;
            }
            let (items, groups, prefs, spinner, status, update_remove, scan) = (
                items.clone(),
                groups.clone(),
                prefs.clone(),
                spinner.clone(),
                status.clone(),
                update_remove.clone(),
                scan2.clone(),
            );
            let shared_w = Rc::downgrade(&shared);
            scan.set_sensitive(false);
            spinner.start();
            status.set_label("Scanning…");
            spawn(async move {
                let found = background(move || leftovers::scan(&pkgs)).await;
                for g in groups.borrow_mut().drain(..) {
                    prefs.remove(&g);
                }
                items.borrow_mut().clear();

                let likely = adw::PreferencesGroup::builder()
                    .title("Likely leftovers")
                    .description("Data from apps that are no longer installed.")
                    .build();
                let possible = adw::PreferencesGroup::builder()
                    .title("Possible leftovers")
                    .description("Couldn't match these to an installed app. Check before removing; some belong to the desktop or to tools outside a package manager.")
                    .build();
                for l in found.iter().cloned() {
                    let group = if l.likely { &likely } else { &possible };
                    let check = gtk::CheckButton::builder()
                        .active(l.likely)
                        .valign(gtk::Align::Center)
                        .build();
                    let row = adw::ActionRow::builder()
                        .title(tilde(&l.path))
                        .subtitle(format!("{} · {}", human_size(l.size), l.reason))
                        .use_markup(false)
                        .activatable_widget(&check)
                        .build();
                    row.add_prefix(&check);
                    let open = gtk::Button::builder()
                        .icon_name("folder-open-symbolic")
                        .tooltip_text("Open folder")
                        .valign(gtk::Align::Center)
                        .css_classes(["flat"])
                        .build();
                    let path = l.path.clone();
                    let sh = shared_w.clone();
                    open.connect_clicked(move |_| {
                        let path = path.clone();
                        let sh = sh.clone();
                        spawn(async move {
                            if let Err(e) = background(move || crate::util::show_in_file_manager(&path)).await {
                                if let Some(sh) = sh.upgrade() {
                                    sh.toast(&e);
                                }
                            }
                        });
                    });
                    row.add_suffix(&open);
                    let ur = update_remove.clone();
                    check.connect_toggled(move |_| ur());
                    group.add(&row);
                    items.borrow_mut().push(Item {
                        check,
                        row,
                        group: group.clone(),
                        leftover: l,
                    });
                }
                for g in [likely, possible] {
                    if items.borrow().iter().any(|i| i.group == g) {
                        prefs.add(&g);
                        groups.borrow_mut().push(g);
                    }
                }
                let total: u64 = found.iter().map(|l| l.size).sum();
                spinner.stop();
                scan.set_sensitive(true);
                status.set_label(&if found.is_empty() {
                    "Nothing left over. Nice and tidy.".to_string()
                } else {
                    format!("{} folders, {}", found.len(), human_size(total))
                });
                update_remove();
            });
        });
    }

    {
        let (shared, items, update_remove) = (shared.clone(), items.clone(), update_remove.clone());
        remove.connect_clicked(move |_| {
            let (shared, items, update_remove) = (shared.clone(), items.clone(), update_remove.clone());
            spawn(async move {
                let paths: Vec<PathBuf> = items
                    .borrow()
                    .iter()
                    .filter(|i| i.check.is_active())
                    .map(|i| i.leftover.path.clone())
                    .collect();
                let list = paths.iter().map(|p| tilde(p)).collect::<Vec<_>>().join("\n");
                let dialog = adw::AlertDialog::new(
                    Some(&format!("Move {} folder(s) to the Trash?", paths.len())),
                    Some(&list),
                );
                dialog.add_responses(&[("cancel", "Cancel"), ("trash", "Move to Trash")]);
                dialog.set_response_appearance("trash", adw::ResponseAppearance::Destructive);
                dialog.set_close_response("cancel");
                if dialog.choose_future(Some(&shared.window)).await != "trash" {
                    return;
                }
                let p2 = paths.clone();
                let errors = background(move || trash(&p2)).await;
                items.borrow_mut().retain(|i| {
                    let gone = i.check.is_active() && !i.leftover.path.exists();
                    if gone {
                        i.group.remove(&i.row);
                    }
                    !gone
                });
                update_remove();
                if errors.is_empty() {
                    shared.toast(&format!("Moved {} folder(s) to the Trash", paths.len()));
                } else {
                    show_error(&shared.window, "Some folders couldn't be trashed", &errors.join("\n"));
                }
            });
        });
    }

    root.upcast()
}
