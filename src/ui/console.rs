//! A panel at the bottom of the window that shows what the app is doing:
//! every command it runs and its live output. Toggled from the header bar, and
//! the choice is remembered between launches.

use crate::util::home;
use adw::prelude::*;
use gtk::glib;
use std::path::PathBuf;
use std::time::Duration;

const MAX_LINES: i32 = 5000;

pub struct Console {
    pub revealer: gtk::Revealer,
    pub toggle: gtk::ToggleButton,
}

fn state_file() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"))
        .join("unify-uninstall/console-open")
}

impl Console {
    pub fn new() -> Self {
        let buffer = gtk::TextBuffer::new(None);
        let view = gtk::TextView::builder()
            .buffer(&buffer)
            .editable(false)
            .cursor_visible(false)
            .monospace(true)
            .wrap_mode(gtk::WrapMode::WordChar)
            .top_margin(6)
            .bottom_margin(6)
            .left_margin(10)
            .right_margin(10)
            .build();
        let scroll = gtk::ScrolledWindow::builder()
            .child(&view)
            .height_request(200)
            .build();

        let title = gtk::Label::builder()
            .label("Console")
            .xalign(0.0)
            .hexpand(true)
            .css_classes(["heading"])
            .build();
        let hint = gtk::Label::builder()
            .label("Output of updates, uninstalls and cleanup")
            .css_classes(["dim-label", "caption"])
            .build();
        let copy = gtk::Button::builder()
            .icon_name("edit-copy-symbolic")
            .tooltip_text("Copy everything")
            .css_classes(["flat"])
            .build();
        let clear = gtk::Button::builder()
            .icon_name("edit-clear-all-symbolic")
            .tooltip_text("Clear")
            .css_classes(["flat"])
            .build();
        let bar = gtk::Box::builder()
            .spacing(6)
            .margin_start(10)
            .margin_end(6)
            .margin_top(4)
            .margin_bottom(4)
            .build();
        bar.append(&title);
        bar.append(&hint);
        bar.append(&copy);
        bar.append(&clear);

        let panel = gtk::Box::new(gtk::Orientation::Vertical, 0);
        panel.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        panel.append(&bar);
        panel.append(&scroll);
        panel.add_css_class("view");

        let revealer = gtk::Revealer::builder()
            .child(&panel)
            .transition_type(gtk::RevealerTransitionType::SlideUp)
            .build();

        let toggle = gtk::ToggleButton::builder()
            .icon_name("utilities-terminal-symbolic")
            .tooltip_text("Show console")
            .build();
        toggle.bind_property("active", &revealer, "reveal-child").sync_create().build();
        toggle.connect_toggled(|t| {
            t.set_tooltip_text(Some(if t.is_active() { "Hide console" } else { "Show console" }));
            let f = state_file();
            if t.is_active() {
                let _ = f.parent().map(std::fs::create_dir_all);
                let _ = std::fs::write(&f, "");
            } else {
                let _ = std::fs::remove_file(&f);
            }
        });
        toggle.set_active(state_file().exists());
        {
            let adj = scroll.vadjustment();
            revealer.connect_child_revealed_notify(move |r| {
                if r.is_child_revealed() {
                    adj.set_value(adj.upper() - adj.page_size());
                }
            });
        }

        {
            let buffer = buffer.clone();
            clear.connect_clicked(move |_| buffer.set_text(""));
        }
        {
            let buffer = buffer.clone();
            copy.connect_clicked(move |b| {
                let (start, end) = buffer.bounds();
                b.clipboard().set_text(&buffer.text(&start, &end, false));
            });
        }

        // Move new lines from background threads into the view.
        let end_mark = buffer.create_mark(None, &buffer.end_iter(), false);
        let scroll = scroll.clone();
        glib::timeout_add_local(Duration::from_millis(150), move || {
            let lines = crate::log::drain();
            if lines.is_empty() {
                return glib::ControlFlow::Continue;
            }
            let adj = scroll.vadjustment();
            // While hidden there's no layout to go by, so keep following.
            let at_bottom = !scroll.is_mapped() || adj.value() + adj.page_size() >= adj.upper() - 20.0;
            let mut end = buffer.end_iter();
            for l in lines {
                buffer.insert(&mut end, &l);
                buffer.insert(&mut end, "\n");
            }
            let extra = buffer.line_count() - MAX_LINES;
            if extra > 0 {
                let mut start = buffer.start_iter();
                let mut cut = buffer.iter_at_line(extra).unwrap_or(buffer.start_iter());
                buffer.delete(&mut start, &mut cut);
            }
            // Follow the output unless the user scrolled up to read something.
            if at_bottom {
                buffer.move_mark(&end_mark, &buffer.end_iter());
                view.scroll_mark_onscreen(&end_mark);
                // Again once the new lines have been laid out.
                let adj = adj.clone();
                glib::idle_add_local_once(move || adj.set_value(adj.upper() - adj.page_size()));
            }
            glib::ControlFlow::Continue
        });

        Console { revealer, toggle }
    }
}
