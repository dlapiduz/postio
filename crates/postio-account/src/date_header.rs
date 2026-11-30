use jiff::Timestamp;

pub fn parse(text: &str) -> Option<Timestamp> {
    jiff::fmt::rfc2822::parse(text.trim())
        .ok()
        .map(|at| at.timestamp())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().expect("a valid timestamp")
    }

    #[test]
    fn a_date_header_reads_as_its_instant() {
        assert_eq!(
            parse(" Tue, 1 Jul 2003 10:52:37 +0200 "),
            Some(at("2003-07-01T08:52:37Z"))
        );
    }

    #[test]
    fn obsolete_forms_still_read() {
        assert_eq!(
            parse("1 Jul 03 10:52 EST (Eastern)"),
            Some(at("2003-07-01T15:52:00Z"))
        );
    }

    #[test]
    fn a_weekday_that_contradicts_the_date_is_refused() {
        assert_eq!(parse("Wed, 1 Jul 2003 10:52:37 +0200"), None);
    }

    #[test]
    fn an_unparseable_date_is_none_not_an_error() {
        assert_eq!(parse("not a date"), None);
    }
}
