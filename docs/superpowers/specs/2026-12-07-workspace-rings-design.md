# Ringtone v0.3 设计：工作区 / 系统通知 / 完成结果 / 三圆环

日期：2026-12-07（v2：按用户要求移除 AI 对话，新增「完成结果」）
状态：待用户确认

---

## 1. 意图与为什么

Ringtone 目前是「本地待办 + 到点推钉钉/飞书 + 失败时系统通知兜底」。用户的真实工作流需要它从
「提醒器」变成「工作台」：

1. 到点必须在 **Windows 系统通知**上也响，不能只有第三方渠道。
2. 数据要 **自己掌控**：一个可迁移的工作区文件夹，装 DB 与附件；首次使用引导选择。
3. 微信推送（WxPusher）不再需要，删掉。
4. 勾选完成时记录 **完成结果**（默认必填），事后能看到「这件到底干成了什么」。
5. 设置入口挪到右上角，与主题/外观同排。
6. 原设置的位置换成 **三个圆环**（日/周/月完成度），像手表活动环。

> **AI 对话本轮不做**（用户明确延后）。设计里不留半成品入口、不留空表。

成功标准：换电脑时把工作区文件夹拷走即可完整恢复；到点既有 Toast 也有渠道推送；
每条完成的事项都有一句结果可回看；顶部一眼看出日/周/月完成度。

---

## 2. 已确认的决策（用户拍板）

| 决策点 | 选择 |
|---|---|
| 工作区存什么 | **DB + 附件全部搬进去**，完全便携 |
| 附件分类 | **按事件**（一个提醒一个文件夹） |
| 工作区迁移 | **热迁移，不重启**（VACUUM INTO + 复制附件 + 换指针 + 重开连接） |
| 空日口径 | **不计入分母**（当天无任务 → 环空心；周/月只在有任务的日上算） |
| 完成结果必填 | **设置里可关，默认开（必填）** |
| 完成结果形式 | **多行短文本**（2~3 行弹框，Enter 保存、Shift+Enter 换行） |
| AI 对话 | **本轮不做** |

---

## 3. 目标 / 非目标 / 反目标

**目标**
- 工作区：首次引导、可随时更改与热迁移、打开文件夹、失败可回退。
- 系统通知：每次到点无条件弹 Windows Toast，同时发渠道；两者互不阻塞。
- 附件：拖拽到提醒行即入库；详细编辑器里可增删、打开、查看大小。
- 完成结果：勾选完成即记录；列表、详情、总览、导出都能看到；重复任务按天分开记。
- 三圆环：日/周/月完成度，点击进月总览。
- 设置入口右上角；删微信推送。

**非目标**
- 不做 AI 对话、不做附件内容解析、不做向量检索、不做多工作区并行。
- 不做云同步、多设备并发写同一工作区。
- 不改动钉钉/飞书已有的发送与降级逻辑。
- 不做「完成结果」的统计分析图表（本轮只记录与展示）。

**反目标**（即使技术可行也算失败）
- 迁移后数据丢失或旧库被删。
- 同一次到点弹两次本地通知。
- 三圆环数字与列表/总览对不上。
- 完成结果挂到错误的日期实例上（重复任务按天必须分开）。
- 设置里关掉必填后仍被拦住不让完成。

---

## 4. 约束

- Tauri 2 + React 19 + rusqlite；`RINGTONE_DATA_DIR` 环境变量已存在，可复用为「工作区根」。
- SQLite 单连接放在 `Mutex<Connection>`（`AppState`）；热迁移必须在持锁期间完成复制。
- Windows 上运行中的 DB 文件不可稳妥搬；统一用 `VACUUM INTO` 产出干净副本。
- 不允许批量删除；迁移采用「复制到新目录 + 成功后改指针」，旧目录保留由用户自行清理。
- `wxpusher` 删除后，旧库中该渠道行在迁移中清理，发送记录（`send_log`）保留。
- 附件拖拽落点用 Tauri `onDragDropEvent`（物理像素）＋ `elementFromPoint`（CSS 像素），
  需按 `devicePixelRatio` 换算。
- 改动 `set_task_done` / `set_occurrence_done` 签名后，必须全局搜调用点（含测试与 `api.ts`）。

---

## 5. 方案（考虑过的做法与取舍）

### 5.1 工作区存储位置
- **A. 只放附件，DB 留 AppData**：迁移快、无锁问题；但「拷走就换机器」做不到。
- **B. DB + 附件全在工作区（采用）**：完全便携；代价是迁移要处理运行中连接，用 `VACUUM INTO` 解决。

### 5.2 工作区指针放哪
- **A. 工作区里放指针指向自己**：循环依赖，首次无从下手。
- **B. `app_config_dir()/workspace.json` 指针（采用）**：启动先读指针再决定 DB 路径；
  缺失 = 首次运行，进入引导；损坏 → 回退默认目录并提示。

### 5.3 附件目录命名
- **A. 纯任务 id**：`#12/` 稳定但难读。
- **B. `<清洗后的标题>#<id>`（采用）**：可读且唯一；首次上传时定名，标题后续改名不重命名目录。

### 5.4 完成结果存哪
- **A. 只存 `tasks.done_note`**：非重复任务够用；重复任务会把历史结果覆盖掉。
- **B. 只存 `occurrences.done_note`**：重复任务正确；但没有实例的任务（未设时刻）无处可存。
- **C. 两处并存、按任务类型取一处（采用）**：非重复 → `tasks.done_note`；重复 → 当天
  `occurrences.done_note`；`list_tasks` 按规则带出，单一来源不串味。

### 5.5 三圆环统计来源
- **A. 前端按列表累加**：要额外拉整月数据，口径易与后端不一致。
- **B. 后端 `progress_rings` 复用 `count_by_day`（采用）**：与列表/周条/总览同一套展开逻辑。

---

## 6. 详细设计

### 6.1 工作区与引导

**指针文件** `app_config_dir()/workspace.json`
```json
{ "path": "D:/RingtoneData", "version": 1 }
```

**启动顺序**（`lib.rs::run` 的 setup）
1. `RINGTONE_DATA_DIR` 环境变量优先（保留给截图/演示）。
2. 否则读指针；有 → 用 `path`；无 → 用 `app_data_dir()` 作为**临时**工作区，前端弹首启引导。
3. `db::open(<workspace>/ringtone.db)` + `db::migrate`。
4. 指针与 `settings.workspace.path` 双写；不一致以指针为准并回写。

**目录结构**
```
<workspace>/
  ringtone.db           (+ WAL/SHM)
  attachments/
    <标题>#<任务id>/    1 个提醒 1 个目录，里面平铺该提醒的附件
  exports/              导出物默认落点
  工作区说明.txt        一句话说明 + 备份提示
```

**首次引导 `Welcome.tsx`**
- 全屏遮罩；默认建议 `Documents\Ringtone`；按钮「用这个文件夹」/「选择其他文件夹…」。
- 允许「先用默认位置」，之后在设置里改。

**命令**
| 命令 | 作用 |
|---|---|
| `workspace_info()` | 当前路径、是否首次、子目录状态 |
| `workspace_pick()` | 目录选择框（tauri-plugin-dialog） |
| `workspace_set(path, migrate)` | 设/换工作区；`migrate=true` 走热迁移 |
| `workspace_open()` | 资源管理器打开工作区 |
| `workspace_validate(path)` | 可写性、是否已有 `ringtone.db`（提示复用/另起） |

**热迁移 `workspace_set(path, migrate=true)`**
1. 校验新路径可写、不同于当前、不在当前工作区内部（防自我嵌套）。
2. 持 `AppState.conn` 锁 → `PRAGMA wal_checkpoint(TRUNCATE)` → `VACUUM INTO '<new>/ringtone.db'`。
3. 递归复制 `attachments/`（Rust `fs::copy`，逐文件）。
4. 写 `workspace.json` + `settings.workspace.path`。
5. `Connection::open(new)` 替换锁内旧连接（drop 即关闭）。
6. 任一步失败 → 不写指针，旧库继续可用，错误回前端。

**回退**：旧目录从不删除；设置页显示「上一处工作区」，支持一键切回。

### 6.2 附件

**表**
```sql
CREATE TABLE attachments (
  id       INTEGER PRIMARY KEY AUTOINCREMENT,
  task_id  INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  name     TEXT    NOT NULL,          -- 原始文件名
  rel_path TEXT    NOT NULL,          -- attachments/<dir>/<file>，相对工作区
  size     INTEGER NOT NULL DEFAULT 0,
  added_ms INTEGER NOT NULL
);
CREATE INDEX idx_att_task ON attachments(task_id);
```

**命令**：`attachment_list`、`attachment_add(task_id, paths[])`、`attachment_remove(id)`
（删文件 + 删行）、`attachment_open(id)`、`attachment_reveal(id)`。

**拖拽**
- 注册 `onDragDropEvent`；`over` 时按 `devicePixelRatio` 换算然后用 `elementFromPoint` 找
  `[data-task]`，高亮该行（`.drop-target`）。
- `drop` → `attachment_add` → 刷新列表与详情。
- 落在非任务区域 → 忽略并提示。

**详细编辑 `TaskDetail.tsx`**
- 全屏面板：标题、备注（多行）、日期、时刻、重复规则（复用 `Repeat.tsx`）、提前提醒、
  通知渠道、星标、**完成结果**、附件列表（大小/打开/移除/添加）。
- 入口：右键「详细编辑…」、双击标题、行内附件按钮。
- 保存走 `update_task`；附件与完成结果走各自命令。

### 6.3 完成结果

**为什么**：勾完成只留一个 ✅，事后完全不知道「干成了什么、卡在哪」。加一句结果，
回顾和对外汇报都能直接用。

**表 / 列**
```sql
-- 迁移 V8
ALTER TABLE tasks       ADD COLUMN done_note TEXT NOT NULL DEFAULT '';
ALTER TABLE occurrences ADD COLUMN done_note TEXT;
```
- 非重复任务：写在 `tasks.done_note`。
- 重复任务：写在**当天那条 `occurrences.done_note`**，按天独立，互不覆盖。
- `stop_repeat` 停止重复时，把最近一次实例的结果复制到 `tasks.done_note`（保留可见）。
- `list_tasks(day)` 返回的 `Task.done_note` 按上面规则取源：重复任务取当天实例，否则取任务行。

**设置**
- `settings` 键 `done.note_required`，默认 `"1"`（必填）；设置 → 通用里一个开关。
- 命令：`done_note_required()` / `set_done_note_required(bool)`。

**命令签名变更**（会波及测试与前端）
```rust
set_task_done(id: i64, done: bool, note: Option<String>)
set_occurrence_done(task_id: i64, day: String, done: bool, note: Option<String>)
```
- 后端校验：`done = true` 且 `done.note_required = 1` 且 `note.trim().is_empty()` → 返回错误
  「请填写完成结果」。前端正常路径不会走到这条（先弹框再提交），这是兜底。
- `done = false`（取消完成）：`done_note` **保留不清**，再次勾选时预填上次结果。

**交互 `DoneNote.tsx`**
- 居中弹框（非全屏），显示任务标题 + 3 行 textarea；`Enter` 保存、`Shift+Enter` 换行、`Esc` 取消。
- 必填：内容为空时「完成」置灰；不必填：多一个「跳过」。
- 勾选框流程：标记完成 → 打开弹框（预填上次结果）→ 确认后调 `set_task_done(id, true, note)`。
- 取消完成 → 直接调 `set_task_done(id, false)`，不弹框。

**展示**
- 列表已完成行：标题下方一行灰色小字显示结果，单行截断，`title` 悬停看全文。
- 详情面板：`textarea` 随时可改，保存即落库（不改完成状态）。
- 月总览当天任务列表：同样显示结果。
- 导出：Markdown 在已完成条目下加 `  完成结果：…`；CSV 增加「完成结果」列。
  导入不读该列（只新增不覆盖，与现有规则一致）。
- 敏感度：结果只是本机文本，不上传任何地方。

**统计**：三圆环只数完成数量，不读结果内容（结果为空不算未完成——必填在入口保证）。

### 6.4 系统通知（始终弹）

`deliver.rs` 改造：
- 每次到点：**先** `notify_local`（标题 + 时间 + 备注，截断复用 `scheduler::notify_body`），
  再走渠道；本地失败不影响渠道，渠道失败不影响本地。
- 启动时 `is_permission_granted`，未授予则请求一次；被拒后只在设置页提示，不反复弹。
- 本地成功/失败都写 `send_log`（`channel_id = NULL`，`result = 'sent'/'failed'`，
  `detail` 前缀「本机通知」）。
- 同一次 `occurrence` 只发一次本地：复用 `occurrences` 幂等锚点，不新增去重表。

### 6.5 删除微信推送

- 删 `src-tauri/src/channel/wxpusher.rs`，从 `channel/mod.rs` 摘除分支。
- 删命令 `save_wxpusher_channel` 与注册；`models.rs::normalize_notify_channels` 不再接受 `wxpusher`。
- 前端：删 `Settings.tsx` 微信卡片/表单、`api.ts` 的 `saveWxpusherChannel`/`parseWxpusherConfig`、
  `KIND_LABEL.wxpusher`。
- 迁移 **V7**：`DELETE FROM channels WHERE kind='wxpusher'`（`push_jobs` 级联清掉；
  `send_log` 保留作历史）。README / CHANGELOG 同步说明。

### 6.6 设置入口挪到右上角

- `TitleBar` 新增 `onSettings`，齿轮 `IconSliders` 与 主题/外观/浮窗/置顶 同排。
- **移除标题栏的月总览图标**：入口改由三圆环点击承担，给设置腾位置（460px 窄窗）。
- 失败徽标（`failures`）从 hero 按钮移到齿轮上（小红点数字）。
- hero 移除「设置」按钮。
- 顺序（左→右）：`Ringtone … [设置] [主题] [外观] [浮窗] [置顶] [最小化] [关闭]`。

### 6.7 三圆环

**命令** `progress_rings() -> {day:{done,total}, week:{done,total}, month:{done,total}}`
- 复用 `db::count_by_day(conn, from, to)`（已排除隐藏任务、含重复任务展开）。
- 周 = 本周一…本周日；月 = 1 日…月末；日 = 今天。
- 空日 `total=0`，对 sum 无贡献（即「空日不计分母」）。

**组件 `ProgressRings.tsx`**
- SVG 三同心圆弧，半径 26 / 20 / 14，环宽 5，`stroke-dasharray` 表百分比，`linecap: round`。
- 配色：日 `#ff453a`、周 `#32d74b`、月 `#0a84ff`（深浅主题各一组变量）。
- 中心显示日完成率（如 `75%`），下方三行小图例 `日 3/4 · 周 12/20 · 月 41/60`。
- `total=0` → 空心环 + `—`。点击整块 → 月总览。

**hero 布局**：`grid-template-columns: auto minmax(0,1fr)`，左 = 圆环块（约 118px），
右 = 下一条提醒；删除原「今日进度」格。

### 6.8 需要同步的文档与测试

- `README.md`：功能表、截图说明、设置位置、删微信、工作区、完成结果、圆环。
- `CHANGELOG.md`：新增段落 + **移除微信推送**（用户可见的移除必须写）。
- `docs/` 补 `M7-workspace-rings-report.md`。
- Rust 单测：工作区路径解析、`VACUUM INTO` 迁移、附件命名去重、
  `progress_rings` 空日口径、完成结果必填校验与按天隔离、`stop_repeat` 结果迁移。
- 前端：`pnpm exec tsc --noEmit` + `pnpm build`；Rust 四条：
  `cargo fmt --check` / `cargo check` / `cargo clippy --all-targets` / `cargo test`。

---

## 7. 风险与缓解

| 风险 | 缓解 |
|---|---|
| 迁移时断电导致新库不完整 | 指针最后写；旧库永不删；设置页可切回 |
| 拖拽落点在缩放显示器上算错 | `devicePixelRatio` 换算 + `elementFromPoint`；失败提示去详情页添加 |
| 必填打断连续勾选 | Enter 即存；设置里可一键关掉必填 |
| 完成结果挂错日期（重复任务） | 只写当天 `occurrence`，单测覆盖跨天两次完成 |
| 删 wxpusher 误删用户渠道 | 只删 `kind='wxpusher'`；发送记录保留；CHANGELOG 明写 |
| 三圆环与列表数字不一致 | 后端复用同一 `count_by_day`，单测比对 |

---

## 8. 留给实现者的裁量

- 附件目录名清洗规则、同名文件后缀格式。
- 首次引导是否允许「稍后设置」（当前允许，默认 AppData）。
- 完成结果弹框的快捷键细节与「预填上次结果」的边界。
- 圆环动画（首帧从 0 扫到目标值，可选）。
- 完成结果在列表里显示多少字后截断。
