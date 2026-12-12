------------------------- MODULE CrossAccountMove -------------------------
(***************************************************************************)
(* The cross-account move saga of ADR 0005 Q9 and ADR 0026, for one        *)
(* message moving from account A to account B: the saga row and its phase, *)
(* the two accounts' drainers (postio-sync `cross_account::copy` on the    *)
(* target's, `cross_account::remove` on the source's), the person pressing *)
(* undo (`Actions::cancel_cross_account_moves`), the inverse saga undo     *)
(* starts, and a process that can die between any two writes.              *)
(*                                                                         *)
(* Saga 1 moves A to B. Saga 2 is its inverse, the same machine with       *)
(* source and target swapped; undo creates it. Each drainer action is one  *)
(* durable write or one wire exchange, in the order the code makes them.   *)
(* A drainer runs one operation at a time, reading the saga row when it    *)
(* takes it, so a write it makes later can be stale: undo may have run.    *)
(*                                                                         *)
(* Guards are what the properties rest on; set one FALSE and TLC shows    *)
(* what it was holding back. Two were missing from the code and are        *)
(* fixed with this model, each with a test in the crates:                  *)
(*   ConfirmIsAtomic        `CrossAccountMoveRepository::confirm` wrote    *)
(*                          the phase, the saga's identity and the row's   *)
(*                          in three statements; a death between them     *)
(*                          left `confirmed` with no coordinate, and the   *)
(*                          inverse removal then settled without removing. *)
(*   ClearsDeletedOnMatch   the Message-ID search matches a copy flagged   *)
(*                          \Deleted and not expunged, so undo after a    *)
(*                          half-finished removal confirmed the source's   *)
(*                          doomed copy and removed the target's.          *)
(*                                                                         *)
(* UndoInCopyingWithdrawsEverything fails as built and is not in the .cfg: *)
(* undo in `copying` assumes nothing has left the machine, but an append   *)
(* may have landed with its reply lost (a retry is queued) or be in        *)
(* flight, and undo withdraws the retry and aborts the saga, leaving a     *)
(* copy on the target nobody removes. No local fix: the saga row cannot    *)
(* say an append may have landed.                                          *)
(*                                                                         *)
(* Not modelled: a destination folder that vanishes (Q13), account         *)
(* removal, the local hidden flag on rows, the target's own sync, more     *)
(* than one message, the retry clock (an attempt is a retry), server       *)
(* flags other than \Deleted. Assumed: the saga's raw bytes stay on disk   *)
(* until the saga ends (blob eviction leaves a blob a move names), a       *)
(* mailbox's UIDVALIDITY does not change, and an append that the server    *)
(* accepted lands once. A message with no Message-ID can be uploaded twice *)
(* by a retry after an interrupted append; ADR 0005 accepts a duplicate    *)
(* and refuses a loss, so that case checks only "at least one copy".       *)
(*                                                                         *)
(*   tlc -config CrossAccountMove.cfg CrossAccountMove.tla                 *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    MaxAttempts,             \* RetryPolicy::max_attempts
    MaxCrashes,              \* times the process dies
    RemoveWaitsForConfirmed, \* `remove` retries until the phase is `confirmed`
    ForwardOnlyPhases,       \* `MovePhase::allows`: a write from the wrong phase is refused
    SearchBeforeAppend,      \* `copy` searches by Message-ID before it appends
    UnconfirmedStops,        \* a saga in `unconfirmed` is never appended again
    UndoRefusesUnconfirmed,  \* undo in `unconfirmed` changes nothing
    UndoAbortsForward,       \* undo at `confirmed` aborts the forward saga first
    ConfirmIsAtomic,         \* the three writes of `confirm` are one transaction
    ClearsDeletedOnMatch     \* a Message-ID match flagged \Deleted is made live again

VARIABLES
    hasId,           \* the message carries a Message-ID
    \* The servers: copies of the message, per account.
    live,            \* copies not flagged \Deleted
    dfl,             \* copies flagged \Deleted and not expunged
    \* The saga rows, 1 forward and 2 inverse.
    phase, everConf, cid, rowId, snap, touched, abortedCopying,
    \* The queue rows: kind "c" copy, "r" remove.
    op, at, attention,
    \* Each account's drainer; lost when the process dies.
    dpc, dcur, dseen,
    crashes, undone

Accts == {"A", "B"}
Sagas == {1, 2}
Kinds == {"c", "r"}
Src(s) == IF s = 1 THEN "A" ELSE "B"
Tgt(s) == IF s = 1 THEN "B" ELSE "A"

\* `remove` names its copy by the queue row's snapshot, else by the live source row. The inverse
\* saga's source is the provisional copy, which has an identity once the forward saga wrote one.
SrcNamed(s) == snap[s] \/ (s = 1 \/ rowId[1])

servers == <<live, dfl>>
sagas == <<phase, everConf, cid, rowId, snap, touched, abortedCopying>>
queue == <<op, at, attention>>
procs == <<dpc, dcur, dseen>>
others == <<hasId, crashes, undone>>
vars == <<hasId, live, dfl, phase, everConf, cid, rowId, snap, touched, abortedCopying,
          op, at, attention, dpc, dcur, dseen, crashes, undone>>

Init ==
    /\ hasId \in BOOLEAN
    /\ live = [x \in Accts |-> IF x = "A" THEN 1 ELSE 0] /\ dfl = [x \in Accts |-> 0]
    /\ phase = [s \in Sagas |-> IF s = 1 THEN "copying" ELSE "none"]
    /\ everConf = [s \in Sagas |-> FALSE] /\ cid = [s \in Sagas |-> FALSE]
    /\ rowId = [s \in Sagas |-> s = 2] /\ snap = [s \in Sagas |-> s = 1]
    /\ touched = [s \in Sagas |-> FALSE] /\ abortedCopying = FALSE
    /\ op = [k \in Sagas \X Kinds |-> IF k[1] = 1 THEN "pending" ELSE "none"]
    /\ at = [k \in Sagas \X Kinds |-> 0] /\ attention = [s \in Sagas |-> FALSE]
    /\ dpc = [x \in Accts |-> "idle"] /\ dcur = [x \in Accts |-> 0]
    /\ dseen = [x \in Accts |-> "none"]
    /\ crashes = 0 /\ undone = FALSE

-----------------------------------------------------------------------------
(* Settling an operation: `Drainer::settle`. A row undo withdrew is not    *)
(* there to settle, but a failure still reaches the person.                *)

Out(a, s, k, res) ==
    LET key == <<s, k>>
        eff == IF res = "retry" /\ at[key] + 1 >= MaxAttempts THEN "failed" ELSE res
    IN /\ op' = IF op[key] = "none" THEN op
                ELSE [op EXCEPT ![key] = CASE eff = "applied" -> "done"
                                           [] eff = "failed" -> "failed"
                                           [] OTHER -> "pending"]
       /\ at' = IF eff = "retry" /\ op[key] # "none" THEN [at EXCEPT ![key] = @ + 1] ELSE at
       /\ attention' = IF eff = "failed" THEN [attention EXCEPT ![s] = TRUE] ELSE attention
       /\ dpc' = [dpc EXCEPT ![a] = "idle"] /\ dcur' = [dcur EXCEPT ![a] = 0]
       /\ dseen' = [dseen EXCEPT ![a] = "none"]

Goto(a, pc) == dpc' = [dpc EXCEPT ![a] = pc]

Allowed(s, next) ==
    ~ForwardOnlyPhases \/ (next = "confirmed" /\ phase[s] \in {"copying", "unconfirmed"})
                       \/ (next = "done" /\ phase[s] = "confirmed")

ConfirmEntry == IF ConfirmIsAtomic THEN "c_confirm" ELSE "c_w1"

-----------------------------------------------------------------------------
(* The target's drainer: `cross_account::copy`. *)

\* `copy`, up to the phase check: a settled saga is applied or obsolete.
TakeCopy(a) ==
    \E s \in Sagas :
        /\ dpc[a] = "idle" /\ Tgt(s) = a /\ op[<<s, "c">>] = "pending"
        /\ \/ /\ phase[s] \in {"confirmed", "done", "aborted", "none"}
              /\ Out(a, s, "c", "applied")
           \/ /\ phase[s] \in {"copying", "unconfirmed"}
              /\ op' = [op EXCEPT ![<<s, "c">>] = "inflight"]
              /\ dpc' = [dpc EXCEPT ![a] = IF hasId /\ SearchBeforeAppend THEN "c_search"
                                           ELSE "c_decide"]
              /\ dcur' = [dcur EXCEPT ![a] = s] /\ dseen' = [dseen EXCEPT ![a] = phase[s]]
              /\ UNCHANGED <<at, attention>>
        /\ UNCHANGED <<servers, sagas, others>>

\* `find_by_message_id`: it matches a copy flagged \Deleted too, as IMAP SEARCH does. The fix
\* clears the flag on the match, so a match is a live copy.
Found(a) == live[a] + dfl[a] > 0

Revive(a) ==
    IF ClearsDeletedOnMatch /\ live[a] = 0 /\ dfl[a] > 0
    THEN /\ live' = [live EXCEPT ![a] = @ + dfl[a]] /\ dfl' = [dfl EXCEPT ![a] = 0]
    ELSE UNCHANGED servers

\* The search before the append, and the one after an append that returned no mapping.
Search(a, pc, onMiss) ==
    LET s == dcur[a] IN
    /\ dpc[a] = pc
    /\ \/ Out(a, s, "c", "retry") /\ UNCHANGED servers
       \/ /\ Found(a) /\ Goto(a, ConfirmEntry) /\ Revive(a)
          /\ UNCHANGED <<op, at, attention, dcur, dseen>>
       \/ /\ ~Found(a) /\ Goto(a, onMiss) /\ UNCHANGED <<servers, op, at, attention, dcur, dseen>>
    /\ UNCHANGED <<sagas, others>>

CSearch(a) == Search(a, "c_search", "c_decide")
CSearch2(a) == dpc[a] = "c_search2" /\ Search(a, "c_search2", "c_unconf")

\* The `Unconfirmed` check: the append ran and nothing can prove where it landed.
CDecide(a) ==
    /\ dpc[a] = "c_decide"
    /\ IF dseen[a] = "unconfirmed" /\ UnconfirmedStops
       THEN Out(a, dcur[a], "c", "failed")
       ELSE Goto(a, "c_append") /\ UNCHANGED <<op, at, attention, dcur, dseen>>
    /\ UNCHANGED <<servers, sagas, others>>

\* `backend.append`: it fails before the server saw it, fails after the server took it (a timeout
\* with the reply lost), or succeeds with or without a mapping (UIDPLUS).
CAppend(a) ==
    LET s == dcur[a] IN
    /\ dpc[a] = "c_append"
    /\ \/ Out(a, s, "c", "retry") /\ UNCHANGED servers
       \/ /\ live[a] + dfl[a] < 2
          /\ live' = [live EXCEPT ![a] = @ + 1] /\ UNCHANGED dfl
          /\ Out(a, s, "c", "retry")
       \/ /\ live[a] + dfl[a] < 2
          /\ live' = [live EXCEPT ![a] = @ + 1] /\ UNCHANGED dfl
          /\ Goto(a, ConfirmEntry)
          /\ UNCHANGED <<op, at, attention, dcur, dseen>>
       \/ /\ live[a] + dfl[a] < 2
          /\ live' = [live EXCEPT ![a] = @ + 1] /\ UNCHANGED dfl
          /\ Goto(a, IF hasId THEN "c_search2" ELSE "c_unconf")
          /\ UNCHANGED <<op, at, attention, dcur, dseen>>
    /\ UNCHANGED <<sagas, others>>

\* `transition(Unconfirmed)`; the process can die before the loud failure is written.
CUnconf(a) ==
    LET s == dcur[a] IN
    /\ dpc[a] = "c_unconf"
    /\ phase' = [phase EXCEPT ![s] = IF phase[s] = "copying" THEN "unconfirmed" ELSE @]
    /\ Goto(a, "c_stop")
    /\ UNCHANGED <<servers, everConf, cid, rowId, snap, touched, abortedCopying, queue,
                   dcur, dseen, others>>

\* The failure that stops and asks, with the source untouched.
CStop(a) ==
    /\ dpc[a] = "c_stop"
    /\ Out(a, dcur[a], "c", "failed")
    /\ UNCHANGED <<servers, sagas, others>>

\* `confirm`, as one transaction.
CConfirm(a) ==
    LET s == dcur[a] IN
    /\ dpc[a] = "c_confirm"
    /\ IF Allowed(s, "confirmed")
       THEN /\ phase' = [phase EXCEPT ![s] = "confirmed"]
            /\ everConf' = [everConf EXCEPT ![s] = TRUE]
            /\ cid' = [cid EXCEPT ![s] = TRUE] /\ rowId' = [rowId EXCEPT ![s] = TRUE]
            /\ Out(a, s, "c", "applied") /\ UNCHANGED servers
       ELSE /\ Out(a, s, "c", "failed") /\ UNCHANGED <<servers, phase, everConf, cid, rowId>>
    /\ UNCHANGED <<snap, touched, abortedCopying, others>>

\* `confirm`, statement by statement: the phase, the saga's identity, the row's.
CW1(a) ==
    LET s == dcur[a] IN
    /\ dpc[a] = "c_w1"
    /\ IF Allowed(s, "confirmed")
       THEN /\ phase' = [phase EXCEPT ![s] = "confirmed"]
            /\ everConf' = [everConf EXCEPT ![s] = TRUE]
            /\ Goto(a, "c_w2") /\ UNCHANGED <<servers, op, at, attention, dcur, dseen>>
       ELSE /\ Out(a, s, "c", "failed") /\ UNCHANGED <<servers, phase, everConf>>
    /\ UNCHANGED <<cid, rowId, snap, touched, abortedCopying, others>>

CW2(a) ==
    /\ dpc[a] = "c_w2"
    /\ cid' = [cid EXCEPT ![dcur[a]] = TRUE] /\ Goto(a, "c_w3")
    /\ UNCHANGED <<servers, phase, everConf, rowId, snap, touched, abortedCopying, queue,
                   dcur, dseen, others>>

CW3(a) ==
    LET s == dcur[a] IN
    /\ dpc[a] = "c_w3"
    /\ rowId' = [rowId EXCEPT ![s] = TRUE] /\ Out(a, s, "c", "applied")
    /\ UNCHANGED <<servers, phase, everConf, cid, snap, touched, abortedCopying, others>>

-----------------------------------------------------------------------------
(* The source's drainer: `cross_account::remove`. *)

TakeRemove(a) ==
    \E s \in Sagas :
        /\ dpc[a] = "idle" /\ Src(s) = a /\ op[<<s, "r">>] = "pending"
        /\ \/ /\ phase[s] \in {"done", "aborted", "none"}
              /\ Out(a, s, "r", "applied") /\ UNCHANGED <<servers, procs>>
           \/ /\ phase[s] \in {"copying", "unconfirmed"} /\ RemoveWaitsForConfirmed
              /\ Out(a, s, "r", "retry") /\ UNCHANGED <<servers, procs>>
           \/ /\ \/ phase[s] = "confirmed"
                 \/ phase[s] \in {"copying", "unconfirmed"} /\ ~RemoveWaitsForConfirmed
              /\ op' = [op EXCEPT ![<<s, "r">>] = "inflight"]
              /\ dpc' = [dpc EXCEPT ![a] = IF SrcNamed(s) THEN "r_store" ELSE "r_done"]
              /\ dcur' = [dcur EXCEPT ![a] = s]
              /\ UNCHANGED <<at, attention, dseen, servers>>
        /\ UNCHANGED <<sagas, others>>

\* `store_flags(\Deleted)`; storing on a copy already flagged or gone changes nothing.
RStore(a) ==
    LET s == dcur[a] IN
    /\ dpc[a] = "r_store"
    /\ \/ Out(a, s, "r", "retry") /\ UNCHANGED <<servers, touched>>
       \/ /\ IF live[a] > 0
             THEN /\ live' = [live EXCEPT ![a] = @ - 1] /\ dfl' = [dfl EXCEPT ![a] = @ + 1]
                  /\ touched' = [touched EXCEPT ![s] = TRUE]
             ELSE UNCHANGED <<servers, touched>>
          /\ Goto(a, "r_exp") /\ UNCHANGED <<op, at, attention, dcur, dseen>>
    /\ UNCHANGED <<phase, everConf, cid, rowId, snap, abortedCopying, others>>

\* `expunge` of the named uid.
RExp(a) ==
    LET s == dcur[a] IN
    /\ dpc[a] = "r_exp"
    /\ \/ Out(a, s, "r", "retry") /\ UNCHANGED servers
       \/ /\ dfl' = [dfl EXCEPT ![a] = 0] /\ UNCHANGED live
          /\ Goto(a, "r_done") /\ UNCHANGED <<op, at, attention, dcur, dseen>>
    /\ UNCHANGED <<sagas, others>>

\* `transition(Done)`, which is refused unless the saga is still `confirmed`.
RDone(a) ==
    LET s == dcur[a] IN
    /\ dpc[a] = "r_done"
    /\ IF Allowed(s, "done")
       THEN phase' = [phase EXCEPT ![s] = "done"] /\ Out(a, s, "r", "applied")
       ELSE UNCHANGED phase /\ Out(a, s, "r", "failed")
    /\ UNCHANGED <<servers, everConf, cid, rowId, snap, touched, abortedCopying, others>>

Drainer ==
    \E a \in Accts :
        \/ TakeCopy(a) \/ CSearch(a) \/ CSearch2(a) \/ CDecide(a) \/ CAppend(a) \/ CUnconf(a) \/ CStop(a)
        \/ CConfirm(a) \/ CW1(a) \/ CW2(a) \/ CW3(a)
        \/ TakeRemove(a) \/ RStore(a) \/ RExp(a) \/ RDone(a)

-----------------------------------------------------------------------------
(* The person, and the process dying. *)

Withdraw(s, k) == IF op[<<s, k>>] \in {"pending", "inflight"} THEN "none" ELSE op[<<s, k>>]

\* `cancel_one`: pure bookkeeping, on the claim that nothing has left the machine.
UndoCopying ==
    /\ phase[1] = "copying"
    /\ op' = [op EXCEPT ![<<1, "c">>] = Withdraw(1, "c"), ![<<1, "r">>] = Withdraw(1, "r")]
    /\ phase' = [phase EXCEPT ![1] = "aborted"] /\ abortedCopying' = TRUE
    /\ UNCHANGED <<snap, everConf, cid, rowId, touched>>

\* `invert_one`: the inverse saga, seeded from the copy row's identity, and its two operations.
Invert ==
    /\ snap' = [snap EXCEPT ![2] = rowId[1]]
    /\ phase' = [phase EXCEPT ![2] = "copying", ![1] = IF phase[1] = "done" \/ ~UndoAbortsForward
                                                      THEN @ ELSE "aborted"]
    /\ op' = [op EXCEPT ![<<2, "c">>] = "pending", ![<<2, "r">>] = "pending",
                        ![<<1, "r">>] = Withdraw(1, "r")]
    /\ UNCHANGED <<everConf, cid, rowId, touched, abortedCopying>>

Undo ==
    /\ ~undone /\ phase[2] = "none"
    /\ \/ UndoCopying
       \/ /\ phase[1] \in {"confirmed", "done"} \/ (phase[1] = "unconfirmed" /\ ~UndoRefusesUnconfirmed)
          /\ Invert
    /\ undone' = TRUE
    /\ UNCHANGED <<servers, at, attention, procs, hasId, crashes>>

\* `requeue_in_flight` at start-up; the drainers' memory goes.
Crash ==
    /\ crashes < MaxCrashes /\ \E a \in Accts : dpc[a] # "idle"
    /\ crashes' = crashes + 1
    /\ op' = [k \in Sagas \X Kinds |-> IF op[k] = "inflight" THEN "pending" ELSE op[k]]
    /\ dpc' = [x \in Accts |-> "idle"] /\ dcur' = [x \in Accts |-> 0]
    /\ dseen' = [x \in Accts |-> "none"]
    /\ UNCHANGED <<servers, sagas, at, attention, hasId, undone>>

Next == Drainer \/ Undo \/ Crash

Spec == Init /\ [][Next]_vars /\ WF_vars(Drainer)

-----------------------------------------------------------------------------
(* What the ADRs promise. *)

TypeOK ==
    /\ live \in [Accts -> 0..2] /\ dfl \in [Accts -> 0..2]
    /\ phase \in [Sagas -> {"none", "copying", "unconfirmed", "confirmed", "done", "aborted"}]
    /\ op \in [Sagas \X Kinds -> {"none", "pending", "inflight", "done", "failed"}]
    /\ at \in [Sagas \X Kinds -> 0..MaxAttempts]

\* At every moment the message is on a server, or the saga still holds the bytes it will append.
NeverLost == live["A"] + live["B"] > 0 \/ \E s \in Sagas : phase[s] = "copying"

\* The source copy is touched only once the target's copy was confirmed.
RemovedOnlyAfterConfirmed == \A s \in Sagas : touched[s] => everConf[s]

\* A saga that ends has exactly one copy, on its target (a message with no Message-ID may have
\* been uploaded twice by a retry).
DoneLeavesOneCopy ==
    [][\A s \in Sagas :
        (phase'[s] = "done" /\ phase[s] # "done") =>
            /\ live'[Tgt(s)] >= 1
            /\ hasId => (live'[Src(s)] = 0 /\ live'[Tgt(s)] = 1)]_vars

\* Undo in `copying` withdraws everything: once no append is still running, the target holds
\* nothing of the aborted move.
UndoInCopyingWithdrawsEverything ==
    (abortedCopying /\ ~(dpc["B"] # "idle" /\ dcur["B"] = 1)) => live["B"] + dfl["B"] = 0

\* An append that may have landed is not repeated once the saga says its arrival is unprovable.
UnconfirmedIsNotAppendedAgain ==
    [][\A a \in Accts : (dpc[a] = "c_append" /\ dseen[a] = "unconfirmed") => live'[a] = live[a]]_vars

\* Undo in `unconfirmed` refuses out loud and changes nothing (ADR 0005 Q9).
UndoRefusesWhenUnconfirmed == [][(undone' /\ ~undone) => phase[1] # "unconfirmed"]_vars

\* Every saga ends, or the person was told it cannot.
Settles ==
    <>[](\A s \in Sagas : phase[s] \in {"none", "done", "aborted"} \/ attention[s])

=============================================================================
