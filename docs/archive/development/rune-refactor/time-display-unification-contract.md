# Time Display：共享窄更新与旧 retained lane 退役前置契约

状态：设计候选，尚未实现、未验收；不改变当前 Native/Web 功能和已冻结构建。按依赖逐片合入，不以 `dead_code` warning 或隐藏 feature 代码计作生产减量。

## 一、当前事实

- 默认 Native 已有真实 `valuePresentation`：`live/ports/preferences.rs` → `live/value_presentation_settings.rs` → `FileSettingsRepository`；同一 `datazen.timestamp` renderer 对应 Settings Data Browsing、列呈现对话框及表格 `native_column_presentation` 的 registry/plan。全局 renderer、规则、列级 Raw/Custom/Inherit 共用一个持久字段。原有端点 JSON 是持久化边界，renderer 自定义 options 是合法 opaque 数据，不是为了重建 DTO 的中间 JSON。
- 私有 Linux feature `native-retained-table-time-display` 仍有真实调用链：`live/ports/preferences.rs` 与 `settings/time_display{,_linux,_authority}` 的受保护 profile/叶子回执；`TablePort` 与 `live/retained_table_time_display*` 的受保护读、owner/epoch/ACK；`workspace_state/time_display` 与 `data_grid/temporal_paint` 负责额外呈现。默认 feature 与仓库发行脚本未找到启用它；不能据此说它无消费者或直接删除。
- Core 已有 `settings::domain::ValuePresentationSettings`，Server 的认证组织范围 `SharedSettings.value_presentation` 已有 GET/PUT HTTP 入口；现有 PUT 是整档最后写入者覆盖，不是窄更新 CAS。Rune Web 尚未接入对应 PreferencesPort。不改变已有组织作用域，也不把客户端传来的组织 ID 当权威。
- 旧 Linux 受保护写并非跨进程 CAS；它在进程设置锁内比较 exact leaf、profile identity、原文件 stamp，拒路径替换和拥有路径重复，保未拥有字段原字节。不对 ABA 或其他进程并发声称超出原实现的保证。

## 二、共享窄更新契约（第一片设计）

唯一业务更新形状：`ValuePresentationPatch`。它是对实际已读取、已显示配置的窄编辑，不是整份设置文件的替代。复用现有业务存储 DTO `ValuePresentationSettings` 及各域真实字段；`NativeValuePresentationUpdate`、`NativeTimestampRendererUpdate`、`NativeColumnPresentationOverrideUpdate` 等已存在的字段型应收敛为同一 patch 契约的重导出/迁移路径，不维护一套镜像 serializer。UI 的已校验展示计划/草稿属于显示职责，不充当持久 DTO。

拟议语义（命名不要求逐字一致）：

- `version`：期望逻辑版本 1；缺省版本仍解释为 1，允许不同路径首次并行创建。明确未知、非合法版本拒绝修改，读取保原内容、不自动修复成默认。
- 每次实际修改的 path 都带**明确的旧值存在性与新值**。旧值用 `Missing` 或 `Present(value)` 显式表达（不能把 JSON null、缺失、无条件写都变成一个 Option）；timestamp renderer 比较完整已拥有 renderer leaf，rules 比较规则叶，列覆盖比较唯一列 key 的旧值。允许清除列覆盖（Inherit），不能清除不拥有的路径。请求从原真实可见 snapshot 取 expected，不在 Save 时偷偷重新读并覆盖用户未看见的新值。
- column identity 保持原 connection/database/namespace/table/column、大小写、缺失与空字符串的区分；身份来自真实已选表/列 owner；禁止 UI/Host 自行根据 Driver 名称猜测身份。保既有 200 覆盖上限、Renderer 配置校验、取消及失败无写。
- 同一已拥有 path 变更 → Stale/拒绝并引导刷新；不同 path 的修改 → 读最新合法文档，合并且绝不覆盖其它 renderer、规则、列覆盖或 unrelated preference。整个 patch 校验通过才原子提交所有编辑；no-op 不重写文件/不刷新凭证。保旧存储字面与 HTTP 兼容路径。
- Native 另携不透明、一次性 review token（适用既有 `settings::time_display::authority` 思路），在 Host 内绑定当时真实 profile owner、被编辑 leaf 的原始字节、scope/version；UI 不拿绝对路径、file identity 或 credential，也不新增伪 session ID。取消、切页、外部不可验证、更换 owner、stale token 均不允许写；读取不发外部调用。
- Core 与 UIAPI 不互相依赖。现有 workspace 没有合适的通用 settings 契约叶：`datazen-sql`、`datazen-driver-api` 不应承载全局偏好，`datazen-infra` 并非纯 WASM leaf。如果共享强类型必须同时供 Core、UIAPI 消费，经根确认只引入一个无 runtime/driver/Host 依赖的窄 settings-contract 叶（`serde`/`serde_json`），移入原存储 DTO 和直接复用的 patch 字段型；Core 及 UIAPI 各自重导出旧公开路径，界面状态保原职责。若只实施 Core 纯 patch 用例，Host 可借用现有 UI command 字段调用它，绝不做整份 JSON round-trip 或为了少量行数造新 DTO。

## 三、依赖顺序及验证

1. **契约及共享 patch 逻辑**：先保原公开类型路径、旧 JSON 字面和未知 renderer/options。共享纯校验/比较/应用只使用实际 owned paths。`Missing`/`Present`、empty vs missing identity、unknown version、Malformed/Duplicate、200 上限、不同 path 合并、同 path stale、无效校验的全 patch 原子失败和 no-op，均以真实当前输入验证、不是新模拟 UI。先跑实际 API/Core 单元与 WASM dependency gate。
2. **Native 磁盘 authority**：直接复用旧 `time_display_linux::Profile` descriptor/no-follow/可信祖先/4 MiB 限制以及 `RawValue` owned-key 唯一性/精确原字节能力，抽为通用设置路径保护，避免复制整份 Linux 旧实现。旧保护未通用化前不得删窄 lane。读取 latest 文件而非 UI cache；在同一已有设置写锁下核 token、原 owner 和被编辑 raw leaf 后修改必要字节。确认原路径未被替换（目录、临时文件、叶子），保其它字段原字节。不声称跨进程 CAS；其他平台需要等价本机文件身份/受保护发布，未满足前保明确不支持或原安全行为，不能静默用低保护重写。保真实 settings/column scope/UI 草稿和取消失败原旅程：外部同叶拒绝、外部异叶保留、替换 profile/target/temp 路径不写，重复已拥有 key 拒，invalid/oversize 不写。已拥有实测试移至通用 reader/writer。
3. **Web 真实接线**：延用认证后的既有组织 scope，新增或扩展明确窄 patch HTTP 边界并使用 Core 同一 patch 逻辑。Server 在真实 admin-store 组织事务内读取 latest、核 expected、写 `valuePresentation` section；不使用整档 PUT 冒充 CAS，不暴露桌面 profile path 或 Native review token。Web adapter 复用 Rune UI/DTO，兼容现有 GET/PUT（不改变原接口语义），用两个真实不同组织/两个同组织独立客户端、旧同叶冲突/异叶合并验证。版本/授权/未知 renderer 语义维持。
4. **真实呈现唯一性与退役**：统一 default registry/plan 明确区分 `Raw`/`Unchanged` 与 unsupported，用户明确 Raw、禁用或规则不匹配不可回落旧 accepted paint。保实际原 cell 数据和编辑器：SQLite+PG 数据/metadata、同表不同列/不同连接/解绑与 stale read、全局/列覆盖/预览/设置重启真实旅程；真实 Clipboard、Copy row 及 CSV/其他原导出读回原值（不导出格式化文本），无额外 DB 读取/副作用。先验证默认真实 Settings+列呈现路径、旧 opt-in 同等安全/行为和 Web。满足后再独立删 `native-retained-table-time-display` 狭窄 Host/UI/API lane、重复读取/ACK；Core/Driver retained-page feature 如无其它真实消费者再分别审验退役。原有真实安全断言落到通用实现，不靠仅删除旧 mock/测试拿通过。

每片报告精确 production LOC（移动不计减量）、实际编译/测试、真实旅程证据与 commit；未进行默认/optional/Browser 真验不标等价或整项通过。
