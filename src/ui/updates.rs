use super::{background, show_error, spawn, Shared};
use crate::backends::{updates_all, Outcome, UpdateGroup};
use adw::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

pub fn page(shared: Rc<Shared>) -> gtk::Widget {
    let check = gtk::Button::builder()
        .label("Check for updates")
        .css_classes(["suggested-action", "pill"])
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
    bar.append(&check);
    bar.append(&spinner);
    bar.append(&status);

    let prefs = adw::PreferencesPage::new();
    prefs.set_vexpand(true);
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.append(&bar);
    root.append(&prefs);

    let groups: Rc<RefCell<Vec<adw::PreferencesGroup>>> = Rc::default();
    let check2 = check.clone();
    check.connect_clicked(move |_| {
        let (shared, spinner, status, prefs, groups, check) =
            (shared.clone(), spinner.clone(), status.clone(), prefs.clone(), groups.clone(), check2.clone());
        check.set_sensitive(false);
        spinner.start();
        status.set_label("Checking every source, this can take a minute…");
        spawn(async move {
            let backends = shared.backends.clone();
            let result = background(move || updates_all(&backends)).await;
            for g in groups.borrow_mut().drain(..) {
                prefs.remove(&g);
            }
            let mut total = 0;
            for g in result {
                if let Some(group) = build_group(&shared, g, &mut total) {
                    prefs.add(&group);
                    groups.borrow_mut().push(group);
                }
            }
            spinner.stop();
            check.set_sensitive(true);
            status.set_label(&match total {
                0 => "Everything that can be checked is up to date.".to_string(),
                1 => "1 update available".to_string(),
                n => format!("{n} updates available"),
            });
        });
    });
    root.upcast()
}

fn build_group(shared: &Rc<Shared>, g: UpdateGroup, total: &mut usize) -> Option<adw::PreferencesGroup> {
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
            .tooltip_text(cmd.display())
            .build();
        let shared = shared.clone();
        let source = g.source;
        btn.connect_clicked(move |b| {
            let (shared, cmd, b) = (shared.clone(), cmd.clone(), b.clone());
            b.set_sensitive(false);
            spawn(async move {
                let c = cmd.clone();
                match background(move || c.execute()).await {
                    Ok(Outcome::OpenedInTerminal) => shared.toast("Opened in a terminal"),
                    Ok(Outcome::Done) => {
                        shared.toast(&format!("{} is up to date", source.label()));
                        b.set_label("Updated");
                        return;
                    }
                    Err(e) => show_error(&shared.window, &format!("Updating {} failed", source.label()), &e),
                }
                b.set_sensitive(true);
            });
        });
        group.set_header_suffix(Some(&btn));
    }
    for u in g.items.unwrap_or_default() {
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
