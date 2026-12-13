use postio_body::validation_code;
use postio_model::MessageBody;

fn plain(text: &str) -> MessageBody {
    MessageBody {
        text: Some(text.to_owned()),
        html: None,
    }
}

fn code(subject: Option<&str>, text: &str) -> Option<String> {
    validation_code(subject, &plain(text))
}

#[test]
fn a_numeric_verification_code_is_found() {
    assert_eq!(
        code(
            None,
            "Your verification code is 483920. It expires in 10 minutes."
        ),
        Some("483920".to_owned())
    );
    assert_eq!(
        code(None, "Use 1234 to finish signing in."),
        Some("1234".to_owned())
    );
    assert_eq!(
        code(None, "Your security code: 87654321"),
        Some("87654321".to_owned())
    );
}

#[test]
fn a_labeled_alphanumeric_code_is_found() {
    assert_eq!(
        code(None, "Use passcode A7K9Q2 to finish signing in."),
        Some("A7K9Q2".to_owned())
    );
    assert_eq!(
        code(None, "Your one-time code is XJ4-92K"),
        None,
        "a hyphen is not part of a code"
    );
    assert_eq!(
        code(None, "Your one-time code is XJ492K."),
        Some("XJ492K".to_owned())
    );
}

#[test]
fn a_subject_can_supply_a_clearly_labeled_code() {
    assert_eq!(
        code(Some("Your verification code is 483920"), "Thanks"),
        Some("483920".to_owned())
    );
    assert_eq!(
        code(Some("Order 483920 ships tomorrow"), "Thanks"),
        None,
        "a subject must label the code"
    );
}

#[test]
fn html_uses_visible_own_text_only() {
    let body = MessageBody {
        text: None,
        html: Some(
            r#"<html><head><title>Your code is 111111</title></head><body>
               <span style="display:none">Your code is 222222</span>
               <p>Your sign-in code is <strong>483920</strong>.</p>
               <img alt="Your code is 333333">
               <blockquote>Your code is 444444</blockquote>
               </body></html>"#
                .to_owned(),
        ),
    };
    assert_eq!(validation_code(None, &body), Some("483920".to_owned()));
}

#[test]
fn quoted_history_and_signatures_do_not_leak_a_code() {
    let quoted = "Thanks, that worked.\n\nOn Mon, 2 Dec 2026 at 09:00, Ada <ada@example.com> wrote:\n> Your verification code is 483920";
    assert_eq!(code(None, quoted), None);
    let signed = "Thanks, that worked.\n\n-- \nYour verification code is 483920\n";
    assert_eq!(code(None, signed), None);
}

#[test]
fn ordinary_numbers_are_not_codes() {
    for text in [
        "Order 483920 ships tomorrow",
        "Total: $48.39",
        "Call 415-555-0134",
        "https://example.com/orders/483920",
        "Meeting on 2026-12-04 at 16:30",
        "Your account number is 483920",
        "Tracking number 483920",
        "Invoice 483920 is attached",
        "Price: 483920 USD",
        "The answer is 42.",
    ] {
        assert_eq!(code(None, text), None, "{text}");
    }
}

#[test]
fn an_ambiguous_message_exposes_no_code() {
    assert_eq!(
        code(
            None,
            "Your verification code is 483920. Your backup code is 87654321."
        ),
        None
    );
    assert_eq!(
        code(
            None,
            "Your verification code is 483920. Use code 483920 again."
        ),
        Some("483920".to_owned()),
        "the same value twice is not ambiguous"
    );
}

#[test]
fn a_clearer_labeled_code_wins_over_a_contextual_number() {
    assert_eq!(
        code(None, "Your sign-in code is 483920. It expires soon."),
        Some("483920".to_owned())
    );
    assert_eq!(
        code(
            None,
            "Your sign-in code is 483920. Reference 12345 is not the code."
        ),
        Some("483920".to_owned())
    );
}

#[test]
fn codes_are_bounded_in_length() {
    assert_eq!(code(None, "Your code is 123."), None);
    assert_eq!(code(None, "Your code is 123456789."), None);
    assert_eq!(
        code(None, "Your code is ABC1234567890."),
        None,
        "alphanumeric codes stop at 12"
    );
    assert_eq!(
        code(None, "Your code is ABCD1234."),
        Some("ABCD1234".to_owned())
    );
}

#[test]
fn multibyte_whitespace_around_tokens_never_panics() {
    assert_eq!(code(None, "Event starts at 5:30\u{202f}PM tomorrow."), None);
    assert_eq!(
        code(
            None,
            "Your verification code is\u{00a0}483920\u{202f}today."
        ),
        Some("483920".to_owned())
    );
}
