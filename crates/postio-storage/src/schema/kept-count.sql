ALTER TABLE threads ADD COLUMN kept_count INTEGER NOT NULL DEFAULT 0;

UPDATE threads
   SET kept_count = (SELECT count(*) FROM messages
                      WHERE messages.thread_id = threads.id
                        AND messages.deleted_locally = 0
                        AND (messages.snoozed_until IS NULL
                             OR messages.snoozed_until <= (strftime('%s','now') * 1000))
                        AND messages.mailbox_id NOT IN
                            (SELECT id FROM mailboxes WHERE role IN ('trash', 'junk')));
