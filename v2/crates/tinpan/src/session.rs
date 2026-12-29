//! Signing in and out, forgetting the account, and the account lines F2 and Shift+F2 say.

use quiet_list::Select;
use tinpan_core::i18n::t;
use tinpan_core::{Error, secrets};

use crate::net::{AccountText, Command};
use crate::signin::SignInWindow;
use crate::views::ViewKey;
use crate::{App, commands, dialogs, signin, speech, with_app};

impl App {
    /// The first start (nothing saved): a welcome that offers to sign in. A sign-in Suno has ended: asks to
    /// sign in again. No either way says where Sign in is. As in Tin Pan 1.
    pub(crate) fn offer_sign_in(&mut self, expired: bool) {
        let yes = if expired {
            dialogs::confirm(&self.frame, &t("Suno has ended your sign-in, so Tin Pan can't reach your songs. This happens now and then, for example after changing your password. Sign in again now?"), &t("Sign in again"))
        } else {
            dialogs::confirm(&self.frame, &t("Welcome to Tin Pan. To browse, play and make songs, sign in to your Suno account. Suno's own sign-in page opens, and closes by itself once you're in. Sign in now?"), &t("Welcome to Tin Pan"))
        };
        if yes {
            self.sign_in();
        } else {
            speech::say_error(&t("Not signed in. You can sign in any time from Settings, Ctrl+5. Press F1 for help."));
        }
    }

    /// Opens Suno's sign-in page; the window closes by itself once the sign-in works.
    pub(crate) fn sign_in(&mut self) {
        if self.signed_in {
            speech::say(&t("Already signed in. Sign out first to use another account."));
            return;
        }
        if self.sign_in_window.is_some() {
            return;
        }
        let forget = self.config.current.user.clear_browser_on_next_sign_in;
        let device_id = self.config.current.user.device_id.clone();
        let commands = self.net.sender();
        let try_cookies = move |cookies| {
            commands.send(Command::SignIn { cookies, device_id: device_id.clone(), fresh: true });
        };
        let closed = || {
            with_app(|app| {
                app.sign_in_window = None;
                if !app.signed_in {
                    speech::say_error(&t("Not signed in. You can sign in any time from Settings, Ctrl+5. Press F1 for help."));
                }
            });
        };
        if !signin::web_pages_work(&t("Signing in needs the Microsoft Edge WebView2 Runtime. Install it from Microsoft, then try again.")) {
            return;
        }
        self.sign_in_window = Some(SignInWindow::open(&self.frame, forget, try_cookies, closed));
    }

    pub(crate) fn sign_out(&mut self) {
        if !self.signed_in_or_say() {
            return;
        }
        self.forget_account();
        // The next sign-in page starts signed out of Suno, so another account can be used.
        self.config.current.user.clear_browser_on_next_sign_in = true;
        self.save_settings();
        speech::say(&t("Signed out."));
    }

    /// Suno ended the sign-in while Tin Pan was running: it's forgotten, and you're asked to sign in again at
    /// once, as in Tin Pan 1.
    pub(crate) fn sign_in_ended(&mut self) {
        if !self.signed_in {
            return;
        }
        log::info!("Suno ended the sign-in");
        self.forget_account();
        self.offer_sign_in(true);
    }

    /// Everything that belongs to the signed-in account goes: songs, lists, plan, the saved sign-in.
    pub(crate) fn forget_account(&mut self) {
        // Suno's own player forgets the sign-in at once, as in Tin Pan 1.
        self.player.forget_sign_in();
        self.playing = None;
        self.wanted = None;
        self.web_song = None;
        self.waiting_for_next = None;
        self.pages_for_next = 0;
        self.resume = None;
        self.autoplay_pending = false;
        self.kept.clear();
        self.fetching_ahead.clear();
        self.signed_in = false;
        self.user_name.clear();
        for section in &mut self.sections {
            // Your playlists, Explore's shelves and the lists opened from songs go; the rest stay, empty until the next sign-in.
            section.views.retain(|v| !matches!(v.key, ViewKey::Playlist(_) | ViewKey::Shelf(_) | ViewKey::Result(_)));
            section.shown = 0;
            for view in &mut section.views {
                view.songs.clear();
                view.files.clear();
                view.loaded = false;
            }
            section.show_titles();
        }
        self.billing = None;
        self.personalization = None;
        commands::set_plan(commands::PlanLimits::default());
        // The account's personas, workspaces, the songs being followed and the rest of what was its own go too.
        self.personas.clear();
        self.workspaces.clear();
        self.drop_songs_waiting_for_captcha();
        self.watching.clear();
        self.checking_watched = false;
        self.watch_failures = 0;
        self.not_interested.clear();
        self.live_for = None;
        self.live_cursor = None;
        self.next_cursor = None;
        self.has_more = false;
        self.loading_more = false;
        self.fill_create_choices();
        self.refresh_rows(Select::Start);
        self.net.send(Command::SignOut);
        secrets::save_sign_in(&mut self.config.current.user, None);
        self.save_settings();
        self.frame.set_title("Tin Pan");
        self.show_sign_in_status(None);
        self.clear_account_page();
    }

    /// F2 and Shift+F2: always fetched, so the numbers are current, as in Tin Pan 1.
    pub(crate) fn read_account(&mut self, say: AccountText) {
        if !self.signed_in_or_say() {
            return;
        }
        self.net.send(Command::Account { say: Some(say) });
    }

    pub(crate) fn account_loaded(&mut self, info: Result<Box<tinpan_core::billing::BillingInfo>, Error>, personalization: Option<bool>, say: Option<AccountText>) {
        match info {
            Ok(info) => {
                self.billing = Some(*info);
                if personalization.is_some() {
                    self.personalization = personalization;
                }
                // The Create window's models and the Account tab come from the plan.
                self.fill_create_choices();
                self.show_account_text();
                // The Cover and Remaster texts say the free ones left.
                if let Some(b) = &self.billing {
                    commands::set_plan(commands::PlanLimits { paid: b.is_paid(), free_covers: b.free_covers_left, free_remasters: b.free_remasters_left });
                }
                self.selection_changed();
            }
            // The last known numbers are said when there are any; otherwise why they didn't load.
            Err(e) => {
                log::warn!("Account refresh failed: {e}");
                if self.billing.is_none() {
                    if say.is_some() {
                        speech::say_error(&e.to_string());
                    }
                    return;
                }
            }
        }
        let (Some(say), Some(billing)) = (say, &self.billing) else { return };
        speech::say_error(&match say {
            AccountText::Credits => billing.credits_text(),
            AccountText::Plan => billing.subscription_text(self.personalization),
        });
    }
}
