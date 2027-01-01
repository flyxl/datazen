# Local AI snapshot ownership and shared DTO

The Rune AI panel now uses the existing `datazen-ui-api` chat context and
preview cell types, without a UI-local JSON value mirror. The old public UI
import path is a re-export of the same type. Unchanged host snapshots no
longer clone the previous, current and next previews on every poll; compare
exact host observations before replacing fields, and retain the user's removed
chips until the corresponding host value really changes.

The local query preview is bounded (20 visible columns, 5 visible rows, 500
characters per cell) and anchored to the selected query editor's actual
connection/database result owner. The existing failure-owner guard uses that
same check. Explicit SQL NULL provenance is kept; legacy result display
strings remain strings even when they resemble numbers, booleans, or JSON.
Missing cells or uncertain empty values do not become fabricated NULLs or
empty strings. An incomplete bounded row projection exposes only its known
headers, not a shifted or invented row. A completed exact artifact provides
a count; a real observed zero-row completion can also establish zero.
Truncated or unobserved counts remain absent. Elapsed time comes only from
the accepted result's execution statistics. A mismatched or failed result
cannot supply stale rows. The explicit demo workspace can still preview
actual fixture cells, without native metadata or a fabricated lease.

Terminal failure context currently uses the localized observed classification,
not the raw driver diagnostic. Detailed redacted diagnostics and a blank
editor's prior-result SQL fallback remain separate parity work until a safe
shared local projection is available; do not assume every executed SQL string
or diagnostic was redacted. Native `NativeAiChatRequest` is unchanged and
still does **not** attach `auto_context`. Do not enable external transmission
by treating removal of a local DTO mirror as permission to send query data.

The regression plan combines typed state/owner tests, the existing AI chip
removal tests, and an actual SQLite query with a disposable loopback-only
profile that checks result chip removal/stability/refresh, new-editor
isolation, terminal error chip, independent DB bytes, and **zero** provider
requests. The existing pure fake-drawer context reference is only retired
when the remaining real contracts are accepted. Source changes needed to
establish the actual proof are functional costs, not a claim of net reduction
from moving or deleting test code.
