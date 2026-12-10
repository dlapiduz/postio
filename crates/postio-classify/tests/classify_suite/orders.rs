use postio_classify::Orders;
use postio_model::OrderStatus;
use postio_model::test_corpus::{self, Category};

fn read(fixture: &str) -> Option<postio_classify::Mention> {
    let message = test_corpus::load(fixture).parse();
    let subject = message.subject.clone().unwrap_or_default();
    let text = message.preview.clone().unwrap_or_default();
    Orders::shipped().read(&subject, &text)
}

#[test]
fn one_orders_life_reads_status_by_status() {
    let life = [
        ("order-confirmation", OrderStatus::Ordered, Some("100482")),
        ("order-shipped", OrderStatus::Shipped, Some("100482")),
        (
            "order-out-for-delivery",
            OrderStatus::OutForDelivery,
            Some("100482"),
        ),
        ("order-delivered", OrderStatus::Delivered, None),
        ("order-cancelled", OrderStatus::Cancelled, Some("100517")),
        (
            "order-same-number-other-merchant",
            OrderStatus::Ordered,
            Some("100482"),
        ),
    ];
    for (fixture, status, number) in life {
        let mention = read(fixture).unwrap_or_else(|| panic!("{fixture} is not read as an order"));
        assert_eq!(mention.status, status, "{fixture}");
        assert_eq!(
            mention.number.map(|found| found.key).as_deref(),
            number,
            "{fixture}"
        );
    }
}

#[test]
fn no_other_corpus_mail_is_an_order_but_the_shop_mail_already_in_it() {
    let own: Vec<_> = test_corpus::by_category(Category::Orders)
        .iter()
        .map(|fixture| fixture.name())
        .collect();
    let read_as_orders: Vec<_> = test_corpus::all()
        .iter()
        .map(|fixture| fixture.name())
        .filter(|name| !own.contains(name) && read(name).is_some())
        .collect();

    assert_eq!(
        read_as_orders,
        [
            "html-receipt-fixed-width",
            "html-tracking-pixel-remote-images",
            "html-transactional-receipt",
            "transactional-shipping-notice",
        ]
    );
}

#[test]
fn delivered_beats_out_for_delivery_when_both_phrases_appear() {
    let mention = Orders::shipped()
        .read(
            "Delivery update for order #100482",
            "Earlier today your parcel was out for delivery. It has been delivered to the front porch.",
        )
        .expect("an order");

    assert_eq!(mention.status, OrderStatus::Delivered);
    assert_eq!(
        mention.number.map(|found| found.key).as_deref(),
        Some("100482")
    );
}
