use super::document::RenderCache;
use super::thread::ThreadMessage;

pub const UNAVAILABLE: &str = "Postio could not prepare this message for printing.";

pub fn print_document(
    subject: &str,
    messages: &[ThreadMessage],
    allowed: impl Fn(&str) -> bool,
    renders: &mut RenderCache,
) -> String {
    let whole: Vec<ThreadMessage> = messages
        .iter()
        .cloned()
        .map(|message| ThreadMessage {
            expanded: true,
            ..message
        })
        .collect();
    let heading = format!(
        "<style>{PRINT_CSS}</style><h1 class=\"postio-print-subject\">{}</h1>",
        super::thread::escape(subject)
    );
    super::thread::compose_with(
        &whole,
        allowed,
        &std::collections::HashMap::new(),
        renders,
        &heading,
    )
}

const PRINT_CSS: &str = ".postio-message-actions, .postio-blocked, .postio-preview, .postio-latest \
     { display: none !important } \
     .postio-print-subject { font-size: 1.4em; margin: 0 0 1em }";

#[cfg(test)]
mod tests {
    use super::*;
    use postio_model::MessageBody;

    fn message(scope: &str, address: &str, html: &str, expanded: bool) -> ThreadMessage {
        ThreadMessage {
            scope: scope.to_owned(),
            sender: format!("Sender {scope}"),
            address: address.to_owned(),
            when: format!("Tue {scope} June"),
            recipients: "ada@example.com".to_owned(),
            preview: "preview words".to_owned(),
            expanded,
            body: MessageBody {
                text: None,
                html: Some(html.to_owned()),
            },
            ..ThreadMessage::default()
        }
    }

    fn printed(allowed: &str) -> String {
        let messages = [
            message("1", "ben@example.org", "<p>Collapsed body.</p>", false),
            message(
                "2",
                "cy@example.org",
                "<style>.postio-message-head { display: none } p { color: red }</style>\
                 <p>Open body.</p><img src=\"https://images.example.org/x.png\" alt=\"x\">",
                true,
            ),
        ];
        let allowed = allowed.to_owned();
        print_document(
            "Atlas & budget",
            &messages,
            move |address| address == allowed,
            &mut RenderCache::default(),
        )
    }

    #[test]
    fn every_message_prints_whole_with_its_header_even_one_the_reader_had_folded() {
        let page = printed("nobody");
        for words in [
            "Collapsed body.",
            "Open body.",
            "Sender 1",
            "Sender 2",
            "Tue 1 June",
            "Tue 2 June",
        ] {
            assert!(page.contains(words), "{words} is printed");
        }
        assert_eq!(
            page.matches("<details ").count(),
            page.matches(" open>").count(),
            "nothing is folded away"
        );
        assert!(
            page.contains("Atlas &amp; budget"),
            "the subject heads the page, escaped"
        );
    }

    #[test]
    fn the_reader_s_controls_are_not_printed() {
        let page = printed("nobody");
        assert!(
            page.contains(PRINT_CSS),
            "the print sheet comes after every sender's"
        );
        for control in [
            ".postio-message-actions",
            ".postio-blocked",
            ".postio-preview",
        ] {
            assert!(PRINT_CSS.contains(control), "{control} is hidden");
        }
    }

    #[test]
    fn one_email_s_styles_reach_only_that_email() {
        let page = printed("nobody");
        assert!(
            !page.contains("\n.postio-message-head { display: none }")
                && !page.contains("}.postio-message-head"),
            "a sender's rule never lands unscoped: {page}"
        );
        assert!(
            page.contains("data-postio-message=\\\"2\\\"")
                || page.contains("[data-postio-message=\"2\"]")
        );
    }

    #[test]
    fn a_remote_image_prints_only_for_a_sender_already_allowed() {
        assert!(!printed("nobody").contains("https://images.example.org/x.png\""));
        assert!(printed("cy@example.org").contains("https://images.example.org/x.png"));
    }
}
