# Linux Native SQL editor: reviewed Rune soft-wrap patch

The Debian build at Rune pin `2e4999f67064dd351e504bbdaaf71f0b601e2114`
verifies and applies the reviewed delta to the local checkout, then builds
with the `native-query-soft-wrap` Cargo feature.

The CodeEditor candidate at Rune pin `f80b6982dee46f375e208f601c5f97de2000d3cb`
builds from a clean upstream checkout using Rune's own soft wrap. The patch
and verifier remain available for the previous pin until the candidate passes
desktop acceptance on macOS, Windows and Linux.

The patch reconstructs provider tree
`7e875f70b6459af116024529fd84d047ec2ca33d`: the trace-free review revision
`9de3df28e0af39cbbc7984a85f37185c3d6bb49c` plus restoration of the stock
debug-only guard on handler diagnostics for the normal optimized package.
Neither review identity is a remote fetch requirement. The upstream MIT license, © Anomaly 2026, is
retained unmodified in the submodule. Patch/license digests and both provider
states are pinned by `packaging/native/prepare-rune-soft-wrap.sh`.

Use a fresh, initialized submodule checkout for the package:
```sh
git submodule update --init --recursive
bash packaging/native/build-deb.sh release
```
Staging intentionally changes only the **local submodule index and worktree**;
the host's recorded Gitlink stays at the upstream base. If your provider
checkout already has work, use a separate fresh checkout: the stage script
refuses unexpected staged, unstaged, untracked or wrong-base content rather
than resetting it. Staging twice is safe. Cargo only verifies the staged
input and does not modify it. There are no environment-variable opt-ins in the
production build. An explicit test-only Cargo feature adds geometry witnesses
to the Rust fixture build; the Linux package never enables it.

Focused Linux acceptance for the previous pin after staging:
```sh
cargo test --locked -p datazen-rune-host --features native-query-soft-wrap --test editor_soft_wrap_settings
cargo test --locked -p datazen-ui --features native-query-soft-wrap-test-witness --test query_wrap_preview
```
Exercise the installed package separately, without the witness, including
resize, selection, switching two drafts, default ON, live OFF and persisted
OFF after restart. Rune-dispatched synthetic IME is distinct from a real
desktop IME session.
