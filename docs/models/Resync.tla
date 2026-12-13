------------------------------ MODULE Resync ------------------------------
(***************************************************************************)
(* A sync pass against local changes the server has not acknowledged yet,  *)
(* for one message in one mailbox with two flags: the person (flag, move,  *)
(* purge), the drainer as an abstract actor, a second mail client, a       *)
(* sync pass (`resync::resync_mailbox`) that reads the server and writes   *)
(* the local row at any point between those steps, and a process that      *)
(* dies between a pass's read and its write.                               *)
(*                                                                         *)
(* One action per durable write or wire exchange. The promises:            *)
(*  - IntentIsVisible: a flag change the queue still holds survives a pass *)
(*    that ran before the server heard of it, and the other client's flag  *)
(*    arrives beside it (#317, `with_unacknowledged`).                     *)
(*  - PendingRemovalStaysGone: a message moved or deleted locally does not *)
(*    reappear while its operation is `pending` or `in_flight` (#368;      *)
(*    docs/gotchas/sync.md).                                               *)
(*  - Converges: with nothing given up on, the local row ends equal to the *)
(*    server (`flag_sweep`: "a missed change permanent"; the modseq is     *)
(*    recorded last so a failed pass is retried).                          *)
(*                                                                         *)
(* Guards the code implements are TRUE in the committed .cfg. Two were     *)
(* missing when this was written and are TRUE now: KeepPurged (a pass      *)
(* reset `deleted_locally` of a purged row, as `write_update` writes the   *)
(* whole row) and FreshFlagBase (`actions::set_flag` derived the flag set  *)
(* from a row read before its transaction, so a pass between the two was   *)
(* written over). Setting either FALSE shows the counterexample; the      *)
(* FreshFlagBase one needs MaxClient = 2, MaxOps = 1, MaxCrashes = 0, as   *)
(* only a STORE that changes nothing leaves the modseq alone to refetch.   *)
(*                                                                         *)
(* ConfirmsStore was missing too. The drainer STOREs, then writes `done`   *)
(* in a separate transaction. A pass between the two merged the still-open *)
(* operation over a change the other client made after the STORE, the     *)
(* pass recorded that modseq, and the row kept the flag. Now the drainer   *)
(* settles in the transaction that checks the row's modseq, and re-reads   *)
(* the message when a pass wrote it meanwhile (`Drainer::confirm_flags`).  *)
(* A re-read that fails leaves the row open to go again, which Crash       *)
(* already covers.                                                         *)
(*                                                                         *)
(* Not modelled: the destination mailbox of a move and its ghost after a   *)
(* give-up; the drainer's own life cycle (retry, backoff, undo withdrawing *)
(* a row, coalescing), only start, apply, finish, give up and restart; full*)
(* resyncs, UIDVALIDITY, QRESYNC, the flag sweep (it reads the same flags  *)
(* the incremental pass does); the short-of-EXISTS repair; arrivals;       *)
(* `flags_dirty` and `has_pending_operations` (nothing reads them); more   *)
(* than one message. Assumed: a person's write is one transaction; so is a *)
(* pass's upsert; a reliable change feed (a message is fetched iff its     *)
(* modseq is above the recorded one).                                      *)
(*                                                                         *)
(*   java -cp tla2tools.jar tlc2.TLC -config Resync.cfg Resync.tla         *)
(***************************************************************************)
EXTENDS Naturals, Sequences

CONSTANTS
    MaxOps,             \* queue rows the person may write
    MaxClient,          \* changes the second client makes
    MaxCrashes,         \* times the process dies
    MayGiveUp,          \* the drainer may give up on an open operation
    MergeQueued,        \* a pass lays the queue's open flag operations over the server's flags
    ShadowMoves,        \* a pass skips a message with an open move or delete out of the mailbox
    KeepPurged,         \* a pass leaves `deleted_locally` alone while a purge is open
    FreshFlagBase,      \* the person's flag write starts from the stored flags, not an earlier read
    ObserveLast,        \* HIGHESTMODSEQ is recorded after the pass has written
    ReconcileVanished,  \* the pass deletes the row of a message the server no longer lists
    ConfirmsStore       \* a flag change settles only if no pass wrote the row since, else is re-read

Flags == {"a", "b"}

VARIABLES
    \* The server.
    sHere, sFlags, sMod,
    \* The store: the row in this mailbox, and the queue.
    rowIn,      \* a row with this mailbox's coordinates; FALSE once moved away or deleted
    rowHidden,  \* deleted_locally
    rowFlags,
    rowMod,     \* the row's `mod_seq`: what the last pass that wrote it had fetched
    q,          \* queue rows, oldest first: [k, f, st, seen, fAt, fFlags, fGone]
    since,      \* the recorded HIGHESTMODSEQ
    \* The pass; lost when the process dies.
    pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags, snapAt,
    \* The person's read of the flags before a write.
    pRead,
    \* Counters.
    client, crashes

vars == <<sHere, sFlags, sMod, rowIn, rowHidden, rowFlags, rowMod, q, since,
          pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags, snapAt, pRead, client, crashes>>

\* One change per operation, per replay after a restart, and per client act, above the start.
Mods == 0..(1 + MaxClient + MaxOps * (1 + MaxCrashes))
NoRead == {"none"}

Open(op) == op.st \in {"pending", "inflight", "applied"}
OpenOps(k) == \E i \in 1..Len(q) : q[i].k = k /\ Open(q[i])
Settled(op) == op.st \in {"done", "failed"}

RECURSIVE MergeIn(_, _, _)
\* `with_unacknowledged`: the server's flags, then each open operation in the order it was queued.
MergeIn(F, s, i) ==
    IF i > Len(s) THEN F
    ELSE MergeIn(IF ~Open(s[i]) THEN F
                 ELSE IF s[i].k = "set" THEN F \cup {s[i].f}
                 ELSE IF s[i].k = "clear" THEN F \ {s[i].f}
                 ELSE F, s, i + 1)
MergeFrom(F, i) == MergeIn(F, q, i)

NewOp(k, f) == [k |-> k, f |-> f, st |-> "pending", seen |-> 0, fAt |-> 0, fFlags |-> {}, fGone |-> FALSE]

Init ==
    /\ sHere = TRUE /\ sFlags = {} /\ sMod = 1
    /\ rowIn = TRUE /\ rowHidden = FALSE /\ rowFlags = {} /\ rowMod = 1 /\ q = <<>> /\ since = 1
    /\ pc = "idle" /\ snapMod = 0 /\ snapExists = FALSE /\ snapKnown = FALSE
    /\ snapFetched = FALSE /\ snapFlags = {} /\ snapAt = 0
    /\ pRead = NoRead /\ client = 0 /\ crashes = 0

-----------------------------------------------------------------------------
(* The person. *)

\* `actions::set_flag`'s caller reads the rows; the transaction comes later.
PersonRead ==
    /\ rowIn /\ ~rowHidden /\ pRead = NoRead /\ Len(q) < MaxOps
    /\ pRead' = rowFlags
    /\ UNCHANGED <<sHere, sFlags, sMod, rowIn, rowHidden, rowFlags, q, since,
                   pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags, client, crashes, rowMod, snapAt>>

\* `actions::set_flag`: the flags written and the queue row in one transaction. A row a pass
\* deleted since the read makes the write fail, and nothing is queued.
PersonWrite(f, want) ==
    /\ pRead # NoRead /\ (f \in pRead) # want
    /\ IF rowIn /\ ~rowHidden /\ Len(q) < MaxOps
       THEN LET base == IF FreshFlagBase THEN rowFlags ELSE pRead
            IN /\ rowFlags' = IF want THEN base \cup {f} ELSE base \ {f}
               /\ q' = Append(q, NewOp(IF want THEN "set" ELSE "clear", f))
       ELSE UNCHANGED <<rowFlags, q>>
    /\ pRead' = NoRead
    /\ UNCHANGED <<sHere, sFlags, sMod, rowIn, rowHidden, since,
                   pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags, client, crashes, rowMod, snapAt>>

\* `actions::relocate`: the queue row snapshots the identity, then the row leaves this mailbox.
PersonMove ==
    /\ rowIn /\ ~rowHidden /\ Len(q) < MaxOps
    /\ rowIn' = FALSE /\ rowMod' = 0
    /\ q' = Append(q, NewOp("move", "a"))
    /\ UNCHANGED <<sHere, sFlags, sMod, rowHidden, rowFlags, since,
                   pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags, pRead, client, crashes, snapAt>>

\* `actions::purge`: the row stays, hidden, with its server coordinates.
PersonPurge ==
    /\ rowIn /\ ~rowHidden /\ Len(q) < MaxOps
    /\ rowHidden' = TRUE
    /\ q' = Append(q, NewOp("purge", "a"))
    /\ UNCHANGED <<sHere, sFlags, sMod, rowIn, rowFlags, since,
                   pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags, pRead, client, crashes, rowMod, snapAt>>

-----------------------------------------------------------------------------
(* The drainer, abstract: the server effect and the queue states, nothing else. *)

\* `resolve` reads the row, its `mod_seq` included, then `mark_in_flight`.
DrainStart(i) ==
    /\ q[i].st = "pending" /\ \A j \in 1..(i - 1) : Settled(q[j])
    /\ q' = [q EXCEPT ![i].st = "inflight", ![i].seen = rowMod]
    /\ UNCHANGED <<sHere, sFlags, sMod, rowIn, rowHidden, rowFlags, since,
                   pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags, pRead, client, crashes, rowMod, snapAt>>

\* The wire exchange: a `STORE` that updates nothing on a message already gone is the "vanished"
\* answer, and the operation settles without effect.
DrainApply(i) ==
    /\ q[i].st = "inflight"
    /\ q' = [q EXCEPT ![i].st = "applied"]
    /\ LET op == q[i]
           newFlags == IF op.k = "set" THEN sFlags \cup {op.f}
                       ELSE IF op.k = "clear" THEN sFlags \ {op.f}
                       ELSE sFlags
           gone == op.k \in {"move", "purge"}
           changed == sHere /\ (gone \/ newFlags # sFlags)
       IN /\ sFlags' = IF sHere /\ ~gone THEN newFlags ELSE sFlags
          /\ sHere' = IF sHere /\ gone THEN FALSE ELSE sHere
          /\ sMod' = IF changed THEN sMod + 1 ELSE sMod
    /\ UNCHANGED <<rowIn, rowHidden, rowFlags, since,
                   pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags, pRead, client, crashes, rowMod, snapAt>>

Confirmed(i) == ConfirmsStore /\ q[i].k \in {"set", "clear"}
ReadAt(i) == IF q[i].fAt > 0 THEN q[i].fAt ELSE q[i].seen

\* `settle_unless_rewritten`: `done` in the transaction that reads the row's `mod_seq`, refused
\* when a pass stored a later one; with flags re-read, they are written as a pass would now. As
\* built before ConfirmsStore, a bare `mark_done`.
DrainDone(i) ==
    /\ q[i].st = "applied"
    /\ IF Confirmed(i) /\ ~q[i].fGone
       THEN /\ rowMod <= ReadAt(i)
            /\ LET settled == [q EXCEPT ![i].st = "done"]
               IN /\ q' = settled
                  /\ rowFlags' = IF q[i].fAt > 0 /\ rowIn THEN MergeIn(q[i].fFlags, settled, 1)
                                 ELSE rowFlags
       ELSE /\ q' = [q EXCEPT ![i].st = "done"]
            /\ UNCHANGED rowFlags
    /\ UNCHANGED <<sHere, sFlags, sMod, rowIn, rowHidden, since,
                   pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags, pRead, client, crashes, rowMod, snapAt>>

\* `confirm_flags` re-reads the message (`fetch_headers`) when a pass wrote the row since.
DrainReread(i) ==
    /\ q[i].st = "applied" /\ Confirmed(i) /\ ~q[i].fGone /\ rowMod > ReadAt(i)
    /\ q' = [q EXCEPT ![i].fAt = IF sHere THEN sMod ELSE 0, ![i].fFlags = sFlags,
                       ![i].fGone = ~sHere]
    /\ UNCHANGED <<sHere, sFlags, sMod, rowIn, rowHidden, rowFlags, since,
                   pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags, pRead, client, crashes, rowMod, snapAt>>

\* `mark_failed`: given up before the server heard.
DrainGiveUp(i) ==
    /\ MayGiveUp /\ q[i].st \in {"pending", "inflight"}
    /\ q' = [q EXCEPT ![i].st = "failed"]
    /\ UNCHANGED <<sHere, sFlags, sMod, rowIn, rowHidden, rowFlags, since,
                   pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags, pRead, client, crashes, rowMod, snapAt>>

-----------------------------------------------------------------------------
(* A second mail client. *)

ClientFlip(f) ==
    /\ sHere /\ client < MaxClient
    /\ sFlags' = IF f \in sFlags THEN sFlags \ {f} ELSE sFlags \cup {f}
    /\ sMod' = sMod + 1 /\ client' = client + 1
    /\ UNCHANGED <<sHere, rowIn, rowHidden, rowFlags, q, since,
                   pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags, pRead, crashes, rowMod, snapAt>>

ClientExpunge ==
    /\ sHere /\ client < MaxClient
    /\ sHere' = FALSE /\ sMod' = sMod + 1 /\ client' = client + 1
    /\ UNCHANGED <<sFlags, rowIn, rowHidden, rowFlags, q, since,
                   pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags, pRead, crashes, rowMod, snapAt>>

-----------------------------------------------------------------------------
(* A sync pass. *)

\* `select`: the server's HIGHESTMODSEQ and EXISTS as of now.
Select ==
    /\ pc = "idle"
    /\ pc' = "selected" /\ snapMod' = sMod /\ snapExists' = sHere
    /\ UNCHANGED <<sHere, sFlags, sMod, rowIn, rowHidden, rowFlags, q, since,
                   snapKnown, snapFetched, snapFlags, pRead, client, crashes, rowMod, snapAt>>

\* `incremental`: the known uids, then `UID FETCH ... CHANGEDSINCE since`, later than the select.
\* Recorded early, the modseq outlives a pass that dies before it writes.
Fetch ==
    /\ pc = "selected"
    /\ pc' = "fetched" /\ snapKnown' = rowIn
    /\ snapFetched' = (sHere /\ sMod > since) /\ snapFlags' = sFlags /\ snapAt' = sMod
    /\ since' = IF ObserveLast THEN since ELSE snapMod
    /\ UNCHANGED <<sHere, sFlags, sMod, rowIn, rowHidden, rowFlags, rowMod, q, snapMod, snapExists,
                   pRead, client, crashes>>

\* `MessageRepository::upsert_batch`, one transaction that reads the queue as it is now.
Write ==
    /\ pc = "fetched"
    /\ pc' = "written"
    /\ IF ~snapFetched \/ (ShadowMoves /\ OpenOps("move"))
       THEN UNCHANGED <<rowIn, rowHidden, rowFlags, rowMod>>
       ELSE IF rowIn
            THEN /\ rowFlags' = IF MergeQueued THEN MergeFrom(snapFlags, 1) ELSE snapFlags
                 /\ rowHidden' = IF KeepPurged /\ OpenOps("purge") THEN rowHidden ELSE FALSE
                 /\ rowMod' = snapAt
                 /\ UNCHANGED rowIn
            ELSE /\ rowIn' = TRUE /\ rowHidden' = FALSE /\ rowFlags' = snapFlags /\ rowMod' = snapAt
    /\ UNCHANGED <<sHere, sFlags, sMod, q, since, snapMod, snapExists, snapKnown, snapFetched,
                   snapFlags, pRead, client, crashes, snapAt>>

\* `reconcile_vanished`: the count says one is gone, `UID SEARCH` names it, the row is deleted.
Reconcile ==
    /\ pc = "written"
    /\ pc' = "reconciled"
    /\ IF ReconcileVanished /\ snapKnown /\ ~snapExists /\ ~sHere /\ rowIn
       THEN rowIn' = FALSE /\ rowHidden' = FALSE
       ELSE UNCHANGED <<rowIn, rowHidden>>
    /\ UNCHANGED <<sHere, sFlags, sMod, rowFlags, q, since, snapMod, snapExists, snapKnown,
                   snapFetched, snapFlags, pRead, client, crashes, rowMod, snapAt>>

\* `SyncStateRepository::observe`, last.
Observe ==
    /\ pc = "reconciled"
    /\ pc' = "idle"
    /\ since' = IF snapMod > since THEN snapMod ELSE since
    /\ UNCHANGED <<sHere, sFlags, sMod, rowIn, rowHidden, rowFlags, q, snapMod, snapExists,
                   snapKnown, snapFetched, snapFlags, pRead, client, crashes, rowMod, snapAt>>

-----------------------------------------------------------------------------
\* The process dies: the pass, the person's read and a re-read are lost, and the queue's
\* `in_flight` rows are sent again on start. A re-read that fails ends the same way.
Crash ==
    /\ crashes < MaxCrashes
    /\ crashes' = crashes + 1
    /\ pc' = "idle" /\ pRead' = NoRead
    /\ q' = [i \in 1..Len(q) |-> IF q[i].st \in {"inflight", "applied"}
                                 THEN [q[i] EXCEPT !.st = "pending", !.fAt = 0, !.fGone = FALSE]
                                 ELSE q[i]]
    /\ UNCHANGED <<sHere, sFlags, sMod, rowIn, rowHidden, rowFlags, since,
                   snapMod, snapExists, snapKnown, snapFetched, snapFlags, client, rowMod, snapAt>>

Drain == \E i \in 1..Len(q) : DrainStart(i) \/ DrainApply(i) \/ DrainDone(i) \/ DrainReread(i)
Pass == Select \/ Fetch \/ Write \/ Reconcile \/ Observe

Next ==
    \/ PersonRead \/ (\E f \in Flags, w \in BOOLEAN : PersonWrite(f, w))
    \/ PersonMove \/ PersonPurge
    \/ Drain \/ (\E i \in 1..Len(q) : DrainGiveUp(i))
    \/ (\E f \in Flags : ClientFlip(f)) \/ ClientExpunge
    \/ Pass
    \/ Crash

Spec == Init /\ [][Next]_vars /\ WF_vars(Pass) /\ WF_vars(Drain)

-----------------------------------------------------------------------------
NoneGivenUp == \A i \in 1..Len(q) : q[i].st # "failed"

TypeOK ==
    /\ sHere \in BOOLEAN /\ sFlags \subseteq Flags /\ sMod \in Mods /\ since \in Mods
    /\ rowMod \in Mods /\ snapAt \in Mods
    /\ rowIn \in BOOLEAN /\ rowHidden \in BOOLEAN /\ rowFlags \subseteq Flags
    /\ Len(q) <= MaxOps
    /\ \A i \in 1..Len(q) : q[i].st \in {"pending", "inflight", "applied", "done", "failed"}
    /\ pRead \in (SUBSET Flags) \cup {NoRead}

\* The last open flag operation on `f` says what the row shows. Once one is given up on, the row
\* is ahead of the server by design and nothing says which operation it still follows.
IntentIsVisible ==
    NoneGivenUp => \A f \in Flags :
        LET open == {i \in 1..Len(q) : Open(q[i]) /\ q[i].k \in {"set", "clear"} /\ q[i].f = f}
        IN (open # {} /\ rowIn)
           => LET last == CHOOSE i \in open : \A j \in open : j <= i
              IN (f \in rowFlags) = (q[last].k = "set")

PendingRemovalStaysGone ==
    /\ OpenOps("move") => ~rowIn
    /\ OpenOps("purge") => (rowHidden \/ ~rowIn)

\* What `resync` is for. A given-up operation leaves the row ahead of the server by design
\* (`has_unsettled_in`: only the person clears it), so it is out of scope.
Agree ==
    IF sHere THEN rowIn /\ ~rowHidden /\ rowFlags = sFlags
    ELSE ~rowIn

Converges == <>[](~NoneGivenUp \/ Agree)
=============================================================================
