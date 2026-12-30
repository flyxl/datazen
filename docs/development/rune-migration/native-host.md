# datazen-native：纯原生宿主

`datazen-native` 是共享 Rune UI 的**活宿主**二进制：`crates/datazen-rune-host` 的 bin 目标，不依赖 Tauri，连接、读表、编辑、查询全部走 `datazen` 的既有用例与真驱动。它与 Tauri 版（`datazen-desktop`，React 界面）并行存在——React 不下线，Rune 是另一套界面（第一阶段 [plan.md](plan.md)，第二阶段 [plan-native.md](plan-native.md)）。

## 构建与运行

```bash
cargo build --release -p datazen-rune-host
./target/release/datazen-native
```

工具链与系统依赖、驱动链接语义、体积剖面、`.deb` 打包与发布流水线的完整说明见**编译指南** [building-native.md](building-native.md)；本文件只保留宿主的运行面（配置目录、驱动矩阵、功能差距）。

### 打包（T11）

- **`.deb`**：`packaging/native/build-deb.sh [release|dev]`，细节见编译指南第 6 节。
- **发布流水线**：`.github/workflows/release-native.yml` —— 打 `v*` tag 或手动触发，Linux（.deb + 发布）/macOS（tar.gz）/Windows（zip）三平台构建，产物上传到该 tag 的草稿 release。React/Tauri 桌面仍走 `release.yml`，两条流水线互不触碰。

## 配置目录

所有文件在 `${XDG_DATA_HOME:-$HOME/.local/share}/datazen-native/` 下；`DATAZEN_NATIVE_CONNECTIONS` 指定连接文件路径时，其余文件落在该路径的**同级目录**。

| 文件/目录 | 内容 | 接线任务 |
|---|---|---|
| `connections.json` | 连接存储（原子写）；`DATAZEN_NATIVE_CONNECTIONS` 可整体覆盖路径 | N2 |
| `settings.json` | UI 设置（主题、页大小、最大行数），`ui` 键下 | N8 |
| `tunnels.json` | SSH 等已保存的隧道定义，凭据加密 | R07 |
| `ssh_known_hosts.json` | 共享 SSH 转发实现校验的主机公钥记录 | R07 |
| `query-history.json` | 查询历史（保留最近 1000 条） | N9 |
| `snippets.json` | SQL 片段存储（原子写） | T3 |
| `favorites/` | SQL 收藏（每条一个自述 `.sql` 文件，删除进 `.trash/`） | T6 |
| `migration-runs.json` | 同步/传输/对比的运行记录 | N12 |
| `workflows.json` | 工作流定义（registry 用例的行存储） | N13 |
| `dashboards.json` | 仪表盘与部件行 | N13 |
| `exports/` `backups/` | 导出与备份产物 | N11 |
| `result-artifacts/` | 执行 runtime 的结果工件 | N5 |
| `.key` | 密码加密主密钥（`DATAZEN_NATIVE_KEYRING=file` 时；keyring 后端使用 OS 钥匙串，确认两端密钥相同后可清理此文件） | T10 |

### 旧连接密码迁移

新保存的非空连接密码使用 AES-256-GCM，连接记录的 `passwordFormat` 为 `aes-256-gcm-v1`。首次列出连接或读取单条连接时，宿主通过同目录的 `connections.json.lock` 锁定写入，重新读取连接文件，再原子写回可识别的旧密码，并保留连接顺序、分组及驱动选项。后续读取直接解密，空密码也保持原样。

旧版密文是至少 40 字节的连续 ASCII Base64 文本。旧值短于 40 字节、含非 ASCII 字符或中间含空格时，宿主按明文加密。其余旧值须通过原密钥认证，成功后补上标记。认证失败、标记损坏或原密钥缺失时，列表仍显示连接资料，打开连接会提示凭据不可用，磁盘保留原值。宿主为其他记录写入新密码前会验证现有密钥。默认钥匙串写入失败时会报告错误，文件后端须显式设置 `DATAZEN_NATIVE_KEYRING=file`。

恢复原 OS 钥匙串或原 `.key` 后，重启宿主即可重试。确认是有歧义的旧明文或已丢失原密钥时，可运行 `datazen-native --replace-saved-passwords`。命令从非交互标准输入读取 JSON 对象，键为已有连接 ID，值为重新输入的非空密码。使用密码管理器或受保护的输入提供该对象，命令行参数仅传选项。每个 ID 必须唯一匹配已有记录，所有未选中的受保护密码必须能够用当前密钥解密。密钥丢失时，应一次提供全部受影响连接的密码。校验成功后整批原子写回，保留连接 ID、顺序和其余配置；校验失败时原连接文件保持原样。

## 驱动支持矩阵

宿主经 `datazen` 的驱动 registry 解析连接（`host_registry()` 将 `datazen_driver_bundle::factories()` 交给 `with_factories`）。**第四阶段链接 basic SKU 全集：四驱动、十一工厂 id**（`scripts/resolve-drivers.mjs` 的 basic 预设同一口径），数据路径（N4/N6/N7 与 E1–E3 的用例、作业通道）对四家同构：

| 驱动 | 家族（同一协议/工厂） | 桌面版 | datazen-native | 验证程度（如实） |
|---|---|---|---|---|
| sqlite | sqlite | 支持 | **已链接** | **全功能离线验证**：连接/目录/读表/编辑提交/查询/结构四读/入站扫描/部件查询/导出/备份（真 sqlite 文件夹具，GR3+GR5） |
| postgresql | postgresql、questdb、cloudberry（别名工厂） | 支持 | **已链接** | 离线验证：工厂准入（E4）、表单落盘与密码封存（E5）、连接不可达诚实句（E6）、驱动 crate 测试套（GR5）；**真机端到端待验**（沙箱无服务器） |
| mysql | mysql、mariadb、doris、starrocks、manticore、ob_oracle（六家族工厂） | 支持 | **已链接** | 同 postgresql 的离线验证集；**真机端到端待验** |
| redis | redis | 支持 | **原生工作台已接入，迁移中** | 真 Redis 已验证浏览、String/Hash 编辑与 TTL、非零 DB 路由、Sentinel、单节点 Cluster 和 ZIP 往返；见 [Redis E2E](../../../crates/drivers/redis/e2e/README.md) |
| 其余 path 驱动（sqlserver/duckdb/mongodb/clickhouse/elasticsearch/influxdb/victoriametrics/turso/rqlite/hbase/vector/http 系） | — | 支持 | 默认未链接，MongoDB 可通过 `driver-mongodb` 启用。工厂清单由 `crates/drivers/bundle` 维护 | — |

"已链接"= 工厂静态准入、连接可解析、表单可建连接；**不等于"已支持"**——postgres/mysql 的真实服务冒烟仍待验证；Redis 按上表列出的用例确认，不等于与旧 UI 功能完全持平。

## 功能面与剩余差距（如实）

已接（经既有用例）：

- **连接**：文件存储、列表、连接打开（作业化，不阻塞帧循环）、连接导入（T7：六格式解析→预览→确认建入，重名去重；加密格式带密码）、**连接表单接活宿主**（E5：六字段草稿，引擎白名单=注册表准入，密码落盘封存自动继承）
- **Navigator**：连接导出走系统保存对话框并写共享的加密 `.datazenconnection` 格式。固定、同组排序和跨组移动经同一次存储事务校验并保存。SQLite 触发器通过驱动目录与定义命令读取，支持展开、复制名称和打开只读定义标签。 Redis 目录显示各逻辑库的键数。函数、存储过程和序列通过驱动声明的目录能力显示，函数与存储过程可打开只读定义。服务器菜单以当前连接读取进程列表和状态趋势。多表导出使用系统保存对话框和共享流式写入器。
- **表右键菜单**：打开数据和结构、生成 SQL、新建查询和复制 DDL 都使用右键节点的库与 Schema。SQL 生成只填充编辑器草稿，执行继续使用连接权限。PostgreSQL 的 Types 随所选库与 Schema 展开，类型节点可复制名称。
- **权限目录**：支持列出授权的驱动可在工作区打开权限标签，按用户或按对象浏览。读取固定在已连接的默认库，并绑定连接会话代次。PostgreSQL 的可写连接可以在默认库内授权，执行前须确认角色、库和权限。表级权限使用驱动的现有语义，作用于 public 架构中的全部表。撤销单项表权限须确认被授权人、数据库、架构和表，由驱动对指定表执行。删除角色复用驱动的角色管理命令，确认会提示当前库及共享对象的所有权转移。活跃角色不能删除。
- **MongoDB 文档浏览**：可选构建功能 `driver-mongodb` 链接真实驱动，连接树集合打开现有文档面板。列表读取绑定当前连接、数据库和集合，每次最多 50 条，支持 JSON 筛选及文档详情。可写连接支持插入、更新和删除单个文档。更新和删除使用选中文档的原始 BSON 标识，删除前会显示确认。Queries 子标签仍待接入。
- **Navigator 值搜索**：工具栏使用当前选中的库，扫描可限定表和可搜索的列类型。逐表读取允许暂停和恢复，关闭或取消后停止提交后续表。定位复用同一目标的已有标签，新标签携带搜索条件。
- **数据**：对象树真 catalog、读表页（分页/排序/过滤真 SQL）、脏格提交（preview→fingerprint→commit）
- **查询**：编辑器语句经执行 runtime、结果网格、取消作废代次、查询历史
- **结构**：DDL/列/索引/外键四读一作业（E1：结构页与 ER 画布只读缓存，开表/切视图/DDL 应用重取，代次作废）
- **外键导航**（T5/E3）：出站 FK 从结构缓存按键导航；入站"被引用"清单（`list_inbound_foreign_keys`）经 `InboundRefs` 作业投递（代次+表名双守卫）开引用表带过滤
- **部件条**（E2）：柱状图只读缓存，进页/保存部件/手动刷新带代次发作业；宿主同步 bars 路径封死
- **工具**：导出 CSV、备份、两连接间单表同步、结构对比、传输（作业化进度）、值搜索（T4：逐表逐列 `search_table_values`，命中清单定位开表带过滤）
- **设置**：主题/页大小/最大行数持久化
- **片段**：增改删经宿主文件存储持久化（T3），内存端口仅作演示回退
- **收藏**（T6）：保存当前查询/列表/打开/改名/删除，桌面同格式 `.sql` 文件（front-matter 元数据+语句），改名不改文件，删除进 `.trash/`
- **工作流与仪表盘**：registry 用例持久化、部件经 `create_widget_from_sql`、步骤与部件查询经执行用例真跑（N13）

**帧循环零无界 IO**（E1–E3 不变量）：结构四读、部件查询、入站扫描全部经 `AdapterJob` 作业通道带代次投递，渲染函数只读 AppState 缓存；宿主侧同步网络路径已删（`sync_runtime` 仅剩 UI 不可达的工作流回退）。

**macOS 日志目录**：已有配置的普通桌面启动会将筛选过的宿主生命周期消息同步写入日志目录；默认使用配置目录下的私有 `logs`，也可在 Logging 设置中选择由当前用户拥有的现有文件夹。级别和路径变更在下次启动生效，按日轮转、最多保留 7 个文件。输出范围与控制台诊断一致；工具菜单和 Logging 页面中的「查看日志」会在 Finder 打开当前配置的目录。

剩余差距（本系列范围外，如实列出）：

- **宿主能力**：系统菜单、多窗口（文件对话框/系统剪贴板 T1/T2、托盘 T9、加密钥匙串 T10、打包分发 T11 均已接线：连接密码以 OS 钥匙串主密钥 AES-GCM 封存，`connections.json` 不再落明文密码，`DATAZEN_NATIVE_KEYRING=file` 为无钥匙串环境的逃生口；`.deb` 与三平台发布流水线就绪）。
- **用例域**：AI、MCP 审批、语言包——需要外部服务或宿主能力，另立任务，不做空接线。
- **工作流引擎**（T8 后）：宿主实现 `WorkflowHost` 四方法，`WorkflowExecutor` 经作业通道真跑 query/command（query 与 list_tables/get_schema/describe_table 目录读）/condition/foreach/merge/transform 步；AI 步如实报"未配置"；命令按引擎 deadline 拒绝过期。计划文档里"进程执行"的说法已更正为引擎的真实词汇（七类读工具）。grants/plan guard/资源块与部件运行历史仍属引擎侧后续任务。
- **首启向导**：Linux 与 macOS 的新配置目录先打开独立向导。确认后可跳过、创建 SQLite 示例，或接入经只读验证的本地 SQLite 文件（手填或明文 DBX 导入）。已有配置直接进入主窗口。原生 AI 设置步骤尚未接入；Windows 暂缺首启目录发布和只读 SQLite 验证所需的宿主适配。
- **真机端到端冒烟**（E6 环境差距）：postgres/mysql 的真实服务浏览、编辑和查询仍待补验；Redis 真服务覆盖范围与尚存限制以 Redis E2E 文档为准。
- **同名表的限定范围读取**：Navigator 按所选数据库和 Schema 打开同名表的只读标签，刷新目录会重新核对并保留仍存在的目标。PostgreSQL 与 MySQL 实例已验证同名表没有串读。普通表保留原有编辑入口。
- **隧道与 TLS**：macOS 和 Linux 的 Native 网络 SQL 连接可以绑定保存在 `tunnels.json` 中的 SSH、HTTP CONNECT 或 WebSocket 预设。连接表单可将当前 SSH 参数另存为预设，或选择已有预设。设置页可编辑、探测和复制这三种预设，并在确认列出的引用后移除定义。复制使用新 ID，保留加密字段和原预设的绑定。WebSocket 支持 DataZen v1 帧协议与 Raw Binary。中继令牌在磁盘上加密，更改中继地址需重新输入或清除旧令牌。打开目录、测试连接和运行 SQL 时，分别由对应会话或操作持有转发。数据库 TLS 主机名验证仍待接入。
- **D 系列工具页 UI 接活宿主**（N12 的 `sync_table`/`compare_table` 尚无 UI 接线）：与驱动接入正交，另立任务。
