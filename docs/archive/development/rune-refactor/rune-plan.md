# DataZen Rune 代码简化与性能优化实施方案

适用快照为 `refactor/rune-simplify` 的 `822e36ef8` 及上次审查时的工作树。本文是待实施方案。配套材料包括[可调减量测算表](rune-budget.html)、[按文件统计](rune-production.csv)、[架构复核](review.md)、[性能实验](performance.md)和[原始数据与复现程序](rune-performance.zip)。

## 第319轮指定功能实绩与未完成闸（2027-01-02，当前权威状态）

精确当前255d2ea（318发布d99a161，四独立候选/14互斥后像、5个顺序合流提交逐一核对），共用连接导入basename/password policy−22、Server upload artifact metadata leaf−5是真实去重−27；实际IME commit buffer所有权+17、Navigator每次render不可变菜单快照+7为实测性能成本+24，**规范净减3**。UI214,846 / UIAPI25,431 / Host77,481＝317,758（+2），外围7,774（−5），**严格325,532（−3），距236,138仍需净减89,394**；历史472,278累计少146,746（31.07%）。代码收益、性能成本、测试和未验候选分列，生产TS无变。

详见[交接台账](../rune-simplify-handoff.md)。当前官方58唯一actual PASS（UIAPI6、UI12、连接表单mounted2、Navigator drag24、Server storage7+transfer7；0失败/ignored）、Native/WASM/Pro兼容check均实际绿；默认真实Native5（wrapped UTF8 selective Run/跨tab Undo、IME preedit/commit/cancel、negative/positive synthetic连接导入、pin/unpin重启）全部通过。直接修改Server上传artifact owner因此按新节奏实际验 affected storage/transfer14（已计入58、真实隔离admin SQLite与临时文件服务测试），**无无关Query HTTP/CLI实际复跑**、无PG query/browser或新周期Tauri截图。所有本轮选定产品链接首次实绿；仅原始Pro scratch launcher locked种子解析初始化另有原101，public lock不改。完整最终聚合8549c8e29c4809ddb63a55742bc9237784636b5c4cfbff57d3e64594b39d569a。

IME同一个官方UI ELF中的原/新callback局部共3×11实际paired承认分配收益（不是追加正式测试数）：1KB/128KiB/1MiB每对分配调用9→8，申请3,763→2,739/263,859→132,787/2,098,867→1,050,291B，精确状态/指针/Undo/history不变；128KiB p50/p95有+0.55%/+4.36%小回退，现存buffer容量较旧compact clone高，不能宣称峰值RSS/全编辑器提速。独立Navigator capture见证2/2，200/1000 profiles五对actual旧新结果/错误完全一致，1000规模6,126,541→6,249次、254,641,189→223,800B，callback字段clone5,029→0、209,053→0B；仅真实快照capture/request clone局部，不代表整个render/frame/SQL/HTTP。

继续按318最新用户指示：无直接Server生产源码变更，不例行重复Server/HTTP实际；直接改Server只覆盖其受影响真实正式/必要实际路径，阶段末集中累计真实Server/HTTP。Tauri0.3.0阶段末集中累计受影响页面同场景实际基线/对照，旧每五轮截图已被覆盖，预算刷新独立保留。累计Grid/Find/Filter、SQL/Export、MCP、迁移Wizard、Settings、Navigator/Connection、Dashboard/Workflow、History、Onboarding S1+与本轮编辑器/导入视觉闸仍开放，原S0仅Welcome；stock树/数据精确不代替实际Tauri视觉。完整真实Web browser、EP React平价与现行≥90%覆盖、default detached/system chooser/Driver全平台正式包、低优先隔夜断连不宣称完成。未合入下一轮Dashboard/Workflow/迁移picker等候选，无新CI/Mac/WGSL/Driver-wide。

## 第318轮指定功能实绩与未完成闸（历史验收）

精确当前91d5628（317发布dd3ff28，四独立候选及22路径后像逐一精确），Workflow merge/transform所有权+7、owned结果单元格/Server原wire编码+30、Dashboard借用PlotCell+33、Navigator借用目录/分组+10，均为经独立实测的局部性能成本，**净增80，不是减量**。UI214,847 / UIAPI25,428 / Host77,481＝317,756（+49），外围7,779（+31），**严格325,535（+80），距236,138仍需净减89,397**；历史基线472,278累计少146,743（31.07%）。测试/纯搬移/未经实测候选不计，生产TS无变。

详见[交接台账](../rune-simplify-handoff.md)。精确当前官方120唯一actual PASS（Core14、Host5、UI34、Navigator flat53与mounted9、Server5；0失败/ignored），Native/WASM/Pro兼容check实际绿，四条真实默认Native SQLite旅程（600多批次、Dashboard保留语句刷新、Navigator类别搜索和分组删除/重启）均通过。新真实生产Server CLI本地认证SQLite HTTP fixture1/1（800行、重复列、max i64、拒绝sink尾部读取、真实零行元数据、独立DB文件字节不变；三个marker只计一次），无PG query/browser。首次Host与Navigator standalone自动demo链接均真实SIGBUS exit101、零测试；首红和1s target/TMP采样保留，精确退役后同源warm实际通过，不推因果。Navigator sidebar原stock实际通过、外层多行docstring匹配红用原始日志纠正，不重跑；保留原红。最终聚合 e6459d9992f593fe8a957851baa4fa73ab84511c5faca5fec26029a900f571d3。

局部独立对照Workflow9,520轨迹、Dashboard5,256轨迹、Navigator22 cases和真实owned wire全部等价；申请次数/字节显著减少，数字控制纯编码debug相对旧实现仍有约0.25–0.30ms/1000×20回退，已披露而非宣称全路径收益。阶段分配与耗时不是全Workflow/SQL/DB/HTTP/UI帧或峰值RSS，局部见证不叠加官方120/Native4/HTTP1。

**验收节奏更新（本轮用户23:43指示，覆盖此前每五轮截图规则）：** 没有直接Server生产源码变更的轮次，不例行重复Server/HTTP真实验收；保留受影响Core/Host/UI及共享契约正确性、Native/WASM/Pro兼容，阶段末统一做与累计修改对应的真实Server/HTTP闸。直接Server变更仅做其受影响正式与必要真实路径；318直接修改driver_exec，故当前Server5+真实HTTP1仍已执行。Tauri 0.3.0同场景视觉改为阶段末累计受影响页面真实基线/对照，不再每五轮例行重复；无直接UI变化尤不需反复截图。保留每五轮预算刷新独立规则。累计Grid/Find/Filter、SQL/Export、MCP、迁移Wizard、Settings、Navigator/Connection、Dashboard/Workflow、History、Onboarding S1+等实际同场景视觉闸**仍开放**；本轮Dashboard stock真实PNG不等于Tauri baseline。旧S0仅Welcome。完整Pro React功能及现行≥90%覆盖、真实Web browser/default detached/system chooser/Driver与全平台正式包、低优先隔夜断连仍未闭；不触发新CI/Mac/WGSL/Driver-wide或发布。继续真实功能、安全与可维护性优先，不将待验下一轮候选计入本轮。

## 第317轮指定功能实绩与未完成闸（历史验收）

精确当前eb0ec903（基于316发布41b925e，四独立候选/19后像逐一精确），Workflow borrowed path−46、typed Native preview−8、Server Language共享leaf−7，以及SchemaDiff真实identity/请求限界selector+6局部性能成本，净−55。UI214,804 / UIAPI25,428 / Host77,475＝317,707（−8），外围7,748（−47），**严格325,455（−55），距236,138仍需净减89,317**；历史472,278累计少146,823（31.09%）。搬移/测试/未经实测候选和无关删除不计，非Rust生产无变。

详见[交接台账](../rune-simplify-handoff.md)。精确当前官方64唯一实际通过（Core46含真实SQLite目录1，Host2含真实SQLite编辑2，UI3，Server13），0失败/ignored；Native/WASM/Pro当前兼容check实绿、真实默认Native3（Workflow明确Run兼replacement、UPDATE/DELETE批准后独立数据库读回）；新真实生产Server CLI的本地Language HTTP fixture1/1，四marker只计一次旅程，management SQLite无PG query/browser。首次Host SIGBUS exit101及target/TMP采样bytes/inode原红保留，不推因果，同源精确资源释放后warm2/2。独立Workflow2/SchemaDiff2局部见证一共4另计：8,163/54旧新轨迹精确，typed100累计申请883,260,441→2,621B、200×200 identity1,565,148→92,610B，单请求+2分配/+400B披露，不声称全Workflow/SQL/DB/UI时延或RSS。最终聚合30e46cb15f75ea7d1adc5fe580690fe53227d625beff7980a5802620d160f21d。

受影响页面实际Tauri0.3.0同场景视觉缺口仍开放，本轮无新实际图/Mac；旧S0不能替代累计Grid/Find/Filter、SQL/Export、MCP、迁移Wizard、Settings、Navigator/Connection、Dashboard/Workflow、History、Onboarding S1+等实际受影响页面，新增真实Workflow模板/typed Pending Preview/Language与SchemaDiff目录功能证据不能代替视觉。完整Pro React功能和现行≥90%覆盖、真实Web browser/default detached/system chooser/Driver和全平台正式包、低优先隔夜断连不宣称完成。无新CI/WGSL/Driver-wide/PG query，独立P1B与安全fingerprint不合入本轮。继续原有真实复用和有限实际准入，不按未验代码宣布全局减半。

## 第316轮指定功能实绩与未完成闸（历史验收）

精确05c484cd（315发布 b3ce519 → 七候选 e589e824 → feature兼容纠偏65776a84 → 两测试文件等价移动0行）。真实端点−22、context confidence−24、Web catalog借用−1、Query header−15、Dashboard binding−21、History request−39、SchemaDiff typed operation工厂−148＝−270；旧独立Transfer feature缺workflow门控修正+3。UI214,838 / UIAPI25,418 / Host77,459＝317,715（−76），外围7,795（−191），**严格325,510（−267），距236,138尚需净减89,372**；历史基线472,278累计少146,768（31.08%）。纯搬移/测试/未验候选、无关删除不计。

详见[交接台账](../rune-simplify-handoff.md)。122唯一正式actual pass（Core69含真实SQLite snapshot→typed preview及独立DB逻辑/完整字节不变1，Sync API9、Host17、UI25、Server2 in-process controlled service非HTTP/PG），0失败/ignored；Default9真实（明确Run、SQL Script/CSV/typed JSON、Dashboard刷新及绑定、History搜索/选择export），原物理65776默认ELF与05c纯测试移动等价，不误称最终test child重新链接。从e589 Common与65776 Transfer-only/Sync-only/Native/WASM/Pro实际check均绿；首次旧Transfer E0433与Host真实链接SIGBUS保留，精确纠偏/同图资源释放warm后绿。独立局部header2测试/Web catalog3进程另列，仅分配/申请字节与等价输出，不代表端到端SQL/浏览器/UI/RSS。最终aggregate e7cda94ac931eba73c17d4e3b1d628e9dd45e2ede32d697e88b0c167c63b27dd。

受影响页面视觉仍开放、无本轮新图或Mac。本轮History、Dashboard、Web catalog/query相关界面加入累计受影响同场景真实Tauri0.3.0基线矩阵；保留上一轮Grid/Find/Filter、SQL Script/Export、MCP、迁移Wizard、Settings、Navigator/Connection、Dashboard/Workflow、Onboarding S1+未完成闸，S0或功能树不可替代。完整Pro React功能与现行≥90%覆盖、真实Web/browser、各Driver/平台、默认detached与系统chooser旧边界、正式包及低优先隔夜断连仍开放；本轮无新WGSL/CI/全量驱动或真实PG/MySQL。继续以真实兼容语义复用原有owner，不将未验fingerprint/checkpoint风险优化计入本轮或宣称减半完成。

## 第315轮指定功能实绩与未完成闸（历史验收）

精确当前9f29a1c5（ab5d451 → 五候选8b98dee → 仅test import net0），真实去重−212（Sync枚举−48 / MCP−53 / Grid死highlight−111），局部性能正确性成本+33（ComparisonStorage metadata+19 / artifact decoder+14）。UI214,878 / UIAPI25,418 / Host77,495＝317,791（−212），外围7,986（+33），**严格325,777（−179），距236,138仍需净减89,639**；基线472,278累计净少146,501（约31.02%）。测试、搬移、未验独立候选不计，不将性能成本、SOURCE-only或局部测量当整体节省。

详见[交接台账](../rune-simplify-handoff.md)。169唯一指定正式actual PASS，2老Host PG opt-in声明ignored未运行，0最终失败；Native/WASM相同production check与当前Pro兼容实际绿。14唯一实际（默认SQLite/script/export/dashboard/Grid/MCP12 + 独立WGSL验证专用Data Sync2，精确大int范围profile/取消确认Delete/只读SQL Preview，真实独立无写），不声称默认detached、PG/MySQL新库/Server实际/完整浏览器。三次首次实际linker SIGBUS均exit101且无该次测试，原raw保留，经精确资源回收同源实际恢复。两独立局部性能见证4测试另列，真实metadata单调用10,000行alloc42,244→24/申请3,616,593→1,834B、输出及完整readback逐字节一致；decoder scalar/mixed等同输出，非端到端速度/RSS。最终aggregate304d7f85…。

视觉闸仍开放：仅S0 Light-en/Dark-zh当前2真实对照310同PNG/tree，Tauri305已知20px换行差异仍在。用户要求**比较实际受影响页面而非固定反复S0**。缺少Grid/Find/Filter、SQL Script/Export、MCP审批、Data Sync/Transfer/Schema Diff Wizard、Settings语言/AI、Navigator/Connection、Dashboard/Workflow、Onboarding S1+等累计受影响界面的同场景Tauri 0.3.0真实基线/视觉对照；真实功能、tree结构与geometry不能替代完整视觉，不虚报全部视觉通过。本轮无新Mac图；按实际变化建立后续截图矩阵，保留既有差异。全量Pro/React功能与现行覆盖、真实Web/browser、全平台包及低优先隔夜断连仍未完成；不能按未验代码减量宣布全局目标完成。

## 第314轮指定实绩与未完成闸（历史验收）

精确当前 c6b771e5（安全段发布 c7719a9 → 六顺序pick a4f7491 → Navigator canonical import net0），真实五项共享/归属：Execution契约−54、表catalog−20、Language review−65、Navigator−46、Onboarding−139（wire tests0）。UI215,042 / UIAPI25,432 / Host77,529＝318,003（−281），外围7,953（−43），**严格325,956（−324），距236,138仍需净减89,818**；基线472,278累计净少146,322（约30.98%），此前313安全成本+181独立保留。纯搬移、测试、无关删除、不验候选不计，未宣称whole-request耗时/RSS改善。

详见[交接台账](../rune-simplify-handoff.md)。当前342唯一正式actual PASS（340指定+2附带，0失败/ignored），默认Native/WASM/Pro兼容与9额外Driver消费者check绿，DuckDB bundled未尝试/覆盖缺口。真实默认9（SQLite replacement不是新PG凭据，含明确Run/Stop边界、200表rank draft、语言浅深及Navigator），默认Onboarding首次三adapter错误和Sample真实软件Vulkan后缺预编译shader红保留；验证专用WGSL同源不同ELF真实3/3（Sample实际Run/独立读回、Manual同封签仅恢复旧private tempfile长度、真实Test/Stage无写、Import真实export/明确Open/restart/独立DB文件无写），最终12唯一真实通过。原Manual路径截断导致拒绝真红与前后证据保留，未改动作断言；系统chooser仅既有豁免。聚合9d3a733d…。默认detached产品GPU、完整真实Web浏览器/EP平价/视觉/全平台正式包仍开放，低优先隔夜未修。后续独立候选待实际，不能按未验行数直接宣布全局减半完成。

## 第313轮独立安全段实绩与未完成闸（历史验收）

本段精确 `b3cbd272`，基于发布312 `06bfae79` 与独立 `b3aaf9ab`（23安全后像逐一相同，零path overlap，lock/vendor不变）。只接受Transfer确认提交、未知行数及持久化manual fence、当前snapshot原始tuple/ordinal/checkpoint证据校验；默认shared authorized handler执行一次、原durable_result时机与校验保留。此前ACK不是当前未知target的验证，禁止无独立证明的自动重试/重放，Native既有恢复裁决修正而非声称自动重放发生。UI215,292 / UIAPI25,455 / Host77,537＝318,284（−35）；外围7,996（Core+216），**严格326,280（+181安全成本，非减量），距236,138仍需净减90,142**。独立DTO/UI候选、测试/搬移、未实测减量不计。

详见[交接台账](../rune-simplify-handoff.md)。旧D/E归一2/12与Host1/3的12真红逐名当前绿。当前352唯一实际通过（349受控/正式+3真实PG/MySQL，即Core311/Host9/Kernel9/Restore11/Watch12），0当前未解决、2既有声明live ignored未重跑。真实PG第二target batch同一受控确认丢失观察、实际commit与rollback读回4/2行均Failed/Unknown、仅此前ACK2确认/后表无写；真实PG/Oracle保存cursor有效只继续剩余行、错误ordinal/type先于target write拒绝。非网络故障复现、非跨重启旧snapshot保证。Host首链接SIGBUS、watch缺已有test-harness编译错误同源纠偏后真绿，原红保留。Server现行兼容check48.52s通过，旧repo guard同源实际证据不计新Server runtime。聚合 `3bfc127fb…`。本段未新建默认Native可执行包、未重新全量WASM/完整UI/真实Web浏览器/EP平价或全平台视觉，低优先隔夜断连未修。后续独立减量候选按既定真实验收，不误计本段正确性成本为收益。

## 第312轮指定实绩与未完成闸（历史验收）

第312精确最终产品 `ea880cd`、单行测试watchdog纠偏最终 `a836389` 基于311 `f44e248`（初始 `42059f326` 五提交，后续五提交修真布局/相关测试），保留原接口：真实导入独占typed projection move、SQL-file mock执行退役、SchemaDiff旧catalog投影退役/真实双侧picker和实测滚动/错误揭示修复、Server workflow history借用JSON读取。最终实际UI215,292 / UIAPI25,455 / Host77,572＝318,319（本轮−65），外围7,780（+1），**严格326,099（−64），距236,138仍需净减89,961**；累计净少146,179（约30.95%）。真实初始−72及布局成本+8分开。非Rust生产、私有不变。两项测量只说明投影/局部存储申请量，不代表全流程性能。

详见[交接台账](../rune-simplify-handoff.md)。初始42059定向正式80/80、默认Native真实11/11、真实Server HTTP1/1、另新凭据1；新增SchemaDiff900×640真实wheel不可达三次实际保留，DB无写；布局自然高度后mounted46/47（长错误裁剪真实红），ea880 scoped reveal后正式47/47，最终唯一正式127实际通过/0未解决/0忽略。最终Native/WASM/Pro兼容通过，验证专用WGSL真实2/2（含a836同产品仅外层watchdog纠偏后长方法1/1，原超时和全部原断言保留），唯一真实方法14（默认11+验证2+HTTP1）另新凭据1、源链接投影2单列，未重复计中间绿。独立Transfer A/B/C再验6/6，未修D/E归一实际2/12和Host1/3，独立真实安全后验待跑；隔夜连接为用户低优先级未修线索，均不混声称产品闭合。无完整浏览器/EP parity/视觉/全部平台或减半完成证明。

## 第311轮实绩与未完成闸（历史验收）

第311产品源 `55dc2472`，有限测试纠偏后精确 `7402b69b`。AppState原332字段按真实owner逐项迁移，根7个全局协调/装配字段与11个领域实例；完整[字段归属台账](appstate-311-field-ownership.md)。Query和Table活动/停放整份真实payload move，世代、连接、请求、原始目标和编辑器所有权维持唯一，Workflow独立错误与inventory String不再同步镜像，消除AI无独立消费者标量镜像。此轮为所有权/可维护性专项，不把搬移或wrapper当减量/性能。

实际既有词法/语法归一口径：UI215,361 / UIAPI25,455 / Host77,568＝318,384（本轮+486）、外围累计7,779，**严格326,163（+486维护成本），距236,138仍需净减90,025**；基线472,278，已净少146,115（30.938%）。非Rust生产物理1,230及私有不变；测试、文件搬移、未合候选不计生产减量。

详见[交接台账](../rune-simplify-handoff.md)。新指定正式实际3,804不同通过（共同2,804、standalone1,000；同一注册的真实纠偏不重复计），17既有声明ignored未执行、0当前未解决实际失败（3,821唯一注册）；默认Native/WASM/Pro兼容check绿，默认CE实际link、Web TS264/264，真实普通默认56/56及验证专用WGSL5/5（61唯一真实方法，0当前指定失败/skip，聚合fb81dbfd…）；两个artifact能力不混同。原宏/借用编译红、实际磁盘SIGBUS与旧fixture真实红均保留。无完整真实Web浏览器、Editor Pro≥90%或完整React功能平价、所有驱动/平台/真实视觉及发布证明；此前Transfer A/B/C与独立D/E安全工作仍未合入，按已授权独立计划闭环，不另开无关重构。

## 第310轮实绩与未完成闸（历史验收）

第306严格327,833（+2,010）；第307严格328,189（+356）；第308严格326,012（−2,177）；第309严格325,823（−189）；第310已发布 `92e86772` 七提交，三项317,898（UI214,875 / UIAPI25,455 / Host77,568）、外围累计7,779，**严格325,677，净减146（导出真实−219，Chart性能+21、ValueSearch正确性+32、Filter正确性+20），距236,138尚需净减89,539**。非Rust物理1,230与私有不变。源码归一、测试、功能证据独立；无关搬移/注释/测试不能当减量。

详见[交接台账](../rune-simplify-handoff.md)。新指定正式2,900不同通过（UIAPI878、Host674、UI1243、Core26、standalone79），0当前指定失败，另外17既有声明忽略不计。当前精确默认Native/WASM/Pro兼容绿，实际默认a88真link；新规定21真实独立方法通过（真实导出12、ValueSearch3、Chart1、Filter4、connection1）；Tauri0.3.0 S0两真实PNG同尺寸/locale，已知局部20px差异未闭。保留首Host link SIGBUS、两GPU环境错误、离线parser错误及真实旧scope红等，不把旧失败伪称初次全绿。独立Transfer A/B/C278真绿、D/E旧Core1/12与真实PG/MySQL快照各1、旧Host1/3、独立MySQL quota1均未合入，D/E仍待真实归一修复，非全Transfer已恢复。

下一轮优先用户指定的AppState完整按领域/真实owner拆分，独立worktree按互斥字段和调用范围归属后统一精确合流/编译/真实验证；保持唯一所有者、无镜像/透传壳、数据与动作生命周期同行，明确跨域请求/响应和每tab/连接会话身份。搬移不是减量，删除冗余同步/克隆另实测。保留独立已发现的真实功能安全问题，暂不开其他未开始优化。兼容Feature缺口/私有≥90%/完整React parity/真实Web浏览器/default detached/其他平台/发布仍开放。

下文旧试点表为初次审查快照，方法有效；当前总量以本节及预算表为准。

## 决策建议

先优化表格和查询两条高频路径，同时确立 UI 中数据、状态和动作各自由谁维护。以五轮为一批，每轮独立验证和回退。第一批验证转换、复制和重复扫描，第二批验证 UI 简化能否推广，第三批开始按试点实绩扩展。未证实的减量不给承诺。

首批有三项明确的性能证据。万行表格模型只移交所有权时，峰值从 25.79 降至 12.97 MiB，但返回对象从 11.42 增至 12.96 MiB。加上标量解码和紧凑标记后，p50 从原来的 116.09 降至 6.72 ms，返回对象降至 10.10 MiB。为 20 处编辑定位原行，从 96.02 降至 4.96 ms。以上数值来自隔离 SQLite 样本，不包含 SQL、磁盘和 UI。100 行小页只省约 1 ms，实际体验要另测从点击到首帧的时间。

## 一、目标和约束

| 统计范围 | 当前生产行 | 目标上限 | 还需净减 |
|---|---:|---:|---:|
| UI、UI API、Rune Host | 323,629 | 236,138 | 87,491 |
| 加上可归属的外围增量 | 326,061 | 236,138 | 89,923 |

原基线为 472,278 行，已净减 30.96%。严格减半要求两项均小于 236,139 行。当前工作树有大批 Tauri 清理，仓库脚本会把外围变动一并计入。冻结这次清理的边界，继续保留已归属的 2,432 行外围成本。新加到内核、驱动、宏和生成模板的实现要扣减收益。保留全部已用功能和测试。只有核实所有平台、feature、公开调用方都未使用的独立迁移模块及其专属测试才可退役。

### 目标架构

| 位置 | 保留一份的职责 | 可以逐步删除的重复 |
|---|---|---|
| 具体 Driver | 解码数据库原生值、能力声明、方言与协议差异 | Host 内的引擎识别和实现分支，驱动专属校验回到驱动目录 |
| 内核 | 已授权数据的读取、行转换规则、结果来源、写入与事务校验 | 不同用例反复扫描同一份结果和重建行引用 |
| Host | 会话与权限接线、请求取消、系统资源和 UI 投递 | 重复的块遍历、直接使用 UI 编码器、逐层 JSON 重组 |
| UI API | 稳定的界面请求、结果页、可用能力、回执 | 仅供单页使用的草稿和重复的传输模型 |
| UI | 一个页面持有一份可交互状态，派生值按需生成 | 互相同步的字段、重复对话框、绘制期间的反复转换 |

源码依赖保持单向。桌面装配入口分别创建 UI 和 Host。UI 依赖 UI API 和 rune-kit，Host 通过 UI API 实现端口并调用内核。Driver 依赖 Driver API。UI API 不引用 Host、UI、内核或具体驱动。只在装配入口注册 Driver，能力缺失时不可推断为允许。保留 Web、Wapp 与已持久化结果的兼容性。已有 DesktopAdapter 分域端口继续使用。

**具体边界清理。** 按调用点区分注册与实际使用。优先处理 Host 的 `native_kv_hash.rs`、`live_data_sync/compare.rs` 及 `live.rs` 中的文件能力判断。让 Driver API 提供可验证的通用能力与结果来源，具体驱动各自实现。删除 Host 的引擎名分支及通过 bundle 反查实现的路径。新增门禁防止业务模块引用具体实现或实现的别名。现有 F-18 直接依赖检查继续保留。把导出编码与快捷键校验中 Host 对 UI 的反向引用收回纯规则层，核算新增成本。

### 统一 DTO 与 JSON 边界（2027-01-01 确认）

原生标准数据链路以一份强类型契约贯穿 Driver、内核、Host、Rune UI。相同语义的列、原始单元格、行块、表结构及筛选条件不再按层重复定义 DTO，也不得为跨层组装而先转 `serde_json::Value` 再反序列化为另一个 Rust 类型。优先复用现有 `Value`、`ColumnInfo`、结果块和元数据契约；必要时将共享类型归入无上层依赖的中立契约模块，避免新增反向依赖或绑定具体 Driver。请求、结果与 UI 独有交互状态仍各负其责，不强行合并不同语义的模型。

- 单一消费者按值移交数据所有权；多个消费者确需同时保留同一不可变结果时共享 `Arc`，约束生命周期、分块大小和缓存预算，不因共享而无限保留整份结果。Host 只投递通用数据、会话/权限证据及回执，不重复扫描、复制和包装；Grid 按可见单元格派生文本，不预先建立整页重复字符串矩阵。保留原始类型供导出、图表、编辑和写回使用。
- 原生进程内没有跨语言或网络要求，JSON 值树不是必要的传递格式。当前 `table_browsing/api.rs` 的标准 commandResult/rows 解包、`live.rs::structured_conditions` 的 DTO→JSON→DTO 以及 `live_query_command.rs` 的 JSON 结果块消费是优先核查并逐步移除的转换点。`NativeTablePage` 的显示字符串和 typed rows 并存路径逐步收敛到同一份有类型的行块；先证明现有复制、排序、过滤、二进制与 NULL 语义不回退，再移除旧存储。
- JSON 仅保留在确有需要的边界：现有 Web HTTP/SSE、MCP JSON-RPC 等外部协议；开放式 Driver 动态命令、扩展参数和 JSON Schema；已有 JSON 配置/工作流与产物的持久化兼容；数据库本身的 JSON/JSONB、文档值。持久化的旧结果采用受控兼容解码，读取后交付强类型结果；不得把兼容编码格式扩散回 Native 热路径。标准查询、读表、表结构、筛选和结果块应使用有类型接口，不以削弱第三方驱动兼容或 Web/Wapp 行为为代价。仅在协议/持久化适配器做必要编码，真正的业务值转换和显示格式化不算重复 DTO 转换。
- 分轮实施：先统一读表与筛选的标准契约（Driver API 能力、Core 用例、Host 按值投递），再统一查询流与已授权结果块读取，最后让 Grid、导出、图表、查询标签重用同一原始结果。每轮保留旧行为对照、可独立回退和必要的受控兼容边界，收口后删除重复类型和转换，不长期并存两套生产路径。Host/UI 不根据 SQLite、PG、MySQL 等引擎名分流；能力与语义由 Driver API/驱动声明。共享实现的新增生产代码计入原减半口径。
- 验证不能只数删行或假定 move/`Arc` 一定提速。对真实隔离库及同一输入，校验 NULL 与空串、精确数值、时间、真实 JSON 与二进制的区分，列顺序/重复列、计数/语句索引、结果来源/owner/epoch、鉴权、事务、取消、迟到回执、编辑/导出/恢复。记录各阶段转换次数、分配、p50/p95、峰值 RSS、首帧和多标签存活量，按照本方案第五节以及阶段末累计受影响页面 Tauri 0.3.0 同场景真实对照执行，不能用移除校验或有损转换换性能。

### Web Rune-only 与共享数据契约（2027-01-01）

- Web 前端最终只维护 Rune WASM，与 Native 共用 UI、交互状态及相同语义的公共 Rust DTO。Server 同样复用 Driver/Core 的标准业务模型；仅 HTTP 外层认证、分页、执行回执等协议语义必要时保留专有结构。Server 正常执行路径仍需保留权限、owner/lease、目标、事务、幂等、结果产物和恢复约束，不能为了零 JSON 绕过内核运行时。
- 服务端进程内使用统一 DTO，网络边界才编码。浏览器 JS 网络适配将结果块原始字节传给 WASM，由 Rust 一次解码，不做 JS 数值解析或字符串套 JSON 的往返；保留既有 HTTP/SSE 协议兼容，事件驱动取代不必要轮询，按需分块、限制缓存、断线恢复、身份/顺序和取消保持。大结果二进制协议需独立对照测量后再决定，小型控制消息继续 JSON。
- 先补齐现有 Web 基线适用能力（OIDC、连接、目录、查询/编辑、多会话、表数据、导出、ER、看板/工作流、任务和设置/Wapps），使用适合浏览器的文件、标签页与权限适配，不能复制 UI 或把桌面独有系统能力伪称已迁移。按纵切完成实际浏览器、真实隔离数据库、WASM 编译和契约验证。完成替代后删除 React Web 生产入口和无用依赖；保留历史 Tauri 0.3.0 对照证据与仍有消费者的测试/资产，不把无关 React/Tauri 删除计入 Rune 减半收益。新增公共和归属 Web 实现按原口径如实计费。

### 专项：大 Store 拆分到各域的生命周期（2027-01-01）

- 以领域状态和生命周期拆分 `AppState`，而非仅拆文件、加 wrapper 或改变命名。根 `AppState` 保留全局导航、装配/共享端口和跨域协调；页面与标签拥有其独立的状态和原始结果。桌面、Web WASM 复用同一 Rune 状态模型；禁止再复制一套 Web store。Store 的借用边界不能引入全局可变单例、循环依赖、同步镜像或不可测的额外状态转换。
- 基线 `203a769a` 与当前 `7245435` 同口径（仅 `pub struct AppState` 宏体可见顶层字段）410→399（计含数字名称的字段）；文件物理行1323→788，其中移出其他类型不是实质状态拆分。`query_editor_tabs.rs::replace_query_results` 仍逐字段 `mem::replace` 15 个结果字段。评审提出的 ResultSession 目标尚未实现，不能视作完成。
- 优先统一 QueryResultSession 按 editor tab、generation、connection/target、授权回执归属，活动与停放标签共用一份结果并整体移交，保证查找、滚动、编辑草稿、导出、图表、取消、关闭/恢复和迟到回执不串页；与 Web QueryPort 当前接线协调，不抢同一文件。TableTabSession 独立保留已绑定表、提交状态和脏草稿的语义，不强行与 SQL Tab 合并。其后按 Connection/Navigator、Settings、Dashboard、Workflow、AI、迁移和独立 Dialog 等生命期安排互不冲突的切片；每个 store 有清晰读写入口，UI 消费所需状态/派生视图。
- 验收逐域记录拆分前后顶层字段、镜像字段、直接跨域写入/同步入口和相关生产 LOC，实测标签切换、未提交修改、异步回执隔离、焦点/IME/撤销、重新打开、真实隔离数据库和 Web/WASM；测同交互对无关页面/组件的更新范围、渲染帧或派生计算次数，能度量时测内存/延迟。单纯字段嵌套或文字行数减少不算完成；无可测性能证据不声称全局重绘降低。优先选择与现有 Web/导出/筛选任务不冲突的独立域，结束后立即更新方案与验收台账。

### 专项：Data Sync / Transfer / Schema Diff 组件与模型收口（2027-01-01）

已共用 MigrationEndpointsBar、任务进度/结果/历史、Wizard 外壳与导航、NativeTransferState/EndpointState/ProfileForm/SourceDraft、UI API migration profiles/history、Core common pairing/recordset/bounds 及任务 admission。初步盘点三工具 UI 四目录约20,271物理行（包括内联测试，不等于生产LOC），以下估计只用于排任务，不计成绩：

| 优先 | 待统一、实际源码 | 估计净减 | 兼容与验收 |
| --- | --- | ---: | --- |
| P0 | Core `migration/{data_sync,data_transfer}/filter.rs` 与 `data_sync/filter_values.rs`：同形条件、10操作符、scalar/IN/number/bytes、绑定参数SQL；复用共同词汇 | 150–200 | 严格serde和范围/recordset规则、OR分组与AND、旧错误及绑定顺序；真实SQLite及适用PG/MySQL、精确整数/NULL/BLOB/拒绝、门禁 |
| P1 | `views/{data_sync,data_transfer}/recordset_editor.rs` 和 `changes.rs`：共同低阶输入/草稿/Enter绑定，Sync Host可借用 | 50–100 | 保留复合PK顺序、空白和非法limit、NaN、busy/focus/IME、翻译和键；真实挂载、真实库、WASM |
| P1 | `wizard_transfer_views::objects`、`wizard_database::objects`、`wizard_sync_objects`、`schema_diff_unified_objects_picker`：同形表行、复选框、映射状态、批量控件 | 45–85 | 不统一不同对象类型、选择政策/行身份、禁用或副作用；共用渲染低阶行、不改布局，真实操作与视觉条件恢复后对照 |
| P2 | Core Sync/Transfer `model::Endpoint` 同形类型及共用目标身份校验；SchemaDiff 仅复用适合纯身份的部分 | 20–40 | 旧JSON不变；SchemaDiff已解析Driver/Handle/Config不可强并；数据库必填/可选、准确错误、目标scope验证 |

Sync 变更集/DML冲突策略、Transfer 跨族映射/DDL与数据/SQL file/批提交、SchemaDiff 结构DAG与风险/回滚SQL及确认token是不同业务语义，不强合执行器。Job commit/Unknown/NotStarted/取消和撤销证据不能因公用展示统一为成功。根协调与Web/Core及Store轨道互不冲突，按独立小片合流，归属生产行实计后更新预算。

### 专项：退役迁移期生产 Mock 与临时并行实现（2027-01-02 用户确认）

React/Tauri → Rune 迁移曾因任务依赖尚未完工，先搭建可编译甚至具备不少行为的 Mock／临时 fallback。后续正式实现接入后，不应永久维护两套生产业务。此项是**实际生产减量**的优先来源，与文件职责拆分、单元测试外置分别核算。

- 按已运行的产品路径核查：逐域列出 React 真实功能与对应 Rune 公共端口、Core 权威业务、现有 Native/WASM 调用点、生产 feature 与插件/公开调用方、临时实现和调用者。标注「已接真实且旧实现无用」「仍调用临时实现，需先接线」「真实能力或用户面向的样例，不能冒认 Mock」「仅测试 fixture」。不要只依据函数命名或 grep 认定死代码。
- 优先删除已由真实端口替代、不可达或重复的生产 Mock、复制的模型/Store/renderer、旧回执适配与专属接线。尚依赖临时实现的页面先用已存在的共享 UI/Core 接真实端口，补足 React 等价行为，再移除旧实现；不得以静默成功、伪数据或不支持的操作冒充功能，也不删除需要的公开兼容路径。Web 不能回落 MemoryWorkspace 假装支持真实创建/修改或 SQL，真实能力由部署端声明；测试 fixture 保留在 test-only 范围。
- 六轨分别负责 Host/连接/目录/结构、UI API/Settings/Wapp、Workflow/Dashboard/Store、ER/Grid/渲染、三件套/Core、Web。每片提供实际引用链、删除前后代码量、适用 feature 与平台、对应真实库和 UI journey（Web 含实际 Server/授权，WASM 编译）；有不确定外部使用则先查合同，不盲删。只记录消除生产重复的净减，与为完成接线新增的生产行相抵；已明确弃用的 Mock 专属测试可有证据地退役，由真实行为断言接替，不通过减少覆盖率制造绿灯。
- 不引入 Host 对 Driver 的判断、不逆向依赖、不削弱权限/范围/取消/错误/真实数据语义及 React 既有功能/UI 布局。真实截图条件恢复后仍按既定五轮比较，不以结构测试代替视觉验收。

### 大文件与阶段调度计划（2027-01-02 02:10 对齐）

按完整批次推进，不因进度询问临时改变当前执行任务。新发现记入待办，根据依赖、真实消重和风险排序，在当前切片交付后安排。已推送的第289轮及独立权限修复中，五核心 crate 超过800生产行的文件 40→35；Host live.rs 6369→5823，Workflow page1112→683（editor404）。计划：290先合流、验收已完成的生产Mock退役和Grid模块；随后高优先Host live.rs的功能装配、Server sync/execution及Host Dashboard；再按实际责任拆Grid/SQL Editor/Workspace等。切分不以800为强制阈值，保持高内聚、所有权和单向依赖，以实际回归测试判定完成。询问进度仅核对，不应打断正在编译/验收的冻结版本。

### Dialog 旧壳清理与复用（2027-01-02 02:18–02:20 对齐）

先确认真实业务入口、Host 回调和 WASM/扩展消费者，再删除不再接线的迁移壳。七类用户功能不因代码减量而消失；数据库/Schema 已共用 AdminCreateDialog。单表/批量导出优先共享格式能力、列选择、文件选择、无覆盖写入、进度和错误展示；保留单/批选区差异。导入和执行 SQL 文件可共享选择器与确认反馈，不合并不同业务模型。创建用户的凭据、权限及多步骤流程仍为独立场景。

普通 Dialog 是通用弹窗容器，ConfirmDialog 已使用其基座，属于带确认/取消、审查语义和请求归属的薄层，不另造一套弹窗框架。保留实际使用的确认配方、键盘与焦点、危险操作明确确认以及现有布局。复用应减少真实重复、保持轻量，不为统一名称重写已经共用的框架。待当前冻结轮完成，按单/批导出、创建对象、导入/SQL文件等真实旅程分批验证；不计拟删除量为已完成，不使用测试 Mock 替代真实验收。

## 二、第一批，降低数据传递成本

下文路径的内核、Host、UI 分别指 `crates/datazen/src`、`crates/datazen-rune-host/src`、`crates/datazen-ui/src`。每轮输出独立差异和前后数据。轮次可拆成更小的提交，不能把多轮变化混成一次测量。

| 轮次 | 变化与删除范围 | 验收重点 |
|---|---|---|
| 1 · 表格读取 | 内核 `table_browsing/api.rs` 就地取出 results 与 rows，消费语句索引中的目标行。移除数组深拷贝和再次逐行复制。此轮不改变类型解码 | 普通表、筛选、计数与数据双语句、分块空尾、估算失败回退、缺字段错误和 SQL NULL 掩码都一致。记录分配与峰值 |
| 2 · 标量解码 | 已知行载荷统一按 JSON 类型读取常见标量，数组、对象和越界整数保留原回退。先在读表使用，再在 SQL 行块使用。移除相同的逐格通用解码，避免修改全局 serde 行为 | 以同一输入比较新旧类型、顺序、错误和导出内容。万行标量转换 p95 与分配次数各降低至少 50% 作为试验线 |
| 3 · 页面交付 | Host `live.rs` 直接装入已有 JSON。UI `data_grid/model.rs` 共用一个按值装载入口。完成归属、空页、列宽和时间来源校验后移交。确认 BoundTable 无数据读取方才收紧完成标记。直接生成单字节复制标记与稀疏预览，移除旧矩阵 | 组合后局部峰值下降至少 35%，输出存活量不升。保留原始带类型导出回执、二进制预览预算、列重排和复制权限。多标签 RSS 单独测量 |
| 4 · 结果块读取 | 将授权后的顺序读取封装为小型游标，首块按值消费。先迁查询展示与导出两个使用方，复用成立后再处理手动事务与 Wapp。删除首块克隆和重复取下一块的循环 | 查询仍检查终态与完整性，导出保留 16 MiB 限制，Wapp 保留自身可提前停止的规则。读取接口不得先收集全部块 |
| 5 · 查询编辑 | 内核 `table_editing/result_write.rs` 对一次请求中的目标行排序去重，逐块建立仅含目标原行的临时索引。Host `live_result_write.rs` 按原顺序应用，退役逐格读取全结果及全量行引用 | 20 格目标在 40 块样本中只解码 40 块原始数据，预览和提交各自重新读取。复核单格延迟、重复目标、逐项失效及中途失败。完成首次 UI 对照 |

**不得合并的语义。** 表格编辑有独立的删除审核、事务、计划指纹和会话归属。查询结果写回逐格复核原执行、有效期、权限、主键、配置版本、目标关系、schema 和已验证的来源。批量读取不能改变已应用数与首次失败的位置。预取中发现属于后续项的错误时保留原失败时序。无法证明安全复用时沿用原校验。禁止从有损文本恢复原值，禁止因合并路径向上层暴露 Driver 类型。

### 第一批之后的性能分支

- 小页仍慢时，分别比较 Host 排队、计数、schema、第一块、终态和首帧耗时。只有等待终态占主要时间时，才试验受控的只读增量展示，先验证终态后的窗口加载。取消、失败、过期和断线要撤销临时状态。
- 二进制压力仍高时，评估在既有结果协议内跳过 JSON 中间树。128 个 4 KiB BLOB 的局部结果块模型中，直接编解码的峰值为 18.02 → 2.64 MiB。普通标量的同一变更收益较小，先验证文件兼容、预算、顺序和恢复。
- 多标签内存仍高时，只回收可从有效结果原件恢复的派生数据。活动、固定、脏页和失去原件的结果受保护。不能重跑 SQL 来还原标签内容。

## 三、第二批，证明 UI 减量能够推广

| 轮次 | 优先合并 | 保留与验证 |
|---|---|---|
| 6 · 导出界面 | 合并 `views/export_dialog.rs` 和 `components/data_table/data_export_dialog.rs` 的格式、范围、列选择、进度及错误展示。一处落地后接入第二、第三个入口 | 导航整表、表格筛选与查询选区各自确定能力。保留重名列、选列顺序、取消与覆盖保护。2,365 行试点范围拟净减 300–500 行 |
| 7 · 导出执行 | 复用第 4 轮读取机制，按块覆盖已提交修改、选择行列、写入有预算的临时文件。去掉完整中间矩阵和 Host 调用 UI 编码器的路径 | 选一行时不持有全表。继续完成必要的全量校验。对比 NULL、空串、转义、编码、SQL 方言和重名列。XLSX、Parquet 保留专用写入 |
| 8 · 表格偏好 | 七项表格设置合成一个有类型的读取快照，单字段保存后返回新快照，网格读取同一份。复用已有设置控件及 rune-kit | 逐项损坏回退、跨窗口更新、路径输入、保存失败保留草稿。离开页面无需反复读取旧设置 |
| 9 · 绘制与状态 | 在创建 JSON 前判断列规则版本，按视口计算列位置。图表可用性借用有限样本。待提交摘要直接按有效编辑分组，预览或提交才生成完整请求 | 未变更帧无重复列序列化、无整批提交组装。修改、撤销、删除、时区或来源切换后立即更新。第 8、9 轮合计试验净减 200–400 行 |
| 10 · 标签所有权 | 合并活动和停放的 SQL 结果字段，按编辑器整体移交。保留独立的表格草稿以及已存在的所有权转移 | 按标签和 generation 投递，覆盖编辑、提交中切换、迟到回执、旧结果返回、未保存 SQL 的保存／放弃／取消。完成第二次 UI 对照 |

第 6、8、9 轮的 500–900 行是待验证目标，只占缺口约 0.6%–1.0%。第 7 轮若与第 6 轮涉及相同文件，按整个导出改造前后的差额结算一次。第 1–5 轮可能新增少量安全校验和类型，应从总净减中扣除。若第二个入口仍需大量条件或净增代码，停止扩展该抽象，保留独立且通过验收的性能优化。

## 四、第三批及以后，按实测覆盖率扩展

| 互斥范围 | 当前行数 | 首个推广方向 |
|---|---:|---|
| 设置、连接与引导 | 30,176 | 通用字段只定义一次显示、校验、读写和启用条件。密钥、文件选择和异步探测保留专用交互 |
| 看板、工作流与图表 | 23,438 | 共用结果、历史、展开与导出展示。按结果版本计算图表，审批与执行各自负责 |
| 迁移与同步 | 16,827 | 一份步骤定义驱动导航、内容和按钮。保留工具特有的检查、取消与恢复 |
| 查询、数据表与筛选组件 | 15,315 | 复用已验证的工具栏、导出、查找、详情与筛选展示规则 |
| 导航与对象操作 | 14,450 | 用有类型的动作定义统一菜单、快捷键和启用逻辑，执行前再次验证对象和权限 |
| 工作区状态与编辑控件 | 24,192 | 扩展标签所有权和请求生命周期。只采用已证明选区、粘贴、键盘及撤销兼容的 rune-kit 能力 |
| AI、基础控件及其余 UI | 94,733 | 先核实普通表单、弹窗和结果列表能覆盖哪些文件，再决定复用范围。审批、脱敏、平台专用交互独立保留 |
| UI API 与 Host | 104,498 | 先试无会话提示和有会话的只读统计，合并入队、失败和投递处理。清理经 bundle 暴露的实现分支。写操作与普通读取分开 |

先做两个不同入口，再判断同一模式是否能推广。首选设置与连接表单、工作流与看板结果，再处理迁移向导和导航。两类未细分的 UI 代码共有 80,848 行，含 44,666 行其他页面与组件及 36,182 行其他逻辑。必须同步拆开登记，用备份与导入、历史与结果展示、应用状态与支持函数分别验证，不能把这部分直接视为可删代码。

### 半数目标的现实约束

| 情景 | 三项预计再净减 | 调整后剩余 | 距严格目标 |
|---|---:|---:|---:|
| 四组分别净减 30%、20%、15%、6%，全覆盖 | 67,968 | 258,093 | 差 21,955 |
| 四组分别净减 40%、30%、17%、7%，覆盖九成 | 82,095 | 243,966 | 差 7,828 |
| 同一高减量假设，全覆盖 | 91,216 | 234,845 | 余 1,293 |

四组依次为页面与组件、其他 UI、UI API、Host，假设本轮外围净增为零。即使 UI API 与 Host 达到高减量假设，UI 仍要净减 79,701 行，约占现有 UI 的 36.4%。全覆盖情景中，UI 贡献 80,994 行。若只按这组比例执行，额外新增 1,294 行外围代码就会错过目标。

每五轮更新[测算表](rune-budget.html)。覆盖率用有证据适用的生产行数除以该组总行数，覆盖部分净减率用改造前后同一范围的差额计算。对照当前快照时累计所有已完成改造，后续新增的共享代码只扣一次。对尚无有效样本的类别按零估算。若缺口仍在，优先换到最大的未覆盖类别试验，不能用删功能、迁移目录、压缩排版或减少测试补差。

## 五、统一验收和回退

1. **每轮先建立对照。** 固定构建方式、数据集、窗口、字号和主题。记录同一范围前后生产行数与外围增量，使用 `python3 scripts/rune-loc/audit.py` 并核对无关清理。保留独立可回退的提交边界。
2. **验证语义和依赖。** 跑受影响的内核、UI、UI API、Host 单测和集成测试，执行 `node scripts/check-ddd-layers.mjs` 与 `node scripts/check-platform-crate-boundaries.mjs`。另查 Host 业务模块对实现别名和引擎名的使用。以旧行为为对照覆盖 NULL、空串、极端数字、时间、JSON 数组与二进制、坏掩码和错误分类。
3. **每轮受影响真实路径。** 隔离 SQLite 按变化选择打开表、翻页、编辑、切换、预览、保存或回滚、查询与导出；涉及具体驱动时补对应服务库，专属断言归驱动目录。记录成功、失败、取消和过期回执。无直接Server生产源码变更，不例行重复Server/HTTP实际；直接Server变更测试受影响路径，阶段末集中累计真实Server/HTTP验收。共享DTO/权限/资源语义正确性与受影响正式、Native/WASM/Pro兼容门槛不取消。
4. **量用户体验。** 计时从提交至首帧和完全可交互，记录 p50、p95、帧耗时、解码块数、分配与峰值 RSS。分开测 100、1,000、10,000 行和二进制样本，记录 1、5、20 个标签打开、关闭后的存活量。固定条件下重复测量，出现稳定回退时暂停推广并定位。日志不含 SQL、用户数据或凭据。
5. **阶段末累计受影响页面视觉对照。** 依据本轮用户最新验收节奏，不再每五轮例行重复；实际存在界面变化则持续记录待对照场景，阶段末与 Tauri 0.3.0 在同一数据和交互状态下真实对照，检查一级菜单、输入底色、按钮圆角、系统字体、末列填充、焦点和滚动。跨平台变更分别记录 macOS、Windows、Linux 实机结果和 wasm 编译结果，不能用交叉编译代替原生交互。
6. **结果分类。** 正确性、权限或 UI 退化直接退回该变化。只提速但净增代码的改动单列成本，达到减量但稳定拖慢关键操作的改动不得推广。最终同时核对严格减量、端到端性能、功能、架构和截图。

### 专项：超大源码模块可读性与宏审计（2027-01-02）

- 超大文件拆分是可读性和可维护性专项，不以减少代码行数为目的。按职责、依赖方向、状态所有权、可独立测试性划分；允许净增必要接口行。搬移、压行、生成器隐藏、扩大宏调用范围均不计作实质精简，不为达到减半目标牺牲可维护性。
- `a8fb876` 盘点：三 crate 正式生产324,466行、物理488,617行；物理超过800行59文件，生产超过800行23文件，超过1000行14文件。优先 Host `live.rs`（6,368生产行/13,958物理行）、UI API `lib.rs`（1,880/3,560）、Host `dashboards.rs`（1,621/2,991）、UI `graph_canvas.rs`（1,580/2,079），其后 Dashboard、Workflow、Grid、迁移状态。物理超长中部分主要是测试，首先把职责明确的测试按主题组织，不能把移出测试计为减量。
- `live.rs` 按依赖装配、端口分派、任务完整生命周期、回执转换与测试主题拆模块；保留单一装配入口及完整授权/世代语义。UI API 按领域契约归位，保留公开路径，禁止新增万能宏或容器；Dashboard/Workflow 编辑壳共用真实低阶展示，独立业务写入。Graph 共享路由、几何、箭头、card metrics，保持实际点击/焦点/A11y/导出及200表压力验收。Core/Server `jobs`/`execution`/SchemaDiff按存储、规划、对象、应用用例拆分，保持Server认证与Core边界。
- 宏专项审计比较正式基线 `203a769a`、远端与当前源码：枚举新增/扩张宏、生成器、调用数量、展开后的独立职责及实际源码度量，区分合理的重复代码抽象与被隐藏的控制流或字段。禁止以宏把显式、简单、可调试的代码换成低行数但难读实现；优先普通函数、泛型、trait、类型定义。不能根据行数推定作者动机；历史证据不足则注明。审计、分类、提方案后再逐片决定，保留既有必要序列化/DSL等宏的行为。
- 测试沿用本方案真实数据库、Native/WASM与既定截图基线。不为拆模块修改布局、行为、错误、权限或验证标准；验收以职责边界和现有真实旅程为主，统计行数作为参考而非该专项完成门槛。

### 单元测试按域外置（2027-01-02）

- 优先把超大生产源文件内成片的 `#[cfg(test)] mod tests { ... }` 移至相邻 `tests.rs` 或按职责拆分的测试子模块，正常 `#[cfg(test)] mod tests;` 保持 unit test target、私有成员可见性。对大测试块按真实领域组织，避免迁移后制造另一巨型文件，不用新 `include!` 或宏隐藏复杂度；保留已有用于源码断言的 `include_str!` 路径语义。
- 不为了拆测试扩大生产API、改fixture/断言/覆盖、跳过测试；保持原测试数与可追踪短名及模块路径，确需细分测试主题导致全路径变化时核查原 `--exact` 过滤与仓库调用并记录映射。原跨模块或真实数据库/E2E集成测试不改目标类型。
- 每个测试迁移单独提交；原正文/token、字符串与模块名验证，按同一既有 target 编译运行、比对 test list/结果；生产源码归一LOC必须保持0变化，不把测试物理搬移做减量。每轮集中验证避免产生额外独立测试程序/重复全量Native构建。六轨优先超大和高占比测试块，然后按领域收口。
