use postio_config::paths::Platform;
use postio_core::{Availability, CommandId, Context, Frontend, Scope, registry};
use postio_model::AccountId;

const SECTIONED: &[Context] = &[
    Context::List,
    Context::Conversation,
    Context::Reader,
    Context::Search,
    Context::Sidebar,
    Context::Results,
    Context::Contacts,
    Context::Calendar,
    Context::CalendarWindow,
];

#[test]
fn g_y_and_mod_3_go_to_today_from_every_section() {
    let spec = registry::get(CommandId::GoToToday);
    assert_eq!(spec.default_binding, "g y");
    assert_eq!(spec.alternate_bindings, ["mod+3"]);
    for context in SECTIONED {
        let linux = registry::lookup_binding_on(*context, "ctrl+3", Platform::Freedesktop);
        let mac = registry::lookup_binding_on(*context, "cmd+3", Platform::Apple);
        for found in [linux, mac] {
            assert_eq!(
                found.map(|spec| spec.id.as_str()),
                Some("go_to_today"),
                "{context}"
            );
        }
    }
}

#[test]
fn the_terminal_reaches_today_on_g_y() {
    assert!(
        registry::get(CommandId::GoToToday)
            .requires
            .met_by(Availability {
                frontend: Frontend::Terminal,
                ..Availability::open(Scope::Account(AccountId::new(1)))
            })
    );
}
