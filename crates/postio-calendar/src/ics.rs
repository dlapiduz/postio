use std::collections::BTreeSet;

use ical::component::IcalComponent;
use ical::ical::Ical;
use ical::param::IcalParam;
use ical::prop::{IcalProp, IcalPropKind, IcalPropName};
use ical::tree::cst::IcalCst;
use ical::tz::IcalTz;
use ical::value::IcalValue;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::CalendarError;

pub(crate) fn parse(ics: &[u8]) -> Result<IcalCst<'_>, CalendarError> {
    if let Ok(cst) = IcalCst::parse(ics) {
        return Ok(cst);
    }
    IcalCst::parse_recovering(ics)
        .calendars
        .into_iter()
        .find(|cst| cst.decode().components.iter().any(is_event))
        .ok_or(CalendarError::NotACalendar)
}

pub(crate) fn is_event(component: &IcalComponent<'_>) -> bool {
    &*component.name == "VEVENT"
}

pub(crate) fn events<'c, 'a>(
    calendar: &'c Ical<'a>,
) -> impl Iterator<Item = &'c IcalComponent<'a>> {
    calendar
        .components
        .iter()
        .filter(|component| is_event(component))
}

pub(crate) fn uids(calendar: &Ical<'_>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    events(calendar)
        .filter_map(|event| text(event, IcalPropKind::Uid))
        .filter(|uid| seen.insert(uid.clone()))
        .collect()
}

pub(crate) fn zones(calendar: &Ical<'_>, through_year: i32) -> Vec<IcalTz> {
    ical::tzdb::zones(&calendar.components, through_year)
}

pub(crate) fn props<'c, 'a>(
    component: &'c IcalComponent<'a>,
    kind: IcalPropKind,
) -> impl Iterator<Item = &'c IcalProp<'a>> {
    component
        .props
        .iter()
        .filter(move |prop| matches!(prop.name, IcalPropName::Kind(found) if found == kind))
}

pub(crate) fn has(component: &IcalComponent<'_>, kind: IcalPropKind) -> bool {
    props(component, kind).next().is_some()
}

pub(crate) fn text(component: &IcalComponent<'_>, kind: IcalPropKind) -> Option<String> {
    props(component, kind).find_map(|prop| match &prop.value {
        IcalValue::Text(text) => Some(text.0.trim().to_owned()),
        _ => None,
    })
}

pub(crate) fn integer(component: &IcalComponent<'_>, kind: IcalPropKind) -> Option<i64> {
    props(component, kind).find_map(|prop| match &prop.value {
        IcalValue::Integer(number) => number.get(),
        _ => None,
    })
}

pub(crate) fn address(prop: &IcalProp<'_>) -> Option<String> {
    match &prop.value {
        IcalValue::CalAddress(address) => {
            let address = address.0.trim();
            let bare = address
                .get(..7)
                .filter(|scheme| scheme.eq_ignore_ascii_case("mailto:"))
                .map_or(address, |_| &address[7..]);
            (!bare.is_empty()).then(|| bare.to_owned())
        }
        _ => None,
    }
}

pub(crate) fn param<'p>(
    prop: &'p IcalProp<'_>,
    pick: fn(&'p IcalParam<'_>) -> Option<&'p str>,
) -> Option<&'p str> {
    prop.params.iter().find_map(pick)
}

pub(crate) fn raw_value(prop: &IcalProp<'_>) -> String {
    match &prop.value {
        IcalValue::DateTime(at) => at.0.trim().to_owned(),
        IcalValue::Date(day) => day.0.trim().to_owned(),
        _ => String::new(),
    }
}

fn civil(at: jiff::civil::DateTime) -> ical::recur::IcalRecurDateTime {
    ical::recur::IcalRecurDateTime {
        year: i32::from(at.year()),
        month: at.month() as u8,
        day: at.day() as u8,
        hour: at.hour() as u8,
        minute: at.minute() as u8,
        second: at.second() as u8,
    }
}

pub(crate) fn utc_year(at: Timestamp) -> i32 {
    i32::from(TimeZone::UTC.to_datetime(at).year())
}

pub(crate) fn zone_local(tzid: &str, at: Timestamp) -> Option<jiff::civil::DateTime> {
    let zone = ical::tzdb::zone(tzid, utc_year(at) + 1)?;
    let local = zone.local(at.as_second());
    jiff::civil::DateTime::new(
        i16::try_from(local.year).ok()?,
        i8::try_from(local.month).ok()?,
        i8::try_from(local.day).ok()?,
        i8::try_from(local.hour).ok()?,
        i8::try_from(local.minute).ok()?,
        i8::try_from(local.second).ok()?,
        0,
    )
    .ok()
}

pub(crate) fn zone_instant(tzid: &str, at: jiff::civil::DateTime) -> Option<Timestamp> {
    let zone = ical::tzdb::zone(tzid, i32::from(at.year()) + 1)?;
    let wanted = civil(at);
    Timestamp::from_second(zone.resolve(wanted).instant(wanted)?).ok()
}
