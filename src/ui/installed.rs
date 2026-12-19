use super::{background, check_updates, show_error, spawn, Shared};
use crate::backends::{backend_for, list_all, Outcome};
use crate::leftovers;
use crate::model::{Package, Source};
use crate::util::{ago, human_size, tilde};
use adw::prelude::*;
use gtk::{gio, glib};
use std::cmp::Ordering;
use std::rc::{Rc, Weak};

const KINDS: [&str; 4] = ["Apps", "Installed by me", "Everything", "Updates available"];

pub struct InstalledPage {
    pub root: gtk::Box,
    shared: Rc<Shared>,
    store: gio::ListStore,
    filter: gtk::CustomFilter,
    filtered: gtk::FilterListModel,
    view: gtk::ColumnView,
    stack: gtk::Stack,
    status: gtk::Label,
    search: gtk::SearchEntry,
    source: gtk::DropDown,
    kind: gtk::DropDown,
}

fn index_of(obj: &glib::Object) -> usize {
    *obj.downcast_ref::<glib::BoxedAnyObject>()
        .expect("list items are BoxedAnyObject")
        .borrow::<usize>()
}

/// Largest/newest first; unknown values after known ones.
fn desc_opt<T: Ord>(a: Option<T>, b: Option<T>) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => b.cmp(&a),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// Unknown values sort after known ones.
fn cmp_opt<T: Ord>(a: Option<T>, b: Option<T>) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

impl InstalledPage {
    pub fn new(shared: Rc<Shared>) -> Rc<Self> {
        let search = gtk::SearchEntry::builder()
            .placeholder_text("Search apps")
            .hexpand(true)
            .build();
        let mut source_names = vec!["All types"];
        source_names.extend(Source::ALL.iter().map(|s| s.label()));
        let source = gtk::DropDown::from_strings(&source_names);
        let kind = gtk::DropDown::from_strings(&KINDS);
        kind.set_tooltip_text(Some(
            "Apps: things with a launcher\nInstalled by me: also command line tools you installed on purpose\nEverything: includes libraries and dependencies",
        ));

        let bar = gtk::Box::builder()
            .spacing(8)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .build();
        bar.append(&search);
        bar.append(&source);
        bar.append(&kind);

        let status = gtk::Label::builder()
            .xalign(0.0)
            .margin_start(14)
            .margin_top(6)
            .margin_bottom(6)
            .css_classes(["dim-label", "caption"])
            .build();

        let store = gio::ListStore::new::<glib::BoxedAnyObject>();
        let filter = gtk::CustomFilter::new(|_| true);
        let filtered = gtk::FilterListModel::new(Some(store.clone()), Some(filter.clone()));
        let view = gtk::ColumnView::builder()
            .show_row_separators(true)
            .reorderable(false)
            .css_classes(["data-table"])
            .build();
        let sorted = gtk::SortListModel::new(Some(filtered.clone()), view.sorter());
        view.set_model(Some(&gtk::NoSelection::new(Some(sorted))));

        let scroll = gtk::ScrolledWindow::builder()
            .child(&view)
            .vexpand(true)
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
        root.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        root.append(&stack);
        root.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        root.append(&status);

        let page = Rc::new(InstalledPage {
            root,
            shared,
            store,
            filter,
            filtered,
            view,
            stack,
            status,
            search,
            source,
            kind,
        });
        page.build_columns();
        page.connect();
        page
    }

    fn pkg_at<R>(&self, obj: &glib::Object, f: impl FnOnce(&Package) -> R) -> Option<R> {
        let pkgs = self.shared.packages.borrow();
        pkgs.get(index_of(obj)).map(f)
    }

    fn sorter(self: &Rc<Self>, key: impl Fn(&Package, &Package) -> Ordering + 'static) -> gtk::CustomSorter {
        let w = Rc::downgrade(self);
        gtk::CustomSorter::new(move |a, b| {
            let Some(page) = w.upgrade() else { return gtk::Ordering::Equal };
            let pkgs = page.shared.packages.borrow();
            match (pkgs.get(index_of(a)), pkgs.get(index_of(b))) {
                (Some(a), Some(b)) => key(a, b)
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                    .into(),
                _ => gtk::Ordering::Equal,
            }
        })
    }

    /// A column showing one line of text from each package.
    fn text_column(
        self: &Rc<Self>,
        title: &str,
        xalign: f32,
        text: impl Fn(&Package) -> String + 'static,
        sort: impl Fn(&Package, &Package) -> Ordering + 'static,
    ) -> gtk::ColumnViewColumn {
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().expect("ListItem");
            item.set_child(Some(&gtk::Label::builder().xalign(xalign).margin_start(6).margin_end(6).build()));
        });
        let w = Rc::downgrade(self);
        factory.connect_bind(move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().expect("ListItem");
            let (Some(page), Some(obj), Some(label)) =
                (w.upgrade(), item.item(), item.child().and_downcast::<gtk::Label>())
            else {
                return;
            };
            label.set_label(&page.pkg_at(&obj, &text).unwrap_or_default());
        });
        let col = gtk::ColumnViewColumn::new(Some(title), Some(factory));
        col.set_sorter(Some(&self.sorter(sort)));
        col
    }

    fn build_columns(self: &Rc<Self>) {
        // Name: icon, name and a dim second line with version and package id.
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(|_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().expect("ListItem");
            let icon = gtk::Image::builder().pixel_size(32).build();
            let name = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
            let sub = gtk::Label::builder()
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .css_classes(["dim-label", "caption"])
                .build();
            let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
            text.set_valign(gtk::Align::Center);
            text.append(&name);
            text.append(&sub);
            let row = gtk::Box::builder().spacing(10).margin_top(4).margin_bottom(4).margin_start(6).build();
            row.append(&icon);
            row.append(&text);
            item.set_child(Some(&row));
        });
        let w = Rc::downgrade(self);
        factory.connect_bind(move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().expect("ListItem");
            let (Some(page), Some(obj), Some(row)) = (w.upgrade(), item.item(), item.child()) else {
                return;
            };
            let icon = row.first_child().and_downcast::<gtk::Image>().expect("icon");
            let text = row.last_child().expect("text");
            let name = text.first_child().and_downcast::<gtk::Label>().expect("name");
            let sub = text.last_child().and_downcast::<gtk::Label>().expect("sub");
            page.pkg_at(&obj, |p| {
                name.set_label(&p.name);
                let mut s = vec![];
                if !p.version.is_empty() {
                    s.push(p.version.clone());
                }
                if p.name != p.id && p.source != Source::AppImage {
                    s.push(p.id.clone());
                }
                sub.set_label(&s.join(" · "));
                row.set_tooltip_text(Some(&p.description).filter(|d| !d.is_empty()).map(|s| s.as_str()));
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
            });
        });
        let name_col = gtk::ColumnViewColumn::new(Some("Name"), Some(factory));
        name_col.set_expand(true);
        name_col.set_resizable(true);
        name_col.set_sorter(Some(&self.sorter(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()))));
        self.view.append_column(&name_col);

        self.view.append_column(&self.text_column(
            "Size",
            1.0,
            |p| p.size.map(human_size).unwrap_or_default(),
            // Biggest first when clicked once.
            |a, b| desc_opt(a.size, b.size),
        ));
        self.view.append_column(&self.text_column(
            "Type",
            0.0,
            |p| p.source.label().to_string(),
            |a, b| a.source.label().cmp(b.source.label()),
        ));
        self.view.append_column(&self.text_column(
            "Installed",
            0.0,
            |p| p.installed.map(ago).unwrap_or_default(),
            |a, b| desc_opt(a.installed, b.installed),
        ));
        let used = self.text_column(
            "Last used",
            0.0,
            |p| p.last_used.map(ago).unwrap_or_default(),
            |a, b| cmp_opt(a.last_used, b.last_used),
        );
        self.view.append_column(&used);

        // Used by: what depends on this package.
        let factory = gtk::SignalListItemFactory::new();
        let w = Rc::downgrade(self);
        factory.connect_setup(move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().expect("ListItem");
            let btn = gtk::Button::builder()
                .label("Show")
                .valign(gtk::Align::Center)
                .halign(gtk::Align::Start)
                .css_classes(["flat"])
                .tooltip_text("See which apps and packages need this")
                .build();
            item.set_child(Some(&btn));
            let w = w.clone();
            let it = item.clone();
            btn.connect_clicked(move |_| {
                if let (Some(page), Some(obj)) = (w.upgrade(), it.item()) {
                    page.show_used_by(index_of(&obj));
                }
            });
        });
        let used_by = gtk::ColumnViewColumn::new(Some("Used by"), Some(factory));
        self.view.append_column(&used_by);

        // Actions: Update (only when there is one) and Uninstall.
        let factory = gtk::SignalListItemFactory::new();
        let w = Rc::downgrade(self);
        factory.connect_setup(move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().expect("ListItem");
            let update = gtk::Button::builder()
                .label("Update")
                .valign(gtk::Align::Center)
                .css_classes(["suggested-action"])
                .build();
            let remove = gtk::Button::builder().label("Uninstall").valign(gtk::Align::Center).build();
            let bx = gtk::Box::builder().spacing(6).halign(gtk::Align::End).margin_end(6).build();
            bx.append(&update);
            bx.append(&remove);
            item.set_child(Some(&bx));
            let w1 = w.clone();
            let it = item.clone();
            update.connect_clicked(move |b| {
                if let (Some(page), Some(obj)) = (w1.upgrade(), it.item()) {
                    page.update(index_of(&obj), b.clone());
                }
            });
            let w2 = w.clone();
            let it = item.clone();
            remove.connect_clicked(move |b| {
                if let (Some(page), Some(obj)) = (w2.upgrade(), it.item()) {
                    page.uninstall(index_of(&obj), b.clone());
                }
            });
        });
        let w = Rc::downgrade(self);
        factory.connect_bind(move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().expect("ListItem");
            let (Some(page), Some(obj), Some(bx)) = (w.upgrade(), item.item(), item.child()) else {
                return;
            };
            let update = bx.first_child().and_downcast::<gtk::Button>().expect("update");
            let remove = bx.last_child().and_downcast::<gtk::Button>().expect("remove");
            remove.set_sensitive(true);
            update.set_sensitive(true);
            page.pkg_at(&obj, |p| {
                update.set_visible(p.update.is_some());
                if let Some(v) = &p.update {
                    update.set_tooltip_text(Some(&match p.source {
                        Source::Pacman => format!(
                            "{} → {v}\nArch updates all repository packages together, so this runs a full system update.",
                            p.version
                        ),
                        _ => format!("{} → {v}", p.version),
                    }));
                }
            });
        });
        let actions = gtk::ColumnViewColumn::new(None, Some(factory));
        actions.set_fixed_width(200);
        self.view.append_column(&actions);

        self.view.sort_by_column(Some(&name_col), gtk::SortType::Ascending);
        // Jump back to the top when the order changes, instead of keeping the
        // old row in view somewhere in the middle.
        if let Some(sorter) = self.view.sorter() {
            let w = Rc::downgrade(self);
            sorter.connect_changed(move |_, _| {
                if let Some(page) = w.upgrade() {
                    page.scroll_to_top();
                }
            });
        }
    }

    fn connect(self: &Rc<Self>) {
        let weak: Weak<Self> = Rc::downgrade(self);
        let w = weak.clone();
        self.filter.set_filter_func(move |obj| {
            let Some(page) = w.upgrade() else { return true };
            page.pkg_at(obj, |p| page.matches(p)).unwrap_or(false)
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
        // When an update check finishes, show the Update buttons.
        let w = weak;
        self.shared.on_updates(move || {
            if let Some(p) = w.upgrade() {
                p.refresh_rows();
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
            2 => true,
            _ => p.update.is_some(),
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

    fn scroll_to_top(&self) {
        let view = self.view.clone();
        // After the model has re-sorted.
        glib::idle_add_local_once(move || {
            if view.model().is_some_and(|m| m.n_items() > 0) {
                view.scroll_to(0, None, gtk::ListScrollFlags::NONE, None);
            }
        });
    }

    fn refilter(&self) {
        self.filter.changed(gtk::FilterChange::Different);
        self.update_status();
    }

    /// Re-bind every row (after removals or an update check).
    fn refresh_rows(&self) {
        // Fresh item objects make the view bind every visible row again;
        // items_changed with the same objects doesn't.
        let n = self.store.n_items();
        let items: Vec<glib::BoxedAnyObject> = (0..n as usize).map(glib::BoxedAnyObject::new).collect();
        self.store.splice(0, n, &items);
        self.refilter();
    }

    fn update_status(&self) {
        let pkgs = self.shared.packages.borrow();
        let shown: Vec<&Package> = pkgs.iter().filter(|p| self.matches(p)).collect();
        let total: u64 = shown.iter().filter_map(|p| p.size).sum();
        let updates = pkgs.iter().filter(|p| !p.removed && p.update.is_some()).count();
        let mut text = format!(
            "{} shown · {} on disk · {} packages in total",
            shown.len(),
            human_size(total),
            pkgs.iter().filter(|p| !p.removed).count()
        );
        if self.shared.checking_updates.get() {
            text.push_str(" · checking for updates…");
        } else if updates > 0 {
            text.push_str(&format!(" · {updates} update{} available", if updates == 1 { "" } else { "s" }));
        }
        self.status.set_label(&text);
        if self.stack.visible_child_name().as_deref() != Some("loading") {
            self.stack.set_visible_child_name(if shown.is_empty() { "empty" } else { "list" });
        }
    }

    /// Reload the list of installed packages, then check for updates.
    pub fn reload(self: &Rc<Self>) {
        self.stack.set_visible_child_name("loading");
        self.status.set_label("");
        let page = self.clone();
        spawn(async move {
            let backends = page.shared.backends.clone();
            let pkgs = background(move || list_all(&backends)).await;
            page.populate(pkgs);
            check_updates(&page.shared).await;
        });
    }

    fn populate(&self, pkgs: Vec<Package>) {
        let n = pkgs.len();
        *self.shared.packages.borrow_mut() = pkgs;
        let items: Vec<glib::BoxedAnyObject> = (0..n).map(glib::BoxedAnyObject::new).collect();
        self.store.splice(0, self.store.n_items(), &items);
        self.stack.set_visible_child_name("list");
        self.refilter();
        let _ = &self.filtered;
    }

    /// Explain what needs this package, e.g. which apps use Java.
    fn show_used_by(self: &Rc<Self>, idx: usize) {
        let Some(pkg) = self.shared.packages.borrow().get(idx).cloned() else { return };
        let shared = self.shared.clone();
        spawn(async move {
            let backends = shared.backends.clone();
            let p = pkg.clone();
            let (info, sources) = background(move || {
                let b = backend_for(&backends, p.source).expect("backend for listed package");
                (b.used_by(&p), b.sources().to_vec())
            })
            .await;

            // Turn package ids into the names people know, apps first.
            let lookup = |ids: &[String]| -> (Vec<String>, Vec<String>) {
                let pkgs = shared.packages.borrow();
                let mut apps = Vec::new();
                let mut others = Vec::new();
                for id in ids {
                    match pkgs.iter().find(|p| !p.removed && &p.id == id && sources.contains(&p.source)) {
                        Some(p) if p.is_app => apps.push(if p.name == p.id {
                            p.name.clone()
                        } else {
                            format!("{} ({})", p.name, p.id)
                        }),
                        _ => others.push(id.clone()),
                    }
                }
                apps.sort_by_key(|a| a.to_lowercase());
                (apps, others)
            };

            let dialog = adw::AlertDialog::new(Some(&format!("What uses {}?", pkg.name)), None);
            dialog.add_response("close", "Close");
            let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
            let section = |title: &str, items: &[String], body: &gtk::Box| {
                if items.is_empty() {
                    return;
                }
                body.append(
                    &gtk::Label::builder()
                        .label(format!("{title} ({})", items.len()))
                        .xalign(0.0)
                        .css_classes(["heading"])
                        .build(),
                );
                body.append(
                    &gtk::Label::builder()
                        .label(items.join("\n"))
                        .xalign(0.0)
                        .wrap(true)
                        .build(),
                );
            };
            match info {
                None => dialog.set_body(&format!("{} can't tell what depends on this.", pkg.source.label())),
                Some(u) => {
                    let mut needed: Vec<String> = u.direct.clone();
                    needed.extend(u.indirect.iter().cloned());
                    let (apps, _) = lookup(&needed);
                    let (_, direct_other) = lookup(&u.direct);
                    let (_, indirect_other) = lookup(&u.indirect);
                    let (opt_apps, opt_other) = lookup(&u.optional);
                    let mut body = if apps.is_empty() {
                        String::new()
                    } else {
                        format!(
                            "{} {} need{} it. Removing it would break {}.",
                            apps.len(),
                            if apps.len() == 1 { "app" } else { "apps" },
                            if apps.len() == 1 { "s" } else { "" },
                            if apps.len() == 1 { "it" } else { "them" }
                        )
                    };
                    if let Some(n) = &u.note {
                        if !body.is_empty() {
                            body.push_str("\n\n");
                        }
                        body.push_str(n);
                    }
                    dialog.set_body(&body);
                    section("Apps that need it", &apps, &content);
                    section("Packages that need it directly", &direct_other, &content);
                    section("Packages that need it through others", &indirect_other, &content);
                    let mut optional = opt_apps;
                    optional.extend(opt_other);
                    section("Works better with it (optional)", &optional, &content);
                }
            }
            if content.first_child().is_some() {
                let scroll = gtk::ScrolledWindow::builder()
                    .child(&content)
                    .hscrollbar_policy(gtk::PolicyType::Never)
                    .max_content_height(380)
                    .propagate_natural_height(true)
                    .build();
                dialog.set_extra_child(Some(&scroll));
            }
            dialog.present(Some(&shared.window));
        });
    }

    fn update(self: &Rc<Self>, idx: usize, button: gtk::Button) {
        let Some(pkg) = self.shared.packages.borrow().get(idx).cloned() else { return };
        let page = self.clone();
        spawn(async move {
            let shared = page.shared.clone();
            let backends = shared.backends.clone();
            let p = pkg.clone();
            let Some(cmd) = background(move || backend_for(&backends, p.source).and_then(|b| b.update_one(&p))).await
            else {
                return;
            };
            if pkg.source == Source::Pacman {
                let others = shared
                    .packages
                    .borrow()
                    .iter()
                    .filter(|p| p.source == Source::Pacman && p.update.is_some())
                    .count();
                let dialog = adw::AlertDialog::new(
                    Some("Update the whole system?"),
                    Some(&format!(
                        "Arch can't safely update one package on its own, so this installs all {others} \
                         repository updates together (pacman -Syu)."
                    )),
                );
                dialog.add_responses(&[("cancel", "Cancel"), ("update", "Update everything")]);
                dialog.set_response_appearance("update", adw::ResponseAppearance::Suggested);
                dialog.set_close_response("cancel");
                if dialog.choose_future(Some(&shared.window)).await != "update" {
                    return;
                }
            }
            button.set_sensitive(false);
            button.set_label("Updating…");
            let c = cmd.clone();
            let result = background(move || c.execute()).await;
            button.set_label("Update");
            button.set_sensitive(true);
            match result {
                Ok(Outcome::OpenedInTerminal) => shared.toast("Opened in a terminal. Press Refresh when it's done."),
                Ok(Outcome::Done) => {
                    {
                        let mut pkgs = shared.packages.borrow_mut();
                        for p in pkgs.iter_mut() {
                            let same = p.source == pkg.source && p.id == pkg.id;
                            let whole_system = pkg.source == Source::Pacman && p.source == Source::Pacman;
                            if same || whole_system {
                                if let Some(v) = p.update.take() {
                                    p.version = v;
                                }
                            }
                        }
                    }
                    shared.toast(&format!("Updated {}", pkg.name));
                    shared.notify_updates();
                }
                Err(e) => show_error(&shared.window, &format!("Couldn't update {}", pkg.name), &e),
            }
        });
    }

    fn uninstall(self: &Rc<Self>, idx: usize, button: gtk::Button) {
        let Some(pkg) = self.shared.packages.borrow().get(idx).cloned() else { return };
        let page = self.clone();
        spawn(async move {
            let shared = page.shared.clone();
            let backends = shared.backends.clone();
            let p = pkg.clone();
            let (cmd, extra, warnings) = background(move || {
                let b = backend_for(&backends, p.source).expect("backend for listed package");
                (b.remove(&p), b.preview_remove(&p), b.system_warning(&p))
            })
            .await;

            let mut body = format!("Source: {}\nCommand: {}", pkg.source.label(), cmd.display());
            if cmd.root {
                body.push_str("\n\nYou may be asked for your password (once per session).");
            }
            let heading = if warnings.is_empty() {
                format!("Uninstall {}?", pkg.name)
            } else {
                format!("{} may be needed by your system", pkg.name)
            };
            let dialog = adw::AlertDialog::new(Some(&heading), Some(&body));
            let extra_box = gtk::Box::new(gtk::Orientation::Vertical, 10);
            if !warnings.is_empty() {
                let warn = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                warn.append(
                    &gtk::Image::builder()
                        .icon_name("dialog-warning-symbolic")
                        .pixel_size(24)
                        .valign(gtk::Align::Start)
                        .css_classes(["error"])
                        .build(),
                );
                let text = warnings.iter().map(|w| format!("• {w}")).collect::<Vec<_>>().join("\n");
                warn.append(
                    &gtk::Label::builder()
                        .label(format!("Removing it could break your system.\n{text}"))
                        .wrap(true)
                        .xalign(0.0)
                        .css_classes(["error"])
                        .build(),
                );
                extra_box.append(&warn);
            }
            if let Some(extra) = extra.filter(|e| !e.is_empty()) {
                extra_box.append(
                    &gtk::Label::builder()
                        .label(format!("Also removes {} unneeded package(s):\n{}", extra.len(), extra.join(", ")))
                        .wrap(true)
                        .xalign(0.0)
                        .css_classes(["caption"])
                        .build(),
                );
            }
            dialog.add_responses(&[("cancel", "Cancel"), ("remove", "Uninstall")]);
            dialog.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
            dialog.set_default_response(Some("cancel"));
            dialog.set_close_response("cancel");
            if !warnings.is_empty() {
                // Make the user stop and confirm on purpose.
                let confirm = gtk::CheckButton::with_label("I understand, remove it anyway");
                dialog.set_response_enabled("remove", false);
                let d = dialog.downgrade();
                confirm.connect_toggled(move |c| {
                    if let Some(d) = d.upgrade() {
                        d.set_response_enabled("remove", c.is_active());
                    }
                });
                extra_box.append(&confirm);
            }
            if extra_box.first_child().is_some() {
                dialog.set_extra_child(Some(&extra_box));
            }
            if dialog.choose_future(Some(&shared.window)).await != "remove" {
                return;
            }

            button.set_sensitive(false);
            let c = cmd.clone();
            match background(move || c.execute()).await {
                Ok(Outcome::OpenedInTerminal) => {
                    button.set_sensitive(true);
                    shared.toast("Opened in a terminal. Press Refresh when it's done.");
                }
                Ok(Outcome::Done) => {
                    if let Some(p) = shared.packages.borrow_mut().get_mut(idx) {
                        p.removed = true;
                    }
                    page.refilter();
                    shared.toast(&format!("Uninstalled {}", pkg.name));
                    offer_leftovers(&shared, pkg).await;
                }
                Err(e) => {
                    button.set_sensitive(true);
                    show_error(&shared.window, &format!("Couldn't uninstall {}", pkg.name), &e);
                }
            }
        });
    }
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
