use postio_core::Keymap;
use postio_model::{ContactForm, ShowAs};

use postio_model::{AddressLabel, FormAddress};
use postio_ui::contact_edit::*;

fn keymap() -> Keymap {
    Keymap::resolve_on(
        &postio_config::KeyBindings::default(),
        postio_config::paths::Platform::Apple,
    )
}

fn ada() -> ContactForm {
    ContactForm {
        given: "Ada".into(),
        family: "Moreno".into(),
        title: "Finance lead".into(),
        company: "Northwind Partners".into(),
        addresses: vec![
            FormAddress {
                address: "ada@example.org".into(),
                label: Some(AddressLabel::Work),
                ..FormAddress::blank()
            },
            FormAddress {
                address: "a.moreno@example.net".into(),
                bounced: true,
                ..FormAddress::blank()
            },
        ],
        groups: vec!["Atlas core".into(), "Finance".into()],
        ..ContactForm::blank()
    }
}

fn ctx(form: &ContactForm) -> EditContext<'_> {
    EditContext {
        form,
        is_new: false,
        kind_detected: true,
        id: 7,
        armed: false,
        show_problem: false,
        focus: FormField::Given,
        known_groups: &[],
        seen: &[],
        group_query: None,
        synced_with: None,
    }
}

#[test]
fn the_bar_names_the_person_and_where_the_edit_is_saved() {
    let form = ada();
    let view = view(&ctx(&form), &keymap());
    assert_eq!(view.title, "Editing Ada Moreno");
    assert_eq!(view.note, "saved in Postio");
    assert_eq!(view.cancel.label, "Cancel");
    assert_eq!(view.cancel.key.as_deref(), Some("Escape"));
    assert_eq!(view.save.label, "Save");
    assert_eq!(view.save.key.as_deref(), Some("cmd+s"));
}

#[test]
fn the_bar_says_synced_only_for_a_contact_a_sync_has_linked() {
    let form = ada();
    let mut context = ctx(&form);
    assert_eq!(view(&context, &keymap()).note, "saved in Postio");
    context.synced_with = Some("Contacts (iCloud)");
    assert_eq!(
        view(&context, &keymap()).note,
        "saved in Postio, then synced to Contacts (iCloud) and your other devices"
    );
}

#[test]
fn a_new_contact_says_so() {
    let form = ContactForm::blank();
    let mut context = ctx(&form);
    context.is_new = true;
    assert_eq!(view(&context, &keymap()).title, "New contact");
}

#[test]
fn the_five_kinds_show_the_chosen_one_and_say_who_decided() {
    let form = ada();
    let shown = view(&ctx(&form), &keymap());
    let kinds: Vec<(&str, bool)> = shown
        .kinds
        .iter()
        .map(|k| (k.label.as_str(), k.on))
        .collect();
    assert_eq!(
        kinds,
        [
            ("Person", true),
            ("Company", false),
            ("List", false),
            ("Newsletter", false),
            ("Automated", false)
        ]
    );
    assert!(shown.kind_note.starts_with("Detected from their mail."));
    let mut context = ctx(&form);
    context.kind_detected = false;
    assert!(
        view(&context, &keymap())
            .kind_note
            .starts_with("Set by you.")
    );
}

#[test]
fn show_as_previews_each_style_with_the_names_as_typed() {
    let mut form = ada();
    form.show_as = ShowAs::First;
    let shown = view(&ctx(&form), &keymap());
    let labels: Vec<(&str, bool)> = shown
        .show_as
        .iter()
        .map(|s| (s.label.as_str(), s.on))
        .collect();
    assert_eq!(
        labels,
        [("Ada Moreno", false), ("Ada", true), ("Moreno, Ada", false)]
    );
}

#[test]
fn addresses_mark_the_primary_and_say_old_and_bounced() {
    let form = ada();
    let shown = view(&ctx(&form), &keymap());
    assert!(shown.addresses[0].primary);
    assert_eq!(shown.addresses[0].label, "Work");
    assert!(!shown.addresses[1].primary);
    assert_eq!(shown.addresses[1].label, "Old \u{b7} bounced");
}

#[test]
fn the_footer_names_tab_save_and_cancel() {
    let form = ada();
    let hints: Vec<(String, String)> = view(&ctx(&form), &keymap())
        .hints
        .into_iter()
        .map(|h| (h.key, h.label))
        .collect();
    assert_eq!(
        hints,
        [
            ("Tab".to_owned(), "next field".to_owned()),
            ("cmd+s".to_owned(), "save".to_owned()),
            ("Escape".to_owned(), "cancel".to_owned())
        ]
    );
}

fn names(options: &[GroupOption]) -> Vec<&str> {
    options.iter().map(|o| o.label.as_str()).collect()
}

#[test]
fn the_picker_filters_the_existing_groups_as_you_type_and_offers_a_new_one_last() {
    let known: Vec<String> = ["Atlas core", "Finance", "Quarry crew"]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    let chosen = vec!["Finance".to_owned()];
    assert_eq!(
        names(&group_options(&known, &chosen, "")),
        ["Atlas core", "Quarry crew"],
        "nothing typed: what exists, minus what is on the form, no New group"
    );
    assert_eq!(
        names(&group_options(&known, &chosen, "ar")),
        ["Quarry crew", "New group ar"]
    );
    assert_eq!(
        names(&group_options(&known, &chosen, "atlas CORE")),
        ["Atlas core"],
        "a name that exists is not offered again as new"
    );
    assert_eq!(
        names(&group_options(&known, &chosen, "Finance")),
        Vec::<&str>::new(),
        "one already on the form offers nothing"
    );
    let new = group_options(&known, &chosen, " Book club ");
    assert_eq!(
        new.last().map(|o| (o.name.as_str(), o.is_new)),
        Some(("Book club", true))
    );
}

#[test]
fn the_picker_is_in_the_view_only_while_it_is_open() {
    let form = ada();
    let known = vec!["Atlas core".to_owned(), "Zeta".to_owned()];
    let mut context = ctx(&form);
    context.known_groups = &known;
    assert!(view(&context, &keymap()).group_picker.is_none());
    context.group_query = Some("z");
    let picker = view(&context, &keymap()).group_picker.expect("open");
    assert_eq!(picker.query, "z");
    assert_eq!(names(&picker.options), ["Zeta", "New group z"]);
}

#[test]
fn what_the_mail_says_is_offered_with_add_and_ignore_and_what_is_kept_can_go() {
    use postio_model::{DetailKind, SeenItem};
    let form = ada();
    let seen = [
        SeenItem {
            kind: DetailKind::Phone,
            value: "+1 555 0119".into(),
            kept: false,
        },
        SeenItem {
            kind: DetailKind::Url,
            value: "northwind.example".into(),
            kept: true,
        },
    ];
    let mut context = ctx(&form);
    context.seen = &seen;
    let rows = view(&context, &keymap()).seen;
    assert_eq!(rows[0].what, "+1 555 0119");
    assert_eq!(rows[0].from, "phone number in their signature");
    assert_eq!(rows[0].action, "Add phone");
    assert_eq!(rows[0].secondary.as_deref(), Some("Ignore"));
    assert_eq!(rows[1].action, "Remove");
    assert_eq!(rows[1].secondary, None);
}

#[test]
fn a_problem_is_said_once_save_is_asked_and_esc_says_it_is_armed() {
    let form = ContactForm::blank();
    let mut context = ctx(&form);
    assert_eq!(view(&context, &keymap()).problem, None);
    context.show_problem = true;
    context.armed = true;
    let shown = view(&context, &keymap());
    assert_eq!(shown.problem.as_deref(), Some("Add at least one address."));
    assert!(shown.armed.unwrap().contains("Esc again"));
    let mut initial = ContactForm::blank();
    initial.given = "A.".into();
    assert!(
        view(&ctx(&initial), &keymap())
            .address_note
            .ends_with("counts as A.")
    );
    let linux = Keymap::resolve_on(
        &postio_config::KeyBindings::default(),
        postio_config::paths::Platform::Freedesktop,
    );
    assert_eq!(
        view(&context, &linux).armed.as_deref(),
        Some("Press Escape again to discard your changes.")
    );
}
