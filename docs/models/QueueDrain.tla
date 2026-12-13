---------------------------- MODULE QueueDrain ----------------------------
(***************************************************************************)
(* The drain of the local operation queue, for one message: the person     *)
(* sets and clears \Seen and moves it between two folders (an undo is      *)
(* one more of those, enqueued as a new row), the drainer (postio-sync     *)
(* `drain`) coalesces, resolves, sends, adopts and settles, a process      *)
(* that can die between any two writes, and a sync pass that reads the     *)
(* server back.                                                            *)
(*                                                                         *)
(* Each drainer action is one durable write or one exchange with the       *)
(* server, in the order `drain.rs` makes them. A row stays `pending` while *)
(* the drainer works on it; `in_flight` is never written by the drainer.   *)
(* `Operation::Delete` is a Move to the trash and is not modelled apart.   *)
(*                                                                         *)
(* Promises checked:                                                       *)
(*   ReplayIsHarmless   `OperationState::InFlight`, `requeue_in_flight`:   *)
(*                      a row replayed after a crash is safe because       *)
(*                      operations are idempotent.                         *)
(*   IntentHonoured     PRODUCT.md 16: undo is local and immediate, the    *)
(*                      server catches up. At rest the server holds what   *)
(*                      the person last chose, unless a row was given up   *)
(*                      on (`failed`, loud by `announce_drain`).           *)
(*   LocalAgreesAtRest  the local row and the server agree once drained.   *)
(*   QueueSettles       every pending row is eventually settled.           *)
(*   NoCancelOfMaybeApplied  `coalesce` never cancels or chains a pair     *)
(*                      with a row the server may already have applied.    *)
(*                                                                         *)
(* Guards the code implements (TRUE in the .cfg): SnapshotAtEnqueue (ADR   *)
(* 0026: a Move names its target by the id its row snapshotted),           *)
(* AdoptLanding (#1983), LeavingAfter (#2076).                             *)
(* Guards that were missing, FALSE as built and TRUE once fixed:          *)
(* OrderedPerMessage, SkipBehindDeferred, RestoreOnCancel,                 *)
(* HandOverLanding,                                                        *)
(* MaybeAppliedIsBarrier.                                                  *)
(*                                                                         *)
(* Withdrawable is FALSE: for these kinds an undo never deletes a row, it  *)
(* enqueues the opposite one. Set it TRUE to see what `if_still_queued`    *)
(* leaves when a row is withdrawn while its operation is on the wire.      *)
(*                                                                         *)
(* Assumed: the server answers MOVE with COPYUID (without it the local row    *)
(* keeps no identity until a destination sync, which is not modelled).     *)
(*                                                                         *)
(* Not modelled: Expunge and Purge (an expunge takes every \Deleted        *)
(* message, so a replay is only as safe as the other writers of that       *)
(* flag), a second mail client, two messages, UIDVALIDITY changes,         *)
(* give-up for rows that cannot resolve, and what a sync does beyond       *)
(* "server wins for an attribute with no unsettled row" (resync.rs,        *)
(* carry.rs and flag_sweep.rs are other models). A sync is assumed to      *)
(* adopt the server's folder and flag for an attribute that has no         *)
(* `pending` or `failed` row, as docs/gotchas/sync.md says.                *)
(*                                                                         *)
(* AtomicFold is FALSE in the .cfg: a crash between two folded rows tears *)
(* a pair (FoldIsAtomic fails as built, no test, not fixed). Also failing  *)
(* as built and unfixable locally: NoLostLanding. QueueSettles is checked  *)
(* alone, at MaxUser = 2.                                                  *)
(*                                                                         *)
(*   java -cp tla2tools.jar tlc2.TLC -config QueueDrain.cfg QueueDrain.tla *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
    MaxUser,                \* things the person does to the message
    MaxAttempts,            \* RetryPolicy::max_attempts
    MaxCrashes,             \* times the process dies
    MaxFaults,              \* server or link faults, over the whole run
    MaxSyncs,               \* sync passes
    SnapshotAtEnqueue,      \* a Move names its target by its row's snapshot, not the live row
    AdoptLanding,           \* `move_and_adopt` writes the COPYUID identity onto the local row
    LeavingAfter,           \* a flag row ahead of a Move uses the Move's coordinates
    OrderedPerMessage,      \* a row never overtakes an earlier deferred row of its message
    SkipBehindDeferred,     \* a step that backed off ends the pass for its message
    AtomicFold,             \* the rows folded away are settled in one write
    RestoreOnCancel,        \* a cancelled round trip gives the identity back to the row that holds it
    HandOverLanding,        \* a landed identity the row cannot take goes to the next queued Move
    MaybeAppliedIsBarrier,  \* a row that may have reached the server is marked, and never folded
    Withdrawable            \* an undo may delete a pending row

VARIABLES
    \* The server.
    srvBox, srvId, srvSeen,
    \* The local message row; locId 0 is "no server identity" (a Move clears it).
    locBox, locId, locSeen,
    \* What the person last asked for; only the person writes it.
    intBox, intSeen,
    \* The queue, rows 1..rn.
    rn, rstate, rop, rfrom, rto, rsnap, ratt, rdue,
    rmark,      \* durable: attempts > 0, or `in_flight` where the guard writes it
    rmay,       \* ghost: the server may have applied it and the row is not done
    rchg,       \* ghost: times its operation changed the server
    \* The drainer; lost when the process dies.
    pc, plan, fold, backs, job, res, landing, todo, tryn,
    \* What the properties need remembered.
    tainted, crashes, faults, syncs

vars == <<srvBox, srvId, srvSeen, locBox, locId, locSeen, intBox, intSeen,
          rn, rstate, rop, rfrom, rto, rsnap, ratt, rdue, rmark, rmay, rchg,
          pc, plan, fold, backs, job, res, landing, todo, tryn,
          tainted, crashes, faults, syncs>>

Boxes == {1, 2}
Rows == 1..MaxUser
Up == pc # "down"

MinOf(S) == CHOOSE x \in S : \A y \in S : x <= y
MaxOf(S) == CHOOSE x \in S : \A y \in S : x >= y

RECURSIVE Asc(_)
Asc(S) == IF S = {} THEN <<>>
          ELSE LET m == MinOf(S) IN <<m>> \o Asc(S \ {m})

RowsOf(s) == {s.rows[k] : k \in 1..Len(s.rows)}

-----------------------------------------------------------------------------
(* `coalesce`: one target, so one fold. *)

RowStep(i) == [rows |-> <<i>>, op |-> rop[i], from |-> rfrom[i], to |-> rto[i]]

Marked(s, r) == rmark[r] \/ \E k \in RowsOf(s) : rmark[k]
MayBe(s, r) == rmay[r] \/ \E k \in RowsOf(s) : rmay[k]

Merge(s, r) ==
    IF MaybeAppliedIsBarrier /\ Marked(s, r) THEN [kind |-> "no"]
    ELSE IF s.op = rop[r] /\ s.op \in {"set", "clear"}
         THEN [kind |-> "into", step |-> [s EXCEPT !.rows = Append(@, r)]]
    ELSE IF {s.op, rop[r]} = {"set", "clear"} THEN [kind |-> "cancel"]
    ELSE IF s.op = "move" /\ rop[r] = "move" /\ s.to = rfrom[r]
         THEN IF s.from = rto[r] THEN [kind |-> "cancel"]
              ELSE [kind |-> "into",
                    step |-> [s EXCEPT !.rows = Append(@, r), !.to = rto[r]]]
    ELSE [kind |-> "no"]

\* `harm` is set when a pair with a row the server may have applied is cancelled or chained.
RECURSIVE Fold(_, _, _, _, _)
Fold(seq, steps, obs, backs0, harm) ==
    IF seq = <<>> THEN [steps |-> steps, obs |-> obs, backs |-> backs0, harm |-> harm]
    ELSE LET r == Head(seq) IN
         IF steps = <<>> THEN Fold(Tail(seq), <<RowStep(r)>>, obs, backs0, harm)
         ELSE LET s == steps[Len(steps)]
                  m == Merge(s, r)
              IN IF m.kind = "no"
                 THEN Fold(Tail(seq), Append(steps, RowStep(r)), obs, backs0, harm)
                 ELSE IF m.kind = "into"
                 THEN Fold(Tail(seq), [steps EXCEPT ![Len(steps)] = m.step], obs, backs0,
                           harm \/ (s.op = "move" /\ MayBe(s, r)))
                 ELSE Fold(Tail(seq), SubSeq(steps, 1, Len(steps) - 1),
                           obs \cup RowsOf(s) \cup {r},
                           IF s.op = "move"
                           THEN backs0 \cup {[box |-> s.from, id |-> rsnap[s.rows[1]],
                                              head |-> s.rows[1]]}
                           ELSE backs0,
                           harm \/ MayBe(s, r))

-----------------------------------------------------------------------------
(* `OperationQueueRepository::pending` and `Drainer::resolve`. *)

Blocked(i) == \E j \in Rows : j < i /\ rstate[j] = "pending" /\ ~rdue[j]
Eligible == {i \in Rows : rstate[i] = "pending" /\ rdue[i]
                          /\ ~(OrderedPerMessage /\ Blocked(i))}

LaterMoves(h) == {j \in Rows : j > h /\ rstate[j] = "pending" /\ rop[j] = "move"
                               /\ rsnap[j] # 0}

ResolveJob(s) ==
    LET h == s.rows[1] IN
    IF s.op = "move"
    THEN LET id == IF SnapshotAtEnqueue /\ rsnap[h] # 0 THEN rsnap[h] ELSE locId IN
         IF id = 0 THEN [kind |-> "obsolete"]
         ELSE [kind |-> "ready", op |-> "move", box |-> s.from, id |-> id, to |-> s.to]
    ELSE IF locId # 0
         THEN [kind |-> "ready", op |-> s.op, box |-> locBox, id |-> locId, to |-> 0]
    ELSE IF LeavingAfter /\ LaterMoves(h) # {}
         THEN LET j == MinOf(LaterMoves(h)) IN
              [kind |-> "ready", op |-> s.op, box |-> rfrom[j], id |-> rsnap[j], to |-> 0]
    ELSE [kind |-> "obsolete"]

Unsettled(i) == rstate[i] \in {"pending", "failed"}

-----------------------------------------------------------------------------

Init ==
    /\ srvBox = 1 /\ srvId = 1 /\ srvSeen = FALSE
    /\ locBox = 1 /\ locId = 1 /\ locSeen = FALSE
    /\ intBox = 1 /\ intSeen = FALSE
    /\ rn = 0
    /\ rstate = [i \in Rows |-> "none"] /\ rop = [i \in Rows |-> "none"]
    /\ rfrom = [i \in Rows |-> 0] /\ rto = [i \in Rows |-> 0] /\ rsnap = [i \in Rows |-> 0]
    /\ ratt = [i \in Rows |-> 0] /\ rdue = [i \in Rows |-> TRUE]
    /\ rmark = [i \in Rows |-> FALSE] /\ rmay = [i \in Rows |-> FALSE]
    /\ rchg = [i \in Rows |-> 0]
    /\ pc = "idle" /\ plan = <<>> /\ fold = {} /\ backs = {} /\ job = [kind |-> "none"]
    /\ res = "none" /\ landing = 0 /\ todo = {} /\ tryn = 0
    /\ tainted = {} /\ crashes = 0 /\ faults = 0 /\ syncs = 0

Enqueued(i) ==
    /\ rn' = i
    /\ rstate' = [rstate EXCEPT ![i] = "pending"]
    /\ rsnap' = [rsnap EXCEPT ![i] = locId]
    /\ UNCHANGED <<ratt, rdue, rmark, rmay, rchg>>

DrainerSame ==
    UNCHANGED <<srvBox, srvId, srvSeen, pc, plan, fold, backs, job, res, landing, todo, tryn,
                tainted, crashes, faults, syncs>>

\* The person flips \Seen. `MessageRepository::set_flag_on_set` and the enqueue share one
\* transaction, and only rows that disagree are enqueued.
UserFlag ==
    /\ Up /\ rn < MaxUser
    /\ LET i == rn + 1 IN
       /\ Enqueued(i)
       /\ rop' = [rop EXCEPT ![i] = IF locSeen THEN "clear" ELSE "set"]
       /\ rfrom' = rfrom /\ rto' = rto
    /\ locSeen' = ~locSeen /\ intSeen' = ~locSeen
    /\ UNCHANGED <<locBox, locId, intBox>>
    /\ DrainerSame

\* `relocate_set`: the enqueue snapshots the identity, then the local half clears it.
UserMove ==
    /\ Up /\ rn < MaxUser
    /\ \E to \in Boxes \ {locBox} :
       LET i == rn + 1 IN
       /\ Enqueued(i)
       /\ rop' = [rop EXCEPT ![i] = "move"]
       /\ rfrom' = [rfrom EXCEPT ![i] = locBox]
       /\ rto' = [rto EXCEPT ![i] = to]
       /\ locBox' = to /\ intBox' = to
    /\ locId' = 0
    /\ UNCHANGED <<locSeen, intSeen>>
    /\ DrainerSame

\* Not done for these kinds: an undo is a new row. `cancel_send` and a folder's undo do delete.
Withdraw ==
    /\ Withdrawable /\ Up /\ rn > 0 /\ rstate[rn] = "pending"
    /\ LET i == rn IN
       /\ rstate' = [rstate EXCEPT ![i] = "gone"]
       /\ IF rop[i] = "move"
          THEN /\ locBox' = rfrom[i] /\ intBox' = rfrom[i]
               /\ locId' = rsnap[i]
               /\ UNCHANGED <<locSeen, intSeen>>
          ELSE /\ locSeen' = (rop[i] = "clear") /\ intSeen' = (rop[i] = "clear")
               /\ UNCHANGED <<locBox, locId, intBox>>
    /\ UNCHANGED <<rn, rop, rfrom, rto, rsnap, ratt, rdue, rmark, rmay, rchg>>
    /\ DrainerSame

BackoffElapses ==
    /\ \E i \in Rows : rstate[i] = "pending" /\ ~rdue[i]
                       /\ rdue' = [rdue EXCEPT ![i] = TRUE]
    /\ UNCHANGED <<srvBox, srvId, srvSeen, locBox, locId, locSeen, intBox, intSeen,
                   rn, rstate, rop, rfrom, rto, rsnap, ratt, rmark, rmay, rchg,
                   pc, plan, fold, backs, job, res, landing, todo, tryn,
                   tainted, crashes, faults, syncs>>

\* A sync pass: for an attribute with no `pending` or `failed` row, the server's value.
Sync ==
    /\ Up /\ syncs < MaxSyncs
    /\ LET moveHeld == \E i \in Rows : Unsettled(i) /\ rop[i] = "move"
           flagHeld == \E i \in Rows : Unsettled(i) /\ rop[i] \in {"set", "clear"}
       IN /\ locBox' = IF moveHeld THEN locBox ELSE srvBox
          /\ locId' = IF moveHeld THEN locId ELSE srvId
          /\ locSeen' = IF flagHeld THEN locSeen ELSE srvSeen
    /\ syncs' = syncs + 1
    /\ UNCHANGED <<srvBox, srvId, srvSeen, intBox, intSeen,
                   rn, rstate, rop, rfrom, rto, rsnap, ratt, rdue, rmark, rmay, rchg,
                   pc, plan, fold, backs, job, res, landing, todo, tryn, tainted, crashes, faults>>

-----------------------------------------------------------------------------
(* The drainer. *)

DrainerWrites ==
    UNCHANGED <<srvBox, srvId, srvSeen, locBox, locId, locSeen, intBox, intSeen,
                rn, rop, rfrom, rto, syncs, crashes>>

\* `queue.pending` and `coalesce`: a read, no write.
Plan ==
    /\ pc = "idle" /\ Eligible # {}
    /\ LET f == Fold(Asc(Eligible), <<>>, {}, {}, FALSE) IN
       /\ plan' = f.steps /\ fold' = f.obs /\ backs' = f.backs
       /\ tainted' = tainted \cup (IF f.harm THEN {"cancel"} ELSE {})
    /\ pc' = "folding"
    /\ UNCHANGED <<rstate, rsnap, ratt, rdue, rmark, rmay, rchg, job, res, landing, todo,
                   tryn, faults>>
    /\ DrainerWrites

\* A cancelled round trip never reached the server, so the message still has the identity its
\* first row snapshotted. The local row, or failing that the next Move from that folder, gets it
\* back; before the folded rows are settled, so a crash replays the whole thing.
RestoreBack ==
    /\ pc = "folding" /\ backs # {}
    /\ LET b == CHOOSE x \in backs : TRUE
           open == {j \in Rows : j > b.head /\ rstate[j] = "pending" /\ rop[j] = "move"
                               /\ rsnap[j] = 0 /\ rfrom[j] = b.box /\ j \notin fold}
       IN /\ backs' = backs \ {b}
          /\ IF RestoreOnCancel /\ locBox = b.box /\ locId = 0 /\ b.id # 0
             THEN locId' = b.id /\ UNCHANGED rsnap
             ELSE /\ UNCHANGED locId
                  /\ IF RestoreOnCancel /\ open # {} /\ b.id # 0
                     THEN rsnap' = [rsnap EXCEPT ![MinOf(open)] = b.id]
                     ELSE UNCHANGED rsnap
    /\ UNCHANGED <<rstate, ratt, rdue, rmark, rmay, rchg, plan, fold, job, res, landing,
                   todo, tryn, tainted, faults, pc>>
    /\ UNCHANGED <<srvBox, srvId, srvSeen, locBox, locSeen, intBox, intSeen,
                   rn, rop, rfrom, rto, syncs, crashes>>

\* `queue.mark_done` for the rows folded into an operation that undid them. One row per write as
\* built; a crash between two leaves a pair half settled, and the rest folds with other rows.
FoldSettle ==
    /\ pc = "folding" /\ backs = {} /\ fold # {}
    /\ LET these == IF AtomicFold THEN fold ELSE {MinOf(fold)} IN
       /\ fold' = fold \ these
       /\ rstate' = [i \in Rows |-> IF i \in these /\ rstate[i] # "gone" THEN "done" ELSE rstate[i]]
       /\ rmay' = [i \in Rows |-> IF i \in these THEN FALSE ELSE rmay[i]]
    /\ UNCHANGED <<rsnap, ratt, rdue, rmark, rchg, plan, backs, job, res, landing, todo, tryn,
                   tainted, faults, pc>>
    /\ DrainerWrites

Begin ==
    /\ pc = "folding" /\ backs = {} /\ fold = {}
    /\ pc' = IF plan = <<>> THEN "idle" ELSE "stepping"
    /\ UNCHANGED <<rstate, rsnap, ratt, rdue, rmark, rmay, rchg, plan, fold, backs, job, res,
                   landing, todo, tryn, tainted, faults>>
    /\ DrainerWrites

\* `Drainer::resolve`: reads the head row's snapshot and the live message row.
Resolve ==
    /\ pc = "stepping"
    /\ LET s == Head(plan) j == ResolveJob(s) IN
       /\ job' = j /\ todo' = RowsOf(s)
       /\ IF j.kind = "obsolete" THEN res' = "obsolete" /\ pc' = "settling"
          ELSE res' = "none" /\ pc' = "resolved"
    /\ UNCHANGED <<rstate, rsnap, ratt, rdue, rmark, rmay, rchg, plan, fold, backs, landing, tryn,
                   tainted, faults>>
    /\ DrainerWrites

\* The guard's write, before the exchange: `mark_in_flight` for the rows of the step.
Mark ==
    /\ pc = "resolved" /\ MaybeAppliedIsBarrier
    /\ rmark' = [i \in Rows |-> rmark[i] \/ i \in todo]
    /\ pc' = "marked"
    /\ UNCHANGED <<rstate, rsnap, ratt, rdue, rmay, rchg, plan, fold, backs, job, res, landing, todo,
                   tryn, tainted, faults>>
    /\ DrainerWrites

\* The exchange: STORE or MOVE, and what comes back. `lost` is an effect whose answer never
\* arrives (a timeout after the server applied it); `refused` is a transient error before it.
Wire ==
    /\ pc = "marked" \/ (pc = "resolved" /\ ~MaybeAppliedIsBarrier)
    /\ \E fault \in {"none", "lost", "refused", "denied"}, known \in {TRUE} :
       /\ (fault = "none" \/ faults < MaxFaults)
       /\ faults' = IF fault = "none" THEN faults ELSE faults + 1
       /\ LET hit == srvBox = job.box /\ srvId = job.id
              acts == hit /\ fault \in {"none", "lost"}
              val == job.op = "set"
              head == Head(plan).rows[1]
          IN /\ IF job.op = "move"
                THEN /\ srvBox' = IF acts THEN job.to ELSE srvBox
                     /\ srvId' = IF acts THEN srvId + 1 ELSE srvId
                     /\ srvSeen' = srvSeen
                     /\ landing' = IF acts /\ known THEN srvId + 1 ELSE 0
                ELSE /\ srvSeen' = IF acts THEN val ELSE srvSeen
                     /\ UNCHANGED <<srvBox, srvId>> /\ landing' = 0
             /\ res' = CASE fault = "none" -> IF hit \/ job.op = "move" THEN "applied" ELSE "obsolete"
                         [] fault \in {"lost", "refused"} -> "retry"
                         [] OTHER -> "failed"
             /\ tainted' = tainted \cup (IF acts /\ fault = "lost" /\ job.op = "move"
                                         THEN {"landing"} ELSE {})
             /\ rmay' = [i \in Rows |-> rmay[i] \/ (acts /\ i \in todo)]
             /\ rchg' = [rchg EXCEPT ![head] = @ + (IF acts /\ (job.op = "move" \/ srvSeen # val)
                                                    THEN 1 ELSE 0)]
    /\ tryn' = MaxOf({ratt[i] : i \in todo}) + 1
    /\ pc' = "sent"
    /\ UNCHANGED <<rstate, rsnap, ratt, rdue, rmark, plan, fold, backs, job, todo>>
    /\ UNCHANGED <<locBox, locId, locSeen, intBox, intSeen, rn, rop, rfrom, rto, syncs, crashes>>

\* `move_and_adopt`: the landed identity goes to the local row if it is still there.
Adopt ==
    /\ pc = "sent"
    /\ IF job.op = "move" /\ res = "applied" /\ landing # 0
       THEN IF AdoptLanding /\ locBox = job.to /\ locId = 0
            THEN /\ locId' = landing /\ UNCHANGED rsnap
            ELSE /\ UNCHANGED locId
                 /\ LET open == {j \in Rows : j > Head(plan).rows[1] /\ rstate[j] = "pending"
                                  /\ rop[j] = "move" /\ rsnap[j] = 0 /\ rfrom[j] = job.to}
                    IN IF HandOverLanding /\ open # {}
                       THEN rsnap' = [rsnap EXCEPT ![MinOf(open)] = landing]
                       ELSE UNCHANGED rsnap
       ELSE UNCHANGED <<locId, rsnap>>
    /\ pc' = "settling"
    /\ UNCHANGED <<rstate, ratt, rdue, rmark, rmay, rchg, plan, fold, backs, job, res, landing, todo,
                   tryn, tainted, faults>>
    /\ UNCHANGED <<srvBox, srvId, srvSeen, locBox, locSeen, intBox, intSeen, rn, rop, rfrom,
                   rto, syncs, crashes>>

\* `settle`: one row at a time, as the code writes them. A row withdrawn meanwhile is skipped
\* (`if_still_queued`). A retry past `max_attempts` fails the rows, loudly.
Settle ==
    /\ pc = "settling" /\ todo # {}
    /\ LET i == MinOf(todo) IN
       /\ todo' = todo \ {i}
       /\ IF rstate[i] = "gone"
          THEN UNCHANGED <<rstate, ratt, rdue, rmark, rmay>>
          ELSE IF res \in {"applied", "obsolete"}
          THEN /\ rstate' = [rstate EXCEPT ![i] = "done"]
               /\ rmay' = [rmay EXCEPT ![i] = FALSE]
               /\ UNCHANGED <<ratt, rdue, rmark>>
          ELSE IF res = "retry" /\ tryn < MaxAttempts
          THEN /\ ratt' = [ratt EXCEPT ![i] = @ + 1]
               /\ rdue' = [rdue EXCEPT ![i] = FALSE]
               /\ rmark' = [rmark EXCEPT ![i] = TRUE]
               /\ UNCHANGED <<rstate, rmay>>
          ELSE /\ rstate' = [rstate EXCEPT ![i] = "failed"]
               /\ ratt' = [ratt EXCEPT ![i] = @ + 1]
               /\ UNCHANGED <<rdue, rmark, rmay>>
    /\ UNCHANGED <<rsnap, rchg, plan, fold, backs, job, res, landing, tryn, tainted, faults, pc>>
    /\ DrainerWrites

Finish ==
    /\ pc = "settling" /\ todo = {}
    /\ plan' = Tail(plan)
    /\ pc' = IF Len(plan) > 1 /\ ~(SkipBehindDeferred /\ res = "retry" /\ tryn < MaxAttempts)
             THEN "stepping" ELSE "idle"
    /\ UNCHANGED <<rstate, rsnap, ratt, rdue, rmark, rmay, rchg, fold, backs, job, res, landing, todo,
                   tryn, tainted, faults>>
    /\ DrainerWrites

-----------------------------------------------------------------------------

Crash ==
    /\ Up /\ crashes < MaxCrashes
    /\ crashes' = crashes + 1
    /\ tainted' = tainted \cup (IF pc = "sent" /\ job.op = "move" THEN {"landing"} ELSE {})
                          \cup (IF pc = "folding" /\ ~AtomicFold /\ fold # {} THEN {"fold"} ELSE {})
    /\ pc' = "down" /\ plan' = <<>> /\ fold' = {} /\ backs' = {} /\ job' = [kind |-> "none"]
    /\ res' = "none" /\ landing' = 0 /\ todo' = {} /\ tryn' = 0
    /\ UNCHANGED <<srvBox, srvId, srvSeen, locBox, locId, locSeen, intBox, intSeen,
                   rn, rstate, rop, rfrom, rto, rsnap, ratt, rdue, rmark, rmay, rchg,
                   faults, syncs>>

Restart ==
    /\ pc = "down" /\ pc' = "idle"
    /\ UNCHANGED <<srvBox, srvId, srvSeen, locBox, locId, locSeen, intBox, intSeen,
                   rn, rstate, rop, rfrom, rto, rsnap, ratt, rdue, rmark, rmay, rchg,
                   plan, fold, backs, job, res, landing, todo, tryn, tainted, crashes, faults, syncs>>

Drain == Plan \/ RestoreBack \/ FoldSettle \/ Begin \/ Resolve \/ Mark \/ Wire \/ Adopt \/ Settle \/ Finish

Next == UserFlag \/ UserMove \/ Withdraw \/ BackoffElapses \/ Sync \/ Drain \/ Crash \/ Restart

Spec == Init /\ [][Next]_vars
        /\ WF_vars(Drain) /\ WF_vars(Restart) /\ WF_vars(BackoffElapses)

-----------------------------------------------------------------------------

TypeOK ==
    /\ srvBox \in Boxes /\ locBox \in Boxes /\ intBox \in Boxes
    /\ srvId \in 0..(MaxUser + 1) /\ locId \in 0..(MaxUser + 1)
    /\ srvSeen \in BOOLEAN /\ locSeen \in BOOLEAN /\ intSeen \in BOOLEAN
    /\ rn \in 0..MaxUser
    /\ \A i \in Rows : rstate[i] \in {"none", "pending", "done", "failed", "gone"}
    /\ pc \in {"idle", "folding", "stepping", "resolved", "marked", "sent", "settling", "down"}
    /\ tainted \subseteq {"cancel", "landing", "fold"}

HasFailed == \E i \in Rows : rstate[i] = "failed"
AtRest == pc = "idle" /\ \A i \in Rows : rstate[i] # "pending"

\* A replay that finds the work done changes nothing; a row changes the server at most once.
ReplayIsHarmless == \A i \in Rows : rchg[i] <= 1

\* Failed rows are the loud exception; a maybe-applied pair that was cancelled is its own check.
IntentHonoured ==
    (AtRest /\ ~HasFailed /\ tainted = {}) => (srvBox = intBox /\ srvSeen = intSeen)

LocalAgreesAtRest ==
    (AtRest /\ ~HasFailed /\ tainted = {}) => (srvBox = locBox /\ srvSeen = locSeen)

NoCancelOfMaybeApplied == "cancel" \notin tainted

\* Fail as built, and nothing local mends them: a crash between the server's MOVE and the write
\* of its COPYUID loses the identity for good; a crash between two folded rows tears a pair.
NoLostLanding == "landing" \notin tainted
FoldIsAtomic == "fold" \notin tainted

QueueSettles == \A i \in Rows : (rstate[i] = "pending") ~> (rstate[i] # "pending")

=============================================================================
