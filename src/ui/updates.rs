//! Overview of pending updates per source, filled by the check that runs on
//! launch and on Refresh.

use super::{background, check_updates, show_error, spawn, Shared};
use crate::backends::{Outcome, UpdateGroup};
use adw::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

pub fn page(shared: Rc<Shared>) -> gtk::Widget {
    let check = gtk::Button::builder()
        .label("Check again")
        .css_classes(["pill"])
        .build();
    let spinner = gtk::Spinner::new();
    let status = gtk::Label::builder().css_classes(["dim-label"]).build();
    let bar = gtk::Box::builder()
        .spacing(12)
        .margin_top(12)
        .margin_start(12)
        .margin_end(12)
        .halign(gtk::Align::Center)
        .build();
    bar.append(&status);
    bar.append(&spinner);
    bar.append(&check);

    let prefs = adw::PreferencesPage::new();
    prefs.set_vexpand(true);
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.append(&bar);
    root.append(&prefs);

    let groups: Rc<RefCell<Vec<adw::PreferencesGroup>>> = Rc::default();
    let render = {
        let (shared_w, spinner, status, prefs, groups, check) = (
            Rc::downgrade(&shared),
            spinner.clone(),
            status.clone(),
            prefs.clone(),
            groups.clone(),
            check.clone(),
        );
        move || {
            let Some(shared) = shared_w.upgrade() else { return };
            let busy = shared.checking_updates.get();
            spinner.set_spinning(busy);
            check.set_sensitive(!busy);
            if busy {
                status.set_label("Checking every source for updates…");
                return;
            }
            for g in groups.borrow_mut().drain(..) {
                prefs.remove(&g);
            }
            let mut total = 0;
            for g in shared.update_groups.borrow().iter() {
                if let Some(group) = build_group(&shared, g, &mut total) {
                    prefs.add(&group);
                    groups.borrow_mut().push(group);
                }
            }
            status.set_label(&match total {
                0 => "Everything that can be checked is up to date.".to_string(),
                1 => "1 update available".to_string(),
                n => format!("{n} updates available"),
            });
        }
    };
    shared.on_updates(render);

    check.connect_clicked(move |_| {
        let shared = shared.clone();
        spawn(async move { check_updates(&shared).await });
    });
    root.upcast()
}

fn build_group(shared: &Rc<Shared>, g: &UpdateGroup, total: &mut usize) -> Option<adw::PreferencesGroup> {
    if matches!(&g.items, Some(items) if items.is_empty()) {
        return None;
    }
    let group = adw::PreferencesGroup::new();
    let title = match &g.items {
        Some(items) => {
            *total += items.len();
            format!("{} ({})", g.source.label(), items.len())
        }
        None => g.source.label().to_string(),
    };
    group.set_title(&title);
    if let Some(note) = &g.note {
        group.set_description(Some(note));
    }
    if let Some(cmd) = g.update_all.clone() {
        let btn = gtk::Button::builder()
            .label("Update all")
            .valign(gtk::Align::Center)
            .css_classes(["suggested-action"])
            .tooltip_text(cmd.display())
            .build();
        let shared = shared.clone();
        let source = g.source;
        btn.connect_clicked(move |b| {
            let (shared, cmd, b) = (shared.clone(), cmd.clone(), b.clone());
            b.set_sensitive(false);
            b.set_label("Updating…");
            spawn(async move {
                let c = cmd.clone();
                match background(move || c.execute()).await {
                    Ok(Outcome::OpenedInTerminal) => shared.toast("Opened in a terminal. Press Refresh when it's done."),
                    Ok(Outcome::Done) => {
                        shared.toast(&format!("{} is up to date", source.label()));
                        check_updates(&shared).await;
                        return;
                    }
                    Err(e) => show_error(&shared.window, &format!("Updating {} failed", source.label()), &e),
                }
                b.set_label("Update all");
                b.set_sensitive(true);
            });
        });
        group.set_header_suffix(Some(&btn));
    }
    for u in g.items.iter().flatten() {
        let sub = if u.current.is_empty() {
            format!("→ {}", u.new)
        } else {
            format!("{} → {}", u.current, u.new)
        };
        let row = adw::ActionRow::builder()
            .title(&u.name)
            .subtitle(sub)
            .use_markup(false)
            .build();
        group.add(&row);
    }
    Some(group)
}
