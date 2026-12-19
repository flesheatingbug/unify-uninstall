use super::{background, show_error, spawn, Shared};
use crate::backends::{backend_for, list_all, Outcome};
use crate::leftovers;
use crate::model::{Package, Source};
use crate::util::{human_size, tilde};
use adw::prelude::*;
use std::rc::{Rc, Weak};

const KINDS: [&str; 3] = ["Apps", "Installed by me", "Everything"];
const SORTS: [&str; 2] = ["Sort by name", "Sort by size"];

pub struct InstalledPage {
    pub root: gtk::Box,
    shared: Rc<Shared>,
    list: gtk::ListBox,
    stack: gtk::Stack,
    status: gtk::Label,
    search: gtk::SearchEntry,
    source: gtk::DropDown,
    kind: gtk::DropDown,
    sort: gtk::DropDown,
}

impl InstalledPage {
    pub fn new(shared: Rc<Shared>) -> Rc<Self> {
        let search = gtk::SearchEntry::builder()
            .placeholder_text("Search apps")
            .hexpand(true)
            .build();
        let mut source_names = vec!["All sources"];
        source_names.extend(Source::ALL.iter().map(|s| s.label()));
        let source = gtk::DropDown::from_strings(&source_names);
        let kind = gtk::DropDown::from_strings(&KINDS);
        kind.set_tooltip_text(Some(
            "Apps: things with a launcher\nInstalled by me: also command line tools you installed on purpose\nEverything: includes libraries and dependencies",
        ));
        let sort = gtk::DropDown::from_strings(&SORTS);

        let bar = gtk::Box::builder()
            .spacing(8)
            .margin_top(12)
            .margin_bottom(6)
            .margin_start(12)
            .margin_end(12)
            .build();
        bar.append(&search);
        bar.append(&source);
        bar.append(&kind);
        bar.append(&sort);

        let status = gtk::Label::builder()
            .xalign(0.0)
            .margin_start(14)
            .margin_top(6)
            .margin_bottom(6)
            .css_classes(["dim-label", "caption"])
            .build();

        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .valign(gtk::Align::Start)
            .margin_start(12)
            .margin_end(12)
            .margin_bottom(12)
            .build();
        let clamp = adw::Clamp::builder().maximum_size(1100).child(&list).build();
        clamp.set_margin_top(6);
        let scroll = gtk::ScrolledWindow::builder()
            .child(&clamp)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();

        let spinner = gtk::Spinner::builder().spinning(true).width_request(32).height_request(32).build();
        let loading = adw::StatusPage::builder()
            .title("Looking for installed apps…")
            .child(&spinner)
            .build();
        let empty = adw::StatusPage::builder()
            .icon_name("edit-find-symbolic")
            .title("Nothing matches")
            .build();

        let stack = gtk::Stack::new();
        stack.add_named(&loading, Some("loading"));
        stack.add_named(&scroll, Some("list"));
        stack.add_named(&empty, Some("empty"));

        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&bar);
        root.append(&stack);
        root.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        root.append(&status);

        let page = Rc::new(InstalledPage {
            root,
            shared,
            list,
            stack,
            status,
            search,
            source,
            kind,
            sort,
        });
        page.connect();
        page
    }

    fn connect(self: &Rc<Self>) {
        let weak: Weak<Self> = Rc::downgrade(self);
        let w = weak.clone();
        self.list.set_filter_func(move |row| {
            let Some(page) = w.upgrade() else { return true };
            let pkgs = page.shared.packages.borrow();
            row_index(row)
                .and_then(|i| pkgs.get(i))
                .is_some_and(|p| page.matches(p))
        });
        let w = weak.clone();
        self.list.set_sort_func(move |a, b| {
            let Some(page) = w.upgrade() else { return gtk::Ordering::Equal };
            let pkgs = page.shared.packages.borrow();
            let (Some(pa), Some(pb)) = (
                row_index(a).and_then(|i| pkgs.get(i)),
                row_index(b).and_then(|i| pkgs.get(i)),
            ) else {
                return gtk::Ordering::Equal;
            };
            let ord = if page.sort.selected() == 1 {
                pb.size.unwrap_or(0).cmp(&pa.size.unwrap_or(0))
            } else {
                pa.name.to_lowercase().cmp(&pb.name.to_lowercase())
            };
            ord.into()
        });

        let w = weak.clone();
        self.search.connect_search_changed(move |_| {
            if let Some(p) = w.upgrade() {
                p.refilter();
            }
        });
        for dd in [&self.source, &self.kind] {
            let w = weak.clone();
            dd.connect_selected_notify(move |_| {
                if let Some(p) = w.upgrade() {
                    p.refilter();
                }
            });
        }
        let w = weak;
        self.sort.connect_selected_notify(move |_| {
            if let Some(p) = w.upgrade() {
                p.list.invalidate_sort();
            }
        });
    }

    fn matches(&self, p: &Package) -> bool {
        if p.removed {
            return false;
        }
        let src = self.source.selected() as usize;
        if src > 0 && Source::ALL.get(src - 1) != Some(&p.source) {
            return false;
        }
        let kind_ok = match self.kind.selected() {
            0 => p.is_app,
            1 => p.is_app || p.explicit,
            _ => true,
        };
        if !kind_ok {
            return false;
        }
        let q = self.search.text().to_lowercase();
        q.is_empty()
            || p.name.to_lowercase().contains(&q)
            || p.id.to_lowercase().contains(&q)
            || p.description.to_lowercase().contains(&q)
    }

    fn refilter(&self) {
        self.list.invalidate_filter();
        self.update_status();
    }

    fn update_status(&self) {
        let pkgs = self.shared.packages.borrow();
        let shown: Vec<&Package> = pkgs.iter().filter(|p| self.matches(p)).collect();
        let total: u64 = shown.iter().filter_map(|p| p.size).sum();
        self.status.set_label(&format!(
            "{} shown · {} on disk · {} packages in total",
            shown.len(),
            human_size(total),
            pkgs.iter().filter(|p| !p.removed).count()
        ));
        if self.stack.visible_child_name().as_deref() != Some("loading") {
            self.stack.set_visible_child_name(if shown.is_empty() { "empty" } else { "list" });
        }
    }

    pub fn reload(self: &Rc<Self>) {
        self.stack.set_visible_child_name("loading");
        self.status.set_label("");
        let page = self.clone();
        spawn(async move {
            let backends = page.shared.backends.clone();
            let pkgs = background(move || list_all(&backends)).await;
            page.populate(pkgs);
        });
    }

    fn populate(self: &Rc<Self>, pkgs: Vec<Package>) {
        while let Some(row) = self.list.first_child() {
            self.list.remove(&row);
        }
        for (i, p) in pkgs.iter().enumerate() {
            self.list.append(&self.make_row(i, p));
        }
        *self.shared.packages.borrow_mut() = pkgs;
        self.stack.set_visible_child_name("list");
        self.list.invalidate_filter();
        self.list.invalidate_sort();
        self.update_status();
    }

    fn make_row(self: &Rc<Self>, idx: usize, p: &Package) -> adw::ActionRow {
        let mut sub = vec![p.source.label().to_string()];
        if !p.version.is_empty() {
            sub.push(p.version.clone());
        }
        if let Some(s) = p.size {
            sub.push(human_size(s));
        }
        if p.name != p.id && p.source != Source::AppImage {
            sub.push(p.id.clone());
        }
        let row = adw::ActionRow::builder()
            .title(&p.name)
            .subtitle(sub.join(" · "))
            .use_markup(false)
            .title_lines(1)
            .subtitle_lines(1)
            .build();
        row.set_widget_name(&idx.to_string());
        if !p.description.is_empty() {
            row.set_tooltip_text(Some(&p.description));
        }
        let icon = gtk::Image::builder().pixel_size(32).build();
        let theme = gtk::IconTheme::for_display(&row.display());
        match &p.icon {
            Some(i) if i.starts_with('/') => icon.set_from_file(Some(i)),
            Some(i) if theme.has_icon(i) => icon.set_icon_name(Some(i)),
            _ => icon.set_icon_name(Some(if p.is_app {
                "application-x-executable"
            } else {
                "package-x-generic"
            })),
        }
        row.add_prefix(&icon);

        let btn = gtk::Button::builder()
            .label("Uninstall")
            .valign(gtk::Align::Center)
            .css_classes(["destructive-action", "flat"])
            .build();
        let page = Rc::downgrade(self);
        let r = row.clone();
        btn.connect_clicked(move |_| {
            if let Some(page) = page.upgrade() {
                page.uninstall(idx, r.clone());
            }
        });
        row.add_suffix(&btn);
        row
    }

    fn uninstall(self: &Rc<Self>, idx: usize, row: adw::ActionRow) {
        let Some(pkg) = self.shared.packages.borrow().get(idx).cloned() else { return };
        let page = self.clone();
        spawn(async move {
            let shared = page.shared.clone();
            let backends = shared.backends.clone();
            let p = pkg.clone();
            let (cmd, extra) = background(move || {
                let b = backend_for(&backends, p.source).expect("backend for listed package");
                (b.remove(&p), b.preview_remove(&p))
            })
            .await;

            let mut body = format!("Source: {}\nCommand: {}", pkg.source.label(), cmd.display());
            if cmd.root {
                body.push_str("\n\nYou'll be asked for your password.");
            }
            let dialog = adw::AlertDialog::new(Some(&format!("Uninstall {}?", pkg.name)), Some(&body));
            if let Some(extra) = extra.filter(|e| !e.is_empty()) {
                let label = gtk::Label::builder()
                    .label(format!("Also removes {} unneeded package(s):\n{}", extra.len(), extra.join(", ")))
                    .wrap(true)
                    .xalign(0.0)
                    .css_classes(["caption"])
                    .build();
                dialog.set_extra_child(Some(&label));
            }
            dialog.add_responses(&[("cancel", "Cancel"), ("remove", "Uninstall")]);
            dialog.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
            dialog.set_default_response(Some("cancel"));
            dialog.set_close_response("cancel");
            if dialog.choose_future(Some(&shared.window)).await != "remove" {
                return;
            }

            row.set_sensitive(false);
            let c = cmd.clone();
            match background(move || c.execute()).await {
                Ok(Outcome::OpenedInTerminal) => {
                    row.set_sensitive(true);
                    shared.toast("Opened in a terminal. Reload when it's done.");
                }
                Ok(Outcome::Done) => {
                    if let Some(p) = shared.packages.borrow_mut().get_mut(idx) {
                        p.removed = true;
                    }
                    page.list.remove(&row);
                    page.update_status();
                    shared.toast(&format!("Uninstalled {}", pkg.name));
                    offer_leftovers(&shared, pkg).await;
                }
                Err(e) => {
                    row.set_sensitive(true);
                    show_error(&shared.window, &format!("Couldn't uninstall {}", pkg.name), &e);
                }
            }
        });
    }
}

fn row_index(row: &gtk::ListBoxRow) -> Option<usize> {
    row.widget_name().parse().ok()
}

/// After an uninstall, offer to trash the settings and cache it left behind.
async fn offer_leftovers(shared: &Rc<Shared>, pkg: Package) {
    let remaining = shared.packages.borrow().clone();
    let found = background(move || leftovers::for_package(&pkg, &remaining)).await;
    if found.is_empty() {
        return;
    }
    let total: u64 = found.iter().map(|l| l.size).sum();
    let dialog = adw::AlertDialog::new(
        Some("Remove leftover files?"),
        Some(&format!("These folders were left behind ({}). They'll go to the Trash.", human_size(total))),
    );
    let bx = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let checks: Vec<(gtk::CheckButton, std::path::PathBuf)> = found
        .iter()
        .map(|l| {
            let c = gtk::CheckButton::with_label(&format!("{}  ({})", tilde(&l.path), human_size(l.size)));
            c.set_active(true);
            bx.append(&c);
            (c, l.path.clone())
        })
        .collect();
    dialog.set_extra_child(Some(&bx));
    dialog.add_responses(&[("keep", "Keep"), ("trash", "Move to Trash")]);
    dialog.set_response_appearance("trash", adw::ResponseAppearance::Destructive);
    dialog.set_close_response("keep");
    if dialog.choose_future(Some(&shared.window)).await != "trash" {
        return;
    }
    let paths: Vec<_> = checks.into_iter().filter(|(c, _)| c.is_active()).map(|(_, p)| p).collect();
    let errors = super::leftovers::trash(&paths);
    if errors.is_empty() {
        shared.toast(&format!("Moved {} folder(s) to the Trash", paths.len()));
    } else {
        show_error(&shared.window, "Some folders couldn't be trashed", &errors.join("\n"));
    }
}
