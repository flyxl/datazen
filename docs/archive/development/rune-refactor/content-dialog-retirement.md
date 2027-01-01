# Connection dialog migration shell retirement

## Scope

The deleted `views/content_view_dialogs.rs` was the temporary T223 mount. Its
`ContentViewVm::from_host` supplied `None` for `dialogs_vm`; even an injected
fixture had a no-op action callback. There was no real second production
owner. Retiring it also removes the zero-size `content-view-dialogs` slot.
No real form, command, capability, attachment, configuration, or database
routing is replaced by a fake completion. The original React reference is
`packages/frontend/src/windows/connection/ContentViewDialogs.tsx`;
the real Native owners are:

| React journey | Rune production owner | Existing real runtime probes |
| --- | --- | --- |
| Export table/query | `views/modals.rs` calls `navigator::native_batch_export::single` and `data_grid::native_export`; `views/workspace.rs` mounts query export | `test_navigator_table_export_standard`, `test_csv_export_matches_sqlite_and_cancel_writes_nothing`, `test_table_export_writes_loaded_rows_and_reports_destination_failure` |
| Batch export | `views/modals.rs` calls `navigator::native_batch_export::mount`; real typed selection and host job | New `test_native_batch_export_selects_exact_multiple_tables_and_never_clobbers` in `e2e/rune/navigator_batch_export.py` |
| Import table | `views/modals.rs` calls `native_table_import::mount`; actual parsed mapping and job/poll | `test_native_csv_import_reviews_cancels_and_appends_real_sqlite_rows` |
| Execute SQL file | `views/connection_page.rs` calls `app::native_workspace_sql_file::mount`; typed ExecuteSqlFileHostPort | `test_postgres_workspace_sql_file_light` |
| Create database / schema | `views/modals.rs` calls `native_admin_create::mount` using `components/admin::AdminCreateDialog` | `test_postgresql_native_create_database_root_dialog_lifecycle`, `test_postgresql_native_create_schema_database_dialog_lifecycle` |
| Create user / grant | `views/modals.rs` calls `native_create_user::mount`; real worker results and native grant/skip | `test_postgresql_native_create_user_root_dialog_lifecycle` |

The unused shell had tests for all seven fake flags opening simultaneously,
a synthesized database fallback, and invented `CloseExport`, `CloseImport`
and `UserCreated` actions. These are not a contract of the owned Native
dialogs. They are replaced by actual application absence checks (both sizes
and themes, disconnected and explicit demo table), cancellation/no-command
checks on the real import form, real export submit/close intent, and
real create-user submit without a fake created result. Existing real component
geometry, focus, validation, state transitions and host routing probes remain.
The source guard only establishes the real mount wiring; it is not E2E.

The existing WebAdapter capabilities are not changed and the retired slot
did not provide any of the missing Web host ports. This is removal of a dead
migration form, not new Web feature support or blanket parity certification.
Likewise, the React post-create-user privilege panel vs Native grant/skip
journey is a pre-existing comparison item, not a behavior proven by this
deletion.

## Verification status

- Independent changed-file production count: 1,340 → 935 (-405 real
  nonblank/noncomment production Rust lines; integration test and documentation
  lines excluded). Not a whole-project count. Source parsing and `git diff
  --check` passed.
- New exact round 289 mounted SQLite batch export probe has exposed a genuine
  safety issue: picker cancellation restores the form; submitting a synthetic
  occupied ZIP returns "Export completed". The host's `publish` directly
  renames the staged file to the requested name. The failure is retained,
  not marked as product acceptance or silently weakened. The atomic
  no-clobber correction and full database/readback recheck are a separate
  donor. The removal of this unused shell must not be advertised as full
  dialog acceptance until the appropriate real tests pass on the same build.
- No new Native/WASM compile, mounted unit tests, or full screenshot parity
  inference in this source-only donor. Use the root's next isolated integrated
  build and existing real runtime journeys.


## Follow-up: database/schema wrappers

After retiring T223, the only remaining Rust consumers of
`views/create_database_dialog.rs` and `views/create_schema_dialog.rs` were
their parallel isolated wrapper tests. Real Native create calls always use
`native_admin_create::config` and the common `AdminCreateDialog`. Deleting
these wrappers removes another 259 production lines (591 → 332 in the changed
files), not test movement.

The meaningful old assertions now live on the real implementation:

- real native command, profile/database pin, translated title/name label,
  literal placeholder, field labels and no-close-while-running configuration:
  `native_admin_create::closed_dialog_tests::actual_database_and_schema_configs_pin_their_real_commands_and_words`;
- blank/retry error preservation, successful/failed result, reset and no
  invented creation: the primary common form state tests and
  `actual_shared_form_rejects_blank_retry_without_erasing_the_existing_error`;
- Enter and exact trimmed request/target, disabled in-flight button and
  success-only closure: `actual_shared_name_enter_submits_trimmed_target_and_never_fakes_creation`;
- cancel/header close, copyable error, focus, footers, both command variants
  in 960×640 and 1440×816 and both palettes:
  `admin_create_dialog.rs` and `actual_db_and_schema_dialog_visible_geometry_fits_both_windows_and_palettes`.
  The original fake wrapper-specific keys are intentionally not reintroduced.
- Real mounted PostgreSQL create/database and create/schema lifecycle tests
  remain unchanged. The UI/host integration and real journeys must run
  on the next integrated product, rather than treating source audit as pass.

Future work, only after the above safety and real journey gates: reuse common
single/batch export state and terminal publication without erasing distinct
selection/format/capability contracts; keep the real shared admin form and
preserve create-user's multi-stage authorization/grants; share only common
file-picker/confirmation/feedback mechanics between import and execute SQL
file (do not conflate their business actions or command/result DTOs).
