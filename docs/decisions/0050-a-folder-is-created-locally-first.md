# ADR 0050 — A folder is created, renamed and deleted locally first

- **Status:** Accepted (2026-11-28); amended 2026-11-30 (rename, delete when empty, #2275).
- **Decision:** A folder change writes the row first and queues an operation the drainer takes to the server: `CreateMailbox`, `RenameMailbox`, `DeleteMailbox`. Nothing here can lose mail.

## Rules
- `Command::CreateFolder` is the one way in, for a person and for an agent (`create_folder`, ADR 0010). It writes and enqueues in one transaction, then emits `MailboxesChanged`.
- The role is always `Regular`, set explicitly: "Projects/Sent" is never guessed into a role; mapping one is ADR 0035's.
- The path is built with the parent's delimiter, else the inbox's, else `/`. A name that already exists, ignoring case, or a role's name is refused.
- Discovery never retires a pending row: a folder made offline must survive a reconnect that does not list it yet.
- An operation whose destination is pending waits (`Resolved::Later`) instead of failing.
- Success clears the mark and emits `MailboxesChanged`; a refusal is said as "Folder not created".
- Undo while pending and empty deletes the row and its queued operation; after the sync, it deletes the folder as below.
- `RenameFolder` renames the row and its children's paths under the same id, marked `pending_rename`; discovery matches the old path until it lands. Name rules are create's; role folders and anything under Trash or Junk are refused. Undo renames back. A refusal restores the name: "Folder not renamed".
- `DeleteFolder` takes only an empty folder (no messages, no subfolders, nothing queued into it), else "Folder isn't empty". The row is hidden, not dropped, until the server agrees. The drainer asks the server's count first, because IMAP `DELETE` takes the mail with it; if not 0, the row comes back: "Folder not deleted: it has mail on the server". Undo re-creates it under the same id.
- Agents create folders but neither rename nor delete them.

## Why
- Local-first is the constitution's rule for every write; a folder change that waited on the network would be the one exception.
- A pending mark instead of `selectable = false`: that flag already means "the server stopped listing it", and conflating the two hides real loss.
- Deleting only folders the server says are empty keeps every change reversible.
