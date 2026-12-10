# Timeline data format `rustvisor-timeline/3`

What the timeline page (`crates/rustvisor-debug/assets/timeline.html`) reads. No rvdbg
command writes it any more: `rvdbg swtrace`, which drew software trace records with it, was
removed (rustvisor-sdk 2026-12-02, its `docs/archive/trace_plan.md`). The page stays as a
template for other tools, such as an ETM/ETR exporter (rustvisor-sdk
`docs/24-freertos-can-gateway-plan.md`): put the data into
`<script id="timeline-data" type="application/json">` of the page, or serve the page with
`?data=FILE` next to it.

```json
{
  "format": "rustvisor-timeline/3",
  "title": "…", "lede": "…", "meta": […], "coverage": {…}, "footnote": "…", "resolution_ns": 50, "boundary": "…",
  "fold_ns": 10000000,
  "runs": [{
    "key": "both", "name": "…", "note": "…", "source": "run.csv",
    "t0": 26843528498275, "span": 12563988050,
    "units": [{"vm": "VM1", "core": "C0C0", "ring": "EL2 ring C0C0 + guest0 ring",
               "segs": [[0, 58250, "unknown", ""],
                        [58250, 61750, "el2", "hvc", {"vec": 5, "detail": "r0=0x00000000"}],
                        [61750, 12563986650, "el1", "app"]],
               "pending": [[6466, 6748, "SGI", {"msg": 0}]]}],
    "msgs": [[1, 0, "VM1", "VM2", 12498386900, 12498397500]],
    "unpaired": 0
  }]
}
```

- `fold_ns` (optional, top level): the page folds every stretch longer than this with no record on any
  unit (segment edges, `sent`, pending edges, IPC records; EL2, ISR and IPC blocks are never folded)
  into a narrow break labelled with its length, on the time axis and the overview. Default 10 ms
  (`10000000`), `0` turns folding off; the viewer can change it under Options. Folded time is not
  counted in the window's statistics (not as EL1, not as before START).
- Times are ns from the run's first record (`t0` is that record's raw timestamp); `span` is the
  run's length. `resolution_ns` (optional): the step the counter values move in. `boundary`
  (optional): what the block edges leave out, shown in the details box (a generic text otherwise).
- Rows are exception levels: EL1 on top, EL2 below (Pending under it only on request). The step line follows the level.
- `segs`: where the CPU is, `[start, end, level, kind, extra?]`, in time order, not overlapping:

  | level | kind | extra | drawn |
  |---|---|---|---|
  | `el1` | `app` (guest code) | | green |
  | `el1` | `isr` | `name`, `msg`, `parts` (spans inside it, `[start, end, kind]`, e.g. the `ipc-read` of the ISR that receives) | orange; parts as a thin outlined bar inside |
  | `el1` | `call` (a recorded function that is neither an ISR nor IPC, such as a driver call) | `name` (its label), `msg` | slate; labelled by `name` |
  | `el1` | `ipc-write` (guest-ipc send) / `ipc-read` (the receiving ISR: IAR, recv until empty, EOI) | `msg` | teal, filled / outlined; labelled IPC write / IPC read |
  | `el2` | how EL2 was entered: `hvc`, `IRQ` (physical interrupt), `SGI` (the guest wrote ICC_SGI1R, trapped), `notice` (FIQ from another core's EL2) | `op` (what EL2 does: `notify send`, `notice → inject`, `inject IRQ`; the block's label), `vec` (entry vector), `detail` (hvc: `r0`), `sent` (when EL2 wrote the notice carrier; drawn as a tick, links start there), `msg` | entered via HVC steel blue, else navy |
  | `unknown` | empty (before the ring's START) | | hatched |

  Without `op` an EL2 block is labelled by how it was entered (`hypercall`, `IRQ`, `SGI`).
- `pending` (optional, per unit): interrupt raised → this core enters EL2, `[start, end, source,
  extra?]`. Source `timer` (from the deadline, CVAL) or the notice carrier, `SGI 14` in a cluster or
  `IBCM` across clusters (from the sender's EL2 writing it; includes propagation, the receiver's
  exception entry and entry stub, and any time the receiver could not take it), `extra.msg` for a
  carrier of a message. Overlaps EL1 (the guest keeps running), so it is its own list; drawn as a
  thin slate-blue bar, but only when the viewer turns on Options → Pending row. By default a timer's
  pending interval is a ▼ at the deadline on the EL2 row with a line to the EL2 entry, and a
  carrier's is the horizontal part of the message link: down from the tick to the receiver's EL2
  row, then along its top to the EL2 entry. The page works out the part where the receiver was in
  EL2 (interrupts masked: the interrupt waited for that eret); it is solid on the link and striped
  in the Pending row.
- `msgs`: `[direction, sequence, from VM, to VM, IPC_SEND time, IPC_RECV time]`, one per paired
  message. Every segment and pending interval with `msg` = i belongs to message i (an `el1` piece with `cont: true`, the rest of a call that EL2 interrupted, is highlighted with it but
  the links pass over it): clicking any of
  them highlights the whole chain and lists its stages (an EL2 block with `sent` as entry → carrier
  written and carrier written → exit, an ISR with its parts, a pending interval with its waiting
  part). Without such blocks the two records are markers on the EL1 row.
- `boundary` says on the page what the source could not resolve; the software trace, for
  example, saw an EL2 block only from after the exception entry and the entry stub to before its
  exit record, the exit stub and eret, and drew those parts as EL1.
