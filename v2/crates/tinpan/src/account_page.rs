//! The Account tab (Ctrl+4), as Tin Pan 1's: your plan in full and what it includes, then your notifications,
//! unread ones saying "New" first. Its buttons are reached by their Alt letters, not by Tab.

use tinpan_core::discover::Notification;
use tinpan_core::i18n::{plural, t};
use wxdragon::prelude::*;

use crate::commands::Action;
use crate::form::wx_label;
use crate::layout::{BESIDE, EDGE, heading, text_box};
use crate::net::Command;
use crate::pages::command_button;
use crate::{App, speech, with_app};

/// How tall the box with your plan is.
const PLAN_LINES: i32 = 5;

#[derive(Clone, Copy)]
pub struct AccountPage {
    pub panel: Panel,
    text: TextCtrl,
    notifications: ListBox,
}

/// A heading with its buttons beside it.
fn heading_row(panel: &Panel, title: &StaticText, buttons: &[Button]) -> BoxSizer {
    let row = BoxSizer::builder(Orientation::Horizontal).build();
    row.add(title, 0, SizerFlag::AlignCenterVertical | SizerFlag::Right, panel.from_dip_int(BESIDE));
    for button in buttons {
        row.add(button, 0, SizerFlag::AlignCenterVertical | SizerFlag::Left, panel.from_dip_int(BESIDE));
    }
    row
}

/// A button of this page's own, reached by its Alt letter or the mouse as a command's is.
fn button(panel: &Panel, label: &str, run: fn(&mut App)) -> Button {
    let button = Button::builder(panel).with_label(&wx_label(label)).build();
    button.disable_focus_from_keyboard();
    button.on_click(move |_| with_app(run));
    button
}

pub fn build(notebook: &Notebook) -> AccountPage {
    let panel = Panel::builder(notebook).build();
    // Each heading is made just before its text or list, which a screen reader then names after it.
    let title = heading(&panel, &t("Account"));
    let text = text_box(&panel, &t("Not signed in."), PLAN_LINES, TextCtrlStyle::ReadOnly | TextCtrlStyle::NoVScroll);
    let refresh = command_button(&panel, &wx_label("_Refresh account"), Action::PlanText);
    let label = heading(&panel, &wx_label("_Notifications"));
    let notifications = ListBox::builder(&panel).build();
    let refresh_notifications = button(&panel, "Refresh n_otifications", |app| app.load_notifications(true));
    let mark = button(&panel, "_Mark all as read", App::mark_notifications_read);

    let dip = |size| panel.from_dip_int(size);
    let page = BoxSizer::builder(Orientation::Vertical).build();
    page.add_sizer(&heading_row(&panel, &title, &[refresh]), 0, SizerFlag::Bottom, dip(BESIDE));
    page.add(&text, 0, SizerFlag::Expand | SizerFlag::Bottom, dip(EDGE));
    page.add_sizer(&heading_row(&panel, &label, &[refresh_notifications, mark]), 0, SizerFlag::Bottom, dip(BESIDE));
    page.add(&notifications, 1, SizerFlag::Expand, 0);
    let around = BoxSizer::builder(Orientation::Vertical).build();
    around.add_sizer(&page, 1, SizerFlag::Expand | SizerFlag::All, dip(EDGE));
    panel.set_sizer(around, true);
    AccountPage { panel, text, notifications }
}

impl AccountPage {
    pub fn focus(&self) {
        self.text.set_focus();
        self.text.set_insertion_point(0);
    }
}

impl App {
    /// The plan in full, and what it includes, as F2 and Shift+F2 last loaded it.
    pub(crate) fn show_account_text(&self) {
        let text = match &self.billing {
            Some(billing) => format!("{} {}", billing.subscription_text(self.personalization), billing.features_text()).trim().to_string(),
            None => t("Not signed in."),
        };
        self.account.text.set_value(&text);
    }

    pub(crate) fn load_notifications(&mut self, say: bool) {
        if self.signed_in || (say && self.signed_in_or_say()) {
            self.net.send(Command::Notifications { say });
        }
    }

    pub(crate) fn notifications_loaded(&mut self, list: Vec<Notification>, say: bool) {
        let list_box = self.account.notifications;
        list_box.clear();
        for n in &list {
            list_box.append(&n.spoken_text());
        }
        if list.is_empty() {
            // A row to land on, so an empty list doesn't seem broken.
            list_box.append(&t("No notifications."));
        }
        list_box.set_selection(0_u32, true);
        self.notifications = list;
        if say {
            let n = self.notifications.len();
            speech::say(&if n == 0 { t("No notifications.") } else { plural(n as i64, "{0} notification.", "{0} notifications.") });
        }
    }

    pub(crate) fn mark_notifications_read(&mut self) {
        if self.signed_in_or_say() {
            self.net.send(Command::MarkNotificationsRead);
        }
    }

    pub(crate) fn notifications_read(&mut self) {
        let mut list = std::mem::take(&mut self.notifications);
        for n in &mut list {
            n.is_read = true;
        }
        self.notifications_loaded(list, false);
        speech::say(&t("Notifications marked as read."));
    }

    /// Signing out empties the page.
    pub(crate) fn clear_account_page(&mut self) {
        self.notifications.clear();
        self.account.notifications.clear();
        self.show_account_text();
    }
}
