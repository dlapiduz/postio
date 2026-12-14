use std::borrow::Cow;

use ical::component::{IcalComponent, IcalComponentKind};
use ical::ical::Ical;
use ical::param::IcalParam;
use ical::prop::IcalProp;
use ical::tree::cst::{IcalCst, IcalItem};
use ical::tree::line::IcalLine;
use ical::tree::value::cursor::IcalValueCursor;
use ical::value::IcalValue;
use ical::value::cal_address::IcalCalAddress;
use ical::value::datetime::{IcalDate, IcalDateTime};
use ical::value::text::IcalText;
use ical::version::IcalVersion;
use jiff::civil::{Date, DateTime, Weekday};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use postio_model::EmailAddress;
use postio_model::calendar::{ConflictField, ConflictSide, Frequency, Repeat};

use crate::{CalendarError, Method};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Edits {
    pub title: Option<String>,
    pub location: Option<String>,
    pub notes: Option<String>,
    pub start: Option<Timestamp>,
    pub end: Option<Timestamp>,
    pub shift: Option<SignedDuration>,
    pub length: Option<SignedDuration>,
    pub timing: Option<Timing>,
    /// `Some(None)` stops the series; one occurrence never takes a rule.
    pub repeat: Option<Option<Repeat>>,
    /// Minutes before the start; every alarm the event had is replaced.
    pub alarms: Option<Vec<i64>>,
    pub attendees: Option<Vec<EmailAddress>>,
    /// Written only when guests are added to an event that names no organiser.
    pub organiser: Option<EmailAddress>,
}

/// How a start and an end are kept: as dates, or as wall-clock times in an IANA zone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Timing {
    Days,
    In(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    All,
    This(String),
    ThisAndFollowing(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edited {
    pub object: Vec<u8>,
    pub split: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewEvent {
    pub uid: String,
    pub title: String,
    pub start: Timestamp,
    pub end: Timestamp,
    pub all_day: bool,
    pub location: String,
    pub notes: String,
    pub organiser: Option<EmailAddress>,
    pub attendees: Vec<EmailAddress>,
    pub alarms: Vec<i64>,
    pub repeat: Option<Repeat>,
    /// The IANA zone a timed start is kept in; `None` keeps it in UTC.
    pub zone: Option<String>,
}

fn parse_owned(ics: &[u8]) -> Result<IcalCst<'static>, CalendarError> {
    IcalCst::parse(ics)
        .map(IcalCst::into_static)
        .map_err(|_| CalendarError::NotACalendar)
}

fn is_event(cst: &IcalCst<'_>) -> bool {
    cst.begin
        .as_ref()
        .is_some_and(|begin| begin.raw_value_str().eq_ignore_ascii_case("VEVENT"))
}

fn lines<'c, 'a>(cst: &'c IcalCst<'a>, name: &'c str) -> impl Iterator<Item = &'c IcalLine<'a>> {
    cst.items.iter().filter_map(move |item| match item {
        IcalItem::Prop(line) if line.name.get().eq_ignore_ascii_case(name) => Some(line),
        _ => None,
    })
}

fn line_mut<'c, 'a>(cst: &'c mut IcalCst<'a>, name: &str) -> Option<&'c mut IcalLine<'a>> {
    cst.items.iter_mut().find_map(|item| match item {
        IcalItem::Prop(line) if line.name.get().eq_ignore_ascii_case(name) => Some(line),
        _ => None,
    })
}

fn rid_of(cst: &IcalCst<'_>) -> Option<String> {
    lines(cst, "RECURRENCE-ID")
        .next()
        .map(|line| line.raw_value_str().trim().to_owned())
}

fn drop_lines(cst: &mut IcalCst<'_>, names: &[&str]) {
    cst.items.retain(|item| match item {
        IcalItem::Prop(line) => !names
            .iter()
            .any(|name| line.name.get().eq_ignore_ascii_case(name)),
        _ => true,
    });
}

fn insert_line<'a>(cst: &mut IcalCst<'a>, line: IcalLine<'a>) {
    let at = cst
        .items
        .iter()
        .position(|item| matches!(item, IcalItem::Component(_)))
        .unwrap_or(cst.items.len());
    cst.items.insert(at, IcalItem::Prop(line));
}

fn set_text(line: &mut IcalLine<'_>, value: &str) {
    IcalValueCursor { line }.set_text(value);
}

fn set_or_add(cst: &mut IcalCst<'static>, name: &'static str, value: &str) {
    match line_mut(cst, name) {
        Some(line) => set_text(line, value),
        None => {
            let mut line = IcalLine::text(name, "");
            set_text(&mut line, value);
            insert_line(cst, line);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Civil {
    Day(Date),
    Local(DateTime),
    Utc(DateTime),
}

impl Civil {
    fn read(text: &str) -> Option<Civil> {
        let text = text.trim();
        if let Some(utc) = text.strip_suffix('Z') {
            return DateTime::strptime("%Y%m%dT%H%M%S", utc)
                .ok()
                .map(Civil::Utc);
        }
        if text.len() == 8 {
            return Date::strptime("%Y%m%d", text).ok().map(Civil::Day);
        }
        DateTime::strptime("%Y%m%dT%H%M%S", text)
            .ok()
            .map(Civil::Local)
    }

    fn write(self) -> String {
        match self {
            Civil::Day(day) => day.strftime("%Y%m%d").to_string(),
            Civil::Local(at) => at.strftime("%Y%m%dT%H%M%S").to_string(),
            Civil::Utc(at) => at.strftime("%Y%m%dT%H%M%SZ").to_string(),
        }
    }

    fn shifted(self, by: SignedDuration) -> Civil {
        match self {
            Civil::Day(day) => Civil::Day(day + by),
            Civil::Local(at) => Civil::Local(at + by),
            Civil::Utc(at) => Civil::Utc(at + by),
        }
    }
}

fn tzid(line: &IcalLine<'_>) -> Option<String> {
    line.params
        .iter()
        .find(|param| param.name.get().eq_ignore_ascii_case("TZID"))
        .and_then(|param| param.values.first())
        .map(|value| value.get().trim_matches('"').to_owned())
}

fn civil_for(line: &IcalLine<'_>, at: Timestamp, reader: &TimeZone) -> Option<Civil> {
    let held = Civil::read(&line.raw_value_str())?;
    Some(match held {
        Civil::Day(_) => Civil::Day(reader.to_datetime(at).date()),
        Civil::Utc(_) => Civil::Utc(TimeZone::UTC.to_datetime(at)),
        Civil::Local(_) => match tzid(line).and_then(|zone| crate::ics::zone_local(&zone, at)) {
            Some(local) => Civil::Local(local),
            None => Civil::Local(reader.to_datetime(at)),
        },
    })
}

fn apply(event: &mut IcalCst<'static>, edits: &Edits, reader: &TimeZone) {
    change(event, edits, reader);
    bump_sequence(event);
}

fn change(event: &mut IcalCst<'static>, edits: &Edits, reader: &TimeZone) {
    if let Some(title) = &edits.title {
        set_or_add(event, "SUMMARY", title);
    }
    for (name, said) in [("LOCATION", &edits.location), ("DESCRIPTION", &edits.notes)] {
        if let Some(said) = said
            && (!said.is_empty() || lines(event, name).next().is_some())
        {
            set_or_add(event, name, said);
        }
    }
    for (name, at) in [("DTSTART", edits.start), ("DTEND", edits.end)] {
        let Some(at) = at else { continue };
        if let Some(line) = line_mut(event, name)
            && let Some(civil) = civil_for(line, at, reader)
        {
            set_text(line, &civil.write());
        }
    }
    for name in ["DTSTART", "DTEND"] {
        if let Some(line) = line_mut(event, name) {
            move_line(line, edits.shift, edits.timing.as_ref(), reader);
        }
    }
    let first = lines(event, "DTSTART").next().cloned();
    let a_day = (edits.timing == Some(Timing::Days)
        && length_of(event).is_none_or(|length| length <= SignedDuration::ZERO))
    .then(|| SignedDuration::from_hours(24));
    if let Some(length) = edits.length.or(a_day)
        && let Some(start) = first
        && let Some(civil) = Civil::read(&start.raw_value_str())
    {
        let end = civil.shifted(length).write();
        match line_mut(event, "DTEND") {
            Some(line) => set_text(line, &end),
            None => {
                drop_lines(event, &["DURATION"]);
                let mut line = start;
                line.name = ical::tree::leaf::IcalLeaf::from("DTEND");
                set_text(&mut line, &end);
                insert_line(event, line);
            }
        }
    }
    if let Some(repeat) = &edits.repeat
        && rid_of(event).is_none()
    {
        drop_lines(event, &["RRULE", "EXRULE"]);
        match repeat {
            Some(repeat) => {
                if let Some(line) = rule_line(repeat, event, reader) {
                    insert_line(event, line);
                }
            }
            None => drop_lines(event, &["RDATE", "EXDATE"]),
        }
    }
    if let Some(minutes) = &edits.alarms {
        event.items.retain(|item| !is_alarm(item));
        let said = lines(event, "SUMMARY")
            .next()
            .map(|line| line.raw_value_str().into_owned())
            .unwrap_or_default();
        for minutes in minutes {
            event.push_component(alarm(*minutes, &said));
        }
    }
    if let Some(wanted) = &edits.attendees {
        invite(event, wanted, edits.organiser.as_ref());
    }
}

fn raw_line(text: &str) -> Option<IcalLine<'static>> {
    let mut holder: IcalCst<'static> = IcalCst::empty("VEVENT");
    holder.push_raw(text).ok()?;
    holder.items.into_iter().find_map(|item| match item {
        IcalItem::Prop(line) => Some(line),
        _ => None,
    })
}

fn local_in(held: Civil, zone: Option<&str>, target: &TimeZone) -> Option<DateTime> {
    Some(match held {
        Civil::Day(day) => day.at(0, 0, 0, 0),
        Civil::Utc(at) => target.to_datetime(TimeZone::UTC.to_timestamp(at).ok()?),
        Civil::Local(at) => match zone.and_then(|zone| crate::ics::zone_instant(zone, at)) {
            Some(instant) => target.to_datetime(instant),
            None => at,
        },
    })
}

fn retime(line: &mut IcalLine<'static>, timing: &Timing, reader: &TimeZone) {
    let target = match timing {
        Timing::Days => reader.clone(),
        Timing::In(zone) => match TimeZone::get(zone) {
            Ok(zone) => zone,
            Err(_) => return,
        },
    };
    let zone = tzid(line);
    let values: Option<Vec<String>> = line
        .raw_value_str()
        .split(',')
        .map(|value| {
            let local = local_in(Civil::read(value)?, zone.as_deref(), &target)?;
            Some(
                match timing {
                    Timing::Days => Civil::Day(local.date()),
                    Timing::In(_) => Civil::Local(local),
                }
                .write(),
            )
        })
        .collect();
    let form = match timing {
        Timing::Days => "VALUE=DATE".to_owned(),
        Timing::In(zone) => format!("TZID={zone}"),
    };
    if let Some(values) = values
        && let Some(rebuilt) = raw_line(&format!("{};{form}:{}", line.name.get(), values.join(",")))
    {
        *line = rebuilt;
    }
}

fn move_line(
    line: &mut IcalLine<'static>,
    by: Option<SignedDuration>,
    timing: Option<&Timing>,
    reader: &TimeZone,
) {
    let dated = line
        .raw_value_str()
        .split(',')
        .next()
        .is_some_and(|value| matches!(Civil::read(value), Some(Civil::Day(_))));
    // A date gains its clock before it moves and a time moves before it loses its clock, so the
    // hours of the move are never rounded away.
    let clock_first = dated && matches!(timing, Some(Timing::In(_)));
    if clock_first && let Some(timing) = timing {
        retime(line, timing, reader);
    }
    if let Some(by) = by {
        let shifted: Option<Vec<String>> = line
            .raw_value_str()
            .split(',')
            .map(|value| Civil::read(value).map(|civil| civil.shifted(by).write()))
            .collect();
        if let Some(shifted) = shifted {
            IcalValueCursor { line }.set_list(&shifted);
        }
    }
    if !clock_first && let Some(timing) = timing {
        retime(line, timing, reader);
    }
}

fn rule_line(
    repeat: &Repeat,
    event: &IcalCst<'static>,
    reader: &TimeZone,
) -> Option<IcalLine<'static>> {
    let mut parts = vec![format!(
        "FREQ={}",
        match repeat.frequency {
            Frequency::Daily => "DAILY",
            Frequency::Weekly => "WEEKLY",
            Frequency::Monthly => "MONTHLY",
            Frequency::Yearly => "YEARLY",
        }
    )];
    if repeat.interval > 1 {
        parts.push(format!("INTERVAL={}", repeat.interval));
    }
    if !repeat.weekdays.is_empty() {
        let days: Vec<&str> = repeat
            .weekdays
            .iter()
            .map(|day| match day {
                Weekday::Monday => "MO",
                Weekday::Tuesday => "TU",
                Weekday::Wednesday => "WE",
                Weekday::Thursday => "TH",
                Weekday::Friday => "FR",
                Weekday::Saturday => "SA",
                Weekday::Sunday => "SU",
            })
            .collect();
        parts.push(format!("BYDAY={}", days.join(",")));
    }
    if let Some(until) = repeat.until {
        let start = lines(event, "DTSTART").next()?;
        let last = until.at(23, 59, 59, 0);
        // RFC 5545 3.3.10: UNTIL is a date beside a date start and UTC beside a zoned one.
        let until = match Civil::read(&start.raw_value_str())? {
            Civil::Day(_) => Civil::Day(until),
            Civil::Utc(_) => Civil::Utc(TimeZone::UTC.to_datetime(reader.to_timestamp(last).ok()?)),
            Civil::Local(_) => match tzid(start) {
                Some(zone) => {
                    Civil::Utc(TimeZone::UTC.to_datetime(crate::ics::zone_instant(&zone, last)?))
                }
                None => Civil::Local(last),
            },
        };
        parts.push(format!("UNTIL={}", until.write()));
    } else if let Some(count) = repeat.count {
        parts.push(format!("COUNT={count}"));
    }
    raw_line(&format!("RRULE:{}", parts.join(";")))
}

fn alarm(minutes: i64, said: &str) -> IcalCst<'static> {
    let mut alarm = IcalCst::empty("VALARM");
    alarm.push_line(IcalLine::text("ACTION", "DISPLAY"));
    let mut description = IcalLine::text("DESCRIPTION", "");
    set_text(&mut description, said);
    alarm.push_line(description);
    alarm.push_line(IcalLine::text("TRIGGER", format!("-PT{}M", minutes.max(0))));
    alarm
}

fn invite(event: &mut IcalCst<'static>, wanted: &[EmailAddress], organiser: Option<&EmailAddress>) {
    let key = |address: &str| {
        let address = address.trim();
        address
            .get(..7)
            .filter(|scheme| scheme.eq_ignore_ascii_case("mailto:"))
            .map_or(address, |_| &address[7..])
            .to_ascii_lowercase()
    };
    let asked: Vec<String> = wanted.iter().map(|who| key(&who.address)).collect();
    let mut staying = Vec::new();
    event.items.retain(|item| match item {
        IcalItem::Prop(line) if line.name.get().eq_ignore_ascii_case("ATTENDEE") => {
            let who = key(&line.raw_value_str());
            let stays = asked.contains(&who);
            if stays {
                staying.push(who);
            }
            stays
        }
        _ => true,
    });
    if !wanted.is_empty()
        && lines(event, "ORGANIZER").next().is_none()
        && let Some(organiser) = organiser
    {
        event.push(person("ORGANIZER", organiser));
    }
    for who in wanted {
        if !staying.contains(&key(&who.address)) {
            event.push(person("ATTENDEE", who));
        }
    }
}

fn describe_zone(root: &mut IcalCst<'static>, timing: Option<&Timing>) {
    let Some(Timing::In(zone)) = timing else {
        return;
    };
    let names = |child: &IcalCst<'_>, kind: &str| {
        child
            .begin
            .as_ref()
            .is_some_and(|begin| begin.raw_value_str().eq_ignore_ascii_case(kind))
    };
    let described = root.items.iter().any(|item| {
        matches!(item, IcalItem::Component(child)
            if names(child, "VTIMEZONE")
                && lines(child, "TZID").any(|line| line.raw_value_str().trim() == zone))
    });
    if described {
        return;
    }
    let anchor = root
        .items
        .iter()
        .find_map(|item| match item {
            IcalItem::Component(child) if is_event(child) => {
                match Civil::read(&lines(child, "DTSTART").next()?.raw_value_str())? {
                    Civil::Day(day) => Some(day.at(0, 0, 0, 0)),
                    Civil::Local(at) | Civil::Utc(at) => Some(at),
                }
            }
            _ => None,
        })
        .and_then(|at| TimeZone::UTC.to_timestamp(at).ok())
        .map_or(0, Timestamp::as_second);
    if let Some(vtimezone) = ical::tzdb::vtimezone(zone, anchor) {
        let at = root
            .items
            .iter()
            .position(|item| matches!(item, IcalItem::Component(_)))
            .unwrap_or(root.items.len());
        root.items
            .insert(at, IcalItem::Component(Box::new(vtimezone)));
    }
}

pub fn with_uid(ics: &[u8], uid: &str) -> Result<Vec<u8>, CalendarError> {
    let mut root = parse_owned(ics)?;
    drop_lines(&mut root, &["METHOD"]);
    for item in &mut root.items {
        if let IcalItem::Component(child) = item
            && is_event(child)
        {
            set_or_add(child, "UID", uid);
            set_or_add(child, "SEQUENCE", "0");
        }
    }
    Ok(root.to_bytes())
}

fn bump_sequence(event: &mut IcalCst<'static>) {
    let next = lines(event, "SEQUENCE")
        .next()
        .and_then(|line| line.raw_value_str().trim().parse::<u32>().ok())
        .map_or(1, |sequence| sequence.saturating_add(1));
    set_or_add(event, "SEQUENCE", &next.to_string());
}

fn move_exceptions(
    root: &mut IcalCst<'static>,
    by: Option<SignedDuration>,
    timing: Option<&Timing>,
    reader: &TimeZone,
) {
    for item in &mut root.items {
        let IcalItem::Component(child) = item else {
            continue;
        };
        if !is_event(child) {
            continue;
        }
        let overriding = rid_of(child).is_some();
        for item in &mut child.items {
            let IcalItem::Prop(line) = item else { continue };
            let name = line.name.get().to_ascii_uppercase();
            if matches!(name.as_str(), "EXDATE" | "RDATE" | "RECURRENCE-ID") {
                move_line(line, by, timing, reader);
            } else if overriding && matches!(name.as_str(), "DTSTART" | "DTEND") {
                move_line(line, by, None, reader);
            }
        }
    }
}

fn master_index(root: &IcalCst<'_>) -> Option<usize> {
    root.items.iter().position(|item| {
        matches!(item, IcalItem::Component(child) if is_event(child) && rid_of(child).is_none())
    })
}

fn component_mut<'c>(root: &'c mut IcalCst<'static>, index: usize) -> &'c mut IcalCst<'static> {
    match &mut root.items[index] {
        IcalItem::Component(child) => child,
        _ => unreachable!("an index master_index found"),
    }
}

fn length_of(master: &IcalCst<'_>) -> Option<SignedDuration> {
    let start = Civil::read(&lines(master, "DTSTART").next()?.raw_value_str())?;
    let end = Civil::read(&lines(master, "DTEND").next()?.raw_value_str())?;
    Some(match (start, end) {
        (Civil::Day(a), Civil::Day(b)) => a.duration_until(b),
        (Civil::Local(a), Civil::Local(b)) | (Civil::Utc(a), Civil::Utc(b)) => a.duration_until(b),
        _ => return None,
    })
}

fn instance_of(master: &IcalCst<'static>, rid: &str) -> Option<IcalCst<'static>> {
    let mut instance = master.clone();
    drop_lines(&mut instance, &["RRULE", "RDATE", "EXDATE", "EXRULE"]);
    let start_line = lines(master, "DTSTART").next()?.clone();
    let start = Civil::read(rid)?;
    let mut recurrence = start_line.clone();
    recurrence.name = ical::tree::leaf::IcalLeaf::from("RECURRENCE-ID");
    set_text(&mut recurrence, rid);
    insert_line(&mut instance, recurrence);
    if let Some(line) = line_mut(&mut instance, "DTSTART") {
        set_text(line, &start.write());
    }
    if let (Some(length), Some(line)) = (length_of(master), line_mut(&mut instance, "DTEND")) {
        set_text(line, &start.shifted(length).write());
    }
    Some(instance)
}

pub fn patch(
    ics: &[u8],
    edits: &Edits,
    scope: &Scope,
    reader: &TimeZone,
) -> Result<Edited, CalendarError> {
    let mut root = parse_owned(ics)?;
    let master = master_index(&root).ok_or(CalendarError::NoEvent)?;
    match scope {
        Scope::All => {
            apply(component_mut(&mut root, master), edits, reader);
            if edits.repeat == Some(None) {
                root.items.retain(|item| {
                    !matches!(item, IcalItem::Component(child)
                        if is_event(child) && rid_of(child).is_some())
                });
            }
            move_exceptions(&mut root, edits.shift, edits.timing.as_ref(), reader);
            describe_zone(&mut root, edits.timing.as_ref());
            Ok(Edited {
                object: root.to_bytes(),
                split: None,
            })
        }
        Scope::This(rid) => {
            let existing = root.items.iter().position(|item| {
                matches!(item, IcalItem::Component(child)
                    if is_event(child) && rid_of(child).as_deref() == Some(rid.as_str()))
            });
            let at = match existing {
                Some(at) => at,
                None => {
                    let instance = instance_of(component_mut(&mut root, master), rid)
                        .ok_or(CalendarError::NoStart)?;
                    root.push_component(instance);
                    root.items.len() - 1
                }
            };
            apply(component_mut(&mut root, at), edits, reader);
            describe_zone(&mut root, edits.timing.as_ref());
            Ok(Edited {
                object: root.to_bytes(),
                split: None,
            })
        }
        Scope::ThisAndFollowing(rid) => {
            let mut next = root.clone();
            let following = end_series_before(&mut root, master, rid)?;
            let template = component_mut(&mut next, master);
            let mut first = instance_of(template, rid).ok_or(CalendarError::NoStart)?;
            drop_lines(&mut first, &["RECURRENCE-ID"]);
            for name in ["EXDATE", "RDATE"] {
                for mut line in lines(template, name).cloned() {
                    if keep_dates(&mut line, rid, true) {
                        insert_line(&mut first, line);
                    }
                }
            }
            if let Some(rule) = following {
                insert_line(&mut first, rule);
            }
            let uid = format!(
                "{}-{rid}",
                lines(template, "UID")
                    .next()
                    .map(|line| line.raw_value_str().into_owned())
                    .unwrap_or_default()
            );
            set_or_add(&mut first, "UID", &uid);
            apply(&mut first, edits, reader);
            *template = first;
            next.items.retain_mut(|item| {
                let IcalItem::Component(child) = item else {
                    return true;
                };
                let Some(slot) = rid_of(child).filter(|_| is_event(child)) else {
                    return true;
                };
                if edits.repeat == Some(None) || slot < *rid {
                    return false;
                }
                set_or_add(child, "UID", &uid);
                true
            });
            move_exceptions(&mut next, edits.shift, edits.timing.as_ref(), reader);
            describe_zone(&mut next, edits.timing.as_ref());
            Ok(Edited {
                object: root.to_bytes(),
                split: Some(next.to_bytes()),
            })
        }
    }
}

fn keep_dates(line: &mut IcalLine<'_>, rid: &str, following: bool) -> bool {
    let values = line.raw_value_str().into_owned();
    let dates: Vec<_> = values
        .split(',')
        .filter(|date| (*date >= rid) == following)
        .collect();
    if dates.is_empty() {
        return false;
    }
    IcalValueCursor { line }.set_list(&dates);
    true
}

fn following_rule(
    rule: &IcalLine<'static>,
    start: &IcalLine<'_>,
    rid: &str,
) -> Result<Option<IcalLine<'static>>, CalendarError> {
    use ical::recur::{IcalRecurDateTime, IcalRecurRule, expand::IcalRecurExpand};

    let parsed =
        IcalRecurRule::parse(&rule.raw_value_str()).map_err(|_| CalendarError::NotACalendar)?;
    let Some(count) = parsed.count else {
        // An RDATE can be later than the final slot of the rule.
        if let Some(last) = parsed.until {
            let slot = Civil::read(rid).ok_or(CalendarError::NoStart)?;
            let at = IcalRecurDateTime::parse(&until_for(start, slot).write())
                .map_err(|_| CalendarError::NoStart)?;
            if last < at {
                return Ok(None);
            }
        }
        return Ok(Some(rule.clone()));
    };
    let first =
        IcalRecurDateTime::parse(&start.raw_value_str()).map_err(|_| CalendarError::NoStart)?;
    let split = IcalRecurDateTime::parse(rid).map_err(|_| CalendarError::NoStart)?;
    // COUNT counts the rule's slots, including skipped or moved ones. Expanding the displayed
    // events would count RDATEs instead and truncate a long series at the display limit.
    let mut slots = IcalRecurExpand::new(parsed, first);
    if let Some(zone) = tzid(start).and_then(|name| ical::tzdb::zone(&name, split.year + 1)) {
        slots = slots.in_zone(zone);
    }
    let used = slots
        .take_while(|slot| *slot < split)
        .take(crate::MAX_OCCURRENCES + 1)
        .count();
    if used > crate::MAX_OCCURRENCES {
        return Err(CalendarError::SeriesTooLong);
    }
    let remaining = count.saturating_sub(used as u32);
    if remaining == 0 {
        return Ok(None);
    }
    Ok(limited_rule(rule, &format!("COUNT={remaining}")))
}

fn until_for(start: &IcalLine<'_>, slot: Civil) -> Civil {
    match slot {
        Civil::Local(at) => {
            match tzid(start).and_then(|zone| crate::ics::zone_instant(&zone, at)) {
                Some(instant) => Civil::Utc(TimeZone::UTC.to_datetime(instant)),
                None => slot,
            }
        }
        _ => slot,
    }
}

// Rebuilt raw because a text value would escape the rule's separators.
fn limited_rule(rule: &IcalLine<'_>, limit: &str) -> Option<IcalLine<'static>> {
    let held = rule.raw_value_str();
    let parts: Vec<&str> = held
        .split(';')
        .filter(|part| {
            let upper = part.to_ascii_uppercase();
            !upper.starts_with("COUNT=") && !upper.starts_with("UNTIL=")
        })
        .chain([limit])
        .collect();
    raw_line(&format!("RRULE:{}", parts.join(";")))
}

fn end_series_before(
    root: &mut IcalCst<'static>,
    master: usize,
    rid: &str,
) -> Result<Option<IcalLine<'static>>, CalendarError> {
    let start_line = lines(component_mut(root, master), "DTSTART")
        .next()
        .cloned()
        .ok_or(CalendarError::NoStart)?;
    let slot = Civil::read(rid).ok_or(CalendarError::NoStart)?;
    let step = match slot {
        Civil::Day(_) => SignedDuration::from_hours(24),
        _ => SignedDuration::from_secs(1),
    };
    let until = until_for(&start_line, slot.shifted(-step));
    let event = component_mut(root, master);
    let following = if let Some(line) = line_mut(event, "RRULE") {
        let following = following_rule(line, &start_line, rid)?;
        if following.is_some() {
            *line = limited_rule(line, &format!("UNTIL={}", until.write()))
                .ok_or(CalendarError::NotACalendar)?;
        }
        following
    } else {
        None
    };
    event.items.retain_mut(|item| match item {
        IcalItem::Prop(line)
            if matches!(
                line.name.get().to_ascii_uppercase().as_str(),
                "RDATE" | "EXDATE"
            ) =>
        {
            keep_dates(line, rid, false)
        }
        _ => true,
    });
    bump_sequence(event);
    root.items.retain(|item| match item {
        IcalItem::Component(child) if is_event(child) => {
            rid_of(child).is_none_or(|other| other.as_str() < rid)
        }
        _ => true,
    });
    Ok(following)
}

pub fn remove(ics: &[u8], scope: &Scope) -> Result<Option<Vec<u8>>, CalendarError> {
    let mut root = parse_owned(ics)?;
    let master = master_index(&root).ok_or(CalendarError::NoEvent)?;
    match scope {
        Scope::All => Ok(None),
        Scope::This(rid) => {
            root.items.retain(|item| match item {
                IcalItem::Component(child) if is_event(child) => {
                    rid_of(child).as_deref() != Some(rid.as_str())
                }
                _ => true,
            });
            let master = master_index(&root).ok_or(CalendarError::NoEvent)?;
            let event = component_mut(&mut root, master);
            let mut exdate = lines(event, "DTSTART")
                .next()
                .cloned()
                .ok_or(CalendarError::NoStart)?;
            exdate.name = ical::tree::leaf::IcalLeaf::from("EXDATE");
            set_text(&mut exdate, rid);
            insert_line(event, exdate);
            bump_sequence(event);
            Ok(Some(root.to_bytes()))
        }
        Scope::ThisAndFollowing(rid) => {
            end_series_before(&mut root, master, rid)?;
            Ok(Some(root.to_bytes()))
        }
    }
}

pub fn request(ics: &[u8], method: Method) -> Result<Vec<u8>, CalendarError> {
    let mut root = parse_owned(ics)?;
    drop_lines(&mut root, &["METHOD"]);
    let word = match method {
        Method::Cancel => "CANCEL",
        Method::Request | Method::Other => "REQUEST",
    };
    insert_line(&mut root, IcalLine::text("METHOD", word));
    if method == Method::Cancel {
        for item in &mut root.items {
            if let IcalItem::Component(child) = item
                && is_event(child)
            {
                set_or_add(child, "STATUS", "CANCELLED");
            }
        }
    }
    Ok(root.to_bytes())
}

fn text(name: &'static str, value: &str) -> IcalProp<'static> {
    IcalProp {
        name: name.into(),
        params: Vec::new(),
        value: IcalValue::Text(IcalText(Cow::Owned(value.to_owned()))),
    }
}

fn person(name: &'static str, address: &EmailAddress) -> IcalProp<'static> {
    let mut params = Vec::new();
    if let Some(cn) = address.name.as_deref().filter(|cn| !cn.trim().is_empty()) {
        params.push(IcalParam::Cn(Cow::Owned(cn.to_owned())));
    }
    if name == "ATTENDEE" {
        params.push(IcalParam::PartStat(Cow::Borrowed("NEEDS-ACTION")));
        params.push(IcalParam::Rsvp(Cow::Borrowed("TRUE")));
    }
    IcalProp {
        name: name.into(),
        params,
        value: IcalValue::CalAddress(IcalCalAddress(Cow::Owned(format!(
            "mailto:{}",
            address.address
        )))),
    }
}

fn utc(at: Timestamp) -> String {
    at.strftime("%Y%m%dT%H%M%SZ").to_string()
}

pub fn new_object(event: &NewEvent, stamp: Timestamp, reader: &TimeZone) -> Vec<u8> {
    let mut props = vec![
        text("UID", &event.uid),
        IcalProp {
            name: "DTSTAMP".into(),
            params: Vec::new(),
            value: IcalValue::DateTime(IcalDateTime(Cow::Owned(utc(stamp)))),
        },
    ];
    let time = |name: &'static str, at: Timestamp| {
        if event.all_day {
            IcalProp {
                name: name.into(),
                params: vec![IcalParam::Value(Cow::Borrowed("DATE"))],
                value: IcalValue::Date(IcalDate(Cow::Owned(
                    reader.to_datetime(at).date().strftime("%Y%m%d").to_string(),
                ))),
            }
        } else {
            IcalProp {
                name: name.into(),
                params: Vec::new(),
                value: IcalValue::DateTime(IcalDateTime(Cow::Owned(utc(at)))),
            }
        }
    };
    props.push(time("DTSTART", event.start));
    props.push(time("DTEND", event.end));
    props.push(text("SUMMARY", &event.title));
    if !event.location.is_empty() {
        props.push(text("LOCATION", &event.location));
    }
    if !event.notes.is_empty() {
        props.push(text("DESCRIPTION", &event.notes));
    }
    props.push(text("SEQUENCE", "0"));
    if let Some(organiser) = &event.organiser
        && !event.attendees.is_empty()
    {
        props.push(person("ORGANIZER", organiser));
    }
    props.extend(
        event
            .attendees
            .iter()
            .map(|attendee| person("ATTENDEE", attendee)),
    );
    let alarms = event
        .alarms
        .iter()
        .map(|minutes| IcalComponent {
            name: IcalComponentKind::VAlarm.into(),
            props: vec![
                text("ACTION", "DISPLAY"),
                text("DESCRIPTION", &event.title),
                IcalProp {
                    name: "TRIGGER".into(),
                    params: Vec::new(),
                    value: IcalValue::Duration(ical::value::duration::IcalDuration(Cow::Owned(
                        format!("-PT{}M", (*minutes).max(0)),
                    ))),
                },
            ],
            components: Vec::new(),
        })
        .collect();
    let calendar = Ical {
        version: IcalVersion::V2_0,
        props: vec![text("PRODID", "-//Postio//Postio//EN")],
        components: vec![IcalComponent {
            name: IcalComponentKind::VEvent.into(),
            props,
            components: alarms,
        }],
    };
    let written = calendar.to_string().into_bytes();
    let kept = Edits {
        timing: event
            .zone
            .clone()
            .filter(|_| !event.all_day)
            .map(Timing::In),
        repeat: event.repeat.clone().map(Some),
        ..Edits::default()
    };
    if kept == Edits::default() {
        return written;
    }
    let Ok(mut root) = parse_owned(&written) else {
        return written;
    };
    if let Some(master) = master_index(&root) {
        change(component_mut(&mut root, master), &kept, reader);
        describe_zone(&mut root, kept.timing.as_ref());
    }
    root.to_bytes()
}

fn bookkeeping(action: &ical::tree::merge::IcalMergeAction<'_>) -> bool {
    use ical::tree::merge::IcalMergeAction as Action;
    let path = match action {
        Action::PropAdded { at, .. }
        | Action::PropRemoved { at, .. }
        | Action::ValueChanged { at, .. }
        | Action::ValueItemAdded { at, .. }
        | Action::ValueItemRemoved { at, .. }
        | Action::ParamAdded { at, .. }
        | Action::ParamRemoved { at, .. } => at,
        _ => return false,
    };
    ["SEQUENCE", "DTSTAMP", "LAST-MODIFIED"]
        .iter()
        .any(|name| path.name.eq_ignore_ascii_case(name))
}

fn highest_sequence(ics: &[u8]) -> u32 {
    String::from_utf8_lossy(ics)
        .lines()
        .filter_map(|line| line.strip_prefix("SEQUENCE:"))
        .filter_map(|value| value.trim().parse().ok())
        .max()
        .unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Merged {
    Clean(Vec<u8>),
    Collided(Vec<ConflictField>),
}

fn field_named(name: &str) -> ConflictField {
    let name = name.to_ascii_uppercase();
    match name.as_str() {
        "SUMMARY" => ConflictField::Title,
        "DTSTART" | "DTEND" | "DURATION" => ConflictField::Time,
        "RRULE" | "RDATE" | "EXDATE" | "EXRULE" => ConflictField::Repeats,
        "LOCATION" => ConflictField::Where,
        "DESCRIPTION" => ConflictField::Notes,
        "ATTENDEE" | "ORGANIZER" => ConflictField::Guests,
        _ => ConflictField::Other(name),
    }
}

fn field_of(action: &ical::tree::merge::IcalMergeAction<'_>) -> ConflictField {
    use ical::tree::merge::IcalMergeAction as Action;
    let (component, name) = match action {
        Action::ComponentAdded { at } | Action::ComponentRemoved { at } => (at, None),
        Action::PropAdded { at, .. }
        | Action::PropRemoved { at, .. }
        | Action::ValueChanged { at, .. }
        | Action::ValueItemAdded { at, .. }
        | Action::ValueItemRemoved { at, .. }
        | Action::ParamAdded { at, .. }
        | Action::ParamRemoved { at, .. }
        | Action::ParamChanged { at, .. } => (&at.component, Some(at.name.as_ref())),
    };
    if component
        .0
        .iter()
        .any(|step| step.name.eq_ignore_ascii_case("VALARM"))
    {
        return ConflictField::Reminder;
    }
    match name {
        Some(name) => field_named(name),
        None => ConflictField::Other(
            component
                .0
                .last()
                .map(|step| step.name.to_ascii_uppercase())
                .unwrap_or_default(),
        ),
    }
}

pub fn merge(base: &[u8], ours: &[u8], theirs: &[u8]) -> Result<Merged, CalendarError> {
    let (base_cst, ours_cst, theirs_cst) =
        (parse_owned(base)?, parse_owned(ours)?, parse_owned(theirs)?);
    let report = ical::tree::merge::IcalMerge {
        base: &base_cst,
        left: &ours_cst,
        right: &theirs_cst,
    }
    .merge();
    let mut collided: Vec<ConflictField> = Vec::new();
    for conflict in &report.conflicts {
        let ical::tree::merge::IcalMergeReason::Divergent(left) = &conflict.left else {
            continue;
        };
        let field = match (bookkeeping(left), bookkeeping(&conflict.right)) {
            (true, true) => continue,
            (true, false) => field_of(&conflict.right),
            (false, _) => field_of(left),
        };
        if !collided.contains(&field) {
            collided.push(field);
        }
    }
    if !collided.is_empty() {
        return Ok(Merged::Collided(collided));
    }
    Ok(Merged::Clean(sequenced(
        report.merged.into_static(),
        ours,
        theirs,
    )))
}

pub fn resolve(
    base: &[u8],
    ours: &[u8],
    theirs: &[u8],
    choices: &[(ConflictField, ConflictSide)],
) -> Result<Vec<u8>, CalendarError> {
    let (base_cst, ours_cst, theirs_cst) =
        (parse_owned(base)?, parse_owned(ours)?, parse_owned(theirs)?);
    let mut merged = ical::tree::merge::IcalMerge {
        base: &base_cst,
        left: &ours_cst,
        right: &theirs_cst,
    }
    .merge()
    .merged
    .into_static();
    for (field, side) in choices {
        let source = match side {
            ConflictSide::Mine => &ours_cst,
            ConflictSide::Theirs => &theirs_cst,
        };
        take_field(&mut merged, source, field);
    }
    Ok(sequenced(merged, ours, theirs))
}

fn is_alarm(item: &IcalItem<'_>) -> bool {
    matches!(item, IcalItem::Component(child) if child.begin.as_ref().is_some_and(|begin| {
        begin.raw_value_str().eq_ignore_ascii_case("VALARM")
    }))
}

fn event_key(event: &IcalCst<'_>) -> (Option<String>, Option<String>) {
    let uid = lines(event, "UID")
        .next()
        .map(|line| line.raw_value_str().trim().to_owned());
    (uid, rid_of(event))
}

fn take_field(target: &mut IcalCst<'static>, source: &IcalCst<'static>, field: &ConflictField) {
    let names: &[&str] = match field {
        ConflictField::Title => &["SUMMARY"],
        ConflictField::Time => &["DTSTART", "DTEND", "DURATION"],
        ConflictField::Repeats => &["RRULE", "RDATE", "EXDATE", "EXRULE"],
        ConflictField::Where => &["LOCATION"],
        ConflictField::Notes => &["DESCRIPTION"],
        ConflictField::Guests => &["ATTENDEE", "ORGANIZER"],
        ConflictField::Reminder => &[],
        ConflictField::Other(name) => &[name.as_str()],
    };
    let belongs = |item: &IcalItem<'_>| match item {
        IcalItem::Prop(line) => names
            .iter()
            .any(|name| line.name.get().eq_ignore_ascii_case(name)),
        _ => *field == ConflictField::Reminder && is_alarm(item),
    };
    for item in &mut target.items {
        let IcalItem::Component(event) = item else {
            continue;
        };
        if !is_event(event) {
            continue;
        }
        let key = event_key(event);
        let Some(from) = source.items.iter().find_map(|item| match item {
            IcalItem::Component(child) if is_event(child) && event_key(child) == key => Some(child),
            _ => None,
        }) else {
            continue;
        };
        let at = event
            .items
            .iter()
            .position(&belongs)
            .or_else(|| {
                (*field != ConflictField::Reminder).then(|| {
                    event
                        .items
                        .iter()
                        .position(|item| matches!(item, IcalItem::Component(_)))
                })?
            })
            .unwrap_or(event.items.len());
        event.items.retain(|item| !belongs(item));
        let taken: Vec<IcalItem<'static>> = from
            .items
            .iter()
            .filter(|item| belongs(item))
            .cloned()
            .collect();
        let at = at.min(event.items.len());
        event.items.splice(at..at, taken);
    }
}

fn sequenced(mut merged: IcalCst<'static>, ours: &[u8], theirs: &[u8]) -> Vec<u8> {
    let next = highest_sequence(ours)
        .max(highest_sequence(theirs))
        .saturating_add(1);
    for item in &mut merged.items {
        if let IcalItem::Component(child) = item
            && is_event(child)
        {
            set_or_add(child, "SEQUENCE", &next.to_string());
        }
    }
    merged.to_bytes()
}

pub fn answered(ics: &[u8], me: &str, partstat: &str) -> Result<Vec<u8>, CalendarError> {
    let mut root = parse_owned(ics)?;
    drop_lines(&mut root, &["METHOD"]);
    let mailto = format!("mailto:{}", me.to_ascii_lowercase());
    for item in &mut root.items {
        let IcalItem::Component(child) = item else {
            continue;
        };
        if !is_event(child) {
            continue;
        }
        for item in &mut child.items {
            let IcalItem::Prop(line) = item else { continue };
            let mine = line.name.get().eq_ignore_ascii_case("ATTENDEE")
                && line.raw_value_str().trim().eq_ignore_ascii_case(&mailto);
            if !mine {
                continue;
            }
            line.params.retain(|param| {
                let name = param.name.get();
                !name.eq_ignore_ascii_case("PARTSTAT") && !name.eq_ignore_ascii_case("RSVP")
            });
            let mut param = ical::tree::param::node::IcalParamNode::parse("PARTSTAT=NEEDS-ACTION");
            param.values = vec![ical::tree::leaf::IcalLeaf::from(partstat.to_owned())];
            line.params.push(param);
        }
    }
    Ok(root.to_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::utc as at;

    const DST: &[u8] = include_bytes!("../tests/fixtures/weekly-dst-exception.ics");
    const UNKNOWN: &[u8] = include_bytes!("../tests/fixtures/unknown-properties.ics");

    fn starts(ics: &[u8]) -> Vec<String> {
        crate::expand(ics, at("2026-09-01T00:00:00Z")..at("2027-01-01T00:00:00Z"))
            .expect("expands")
            .iter()
            .map(|occurrence| occurrence.start.strftime("%m-%d %H:%M").to_string())
            .collect()
    }

    fn reader() -> TimeZone {
        TimeZone::fixed(jiff::tz::offset(-5))
    }

    #[test]
    fn an_edit_changes_the_field_and_keeps_every_property_it_does_not_model() {
        let edits = Edits {
            title: Some("Paint the hall, and the stairs".to_owned()),
            ..Edits::default()
        };
        let edited = patch(UNKNOWN, &edits, &Scope::All, &reader())
            .expect("patched")
            .object;
        let before = String::from_utf8_lossy(UNKNOWN);
        let after = String::from_utf8_lossy(&edited);

        let kept = |text: &str| -> Vec<String> {
            text.split("\r\n")
                .filter(|line| !line.starts_with("SUMMARY") && !line.starts_with("SEQUENCE"))
                .map(str::to_owned)
                .collect()
        };
        assert_eq!(kept(&before), kept(&after), "{after}");
        assert!(
            after.contains("SUMMARY:Paint the hall\\, and the stairs"),
            "{after}"
        );
        assert!(after.contains("BEGIN:VTODO") && after.contains("X-APPLE-SORT-ORDER:42"));
    }

    #[test]
    fn moving_every_occurrence_keeps_each_on_its_own_clock() {
        let edits = Edits {
            shift: Some(SignedDuration::from_hours(24 * 7)),
            ..Edits::default()
        };
        let edited = patch(DST, &edits, &Scope::All, &reader())
            .expect("patched")
            .object;

        assert_eq!(starts(&edited)[0], "10-13 13:30");
        assert!(
            starts(&edited).contains(&"11-10 14:30".to_owned()),
            "{:?}",
            starts(&edited)
        );
    }

    #[test]
    fn a_new_length_moves_the_end_and_a_duration_becomes_an_end() {
        let daily = b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//t//EN\r\nBEGIN:VEVENT\r\nUID:d@example.com\r\nDTSTAMP:20260101T000000Z\r\nDTSTART:20261001T090000Z\r\nDURATION:PT15M\r\nSUMMARY:Standup\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let edits = Edits {
            length: Some(SignedDuration::from_mins(45)),
            ..Edits::default()
        };
        let edited = patch(daily, &edits, &Scope::All, &reader())
            .expect("patched")
            .object;
        let text = String::from_utf8(edited.clone()).expect("utf-8");

        assert!(
            text.contains("DTEND:20261001T094500Z") && !text.contains("DURATION"),
            "{text}"
        );
        let occurrence = &crate::expand(
            &edited,
            at("2026-10-01T00:00:00Z")..at("2026-10-02T00:00:00Z"),
        )
        .expect("expands")[0];
        assert_eq!(
            occurrence.end - occurrence.start,
            SignedDuration::from_mins(45)
        );
    }

    #[test]
    fn a_duplicate_is_its_own_event_from_its_first_sequence() {
        let copy = with_uid(DST, "copy@example.com").expect("copied");
        let events = crate::parse_object(&copy).expect("parses");

        assert!(events.iter().all(|event| event.uid == "copy@example.com"));
        assert_eq!(starts(&copy), starts(DST));
        assert!(!String::from_utf8_lossy(&copy).contains("SEQUENCE:2"));
    }

    #[test]
    fn this_occurrence_alone_moves_as_an_exception() {
        let edits = Edits {
            shift: Some(SignedDuration::from_hours(1)),
            ..Edits::default()
        };
        let edited = patch(
            DST,
            &edits,
            &Scope::This("20261103T093000".to_owned()),
            &reader(),
        )
        .expect("patched")
        .object;

        assert_eq!(
            starts(&edited),
            [
                "10-06 13:30",
                "10-13 13:30",
                "10-27 18:00",
                "11-03 15:30",
                "11-17 14:30",
                "11-24 14:30"
            ]
        );
        assert_eq!(crate::parse_object(&edited).expect("parses").len(), 3);
    }

    #[test]
    fn an_existing_exception_is_edited_in_place() {
        let edits = Edits {
            title: Some("Design sync (late)".to_owned()),
            ..Edits::default()
        };
        let edited = patch(
            DST,
            &edits,
            &Scope::This("20261027T093000".to_owned()),
            &reader(),
        )
        .expect("patched")
        .object;
        let events = crate::parse_object(&edited).expect("parses");

        assert_eq!(events.len(), 2);
        assert_eq!(events[1].title, "Design sync (late)");
        assert_eq!(events[0].title, "Design sync");
    }

    #[test]
    fn this_and_following_ends_the_series_and_starts_another_that_keeps_its_end() {
        let edits = Edits {
            title: Some("Design sync (new team)".to_owned()),
            ..Edits::default()
        };
        let edited = patch(
            DST,
            &edits,
            &Scope::ThisAndFollowing("20261117T093000".to_owned()),
            &reader(),
        )
        .expect("patched");
        let split = edited.split.expect("a new series");

        assert_eq!(
            starts(&edited.object),
            ["10-06 13:30", "10-13 13:30", "10-27 18:00", "11-03 14:30"]
        );
        assert_eq!(starts(&split), ["11-17 14:30", "11-24 14:30"]);
        let new = &crate::parse_object(&split).expect("parses")[0];
        assert_eq!(new.title, "Design sync (new team)");
        assert_ne!(new.uid, "design-sync@example.com");
    }

    #[test]
    fn the_following_series_keeps_the_occurrences_deleted_or_moved_after_the_split() {
        let edits = Edits {
            title: Some("Design sync (new team)".to_owned()),
            ..Edits::default()
        };
        let edited = patch(
            DST,
            &edits,
            &Scope::ThisAndFollowing("20261013T093000".to_owned()),
            &reader(),
        )
        .expect("patched");
        let split = edited.split.expect("a new series");

        assert_eq!(starts(&edited.object), ["10-06 13:30"]);
        assert_eq!(
            starts(&split),
            [
                "10-13 13:30",
                "10-27 18:00",
                "11-03 14:30",
                "11-17 14:30",
                "11-24 14:30"
            ]
        );
        assert!(String::from_utf8_lossy(&split).contains("BEGIN:VTIMEZONE"));
        let events = crate::parse_object(&split).expect("parses");
        assert!(events.iter().all(|event| event.uid == events[0].uid));
        assert_eq!(events[1].title, "Design sync (afternoon)");
    }

    fn daily(start: &str, count: usize, dates: &str) -> String {
        format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//t//EN\r\nBEGIN:VEVENT\r\nUID:c@example.com\r\n\
             DTSTAMP:20260101T000000Z\r\n{start}\r\nRRULE:FREQ=DAILY;COUNT={count}\r\n{dates}\r\n\
             SUMMARY:Stretch\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        )
    }

    #[test]
    fn splitting_a_counted_series_keeps_the_unspent_slots_even_if_they_are_skipped() {
        let floating = "DTSTART:20261203T070000\r\nDTEND:20261203T073000";
        let all_day = "DTSTART;VALUE=DATE:20261214\r\nDTEND;VALUE=DATE:20261215";
        let moved_last = "EXDATE:20261205T070000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:c@example.com\r\nDTSTAMP:20260101T000000Z\r\nRECURRENCE-ID:20261206T070000\r\nDTSTART:20261206T060000\r\nDTEND:20261206T063000";
        let cases = [
            (
                daily(floating, 4, "EXDATE:20261205T070000"),
                "20261204T070000",
                vec!["12-03 07:00"],
                vec!["12-04 07:00", "12-06 07:00"],
            ),
            (
                daily(floating, 4, moved_last),
                "20261204T070000",
                vec!["12-03 07:00"],
                vec!["12-04 07:00", "12-06 06:00"],
            ),
            (
                daily(all_day, 4, "EXDATE;VALUE=DATE:20261216"),
                "20261215",
                vec!["12-14 00:00"],
                vec!["12-15 00:00", "12-17 00:00"],
            ),
            (
                daily(all_day, 4, "EXDATE;VALUE=DATE:20261217"),
                "20261215",
                vec!["12-14 00:00"],
                vec!["12-15 00:00", "12-16 00:00"],
            ),
        ];
        for (ics, rid, before, after) in cases {
            let edited = patch(
                ics.as_bytes(),
                &Edits::default(),
                &Scope::ThisAndFollowing(rid.to_owned()),
                &reader(),
            )
            .expect("patched");
            let split = edited.split.expect("a new series");
            let text = String::from_utf8_lossy(&split);

            let old = String::from_utf8_lossy(&edited.object);
            assert!(old.contains(";UNTIL=") && !old.contains("\\;"), "{old}");
            assert_eq!(starts(&edited.object), before, "{old}");
            assert_eq!(starts(&split), after, "{text}");
            assert!(text.contains("RRULE:FREQ=DAILY;COUNT=3\r\n"), "{text}");
        }
    }

    #[test]
    fn splitting_moves_only_future_dates_in_a_list() {
        let ics = daily(
            "DTSTART:20261203T070000\r\nDTEND:20261203T073000",
            5,
            "EXDATE:20261204T070000,20261206T070000,20261207T070000\r\n\
             RDATE:20261203T100000,20261208T070000,20261209T070000",
        );
        let scope = Scope::ThisAndFollowing("20261205T070000".to_owned());
        let edits = Edits {
            shift: Some(SignedDuration::from_hours(1)),
            ..Edits::default()
        };
        let edited = patch(ics.as_bytes(), &edits, &scope, &reader()).unwrap();
        let split = edited.split.unwrap();
        assert_eq!(starts(&edited.object), ["12-03 07:00", "12-03 10:00"]);
        assert_eq!(
            starts(&split),
            ["12-05 08:00", "12-08 08:00", "12-09 08:00"]
        );
        let next = String::from_utf8(split).unwrap();
        assert!(
            next.contains("EXDATE:20261206T080000,20261207T080000\r\n"),
            "{next}"
        );
        assert!(next.contains("RRULE:FREQ=DAILY;COUNT=3\r\n"), "{next}");
        assert_eq!(
            starts(&remove(ics.as_bytes(), &scope).unwrap().unwrap()),
            starts(&edited.object)
        );
    }

    #[test]
    fn editing_an_added_date_does_not_extend_an_already_ended_rule() {
        let original = daily(
            "DTSTART;VALUE=DATE:20261201",
            2,
            "RDATE;VALUE=DATE:20261210",
        );
        let scope = Scope::ThisAndFollowing("20261210".to_owned());
        for ics in [&original, &original.replace("COUNT=2", "UNTIL=20261202")] {
            let edited = patch(ics.as_bytes(), &Edits::default(), &scope, &reader()).unwrap();
            assert_eq!(starts(&edited.object), ["12-01 00:00", "12-02 00:00"]);
            assert_eq!(starts(&edited.split.unwrap()), ["12-10 00:00"]);
            let shortened = remove(ics.as_bytes(), &scope).unwrap().unwrap();
            assert_eq!(starts(&shortened), starts(&edited.object));
        }
    }

    #[test]
    fn changing_a_remote_slot_cannot_start_an_unbounded_recurrence_walk() {
        let ics = daily(
            "DTSTART:20261201T000000Z",
            10_000,
            "EXDATE:20261201T000015Z",
        )
        .replace("FREQ=DAILY", "FREQ=SECONDLY");
        let result = patch(
            ics.as_bytes(),
            &Edits::default(),
            &Scope::ThisAndFollowing("20261201T020000Z".to_owned()),
            &reader(),
        );
        assert!(matches!(result, Err(CalendarError::SeriesTooLong)));
    }

    #[test]
    fn a_long_series_keeps_occurrences_past_the_display_limit_after_a_split() {
        let ics = daily(
            "DTSTART;VALUE=DATE:20261201",
            5_000,
            "EXDATE;VALUE=DATE:20261203",
        );
        let scope = Scope::ThisAndFollowing("20261202".to_owned());
        let edited = patch(ics.as_bytes(), &Edits::default(), &scope, &reader()).unwrap();
        let next = String::from_utf8(edited.split.unwrap()).unwrap();
        assert!(next.contains("RRULE:FREQ=DAILY;COUNT=4999\r\n"), "{next}");
    }

    #[test]
    fn deleting_one_occurrence_excludes_it_and_deleting_the_rest_ends_the_series() {
        let one = remove(DST, &Scope::This("20261103T093000".to_owned()))
            .expect("removed")
            .expect("the rest stays");
        assert!(
            !starts(&one).contains(&"11-03 14:30".to_owned()),
            "{:?}",
            starts(&one)
        );
        assert_eq!(starts(&one).len(), 5);

        let rest = remove(DST, &Scope::ThisAndFollowing("20261117T093000".to_owned()))
            .expect("removed")
            .expect("the start stays");
        assert_eq!(
            starts(&rest),
            ["10-06 13:30", "10-13 13:30", "10-27 18:00", "11-03 14:30"]
        );

        assert_eq!(remove(DST, &Scope::All).expect("removed"), None);
    }

    #[test]
    fn a_request_and_a_cancellation_say_their_method_before_the_event() {
        let invite =
            String::from_utf8(request(UNKNOWN, Method::Request).expect("request")).expect("utf-8");
        let cancel =
            String::from_utf8(request(UNKNOWN, Method::Cancel).expect("cancel")).expect("utf-8");

        assert!(
            invite.find("METHOD:REQUEST").expect("a method")
                < invite.find("BEGIN:VEVENT").expect("an event")
        );
        assert!(
            cancel.contains("METHOD:CANCEL") && cancel.contains("STATUS:CANCELLED"),
            "{cancel}"
        );
    }

    #[test]
    fn a_new_event_reads_back_with_its_people_and_its_reminder() {
        let event = NewEvent {
            uid: "dentist-1@example.com".to_owned(),
            title: "Dentist, again".to_owned(),
            start: at("2026-11-26T15:00:00Z"),
            end: at("2026-11-26T15:30:00Z"),
            all_day: false,
            location: "Harbour Street".to_owned(),
            notes: "Bring the form.".to_owned(),
            organiser: Some(EmailAddress::new(
                Some("Ada Norwood"),
                "ada.norwood@example.com",
            )),
            attendees: vec![EmailAddress::new(None::<String>, "quinn@example.net")],
            alarms: vec![10],
            repeat: None,
            zone: None,
        };

        let ics = new_object(&event, at("2026-11-23T09:00:00Z"), &reader());
        let read = &crate::parse_object(&ics).expect("parses")[0];

        assert_eq!(read.title, "Dentist, again");
        assert_eq!(read.location, "Harbour Street");
        assert_eq!(read.attendees.len(), 1);
        assert_eq!(
            read.organiser.as_ref().map(|who| who.address.as_str()),
            Some("ada.norwood@example.com")
        );
        assert_eq!(
            read.alarms[0].trigger,
            crate::Trigger::SecondsBeforeStart(600)
        );
        assert_eq!(starts(&ics), ["11-26 15:00"]);
    }

    const PLAIN: &[u8] = b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//t//EN\r\nBEGIN:VEVENT\r\nUID:p@example.com\r\nDTSTAMP:20260101T000000Z\r\nDTSTART:20261001T140000Z\r\nDTEND:20261001T150000Z\r\nSUMMARY:Review\r\nORGANIZER:mailto:ada@example.com\r\nATTENDEE;CN=Bo;PARTSTAT=ACCEPTED:mailto:bo@example.com\r\nATTENDEE;PARTSTAT=DECLINED:mailto:cy@example.com\r\nBEGIN:VALARM\r\nACTION:AUDIO\r\nTRIGGER:-PT5M\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    fn patched(ics: &[u8], edits: Edits) -> (Vec<u8>, String) {
        let edited = patch(ics, &edits, &Scope::All, &reader())
            .expect("patched")
            .object;
        let text = crate::test_support::unfolded(&edited);
        (edited, text)
    }

    #[test]
    fn a_timed_event_becomes_all_day_on_the_reader_s_date_and_timed_again_in_a_zone() {
        let (all_day, text) = patched(
            PLAIN,
            Edits {
                timing: Some(Timing::Days),
                shift: Some(SignedDuration::from_hours(-9)),
                length: Some(SignedDuration::from_hours(48)),
                ..Edits::default()
            },
        );
        assert!(text.contains("DTSTART;VALUE=DATE:20261001\r\n"), "{text}");
        assert!(text.contains("DTEND;VALUE=DATE:20261003\r\n"), "{text}");

        let (timed, text) = patched(
            &all_day,
            Edits {
                timing: Some(Timing::In("America/New_York".to_owned())),
                shift: Some(SignedDuration::from_hours(15)),
                length: Some(SignedDuration::from_mins(30)),
                ..Edits::default()
            },
        );
        assert!(
            text.contains("DTSTART;TZID=America/New_York:20261001T150000\r\n"),
            "{text}"
        );
        assert!(
            text.contains("DTEND;TZID=America/New_York:20261001T153000\r\n"),
            "{text}"
        );
        assert_eq!(
            text.matches("BEGIN:VTIMEZONE").count(),
            1,
            "a zone named on a start is described once: {text}"
        );
        assert_eq!(starts(&timed), ["10-01 19:00"]);
    }

    #[test]
    fn a_series_becoming_all_day_keeps_the_days_it_skips_and_the_one_it_moved() {
        let (edited, text) = patched(
            DST,
            Edits {
                timing: Some(Timing::Days),
                length: Some(SignedDuration::from_hours(24)),
                ..Edits::default()
            },
        );

        assert!(text.contains("DTSTART;VALUE=DATE:20261006\r\n"), "{text}");
        assert!(text.contains("EXDATE;VALUE=DATE:20261020\r\n"), "{text}");
        assert!(
            text.contains("RECURRENCE-ID;VALUE=DATE:20261027\r\n"),
            "{text}"
        );
        let days: Vec<String> = starts(&edited)
            .iter()
            .map(|start| start[..5].to_owned())
            .collect();
        assert_eq!(days, ["10-06", "10-13", "10-27", "11-03", "11-17", "11-24"]);
    }

    #[test]
    fn a_repeat_is_written_read_back_and_dropped_with_what_hung_on_it() {
        let weekly = Repeat {
            frequency: Frequency::Weekly,
            interval: 2,
            weekdays: vec![Weekday::Tuesday, Weekday::Thursday],
            until: None,
            count: Some(10),
        };
        let (edited, text) = patched(
            PLAIN,
            Edits {
                repeat: Some(Some(weekly.clone())),
                ..Edits::default()
            },
        );
        assert!(
            text.contains("RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=TU,TH;COUNT=10\r\n"),
            "{text}"
        );
        assert_eq!(
            crate::parse_object(&edited).expect("parses")[0].repeat,
            Some(weekly)
        );

        let (_, text) = patched(
            DST,
            Edits {
                repeat: Some(None),
                ..Edits::default()
            },
        );
        assert!(
            !text.contains("FREQ=WEEKLY")
                && !text.contains("EXDATE")
                && !text.contains("RECURRENCE-ID"),
            "{text}"
        );
    }

    #[test]
    fn a_repeat_ends_with_the_last_day_as_its_own_zone_counts_days() {
        let daily = |until| Repeat {
            frequency: Frequency::Daily,
            interval: 1,
            weekdays: Vec::new(),
            until: Some(until),
            count: None,
        };
        let late = b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//t//EN\r\nBEGIN:VEVENT\r\nUID:l@example.com\r\nDTSTAMP:20260101T000000Z\r\nDTSTART;TZID=America/New_York:20261001T210000\r\nDTEND;TZID=America/New_York:20261001T220000\r\nSUMMARY:Late\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let until = jiff::civil::date(2026, 10, 3);
        let (edited, text) = patched(
            late,
            Edits {
                repeat: Some(Some(daily(until))),
                ..Edits::default()
            },
        );

        assert_eq!(
            starts(&edited),
            ["10-02 01:00", "10-03 01:00", "10-04 01:00"],
            "{text}"
        );
        assert_eq!(
            crate::parse_object(&edited).expect("parses")[0].repeat,
            Some(daily(until)),
            "{text}"
        );
    }

    #[test]
    fn reminders_replace_every_alarm_and_none_leaves_none() {
        let (edited, text) = patched(
            PLAIN,
            Edits {
                alarms: Some(vec![10, 1440]),
                ..Edits::default()
            },
        );
        let read = &crate::parse_object(&edited).expect("parses")[0];
        assert_eq!(
            read.alarms
                .iter()
                .map(|alarm| (alarm.action, alarm.trigger))
                .collect::<Vec<_>>(),
            [
                (
                    crate::AlarmAction::Display,
                    crate::Trigger::SecondsBeforeStart(600)
                ),
                (
                    crate::AlarmAction::Display,
                    crate::Trigger::SecondsBeforeStart(86_400)
                ),
            ],
            "{text}"
        );

        let (_, text) = patched(
            &edited,
            Edits {
                alarms: Some(Vec::new()),
                ..Edits::default()
            },
        );
        assert!(!text.contains("VALARM"), "{text}");
    }

    #[test]
    fn guests_come_and_go_and_whoever_stays_keeps_their_answer() {
        let who = |address: &str| EmailAddress::new(None::<String>, address);
        let (_, text) = patched(
            PLAIN,
            Edits {
                attendees: Some(vec![who("BO@example.com"), who("dee@example.net")]),
                organiser: Some(who("someone.else@example.com")),
                ..Edits::default()
            },
        );

        assert!(
            text.contains("ATTENDEE;CN=Bo;PARTSTAT=ACCEPTED:mailto:bo@example.com\r\n"),
            "{text}"
        );
        assert!(!text.contains("cy@example.com"), "{text}");
        assert!(
            text.contains("ATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:dee@example.net\r\n"),
            "{text}"
        );
        assert!(
            text.contains("ORGANIZER:mailto:ada@example.com\r\n") && !text.contains("someone.else"),
            "an event keeps the organiser it has: {text}"
        );

        let alone = b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//t//EN\r\nBEGIN:VEVENT\r\nUID:a@example.com\r\nDTSTAMP:20260101T000000Z\r\nDTSTART:20261001T140000Z\r\nSUMMARY:Alone\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let (_, text) = patched(
            alone,
            Edits {
                attendees: Some(vec![who("dee@example.net")]),
                organiser: Some(who("ada@example.com")),
                ..Edits::default()
            },
        );
        assert!(
            text.contains("ORGANIZER:mailto:ada@example.com\r\n"),
            "{text}"
        );
    }

    #[test]
    fn one_occurrence_takes_no_rule_of_its_own() {
        let edits = Edits {
            repeat: Some(Some(Repeat {
                frequency: Frequency::Daily,
                interval: 1,
                weekdays: Vec::new(),
                until: None,
                count: None,
            })),
            ..Edits::default()
        };
        let edited = patch(
            DST,
            &edits,
            &Scope::This("20261013T093000".to_owned()),
            &reader(),
        )
        .expect("patched")
        .object;
        let text = crate::test_support::unfolded(&edited);

        assert_eq!(text.matches("RRULE:FREQ=").count(), 3, "{text}");
        assert!(text.contains("FREQ=WEEKLY"), "{text}");
    }

    #[test]
    fn a_new_repeating_event_keeps_its_wall_clock_through_a_clock_change() {
        let event = NewEvent {
            uid: "standup-1@example.com".to_owned(),
            title: "Standup".to_owned(),
            start: at("2026-10-20T13:30:00Z"),
            end: at("2026-10-20T13:45:00Z"),
            all_day: false,
            location: String::new(),
            notes: String::new(),
            organiser: None,
            attendees: Vec::new(),
            alarms: vec![5, 30],
            repeat: Some(Repeat {
                frequency: Frequency::Weekly,
                interval: 1,
                weekdays: Vec::new(),
                until: None,
                count: Some(4),
            }),
            zone: Some("America/New_York".to_owned()),
        };

        let ics = new_object(&event, at("2026-10-19T09:00:00Z"), &reader());
        let text = crate::test_support::unfolded(&ics);

        assert!(
            text.contains("DTSTART;TZID=America/New_York:20261020T093000\r\n"),
            "{text}"
        );
        assert!(text.contains("SEQUENCE:0\r\n"), "{text}");
        assert_eq!(
            starts(&ics),
            ["10-20 13:30", "10-27 13:30", "11-03 14:30", "11-10 14:30"]
        );
        assert_eq!(
            crate::parse_object(&ics).expect("parses")[0].alarms.len(),
            2
        );
    }

    #[test]
    fn edits_to_different_fields_merge_and_the_same_field_does_not() {
        let reader = reader();
        let ours = patch(
            UNKNOWN,
            &Edits {
                title: Some("Paint the hall".to_owned()),
                ..Edits::default()
            },
            &Scope::All,
            &reader,
        )
        .expect("ours")
        .object;
        let theirs = patch(
            UNKNOWN,
            &Edits {
                location: Some("Upstairs".to_owned()),
                ..Edits::default()
            },
            &Scope::All,
            &reader,
        )
        .expect("theirs")
        .object;

        let Merged::Clean(merged) = merge(UNKNOWN, &ours, &theirs).expect("parsed") else {
            panic!("different fields never collide");
        };
        let event = &crate::parse_object(&merged).expect("parses")[0];
        assert_eq!(
            (event.title.as_str(), event.location.as_str()),
            ("Paint the hall", "Upstairs")
        );
        assert!(
            String::from_utf8_lossy(&merged).contains("X-APPLE-SORT-ORDER:42"),
            "nothing else is lost"
        );
        assert!(highest_sequence(&merged) > highest_sequence(&ours));
    }

    fn rewritten(from: &str, to: &str) -> Vec<u8> {
        let text = String::from_utf8_lossy(UNKNOWN);
        assert!(text.contains(from), "the fixture has {from:?}");
        text.replacen(from, to, 1).into_bytes()
    }

    fn both_sides() -> (Vec<u8>, Vec<u8>) {
        let ours = rewritten(
            "SUMMARY:Paint the hallway\r\n",
            "SUMMARY:Paint the hall\r\nLOCATION:Upstairs\r\n",
        );
        let theirs = rewritten(
            "SUMMARY:Paint the hallway\r\n",
            "SUMMARY;LANGUAGE=en:Paint the stairs and the long landing that turns twi\r\n ce\r\n\
             LOCATION:Downstairs\r\nDESCRIPTION:Bring the ladder\r\n",
        );
        (ours, theirs)
    }

    #[test]
    fn a_merge_names_each_field_both_sides_changed_and_no_other() {
        let (ours, theirs) = both_sides();

        assert_eq!(
            merge(UNKNOWN, &ours, &theirs).expect("parsed"),
            Merged::Collided(vec![ConflictField::Title, ConflictField::Where]),
            "Notes changed on their side only, so it merges"
        );
    }

    #[test]
    fn a_resolution_takes_each_chosen_line_byte_for_byte_and_merges_the_rest() {
        let (ours, theirs) = both_sides();

        let resolved = String::from_utf8(
            resolve(
                UNKNOWN,
                &ours,
                &theirs,
                &[(ConflictField::Title, ConflictSide::Theirs)],
            )
            .expect("resolved"),
        )
        .expect("utf-8");

        assert!(
            resolved.contains(
                "SUMMARY;LANGUAGE=en:Paint the stairs and the long landing that turns twi\r\n ce\r\n"
            ),
            "their title, folded as they wrote it: {resolved}"
        );
        assert!(resolved.contains("LOCATION:Upstairs\r\n"), "{resolved}");
        assert!(
            resolved.contains("DESCRIPTION:Bring the ladder\r\n"),
            "{resolved}"
        );
        assert!(
            resolved.contains(
                "X-EXAMPLE-NOTE:Kept exactly\\, with an escaped comma and a long tail that is fol\r\n \
                 ded across a line boundary on purpose\r\n"
            ),
            "{resolved}"
        );
        assert!(highest_sequence(resolved.as_bytes()) > highest_sequence(&theirs));
    }

    #[test]
    fn choosing_mine_for_a_field_only_they_changed_keeps_mine() {
        let (ours, theirs) = both_sides();

        let resolved = String::from_utf8(
            resolve(
                UNKNOWN,
                &ours,
                &theirs,
                &[
                    (ConflictField::Where, ConflictSide::Theirs),
                    (ConflictField::Notes, ConflictSide::Mine),
                ],
            )
            .expect("resolved"),
        )
        .expect("utf-8");

        assert!(!resolved.contains("DESCRIPTION"), "{resolved}");
        assert!(resolved.contains("LOCATION:Downstairs\r\n"), "{resolved}");
        assert!(
            resolved.contains("SUMMARY:Paint the hall\r\n"),
            "{resolved}"
        );
    }

    #[test]
    fn a_reminder_changed_on_both_sides_is_one_field() {
        let alarm = |minutes: u32| {
            rewritten(
                "CATEGORIES:home,chores\r\n",
                &format!(
                    "CATEGORIES:home,chores\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\n\
                     DESCRIPTION:Paint\r\nTRIGGER:-PT{minutes}M\r\nEND:VALARM\r\n"
                ),
            )
        };
        let base = alarm(10);
        let (ours, theirs) = (alarm(15), alarm(30));

        assert_eq!(
            merge(&base, &ours, &theirs).expect("parsed"),
            Merged::Collided(vec![ConflictField::Reminder])
        );
        let resolved = String::from_utf8(
            resolve(
                &base,
                &ours,
                &theirs,
                &[(ConflictField::Reminder, ConflictSide::Theirs)],
            )
            .expect("resolved"),
        )
        .expect("utf-8");
        assert!(resolved.contains("TRIGGER:-PT30M\r\n"), "{resolved}");
        assert!(!resolved.contains("TRIGGER:-PT15M"), "{resolved}");
    }

    #[test]
    fn an_answer_sets_only_my_partstat_and_drops_the_method() {
        let invite = include_bytes!("../tests/fixtures/hostile-urls.ics");
        let answered = String::from_utf8(
            answered(invite, "Ada.Norwood@example.com", "TENTATIVE").expect("answered"),
        )
        .expect("utf-8");

        assert!(
            answered.contains(
                "ATTENDEE;CN=Ada Norwood;PARTSTAT=TENTATIVE:mailto:ada.norwood@example.com"
            ),
            "{answered}"
        );
        assert!(!answered.contains("NEEDS-ACTION"));
        assert!(!answered.contains("METHOD:"));
    }
}
