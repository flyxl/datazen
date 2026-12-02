# DataZen ER layout core

A pure Rust independent implementation for a deliberately bounded subset of
Eclipse ELK Layered for DataZen ER. No Eclipse code, dependency, Java runtime or
JavaScript engine is included here. The same public graph representation is
used by Rust Native and a separate WebAssembly transport.

## Supported profile

- Flat, directed graphs; at most 512 positive finite node rectangles, 4,096
  positive-weight edges, 256 optional ports per node, up to 16,384 dummy vertices per connected
  component, and at most 1,024 modeled entries in any one rank.
- Right or Down; optional fixed source Right/Bottom and target Left/Top
  ports with absolute offsets. Unknown ports, input options, non-finite
  dimensions and unsupported sides are rejected, not silently guessed.
- Per-component greedy weighted cycle breaking; input edge identities and
  directions are preserved in the result. Parallel weights combine only for
  ranking and crossing. Self loops do not affect node ranking.
- Feasible longest-path seed and cut pivots minimizing weighted integral edge
  span (the network-simplex objective); not an exact copy of ELK's feasible-tree
  pivot order. No unbounded rank allocations.
- Long-edge dummy vertices, alternating weighted barycenter layer sweeps, and
  best observed explicit crossing score; then four mirrored median alignment
  and block-compaction passes, inspired by Brandes–Köpf.
- Same-direction components packed in deterministic cross-axis strips,
  orthogonal polylines and fixed-port anchoring. Route approximation and
  unsupported geometries are documented by the router.
- The immutable output contains canonical stable-ID positions and full
  polylines. Drag pins are a consumer concern and are not silent core options.

This is **not yet verified as coordinate-compatible** with the official
Eclipse ELK Layered default. Exact reference compatibility requires pinned
ELK 0.12.0 oracle comparisons for ranks, components, port routing, cycles,
parallel/composite and long relations. ELK's options for compounds, edge
labels, general port constraints, alternate heuristics and interactive model
ordering are deliberately absent. Mismatching fixtures must be reported, not
filtered out.

## Reference and provenance

Algorithmic phase contracts: [official Eclipse ELK Layered
reference](https://eclipse.dev/elk/reference/algorithms/org-eclipse-elk-layered.html)
and [official phase overview](https://eclipse.dev/elk/blog/posts/2025/25-08-21-layered.html).
The implementations here are independently written from public algorithmic
descriptions; the upstream source license is not used to incorporate code.
