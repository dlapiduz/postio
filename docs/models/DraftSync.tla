------------------------------ MODULE DraftSync ------------------------------
(***************************************************************************)
(* Keeping the server's Drafts folder in step with one local draft:        *)
(* `postio-sync::drafts` (`resolve_save`, `save`, `remove`), the           *)
(* `DraftRepository` calls that queue its work (`save_and_sync`,           *)
(* `discard`, `replace_server_copy`), and the hand-over of `send.rs`       *)
(* (`confirm_sent_copy`).                                                  *)
(*                                                                         *)
(* One action per durable write or wire exchange, in the order the code    *)
(* makes them. The queue row stays pending while the drainer works on it,  *)
(* so a process that dies between two writes re-runs the step from the     *)
(* top and re-reads the draft (`previous` is whatever the row names then). *)
(*                                                                         *)
(* Not modelled: a server without UIDPLUS (an append that is not located); *)
(* a renumbered Drafts mailbox; permanent refusals (`Failed` drops the     *)
(* row, the local text stays and the next save queues again); attachments; *)
(* two drainers (the drain is serial per account); the local row the sync  *)
(* pass would drop when another client deletes the copy. Copies are        *)
(* distinct once the server has numbered them; a sync pass only ever adds  *)
(* foreign mail rows to the folder list, it never writes the draft, so it  *)
(* cannot put older server text over newer local text.                     *)
(*                                                                         *)
(* Guards are what the properties rest on. Those set TRUE in the .cfg are  *)
(* built. FindsLandedAppend is not (see FINDINGS), and with it FALSE       *)
(* NothingLost fails, so NothingLost is left out of the .cfg's list.       *)
(*                                                                         *)
(* FINDINGS                                                                *)
(*  FindsLandedAppend, not built: an append that was interrupted, or a     *)
(*   crash before the copy is recorded, may have landed; the retry appends *)
(*   again.                                                                *)
(*  Built since this model was written, each missing at first:             *)
(*  RemovesOrphanOnDiscard: a discard while an upload is on the wire left  *)
(*   the copy just appended abandoned.                                     *)
(*  PreviousRemovalDurable: the replaced (or orphaned) copy's id lived     *)
(*   only in memory until `remove`; a crash there, or a failed removal,    *)
(*   left it on the server for good. It is now queued in the write that    *)
(*   records the new copy, then tried at once.                             *)
(*  SendRemovalDurable: `send.rs` deleted the draft row, then removed its  *)
(*   Drafts copy best-effort. `discard` now queues the removal with the    *)
(*   delete, then it is tried at once.                                     *)
(* A removal tried at once that succeeds is settled; the model leaves it   *)
(* queued, and its second run finds the copy gone.                         *)
(*                                                                         *)
(*   java -cp tla2tools.jar tlc2.TLC -config DraftSync.cfg DraftSync.tla   *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    MaxSaves,       \* versions of the text the person saves
    MaxCopies,      \* copies the server may ever hold
    MaxCrashes,     \* times the process dies
    MaxFaults,      \* wire exchanges that fail, or are cut off
    MaxOthers,      \* copies another client deletes
    MaxSyncs,       \* sync passes over the Drafts folder
    AppendBeforeRemove,     \* `save`: append, then remove the old copy
    SaveKeepsIdentity,      \* `DraftRepository::save` never clears the server copy it was not told of
    RowsSettleOnlyTheirs,   \* a step settles the rows it took, not rows queued while it ran
    DiscardQueuesRemoval,   \* `discard` queues `DiscardDraft` naming the copy
    ClearsStray,            \* `set_server_copy` deletes a row a sync pass made for the copy
    RemovesOrphanOnDiscard, \* `save` removes the copy it appended when the draft is gone
    PreviousRemovalDurable, \* the replaced or orphaned copy is queued for removal in the write that records
    FindsLandedAppend,      \* a retry finds an append that landed without being recorded
    SendRemovalDurable      \* the sent draft's Drafts copy is queued for removal in the delete

VARIABLES
    \* The store.
    draft,      \* "live", "discarded" or "sent"
    ver,        \* the newest text saved
    rid,        \* drafts.remote_id: the copy the row names, 0 for none
    rows,       \* pending SaveDraft rows, not yet taken by a step
    dq,         \* pending DiscardDraft rows, each carrying its copy
    sendq,      \* a Send row is queued
    \* The drainer; lost when the process dies.
    pc, step, jver, jprev, got, jc,
    \* The server and the folder list a sync pass keeps.
    srv, nextId, snap, snapOk, local,
    \* Bookkeeping for the properties.
    lost,       \* copies that landed and that nothing remembers
    forgot,     \* replaced copies whose removal nothing remembers
    interfered, \* another client deleted a copy
    crashes, faults, others, syncs

vars == <<draft, ver, rid, rows, dq, sendq, pc, step, jver, jprev, got, jc,
          srv, nextId, snap, snapOk, local, lost, forgot, interfered,
          crashes, faults, others, syncs>>

Copies == 1..MaxCopies
Del(c) == IF c = 0 THEN srv ELSE [srv EXCEPT ![c] = 0]
Present == {c \in Copies : srv[c] # 0}
Known == Present \ (lost \cup forgot)
Quiet == /\ pc = "idle" /\ rows = 0 /\ step = 0 /\ dq = {}
         /\ ~(sendq /\ draft = "live")
Stepping == pc \in {"resolved", "rd", "appended", "recorded", "settling", "orphan"}

TypeOK ==
    /\ draft \in {"live", "discarded", "sent"}
    /\ ver \in 1..MaxSaves /\ rid \in 0..MaxCopies
    /\ rows \in 0..MaxSaves /\ step \in 0..MaxSaves
    /\ dq \subseteq Copies /\ sendq \in BOOLEAN
    /\ srv \in [Copies -> 0..MaxSaves] /\ nextId \in 1..(MaxCopies + 1)
    /\ lost \subseteq Copies /\ forgot \subseteq Copies /\ local \subseteq Copies

Init ==
    /\ draft = "live" /\ ver = 1 /\ rid = 0 /\ rows = 1 /\ dq = {} /\ sendq = FALSE
    /\ pc = "idle" /\ step = 0 /\ jver = 0 /\ jprev = 0 /\ got = 0 /\ jc = 0
    /\ srv = [c \in Copies |-> 0] /\ nextId = 1
    /\ snap = {} /\ snapOk = FALSE /\ local = {}
    /\ lost = {} /\ forgot = {} /\ interfered = FALSE
    /\ crashes = 0 /\ faults = 0 /\ others = 0 /\ syncs = 0

Drainer == <<pc, step, jver, jprev, got, jc>>
Store == <<draft, ver, rid, rows, dq, sendq>>
Server == <<srv, nextId>>
View == <<snap, snapOk, local>>
Ghost == <<lost, forgot, interfered>>
Counts == <<crashes, faults, others, syncs>>

-----------------------------------------------------------------------------
(* The person. *)

\* `DraftRepository::save_and_sync`: the text and its queue row in one write.
SaveLocal ==
    /\ draft = "live" /\ ~sendq /\ ver < MaxSaves
    /\ ver' = ver + 1 /\ rows' = rows + 1
    /\ rid' = IF SaveKeepsIdentity THEN rid ELSE 0
    /\ UNCHANGED <<draft, dq, sendq, Drainer, Server, View, Ghost, Counts>>

\* `DraftRepository::discard`: the row goes, a DiscardDraft naming the copy is queued.
DiscardLocal ==
    /\ draft = "live" /\ ~sendq
    /\ draft' = "discarded" /\ rid' = 0
    /\ dq' = IF DiscardQueuesRemoval /\ rid # 0 THEN dq \cup {rid} ELSE dq
    /\ UNCHANGED <<ver, rows, sendq, Drainer, Server, View, Ghost, Counts>>

\* `DraftRepository::queue_send`.
QueueSend ==
    /\ draft = "live" /\ ~sendq
    /\ sendq' = TRUE
    /\ UNCHANGED <<draft, ver, rid, rows, dq, Drainer, Server, View, Ghost, Counts>>

-----------------------------------------------------------------------------
(* The drainer: a SaveDraft step (`drafts::resolve_save`, `save`). *)

\* All pending saves fold into one step; the draft is read as it is now.
BeginSave ==
    /\ pc = "idle" /\ rows > 0
    /\ \/ /\ draft = "live"
          /\ pc' = "resolved" /\ step' = rows /\ rows' = 0
          /\ jver' = ver /\ jprev' = rid
       \/ /\ draft # "live"            \* Obsolete: the draft is gone
          /\ rows' = 0 /\ UNCHANGED <<pc, step, jver, jprev>>
    /\ UNCHANGED <<draft, ver, rid, dq, sendq, got, jc, Server, View, Ghost, Counts>>

\* The order the code does not have, kept so the guard can be turned off.
RemoveFirst ==
    /\ ~AppendBeforeRemove /\ pc = "resolved"
    /\ srv' = Del(jprev) /\ pc' = "rd"
    /\ UNCHANGED <<Store, step, jver, jprev, got, jc, nextId, View, Ghost, Counts>>

CanAppend == (pc = "resolved" /\ AppendBeforeRemove) \/ pc = "rd"

\* `backend.append`, accepted and located.
Append ==
    /\ CanAppend /\ nextId <= MaxCopies
    /\ srv' = [srv EXCEPT ![nextId] = jver] /\ got' = nextId /\ nextId' = nextId + 1
    /\ pc' = "appended"
    /\ UNCHANGED <<Store, step, jver, jprev, jc, View, Ghost, Counts>>

\* `backend.append` refused or cut off: the step retries, and the copy may or may not exist.
AppendFails ==
    /\ CanAppend /\ faults < MaxFaults /\ nextId <= MaxCopies
    /\ \E landed \in BOOLEAN :
         /\ srv' = IF landed /\ ~FindsLandedAppend
                   THEN [srv EXCEPT ![nextId] = jver] ELSE srv
         /\ nextId' = IF landed THEN nextId + 1 ELSE nextId
         /\ lost' = IF landed /\ ~FindsLandedAppend THEN lost \cup {nextId} ELSE lost
    /\ rows' = rows + step /\ step' = 0 /\ pc' = "idle"
    /\ faults' = faults + 1
    /\ UNCHANGED <<draft, ver, rid, dq, sendq, jver, jprev, got, jc, View,
                   forgot, interfered, crashes, others, syncs>>

\* `DraftRepository::replace_server_copy`: the row names the new copy, in one write; a draft
\* that is gone makes the step `Obsolete`.
Record ==
    /\ pc = "appended"
    /\ IF draft = "live"
       THEN /\ rid' = got
            /\ local' = IF ClearsStray THEN local \ {got} ELSE local
            /\ dq' = IF PreviousRemovalDurable /\ jprev # 0 THEN dq \cup {jprev} ELSE dq
            /\ pc' = "recorded"
       ELSE /\ pc' = IF RemovesOrphanOnDiscard THEN "orphan" ELSE "settling"
            /\ dq' = IF PreviousRemovalDurable /\ RemovesOrphanOnDiscard THEN dq \cup {got} ELSE dq
            /\ UNCHANGED <<rid, local>>
    /\ UNCHANGED <<draft, ver, rows, sendq, step, jver, jprev, got, jc, Server,
                   snap, snapOk, Ghost, Counts>>

\* `remove` of the copy `save` just appended, when the draft was found gone.
OrphanRemove ==
    /\ pc = "orphan"
    /\ \/ /\ srv' = Del(got) /\ pc' = "settling"
          /\ UNCHANGED <<lost, faults>>
       \/ /\ faults < MaxFaults
          /\ pc' = "settling" /\ faults' = faults + 1
          /\ lost' = IF PreviousRemovalDurable THEN lost ELSE lost \cup {got}
          /\ UNCHANGED srv
    /\ UNCHANGED <<Store, step, jver, jprev, got, jc, nextId, View, forgot, interfered,
                   crashes, others, syncs>>

\* `remove(previous)`: store `\Deleted`, expunge. A failure settles `Applied`; as built before
\* PreviousRemovalDurable, nothing queued the removal again.
RemovePrevious ==
    /\ pc = "recorded"
    /\ \/ /\ srv' = Del(jprev) /\ pc' = "settling"
          /\ UNCHANGED <<forgot, faults>>
       \/ /\ jprev # 0 /\ faults < MaxFaults
          /\ pc' = "settling" /\ faults' = faults + 1
          /\ forgot' = IF PreviousRemovalDurable THEN forgot ELSE forgot \cup {jprev}
          /\ UNCHANGED srv
    /\ UNCHANGED <<Store, step, jver, jprev, got, jc, nextId, View, lost, interfered,
                   crashes, others, syncs>>

\* `drain::settle`: `Applied` or `Obsolete` marks the rows the step took done.
Settle ==
    /\ pc = "settling"
    /\ rows' = IF RowsSettleOnlyTheirs THEN rows ELSE 0
    /\ step' = 0 /\ pc' = "idle"
    /\ UNCHANGED <<draft, ver, rid, dq, sendq, jver, jprev, got, jc, Server, View, Ghost, Counts>>

-----------------------------------------------------------------------------
(* The drainer: a DiscardDraft step (`resolve_discard`, `run`). *)

DiscardBegin ==
    /\ pc = "idle" /\ dq # {}
    /\ \E c \in dq : jc' = c
    /\ pc' = "dremove"
    /\ UNCHANGED <<Store, step, jver, jprev, got, Server, View, Ghost, Counts>>

DiscardRemove ==
    /\ pc = "dremove"
    /\ \/ srv' = Del(jc) /\ pc' = "dsettle" /\ UNCHANGED faults
       \/ faults < MaxFaults /\ pc' = "idle" /\ faults' = faults + 1 /\ UNCHANGED srv
    /\ UNCHANGED <<Store, step, jver, jprev, got, jc, nextId, View, Ghost,
                   crashes, others, syncs>>

DiscardSettle ==
    /\ pc = "dsettle"
    /\ dq' = dq \ {jc} /\ pc' = "idle"
    /\ UNCHANGED <<draft, ver, rid, rows, sendq, step, jver, jprev, got, jc,
                   Server, View, Ghost, Counts>>

-----------------------------------------------------------------------------
(* The drainer: the Drafts hand-over of a Send step (`send.rs`). *)

\* `resolve`: the copy is read before the row it names is deleted.
SendResolve ==
    /\ pc = "idle" /\ sendq /\ rows = 0 /\ draft = "live"
    /\ jc' = rid /\ pc' = "sresolved"
    /\ UNCHANGED <<Store, step, jver, jprev, got, Server, View, Ghost, Counts>>

\* `DraftRepository::discard` after the submission is accepted (a bare `delete` before
\* SendRemovalDurable).
SendDelete ==
    /\ pc = "sresolved"
    /\ draft' = "sent" /\ sendq' = FALSE /\ rid' = 0
    /\ dq' = IF SendRemovalDurable /\ jc # 0 THEN dq \cup {jc} ELSE dq
    /\ pc' = "sdeleted"
    /\ UNCHANGED <<ver, rows, step, jver, jprev, got, jc, Server, View, Ghost, Counts>>

\* The removal tried at once (`drafts::remove_now`).
SendRemove ==
    /\ pc = "sdeleted"
    /\ \/ srv' = Del(jc) /\ UNCHANGED faults
       \/ faults < MaxFaults /\ faults' = faults + 1 /\ UNCHANGED srv
    /\ pc' = "idle"
    /\ UNCHANGED <<Store, step, jver, jprev, got, jc, nextId, View, Ghost,
                   crashes, others, syncs>>

-----------------------------------------------------------------------------
(* The world. *)

\* The process dies: the step's rows are pending again.
Crash ==
    /\ crashes < MaxCrashes /\ pc # "idle"
    /\ crashes' = crashes + 1
    /\ pc' = "idle" /\ step' = 0
    /\ rows' = IF Stepping THEN rows + step ELSE rows
    /\ IF pc = "appended" \/ (pc = "orphan" /\ ~PreviousRemovalDurable)
       THEN IF FindsLandedAppend
            THEN srv' = Del(got) /\ lost' = lost
            ELSE srv' = srv /\ lost' = lost \cup {got}
       ELSE srv' = srv /\ lost' = lost
    /\ forgot' = IF pc = "recorded" /\ ~PreviousRemovalDurable /\ jprev # 0
                 THEN forgot \cup {jprev} ELSE forgot
    /\ UNCHANGED <<draft, ver, rid, dq, sendq, jver, jprev, got, jc, nextId, View,
                   interfered, faults, others, syncs>>

\* Another mail client expunges a copy.
OtherDeletes ==
    /\ others < MaxOthers /\ Present # {}
    /\ \E c \in Present : srv' = Del(c)
    /\ interfered' = TRUE /\ others' = others + 1
    /\ UNCHANGED <<Store, Drainer, nextId, View, lost, forgot, crashes, faults, syncs>>

\* A sync pass reads the folder, then applies what it read, possibly later.
SyncRead ==
    /\ syncs < MaxSyncs /\ ~snapOk
    /\ snap' = Present /\ snapOk' = TRUE /\ syncs' = syncs + 1
    /\ UNCHANGED <<Store, Drainer, Server, local, Ghost, crashes, faults, others>>

\* `upsert_batch` refuses the copy the draft names; any other copy is a foreign row.
SyncApply ==
    /\ snapOk
    /\ local' = snap \ {rid} /\ snapOk' = FALSE
    /\ UNCHANGED <<Store, Drainer, Server, snap, Ghost, Counts>>

Next ==
    \/ SaveLocal \/ DiscardLocal \/ QueueSend
    \/ BeginSave \/ RemoveFirst \/ Append \/ AppendFails \/ Record \/ OrphanRemove
    \/ RemovePrevious \/ Settle
    \/ DiscardBegin \/ DiscardRemove \/ DiscardSettle
    \/ SendResolve \/ SendDelete \/ SendRemove
    \/ Crash \/ OtherDeletes \/ SyncRead \/ SyncApply

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
(* Properties *)

\* ADR-less promise in `drafts.rs`: append first, so a failed append loses nothing.
LiveDraftNeverUncopied ==
    (draft = "live" /\ rid # 0 /\ ~interfered) => srv[rid] # 0

\* The copy the draft names is never also a foreign row (#51).
OwnCopyNeverForeign == rid = 0 \/ rid \notin local

\* A save made while an upload was on the wire is uploaded too.
AtRestLatest ==
    (Quiet /\ draft = "live" /\ ~interfered) => (rid # 0 /\ srv[rid] = ver)

AtRestOneCopy ==
    (Quiet /\ draft = "live" /\ ~interfered) => Known = {rid}

NoCopyAfterDiscard == (Quiet /\ draft = "discarded") => Known = {}

NoCopyAfterSend == (Quiet /\ draft = "sent") => Known = {}

NothingForgotten == forgot = {}

NothingLost == lost = {}

=============================================================================
