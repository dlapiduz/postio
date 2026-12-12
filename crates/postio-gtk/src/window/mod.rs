//! Focus's one window: what it says while the store opens, the sentence when it cannot, and the
//! inbox once it has.
//! The window comes first and the store behind it: it says what it waits for only once the wait is
//! worth mentioning.

mod actions;
mod inbox;
mod intent;
mod keys;
mod observe;
mod places;
mod reading;
mod sections;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::glib::translate::IntoGlib;
use gtk::{gdk, glib};
use postio_client::Client;
use postio_core::state::{Selection, ViewScope};
use postio_core::{Command, CommandId, Keymap, MessageTarget, SharedState};
use postio_model::ids::{AccountId, MessageId};
use postio_model::{FocusScope, ListScope};
use postio_ui::keymap::{KeyContext, Outcome, Resolver};
use postio_ui::list_state::{OPENING_THRESHOLD, Waiting, describe_wait};
use postio_ui::selection::SelectionState;

use crate::bulk::Bulk;
use crate::chrome::Chrome;
use crate::list::{Feed, FocusRow, ListPane, RowObject};
use postio_focus::{Route, SurfaceKind};
use postio_widgets::list_model::WindowedModel;
use postio_widgets::widgets::pickers::{Picker, When, WhenPicker};

type Launcher = Rc<dyn Fn(&str)>;
type FilePicker = Rc<dyn Fn(crate::chooser::SavePick, Box<dyn FnOnce(Option<std::path::PathBuf>)>)>;

type Editor = Rc<dyn Fn(&std::path::Path)>;

const DEFAULT_GEOMETRY: postio_widgets::state::Geometry =
    postio_widgets::state::Geometry::new(1440, 900);
/// Put on the window while the list does not hold the keyboard: the cursor row then wears a neutral
/// mark, so the accent ring is on screen once, where the keyboard is.
const KEYBOARD_AWAY: &str = "focus-keyboard-away";
const BLANK: &str = "blank";
const OPENING: &str = "opening";
const UNAVAILABLE: &str = "unavailable";
const INBOX: &str = "inbox";
pub type Notifier = Rc<
    dyn Fn(
        postio_model::MailboxId,
        Vec<MessageId>,
        postio_ui::notify::Attention,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Option<postio_ui::notify::Notification>>>,
    >,
>;

type NotificationSink = Rc<dyn Fn(&postio_ui::notify::Notification)>;
type ReminderSink = Rc<dyn Fn(&postio_ui::notify::ReminderNotice)>;

const STOP_DIALOG: &str = "focus-stop-digesting";

const SWEEP_DIALOG: &str = "focus-sweep";
const CONFIRM_DIALOG: &str = "focus-confirm";

const RULES: &str = "rules";

const REMOVE_RULE_DIALOG: &str = "focus-remove-rule";

const FILTERED: &str = "filtered";
const CONTACTS_IO_DIALOG: &str = "focus-contacts-io";

const CONTACTS: &str = "contacts";
const CALENDAR: &str = "calendar";
const TODAY: &str = "today";
const RESULTS: &str = "results";
const MAIL: &str = "mail";
const LIST: &str = "list";
const KEY_MAP: &str = "focus-key-map";
const EMPTY: &str = "empty";
const SKELETON: &str = "skeleton";

mod imp {
    use super::*;

    pub struct FocusWindow {
        pub pages: gtk::Stack,
        pub stage: gtk::Overlay,
        pub opening: adw::StatusPage,
        pub unavailable: adw::StatusPage,
        pub retry: gtk::Button,
        pub bar_before_mail: gtk::WindowHandle,
        pub inbox: gtk::Box,
        pub body: gtk::Stack,
        pub mail: gtk::Box,
        pub toast: postio_widgets::widgets::toast::Toast,
        pub on_screen: RefCell<Option<adw::Toast>>,
        pub pane: RefCell<Option<ListPane>>,
        pub chrome: RefCell<Option<Rc<Chrome>>>,
        pub client: RefCell<Option<Client>>,
        pub print_export: RefCell<Option<std::path::PathBuf>>,
        pub printed_pages: Cell<usize>,
        pub source: RefCell<Option<(MessageId, postio_widgets::source::SourceDialog)>>,
        pub waiting: Cell<Option<Waiting>>,
        pub waiting_since: Cell<Option<std::time::Instant>>,
        pub on_retry: RefCell<Option<Rc<dyn Fn()>>>,
        pub refusal: RefCell<String>,
        pub keymap: RefCell<Keymap>,
        pub resolver: RefCell<Option<Resolver>>,
        /// Not the cursor, which is GTK's selection model on the list: a mirror of the controller's
        /// selection, written only when its `Selection` intent is applied (ADR 0045).
        pub picked: SelectionState,
        pub bulk: RefCell<Option<Rc<Bulk>>>,
        pub scope_footer: RefCell<Option<Rc<crate::scope_footer::ScopeFooter>>>,
        pub search_words: RefCell<String>,
        pub compose_message: Cell<Option<MessageId>>,
        pub replying_to: Cell<Option<u32>>,
        pub match_from_end: Cell<bool>,
        pub thread_menu: RefCell<Option<Rc<crate::thread_popovers::ThreadMenu>>>,
        pub outline: RefCell<Option<Rc<crate::thread_popovers::OutlinePopover>>>,
        pub state: RefCell<Option<SharedState>>,
        pub accounts: RefCell<Vec<AccountId>>,
        /// Set while the window itself puts the cursor on a list's first row: that opens nothing,
        /// even with the reading pane beside.
        pub placing_cursor: Cell<bool>,
        pub trackers: RefCell<postio_ui::status::Trackers>,
        /// A tracker says `Offline` for an account it has heard nothing of, which is not the same
        /// as the machine having no network.
        pub tracked: RefCell<Vec<AccountId>>,
        pub facts: RefCell<Vec<postio_ui::focus_state::AccountFacts>>,
        pub last_synced: Cell<Option<jiff::Timestamp>>,
        pub state_banner: RefCell<Option<Rc<crate::banner::StateBanner>>>,
        pub brief: crate::thread_summary::SummaryCard,
        pub focus_config: RefCell<postio_config::FocusConfig>,
        pub list_or_empty: RefCell<Option<gtk::Stack>>,
        pub empty: RefCell<Option<Rc<crate::empty::EmptyInbox>>>,
        pub reading: RefCell<Option<Rc<crate::open::OpenMessage>>>,
        pub last_heard_active: Cell<bool>,
        pub can_translate: Cell<bool>,
        pub reading_pane: RefCell<Option<Rc<crate::reading_pane::ReadingPane>>>,
        pub split: RefCell<Option<gtk::Box>>,
        pub placement: Cell<postio_ui::focus_dialog::Placement>,
        pub launcher: RefCell<Option<super::Launcher>>,
        pub file_picker: RefCell<Option<super::FilePicker>>,
        pub choices: RefCell<Vec<crate::chooser::Choice>>,
        pub runtime: RefCell<Option<tokio::runtime::Handle>>,
        pub bar: RefCell<Option<Rc<crate::bar::Bar>>>,
        pub saved: RefCell<Vec<postio_ui::saved_search::SavedSearch>>,
        pub places: RefCell<Option<Rc<crate::places::Places>>>,
        /// So a press the window's controller and a dialog's both see is handled once
        /// (`keys_under_dialogs`).
        pub last_key: Cell<Option<(u32, u32)>>,
        /// Held so its changes keep being heard: libadwaita hands out a model of its own each time.
        pub dialogs: RefCell<Option<gtk::gio::ListModel>>,
        pub snooze: RefCell<Option<Rc<WhenPicker>>>,
        pub row_menu: RefCell<Option<Rc<crate::row_menu::RowMenu>>>,
        pub row_menu_alone: Cell<bool>,
        pub unanswered: RefCell<Vec<CommandId>>,
        pub remind: RefCell<Option<Rc<WhenPicker>>>,
        pub labels: RefCell<Option<Rc<crate::label_picker::LabelPicker>>>,
        pub notifier: RefCell<Option<super::Notifier>>,
        pub notification_sink: RefCell<Option<super::NotificationSink>>,
        pub reminder_sink: RefCell<Option<super::ReminderSink>>,
        pub config_path: RefCell<Option<std::path::PathBuf>>,
        pub timeline: RefCell<Option<postio_widgets::startup::Timeline>>,
        pub rules_view: RefCell<Option<Rc<crate::rules::RulesView>>>,
        pub proposal: RefCell<Option<crate::proposal::ProposalDialog>>,
        pub rule_dialog: RefCell<Option<Rc<crate::rule_dialog::RuleDialog>>>,
        pub digest_window: RefCell<Option<Rc<crate::digest::DigestWindow>>>,
        pub filtered: RefCell<Option<Rc<crate::filtered::FilteredView>>>,
        pub contacts: RefCell<Option<Rc<crate::contacts::ContactsView>>>,
        pub calendar: RefCell<Option<Rc<crate::calendar::AgendaView>>>,
        pub calendar_size: Cell<(i32, i32)>,
        pub calendar_window: RefCell<Option<(adw::Window, Rc<crate::calendar::AgendaView>)>>,
        pub composer_popped: Cell<bool>,
        pub results: RefCell<Option<Rc<crate::results::ResultsPane>>>,
        pub contacts_io: RefCell<Option<postio_ui::contacts_io::IoSheetView>>,
        pub contact_popover:
            RefCell<Option<(gtk::Widget, postio_ui::contact_popover::PopoverView)>>,
        pub pending_link: RefCell<Option<String>>,
        pub pending_mailto: RefCell<Option<postio_model::mailto::Mailto>>,
        pub driven_picker: RefCell<Option<Rc<crate::controller_picker::ControllerPicker>>>,
        pub compose: RefCell<Option<Rc<crate::compose::Compose>>>,
        pub capture: RefCell<Option<Rc<crate::capture::CaptureSheet>>>,
        pub surfaces: RefCell<Vec<postio_focus::SurfaceKind>>,
        pub told_shown: Cell<Option<MessageId>>,
        pub adding_account: RefCell<Option<adw::Dialog>>,
        pub in_calendar: Cell<bool>,
        pub today: RefCell<Option<Rc<crate::today::TodayView>>>,
        pub start_syncing: RefCell<Option<Rc<dyn Fn()>>>,
        pub settings: RefCell<Option<Rc<crate::settings::Settings>>>,
        pub settings_seams: RefCell<Option<crate::settings::Seams>>,
        pub editor: RefCell<Option<super::Editor>>,
        pub compose_config: RefCell<postio_config::ComposeConfig>,
        pub zoom: Cell<Option<u16>>,
        pub zoom_saves: RefCell<postio_ui::reader::zoom_saves::ZoomSaves>,
    }

    impl Default for FocusWindow {
        fn default() -> Self {
            FocusWindow {
                pages: gtk::Stack::new(),
                stage: gtk::Overlay::new(),
                opening: adw::StatusPage::new(),
                unavailable: adw::StatusPage::new(),
                retry: gtk::Button::with_label("Try again"),
                bar_before_mail: gtk::WindowHandle::new(),
                inbox: gtk::Box::new(gtk::Orientation::Vertical, 0),
                body: gtk::Stack::new(),
                mail: gtk::Box::new(gtk::Orientation::Vertical, 0),
                toast: postio_widgets::widgets::toast::Toast::new(),
                on_screen: RefCell::default(),
                pane: RefCell::default(),
                chrome: RefCell::default(),
                client: RefCell::default(),
                print_export: RefCell::default(),
                printed_pages: Cell::default(),
                source: RefCell::default(),
                waiting: Cell::default(),
                waiting_since: Cell::default(),
                on_retry: RefCell::default(),
                refusal: RefCell::default(),
                keymap: RefCell::new(Keymap::defaults().clone()),
                resolver: RefCell::default(),
                picked: SelectionState::new(),
                bulk: RefCell::default(),
                scope_footer: RefCell::default(),
                search_words: RefCell::default(),
                compose_message: Cell::new(None),
                replying_to: Cell::new(None),
                match_from_end: Cell::new(false),
                thread_menu: RefCell::default(),
                outline: RefCell::default(),
                state: RefCell::default(),
                accounts: RefCell::default(),
                placing_cursor: Cell::default(),
                trackers: RefCell::default(),
                tracked: RefCell::default(),
                facts: RefCell::default(),
                last_synced: Cell::default(),
                state_banner: RefCell::default(),
                brief: crate::thread_summary::SummaryCard::new(),
                focus_config: RefCell::default(),
                list_or_empty: RefCell::default(),
                empty: RefCell::default(),
                reading: RefCell::default(),
                last_heard_active: Cell::new(true),
                can_translate: Cell::new(false),
                reading_pane: RefCell::default(),
                split: RefCell::default(),
                placement: Cell::default(),
                launcher: RefCell::default(),
                file_picker: RefCell::default(),
                choices: RefCell::default(),
                runtime: RefCell::default(),
                bar: RefCell::default(),
                saved: RefCell::default(),
                places: RefCell::default(),
                last_key: Cell::new(None),
                dialogs: RefCell::default(),
                snooze: RefCell::default(),
                row_menu: RefCell::default(),
                row_menu_alone: Cell::new(false),
                unanswered: RefCell::default(),
                remind: RefCell::default(),
                labels: RefCell::default(),
                driven_picker: RefCell::default(),
                pending_link: RefCell::default(),
                pending_mailto: RefCell::default(),
                compose: RefCell::default(),
                filtered: RefCell::default(),
                contacts: RefCell::default(),
                calendar: RefCell::default(),
                calendar_size: Cell::new((900, 700)),
                calendar_window: RefCell::default(),
                composer_popped: Cell::new(false),
                results: RefCell::default(),
                contacts_io: RefCell::default(),
                contact_popover: RefCell::default(),
                digest_window: RefCell::default(),
                rule_dialog: RefCell::default(),
                rules_view: RefCell::default(),
                proposal: RefCell::default(),
                config_path: RefCell::default(),
                timeline: RefCell::default(),
                notifier: RefCell::default(),
                notification_sink: RefCell::default(),
                reminder_sink: RefCell::default(),
                capture: RefCell::default(),
                surfaces: RefCell::default(),
                told_shown: Cell::default(),
                adding_account: RefCell::default(),
                in_calendar: Cell::default(),
                today: RefCell::default(),
                start_syncing: RefCell::default(),
                settings: RefCell::default(),
                settings_seams: RefCell::default(),
                editor: RefCell::default(),
                compose_config: RefCell::default(),
                zoom: Cell::default(),
                zoom_saves: RefCell::default(),
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for FocusWindow {
        const NAME: &'static str = "PostioFocusWindow";
        type Type = super::FocusWindow;
        type ParentType = adw::ApplicationWindow;
    }

    impl ObjectImpl for FocusWindow {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().build();
        }
    }

    impl WidgetImpl for FocusWindow {}
    impl WindowImpl for FocusWindow {}
    impl ApplicationWindowImpl for FocusWindow {}
    impl AdwApplicationWindowImpl for FocusWindow {}
}

glib::wrapper! {
    pub struct FocusWindow(ObjectSubclass<imp::FocusWindow>)
        @extends adw::ApplicationWindow, gtk::ApplicationWindow, gtk::Window, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Native,
            gtk::Root, gtk::ShortcutManager, gio::ActionGroup, gio::ActionMap;
}

impl FocusWindow {
    /// A missing or unreadable state file means 1440 by 900.
    pub fn new(application: Option<&adw::Application>) -> Self {
        let saved = postio_widgets::state::Geometry::load(DEFAULT_GEOMETRY);
        glib::Object::builder()
            .property("application", application)
            .property("title", crate::app::NAME)
            .property("default-width", saved.width)
            .property("default-height", saved.height)
            .property("maximized", saved.maximized)
            .build()
    }

    fn save_geometry(&self) {
        let (width, height) = self.default_size();
        let saved = postio_widgets::state::Geometry {
            width,
            height,
            maximized: self.is_maximized(),
        };
        if let Err(error) = saved.save() {
            tracing::warn!(%error, "cannot save the window's size");
        }
    }

    fn follow_maximized(&self, button: &gtk::Button) {
        fn update(window: &FocusWindow, button: &gtk::Button) {
            let (icon, label) = if window.is_maximized() {
                ("window-restore-symbolic", "Restore window")
            } else {
                ("window-maximize-symbolic", "Maximize window")
            };
            button.set_icon_name(icon);
            button.set_tooltip_text(Some(label));
            button.update_property(&[gtk::accessible::Property::Label(label)]);
        }
        update(self, button);
        self.connect_maximized_notify(glib::clone!(
            #[weak]
            button,
            move |window| update(window, &button)
        ));
    }

    fn build(&self) {
        crate::style::install(&WidgetExt::display(self));
        postio_widgets::style::install_icons(&WidgetExt::display(self));
        gtk::Window::set_default_icon_name(crate::app::ICON_NAME);
        self.add_css_class("focus-window");
        let imp = self.imp();
        imp.opening.add_css_class("focus-opening");
        imp.unavailable.add_css_class("focus-unavailable");
        imp.retry.add_css_class("pill");
        imp.retry.set_halign(gtk::Align::Center);
        imp.retry.connect_clicked(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |_| window.retry()
        ));
        imp.unavailable.set_child(Some(&imp.retry));
        imp.inbox.add_css_class("focus-inbox");

        // Nothing until the wait is worth saying: a window that flashes "Opening your mailbox" for
        // the 150 ms a healthy start takes is the flicker the budget forbids.
        imp.pages
            .add_named(&gtk::Box::new(gtk::Orientation::Vertical, 0), Some(BLANK));
        imp.pages.add_named(&imp.opening, Some(OPENING));
        imp.pages.add_named(&imp.unavailable, Some(UNAVAILABLE));
        imp.pages.add_named(&imp.inbox, Some(INBOX));
        imp.pages.set_visible_child_name(BLANK);

        // Before there is mail there is still a window to close: the same close button the inbox's
        // top bar ends with, running the same Quit.
        let close = postio_widgets::widgets::close_button();
        close.add_css_class("focus-close");
        close.add_css_class("circular");
        close.connect_clicked(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |_| window.act(CommandId::Quit)
        ));
        let bar = gtk::CenterBox::new();
        bar.add_css_class("focus-top-bar");
        let maximize = crate::chrome::maximize_button();
        self.follow_maximized(&maximize);
        let controls = gtk::Box::new(
            gtk::Orientation::Horizontal,
            postio_widgets::widgets::space::S2,
        );
        controls.append(&maximize);
        controls.append(&close);
        bar.set_end_widget(Some(&controls));
        imp.bar_before_mail.set_child(Some(&bar));
        let before_mail = gtk::Box::new(gtk::Orientation::Vertical, 0);
        before_mail.append(&imp.bar_before_mail);
        imp.pages.set_vexpand(true);
        before_mail.append(&imp.pages);
        imp.stage.set_child(Some(&before_mail));
        imp.toast.overlay().set_child(Some(&imp.stage));
        self.set_content(Some(imp.toast.overlay()));

        self.drop_focus_that_leaves();
        self.keep_cursor_ring_where_the_keyboard_is();
        self.connect_is_active_notify(|window| window.focus_changed(window.is_active()));
        self.connect_close_request(|window| {
            window.save_geometry();
            glib::Propagation::Proceed
        });
        imp.pages.connect_visible_child_notify(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |_| window.place_reading()
        ));

        // Capture, not bubble: a single-key binding has to be seen before the focused widget
        // consumes it, and whether it should is the resolver's decision.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = window)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |controller, key, _, state| {
                window
                    .imp()
                    .last_key
                    .set(Some((controller.current_event_time(), key.into_glib())));
                window.handle_key(key, state)
            }
        ));
        self.add_controller(keys);
        self.keys_under_dialogs();

        // The pointer, before a dialog's scrim takes it: see
        // `click_through_dialog`.
        let clicks = gtk::GestureClick::new();
        clicks.set_propagation_phase(gtk::PropagationPhase::Capture);
        clicks.connect_pressed(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |gesture, _, x, y| {
                if window.click_through_dialog(x, y) {
                    gesture.set_state(gtk::EventSequenceState::Claimed);
                }
            }
        ));
        self.add_controller(clicks);

        let run = gio::SimpleAction::new("run", Some(glib::VariantTy::STRING));
        run.connect_activate(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |_, parameter| {
                if let Some(id) = parameter
                    .and_then(|parameter| parameter.get::<String>())
                    .and_then(|id| id.parse::<CommandId>().ok())
                {
                    window.act(id);
                }
            }
        ));
        self.add_action(&run);
        let undo = gio::SimpleAction::new("undo", None);
        undo.connect_activate(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |_, _| window.act(CommandId::Undo)
        ));
        self.add_action(&undo);
        let reading = gio::SimpleAction::new_stateful(
            crate::chrome::READING_PANE_ACTION.trim_start_matches("win."),
            None,
            &false.to_variant(),
        );
        reading.connect_activate(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |_, _| window.act(CommandId::ToggleReadingPane)
        ));
        self.add_action(&reading);
        let copied = gio::SimpleAction::new(
            crate::chrome::CODE_COPIED_ACTION.trim_start_matches("win."),
            None,
        );
        copied.connect_activate(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |_, _| {
                if let Some(pane) = window.pane() {
                    pane.feed().input(postio_focus::Input::CodeCopied);
                }
            }
        ));
        self.add_action(&copied);
        let about = gio::SimpleAction::new("about", None);
        about.connect_activate(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |_, _| window.show_about()
        ));
        self.add_action(&about);
    }

    /// GTK leaves the focus where it was when its widget is removed: the key then starts at a
    /// widget with no parents and never reaches the window, so `j`, `z` and `Esc` do nothing until
    /// a click. When the widget holding the keyboard leaves, the window takes it.
    fn drop_focus_that_leaves(&self) {
        let watch: std::rc::Rc<std::cell::RefCell<Option<(gtk::Widget, glib::SignalHandlerId)>>> =
            std::rc::Rc::default();
        self.connect_focus_widget_notify(move |window| {
            if let Some((old, id)) = watch.borrow_mut().take() {
                old.disconnect(id);
            }
            let Some(focus) = gtk::prelude::GtkWindowExt::focus(window) else {
                return;
            };
            let id = focus.connect_root_notify(glib::clone!(
                #[weak]
                window,
                move |gone| {
                    if gone.root().is_some() {
                        return;
                    }
                    let gone = gone.clone();
                    glib::idle_add_local_once(move || {
                        if gtk::prelude::GtkWindowExt::focus(&window).as_ref() == Some(&gone)
                            && gone.root().is_none()
                        {
                            gtk::prelude::GtkWindowExt::set_focus(&window, None::<&gtk::Widget>);
                        }
                    });
                }
            ));
            watch.borrow_mut().replace((focus, id));
        });
    }

    fn show_about(&self) {
        let about = adw::AboutDialog::builder()
            .application_name(crate::app::NAME)
            .version(crate::app::version_line(
                env!("CARGO_PKG_VERSION"),
                crate::app::COMMIT,
            ))
            .license_type(gtk::License::MitX11)
            .build();
        about.present(Some(self));
    }

    pub fn set_keymap(&self, keymap: Keymap) {
        let (resolver, problems) = crate::keys::resolver(&keymap);
        for problem in &problems {
            tracing::warn!(problem, "a key binding was not honoured");
        }
        let imp = self.imp();
        imp.resolver.replace(Some(resolver));
        if let Some(chrome) = imp.chrome.borrow().as_ref() {
            chrome.set_keymap(&keymap);
        }
        if let Some(pane) = imp.pane.borrow().as_ref() {
            pane.set_keymap(keymap.clone());
            pane.feed()
                .input(postio_focus::Input::Keymap(keymap.clone()));
        }
        if let Some(bulk) = imp.bulk.borrow().as_ref() {
            bulk.set_keymap(&keymap);
        }
        if let Some(menu) = imp.row_menu.borrow().as_ref() {
            menu.set_keymap(&keymap);
        }
        if let Some(reading) = imp.reading.borrow().as_ref() {
            reading.set_keymap(&keymap);
        }
        if let Some(pane) = imp.reading_pane.borrow().as_ref() {
            pane.set_keymap(&keymap);
        }
        if let Some(bar) = imp.bar.borrow().as_ref() {
            bar.set_keymap(&keymap);
        }
        if let Some(places) = imp.places.borrow().as_ref() {
            places.set_keymap(&keymap);
        }
        for picker in [&imp.snooze, &imp.remind] {
            if let Some(picker) = picker.borrow().as_ref() {
                picker.set_keymap(&keymap);
            }
        }
        if let Some(labels) = imp.labels.borrow().as_ref() {
            labels.set_keymap(&keymap);
        }
        if let Some(driven) = imp.driven_picker.borrow().as_ref() {
            driven.picker().set_keymap(&keymap);
        }
        if let Some(compose) = imp.compose.borrow().as_ref() {
            compose.set_keymap(&keymap);
        }
        if let Some(capture) = imp.capture.borrow().as_ref() {
            capture.set_keymap(&keymap);
        }
        if let Some(settings) = imp.settings.borrow().as_ref() {
            settings.set_keymap(&keymap, &problems);
        }
        imp.keymap.replace(keymap);
        crate::a11y::teach_shortcuts(self);
        if let Some(open) = self.key_map() {
            open.force_close();
            self.show_key_map();
        }
    }

    pub fn keymap(&self) -> Keymap {
        self.imp().keymap.borrow().clone()
    }

    fn compose(&self) -> Option<Rc<crate::compose::Compose>> {
        self.imp().compose.borrow().clone()
    }

    fn mount_compose(&self, client: &Client, account: AccountId) {
        if self.imp().compose.borrow().is_some() {
            return;
        }
        let window = self.downgrade();
        let current: crate::compose::Current = Rc::new(move || {
            let window = window.upgrade()?;
            window
                .imp()
                .compose_message
                .get()
                .or_else(|| window.aimed_message())
        });
        let compose = crate::compose::Compose::new(self, client, account, current);
        compose.thread.connect_card(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |form| {
                if let Some(pane) = window.pane() {
                    pane.feed()
                        .input(postio_focus::Input::ForwardFormClicked(form));
                }
            }
        ));
        compose.thread.connect_action(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |at| window.run_in_controller(if at == 0 {
                CommandId::ShowNewer
            } else {
                CommandId::ReplyToLatest
            })
        ));
        compose.thread.connect_suggestion(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |choice| match choice {
                Some(at) => {
                    if let Some(pane) = window.pane() {
                        pane.feed().input(postio_focus::Input::UseChoice(at));
                    }
                }
                None => window.run_in_controller(CommandId::DismissSuggestion),
            }
        ));
        compose.thread.connect_unfold(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move || window.run_in_controller(CommandId::ExpandQuoted)
        ));
        compose.composer().connect_changed(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |_| {
                if let Some(pane) = window.pane() {
                    pane.feed().input(postio_focus::Input::ComposerEdited);
                }
            }
        ));
        crate::settings::place_signatures(compose.composer(), &self.imp().compose_config.borrow());
        if let Some(pane) = self.imp().reading_pane.borrow().as_ref()
            && self.imp().placement.get() == postio_ui::focus_dialog::Placement::Pane
        {
            compose.place(Some(pane.compose_slot()));
        }
        self.imp().compose.replace(Some(Rc::clone(&compose)));
        if let Some(mailto) = self.imp().pending_mailto.take() {
            compose.open_mailto(mailto);
        }
    }

    fn refresh_accounts(&self, client: Client) {
        let window = self.downgrade();
        glib::spawn_future_local(async move {
            // POSTIO-GLIB-SAFE: a client call is a oneshot receive; the host
            // answers on its own runtime (ADR 0041).
            let Ok(accounts) = client.accounts().await else {
                return;
            };
            let Some(window) = window.upgrade() else {
                return;
            };
            let enabled: Vec<&postio_model::Account> =
                accounts.iter().filter(|account| account.enabled).collect();
            window
                .imp()
                .accounts
                .replace(enabled.iter().map(|account| account.id).collect());
            if let Some(pane) = window.pane() {
                pane.set_identities(
                    accounts
                        .iter()
                        .flat_map(|account| {
                            std::iter::once(account.address.clone())
                                .chain(account.identities.iter().map(|id| id.address.clone()))
                        })
                        .collect(),
                );
            }
            if let Some(pane) = window.pane() {
                pane.feed().input(postio_focus::Input::Accounts(
                    enabled.iter().map(|account| account.id).collect(),
                ));
            }
            if let Some(account) = enabled.first() {
                window.mount_compose(&client, account.id);
            }
            if let Some(reading) = window.reading() {
                reading.set_accounts(
                    enabled
                        .iter()
                        .map(|account| (account.id, account.address.address.clone()))
                        .collect(),
                );
            }
            window.imp().facts.replace(
                enabled
                    .iter()
                    .map(|account| postio_ui::focus_state::AccountFacts {
                        id: account.id,
                        server: account.incoming.host.clone(),
                        address: account.address.address.clone(),
                        name: if account.display_name.is_empty() {
                            account.address.address.clone()
                        } else {
                            account.display_name.clone()
                        },
                    })
                    .collect(),
            );
            if enabled.is_empty() {
                window.open_add_account();
                return;
            }
            let mut last = None;
            for account in &enabled {
                use postio_model::listing::MailStore as _;
                // POSTIO-GLIB-SAFE: a oneshot receive; the host answers on its runtime (ADR 0041).
                let read = client.mailboxes(account.id).await;
                if let Ok(mailboxes) = read {
                    last = last.max(
                        mailboxes
                            .iter()
                            .filter_map(|mailbox| mailbox.last_synced_at)
                            .max(),
                    );
                }
            }
            if window.imp().last_synced.get().is_none() {
                window.imp().last_synced.set(last);
            }
            window.show_state();
        });
    }

    /// With no account at all this is the first run: once saved, the form asks how much history to
    /// sync (#876) before the connection comes up.
    /// A second call while the form is open reuses it rather than stacking a second wizard.
    fn open_add_account(&self) {
        let imp = self.imp();
        let first_run = imp.accounts.borrow().is_empty();
        if imp.adding_account.borrow().is_some() {
            return;
        }
        let Some(client) = imp.client.borrow().clone() else {
            return;
        };
        let open_link = postio_widgets::present::onboarding::open_in_browser(self);
        let saved = {
            let window = self.downgrade();
            let client = client.clone();
            move |_submission: &postio_widgets::onboarding::Submission| {
                let Some(window) = window.upgrade() else {
                    return;
                };
                window.refresh_accounts(client.clone());
                if let Some(start) = window.imp().start_syncing.borrow().clone() {
                    start();
                }
            }
        };
        let dialog = if first_run {
            postio_widgets::present::onboarding::add_account_asking_history(
                self, &client, open_link, saved,
            )
        } else {
            postio_widgets::present::onboarding::add_account(self, &client, open_link, saved)
        };
        dialog.connect_closed(glib::clone!(
            #[weak(rename_to = window)]
            self,
            move |_| {
                window.imp().adding_account.replace(None);
            }
        ));
        imp.adding_account.replace(Some(dialog));
    }

    /// Only the add-account form must not shut the window's close button out: it covers the window
    /// on a first run, where closing the app is the one other thing a person can want, and a modal
    /// dialog gives its scrim the click.
    pub fn click_through_dialog(&self, x: f64, y: f64) -> bool {
        let imp = self.imp();
        if imp.adding_account.borrow().is_none() {
            return false;
        }
        let Some(chrome) = imp.chrome.borrow().clone() else {
            return false;
        };
        let Some(bounds) = chrome.close_button().compute_bounds(self) else {
            return false;
        };
        let (x, y) = (x as f32, y as f32);
        if x < bounds.x()
            || x > bounds.x() + bounds.width()
            || y < bounds.y()
            || y > bounds.y() + bounds.height()
        {
            return false;
        }
        // The app is closing, so the form goes first.
        if let Some(form) = imp.adding_account.take() {
            form.force_close();
        }
        self.act(CommandId::Quit);
        true
    }

    pub fn add_account_dialog(&self) -> Option<adw::Dialog> {
        self.imp().adding_account.borrow().clone()
    }

    fn offer_add_account_for_compose(&self) {
        let window = self.downgrade();
        self.imp().toast.show_prompt(
            "There's no account to write from yet.",
            "Add account",
            postio_ui::hints::key(&self.keymap(), CommandId::AddAccount),
            move || {
                if let Some(window) = window.upgrade() {
                    window.open_add_account();
                }
            },
        );
        self.follow_toast();
    }

    pub fn open_draft(&self, message: MessageId) {
        if let Some(compose) = self.compose() {
            compose.open_draft(message);
        }
    }

    fn expand_quoted_cap(&self) -> Option<String> {
        postio_ui::hints::key(&self.keymap(), CommandId::ExpandQuoted)
            .map(|key| postio_ui::hints::short(&key))
    }

    pub fn open_thread_draft(&self, draft: postio_model::DraftId) {
        if let Some(compose) = self.compose() {
            compose.open_thread_draft(draft);
        }
    }

    pub fn set_waiting_on(&self, waiting: Waiting) {
        let imp = self.imp();
        imp.waiting.set(Some(waiting));
        let since = imp
            .waiting_since
            .get()
            .unwrap_or_else(std::time::Instant::now);
        imp.waiting_since.set(Some(since));
        let waited = since.elapsed();
        if waited >= OPENING_THRESHOLD {
            self.show_waiting();
        } else {
            glib::timeout_add_local_once(
                OPENING_THRESHOLD - waited,
                glib::clone!(
                    #[weak(rename_to = window)]
                    self,
                    move || window.show_waiting()
                ),
            );
        }
    }

    fn show_waiting(&self) {
        let imp = self.imp();
        let Some(waiting) = imp.waiting.get() else {
            return;
        };
        let (title, description) = describe_wait(waiting);
        imp.opening.set_title(title);
        imp.opening.set_description(Some(description));
        imp.pages.set_visible_child_name(OPENING);
    }

    pub fn waiting_text(&self) -> String {
        let imp = self.imp();
        if imp.pages.visible_child_name().as_deref() != Some(OPENING) {
            return String::new();
        }
        format!(
            "{} {}",
            imp.opening.title(),
            imp.opening.description().unwrap_or_default()
        )
    }

    pub fn show_unavailable(&self, reason: &str, retry: impl Fn() + 'static) {
        self.show_refusal(
            postio_ui::focus_state::CANT_OPEN_MAIL,
            reason,
            postio_ui::focus_state::TRY_AGAIN,
            Rc::new(retry),
        );
    }

    /// The store can never be read here (a schema no migration carries forward, or a key the
    /// keyring does not hold), so trying again would meet the same file: say what a fresh store
    /// keeps and what stays behind before it is chosen.
    pub fn show_start_over(
        &self,
        because: postio_session::Unreadable,
        start_over: impl Fn() + 'static,
    ) {
        use postio_ui::focus_state as words;
        let (title, reason) = match because {
            postio_session::Unreadable::AnotherBuild => {
                (words::STORE_FROM_ANOTHER_VERSION, words::START_OVER)
            }
            postio_session::Unreadable::AnotherKey => (
                words::STORE_UNDER_ANOTHER_KEY,
                words::START_OVER_UNDER_ANOTHER_KEY,
            ),
        };
        self.show_refusal(
            title,
            reason,
            words::START_A_FRESH_STORE,
            Rc::new(start_over),
        );
    }

    pub fn show_starting_over(&self) {
        let imp = self.imp();
        postio_widgets::widgets::keyhint::dress(
            &imp.retry,
            postio_ui::focus_state::STARTING_A_FRESH_STORE,
            None,
        );
        imp.retry.set_sensitive(false);
    }

    fn show_refusal(&self, title: &str, reason: &str, action: &str, run: Rc<dyn Fn()>) {
        let imp = self.imp();
        imp.waiting.set(None);
        imp.waiting_since.set(None);
        imp.unavailable.set_title(title);
        imp.unavailable
            .set_description(Some(&glib::markup_escape_text(reason)));
        imp.refusal.replace(reason.to_owned());
        // The button holds the keyboard (below), so Return answers it.
        postio_widgets::widgets::keyhint::dress(&imp.retry, action, Some("Return"));
        imp.retry.set_sensitive(true);
        imp.on_retry.replace(Some(run));
        // The inbox's own top bar took the close button when it opened: the one before mail comes
        // back, so the page saying why there is no mail can always be closed.
        if imp.bar_before_mail.parent().is_none()
            && let Some(before_mail) = imp.stage.child().and_downcast::<gtk::Box>()
        {
            before_mail.prepend(&imp.bar_before_mail);
        }
        imp.pages.set_visible_child_name(UNAVAILABLE);
        imp.retry.grab_focus();
    }

    pub fn close_button_showing(&self) -> bool {
        let imp = self.imp();
        if imp.pages.visible_child_name().as_deref() == Some(INBOX) {
            imp.chrome
                .borrow()
                .as_ref()
                .is_some_and(|chrome| chrome.close_button().is_drawable())
        } else {
            imp.bar_before_mail.parent().is_some() && imp.bar_before_mail.is_drawable()
        }
    }

    pub fn unavailable_reason(&self) -> Option<String> {
        let imp = self.imp();
        (imp.pages.visible_child_name().as_deref() == Some(UNAVAILABLE))
            .then(|| imp.refusal.borrow().clone())
    }

    pub fn retry(&self) {
        let retry = self.imp().on_retry.borrow().clone();
        if let Some(retry) = retry {
            retry();
        }
    }

    pub fn set_notification_sink(&self, sink: impl Fn(&postio_ui::notify::Notification) + 'static) {
        self.imp().notification_sink.replace(Some(Rc::new(sink)));
    }

    pub fn set_reminder_sink(&self, sink: impl Fn(&postio_ui::notify::ReminderNotice) + 'static) {
        self.imp().reminder_sink.replace(Some(Rc::new(sink)));
    }

    pub fn reminder_pressed(
        &self,
        action: postio_ui::notify::ReminderAction,
        event: postio_model::ids::EventId,
        starts: jiff::Timestamp,
        due: jiff::Timestamp,
    ) {
        let Some(pane) = self.pane() else {
            return;
        };
        match action {
            postio_ui::notify::ReminderAction::Open => {
                self.present();
                pane.feed()
                    .input(postio_focus::Input::ReminderOpened { event, starts });
            }
            postio_ui::notify::ReminderAction::Snooze => {
                pane.feed()
                    .input(postio_focus::Input::ReminderSnoozed { event, starts, due });
            }
        }
    }

    fn remind(&self, notice: &postio_ui::notify::ReminderNotice, which: (i64, i64, i64)) {
        let sink = self.imp().reminder_sink.borrow().clone();
        if let Some(sink) = sink {
            sink(notice);
            return;
        }
        let Some(application) = gtk::prelude::GtkWindowExt::application(self) else {
            return;
        };
        if application.lookup_action("reminder").is_none() {
            let pressed = gio::SimpleAction::new(
                "reminder",
                Some(&<(u8, i64, i64, i64)>::static_variant_type()),
            );
            pressed.connect_activate(glib::clone!(
                #[weak(rename_to = window)]
                self,
                move |_, target| {
                    let Some((action, event, starts, due)) =
                        target.and_then(|target| target.get::<(u8, i64, i64, i64)>())
                    else {
                        return;
                    };
                    let (Some((_, action)), Ok(starts), Ok(due)) = (
                        postio_ui::notify::REMINDER_ACTIONS.get(usize::from(action)),
                        jiff::Timestamp::from_millisecond(starts),
                        jiff::Timestamp::from_millisecond(due),
                    ) else {
                        return;
                    };
                    window.reminder_pressed(
                        *action,
                        postio_model::ids::EventId::new(event),
                        starts,
                        due,
                    );
                }
            ));
            application.add_action(&pressed);
        }
        let built = gio::Notification::new(&notice.title);
        built.set_body(Some(&notice.body));
        let (event, starts, due) = which;
        for (index, (label, _)) in postio_ui::notify::REMINDER_ACTIONS.iter().enumerate() {
            let index = u8::try_from(index).unwrap_or(u8::MAX);
            built.add_button_with_target_value(
                label,
                "app.reminder",
                Some(&(index, event, starts, due).to_variant()),
            );
        }
        application.send_notification(Some(&notice.identifier), &built);
    }

    pub fn set_notifier(&self, notifier: Notifier) {
        self.imp().notifier.replace(Some(notifier));
    }

    pub fn set_start_syncing(&self, start: Rc<dyn Fn()>) {
        self.imp().start_syncing.replace(Some(start));
    }

    fn announce(&self, mailbox: postio_model::MailboxId, messages: Vec<MessageId>) {
        let Some(notifier) = self.imp().notifier.borrow().clone() else {
            return;
        };
        let imp = self.imp();
        let looking = imp.pages.visible_child_name().as_deref() == Some(INBOX)
            && self.at_inbox()
            && self
                .pane()
                .is_some_and(|pane| pane.feed().is_inbox(mailbox));
        let attention = postio_ui::notify::Attention {
            showing: looking.then_some(mailbox),
            active: gtk::prelude::GtkWindowExt::is_active(self),
        };
        let deciding = notifier(mailbox, messages, attention);
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = window)]
            self,
            async move {
                // POSTIO-GLIB-SAFE: the notifier's future awaits the host's
                // runtime through a join handle, a oneshot.
                let decided = deciding.await;
                if let Some(notification) = decided {
                    window.deliver(&notification);
                }
            }
        ));
    }

    fn deliver(&self, notification: &postio_ui::notify::Notification) {
        let sink = self.imp().notification_sink.borrow().clone();
        if let Some(sink) = sink {
            sink(notification);
            return;
        }
        let Some(application) = gtk::prelude::GtkWindowExt::application(self) else {
            return;
        };
        if application.lookup_action("new-mail").is_none() {
            let pressed = gio::SimpleAction::new(
                "new-mail",
                Some(&<(u8, i64, Vec<i64>)>::static_variant_type()),
            );
            pressed.connect_activate(glib::clone!(
                #[weak(rename_to = window)]
                self,
                move |_, target| {
                    let Some((action, mailbox, messages)) =
                        target.and_then(|target| target.get::<(u8, i64, Vec<i64>)>())
                    else {
                        return;
                    };
                    let Some((_, action)) =
                        postio_ui::notify::NEW_MAIL_ACTIONS.get(usize::from(action))
                    else {
                        return;
                    };
                    let mailbox = postio_model::MailboxId::new(mailbox);
                    window.new_mail_pressed(
                        *action,
                        &postio_ui::notify::Notification {
                            identifier: postio_ui::notify::identifier(mailbox),
                            title: String::new(),
                            body: String::new(),
                            mailbox,
                            message: None,
                            messages: messages.into_iter().map(MessageId::new).collect(),
                        },
                    );
                }
            ));
            application.add_action(&pressed);
        }
        let built = gio::Notification::new(&notification.title);
        built.set_body(Some(&notification.body));
        let messages: Vec<i64> = notification.messages.iter().map(|id| id.get()).collect();
        for (index, (label, _)) in postio_ui::notify::NEW_MAIL_ACTIONS.iter().enumerate() {
            let index = u8::try_from(index).unwrap_or(u8::MAX);
            built.add_button_with_target_value(
                label,
                "app.new-mail",
                Some(&(index, notification.mailbox.get(), messages.clone()).to_variant()),
            );
        }
        application.send_notification(Some(&notification.identifier), &built);
    }

    pub fn new_mail_pressed(
        &self,
        action: postio_ui::notify::NewMailAction,
        notification: &postio_ui::notify::Notification,
    ) {
        self.post(action.command(notification.messages.clone()));
        if let Some(application) = gtk::prelude::GtkWindowExt::application(self) {
            application.withdraw_notification(&notification.identifier);
        }
    }
}
