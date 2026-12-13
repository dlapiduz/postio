------------------------------ MODULE BlobStore ------------------------------
(***************************************************************************)
(* One attachment's bytes in the content-addressed blob store (ADR 0017,   *)
(* ADR 0020) and the rows that name them. The same bytes are one file      *)
(* whoever holds them: an old message that already has them, a message     *)
(* downloading them now, and a draft the person attaches them to.          *)
(*                                                                         *)
(* A writer stores the bytes and then writes its row. Eviction             *)
(* (`BlobStore::evict_to_fit`) and the orphan sweep (`collect_garbage`)    *)
(* run beside the writers, from tasks of their own, and the process can    *)
(* die between any two steps. "draft" stands for every row eviction may    *)
(* not clear: a draft's attachment, a cross-account move's raw source.     *)
(*                                                                         *)
(* The four guards are what the invariants rest on. Set one to FALSE and   *)
(* TLC shows the row left naming bytes that are gone.                      *)
(*                                                                         *)
(*   java -cp tla2tools.jar tlc2.TLC -config BlobStore.cfg BlobStore.tla   *)
(*                                                                         *)
(* Assumed: the grace period (an hour) outlasts a writer's gap between     *)
(* storing and naming, one sweep, and the eviction of one blob.            *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    MaxCrashes,
    RowsBeforeBytes,        \* eviction clears the rows, then removes the file
    EvictionSparesDrafts,   \* eviction leaves bytes a draft names, and the draft's row
    PutRenewsTheBlob,       \* storing bytes already on disk makes the file young again
    EvictionKeepsTheGrace   \* eviction, like the sweep, leaves a file inside the grace period

Mail == {"old", "new"}
Writers == {"new", "draft"}
Rows == {"old", "new", "draft"}

VARIABLES
    file,       \* the blob is on disk
    aged,       \* its mtime is older than the grace period
    names,      \* the row carries the blob's id
    full,       \* body_state = 'full'
    wr,         \* each writer: "idle", "put" (bytes stored, row not written) or "done"
    ev,         \* eviction: "idle", "taken" (candidates read), "forgot" or "removed"
    gc,         \* the sweep: "idle" or "listed" (referenced ids read)
    gcSaw,      \* whether that reading had any row naming the blob
    crashes

vars == <<file, aged, names, full, wr, ev, gc, gcSaw, crashes>>

TypeOK ==
    /\ file \in BOOLEAN /\ aged \in BOOLEAN /\ gcSaw \in BOOLEAN
    /\ names \in [Rows -> BOOLEAN]
    /\ full \in [Mail -> BOOLEAN]
    /\ wr \in [Writers -> {"idle", "put", "done"}]
    /\ ev \in {"idle", "taken", "forgot", "removed"}
    /\ gc \in {"idle", "listed"}
    /\ crashes \in 0..MaxCrashes

Init ==
    /\ file = TRUE /\ aged = FALSE /\ gcSaw = FALSE
    /\ names = [r \in Rows |-> r = "old"]
    /\ full = [m \in Mail |-> m = "old"]
    /\ wr = [w \in Writers |-> "idle"]
    /\ ev = "idle" /\ gc = "idle" /\ crashes = 0

\* `BlobWriter::finish`: publishes the file, or finds it already there.
Put(w) ==
    /\ wr[w] = "idle"
    /\ wr' = [wr EXCEPT ![w] = "put"]
    /\ file' = TRUE
    /\ aged' = IF file /\ ~PutRenewsTheBlob THEN aged ELSE FALSE
    /\ UNCHANGED <<names, full, ev, gc, gcSaw, crashes>>

\* `set_attachment_blob` and the commit point, or the draft's save.
Name(w) ==
    /\ wr[w] = "put"
    /\ wr' = [wr EXCEPT ![w] = "done"]
    /\ names' = [names EXCEPT ![w] = TRUE]
    /\ full' = IF w = "new" THEN [full EXCEPT !["new"] = TRUE] ELSE full
    /\ UNCHANGED <<file, aged, ev, gc, gcSaw, crashes>>

\* A sync pass deletes the old message's row.
Expunge ==
    /\ names["old"]
    /\ names' = [names EXCEPT !["old"] = FALSE]
    /\ full' = [full EXCEPT !["old"] = FALSE]
    /\ UNCHANGED <<file, aged, wr, ev, gc, gcSaw, crashes>>

\* The grace period runs out. See "Assumed" above for when it cannot.
Age ==
    /\ file /\ ~aged
    /\ \A w \in Writers : wr[w] # "put"
    /\ gc = "idle" /\ ev \notin {"forgot", "removed"}
    /\ aged' = TRUE
    /\ UNCHANGED <<file, names, full, wr, ev, gc, gcSaw, crashes>>

\* `evictable`: a blob a message row names is a candidate.
EvTake ==
    /\ ev = "idle" /\ \E m \in Mail : names[m]
    /\ ev' = "taken"
    /\ UNCHANGED <<file, aged, names, full, wr, gc, gcSaw, crashes>>

Forgotten ==
    [r \in Rows |-> IF r \in Mail \/ ~EvictionSparesDrafts THEN FALSE ELSE names[r]]

Young == EvictionKeepsTheGrace /\ ~aged

EvFirst ==
    /\ ev = "taken"
    /\ IF Young \/ (EvictionSparesDrafts /\ names["draft"])
          THEN ev' = "idle" /\ UNCHANGED <<file, names, full>>
          ELSE IF RowsBeforeBytes
                  THEN /\ ev' = "forgot" /\ names' = Forgotten
                       /\ full' = [m \in Mail |-> FALSE] /\ UNCHANGED file
                  ELSE ev' = "removed" /\ file' = FALSE /\ UNCHANGED <<names, full>>
    /\ UNCHANGED <<aged, wr, gc, gcSaw, crashes>>

EvSecond ==
    /\ \/ /\ ev = "forgot"
          \* A writer that stored these bytes since the rows were cleared made the file young.
          /\ file' = IF Young THEN file ELSE FALSE
          /\ UNCHANGED <<names, full>>
       \/ /\ ev = "removed"
          /\ names' = Forgotten /\ full' = [m \in Mail |-> FALSE]
          /\ UNCHANGED file
    /\ ev' = "idle"
    /\ UNCHANGED <<aged, wr, gc, gcSaw, crashes>>

\* `collect_garbage` reads every referenced id once, then walks the files.
GcList ==
    /\ gc = "idle"
    /\ gc' = "listed" /\ gcSaw' = \E r \in Rows : names[r]
    /\ UNCHANGED <<file, aged, names, full, wr, ev, crashes>>

GcSweep ==
    /\ gc = "listed"
    /\ gc' = "idle"
    /\ file' = IF ~gcSaw /\ aged THEN FALSE ELSE file
    /\ UNCHANGED <<aged, names, full, wr, ev, gcSaw, crashes>>

\* The process dies: unfinished work is forgotten, the store is as it was left.
Crash ==
    /\ crashes < MaxCrashes
    /\ crashes' = crashes + 1
    /\ wr' = [w \in Writers |-> IF wr[w] = "put" THEN "idle" ELSE wr[w]]
    /\ ev' = "idle" /\ gc' = "idle"
    /\ UNCHANGED <<file, aged, names, full, gcSaw>>

Next ==
    \/ Expunge \/ Age \/ EvTake \/ EvFirst \/ EvSecond \/ GcList \/ GcSweep \/ Crash
    \/ \E w \in Writers : Put(w) \/ Name(w)

Spec == Init /\ [][Next]_vars

\* Opening an attachment whose row carries a blob id finds its bytes. A row
\* naming a missing file is never fetched again: it reads as local.
NoRowNamesMissingBytes ==
    \A r \in Rows : names[r] => file

\* ADR 0017: `full` means every part is local.
FullIsLocal ==
    \A m \in Mail : full[m] => names[m]

\* ADR 0017: the budget never takes a draft's bytes.
DraftsKeepTheirBytes ==
    [][names["draft"] => names'["draft"]]_vars

=============================================================================
