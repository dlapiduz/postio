------------------------------ MODULE Backfill ------------------------------
(***************************************************************************)
(* The walk that brings every message's words down (ADR 0016), for one     *)
(* backed-up folder: the queue the process keeps in memory (postio-sync    *)
(* `backfill`), the engine that tops it up from the store and pumps it     *)
(* (postio-runtime `engine::bodies`), a link that drops, a sync pass, a    *)
(* person opening mail, and a process that can die.                        *)
(*                                                                         *)
(* The queue is not durable. What is owed is re-read from `body_state`,    *)
(* and the engine stops re-reading once a walk queues nothing              *)
(* (`State::backfill_walk`). The guard is what keeps that latch honest.     *)
(* Set it to FALSE and TLC shows the body that is never asked for again.   *)
(*                                                                         *)
(*   java -cp tla2tools.jar tlc2.TLC -config Backfill.cfg Backfill.tla     *)
(*                                                                         *)
(* Not modelled: the size cap, excluded folders, the fresh lane, and the   *)
(* metered, user-active and disk-full pauses, which nothing sets today.    *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Msgs,                   \* messages whose words the folder owes
    MaxDrops,               \* times the link drops under a fetch
    MaxQuiet,               \* fetches that fail with the link still up
    MaxOpens,               \* times the person opens a message
    MaxCrashes,             \* times the process dies
    RetriesKeepTheWalkOpen  \* a body waiting out its backoff stops the engine latching "covered"

VARIABLES
    \* The store.
    owed,       \* body_state is not_fetched or headers_only
    refused,    \* body_failures holds the message at its MODSEQ
    \* The process: gone when it dies.
    lane,       \* "none", "queued" or "wire" (Lane::InFlight)
    aside,      \* Backfill::set_aside
    waiting,    \* Backfill::interrupted, with the backoff still running
    covered,    \* State::backfill_walk is Walk::Covered
    link,       \* "up" or "down"
    \* Bounds on what the world does.
    drops, quiet, opens, crashes

queue == <<lane, aside, waiting, covered>>
bounds == <<drops, quiet, opens, crashes>>
vars == <<owed, refused, lane, aside, waiting, covered, link, drops, quiet, opens, crashes>>

TypeOK ==
    /\ owed \in [Msgs -> BOOLEAN]
    /\ refused \in [Msgs -> BOOLEAN]
    /\ lane \in [Msgs -> {"none", "queued", "wire"}]
    /\ aside \in [Msgs -> BOOLEAN]
    /\ waiting \in [Msgs -> BOOLEAN]
    /\ covered \in BOOLEAN
    /\ link \in {"up", "down"}
    /\ drops \in 0..MaxDrops
    /\ quiet \in 0..MaxQuiet
    /\ opens \in 0..MaxOpens
    /\ crashes \in 0..MaxCrashes

Init ==
    /\ owed = [m \in Msgs |-> TRUE]
    /\ refused = [m \in Msgs |-> FALSE]
    /\ lane = [m \in Msgs |-> "none"]
    /\ aside = [m \in Msgs |-> FALSE]
    /\ waiting = [m \in Msgs |-> FALSE]
    /\ covered = FALSE
    /\ link = "down"
    /\ drops = 0 /\ quiet = 0 /\ opens = 0 /\ crashes = 0

\* What `backfill::seed` would queue: `needing_backfill` passes over a refusal,
\* `Backfill::enqueue` over anything queued, set aside or still backing off.
Offerable(m) ==
    owed[m] /\ ~refused[m] /\ lane[m] = "none" /\ ~aside[m] /\ ~waiting[m]

Seeded == [m \in Msgs |-> IF Offerable(m) THEN "queued" ELSE lane[m]]

Idle == \A m \in Msgs : lane[m] = "none"

\* `top_up_backfill`, run only when the queue is empty. A walk that queues
\* nothing latches the walk, and the engine stops asking. With the guard a
\* body still backing off leaves it at `Walk::Until`, which opens by itself.
TopUp ==
    /\ link = "up" /\ Idle /\ ~covered
    /\ IF \E m \in Msgs : Offerable(m)
          THEN lane' = Seeded /\ UNCHANGED covered
          ELSE /\ covered' = IF RetriesKeepTheWalkOpen
                                THEN \A m \in Msgs : ~waiting[m]
                                ELSE TRUE
               /\ UNCHANGED lane
    /\ UNCHANGED <<owed, refused, aside, waiting, link, bounds>>

\* `pump_body`: `Backfill::next_batch` puts a queued body on the wire.
Claim(m) ==
    /\ link = "up" /\ lane[m] = "queued"
    /\ lane' = [lane EXCEPT ![m] = "wire"]
    /\ UNCHANGED <<owed, refused, aside, waiting, covered, link, bounds>>

\* `fetch_body` wrote the words; `set_body` settles any earlier refusal.
Store(m) ==
    /\ link = "up" /\ lane[m] = "wire"
    /\ owed' = [owed EXCEPT ![m] = FALSE]
    /\ refused' = [refused EXCEPT ![m] = FALSE]
    /\ lane' = [lane EXCEPT ![m] = "none"]
    /\ waiting' = [waiting EXCEPT ![m] = FALSE]
    /\ UNCHANGED <<aside, covered, link, bounds>>

\* The server answers about the message: `mark_body_failed`, `Outcome::Failed`.
Refuse(m) ==
    /\ link = "up" /\ lane[m] = "wire"
    /\ refused' = [refused EXCEPT ![m] = TRUE]
    /\ aside' = [aside EXCEPT ![m] = TRUE]
    /\ lane' = [lane EXCEPT ![m] = "none"]
    /\ UNCHANGED <<owed, waiting, covered, link, bounds>>

\* The link drops under the fetch: `Supervisor::observe` takes it down and the
\* body is `Outcome::Interrupted`.
Drop(m) ==
    /\ link = "up" /\ lane[m] = "wire" /\ drops < MaxDrops
    /\ link' = "down" /\ drops' = drops + 1
    /\ waiting' = [waiting EXCEPT ![m] = TRUE]
    /\ lane' = [lane EXCEPT ![m] = "none"]
    /\ UNCHANGED <<owed, refused, aside, covered, quiet, opens, crashes>>

\* A fetch already on the wire when the link went.
Lose(m) ==
    /\ link = "down" /\ lane[m] = "wire"
    /\ waiting' = [waiting EXCEPT ![m] = TRUE]
    /\ lane' = [lane EXCEPT ![m] = "none"]
    /\ UNCHANGED <<owed, refused, aside, covered, link, bounds>>

\* An error that is neither the link's nor about the message (the store
\* refusing a write, a reply cut short): `Outcome::Interrupted`, link untouched.
Stumble(m) ==
    /\ link = "up" /\ lane[m] = "wire" /\ quiet < MaxQuiet
    /\ quiet' = quiet + 1
    /\ waiting' = [waiting EXCEPT ![m] = TRUE]
    /\ lane' = [lane EXCEPT ![m] = "none"]
    /\ UNCHANGED <<owed, refused, aside, covered, link, drops, opens, crashes>>

\* The clock passes `retry_at`.
BackoffEnds(m) ==
    /\ waiting[m]
    /\ waiting' = [waiting EXCEPT ![m] = FALSE]
    /\ UNCHANGED <<owed, refused, lane, aside, covered, link, bounds>>

\* `handle_link_transition`: the latch comes off and `Backfill::reconnected`
\* forgives every backoff.
LinkUp ==
    /\ link = "down"
    /\ link' = "up" /\ covered' = FALSE
    /\ waiting' = [m \in Msgs |-> FALSE]
    /\ UNCHANGED <<owed, refused, lane, aside, bounds>>

\* A sync pass that changed something: the latch comes off and the folder is
\* seeded. Nothing promises one ever happens.
SyncChanged ==
    /\ link = "up"
    /\ covered' = FALSE /\ lane' = Seeded
    /\ UNCHANGED <<owed, refused, aside, waiting, link, bounds>>

\* The person opens a message: `Backfill::request_now`, subject to none of the
\* policy. One already on the wire is waited for.
Open(m) ==
    /\ owed[m] /\ lane[m] # "wire" /\ opens < MaxOpens
    /\ opens' = opens + 1
    /\ lane' = [lane EXCEPT ![m] = "queued"]
    /\ UNCHANGED <<owed, refused, aside, waiting, covered, link, drops, quiet, crashes>>

\* The process dies and another starts with an empty queue and no link yet.
Crash ==
    /\ crashes < MaxCrashes
    /\ crashes' = crashes + 1
    /\ lane' = [m \in Msgs |-> "none"]
    /\ aside' = [m \in Msgs |-> FALSE]
    /\ waiting' = [m \in Msgs |-> FALSE]
    /\ covered' = FALSE /\ link' = "down"
    /\ UNCHANGED <<owed, refused, drops, quiet, opens>>

Next ==
    \/ TopUp \/ LinkUp \/ SyncChanged \/ Crash
    \/ \E m \in Msgs :
        \/ Claim(m) \/ Store(m) \/ Refuse(m) \/ Drop(m) \/ Lose(m)
        \/ Stumble(m) \/ BackoffEnds(m) \/ Open(m)

\* The engine keeps turning, clocks run, the link is retried, and a fetch
\* with nothing in its way lands. The person and the sync owe nothing.
Fairness ==
    /\ WF_vars(TopUp) /\ WF_vars(LinkUp)
    /\ \A m \in Msgs :
        /\ WF_vars(Claim(m)) /\ WF_vars(Store(m))
        /\ WF_vars(Lose(m)) /\ WF_vars(BackoffEnds(m))

Spec == Init /\ [][Next]_vars /\ Fairness

\* The engine stops asking only when nothing is left to ask for: every body
\* still owed was refused by the server, or is already queued.
CoveredIsEarned ==
    covered => \A m \in Msgs : owed[m] => refused[m] \/ lane[m] # "none"

\* ADR 0016: every body, eventually, short of the server refusing it.
EveryOwedBodyArrives ==
    \A m \in Msgs : owed[m] ~> (~owed[m] \/ refused[m])

=============================================================================
