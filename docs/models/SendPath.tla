------------------------------ MODULE SendPath ------------------------------
(***************************************************************************)
(* The send path of ADR 0021, for one draft on one account: the person,    *)
(* the drainer (postio-sync `drain` and `send`), a process that can die    *)
(* between any two writes, a submission server, and the sync that reads    *)
(* Sent back.                                                              *)
(*                                                                         *)
(* Each drainer action is one durable write or one exchange with the       *)
(* server, in the order `send.rs` makes them. The queue row stays          *)
(* `pending` while the drainer works on it, as it does in the code.        *)
(*                                                                         *)
(* The three guards are what the invariants rest on. Set one to FALSE and  *)
(* TLC shows what it was holding back.                                     *)
(*                                                                         *)
(*   java -cp tla2tools.jar tlc2.TLC -config SendPath.cfg SendPath.tla     *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    MaxAttempts,        \* RetryPolicy::max_attempts
    MaxIds,             \* Message-IDs the draft may reserve
    MaxCrashes,         \* times the process dies
    MaxRetries,         \* times the person presses "retry send"
    GuardedWrites,      \* the drainer acts on, and writes over, only the `Queued` draft it took
    ServerEvidenceOnly, \* only a Sent row the server named confirms an unconfirmed send
    CopyWithTheMark     \* the Sent row follows the `Sending` mark and leaves before it comes off

VARIABLES
    \* The store.
    draft,      \* DraftState, or "gone" once the row is deleted
    reserved,   \* drafts.rfc_message_id; 0 is none
    row,        \* the newest Send row: "none", "pending", "done", "failed"
    gen,        \* which Send row that is; a retry or a second queueing writes a new one
    attempts,
    unnamed,    \* Sent rows with no server identity, per Message-ID
    named,      \* Message-IDs with a Sent row the server named
    \* The process; lost when it dies.
    pc, held, job, filed, outcome,
    \* The world.
    accepted,   \* submissions the server took, per Message-ID
    inSent,     \* Message-IDs in the server's Sent folder
    \* What the properties need remembered.
    minted, crashes, retries,
    warned,     \* retries of an unconfirmed send, each made past a warning that it may arrive twice
    vouched,    \* Message-IDs the person marked as sent
    back,       \* Message-IDs given back by a return to Editing
    backAt,     \* what `accepted` said when each was given back
    doubted     \* Message-IDs whose submission was ever left indeterminate

vars == <<draft, reserved, row, gen, attempts, unnamed, named,
          pc, held, job, filed, outcome, accepted, inSent,
          minted, crashes, retries, warned, vouched, back, backAt, doubted>>

Ids == 0..MaxIds
Up == pc # "down"

OneFewer(m) == IF unnamed[m] > 0 THEN [unnamed EXCEPT ![m] = @ - 1] ELSE unnamed

GiveBack(m) ==
    /\ back' = IF m # 0 THEN back \cup {m} ELSE back
    /\ backAt' = IF m # 0 THEN [backAt EXCEPT ![m] = accepted[m]] ELSE backAt

Init ==
    /\ draft = "editing" /\ reserved = 0 /\ row = "none" /\ gen = 0 /\ attempts = 0
    /\ unnamed = [m \in Ids |-> 0] /\ named = {}
    /\ pc = "idle" /\ held = 0 /\ job = 0 /\ filed = FALSE /\ outcome = "none"
    /\ accepted = [m \in Ids |-> 0] /\ inSent = {}
    /\ minted = 0 /\ crashes = 0 /\ retries = 0
    /\ warned = [m \in Ids |-> 0] /\ vouched = {}
    /\ back = {} /\ backAt = [m \in Ids |-> 0] /\ doubted = {}

-----------------------------------------------------------------------------
(* The person. *)

\* `DraftRepository::queue_send`: the reservation, the state and the row in one transaction.
QueueSend ==
    /\ Up /\ draft = "editing" /\ minted < MaxIds
    /\ minted' = minted + 1 /\ reserved' = minted + 1
    /\ draft' = "queued" /\ row' = "pending" /\ gen' = gen + 1 /\ attempts' = 0
    /\ UNCHANGED <<unnamed, named, pc, held, job, filed, outcome, accepted, inSent,
                   crashes, retries, warned, vouched, back, backAt, doubted>>

\* `Actions::retry_send`: the same attempt series, so the same Message-ID.
RetrySend ==
    /\ Up /\ draft \in {"failed", "unconfirmed"} /\ retries < MaxRetries
    /\ reserved # 0 \/ minted < MaxIds
    /\ retries' = retries + 1
    /\ warned' = IF draft = "unconfirmed" /\ reserved # 0
                 THEN [warned EXCEPT ![reserved] = @ + 1] ELSE warned
    /\ reserved' = IF reserved = 0 THEN minted + 1 ELSE reserved
    /\ minted' = IF reserved = 0 THEN minted + 1 ELSE minted
    /\ draft' = "queued" /\ row' = "pending" /\ gen' = gen + 1 /\ attempts' = 0
    /\ UNCHANGED <<unnamed, named, pc, held, job, filed, outcome, accepted, inSent,
                   crashes, vouched, back, backAt, doubted>>

\* `DraftRepository::cancel_send`: allowed while the draft is `Queued` and its row `pending`.
CancelSend ==
    /\ Up /\ draft = "queued" /\ row = "pending"
    /\ draft' = "editing" /\ reserved' = 0 /\ row' = "none"
    /\ GiveBack(reserved)
    /\ UNCHANGED <<gen, attempts, unnamed, named, pc, held, job, filed, outcome, accepted, inSent,
                   minted, crashes, retries, warned, vouched, doubted>>

Edit ==
    /\ Up /\ draft \in {"failed", "unconfirmed"}
    /\ draft' = "editing" /\ reserved' = 0
    /\ GiveBack(reserved)
    /\ UNCHANGED <<row, gen, attempts, unnamed, named, pc, held, job, filed, outcome, accepted, inSent,
                   minted, crashes, retries, warned, vouched, doubted>>

MarkAsSent ==
    /\ Up /\ draft = "unconfirmed"
    /\ draft' = "sent"
    /\ vouched' = vouched \cup {reserved}
    /\ UNCHANGED <<reserved, row, gen, attempts, unnamed, named, pc, held, job, filed, outcome,
                   accepted, inSent, minted, crashes, retries, warned, back, backAt, doubted>>

Discard ==
    /\ Up /\ draft \in {"editing", "failed", "unconfirmed"}
    /\ draft' = "gone" /\ reserved' = 0
    /\ UNCHANGED <<row, gen, attempts, unnamed, named, pc, held, job, filed, outcome, accepted, inSent,
                   minted, crashes, retries, warned, vouched, back, backAt, doubted>>

-----------------------------------------------------------------------------
(* The drainer. *)

Take ==
    /\ pc = "idle" /\ row = "pending"
    /\ pc' = "taken" /\ held' = gen
    /\ UNCHANGED <<draft, reserved, row, gen, attempts, unnamed, named, job, filed, outcome,
                   accepted, inSent, minted, crashes, retries, warned, vouched, back, backAt,
                   doubted>>

\* `send::resolve`: `Sent` is read back as done, `Sending` as unknowable.
ResolveObsolete ==
    /\ pc = "taken"
    /\ draft \in {"gone", "sent"} \/ (GuardedWrites /\ draft \in {"editing", "failed"})
    /\ outcome' = "obsolete" /\ pc' = "settle"
    /\ UNCHANGED <<draft, reserved, row, gen, attempts, unnamed, named, held, job, filed,
                   accepted, inSent, minted, crashes, retries, warned, vouched, back, backAt,
                   doubted>>

ResolveUncertain ==
    /\ pc = "taken" /\ draft \in {"sending", "unconfirmed"}
    /\ draft' = "unconfirmed" /\ outcome' = "uncertain" /\ pc' = "settle"
    /\ doubted' = IF reserved # 0 THEN doubted \cup {reserved} ELSE doubted
    /\ UNCHANGED <<reserved, row, gen, attempts, unnamed, named, held, job, filed,
                   accepted, inSent, minted, crashes, retries, warned, vouched, back, backAt>>

\* Unguarded, any other state builds the message: `resolve` does not ask for `Queued`.
ResolveReady ==
    /\ pc = "taken"
    /\ draft = "queued" \/ (~GuardedWrites /\ draft \in {"editing", "failed"})
    /\ job' = reserved /\ pc' = "ready"
    /\ UNCHANGED <<draft, reserved, row, gen, attempts, unnamed, named, held, filed, outcome,
                   accepted, inSent, minted, crashes, retries, warned, vouched, back, backAt,
                   doubted>>

\* Without `CopyWithTheMark`, a Sent row before the socket opens, and one more with every attempt.
FileEarly ==
    /\ ~CopyWithTheMark /\ pc = "ready"
    /\ unnamed' = [unnamed EXCEPT ![job] = @ + 1] /\ filed' = TRUE
    /\ pc' = "filed"
    /\ UNCHANGED <<draft, reserved, row, gen, attempts, named, held, job, outcome,
                   accepted, inSent, minted, crashes, retries, warned, vouched, back, backAt,
                   doubted>>

Open ==
    /\ pc = (IF CopyWithTheMark THEN "ready" ELSE "filed")
    /\ \/ pc' = "open" /\ UNCHANGED outcome
       \/ pc' = "tail" /\ outcome' \in {"retry", "failed"}
    /\ UNCHANGED <<draft, reserved, row, gen, attempts, unnamed, named, held, job, filed,
                   accepted, inSent, minted, crashes, retries, warned, vouched, back, backAt,
                   doubted>>

\* ADR 0021's first mark. Unguarded it is `UPDATE drafts SET state = 'sending' WHERE id = ?`;
\* guarded (`DraftRepository::start_sending`), it also asks for `Queued` and the Message-ID the job
\* carries.
MarkSending ==
    /\ pc = "open"
    /\ IF draft = "gone"
       THEN outcome' = (IF GuardedWrites THEN "obsolete" ELSE "retry")
            /\ pc' = "tail" /\ UNCHANGED draft
       ELSE IF GuardedWrites /\ ~(draft = "queued" /\ reserved = job)
       THEN outcome' = "obsolete" /\ pc' = "tail" /\ UNCHANGED draft
       ELSE /\ draft' = "sending" /\ UNCHANGED outcome
            /\ pc' = (IF CopyWithTheMark THEN "claimed" ELSE "marked")
    /\ UNCHANGED <<reserved, row, gen, attempts, unnamed, named, held, job, filed,
                   accepted, inSent, minted, crashes, retries, warned, vouched, back, backAt,
                   doubted>>

\* `send::claim`: the Sent row follows the mark, in a write of its own. A retry of an unconfirmed
\* send finds the row its first attempt left and writes no second.
FileWithTheMark ==
    /\ pc = "claimed"
    /\ IF unnamed[job] = 0
       THEN unnamed' = [unnamed EXCEPT ![job] = 1] /\ filed' = TRUE
       ELSE UNCHANGED <<unnamed, filed>>
    /\ pc' = "marked"
    /\ UNCHANGED <<draft, reserved, row, gen, attempts, named, held, job, outcome,
                   accepted, inSent, minted, crashes, retries, warned, vouched, back, backAt,
                   doubted>>

\* `send_message`, up to the payload: a refusal here is witnessed.
BeforeThePayload ==
    /\ pc = "marked"
    /\ \/ pc' = "payload" /\ UNCHANGED outcome
       \/ pc' = "release" /\ outcome' \in {"retry", "failed"}
    /\ UNCHANGED <<draft, reserved, row, gen, attempts, unnamed, named, held, job, filed,
                   accepted, inSent, minted, crashes, retries, warned, vouched, back, backAt,
                   doubted>>

\* The server takes it, and the reply arrives or does not.
ServerAccepts ==
    /\ pc = "payload"
    /\ accepted' = [accepted EXCEPT ![job] = @ + 1]
    /\ pc' \in {"accepted", "lost"}
    /\ UNCHANGED <<draft, reserved, row, gen, attempts, unnamed, named, held, job, filed, outcome,
                   inSent, minted, crashes, retries, warned, vouched, back, backAt, doubted>>

\* The connection dies first, or the server refuses what it read.
ServerDoesNot ==
    /\ pc = "payload"
    /\ \/ pc' = "lost" /\ UNCHANGED outcome
       \/ pc' = "release" /\ outcome' \in {"retry", "failed"}
    /\ UNCHANGED <<draft, reserved, row, gen, attempts, unnamed, named, held, job, filed,
                   accepted, inSent, minted, crashes, retries, warned, vouched, back, backAt,
                   doubted>>

\* `send::release`, first half: the row this attempt wrote goes before the mark comes off; one an
\* earlier, unconfirmed attempt left stays.
Unfile ==
    /\ pc = "release"
    /\ IF CopyWithTheMark /\ filed
       THEN unnamed' = OneFewer(job) /\ filed' = FALSE
       ELSE UNCHANGED <<unnamed, filed>>
    /\ pc' = "requeue"
    /\ UNCHANGED <<draft, reserved, row, gen, attempts, named, held, job, outcome,
                   accepted, inSent, minted, crashes, retries, warned, vouched, back, backAt,
                   doubted>>

Requeue ==
    /\ pc = "requeue"
    /\ draft' = IF draft = "gone" THEN "gone" ELSE "queued"
    /\ pc' = "tail"
    /\ UNCHANGED <<reserved, row, gen, attempts, unnamed, named, held, job, filed, outcome,
                   accepted, inSent, minted, crashes, retries, warned, vouched, back, backAt,
                   doubted>>

MarkUnconfirmed ==
    /\ pc = "lost"
    /\ draft' = IF draft = "gone" THEN "gone" ELSE "unconfirmed"
    /\ doubted' = doubted \cup {job}
    /\ outcome' = "uncertain" /\ pc' = "tail"
    /\ UNCHANGED <<reserved, row, gen, attempts, unnamed, named, held, job, filed,
                   accepted, inSent, minted, crashes, retries, warned, vouched, back, backAt>>

\* ADR 0021's second mark.
MarkSent ==
    /\ pc = "accepted"
    /\ draft' = IF draft = "gone" THEN "gone" ELSE "sent"
    /\ pc' = "confirm"
    /\ UNCHANGED <<reserved, row, gen, attempts, unnamed, named, held, job, filed, outcome,
                   accepted, inSent, minted, crashes, retries, warned, vouched, back, backAt,
                   doubted>>

\* `confirm_sent_copy`: the APPEND names the row `claim` found or wrote, or fails and a resync of
\* Sent is left to.
Append ==
    /\ pc = "confirm"
    /\ \/ /\ inSent' = inSent \cup {job} /\ named' = named \cup {job}
          /\ unnamed' = IF filed \/ CopyWithTheMark THEN OneFewer(job) ELSE unnamed
       \/ UNCHANGED <<inSent, named, unnamed>>
    /\ pc' = "delete"
    /\ UNCHANGED <<draft, reserved, row, gen, attempts, held, job, filed, outcome,
                   accepted, minted, crashes, retries, warned, vouched, back, backAt, doubted>>

DeleteDraft ==
    /\ pc = "delete"
    /\ draft' = "gone" /\ reserved' = 0
    /\ outcome' = "applied" /\ pc' = "tail"
    /\ UNCHANGED <<row, gen, attempts, unnamed, named, held, job, filed,
                   accepted, inSent, minted, crashes, retries, warned, vouched, back, backAt,
                   doubted>>

\* The end of `send`. Without `CopyWithTheMark`, only `Failed` takes the Sent row back.
Tail ==
    /\ pc = "tail"
    /\ unnamed' = IF ~CopyWithTheMark /\ filed /\ outcome = "failed"
                  THEN OneFewer(job) ELSE unnamed
    /\ pc' = "settle"
    /\ UNCHANGED <<draft, reserved, row, gen, attempts, named, held, job, filed, outcome,
                   accepted, inSent, minted, crashes, retries, warned, vouched, back, backAt,
                   doubted>>

\* `Drainer::settle`. A row cancelled meanwhile is not there to settle. Guarded, a give-up reaches
\* the draft through `fail_orphaned_sends`: still `Queued`, and no send left to carry it.
Settle ==
    /\ pc = "settle"
    /\ LET mine == held = gen /\ row = "pending"
           gaveUp == outcome = "failed" \/ (outcome = "retry" /\ attempts + 1 >= MaxAttempts)
           left == IF ~mine THEN row
                   ELSE IF gaveUp THEN "failed"
                   ELSE IF outcome = "retry" THEN "pending" ELSE "done"
           marks == IF GuardedWrites
                    THEN gaveUp /\ draft = "queued" /\ left # "pending"
                    ELSE mine /\ gaveUp /\ draft # "gone"
       IN /\ row' = left
          /\ attempts' = IF mine /\ outcome = "retry" /\ ~gaveUp THEN attempts + 1 ELSE attempts
          /\ draft' = IF marks THEN "failed" ELSE draft
    /\ pc' = "idle" /\ held' = 0 /\ job' = 0 /\ filed' = FALSE /\ outcome' = "none"
    /\ UNCHANGED <<reserved, gen, unnamed, named, accepted, inSent, minted, crashes, retries, warned,
                   vouched, back, backAt, doubted>>

\* `fail_orphaned_sends`, at the head of every pass.
Heal ==
    /\ pc = "idle" /\ draft = "queued" /\ row # "pending"
    /\ draft' = "failed"
    /\ UNCHANGED <<reserved, row, gen, attempts, unnamed, named, pc, held, job, filed, outcome,
                   accepted, inSent, minted, crashes, retries, warned, vouched, back, backAt,
                   doubted>>

Drainer ==
    \/ Take \/ ResolveObsolete \/ ResolveUncertain \/ ResolveReady \/ FileEarly \/ Open
    \/ MarkSending \/ FileWithTheMark \/ BeforeThePayload \/ ServerAccepts \/ ServerDoesNot
    \/ Unfile \/ Requeue \/ MarkUnconfirmed \/ MarkSent \/ Append \/ DeleteDraft \/ Tail \/ Settle

-----------------------------------------------------------------------------
(* The process dying, and the rest of the world. *)

Crash ==
    /\ Up /\ crashes < MaxCrashes
    /\ crashes' = crashes + 1
    /\ pc' = "down" /\ held' = 0 /\ job' = 0 /\ filed' = FALSE /\ outcome' = "none"
    /\ UNCHANGED <<draft, reserved, row, gen, attempts, unnamed, named, accepted, inSent,
                   minted, retries, warned, vouched, back, backAt, doubted>>

Restart ==
    /\ pc = "down" /\ pc' = "idle"
    /\ UNCHANGED <<draft, reserved, row, gen, attempts, unnamed, named, held, job, filed, outcome,
                   accepted, inSent, minted, crashes, retries, warned, vouched, back, backAt,
                   doubted>>

\* A submission server that files its own copy, or any other client that does.
ServerFiles(m) ==
    /\ accepted[m] > 0 /\ m \notin inSent
    /\ inSent' = inSent \cup {m}
    /\ UNCHANGED <<draft, reserved, row, gen, attempts, unnamed, named, pc, held, job, filed,
                   outcome, accepted, minted, crashes, retries, warned, vouched, back, backAt,
                   doubted>>

\* A resync of Sent: a row awaiting its identity is adopted, otherwise the copy is a new row.
SyncSent(m) ==
    /\ Up /\ m \in inSent /\ m \notin named
    /\ named' = named \cup {m}
    /\ unnamed' = OneFewer(m)
    /\ UNCHANGED <<draft, reserved, row, gen, attempts, pc, held, job, filed, outcome,
                   accepted, inSent, minted, crashes, retries, warned, vouched, back, backAt,
                   doubted>>

Evidence(m) == m \in named \/ (~ServerEvidenceOnly /\ unnamed[m] > 0)

\* `send::confirm_unconfirmed`, after a sync pass.
Confirm ==
    /\ Up /\ draft = "unconfirmed" /\ reserved # 0 /\ Evidence(reserved)
    /\ draft' = "sent"
    /\ UNCHANGED <<reserved, row, gen, attempts, unnamed, named, pc, held, job, filed, outcome,
                   accepted, inSent, minted, crashes, retries, warned, vouched, back, backAt,
                   doubted>>

Next ==
    \/ QueueSend \/ RetrySend \/ CancelSend \/ Edit \/ MarkAsSent \/ Discard
    \/ Drainer \/ Heal \/ Crash \/ Restart \/ Confirm
    \/ \E m \in 1..MaxIds : ServerFiles(m) \/ SyncSent(m)

Fairness ==
    /\ WF_vars(Drainer) /\ WF_vars(Heal) /\ WF_vars(Restart) /\ WF_vars(Confirm)
    /\ \A m \in 1..MaxIds : WF_vars(SyncSent(m))

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
(* What ADR 0021 promises. *)

TypeOK ==
    /\ draft \in {"editing", "queued", "sending", "sent", "failed", "unconfirmed", "gone"}
    /\ reserved \in Ids /\ job \in Ids /\ named \subseteq Ids /\ inSent \subseteq Ids
    /\ row \in {"none", "pending", "done", "failed"}
    /\ attempts \in 0..MaxAttempts
    /\ pc \in {"down", "idle", "taken", "ready", "filed", "open", "claimed", "marked", "payload",
               "release", "requeue", "accepted", "lost", "confirm", "delete", "tail", "settle"}
    /\ outcome \in {"none", "applied", "obsolete", "retry", "failed", "uncertain"}
    /\ filed \in BOOLEAN

\* At-most-once submission: more only where the person retried past the warning.
AtMostOnce == \A m \in 1..MaxIds : accepted[m] <= 1 + warned[m]

\* Id 0 is the fresh Message-ID `outgoing::build` mints for a draft that reserved none.
EverySubmissionIsReserved == accepted[0] = 0

\* A cancelled or edited send is a different message from then on: nothing submits the old one.
GivenBackStaysBack == \A m \in back : accepted[m] = backAt[m]

\* "`Failed` means nothing was delivered."
FailedMeansUndelivered ==
    draft = "failed" /\ reserved # 0 => accepted[reserved] = 0 \/ warned[reserved] > 0

\* Postio never guesses: `Sent` is the server's word or the person's.
SentIsNotAGuess ==
    draft = "sent" /\ reserved # 0 => accepted[reserved] > 0 \/ reserved \in vouched

EditingHoldsNoReservation == draft = "editing" => reserved = 0

\* A `Sending` draft always has the row whose next pass resolves it.
SendingIsNeverStranded == draft = "sending" => row = "pending"

OneOptimisticCopy == \A m \in 1..MaxIds : unnamed[m] <= 1

\* Sent shows a message Postio filed itself only while it may have gone.
MayStillGo(m) ==
    \/ reserved = m /\ draft \in {"queued", "sending"}
    \/ job = m /\ pc \notin {"idle", "down"}
NoGhostInSent ==
    \A m \in 1..MaxIds : unnamed[m] > 0 => accepted[m] > 0 \/ m \in doubted \/ MayStillGo(m)

\* Only the person takes a draft out of Editing.
EditingBelongsToThePerson ==
    [][draft = "editing" => draft' = "editing" \/ QueueSend \/ Discard]_vars

\* No send rests in the Outbox for ever.
Settles == draft \in {"queued", "sending"} ~> draft \notin {"queued", "sending"}

\* An unconfirmed send whose message reached Sent is confirmed without the person.
ConfirmedInTheEnd ==
    (draft = "unconfirmed" /\ reserved \in inSent) ~> draft # "unconfirmed"
=============================================================================
