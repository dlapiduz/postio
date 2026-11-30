use chrono::{DateTime, TimeZone, Utc};
use postio_model::*;

fn at(secs: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(secs, 0)
        .single()
        .expect("valid timestamp")
}

fn stamp(secs: i64) -> jiff::Timestamp {
    jiff::Timestamp::from_second(secs).expect("valid timestamp")
}

fn roundtrip<T>(value: &T) -> T
where
    T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let json = serde_json::to_string(value).expect("serialize");
    let back: T = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(value, &back, "round-trip mismatch for {json}");
    back
}

fn sample_account() -> Account {
    Account {
        id: AccountId::new(1),
        display_name: "Personal".into(),
        address: EmailAddress::new(Some("Ada"), "ada@example.com"),
        incoming: ServerConfig {
            host: "imap.example.com".into(),
            port: 993,
            security: TransportSecurity::Tls,
            username: "ada@example.com".into(),
        },
        outgoing: ServerConfig {
            host: "smtp.example.com".into(),
            port: 587,
            security: TransportSecurity::StartTls,
            username: "ada@example.com".into(),
        },
        auth: AuthMethod::AppPassword,
        oauth: Some(OAuthConfig {
            client_id: "client-1".into(),
            token_url: "https://login.example.com/token".into(),
            authorize_url: "https://login.example.com/authorize".into(),
            scopes: "mail.everything".into(),
            refresh_token_lifetime_days: Some(7),
        }),
        enabled: true,
        identities: vec![sample_identity()],
        signatures: Vec::new(),
        max_message_size: Some(25_000_000),
        default_signature_id: Some(SignatureId::new(4)),
        backend: postio_model::account::Backend::Imap,
        created_at: stamp(1_000),
        pending_deletion: false,
        is_default: true,
    }
}

fn sample_identity() -> Identity {
    Identity {
        id: IdentityId::new(7),
        account_id: AccountId::new(1),
        display_name: "Ada Lovelace".into(),
        address: EmailAddress::new(Some("Ada Lovelace"), "ada@example.com"),
        reply_to: Some(EmailAddress::new(None::<String>, "replies@example.com")),
        signature: Some(Signature {
            id: Default::default(),
            name: String::new(),
            text: "— Ada".into(),
            html: Some("<p>— Ada</p>".into()),
        }),
        is_default: true,
    }
}

fn sample_mailbox() -> Mailbox {
    Mailbox {
        id: MailboxId::new(3),
        account_id: AccountId::new(1),
        parent_id: None,
        name: "Sent Messages".into(),
        path: "Sent Messages".into(),
        delimiter: Some('/'),
        role: MailboxRole::Sent,
        selectable: true,
        subscribed: true,
        counts: MailboxCounts {
            total: 42,
            unread: 3,
            flagged: 1,
            snoozed: 0,
            attention: 0,
        },
        generation: Some(Generation::new(12)),
        uid_next: Some(Uid::new(900)),
        highest_mod_seq: Some(ModSeq::new(4_000)),
        last_synced_at: Some(stamp(2_000)),
        signature_id: Some(SignatureId::new(5)),
        backfill_excluded: false,
        pending_create: false,
    }
}

fn sample_attachment() -> Attachment {
    Attachment {
        id: AttachmentId::new(11),
        message_id: MessageId::new(5),
        filename: Some("contract.pdf".into()),
        mime_type: "application/pdf".into(),
        size: 8_192,
        content_id: Some("cid-1".into()),
        disposition: Disposition::Attachment,
        part_id: Some("2.1".into()),
        part_headers: Some("Content-Type: application/pdf\r\n".into()),
        blob_id: Some(BlobId::new("sha256:deadbeef")),
    }
}

fn sample_message() -> Message {
    let mut message = Message::new(
        AccountId::new(1),
        MailboxId::new(3),
        postio_model::chrono_bridge::to_timestamp(at(3_000)),
    );
    message.id = MessageId::new(5);
    message.thread_id = Some(ThreadId::new(9));
    message.rfc_message_id = Some(RfcMessageId::new("<a@example.com>"));
    message.in_reply_to = Some(RfcMessageId::new("<b@example.com>"));
    message.references = vec![
        RfcMessageId::new("<c@example.com>"),
        RfcMessageId::new("<b@example.com>"),
    ];
    message.from = vec![EmailAddress::new(Some("Alice"), "alice@example.com")];
    message.sender = Some(EmailAddress::new(None::<String>, "bounce@example.com"));
    message.reply_to = vec![EmailAddress::new(None::<String>, "list@example.com")];
    message.to = vec![EmailAddress::new(Some("Ada"), "ada@example.com")];
    message.cc = vec![EmailAddress::new(None::<String>, "cc@example.com")];
    message.bcc = vec![EmailAddress::new(None::<String>, "bcc@example.com")];
    message.subject = Some("Re: Contract".into());
    message.date = Some(postio_model::chrono_bridge::to_timestamp(at(2_900)));
    message.body = MessageBody {
        text: Some("hello".into()),
        html: Some("<p>hello</p>".into()),
    };
    message.preview = Some("hello".into());
    message.attachments = vec![sample_attachment()];
    message.flags = FlagSet::from_iter([Flag::Seen, Flag::Keyword("Work".into())]);
    message.labels = vec![LabelId::new(2)];
    message.size = 12_345;
    message.headers = Headers::from_iter([("X-Mailer", "postio"), ("Received", "from a")]);
    message.server = ServerIdentifiers {
        content_identity: None,
        uid: Some(Uid::new(881)),
        uid_validity: Some(UidValidity::new(12)),
        mod_seq: Some(ModSeq::new(3_999)),
        remote_id: Some(RemoteId::new("gm-1234")),
    };
    message.sync = LocalSyncState {
        body_state: BodyState::Full,
        flags_dirty: true,
        has_pending_operations: true,
        deleted_locally: false,
        last_synced_at: Some(postio_model::chrono_bridge::to_timestamp(at(3_100))),
    };
    message.raw_blob_id = Some(BlobId::new("sha256:cafe"));
    message
}

fn sample_thread() -> Thread {
    Thread {
        id: ThreadId::new(9),
        account_id: AccountId::new(1),
        subject: Some("Contract".into()),
        message_ids: vec![MessageId::new(4), MessageId::new(5)],
        participants: vec![EmailAddress::new(Some("Alice"), "alice@example.com")],
        mailbox_ids: vec![MailboxId::new(3)],
        labels: vec![LabelId::new(2)],
        message_count: 2,
        unread_count: 1,
        has_attachments: true,
        is_flagged: false,
        first_at: postio_model::chrono_bridge::to_timestamp(at(2_800)),
        last_at: postio_model::chrono_bridge::to_timestamp(at(3_000)),
    }
}

fn sample_contact() -> Contact {
    Contact {
        id: ContactId::new(21),
        name: Some("Alice".into()),
        organization: Some("Example Ltd".into()),
        note: Some("met at the conference".into()),
        source: postio_model::ContactSource::User,
        state: ContactState::Deleted,
        preferred: AddressId::new(8),
        addresses: vec![
            ContactAddress {
                id: AddressId::new(7),
                address: EmailAddress::new(Some("Alice"), "alice@work.example"),
                times_seen: 10,
                last_seen_at: Some(stamp(3_000)),
                written: 2,
            },
            ContactAddress {
                id: AddressId::new(8),
                address: EmailAddress::new(None::<String>, "alice@home.example"),
                times_seen: 2,
                last_seen_at: Some(stamp(2_000)),
                written: 1,
            },
        ],
        seen_name: Some("Alice".into()),
        times_seen: 12,
        last_seen_at: Some(stamp(3_000)),
        written: 3,
        kind: postio_model::ContactKind::Company,
        kind_source: postio_model::KindSource::User,
        saved_at: Some(stamp(2_500)),
        given_name: Some("Alice".into()),
        family_name: Some("Example".into()),
        show_as: postio_model::ShowAs::LastFirst,
        title: Some("Engineer".into()),
    }
}

fn sample_draft() -> Draft {
    Draft {
        id: DraftId::new(31),
        account_id: AccountId::new(1),
        identity_id: Some(IdentityId::new(7)),
        kind: DraftKind::Reply,
        in_reply_to: Some(MessageId::new(5)),
        forwarded_from: Some(MessageId::new(6)),
        thread_id: Some(ThreadId::new(9)),
        to: vec![EmailAddress::new(Some("Alice"), "alice@example.com")],
        cc: vec![],
        bcc: vec![],
        subject: "Re: Contract".into(),
        body: MessageBody {
            text: Some("sure".into()),
            html: Some("<p>sure</p>".into()),
        },
        rich: true,
        body_markdown: Some("sure".into()),
        labels: vec![LabelId::new(2), LabelId::new(4)],
        calendar_reply: Some("BEGIN:VCALENDAR\r\nMETHOD:REPLY\r\nEND:VCALENDAR\r\n".into()),
        remind_at: Some("2026-09-29T07:00:00Z".parse().unwrap()),
        attachments: vec![],
        state: DraftState::Editing,
        rfc_message_id: Some(postio_model::RfcMessageId::new("reserved@example.com")),
        server: ServerIdentifiers::default(),
        created_at: stamp(3_200),
        updated_at: stamp(3_300),
    }
}

fn sample_label() -> Label {
    Label {
        id: LabelId::new(2),
        account_id: AccountId::new(1),
        name: "Work".into(),
        color: Some("#5980a6".into()),
    }
}

fn sample_contact_group() -> ContactGroup {
    ContactGroup {
        id: ContactGroupId::new(3),
        name: "Book club".into(),
        uid: Some("group-uid-1".into()),
        created_at: stamp(3_400),
    }
}

#[test]
fn every_entity_round_trips() {
    roundtrip(&sample_account());
    roundtrip(&sample_identity());
    roundtrip(&sample_mailbox());
    roundtrip(&sample_message());
    roundtrip(&sample_thread());
    roundtrip(&sample_attachment());
    roundtrip(&sample_contact());
    roundtrip(&sample_contact_group());
    roundtrip(&sample_label());
    roundtrip(&sample_draft());
}

#[test]
fn enums_and_value_objects_round_trip() {
    roundtrip(&Flag::Seen);
    roundtrip(&Flag::Keyword("Work".into()));
    roundtrip(&FlagSet::from_iter([Flag::Seen, Flag::Flagged]));
    roundtrip(&MailboxRole::Junk);
    roundtrip(&Disposition::Inline);
    roundtrip(&TransportSecurity::StartTls);
    roundtrip(&AuthMethod::OAuth2);
    roundtrip(&BodyState::HeadersOnly);
    roundtrip(&DraftState::Failed);
    roundtrip(&DraftKind::Forward);
    roundtrip(&EmailAddress::new(Some("Alice"), "alice@example.com"));
    roundtrip(&Headers::from_iter([("To", "a@b")]));
    roundtrip(&AccountId::new(1));
    roundtrip(&RfcMessageId::new("<a@b>"));
}

#[test]
fn ids_serialize_transparently() {
    assert_eq!(serde_json::to_string(&AccountId::new(4)).unwrap(), "4");
    assert_eq!(serde_json::to_string(&Uid::new(7)).unwrap(), "7");
    assert_eq!(serde_json::to_string(&AddressId::new(9)).unwrap(), "9");
    assert_eq!(
        serde_json::to_string(&RfcMessageId::new("<a@b>")).unwrap(),
        "\"<a@b>\""
    );
}

#[test]
fn a_repeat_writes_its_weekdays_by_their_short_names() {
    let repeat = postio_model::calendar::Repeat {
        frequency: postio_model::calendar::Frequency::Weekly,
        interval: 1,
        weekdays: vec![jiff::civil::Weekday::Monday, jiff::civil::Weekday::Sunday],
        until: Some(jiff::civil::date(2026, 12, 31)),
        count: None,
    };
    let json = serde_json::to_string(&repeat).expect("serialize");
    assert!(json.contains(r#""weekdays":["Mon","Sun"]"#), "{json}");
    assert!(json.contains(r#""until":"2026-12-31""#), "{json}");
    roundtrip(&repeat);
}
