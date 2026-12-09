use postio_classify::Bills;
use postio_model::BillKind;
use postio_model::test_corpus;

fn read(fixture: &str) -> Option<postio_classify::BillReading> {
    let message = test_corpus::load(fixture).parse();
    let subject = message.subject.clone().unwrap_or_default();
    let text = message.preview.clone().unwrap_or_default();
    Bills::shipped().read(&subject, &text)
}

#[test]
fn a_statement_is_a_bill_due_on_the_date_it_says() {
    let reading = read("bill-statement").expect("a bill");
    assert_eq!(reading.kind, BillKind::Due);
    assert_eq!(reading.due, Some(jiff::civil::date(2026, 6, 24)));
}

#[test]
fn the_paid_notice_is_paid_though_it_names_the_next_due_date() {
    let reading = read("bill-paid").expect("a notice");
    assert_eq!(reading.kind, BillKind::Paid);
}

#[test]
fn a_due_date_in_mail_that_is_no_statement_is_no_bill() {
    assert!(read("bill-not-a-bill").is_none());
}
