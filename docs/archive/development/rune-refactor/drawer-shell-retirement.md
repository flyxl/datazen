# Disconnected drawer shell retirement (first slice)

The host previously supplied `ContentViewVm.ai_chat_open = false` and
`split_secondary = false` unconditionally. `ContentView::build` could construct
`DrawerState` with empty maps and no action callback only if a synthetic VM
requested it. That renderer was not the active Table/Query Detail, AI Chat, or
Redis key-properties implementation. Remove the unreachable renderer and its
flags, not the connected capabilities. All actual workspace aside order, keys,
owner checks, and the AI sidebar splitter remain on the existing paths.

## Reference test migration

- Open/close, exclusive ownership, both window sizes and palettes, and long
  value containment are checked against the live `AppState` composition in
  `tests/content_view.rs`, the existing `data_grid/query_detail/tests.rs`
  ownership tests, and `e2e/rune/query_results_layout.py` actual SQLite
  journeys. Empty results, selection, focus restoration, and tab isolation use
  real data owners. The old synthetic `content-view-ai-close` was not a mounted
  product action; the live `conn-toolbar-ai` toggle owns opening/closing AI.
- Key properties use the real Redis workbench and its tools, not the fake
  `conn-kv-key-props-sidebar` wrapper. The Redis `inspection` E2E continues to
  verify encoding and now also checks selected key contents, close-to-detail,
  no synthetic drawer, and an independent readback of actual Redis state.
- Retain the old pure drawer reference derivations and their context, result
  refusal, missing-exec, reason-word, width and value-cap assertions until the
  remaining canonical result/AI implementation can replace them. Rendering a
  test-only copy of those values never proved a connected product feature.

## Outstanding contracts (not accepted by this slice)

- React dual-query-editor split with independently focused pane is not mounted
  by the current Native host. The old empty 1pt separator / secondary label
  was not an editor. Actual per-editor Query result ownership has separate
  tests; a real split editor remains a feature task.
- The old mirror had a `resolving_origin` banner and per-reason verdicts; the
  live selected-result reason currently uses actual write capability (including
  Safe Mode and unknown origin), not that mirror's temporary state. Richer
  authoritative query-origin/result write verification and its eventual
  resolving/refusal presentation remain separate. Do not infer write authority
  from the mirror or reopen a protected result to satisfy the old rendering.
- Multi-row Table Details, typed scalar editors, shared presentation acceptance,
  and local AI result preview fidelity remain separately tracked. The original
  generic `DetailPanel` and pure drawer derivations are intentionally not
  removed by this shell slice. AI context DTO unification must not add an
  external-model data request.

This removes an unused production renderer; it is not a claim that the
remaining named parity work has been completed or that test removal is a
production-code saving.
