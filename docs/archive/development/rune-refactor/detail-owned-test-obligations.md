# DetailPanel：旧迁移壳测试义务与真实拥有者（删除前门禁）

基线 `f0d74e99`：旧 `tests/detail_panel.rs` 38 项、`tests/detail_panel_audit.rs` 17 项，共 55 项，仍完整保留；当前新增测试 donor `3b51d801` **仅测试**，生产归一 LOC 不变。新测试尚待实际同源码 Rust UI lib 执行，不称通过。旧 port 中只有泛型 JSON 渲染器、猜类型/伪 editor 状态、旧 helper、旧 Column 描述；真实生产两调用者 `data_grid/detail.rs` 与 `data_grid/query_detail.rs` 均使用 `owned_read_only`。实际 Table/Query owner、原值、权限与可写路径不因这张映射扩张。

本表按原测试名逐一归类，避免以删测试当生产减量。现存真实测项不删除；旧测试仍不动，待新增 owned renderer 实际验证后才逐片审查死代码。

## 搜索（真实输入）（6 项）

新 `owned_search_uses_actual_input_and_matches_trimmed_case_unicode_then_clears` 真实 Runtime 输入/清除，不再测旧 JSON Column 过滤。已有 Native `test_native_detail_field_search_filters_clears_and_restores_quick_look` 与 Query `test_query_details_uses_real_rows_ordinal_null_and_owned_search` 保独立实际 owner。

对应旧测试：
- `detail_panel::a_blank_query_keeps_every_column`
- `detail_panel::the_filter_is_a_case_insensitive_substring_on_the_name`
- `detail_panel::a_query_that_matches_nothing_leaves_nothing`
- `detail_panel_audit::the_search_journey_filters_and_restores_through_the_runtime`
- `detail_panel_audit::a_blank_query_keeps_every_column_mounted`
- `detail_panel_audit::the_filter_matches_unicode_names_case_insensitively`

## 布局、关闭与选择（7 项）

新 `owned_aside_keeps_geometry_at_both_sizes_and_palettes`、`owned_empty_selection_keeps_header_and_real_selected_badge_is_localized`。关闭由实际 owner 管：现 `content_view` 真实 Query 打开/关闭/焦点、Native `test_real_empty_result_detail_has_no_selection` / `test_real_query_detail_and_ai_drawers_follow_shared_order` / `test_real_table_detail_and_ai_drawers_follow_shared_order`，非假 builder open flag。300 修正后真实 SQLite 选择/批量6/6。

对应旧测试：
- `detail_panel::the_bulk_badge_needs_a_row_and_more_than_one_selected`
- `detail_panel::the_badge_text_formats_the_count_placeholder`
- `detail_panel::a_closed_drawer_mounts_nothing`
- `detail_panel::a_null_row_shows_the_no_selection_line_and_no_search`
- `detail_panel::the_bulk_edit_badge_mounts_above_one_selected_row`
- `detail_panel_audit::the_aside_keeps_its_react_geometry_in_both_palettes`
- `detail_panel_audit::an_open_drawer_without_a_row_mounts_the_header_but_no_fields`

## 实际字段、类型、NULL 与原值（8 项）

新 `owned_raw_ordinals_keep_duplicate_names_empty_null_unknown_and_binary_distinct` 逐12原始ordinal、重复名字、精确 i64 raw、明示 SQL NULL / empty / Unavailable / staged。旧 JSON 缺 key → NULL 不允许继续做假值；真实 `query_detail::tests::legacy_missing_null_mask_never_invents_an_empty_string`、`filtered_result_uses_original_row_and_duplicate_alias_ordinals` 和实际 SQLite；原 `presentation_tests::owned_label_projection_runs_only_for_visible_non_null_text_fields` 不动。

对应旧测试：
- `detail_panel::a_null_value_is_null_for_every_verdict_that_cares`
- `detail_panel::a_null_value_displays_null_before_any_plan`
- `detail_panel::format_cell_covers_the_plain_value_when_no_plan_and_no_pretty`
- `detail_panel::a_row_mounts_the_fields_and_the_search_box`
- `detail_panel::a_null_field_displays_null`
- `detail_panel_audit::twelve_columns_mount_twelve_indexed_field_rows`
- `detail_panel_audit::a_missing_row_field_displays_null_like_reacts_undefined`
- `detail_panel_audit::the_type_label_renders_the_raw_type_name`

## Quick Look 与字节/JSON 显示（13 项）

新实际 owned 原始显示/byte count/中英 badge、`owned_action_gates_emit_actual_raw_ordinal_and_column_name`。实际 `data_grid::quick_look::tests` 阈值/合法Unicode/错误类型；`quick_look_structured::tests::accepts_only_real_typed_structured_text_and_preserves_raw`；`freeze::tests::cells::{binary_detail_keeps_exact_bytes_and_retires_on_real_poll_projection,physical_middle_uses_off_selection_blob_and_json_without_moving_owner,editable_quick_look_cancel_escape_and_save_only_touch_modal_or_local_draft,mounted_cell_copy_uses_exact_typed_value_and_hides_unsupported_cells}`；真实 Native `test_native_detail_json_quick_look_draft_escape_restores_focus`、`test_native_grid_middle_click_and_shortcut_quick_look`、`test_native_quick_look_save_stages_json_and_long_text_until_commit`。旧字符串猜 BLOB / 字符串长度冒充字节 / 把未知 JSON 当可靠原值均不可保留。真实 Aside 现在显示 raw label，不等价旧 pretty JSON 预格式，另登记参考差距，不声明已实现；实际 QuickLook 有结构查看器。

对应旧测试：
- `detail_panel::blob_types_are_substring_verdicts_on_the_type_name`
- `detail_panel::json_values_are_objects_arrays_or_json_strings`
- `detail_panel::pretty_json_prints_two_space_forms_and_refuses_the_rest`
- `detail_panel::the_type_name_and_the_value_both_decide_json`
- `detail_panel::blob_types_are_blobs_and_long_text_and_quick_look`
- `detail_panel::plain_text_columns_are_long_text_without_quick_look`
- `detail_panel::a_long_string_opens_the_quick_look_gate_at_the_boundary`
- `detail_panel::pretty_json_wins_over_format_cell_for_json_values`
- `detail_panel::a_string_counts_its_length_and_a_non_string_its_formatted_form`
- `detail_panel::the_blob_line_is_the_packed_text`
- `detail_panel::a_json_field_offers_quick_look_and_the_blob_line_renders`
- `detail_panel::quick_look_presses_record_the_column_awaiting_t378`
- `detail_panel_audit::the_badge_and_blob_lines_use_the_pack_text_verbatim`

## 编辑行为与实际权限（11 项）

真实 `data_grid::detail::inline::tests::{real_text_empty_and_sql_null_have_distinct_originals_and_drafts,text_editor_rejects_read_only_primary_key_unproven_stale_and_changed_source}`、`data_grid::model::detail_selection::tests`、300 修正 Native6/6（普通 TEXT 单行内容及多行输入、Escape 消失且只撤当前、Enter 换行、blur->本地暂存、SafeMode、显式 commit、成员变更拒绝、原有草稿保留、混合批次拒绝）及实际 JSON QuickLook save。旧 Escape 后编辑框仍留、旧回车单行假提交不是当前实际契约；普通 Table 非 TEXT 标量、可写 Query Detail 仍为真实能力缺口，不以旧 port 假回调充数。

对应旧测试：
- `detail_panel::an_unchanged_or_blank_on_null_edit_commits_nothing`
- `detail_panel::an_empty_edit_on_a_non_null_value_commits_null`
- `detail_panel::every_other_type_commits_the_string`
- `detail_panel::escape_cancels_and_enter_commits_only_single_line_fields`
- `detail_panel::entering_the_editor_seeds_from_the_value_and_leaving_drops_the_local`
- `detail_panel::a_null_value_seeds_the_empty_string`
- `detail_panel::an_editable_field_presses_into_the_editor_and_return_commits`
- `detail_panel::escape_blurs_without_committing_and_keeps_the_editor_mounted`
- `detail_panel_audit::a_long_text_field_keeps_its_newlines_on_return`
- `detail_panel_audit::a_json_field_acts_like_reacts_textarea_not_a_single_line_commit`
- `detail_panel_audit::the_drawer_keeps_working_after_a_commit_returns_it_to_display`

## 实际标量解析（非 Drawer 写能力）（7 项）

扩 `data_grid::result_edit::tests::typed_result_edits_reject_invalid_values_without_coercing_text`（原实际 Grid 解析器；不授予新的写能力）：i64 MAX，整数 exponent/fraction 拒绝，浮点 exponent，严格 bool、JSON、非法值。旧 `f64` int 粗转/NaN→NULL/错误 bool→false/非法 JSON→raw string 不可当安全行为保留。标量 Drawer 未真实接线；保持后续专项。

对应旧测试：
- `detail_panel::integer_serial_and_bigint_types_commit_numbers`
- `detail_panel::float_families_commit_numbers_and_keep_their_fraction`
- `detail_panel::bool_types_commit_the_string_comparison`
- `detail_panel::json_types_commit_the_parse_or_the_raw_string`
- `detail_panel_audit::the_commit_chain_handles_exponents_fractions_and_refusals`
- `detail_panel_audit::a_json_commit_round_trips_the_parsed_object`
- `detail_panel_audit::bool_commits_compare_the_exact_string`

## 列显示配置（3 项）

新 `owned_action_gates_emit_actual_raw_ordinal_and_column_name` 与现 `native_column_presentation` 真 owner/目标复核；实际 Native `test_native_detail_panel_column_presentation_reuses_dialog_and_restores_focus`, `test_real_detail_and_grid_share_the_active_column_presentation` + raw/inherit/Copy/CSV 既有 stock 实测。实际 dialog 由 `data_grid::native_column_presentation::mount` 独立控制，旧 generic renderer 自己 dialog layer 仅旧测试使用。

对应旧测试：
- `detail_panel::the_presentation_entry_calls_the_host_with_the_column`
- `detail_panel_audit::the_presentation_entry_mounts_only_when_the_host_wired_it`
- `detail_panel_audit::the_presentation_dialog_mounts_only_for_an_open_state_and_a_living_column`

## 明确剩余真实功能与验收

- 普通 PG 等非 file 表的只读 Detail 路由尚缺；须借当前真实 page/connection/session/tab/read owner 单独修，不放宽旧 header/write/QuickLook/Export 守卫、不按驱动分支。
- Query Detail 可写/Quick Look、普通 Table 非 TEXT 标量及真实端到端 typed CellValue 仍需真正证据；旧 synthetic f64/JSON helper 不能授权写入。
- React 参考的 pretty JSON aside 与实际 raw label、类型声明广泛的 QuickLook/Scalar inline 行为存在已知范围差距；真实 raw/typed provenance 更优先。不得用有损 display 推断传输类型。
- 300 修正真实 Native `f0d74e9` SHA `9d485ad389940f774cc0ae858a4e8c8cbecdaed420e1f7a1e2721458ecad36f0` CPU-mounted SQLite6/6（非截图）；同源 Host SHA `93d59a7e71753c1fd268549b449e10425ff176af3efe2470afbe0e580f3adf8e` fresh marker loopback PG 显式 strict1/1。首次旧 Native 选择 blur red 和 PG OS-keychain 初次环境失败均保留，不能抹去。
- 后续仅在此新增 actual owned tests 通过后，分片去真实无调用者的旧分支；真实 renderer keys、布局、Raw/NULL/unknown、QuickLook/Presentation/Inline owner 与既有验收不变。再跑同封签 Native actual Query/Detail/Presentation/owner/QuickLook+strict、WASM/真实数据库适用范围。

## 302 同源真实替代证据：仅旧重复 Modal mount 退役

- c24c678 产品 Native SHA `dcb07fab2b412eb5ae7fe4c285a71c2e72a3e08f0e550f1dec6647905009eeea`：真实 Disposable SQLite8/8（含物理 DROP fixture column、显式 Refresh 后旧字段无入口、新字段能打开、其他行和设置不变），真实 marker loopback PG1/1。
- 同源码官方 UI ELF SHA `d59a987e429d2a035ed19c6b17b4498ab4abdaa5095094d4a7061ba8257d440d`：1157 passed、0 failed、2 explicit microbench ignored；其中 `data_grid::freeze::tests::presentation_owner::actual_detail_presentation_mounts_only_for_open_current_living_column` 实际通过（真实打开/关闭、旧 page owner 与物理缺列的新 page owner 均 fail closed、无新增写；新存在列可打开），另两个基准按原口径显式执行均通过。
- 本次只退役 `DetailPanel::presentation_dialog` 的旧重复 modal mount 和无生产消费者的 fixture 字段。原 `detail_panel_audit::the_presentation_dialog_mounts_only_for_an_open_state_and_a_living_column` 由上述更强的实际 owner test 与实际 SQLite E2E 替代；其余原 54 项和旧 generic JSON branch 仍保留。实际共享 dialog 仍由 `native_column_presentation::mount` 唯一挂载，不更改该 owner、计划、显示值或可写权限。
