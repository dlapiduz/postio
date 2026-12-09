use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

use postio_account::backend::{
    AppendMessage, BodyPart, FlagChange, MailBackend, MailboxFilter, VecSink,
};
use postio_account::cancel::CancelToken;
use postio_account::gmail::GmailBackend;
use postio_model::{Flag, FlagSet, MailboxRole, RemoteId, Uid};

struct Rule {
    method: String,
    prefix: String,
    status: &'static str,
    json: String,
}

struct ScriptedServer {
    port: u16,
    rules: Arc<Mutex<VecDeque<Rule>>>,
    requests: Arc<Mutex<Vec<String>>>,
    _accept: thread::JoinHandle<()>,
}

impl ScriptedServer {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let rules: Arc<Mutex<VecDeque<Rule>>> = Arc::default();
        let requests: Arc<Mutex<Vec<String>>> = Arc::default();

        let serve_rules = rules.clone();
        let serve_requests = requests.clone();
        let accept = thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        break;
                    }
                    let request_line = line.trim_end().to_owned();
                    if request_line.is_empty() {
                        continue;
                    }
                    let mut content_length = 0usize;
                    let mut authorized = false;
                    loop {
                        line.clear();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 {
                            break;
                        }
                        let header = line.trim_end().to_ascii_lowercase();
                        if let Some(value) = header
                            .strip_prefix("content-length:")
                            .and_then(|value| value.trim().parse().ok())
                        {
                            content_length = value;
                        }
                        if header.starts_with("authorization: bearer ") {
                            authorized = true;
                        }
                        if line.trim_end().is_empty() {
                            break;
                        }
                    }
                    let mut body = vec![0u8; content_length];
                    let _ = reader.read_exact(&mut body);
                    let body = String::from_utf8_lossy(&body).into_owned();
                    serve_requests
                        .lock()
                        .expect("requests")
                        .push(format!("{request_line}\n{body}"));

                    let mut parts = request_line.split_whitespace();
                    let method = parts.next().unwrap_or_default().to_owned();
                    let path = parts.next().unwrap_or_default().to_owned();

                    let canned = if authorized {
                        let mut rules = serve_rules.lock().expect("rules");
                        let index = rules.iter().position(|rule| {
                            rule.method == method && path.starts_with(rule.prefix.as_str())
                        });
                        index.map(|index| rules.remove(index).expect("indexed"))
                    } else {
                        None
                    };
                    let response = match (authorized, canned) {
                        (false, _) => plain("401 Unauthorized", b"{}"),
                        (true, Some(rule)) => plain(rule.status, rule.json.as_bytes()),
                        (true, None) => plain(
                            "500 Internal Server Error",
                            format!("nothing scripted for {method} {path}").as_bytes(),
                        ),
                    };
                    if stream.write_all(&response).is_err() {
                        break;
                    }
                }
            }
        });

        Self {
            port,
            rules,
            requests,
            _accept: accept,
        }
    }

    fn on(&self, method: &str, prefix: &str, json: &str) -> &Self {
        self.answer(method, prefix, "200 OK", json)
    }

    fn answer(&self, method: &str, prefix: &str, status: &'static str, json: &str) -> &Self {
        self.rules.lock().expect("rules").push_back(Rule {
            method: method.to_owned(),
            prefix: prefix.to_owned(),
            status,
            json: json.to_owned(),
        });
        self
    }

    fn backend(&self) -> GmailBackend {
        GmailBackend::new("test-token").with_loopback_endpoint("127.0.0.1", self.port)
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().expect("requests").clone()
    }
}

fn plain(status: &str, body: &[u8]) -> Vec<u8> {
    let mut response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n",
        body.len()
    )
    .into_bytes();
    response.extend_from_slice(body);
    response
}

const LABELS: &str = r#"{"labels": [
    {"id": "INBOX", "name": "INBOX", "type": "system"},
    {"id": "SENT", "name": "SENT", "type": "system"},
    {"id": "DRAFT", "name": "DRAFT", "type": "system"},
    {"id": "TRASH", "name": "TRASH", "type": "system"},
    {"id": "SPAM", "name": "SPAM", "type": "system"},
    {"id": "Label_7", "name": "Receipts", "type": "user"}
]}"#;

#[tokio::test]
async fn labels_become_role_mailboxes_and_the_archive_exists() {
    let server = ScriptedServer::start();
    server.on("GET", "/gmail/v1/users/me/labels", LABELS);
    let backend = server.backend();

    let mailboxes = backend
        .list_mailboxes(&MailboxFilter::default())
        .await
        .expect("list");

    let by_path = |path: &str| {
        mailboxes
            .iter()
            .find(|mailbox| mailbox.path == path)
            .unwrap_or_else(|| panic!("no {path} in {mailboxes:?}"))
    };
    assert_eq!(by_path("Inbox").role, MailboxRole::Inbox);
    assert_eq!(by_path("Sent").role, MailboxRole::Sent);
    assert_eq!(by_path("Junk").role, MailboxRole::Junk);
    assert_eq!(
        by_path("Archive").role,
        MailboxRole::Archive,
        "archive exists even though Gmail has no label for it: it is the \
         destination the archive verb needs"
    );
    assert!(
        mailboxes.iter().any(|mailbox| mailbox.path == "Receipts"),
        "user labels surface as plain folders"
    );
}

#[tokio::test]
async fn fetched_headers_carry_the_id_verbatim_and_seen_is_inverted_unread() {
    let server = ScriptedServer::start();
    server.on("GET", "/gmail/v1/users/me/labels", LABELS);
    server.on(
        "GET",
        "/gmail/v1/users/me/messages?",
        r#"{"messages": [{"id": "gm-2"}, {"id": "gm-1"}], "resultSizeEstimate": 2}"#,
    );
    server.on(
        "GET",
        "/gmail/v1/users/me/messages/gm-1",
        r#"{"id": "gm-1", "labelIds": ["INBOX", "UNREAD"], "internalDate": "1755680000000",
            "sizeEstimate": 100, "payload": {"headers": [
              {"name": "Subject", "value": "First"},
              {"name": "From", "value": "Ada Lovelace <ada@example.com>"},
              {"name": "Message-ID", "value": "<first@example.com>"}]}}"#,
    );
    server.on(
        "GET",
        "/gmail/v1/users/me/messages/gm-2",
        r#"{"id": "gm-2", "labelIds": ["INBOX", "STARRED"], "internalDate": "1755770000000",
            "sizeEstimate": 200, "payload": {"headers": [
              {"name": "Subject", "value": "Second"}]}}"#,
    );
    let backend = server.backend();

    let set = [1, 2].into_iter().map(Uid::new).collect();
    let fetched = backend
        .fetch_headers("Inbox", &set, None, &CancelToken::new())
        .await
        .expect("fetch");

    assert_eq!(fetched.len(), 2);
    assert_eq!(
        fetched[0].remote_id,
        RemoteId::new("gm-1"),
        "position 1 is the oldest; the identity is the Gmail id verbatim"
    );
    assert!(!fetched[0].flags.is_seen(), "UNREAD present means not seen");
    assert!(
        fetched[1].flags.is_seen() && fetched[1].flags.is_flagged(),
        "no UNREAD means seen; STARRED means flagged: {:?}",
        fetched[1].flags
    );
    let envelope = fetched[0].envelope.as_ref().expect("envelope");
    assert_eq!(envelope.subject.as_deref(), Some("First"));
    assert_eq!(envelope.from[0].address, "ada@example.com");
    assert_eq!(envelope.from[0].name.as_deref(), Some("Ada Lovelace"));
}

#[tokio::test]
async fn the_metadata_already_says_what_the_promoted_headers_say() {
    let server = ScriptedServer::start();
    server.on("GET", "/gmail/v1/users/me/labels", LABELS);
    server.on(
        "GET",
        "/gmail/v1/users/me/messages?",
        r#"{"messages": [{"id": "gm-2"}, {"id": "gm-1"}], "resultSizeEstimate": 2}"#,
    );
    server.on(
        "GET",
        "/gmail/v1/users/me/messages/gm-1",
        r#"{"id": "gm-1", "labelIds": ["INBOX"], "internalDate": "1755680000000",
            "sizeEstimate": 100, "payload": {"headers": [
              {"name": "Subject", "value": "This week"},
              {"name": "List-Unsubscribe", "value": "<https://ledger.example/u/9>"},
              {"name": "Precedence", "value": "bulk"}]}}"#,
    );
    server.on(
        "GET",
        "/gmail/v1/users/me/messages/gm-2",
        r#"{"id": "gm-2", "labelIds": ["INBOX"], "internalDate": "1755770000000",
            "sizeEstimate": 200, "payload": {"headers": [
              {"name": "Subject", "value": "Lunch"}]}}"#,
    );
    let backend = server.backend();

    let set = [1, 2].into_iter().map(Uid::new).collect();
    let fetched = backend
        .fetch_headers("Inbox", &set, None, &CancelToken::new())
        .await
        .expect("fetch");
    assert_eq!(
        fetched
            .iter()
            .map(|message| message.promoted)
            .collect::<Vec<_>>(),
        vec![
            Some(postio_model::promoted::PromotedHeaders {
                unsubscribe_offered: true,
                automation: postio_model::promoted::PRECEDENCE_BULK,
            }),
            Some(postio_model::promoted::PromotedHeaders::default()),
        ]
    );
}

#[tokio::test]
async fn marking_seen_removes_unread_and_reports_the_labels_truth() {
    let server = ScriptedServer::start();
    server.on(
        "POST",
        "/gmail/v1/users/me/messages/gm-1/modify",
        r#"{"id": "gm-1", "labelIds": ["INBOX"]}"#,
    );
    server.on(
        "GET",
        "/gmail/v1/users/me/messages/gm-1",
        r#"{"id": "gm-1", "labelIds": ["INBOX"]}"#,
    );
    let backend = server.backend();

    let updates = backend
        .store_flags(
            "Inbox",
            &[RemoteId::new("gm-1")],
            &FlagChange::Add(FlagSet::from_iter([Flag::Seen])),
        )
        .await
        .expect("store");

    assert_eq!(updates.len(), 1);
    assert!(updates[0].flags.is_seen());
    let modify = server
        .requests()
        .iter()
        .find(|request| request.contains("/modify"))
        .cloned()
        .expect("the modify request");
    assert!(
        modify.contains("removeLabelIds") && modify.contains("UNREAD"),
        "seen travels as removing UNREAD: {modify}"
    );
}

#[tokio::test]
async fn archiving_removes_the_inbox_label_and_adds_nothing() {
    let server = ScriptedServer::start();
    server.on("GET", "/gmail/v1/users/me/labels", LABELS);
    server.on(
        "POST",
        "/gmail/v1/users/me/messages/gm-1/modify",
        r#"{"id": "gm-1", "labelIds": []}"#,
    );
    let backend = server.backend();

    let mapping = backend
        .move_messages("Inbox", &[RemoteId::new("gm-1")], "Archive")
        .await
        .expect("archive");

    assert_eq!(mapping[0].destination_remote_id(), RemoteId::new("gm-1"));
    let modify = server
        .requests()
        .iter()
        .find(|request| request.contains("/modify"))
        .cloned()
        .expect("the modify request");
    assert!(
        modify.contains(r#""removeLabelIds":["INBOX"]"#),
        "archive means remove-INBOX-label: {modify}"
    );
    assert!(
        !modify.contains("addLabelIds") || modify.contains(r#""addLabelIds":[]"#),
        "and nothing is added: {modify}"
    );
}

#[tokio::test]
async fn the_deleted_mark_is_the_trash_and_expunge_is_permanent_and_targeted() {
    let server = ScriptedServer::start();
    server.on(
        "POST",
        "/gmail/v1/users/me/messages/gm-1/trash",
        r#"{"id": "gm-1", "labelIds": ["TRASH"]}"#,
    );
    server.on("DELETE", "/gmail/v1/users/me/messages/gm-1", r#"{}"#);
    let backend = server.backend();

    let updates = backend
        .store_flags(
            "Inbox",
            &[RemoteId::new("gm-1")],
            &FlagChange::Add(FlagSet::from_iter([Flag::Deleted])),
        )
        .await
        .expect("trash");
    assert_eq!(updates.len(), 1);

    let deleted = backend
        .expunge("Trash", Some(&[RemoteId::new("gm-1")]))
        .await
        .expect("expunge");
    assert_eq!(deleted, vec![RemoteId::new("gm-1")]);

    let untargeted = backend.expunge("Trash", None).await.expect("no-op");
    assert!(
        untargeted.is_empty(),
        "an untargeted expunge deletes nothing this adapter was not handed by id"
    );
}

#[tokio::test]
async fn an_append_inserts_the_raw_message_under_the_right_labels() {
    let server = ScriptedServer::start();
    server.on("GET", "/gmail/v1/users/me/labels", LABELS);
    server.on(
        "POST",
        "/gmail/v1/users/me/messages",
        r#"{"id": "gm-new", "labelIds": ["SENT"]}"#,
    );
    let backend = server.backend();

    let mapping = backend
        .append(
            "Sent",
            &AppendMessage::new(b"Subject: hi\r\n\r\nx".to_vec())
                .with_flags(FlagSet::from_iter([Flag::Seen])),
        )
        .await
        .expect("append")
        .expect("the created id comes back");

    assert_eq!(mapping.destination_remote_id(), RemoteId::new("gm-new"));
    let insert = server
        .requests()
        .iter()
        .find(|request| request.contains("POST /gmail/v1/users/me/messages"))
        .cloned()
        .expect("the insert request");
    assert!(
        insert.contains("SENT") && !insert.contains("UNREAD"),
        "a seen append carries its label and no UNREAD: {insert}"
    );
}

#[tokio::test]
async fn a_whole_body_arrives_from_the_raw_format() {
    let server = ScriptedServer::start();
    let raw = io_gmail::v1::rest::messages::encode_raw(
        b"Return-Path: <ada@example.com>\r\nSubject: hi\r\n\r\nthe body",
    );
    server.on(
        "GET",
        "/gmail/v1/users/me/messages/gm-1",
        &format!(r#"{{"id": "gm-1", "raw": "{raw}"}}"#),
    );
    let backend = server.backend();

    let mut sink = VecSink::new();
    let fetched = backend
        .fetch_part(
            "Inbox",
            &RemoteId::new("gm-1"),
            &BodyPart::Whole,
            &mut sink,
            &CancelToken::new(),
        )
        .await
        .expect("fetch the body");

    assert_eq!(fetched.remote_id, RemoteId::new("gm-1"));
    assert!(sink.into_inner().starts_with(b"Return-Path:"));
}

#[tokio::test]
async fn find_by_message_id_asks_gmails_own_search() {
    let server = ScriptedServer::start();
    server.on(
        "GET",
        "/gmail/v1/users/me/messages?",
        r#"{"messages": [{"id": "gm-found"}], "resultSizeEstimate": 1}"#,
    );
    let backend = server.backend();

    let found = backend
        .find_by_message_id("Sent", "<hello@example.com>")
        .await
        .expect("search");
    assert_eq!(found, Some(RemoteId::new("gm-found")));
    assert!(
        server.requests()[0].contains("rfc822msgid"),
        "{:?}",
        server.requests()
    );
}

fn label_creates(server: &ScriptedServer) -> Vec<serde_json::Value> {
    server
        .requests()
        .iter()
        .filter(|request| request.starts_with("POST /gmail/v1/users/me/labels"))
        .map(|request| {
            serde_json::from_str(request.split_once('\n').expect("a body").1).expect("json")
        })
        .collect()
}

#[tokio::test]
async fn a_nested_folder_creates_each_missing_label_down_its_path() {
    let server = ScriptedServer::start();
    server.on("GET", "/gmail/v1/users/me/labels", LABELS);
    server.on(
        "POST",
        "/gmail/v1/users/me/labels",
        r#"{"id": "Label_8", "name": "Receipts/2026", "type": "user"}"#,
    );
    server.on(
        "POST",
        "/gmail/v1/users/me/labels",
        r#"{"id": "Label_9", "name": "Receipts/2026/Travel", "type": "user"}"#,
    );
    let backend = server.backend();

    backend
        .create_mailbox("Receipts/2026/Travel")
        .await
        .expect("create");

    let names: Vec<_> = label_creates(&server)
        .iter()
        .map(|label| label["name"].clone())
        .collect();
    assert_eq!(
        names,
        ["Receipts/2026", "Receipts/2026/Travel"],
        "Gmail nests a label only under a parent that exists, so the parent goes first"
    );
}

#[tokio::test]
async fn creating_a_label_that_exists_succeeds_without_asking_the_server() {
    let server = ScriptedServer::start();
    server.on("GET", "/gmail/v1/users/me/labels", LABELS);
    let backend = server.backend();

    backend
        .create_mailbox("Receipts")
        .await
        .expect("an existing label is success");

    assert!(label_creates(&server).is_empty());
}

#[tokio::test]
async fn a_label_another_client_just_made_is_success() {
    let server = ScriptedServer::start();
    server.on("GET", "/gmail/v1/users/me/labels", LABELS);
    server.answer(
        "POST",
        "/gmail/v1/users/me/labels",
        "409 Conflict",
        r#"{"error": {"code": 409, "message": "Label name exists or conflicts", "status": "ALREADY_EXISTS"}}"#,
    );
    let backend = server.backend();

    backend
        .create_mailbox("Projects")
        .await
        .expect("a lost race is still a folder that exists");
}

#[tokio::test]
async fn a_name_gmail_refuses_is_a_rejection_not_a_retry() {
    let server = ScriptedServer::start();
    server.on("GET", "/gmail/v1/users/me/labels", LABELS);
    server.answer(
        "POST",
        "/gmail/v1/users/me/labels",
        "400 Bad Request",
        r#"{"error": {"code": 400, "message": "Invalid label name", "status": "INVALID_ARGUMENT"}}"#,
    );
    let backend = server.backend();

    let error = backend
        .create_mailbox("Projects")
        .await
        .expect_err("refused");

    assert!(
        matches!(
            &error,
            postio_account::backend::BackendError::Rejected { reason, .. }
                if reason.contains("Invalid label name")
        ),
        "{error:?}"
    );
}

#[tokio::test]
async fn a_label_counts_the_servers_messages_total() {
    let server = ScriptedServer::start();
    server.on("GET", "/gmail/v1/users/me/labels", LABELS);
    server.on(
        "GET",
        "/gmail/v1/users/me/labels/Label_7",
        r#"{"id": "Label_7", "name": "Receipts", "type": "user", "messagesTotal": 1}"#,
    );
    server.on("GET", "/gmail/v1/users/me/labels", LABELS);
    server.on(
        "GET",
        "/gmail/v1/users/me/labels/Label_7",
        r#"{"id": "Label_7", "name": "Receipts", "type": "user", "messagesTotal": 0}"#,
    );
    let backend = server.backend();

    assert_eq!(
        backend
            .mailbox_message_count("Receipts")
            .await
            .expect("count"),
        1
    );
    assert_eq!(
        backend
            .mailbox_message_count("Receipts")
            .await
            .expect("count"),
        0
    );
}

#[tokio::test]
async fn deleting_a_label_removes_it_from_the_listing() {
    let server = ScriptedServer::start();
    server.on("GET", "/gmail/v1/users/me/labels", LABELS);
    server.answer(
        "DELETE",
        "/gmail/v1/users/me/labels/Label_7",
        "204 No Content",
        "",
    );
    server.on(
        "GET",
        "/gmail/v1/users/me/labels",
        r#"{"labels": [{"id": "INBOX", "name": "INBOX", "type": "system"}]}"#,
    );
    let backend = server.backend();

    backend.delete_mailbox("Receipts").await.expect("delete");

    assert!(
        server
            .requests()
            .iter()
            .any(|request| request.starts_with("DELETE /gmail/v1/users/me/labels/Label_7")),
        "{:?}",
        server.requests()
    );
    let paths: Vec<String> = backend
        .list_mailboxes(&MailboxFilter::default())
        .await
        .expect("list")
        .into_iter()
        .map(|mailbox| mailbox.path)
        .collect();
    assert!(!paths.contains(&"Receipts".to_owned()), "{paths:?}");
}

#[tokio::test]
async fn deleting_a_label_that_is_gone_succeeds_without_asking() {
    let server = ScriptedServer::start();
    server.on("GET", "/gmail/v1/users/me/labels", LABELS);
    let backend = server.backend();

    backend
        .delete_mailbox("Projects")
        .await
        .expect("already gone is what the caller asked for");

    assert!(
        !server
            .requests()
            .iter()
            .any(|request| request.starts_with("DELETE")),
        "{:?}",
        server.requests()
    );
}

const NESTED_LABELS: &str = r#"{"labels": [
    {"id": "INBOX", "name": "INBOX", "type": "system"},
    {"id": "Label_7", "name": "Receipts", "type": "user"},
    {"id": "Label_8", "name": "Receipts/2025", "type": "user"},
    {"id": "Label_9", "name": "Receipts 2024", "type": "user"},
    {"id": "Label_10", "name": "Bills", "type": "user"}
]}"#;

fn label_patches(server: &ScriptedServer) -> Vec<(String, serde_json::Value)> {
    server
        .requests()
        .iter()
        .filter(|request| request.starts_with("PATCH /gmail/v1/users/me/labels/"))
        .map(|request| {
            let (line, body) = request.split_once('\n').expect("a body");
            let id = line
                .split_whitespace()
                .nth(1)
                .and_then(|path| path.rsplit('/').next())
                .expect("a label id");
            let body: serde_json::Value = serde_json::from_str(body).expect("json");
            (id.to_owned(), body["name"].clone())
        })
        .collect()
}

#[tokio::test]
async fn a_renamed_label_takes_its_nested_labels_along() {
    let server = ScriptedServer::start();
    server.on("GET", "/gmail/v1/users/me/labels", NESTED_LABELS);
    server.on(
        "PATCH",
        "/gmail/v1/users/me/labels/Label_7",
        r#"{"id": "Label_7", "name": "Expenses", "type": "user"}"#,
    );
    server.on(
        "PATCH",
        "/gmail/v1/users/me/labels/Label_8",
        r#"{"id": "Label_8", "name": "Expenses/2025", "type": "user"}"#,
    );
    let backend = server.backend();

    backend
        .rename_mailbox("Receipts", "Expenses")
        .await
        .expect("rename");

    assert_eq!(
        label_patches(&server),
        [
            ("Label_7".to_owned(), serde_json::json!("Expenses")),
            ("Label_8".to_owned(), serde_json::json!("Expenses/2025")),
        ],
        "Gmail's API renames one label at a time, so each nested label is renamed too; \
         a label that only shares the prefix is not"
    );
}

#[tokio::test]
async fn a_rename_onto_a_listed_label_is_refused_without_asking_gmail() {
    let server = ScriptedServer::start();
    server.on("GET", "/gmail/v1/users/me/labels", NESTED_LABELS);
    let backend = server.backend();

    let error = backend
        .rename_mailbox("Receipts", "Bills")
        .await
        .expect_err("the name is taken");

    assert!(
        matches!(
            &error,
            postio_account::backend::BackendError::Rejected { reason, .. } if reason.contains("exists")
        ),
        "{error:?}"
    );
    assert!(label_patches(&server).is_empty());
}

#[tokio::test]
async fn a_rename_gmail_refuses_is_a_rejection_not_a_retry() {
    let server = ScriptedServer::start();
    server.on("GET", "/gmail/v1/users/me/labels", NESTED_LABELS);
    server.answer(
        "PATCH",
        "/gmail/v1/users/me/labels/Label_7",
        "409 Conflict",
        r#"{"error": {"code": 409, "message": "Label name exists or conflicts", "status": "ALREADY_EXISTS"}}"#,
    );
    let backend = server.backend();

    let error = backend
        .rename_mailbox("Receipts", "Expenses")
        .await
        .expect_err("refused");

    assert!(
        matches!(
            &error,
            postio_account::backend::BackendError::Rejected { reason, .. }
                if reason.contains("Label name exists")
        ),
        "{error:?}"
    );
}
