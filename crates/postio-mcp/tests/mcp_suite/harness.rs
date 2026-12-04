use postio_account::secret::MemorySecretStore;
use postio_host::Host;
use postio_mcp::{Audit, Backend, Held, Lease, Server};
use postio_model::{AccountId, EmailAddress, MailboxId, Message, MessageId};
use postio_storage::Store;
use postio_storage::repository::{
    AccountRepository, MessageRepository, OperationQueueRepository, StoredBody, ThreadingRepository,
};
use postio_storage::test_support;
use serde_json::{Value, json};
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

pub const ADA: &str = "test@example.com";
pub const OTHER: &str = "other@example.org";

pub const INBOX_ONLY: &str = "[mcp.accounts.\"test@example.com\"]\nmailboxes = [\"INBOX\"]\n";
pub const EVERY_FOLDER: &str = "[mcp.accounts.\"test@example.com\"]\nmailboxes = [\"*\"]\n";
pub const ORGANIZE: &str = "[mcp.accounts.\"test@example.com\"]\nmailboxes = [\"*\"]\n\
actions = [\"archive\", \"move\", \"label\", \"folders\", \"propose_cleanup\"]\n";

pub const COMMON: &str = "harborview";

pub struct Counted {
    held: Held,
    leases: Rc<Cell<u32>>,
}

impl Backend for Counted {
    fn lease(&mut self) -> Result<Lease, String> {
        self.leases.set(self.leases.get() + 1);
        self.held.lease()
    }
}

pub struct World {
    pub rt: tokio::runtime::Runtime,
    pub database: Store,
    pub ada: AccountId,
    pub other: AccountId,
    pub inbox: MailboxId,
    pub archive: MailboxId,
    pub projects: MailboxId,
    pub trash: MailboxId,
    pub junk: MailboxId,
    pub budget: MessageId,
    pub archived: MessageId,
    pub html: MessageId,
    pub elsewhere: MessageId,
    pub server: Server<Counted>,
    pub leases: Rc<Cell<u32>>,
    pub config: PathBuf,
    pub audit: PathBuf,
    host: Arc<Host>,
    next_id: Cell<u64>,
    _directory: tempfile::TempDir,
}

impl World {
    pub fn new(shared: &str) -> World {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        let directory = tempfile::tempdir().expect("a directory");
        let (database, ada, other, inbox, archive, other_inbox, folders) = rt.block_on(async {
            let database = test_support::memory().await;
            let connection = database.connect().await.expect("a connection");
            postio_index::index::ensure_schema(&connection)
                .await
                .expect("the index");
            let (account, inbox) = test_support::account_with_inbox(&connection).await;
            let archive = test_support::mailbox(&connection, &account, "Archive").await;
            test_support::mailbox(&connection, &account, "Drafts").await;
            let mut folders = Vec::new();
            for path in ["Projects", "Trash", "Junk"] {
                folders.push(test_support::mailbox(&connection, &account, path).await.id);
            }
            let mut other =
                postio_model::Account::new("Other", EmailAddress::new(Some("Other Person"), OTHER));
            other.incoming.host = "imap.example.org".to_owned();
            other.outgoing.host = "smtp.example.org".to_owned();
            AccountRepository::new(&connection)
                .create(&mut other)
                .await
                .expect("a second account");
            let other_inbox = test_support::mailbox(&connection, &other, "INBOX").await;
            (
                database,
                account.id,
                other.id,
                inbox,
                archive.id,
                other_inbox.id,
                folders,
            )
        });

        let blobs = postio_storage::BlobStore::open(
            directory.path().join("blobs"),
            &test_support::blob_keys(),
        )
        .expect("a blob store");
        let host = Arc::new(
            Host::start(database.clone(), blobs, |wiring| {
                wiring.with_secrets(Arc::new(MemorySecretStore::new()))
            })
            .expect("a host"),
        );

        let config = directory.path().join("config.toml");
        std::fs::write(&config, shared).expect("the config");
        host.read_config_at(config.clone());
        let audit = directory.path().join("mcp-access.log");
        let leases = Rc::new(Cell::new(0));
        let server = Server::new(
            Counted {
                held: Held::new(host.connector()),
                leases: Rc::clone(&leases),
            },
            Some(config.clone()),
            Audit::to_file(audit.clone()),
        );

        let mut world = World {
            rt,
            database,
            ada,
            other,
            inbox,
            archive,
            projects: folders[0],
            trash: folders[1],
            junk: folders[2],
            budget: MessageId::UNASSIGNED,
            archived: MessageId::UNASSIGNED,
            html: MessageId::UNASSIGNED,
            elsewhere: MessageId::UNASSIGNED,
            server,
            leases,
            config,
            audit,
            host,
            next_id: Cell::new(1),
            _directory: directory,
        };
        world.budget = world.message(ada, inbox, |message| {
            message.subject = Some("Atlas budget".into());
            message.from = vec![EmailAddress::new(Some("Grace Hopper"), "grace@example.org")];
            message.to = vec![EmailAddress::new(Some("Test User"), ADA)];
            message.body.text = Some(format!("The atlas budget is due Friday. {COMMON}\n\nGrace"));
        });
        world.archived = world.message(ada, archive, |message| {
            message.subject = Some("Quarterly numbers".into());
            message.from = vec![EmailAddress::new(None::<&str>, "finance@example.net")];
            message.body.text = Some(format!("The quarterly numbers are in. {COMMON}"));
        });
        world.html = world.message(ada, inbox, |message| {
            message.subject = Some("Newsletter".into());
            message.from = vec![EmailAddress::new(None::<&str>, "news@example.net")];
            message.body.text = None;
            message.body.html = Some(format!(
                "<p>Hello <b>reader</b>, {COMMON}.</p>\
                 <script>steal(document.cookie)</script>\
                 <img src=\"https://tracker.example.net/pixel.gif\" width=1 height=1>\
                 <p onclick=\"steal()\">Read on.</p>"
            ));
        });
        world.elsewhere = world.message(other, other_inbox, |message| {
            message.subject = Some("Private matter".into());
            message.from = vec![EmailAddress::new(None::<&str>, "someone@example.net")];
            message.body.text = Some(format!("Not for the agent. {COMMON}"));
        });
        world
    }

    pub fn message(
        &self,
        account: AccountId,
        mailbox: MailboxId,
        shape: impl FnOnce(&mut Message),
    ) -> MessageId {
        let mut message = Message::new(account, mailbox, jiff::Timestamp::now());
        message.rfc_message_id = Some(postio_model::RfcMessageId::new(format!(
            "mcp-suite-{}@example.invalid",
            self.next_id.replace(self.next_id.get() + 1)
        )));
        shape(&mut message);
        self.store(message)
    }

    pub fn store(&self, mut message: Message) -> MessageId {
        message.sync.body_state = postio_model::BodyState::Full;
        let body = message.body.clone();
        self.rt.block_on(async {
            let connection = self.database.connect().await.expect("a connection");
            let messages = MessageRepository::new(&connection);
            let id = messages.create(&mut message).await.expect("a message");
            messages
                .set_body(
                    id,
                    &StoredBody {
                        text: body.text.clone(),
                        html: body.html.clone(),
                        headers: None,
                        headers_truncated: false,
                        encoding_problems: false,
                    },
                    postio_model::BodyState::Full,
                )
                .await
                .expect("the body");
            postio_index::index::index_body_of(&connection, id.get(), &body)
                .await
                .expect("indexed");
            message.id = id;
            ThreadingRepository::new(&connection, message.account_id)
                .thread(&message)
                .await
                .expect("threaded");
            id
        })
    }

    pub fn share(&self, shared: &str) {
        std::fs::write(&self.config, shared).expect("the config");
    }

    pub fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id.replace(self.next_id.get() + 1);
        let line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let answer = self
            .server
            .handle(&line.to_string())
            .expect("a request is answered");
        let answer: Value = serde_json::from_str(&answer).expect("the answer is JSON");
        assert_eq!(answer["jsonrpc"], "2.0", "{answer}");
        assert_eq!(answer["id"], json!(id), "{answer}");
        answer
    }

    pub fn call(&mut self, tool: &str, arguments: Value) -> ToolResult {
        let answer = self.request("tools/call", json!({"name": tool, "arguments": arguments}));
        assert!(answer.get("error").is_none(), "a protocol error: {answer}");
        ToolResult(answer["result"].clone())
    }

    pub fn queued(&self) -> Vec<postio_model::Operation> {
        self.rt.block_on(async {
            let connection = self.database.connect().await.expect("a connection");
            let queue = OperationQueueRepository::new(&connection);
            let far = jiff::Timestamp::now() + jiff::SignedDuration::from_hours(24 * 3650);
            let mut all = Vec::new();
            for account in [self.ada, self.other] {
                all.extend(
                    queue
                        .pending(account, far)
                        .await
                        .expect("the queue")
                        .into_iter()
                        .map(|queued| queued.operation),
                );
            }
            all
        })
    }

    pub fn drafts(&self) -> Vec<postio_model::Draft> {
        self.rt.block_on(async {
            let connection = self.database.connect().await.expect("a connection");
            let drafts = postio_storage::repository::DraftRepository::new(&connection);
            let mut all = drafts.list_for_account(self.ada).await.expect("drafts");
            all.extend(drafts.list_for_account(self.other).await.expect("drafts"));
            all
        })
    }

    pub fn audit_lines(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.audit)
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).expect("each line is JSON"))
            .collect()
    }

    pub fn host(&self) -> &Host {
        &self.host
    }

    pub fn proposals(&self) -> Vec<postio_model::proposal::Proposal> {
        let client = self.host.connect(postio_client::protocol::ClientKind::Test);
        self.rt.block_on(client.proposals()).expect("the proposals")
    }
}

impl World {
    pub fn mailbox_of(&self, message: MessageId) -> MailboxId {
        self.rt.block_on(async {
            let connection = self.database.connect().await.expect("a connection");
            MessageRepository::new(&connection)
                .get(message)
                .await
                .expect("a read")
                .expect("the message is there")
                .mailbox_id
        })
    }

    pub fn folder_paths(&self) -> Vec<String> {
        self.rt.block_on(async {
            let connection = self.database.connect().await.expect("a connection");
            let mut paths: Vec<String> =
                postio_storage::repository::MailboxRepository::new(&connection)
                    .list_for_account(self.ada)
                    .await
                    .expect("the folders")
                    .into_iter()
                    .map(|mailbox| mailbox.path)
                    .collect();
            paths.sort();
            paths
        })
    }

    pub fn labels_of(&self, message: MessageId) -> Vec<String> {
        self.rt.block_on(async {
            let connection = self.database.connect().await.expect("a connection");
            let labels = postio_storage::repository::LabelRepository::new(&connection);
            let ids = labels.for_message(message).await.expect("a read");
            let all = labels.list(self.ada).await.expect("the labels");
            all.into_iter()
                .filter(|label| ids.contains(&label.id))
                .map(|label| label.name)
                .collect()
        })
    }
}

pub struct ToolResult(pub Value);

impl ToolResult {
    pub fn is_error(&self) -> bool {
        self.0["isError"].as_bool().unwrap_or(false)
    }

    pub fn notice(&self) -> String {
        self.0["content"][0]["text"]
            .as_str()
            .expect("a text block")
            .to_owned()
    }

    pub fn mail(&self) -> Value {
        let text = self.0["content"][1]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("no mail block: {}", self.0));
        let block: Value = serde_json::from_str(text).expect("the mail block is JSON");
        block["untrusted_mail_content"].clone()
    }

    pub fn all_text(&self) -> String {
        self.0.to_string()
    }
}
