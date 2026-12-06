use crate::search_support::shown;
use postio_config::paths::Platform;
use postio_core::CommandId;
use postio_focus::{Effect, FocusController, Input, Intent, NoRows, Policy, Section, SurfaceKind};
use postio_ui::keymap::KeyContext;

fn linux() -> FocusController {
    let mut focus = FocusController::new(Policy::for_platform(Platform::Freedesktop));
    let _ = focus.handle(Input::Keymap(postio_core::Keymap::resolve_on(
        &postio_config::KeyBindings::default(),
        Platform::Freedesktop,
    )));
    focus
}

fn press(focus: &mut FocusController, command: CommandId) -> Vec<Effect> {
    focus.handle_on(Input::Command(command), &NoRows)
}

fn sections(effects: &[Effect]) -> Vec<Section> {
    shown(effects)
        .into_iter()
        .filter_map(|intent| match intent {
            Intent::Section(section) => Some(section),
            _ => None,
        })
        .collect()
}

#[test]
fn go_to_today_shows_the_today_section_and_keeps_the_list_s_keys() {
    let mut focus = linux();
    let opened = press(&mut focus, CommandId::GoToToday);
    assert_eq!(sections(&opened), [Section::Today]);
    assert_eq!(focus.top_surface(), Some(SurfaceKind::Today));
    assert_eq!(focus.key_context(), KeyContext::List);
    assert_eq!(focus.section(), Section::Today);
}

#[test]
fn go_to_today_in_today_changes_nothing() {
    let mut focus = linux();
    let _ = press(&mut focus, CommandId::GoToToday);
    let again = press(&mut focus, CommandId::GoToToday);
    assert!(shown(&again).is_empty(), "{again:?}");
}

#[test]
fn mail_and_escape_leave_today_for_mail() {
    for leave in [CommandId::GoToMail, CommandId::Back] {
        let mut focus = linux();
        let _ = press(&mut focus, CommandId::GoToToday);
        let left = press(&mut focus, leave);
        assert!(shown(&left).contains(&Intent::CloseSurface(SurfaceKind::Today)));
        assert_eq!(sections(&left), [Section::Mail], "{leave:?}");
        assert_eq!(focus.top_surface(), None);
    }
}

#[test]
fn calendar_and_today_replace_each_other() {
    let mut focus = linux();
    let _ = press(&mut focus, CommandId::GoToCalendar);
    let today = press(&mut focus, CommandId::GoToToday);
    assert_eq!(focus.section(), Section::Today, "{today:?}");
    assert_eq!(focus.top_surface(), Some(SurfaceKind::Today));

    let _ = press(&mut focus, CommandId::GoToCalendar);
    assert_eq!(focus.section(), Section::Calendar);
    assert_ne!(focus.top_surface(), Some(SurfaceKind::Today));
}

#[test]
fn a_mac_without_the_surface_yet_ignores_the_key() {
    let mut focus = FocusController::new(Policy::for_platform(Platform::Apple));
    let effects = press(&mut focus, CommandId::GoToToday);
    assert!(shown(&effects).is_empty(), "{effects:?}");
    assert_eq!(focus.top_surface(), None);
}
