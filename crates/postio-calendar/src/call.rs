pub fn call_link(location: &str, notes: &str) -> Option<String> {
    [location, notes]
        .into_iter()
        .flat_map(str::split_whitespace)
        .map(|word| word.trim_matches(|c: char| matches!(c, '<' | '>' | '(' | ')' | ',' | '"')))
        .find(|word| {
            word.strip_prefix("https://")
                .and_then(|rest| rest.split(['/', '?', '#']).next())
                .is_some_and(meeting_host)
        })
        .map(str::to_owned)
}

const HOSTS: [&str; 6] = [
    "meet.google.com",
    "zoom.us",
    "teams.microsoft.com",
    "webex.com",
    "whereby.com",
    "meet.jit.si",
];

fn meeting_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    HOSTS
        .iter()
        .any(|known| host == *known || host.ends_with(&format!(".{known}")))
}

#[cfg(test)]
mod tests {
    use super::call_link;

    #[test]
    fn a_meeting_link_is_found_in_the_location_before_the_notes() {
        assert_eq!(
            call_link(
                "https://acme.zoom.us/j/123?pwd=x",
                "Or https://meet.google.com/abc-defg-hij"
            )
            .as_deref(),
            Some("https://acme.zoom.us/j/123?pwd=x")
        );
        assert_eq!(
            call_link("Room 3B", "Join: <https://meet.google.com/abc-defg-hij>").as_deref(),
            Some("https://meet.google.com/abc-defg-hij")
        );
    }

    #[test]
    fn a_link_that_is_not_a_meeting_or_not_https_is_no_call() {
        assert_eq!(
            call_link("Room 3B", "Agenda: https://example.com/doc"),
            None
        );
        assert_eq!(call_link("http://meet.google.com/abc", ""), None);
        assert_eq!(
            call_link("https://meet.google.com.example.net/x", ""),
            None,
            "a host that only starts with one is not it"
        );
    }
}
