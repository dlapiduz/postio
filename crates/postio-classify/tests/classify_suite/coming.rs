use postio_classify::Coming;

fn asks(subject: &str, from: &str) -> bool {
    Coming::shipped().is_candidate(subject, from)
}

#[test]
fn a_booking_a_check_in_a_flight_and_an_appointment_are_candidates_by_subject() {
    for subject in [
        "Your booking is confirmed",
        "Check-in opens tomorrow",
        "Your flight to Lisbon",
        "Appointment reminder: Tuesday 9:30",
        "Reservation for two, Friday",
        "Your boarding pass",
    ] {
        assert!(asks(subject, "ada@example.com"), "{subject}");
    }
}

#[test]
fn a_sender_that_only_books_is_a_candidate_whatever_the_subject() {
    assert!(asks("Details", "reservations@example.com"));
    assert!(asks("Details", "Appointments@example.com"));
}

#[test]
fn ordinary_mail_is_not_a_candidate() {
    assert!(!asks("Lunch on Friday?", "ada@example.com"));
    assert!(!asks("Weekly digest", "news@example.com"));
}

#[test]
fn a_word_inside_a_longer_one_does_not_count() {
    assert!(!asks("Overbooking is a mistake", "ada@example.com"));
}
