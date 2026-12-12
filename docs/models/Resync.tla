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
(* One gap remains, outside the files this model could change: the drainer *)
(* STOREs, then writes `done` in a separate transaction. A pass between    *)
(* the two merges the still-open operation over a change the other client  *)
(* made after the STORE, the pass records that modseq, and the row keeps   *)
(* the flag. `raced` marks the runs where that happened and Converges      *)
(* excludes them; drop `raced` from Converges and TLC fails as built.      *)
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
    ReconcileVanished   \* the pass deletes the row of a message the server no longer lists

Flags == {"a", "b"}

VARIABLES
    \* The server.
    sHere, sFlags, sMod,
    \* The store: the row in this mailbox, and the queue.
    rowIn,      \* a row with this mailbox's coordinates; FALSE once moved away or deleted
    rowHidden,  \* deleted_locally
    rowFlags,
    q,          \* queue rows, oldest first: [k, f, st]
    since,      \* the recorded HIGHESTMODSEQ
    \* The pass; lost when the process dies.
    pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags,
    \* The person's read of the flags before a write.
    pRead,
    \* Counters.
    client, crashes,
    raced       \* history: a pass saw a client's change land after an operation of ours the server had applied

vars == <<sHere, sFlags, sMod, rowIn, rowHidden, rowFlags, q, since,
          pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags, pRead, client, crashes, raced>>

\* One change per operation, per replay after a restart, and per client act, above the start.
Mods == 0..(1 + MaxClient + MaxOps * (1 + MaxCrashes))
NoRead == {"none"}

Open(op) == op.st \in {"pending", "inflight", "applied"}
OpenOps(k) == \E i \in 1..Len(q) : q[i].k = k /\ Open(q[i])
Settled(op) == op.st \in {"done", "failed"}

RECURSIVE MergeFrom(_, _)
\* `with_unacknowledged`: the server's flags, then each open operation in the order it was queued.
MergeFrom(F, i) ==
    IF i > Len(q) THEN F
    ELSE MergeFrom(IF ~Open(q[i]) THEN F
                   ELSE IF q[i].k = "set" THEN F \cup {q[i].f}
                   ELSE IF q[i].k = "clear" THEN F \ {q[i].f}
                   ELSE F, i + 1)

Init ==
    /\ sHere = TRUE /\ sFlags = {} /\ sMod = 1
    /\ rowIn = TRUE /\ rowHidden = FALSE /\ rowFlags = {} /\ q = <<>> /\ since = 1
    /\ pc = "idle" /\ snapMod = 0 /\ snapExists = FALSE /\ snapKnown = FALSE
    /\ snapFetched = FALSE /\ snapFlags = {}
    /\ pRead = NoRead /\ client = 0 /\ crashes = 0 /\ raced = FALSE

-----------------------------------------------------------------------------
(* The person. *)

\* `actions::set_flag`'s caller reads the rows; the transaction comes later.
PersonRead ==
    /\ rowIn /\ ~rowHidden /\ pRead = NoRead /\ Len(q) < MaxOps
    /\ pRead' = rowFlags
    /\ UNCHANGED <<sHere, sFlags, sMod, rowIn, rowHidden, rowFlags, q, since,
                   pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags, client, crashes, raced>>

\* `actions::set_flag`: the flags written and the queue row in one transaction. A row a pass
\* deleted since the read makes the write fail, and nothing is queued.
PersonWrite(f, want) ==
    /\ pRead # NoRead /\ (f \in pRead) # want
    /\ IF rowIn /\ ~rowHidden /\ Len(q) < MaxOps
       THEN LET base == IF FreshFlagBase THEN rowFlags ELSE pRead
            IN /\ rowFlags' = IF want THEN base \cup {f} ELSE base \ {f}
               /\ q' = Append(q, [k |-> IF want THEN "set" ELSE "clear", f |-> f, st |-> "pending"])
       ELSE UNCHANGED <<rowFlags, q>>
    /\ pRead' = NoRead
    /\ UNCHANGED <<sHere, sFlags, sMod, rowIn, rowHidden, since,
                   pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags, client, crashes, raced>>

\* `actions::relocate`: the queue row snapshots the identity, then the row leaves this mailbox.
PersonMove ==
    /\ rowIn /\ ~rowHidden /\ Len(q) < MaxOps
    /\ rowIn' = FALSE
    /\ q' = Append(q, [k |-> "move", f |-> "a", st |-> "pending"])
    /\ UNCHANGED <<sHere, sFlags, sMod, rowHidden, rowFlags, since,
                   pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags, pRead, client, crashes, raced>>

\* `actions::purge`: the row stays, hidden, with its server coordinates.
PersonPurge ==
    /\ rowIn /\ ~rowHidden /\ Len(q) < MaxOps
    /\ rowHidden' = TRUE
    /\ q' = Append(q, [k |-> "purge", f |-> "a", st |-> "pending"])
    /\ UNCHANGED <<sHere, sFlags, sMod, rowIn, rowFlags, since,
                   pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags, pRead, client, crashes, raced>>

-----------------------------------------------------------------------------
(* The drainer, abstract: the server effect and the queue states, nothing else. *)

DrainStart(i) ==
    /\ q[i].st = "pending" /\ \A j \in 1..(i - 1) : Settled(q[j])
    /\ q' = [q EXCEPT ![i].st = "inflight"]
    /\ UNCHANGED <<sHere, sFlags, sMod, rowIn, rowHidden, rowFlags, since,
                   pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags, pRead, client, crashes, raced>>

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
                   pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags, pRead, client, crashes, raced>>

\* `mark_done`: a separate write after the exchange.
DrainDone(i) ==
    /\ q[i].st = "applied"
    /\ q' = [q EXCEPT ![i].st = "done"]
    /\ UNCHANGED <<sHere, sFlags, sMod, rowIn, rowHidden, rowFlags, since,
                   pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags, pRead, client, crashes, raced>>

\* `mark_failed`: given up before the server heard.
DrainGiveUp(i) ==
    /\ MayGiveUp /\ q[i].st \in {"pending", "inflight"}
    /\ q' = [q EXCEPT ![i].st = "failed"]
    /\ UNCHANGED <<sHere, sFlags, sMod, rowIn, rowHidden, rowFlags, since,
                   pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags, pRead, client, crashes, raced>>

-----------------------------------------------------------------------------
(* A second mail client. *)

ClientFlip(f) ==
    /\ sHere /\ client < MaxClient
    /\ sFlags' = IF f \in sFlags THEN sFlags \ {f} ELSE sFlags \cup {f}
    /\ sMod' = sMod + 1 /\ client' = client + 1
    /\ UNCHANGED <<sHere, rowIn, rowHidden, rowFlags, q, since,
                   pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags, pRead, crashes, raced>>

ClientExpunge ==
    /\ sHere /\ client < MaxClient
    /\ sHere' = FALSE /\ sMod' = sMod + 1 /\ client' = client + 1
    /\ UNCHANGED <<sFlags, rowIn, rowHidden, rowFlags, q, since,
                   pc, snapMod, snapExists, snapKnown, snapFetched, snapFlags, pRead, crashes, raced>>

-----------------------------------------------------------------------------
(* A sync pass. *)

\* `select`: the server's HIGHESTMODSEQ and EXISTS as of now.
Select ==
    /\ pc = "idle"
    /\ pc' = "selected" /\ snapMod' = sMod /\ snapExists' = sHere
    /\ UNCHANGED <<sHere, sFlags, sMod, rowIn, rowHidden, rowFlags, q, since,
                   snapKnown, snapFetched, snapFlags, pRead, client, crashes, raced>>

\* `incremental`: the known uids, then `UID FETCH ... CHANGEDSINCE since`, later than the select.
\* Recorded early, the modseq outlives a pass that dies before it writes.
Fetch ==
    /\ pc = "selected"
    /\ pc' = "fetched" /\ snapKnown' = rowIn
    /\ snapFetched' = (sHere /\ sMod > since) /\ snapFlags' = sFlags
    /\ since' = IF ObserveLast THEN since ELSE snapMod
    /\ raced' = (raced \/ (sHere /\ sMod > since /\ \E i \in 1..Len(q) :
                             q[i].st = "applied" /\ q[i].k \in {"set", "clear"}
                             /\ (q[i].f \in sFlags) # (q[i].k = "set")))
    /\ UNCHANGED <<sHere, sFlags, sMod, rowIn, rowHidden, rowFlags, q, snapMod, snapExists,
                   pRead, client, crashes>>

\* `MessageRepository::upsert_batch`, one transaction that reads the queue as it is now.
Write ==
    /\ pc = "fetched"
    /\ pc' = "written"
    /\ IF ~snapFetched \/ (ShadowMoves /\ OpenOps("move"))
       THEN UNCHANGED <<rowIn, rowHidden, rowFlags>>
       ELSE IF rowIn
            THEN /\ rowFlags' = IF MergeQueued THEN MergeFrom(snapFlags, 1) ELSE snapFlags
                 /\ rowHidden' = IF KeepPurged /\ OpenOps("purge") THEN rowHidden ELSE FALSE
                 /\ UNCHANGED rowIn
            ELSE /\ rowIn' = TRUE /\ rowHidden' = FALSE /\ rowFlags' = snapFlags
    /\ UNCHANGED <<sHere, sFlags, sMod, q, since, snapMod, snapExists, snapKnown, snapFetched,
                   snapFlags, pRead, client, crashes, raced>>

\* `reconcile_vanished`: the count says one is gone, `UID SEARCH` names it, the row is deleted.
Reconcile ==
    /\ pc = "written"
    /\ pc' = "reconciled"
    /\ IF ReconcileVanished /\ snapKnown /\ ~snapExists /\ ~sHere /\ rowIn
       THEN rowIn' = FALSE /\ rowHidden' = FALSE
       ELSE UNCHANGED <<rowIn, rowHidden>>
    /\ UNCHANGED <<sHere, sFlags, sMod, rowFlags, q, since, snapMod, snapExists, snapKnown,
                   snapFetched, snapFlags, pRead, client, crashes, raced>>

\* `SyncStateRepository::observe`, last.
Observe ==
    /\ pc = "reconciled"
    /\ pc' = "idle"
    /\ since' = IF snapMod > since THEN snapMod ELSE since
    /\ UNCHANGED <<sHere, sFlags, sMod, rowIn, rowHidden, rowFlags, q, snapMod, snapExists,
                   snapKnown, snapFetched, snapFlags, pRead, client, crashes, raced>>

-----------------------------------------------------------------------------
\* The process dies: the pass and the person's read are lost, and the queue's `in_flight` rows
\* return to `pending` on start.
Crash ==
    /\ crashes < MaxCrashes
    /\ crashes' = crashes + 1
    /\ pc' = "idle" /\ pRead' = NoRead
    /\ q' = [i \in 1..Len(q) |-> IF q[i].st \in {"inflight", "applied"}
                                 THEN [q[i] EXCEPT !.st = "pending"] ELSE q[i]]
    /\ UNCHANGED <<sHere, sFlags, sMod, rowIn, rowHidden, rowFlags, since,
                   snapMod, snapExists, snapKnown, snapFetched, snapFlags, client, raced>>

Drain == \E i \in 1..Len(q) : DrainStart(i) \/ DrainApply(i) \/ DrainDone(i)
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
    /\ raced \in BOOLEAN /\ rowIn \in BOOLEAN /\ rowHidden \in BOOLEAN /\ rowFlags \subseteq Flags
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

Converges == <>[](~NoneGivenUp \/ raced \/ Agree)
=============================================================================
