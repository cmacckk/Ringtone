# Ringtone v0.3（工作区 / 系统通知 / 完成结果 / 三圆环）Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 把 Ringtone 从「提醒器」升级成工作台：可迁移工作区（DB+附件）、到点必弹系统通知、完成时记录结果、右上角设置入口、顶部日/周/月三圆环。

**Architecture:** 工作区根由 `%APPDATA%\ringtone\workspace.json` 指针决定，SQLite 与附件都在工作区内；迁移用 `VACUUM INTO` 在持锁状态下热切换。系统通知从「兜底」改成「每次无条件先弹」，渠道推送并行进行。完成结果按「非重复→tasks、重复→当天 occurrence」单源存储。三圆环统计复用 `db::count_by_day`，保证与列表一致。

**Tech Stack:** Tauri 2 · React 19 · TypeScript · rusqlite 0.32 · SVG（手写，不引图表库）

**Spec:** `docs/superpowers/specs/2026-12-07-workspace-rings-design.md`

## Global Constraints

- 平台只保证 Windows 10+；不改动 macOS/Linux 的行为分支。
- Rust 新增非测试代码不 `unwrap()`/`expect()`，错误统一 `Result<T, String>` 或 `rusqlite::Result<T>`。
- **迁移编号一次性占满**：本计划把所有 schema 变更（v7/v8/v9）都放在 Task 1，避免「先发 v8 再补 v7」导致老库跳过 v7。
- 新增迁移必须同时改 `db::SCHEMA_VERSION`；`migrate()` 末尾自检会拦住不一致。
- 改任何函数签名后，全局搜调用点，**包含测试代码和 `src/api.ts`**。
- 附件只**复制**不移动、不软链；迁移只复制，旧工作区永不删除。
- 禁止批量删除：删附件只删单条明确路径；测试清理只删自己创建的临时目录。
- 前端不新增依赖（不装 markdown/图表/日期库）。
- 所有新增用户可见文案用简体中文。
- 提交信息用文件传入：`cat > /tmp/msg <<'EOF' … EOF` 后 `git commit -F /tmp/msg`，消息内不含反引号。
- 前端没有测试框架：前端任务的验证 = `pnpm exec tsc --noEmit` + `pnpm build` + 任务内列出的手动检查项。
- Rust 命令统一用 `cargo test --manifest-path src-tauri/Cargo.toml <filter>`；格式化 `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check`。

## Review Focus

这些是 spec 没说透、但真人用起来最容易被咬到的地方；每条都在对应任务里有一条测试或手动检查：

1. 选中的工作区**已存在** `ringtone.db`：必须提示「复用已有数据」，不能静默覆盖或另起空库。
2. 把附件拖到**重复任务展开出来的行**：必须挂到该任务本身，不能按当天日期新建任务。
3. 必填开启时，取消完成后再勾选：弹框要**预填上次结果**，不是空白。
4. 同一重复任务昨天、今天各完成一次：两条结果互不覆盖，各天显示各天的。
5. 周跨月（如 2026-12-31 周四那周跨进 2027-01）：周环按周一~周日取 7 天，月环只取当月，互不污染。
6. 系统通知权限被拒：不崩溃、不每次启动重复弹，只在设置页提示。

---

### Task 1: Schema v7–v9 + `done_note` 数据层

**Files:**
- Modify: `src-tauri/src/db.rs:24`（SCHEMA_VERSION）、`:28-33`（MIGRATIONS 数组）、`:106`（SELECT_TASK）、`:211-235`（row_to_task）、`:299-345`（tasks_on_day）、`:603-628`（set_done）、`:645-727`（set_occurrence_done）、`:745-758`（stop_repeat）、文件末尾 `mod tests`
- Modify: `src-tauri/src/models.rs:6-38`（`Task` 加 `done_note`）
- Modify: `src-tauri/src/port.rs:174`（调用点补参数）

**Interfaces:**
- Produces:
  - `pub const SCHEMA_VERSION: i64 = 9;`
  - `pub struct Task { … pub done_note: String }`
  - `pub fn set_done(conn: &Connection, id: i64, done: bool, note: &str) -> rusqlite::Result<usize>`
  - `pub fn set_occurrence_done(conn: &Connection, task_id: i64, day: &str, done: bool, note: &str) -> rusqlite::Result<usize>`
  - `pub fn done_note_required(conn: &Connection) -> rusqlite::Result<bool>`（键 `done.note_required`，缺省 `true`）
  - `pub fn set_done_note_required(conn: &Connection, required: bool) -> rusqlite::Result<()>`
  - 表 `attachments(id, task_id, name, rel_path, size, added_ms)`

- [ ] **Step 1: 写失败测试（db.rs 的 `mod tests` 内，复用现有 `mem()` 与 `task_at()` 辅助）**

```rust
#[test]
fn schema_v7_removes_wxpusher_channels() {
    // mem() 已经迁到 v9，所以这里直接验 v7 的 SQL 本身。
    let conn = mem();
    conn.execute(
        "INSERT INTO channels (name, kind, enabled, priority, config_json)
         VALUES ('微信推送','wxpusher',1,100,'{}'), ('钉钉','dingtalk',1,100,'{}')",
        [],
    ).unwrap();
    conn.execute_batch(MIGRATION_V7).expect("v7 执行失败");
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM channels WHERE kind='wxpusher'", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 0, "v7 必须清掉旧库里的微信渠道行");
    let keep: i64 = conn.query_row("SELECT COUNT(*) FROM channels WHERE kind='dingtalk'", [], |r| r.get(0)).unwrap();
    assert_eq!(keep, 1, "v7 不能误删其它渠道");
}

#[test]
fn done_note_round_trips_on_task() {
    let conn = mem();
    let id = task_at(&conn, "写周报", 0, "[0]");
    set_done(&conn, id, true, "写完了 3 页").expect("完成失败");
    assert_eq!(get(&conn, id).unwrap().unwrap().done_note, "写完了 3 页");
    set_done(&conn, id, false, "").expect("取消完成失败");
    assert_eq!(get(&conn, id).unwrap().unwrap().done_note, "写完了 3 页",
        "取消完成不能清掉结果，再次勾选要能预填");
}

#[test]
fn done_note_is_per_occurrence_day() {
    let conn = mem();
    let id = task_at(&conn, "每日巡检", 3_600_000, "[0]");
    conn.execute("UPDATE tasks SET repeat_rule=?1 WHERE id=?2",
        params![r#"{"freq":"daily","interval":1,"byday":[],"until":null}"#, id]).unwrap();
    let today = crate::time::today_local();
    let yesterday = crate::time::shift_day(&today, -1).unwrap();
    set_occurrence_done(&conn, id, &yesterday, true, "昨天正常").expect("昨天完成失败");
    set_occurrence_done(&conn, id, &today, true, "今天有告警").expect("今天完成失败");
    let y = list_by_day(&conn, &yesterday).unwrap();
    let t = list_by_day(&conn, &today).unwrap();
    assert_eq!(y.iter().find(|x| x.id == id).unwrap().done_note, "昨天正常");
    assert_eq!(t.iter().find(|x| x.id == id).unwrap().done_note, "今天有告警",
        "重复任务的结果必须按天独立，不能互相覆盖");
}

#[test]
fn stop_repeat_carries_latest_note_to_task_row() {
    let conn = mem();
    let id = task_at(&conn, "每周复盘", 3_600_000, "[0]");
    conn.execute("UPDATE tasks SET repeat_rule=?1 WHERE id=?2",
        params![r#"{"freq":"weekly","interval":1,"byday":[1],"until":null}"#, id]).unwrap();
    let today = crate::time::today_local();
    set_occurrence_done(&conn, id, &today, true, "本周复盘完成").expect("完成失败");
    stop_repeat(&conn, id).expect("停止重复失败");
    assert_eq!(get(&conn, id).unwrap().unwrap().done_note, "本周复盘完成",
        "停止重复后历史结果不能丢");
}

#[test]
fn done_note_required_defaults_true_and_persists() {
    let conn = mem();
    assert!(done_note_required(&conn).unwrap(), "默认必须必填");
    set_done_note_required(&conn, false).unwrap();
    assert!(!done_note_required(&conn).unwrap());
}

#[test]
fn attachments_table_has_task_index() {
    let conn = mem();
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name='idx_att_task'",
        [], |r| r.get(0)).unwrap();
    assert_eq!(n, 1, "v9 必须给 attachments(task_id) 建索引");
}
```

- [ ] **Step 2: 跑测试确认失败**

Run: `cargo test --manifest-path src-tauri/Cargo.toml done_note -- --nocapture`
Expected: 编译失败（`done_note` 字段/函数不存在）。

- [ ] **Step 3: 实现迁移与数据层**

在 `db.rs` 顶部：`SCHEMA_VERSION = 9`；`MIGRATIONS` 追加三条：

```rust
/// v7：删除微信推送（WxPusher）渠道。发送记录（send_log）保留作历史。
const MIGRATION_V7: &str = r#"DELETE FROM channels WHERE kind='wxpusher';"#;

/// v8：完成结果。非重复任务写 tasks，重复任务写当天 occurrence。
const MIGRATION_V8: &str = r#"
ALTER TABLE tasks       ADD COLUMN done_note TEXT NOT NULL DEFAULT '';
ALTER TABLE occurrences ADD COLUMN done_note TEXT;
"#;

/// v9：附件登记表（文件本体在工作区 attachments/ 下）。
const MIGRATION_V9: &str = r#"
CREATE TABLE attachments (
  id       INTEGER PRIMARY KEY AUTOINCREMENT,
  task_id  INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  name     TEXT    NOT NULL,
  rel_path TEXT    NOT NULL,
  size     INTEGER NOT NULL DEFAULT 0,
  added_ms INTEGER NOT NULL
);
CREATE INDEX idx_att_task ON attachments(task_id);
"#;
```

实现要点（照这些规则写，不要自行发挥）：
- `SELECT_TASK` 末尾列加 `done_note`；`row_to_task` 读 `done_note`。
- `tasks_on_day`：新增 `notes: HashMap<i64, String>`，SQL 取当天 `occurrences` 里
  `done_ms IS NOT NULL AND done_note IS NOT NULL AND done_note <> ''` 的行，
  同一 task_id 取 `done_ms` 最大的一条。最后对每行：
  `if let Some(n) = notes.get(&t.id) { t.done_note = n.clone() } else if !t.done { t.done_note.clear() }`。
- `set_done`：`done=true` 时 `UPDATE tasks SET done=1, done_note=?2, updated_ms=?3`；
  `done=false` 时只改 `done`/`updated_ms`，**不动 `done_note`**。其余逻辑（作废/重建实例）不变。
- `set_occurrence_done`：`done=true` 的 UPDATE 与 INSERT 都写 `done_note=?`；`done=false` 不动结果。
- `stop_repeat`：清规则前先
  `UPDATE tasks SET done_note = COALESCE((SELECT done_note FROM occurrences WHERE task_id=?1 AND done_note IS NOT NULL AND done_note<>'' ORDER BY done_ms DESC LIMIT 1), done_note) WHERE id=?1`。
- `done_note_required` / `set_done_note_required` 走 `setting_get`/`setting_set`，键 `done.note_required`，
  缺省 `true`（`"1"` 为真，其它为假）。
- `port.rs:174` 的 `db::set_done(conn, task.id, true)` 改成 `db::set_done(conn, task.id, true, "")`。
- **改签名会波及全部既有测试调用点**（`db.rs` 里 `set_done(` 14 处、`set_occurrence_done(` 4 处）：
  统一补末尾参数 `""`。先 `rg -n "set_done\(|set_occurrence_done\(" src-tauri/src` 查全，别只改眼前两处。

- [ ] **Step 4: 跑测试确认通过**

Run: `cargo test --manifest-path src-tauri/Cargo.toml -- --nocapture`
Expected: 全绿，含既有 160 个测试。

- [ ] **Step 5: Commit**

```bash
cat > /tmp/m1 <<'EOF'
feat: schema v7-v9（完成结果/附件表/删微信渠道）
EOF
git add src-tauri/src/db.rs src-tauri/src/models.rs src-tauri/src/port.rs
git commit -F /tmp/m1
```

---

### Task 2: 完成结果命令 + 必填校验 + API

**Files:**
- Modify: `src-tauri/src/commands.rs:94-103`（set_task_done）、`:126-139`（set_occurrence_done）、新增两个命令与一个纯校验函数
- Modify: `src-tauri/src/lib.rs:185-205`（handler 注册）
- Modify: `src/api.ts:65-130`（Task 类型、两个 done 函数、两个开关函数）

**Interfaces:**
- Consumes: Task 1 的 `db::set_done(conn,id,done,note)`、`db::set_occurrence_done(conn,task_id,day,done,note)`、`db::done_note_required`、`db::set_done_note_required`
- Produces:
  - Tauri 命令 `set_task_done(id, done, note: Option<String>)`
  - Tauri 命令 `set_occurrence_done(task_id, day, done, note: Option<String>)`
  - Tauri 命令 `done_note_required() -> bool`、`set_done_note_required(required: bool)`
  - `pub(crate) fn validate_done_note(required: bool, done: bool, note: &str) -> Result<(), String>`
  - TS: `setTaskDone(id, done, note?)`、`setOccurrenceDone(taskId, day, done, note?)`、`doneNoteRequired()`、`setDoneNoteRequired(v)`

- [ ] **Step 1: 写失败测试（commands.rs 末尾 `mod tests`，没有就新建）**

```rust
#[cfg(test)]
mod tests {
    use super::validate_done_note;

    #[test]
    fn required_rejects_empty_and_whitespace() {
        assert!(validate_done_note(true, true, "").is_err());
        assert!(validate_done_note(true, true, "   \n").is_err(), "只有空白也算没填");
        assert!(validate_done_note(true, true, "已上线").is_ok());
    }

    #[test]
    fn required_ignores_undo_and_optional() {
        assert!(validate_done_note(true, false, "").is_ok(), "取消完成不该被拦");
        assert!(validate_done_note(false, true, "").is_ok(), "关掉必填后允许空");
    }
}
```

- [ ] **Step 2: 跑测试确认失败**

Run: `cargo test --manifest-path src-tauri/Cargo.toml validate_done_note -- --nocapture`
Expected: 编译失败（函数不存在）。

- [ ] **Step 3: 实现命令与校验**

```rust
pub(crate) fn validate_done_note(required: bool, done: bool, note: &str) -> Result<(), String> {
    if required && done && note.trim().is_empty() {
        return Err("请填写完成结果".to_string());
    }
    Ok(())
}
```

- `set_task_done(state, id, done, note: Option<String>)`：`let note = note.unwrap_or_default();`
  先读 `db::done_note_required(&conn)?`，`validate_done_note(required, done, &note)?`，再调 db。
- `set_occurrence_done(state, task_id, day, done, note: Option<String>)`：同上（先 `time::validate_day(&day)?`）。
- 新增：

```rust
#[tauri::command]
pub fn done_note_required(state: State<'_, AppState>) -> Result<bool, String> { … }

#[tauri::command]
pub fn set_done_note_required(state: State<'_, AppState>, required: bool) -> Result<(), String> { … }
```

- `lib.rs` 注册 `commands::done_note_required, commands::set_done_note_required,`。
- `api.ts`：`Task` 加 `done_note: string;`；函数改为：

```ts
export const setTaskDone = (id: number, done: boolean, note?: string) =>
  invoke<void>("set_task_done", { id, done, note: note ?? null });
export const setOccurrenceDone = (taskId: number, day: string, done: boolean, note?: string) =>
  invoke<void>("set_occurrence_done", { taskId, day, done, note: note ?? null });
export const doneNoteRequired = () => invoke<boolean>("done_note_required");
export const setDoneNoteRequired = (required: boolean) =>
  invoke<void>("set_done_note_required", { required });
```

- [ ] **Step 4: 跑测试确认通过**

Run: `cargo test --manifest-path src-tauri/Cargo.toml validate_done_note -- --nocapture`
Expected: PASS（2 个）。
再 Run: `pnpm exec tsc --noEmit`
Expected: 通过（`App.tsx` 传 2 个参数仍合法，第 3 个可选）。

- [ ] **Step 5: Commit**

```bash
cat > /tmp/m2 <<'EOF'
feat: 完成结果命令与必填开关
EOF
git add src-tauri/src/commands.rs src-tauri/src/lib.rs src/api.ts
git commit -F /tmp/m2
```

---

### Task 3: 完成结果弹框 + 详细编辑面板

**Files:**
- Create: `src/DoneNote.tsx`
- Create: `src/TaskDetail.tsx`
- Modify: `src/App.tsx:402-417`（onToggle）、`:484-503`（openEditor）、`:753-1030`（行渲染加结果小字、双击进详情）、`:1033-`（taskMenu 加「详细编辑…」）
- Modify: `src/styles.css`（`.done-note`、`.done-note-line`、`.detail-*`）

**Interfaces:**
- Consumes: Task 2 的 `setTaskDone(id, done, note?)`、`setOccurrenceDone(taskId, day, done, note?)`、`updateTask`、`stopRepeat`、`REPEAT_PRESETS`（复用现有编辑表单组件）
- Produces:
  - `<DoneNote task={{id,title,repeat_rule,day}} initial={string} required={boolean} onCancel onConfirm={(note|null)=>void} />`
  - `<TaskDetail task={Task} day={string} onClose onSaved={(updated: Task|null)=>void} />`

- [ ] **Step 1: 实现 `DoneNote.tsx`（纯展示组件，无副作用）**

- 居中遮罩 + 卡片；标题「完成：<任务标题>」；`textarea` 3 行，挂载即聚焦。
- `Enter`（无 Shift）→ `onConfirm(value.trim())`；`Shift+Enter` 换行；`Esc` → `onCancel`。
- `required=true` 且 trim 为空 → 主按钮 disabled，提示「请填写完成结果」。
- `required=false` → 主按钮文案「完成」，另给「跳过」按钮 → `onConfirm(null)`。
- `initial` 非空时预填（Review Focus 3）。

- [ ] **Step 2: 实现 `TaskDetail.tsx`**

- 全屏 `.panel` 结构（复制 Settings.tsx 的 panel/panel-head 结构）。
- 字段：标题、备注（textarea）、日期（`type=date`，重复任务只读）、时刻（`type=time`）、
  重复规则（复用 `Repeat.tsx`）、提前提醒（复用 `REMIND_PRESETS`）、通知渠道、星标、
  **完成结果 textarea**、底部「保存 / 停止重复 / 删除」。
- 保存：`updateTask(task.id, input)`；若 `done_note` 变了且 `task.done`，
  额外调 `setTaskDone`/`setOccurrenceDone` 把结果写进对应实例。
- `TaskDetail.tsx` 完成后：`src/Overview.tsx` 当天任务列表也要在已完成条目下显示
  `done_note`（只加一行小字，不改网格统计）。
- 删除：`window.confirm` 后 `deleteTasks([task.id])`，成功后 `onSaved(null)`。

- [ ] **Step 3: 接进 `App.tsx`**

- `onToggle`：标记完成时先不要直接调后端，改为 `setDoneTarget(task)` 打开 `DoneNote`
  （`required` 由 `doneNoteRequired()` 于挂载时取一次存 state；`initial = task.done_note`）。
  `DoneNote.onConfirm` 里：`task.repeat_rule !== null ? setOccurrenceDone(task.id, day, true, note) : setTaskDone(task.id, true, note)`。
  取消完成走 `setTaskDone(task.id,false)` / `setOccurrenceDone(...,false)`，不弹框。
- 已完成的列表行：标题下加 `<span className="done-note-line" title={t.done_note}>{t.done_note}</span>`
  （仅 `t.done && t.done_note` 时渲染）。
- 双击标题 → `setDetail(task)`；右键菜单「编辑」保留内联，新增「详细编辑…」→ `setDetail(task)`。
- 渲染 `detail ? <TaskDetail … onSaved={(u)=>{setDetail(null); void reload(day);}} /> : null`。
- `showSettings/showAppearance/showOverview/detail` 四者互斥：打开其一时把其余置 false。

- [ ] **Step 4: 验证**

Run: `pnpm exec tsc --noEmit && pnpm build`
Expected: 均通过。
手动检查：① 勾完成弹框、Enter 保存、列表出现结果；② 取消完成再勾选，弹框预填上次结果；
③ 关掉必填（Task 9 的开关还没做时先临时改库里 `done.note_required=0` 验证）后勾选直接完成。

- [ ] **Step 5: Commit**

```bash
cat > /tmp/m3 <<'EOF'
feat: 完成结果弹框与详细编辑面板
EOF
git add src/DoneNote.tsx src/TaskDetail.tsx src/App.tsx src/styles.css
git commit -F /tmp/m3
```

---

### Task 4: 导出带完成结果

**Files:**
- Modify: `src-tauri/src/port.rs:34-100`（markdown/csv 导出）、`:105-200`（import 忽略新列）
- Test: `src-tauri/src/port.rs` 的 `mod tests`

**Interfaces:**
- Consumes: `Task.done_note`（Task 1）
- Produces: Markdown 已完成条目下多一行 `  完成结果：…`；CSV 表头追加 `done_note` 列

- [ ] **Step 1: 写失败测试**

```rust
#[test]
fn export_markdown_includes_done_note() {
    let conn = mem();
    let id = db::task_at(&conn, "交周报", 0, "[0]");
    db::set_done(&conn, id, true, "已交给王经理").unwrap();
    let md = export_markdown(&conn).unwrap();
    assert!(md.contains("完成结果：已交给王经理"), "Markdown 要带完成结果：\n{md}");
}

#[test]
fn export_csv_has_done_note_column() {
    let conn = mem();
    let id = db::task_at(&conn, "交周报", 0, "[0]");
    db::set_done(&conn, id, true, "已交给王经理").unwrap();
    let csv = export_csv(&conn).unwrap();
    let header = csv.lines().next().unwrap();
    assert!(header.ends_with(",done_note"), "CSV 表头要加 done_note：{header}");
    assert!(csv.contains("已交给王经理"));
}
```

- [ ] **Step 2: 跑测试确认失败**

Run: `cargo test --manifest-path src-tauri/Cargo.toml export_ -- --nocapture`
Expected: 两条断言失败（没有完成结果）。

- [ ] **Step 3: 实现**

- Markdown：在写完标题那行后，若 `t.done && !t.done_note.is_empty()`，
  `out.push_str(&format!("  完成结果：{}\n", t.done_note))`。
- CSV：表头改 `day,done,time,title,repeat_rule,remind_offsets,done_note`；每行末尾追加 `csv_field(&t.done_note)`。
- import：CSV 解析按列名取值，保持现有 `idx_of` 策略即可；新增列默认被忽略
  （确认 `idx_of` 未命中时不会错位）。

- [ ] **Step 4: 跑测试确认通过**

Run: `cargo test --manifest-path src-tauri/Cargo.toml port:: -- --nocapture`
Expected: 全绿（含既有导入导出测试）。

- [ ] **Step 5: Commit**

```bash
cat > /tmp/m4 <<'EOF'
feat: 导出自带完成结果
EOF
git add src-tauri/src/port.rs
git commit -F /tmp/m4
```

---

### Task 5: 到点无条件发本机通知

**Files:**
- Modify: `src-tauri/src/deliver.rs:90-145`（Delivery 加 Clone、enqueue 签名、notify_os/log_os）、`:436-470`（local_delivery 拆分）、`:361-420`（exhaust 不再二次弹）
- Modify: `src-tauri/src/lib.rs:264-354`（tick_once 每条约先弹一次）、`:345-368`（settle 去掉重复写日志）、`:59-100`（启动时权限检查）
- Test: `src-tauri/src/deliver.rs` 的 `mod tests`

**Interfaces:**
- Produces:
  - `pub fn notify_os(app: &AppHandle, item: &DueItem) -> Delivery`（只弹，不写库）
  - `pub fn log_os(app: &AppHandle, item: &DueItem, d: &Delivery) -> Result<(), String>`
  - `pub fn enqueue(app: &AppHandle, item: &DueItem, os: &Delivery) -> Result<Enqueue, String>`
  - `pub(crate) fn delivery_from_os(late: bool, res: Result<(), String>, prefix: &str) -> Delivery`
  - `pub struct Delivery` 派生 `Clone`
  - Tauri 命令 `os_notify_state() -> String`（`"granted"` / `"denied"` / `"unknown"`）
  - Tauri 命令 `request_os_notify_permission() -> String`
  - `settings` 键 `notify.os_denied`（`"1"` = 用户拒过）

- [ ] **Step 1: 写失败测试**

```rust
#[test]
fn delivery_from_os_marks_late_and_failure() {
    let ok = delivery_from_os(true, Ok(()), "本机通知");
    assert!(ok.ok);
    assert_eq!(ok.result, "late_sent", "迟到的本地通知记 late_sent");
    assert_eq!(ok.channel_id, None);
    let bad = delivery_from_os(false, Err("没权限".into()), "本机通知");
    assert!(!bad.ok);
    assert_eq!(bad.result, "failed");
    assert!(bad.detail.contains("没权限"));
}
```

- [ ] **Step 2: 跑测试确认失败**

Run: `cargo test --manifest-path src-tauri/Cargo.toml delivery_from_os -- --nocapture`
Expected: 编译失败。

- [ ] **Step 3: 实现**

- `Delivery` 加 `#[derive(Clone)]`。
- `delivery_from_os(late, res, prefix)`：成功 → `result = if late {"late_sent"} else {"sent"}`，
  `detail = format!("{prefix}：已弹系统通知")`；失败 → `result="failed"`，
  `detail = format!("{prefix}失败：{e}")`。`channel_id: None`、`http_code: None`。
- `notify_os` = `delivery_from_os(item.late, notify_local(app, &item.title, &scheduler::notify_body(&item.body)), "本机通知")`。
- `log_os` 写一条 `send_log`（`channel_id=None`，`occurrence_id=Some(item.occurrence_id)`，结果/详情取 `d`）。
- `enqueue`：删除内部所有通知行为。无可用渠道时直接 `Ok(Enqueue::Local(os.clone()))`。
- `exhaust`：不再调 `local_delivery`/`notify_local`；保留渠道失败日志与 `FAILURES.fetch_add(1)`；
  然后 `db::mark_sent`（因为系统通知已经在 tick 里送达过）并写一条
  `result = if job.late {"late_sent"} else {"sent"}`、`channel_id=None`、
  `detail = "全渠道失败；本机通知已送达"` 的日志。
- 删除 `local_delivery`（含其测试引用一并改）。
- `lib.rs::tick_once`：`for item in &claimed.due` 开头：
  `let os = deliver::notify_os(app, item); deliver::log_os(app, item, &os)?;`，
  然后 `deliver::enqueue(app, item, &os)`；`Enqueue::Local(delivery)` 时调
  `settle_occurrence(app, item.occurrence_id, item.late, delivery.ok)`（只落状态，不再写日志）。
- 把 `settle` 改名为 `settle_occurrence` 并删掉其中的 `db::log_event` 调用（日志已由 `log_os` 写）。
- **启动时权限检查**（`lib.rs::setup`，`spawn_scheduler` 之前）：
  `match app.notification().is_permission_granted() { Ok(true) => {}, Ok(false) => { let _ = app.notification().request_permission(); }, Err(e) => eprintln!(…) }`。
  若请求后仍未授予，`db::setting_set(&conn, "notify.os_denied", "1")`；已授予则清成 `"0"`。
  桌面端该值恒为 Granted，这段只是兜底，**不要**做成每次启动弹窗。
- 新增两个命令（`commands.rs`）：读/清 `notify.os_denied` 并返回状态字符串；`request_os_notify_permission`
  调 `app.notification().request_permission()`，成功则把键改成 `"0"`。`lib.rs` 注册两行。

- [ ] **Step 4: 跑测试确认通过**

Run: `cargo test --manifest-path src-tauri/Cargo.toml deliver:: -- --nocapture`
Expected: 全绿。
手动：`pnpm tauri dev` 建一条 1 分钟后的任务，到点**即使配了钉钉也弹 Windows 通知**，且只弹一次。

- [ ] **Step 5: Commit**

```bash
cat > /tmp/m5 <<'EOF'
feat: 到点无条件发送本机通知
EOF
git add src-tauri/src/deliver.rs src-tauri/src/lib.rs
git commit -F /tmp/m5
```

---

### Task 6: 移除微信推送

**Files:**
- Delete: `src-tauri/src/channel/wxpusher.rs`
- Modify: `src-tauri/src/channel/mod.rs:16`（`pub mod wxpusher;`）、`:90-135`（`send_via` 分支、`per_minute_limit` 分支）
- Modify: `src-tauri/src/commands.rs:323-370`（`save_wxpusher_channel`）
- Modify: `src-tauri/src/lib.rs`（handler 注册里那行）
- Modify: `src/Settings.tsx`（微信卡片、表单 state、`parseWxpusherConfig` 回填 effect）
- Modify: `src/api.ts:348`（`parseWxpusherConfig`、`saveWxpusherChannel`、`KIND_LABEL.wxpusher`）

**Interfaces:**
- Consumes: Task 1 的迁移 v7（旧库渠道行已删）
- Produces: 不再存在 `wxpusher` 标识；`list_channels` 返回不含该 kind

- [ ] **Step 1: 先加一条防回归测试（`commands.rs::tests` 或 `channel/mod.rs::tests`）**

```rust
#[test]
fn wxpusher_is_gone() {
    let src = include_str!("channel/mod.rs");
    assert!(!src.contains("wxpusher"), "channel/mod.rs 不应再引用 wxpusher");
}
```

（放在 `channel/mod.rs` 的 `mod tests` 里，路径改成 `include_str!("mod.rs")`。）

- [ ] **Step 2: 跑测试确认失败**

Run: `cargo test --manifest-path src-tauri/Cargo.toml wxpusher_is_gone -- --nocapture`
Expected: FAIL（当前含 wxpusher）。

- [ ] **Step 3: 删除**

- 删 `channel/wxpusher.rs` 文件；`channel/mod.rs` 去掉 `pub mod wxpusher;`、
  `send_via` 的 `wxpusher::KIND => {…}` 分支、`per_minute_limit` 的 `wxpusher::KIND` 分支。
- `commands.rs` 删 `save_wxpusher_channel`；`lib.rs` 删注册行。
- `Settings.tsx` 删微信卡片的 JSX、`appToken`/`uids` state、`wxpusher` 变量、
  `parseWxpusherConfig` 回填 effect、`applied.wxpusher` 字段。
- `api.ts` 删 `parseWxpusherConfig`、`saveWxpusherChannel`、`KIND_LABEL` 里的 `wxpusher`。
- 全局确认：`rg -n "wxpusher|WxPusher|微信推送" src src-tauri/src` 只剩迁移 SQL 里的
  `kind='wxpusher'` 注释与删除语句。

- [ ] **Step 4: 验证**

Run: `cargo test --manifest-path src-tauri/Cargo.toml && pnpm exec tsc --noEmit && pnpm build`
Expected: 全绿。
手动：打开设置 → 推送渠道，只剩钉钉/飞书两张卡；已有 wxpusher 的旧库升级后该行消失、发送记录仍在。

- [ ] **Step 5: Commit**

```bash
cat > /tmp/m6 <<'EOF'
refactor: 移除微信推送渠道
EOF
git add -A src-tauri/src src
git commit -F /tmp/m6
```

---

### Task 7: 工作区指针 + 热迁移后端

**Files:**
- Create: `src-tauri/src/workspace.rs`
- Modify: `src-tauri/src/lib.rs:59-100`（setup 取工作区）、`:577-600`（`data_dir` 改为走 workspace）、`:185-205`（注册命令）
- Modify: `src-tauri/src/commands.rs:17-19`（`AppState` 加 `root`）、新增 5 个命令
- Modify: `src-tauri/Cargo.toml`（无需新依赖；只用 `std::fs`）

**Interfaces:**
- Produces:
  - `pub struct AppState { pub conn: Mutex<Connection>, pub root: Mutex<PathBuf> }`
  - `pub struct ResolvedWorkspace { pub root: PathBuf, pub first_run: bool, pub previous: Option<PathBuf> }`
  - `pub struct WorkspaceInfo { pub path: String, pub root: String, pub first_run: bool, pub attachments_dir: String, pub exports_dir: String, pub previous: Option<String> }`
  - `pub struct WorkspaceCheck { pub writable: bool, pub has_db: bool, pub message: String }`
  - `workspace::resolve(app) -> Result<ResolvedWorkspace, String>`
  - `workspace::ensure_layout(root: &Path) -> Result<(), String>`
  - `workspace::read_pointer(app) -> Result<Option<(PathBuf, Option<PathBuf>)>, String>`
  - `workspace::write_pointer(app, root: &Path, previous: Option<&Path>) -> Result<(), String>`
  - `workspace::sanitize(name: &str) -> String`
  - `workspace::unique_path(dir: &Path, name: &str) -> PathBuf`
  - `workspace::copy_into_task_dir(root: &Path, task_id: i64, title: &str, src: &Path) -> Result<(String, String, i64), String>`
    （文件名, rel_path, 字节数）
  - `#[cfg(test)] pub(crate) fn temp_dir_for_test(tag: &str) -> PathBuf`（`std::env::temp_dir()` 下按 tag+时间建）
  - Tauri 命令 `workspace_info`、`workspace_pick`、`workspace_validate`、`workspace_set`、`workspace_open`

- [ ] **Step 1: 写失败测试（workspace.rs 内）**

```rust
#[test]
fn sanitize_replaces_windows_illegal_chars() {
    assert_eq!(sanitize(r#"a/b\c:d*e?f"g<h>i|j"#), "a_b_c_d_e_f_g_h_i_j");
    assert!(sanitize("").len() > 0, "空标题要有个兜底名");
    assert!(sanitize(&"长".repeat(200)).chars().count() <= 60);
}

#[test]
fn unique_path_adds_counter() {
    let dir = temp_dir_for_test("unique");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), b"x").unwrap();
    let p = unique_path(&dir, "a.txt");
    assert_eq!(p.file_name().unwrap(), "a (1).txt");
}

#[test]
fn migrate_copies_db_and_attachments() {
    let from = temp_dir_for_test("from");
    let to = temp_dir_for_test("to");
    ensure_layout(&from).unwrap();
    ensure_layout(&to).unwrap();
    let mut conn = Connection::open(from.join("ringtone.db")).unwrap();
    db::migrate(&conn).unwrap();
    conn.execute("INSERT INTO tasks (title,day,remind_offsets,created_ms,updated_ms) \
                  VALUES ('旧任务', ?1, '[0]', 1, 1)", params![crate::time::today_local()]).unwrap();
    std::fs::create_dir_all(from.join("attachments/x#1")).unwrap();
    std::fs::write(from.join("attachments/x#1/f.txt"), b"hello").unwrap();

    migrate(&mut conn, &from, &to).unwrap();

    let n: i64 = conn.query_row("SELECT COUNT(*) FROM tasks", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 1, "迁移后连接应指向新库且数据还在");
    assert!(to.join("attachments/x#1/f.txt").exists(), "附件要复制过去");
    assert!(from.join("ringtone.db").exists(), "旧库不能删，要能回退");
}
```

`temp_dir_for_test(tag)` 用 `std::env::temp_dir().join(format!("rt-{tag}-{}", crate::time::now_ms()))`，
测试结束 `let _ = std::fs::remove_dir_all(&dir);`（只删自己创建的临时目录）。

- [ ] **Step 2: 跑测试确认失败**

Run: `cargo test --manifest-path src-tauri/Cargo.toml workspace:: -- --nocapture`
Expected: 编译失败（模块不存在）。

- [ ] **Step 3: 实现 `workspace.rs`**

- 指针文件：`app.path().app_config_dir()?.join("workspace.json")`，内容
  `{"path":"D:/RingtoneData","previous":"D:/old","version":1}`。
- `resolve`：`RINGTONE_DATA_DIR` 优先（保持演示用）→ 指针 → 回退 `app_data_dir()`（`first_run=true`）。
- `ensure_layout`：建 `attachments/`、`exports/`，写 `工作区说明.txt`（已存在则不覆盖）。
- `task_dir`：`root/attachments/<sanitize(title)>#<id>`。
- `migrate(conn, from, to)`：
  1. 目标 `to/ringtone.db` 已存在 → `Err("目标已有数据库，请选择复用或换空文件夹")`。
  2. `conn.execute("PRAGMA wal_checkpoint(TRUNCATE)", [])?`。
  3. `conn.execute("VACUUM INTO ?1", params![to.join("ringtone.db").to_string_lossy()])?`。
  4. 逐文件复制 `from/attachments/**` → `to/attachments/**`（`fs::create_dir_all` + `fs::copy`，
     不删任何东西）。
  5. `*conn = Connection::open(to.join("ringtone.db"))?;`（drop 旧连接即关闭）。
- `commands.rs`：
  - `AppState` 加 `root: Mutex<PathBuf>`。
  - `workspace_set(app, state, path, migrate)`：
    1. `workspace_validate(path)` 通过；
    2. 若 `migrate`：先 `let mut conn = state.conn.lock()?;` **再** `let mut root = state.root.lock()?;`
       （全局锁顺序：conn → root），调 `workspace::migrate`，再 `workspace::write_pointer`，`*root = new`。
    3. 否：`Connection::open(new/ringtone.db)` + `db::migrate`，替换 `conn` 与 `root`，写指针。
    4. 双写 `db::setting_set(&conn, "workspace.path", path)`。
  - `workspace_pick` 用 `app.dialog().file().blocking_pick_folder()`（`spawn_blocking` 包裹）。
  - `workspace_open` 用 `std::process::Command::new("explorer").arg(&path)`。
- `lib.rs::setup`：`let ws = workspace::resolve(app.handle())?; workspace::ensure_layout(&ws.root)?;`
  然后 `db::open(ws.root.join("ringtone.db"))`；`app.manage(AppState { conn: Mutex::new(conn), root: Mutex::new(ws.root) })`。
  `data_dir()` 改为 `workspace::resolve(app).map(|w| w.root)`（保留函数名，别的地方还在用）。

- [ ] **Step 4: 跑测试确认通过**

Run: `cargo test --manifest-path src-tauri/Cargo.toml workspace:: -- --nocapture && cargo check --manifest-path src-tauri/Cargo.toml`
Expected: 全绿。

- [ ] **Step 5: Commit**

```bash
cat > /tmp/m7 <<'EOF'
feat: 工作区指针与热迁移
EOF
git add src-tauri/src/workspace.rs src-tauri/src/commands.rs src-tauri/src/lib.rs
git commit -F /tmp/m7
```

---

### Task 8: 附件后端（复制入库 + 命令）

**Files:**
- Modify: `src-tauri/src/db.rs`（附件 CRUD，放在 `mod tests` 前）
- Modify: `src-tauri/src/commands.rs`（5 个附件命令）
- Modify: `src-tauri/src/lib.rs`（注册）
- Modify: `src/api.ts`（`Attachment` 类型 + 5 个函数）
- Test: `src-tauri/src/db.rs` 与 `src-tauri/src/commands.rs` 的 tests

**Interfaces:**
- Consumes: Task 1 的 `attachments` 表；Task 7 的 `AppState.root`、`workspace::task_dir`、`workspace::unique_path`
- Produces:
  - `pub struct Attachment { pub id: i64, pub task_id: i64, pub name: String, pub rel_path: String, pub size: i64, pub added_ms: i64 }`
  - `db::list_attachments(conn, task_id) -> Result<Vec<Attachment>>`
  - `db::insert_attachment(conn, task_id, name, rel_path, size) -> Result<Attachment>`
  - `db::attachment(conn, id) -> Result<Option<Attachment>>`
  - `db::delete_attachment(conn, id) -> Result<Option<Attachment>>`
  - Tauri 命令 `attachment_list`、`attachment_add`、`attachment_remove`、`attachment_open`、`attachment_reveal`
  - TS: `listAttachments(taskId)`、`addAttachments(taskId, paths)`、`removeAttachment(id)`、`openAttachment(id)`、`revealAttachment(id)`

- [ ] **Step 1: 写失败测试**

```rust
#[test]
fn attachment_crud_round_trip() {
    let conn = mem();
    let tid = task_at(&conn, "交周报", 0, "[0]");
    let a = insert_attachment(&conn, tid, "周报.pdf", "attachments/交周报#1/周报.pdf", 1234).unwrap();
    assert_eq!(list_attachments(&conn, tid).unwrap().len(), 1);
    assert_eq!(attachment(&conn, a.id).unwrap().unwrap().size, 1234);
    let gone = delete_attachment(&conn, a.id).unwrap().expect("应返回被删的行");
    assert_eq!(gone.name, "周报.pdf");
    assert!(list_attachments(&conn, tid).unwrap().is_empty());
}
```

命令层再加一条：

```rust
#[test]
fn add_attachment_copies_and_dedupes() {
    let root = workspace::temp_dir_for_test("att"); // 测试辅助，pub(crate)
    let src = root.join("src.pdf");
    std::fs::write(&src, b"pdf").unwrap();
    let (name, rel, size) = workspace::copy_into_task_dir(&root, 7, "交周报", &src).unwrap();
    assert_eq!(name, "src.pdf");
    assert_eq!(size, 3);
    assert!(root.join(&rel).exists(), "文件必须复制进工作区");
    let (name2, rel2, _) = workspace::copy_into_task_dir(&root, 7, "交周报", &src).unwrap();
    assert_eq!(name2, "src (1).pdf", "同名要加序号");
    assert_ne!(rel, rel2);
    assert!(src.exists(), "原文件不能被移动或删除");
}
```

- [ ] **Step 2: 跑测试确认失败**

Run: `cargo test --manifest-path src-tauri/Cargo.toml attachment -- --nocapture`
Expected: 编译失败。

- [ ] **Step 3: 实现**

- db：四条 SQL 函数，`list_attachments` 按 `added_ms ASC, id ASC` 排序。
- `workspace::copy_into_task_dir(root, task_id, title, src) -> Result<(String, String, i64), String>`：
  1. `task_dir(root, task_id, title)`，`create_dir_all`；
  2. `unique_path` 去重；
  3. `fs::copy`；
  4. 返回 `(文件名, rel_path)`，`rel_path` 用 `/` 分隔，`size = fs::metadata(..).len()`。
- 命令：
  - `attachment_list(state, task_id)`；
  - `attachment_add(app, state, task_id, paths: Vec<String>)`：
    取任务标题（`db::get`），逐个 `copy_into_task_dir`，成功后 `insert_attachment`；
    调用方需已 `time::validate_day` 不适用——这里不校验日期。
  - `attachment_remove(state, id)`：先 `db::delete_attachment` 拿到行，再
    `fs::remove_file(root.join(rel_path))`（失败只警告，不回滚数据库）。
  - `attachment_open(state, id)`：`Command::new("cmd").args(["/C","start","","<abs>"])`。
  - `attachment_reveal(state, id)`：`Command::new("explorer").arg(format!("/select,{}", abs.display()))`。

- [ ] **Step 4: 跑测试确认通过**

Run: `cargo test --manifest-path src-tauri/Cargo.toml attachment -- --nocapture`
Expected: 全绿（2 条）。

- [ ] **Step 5: Commit**

```bash
cat > /tmp/m8 <<'EOF'
feat: 附件入库与文件管理
EOF
git add src-tauri/src/db.rs src-tauri/src/commands.rs src-tauri/src/lib.rs src-tauri/src/workspace.rs src/api.ts
git commit -F /tmp/m8
```

---

### Task 9: 首启工作区引导 + 设置里的工作区与必填开关

**Files:**
- Create: `src/Welcome.tsx`
- Modify: `src/App.tsx:89-160`（挂载时取 workspaceInfo、渲染 Welcome）
- Modify: `src/Prefs.tsx`（顶部两张卡：工作区、完成结果）
- Modify: `src/styles.css`（`.welcome-*`、`.path-chip`）

**Interfaces:**
- Consumes: Task 7 的 `workspaceInfo/pick/validate/set/open`；Task 2 的 `doneNoteRequired/setDoneNoteRequired`
- Produces: 首启必须选定工作区（或明确「先用默认位置」）；设置 → 通用 可迁移/打开/切回

- [ ] **Step 1: 实现 `Welcome.tsx`**

- 全屏遮罩；标题「选择数据文件夹」；说明「待办、附件、导出都会存在这里，换电脑拷走即可」。
- 默认路径：调用 `workspaceInfo()` 里的 `root`（后端已给默认），旁边「选择其他文件夹…」调 `workspacePick()`。
- 选定后调 `workspaceValidate(path)`：若 `has_db` → 二次确认「这个文件夹已有数据，要复用吗？」（Review Focus 1），
  确认走 `workspaceSet(path, false)`。
- 两个按钮：「用这个文件夹」（`workspaceSet(path, false)`）、「先用默认位置」（同样调 `workspaceSet`，
  但不再问）。成功后 `onDone()`。

- [ ] **Step 2: 接进 `App.tsx`**

- 新增 `const [ws, setWs] = useState<WorkspaceInfo | null>(null)`、`const [wsChecked, setWsChecked] = useState(false)`。
- 挂载 `useEffect`：`workspaceInfo().then(i => { setWs(i); setWsChecked(true); })`。
- 在 `showSettings/showAppearance/showOverview/detail` 判断之前：
  `if (wsChecked && ws?.first_run) return <div className="app">{backdrop}<Welcome info={ws} onDone={async () => { setWs(await workspaceInfo()); await reload(today); }} /></div>;`

- [ ] **Step 3: 在 `Prefs.tsx` 顶部加两张卡**

- **工作区**：显示 `workspaceInfo().root`（`.path-chip`，点击复制）；按钮
  「打开文件夹」（`workspaceOpen()`）、「更换 / 迁移…」：
  `pick → validate → 若 has_db 提示"该文件夹已有数据，直接切换会复用" → 确认后 workspaceSet(path, true)`，
  成功后刷新本卡并 `onChanged?.()`。下方一行「上一处：<previous>」+「切回」（`workspaceSet(previous, true)`）。
- **完成结果**：一个 checkbox「完成后必须填写结果（默认开）」，读 `doneNoteRequired()`，
  改时 `setDoneNoteRequired(!v)`，成功提示「已保存」。
- **完成结果卡下方**：`osNotifyState() !== "granted"` 时显示「系统通知未授权，到点可能不弹」
  + 「重新请求」按钮（调 `requestOsNotifyPermission()`）。

- [ ] **Step 4: 验证**

Run: `pnpm exec tsc --noEmit && pnpm build`
Expected: 通过。
手动：① 删掉 `%APPDATA%\ringtone\workspace.json` 启动 → 弹引导；选文件夹后数据目录出现 `attachments/`、`exports/`、
`工作区说明.txt`；② 设置 → 通用 → 迁移到一个新空文件夹 → 任务与附件还在、窗口不重启；
③ 迁移到已有 `ringtone.db` 的文件夹 → 弹「复用」提示，不覆盖。

- [ ] **Step 5: Commit**

```bash
cat > /tmp/m9 <<'EOF'
feat: 首启工作区引导与设置里的迁移入口
EOF
git add src/Welcome.tsx src/App.tsx src/Prefs.tsx src/styles.css
git commit -F /tmp/m9
```

---

### Task 10: 附件拖拽 + 详情面板附件区

**Files:**
- Modify: `src/App.tsx`（注册 `onDragDropEvent`、行加 `data-task` 与 `.drop-target` 高亮、传 `attachments` 变化回调）
- Modify: `src/TaskDetail.tsx`（附件区：列表 / 添加 / 打开 / 移除）
- Modify: `src/styles.css`（`.drop-target`、`.att-*`）

**Interfaces:**
- Consumes: Task 8 的 `addAttachments/listAttachments/removeAttachment/openAttachment`；Task 3 的 `TaskDetail`
- Produces: 拖文件到任意任务行即入库；详情面板可管理附件

- [ ] **Step 1: 在 `App.tsx` 注册拖拽**

```ts
useEffect(() => {
  let un: (() => void) | undefined;
  void import("@tauri-apps/api/webview").then(async ({ getCurrentWebview }) => {
    un = await getCurrentWebview().onDragDropEvent((e) => {
      const dpr = window.devicePixelRatio || 1;
      const at = e.payload.type === "over" || e.payload.type === "drop" ? e.payload.position : null;
      const el = at ? document.elementFromPoint(at.x / dpr, at.y / dpr) : null;
      const row = el?.closest?.("[data-task]") as HTMLElement | null;
      if (e.payload.type === "over") { setDropTarget(row ? Number(row.dataset.task) : null); return; }
      if (e.payload.type === "leave") { setDropTarget(null); return; }
      if (e.payload.type === "drop") {
        setDropTarget(null);
        if (!row) { setErr("请把文件拖到某条提醒上"); return; }
        const id = Number(row.dataset.task);
        void addAttachments(id, e.payload.paths).then(() => reload(day)).catch((x) => setErr(message(x)));
      }
    });
  });
  return () => un?.();
}, [day]);
```

- 行元素加 `data-task={t.id}` 与 `className={dropTarget === t.id ? "drop-target" : ""}`。

- [ ] **Step 2: `TaskDetail.tsx` 附件区**

- 挂载 `listAttachments(task.id)`；列表项显示文件名、大小（KB/MB）、两个按钮「打开」「移除」。
- 「添加文件…」用 `@tauri-apps/plugin-dialog` 的 `open({ multiple: true })` 取路径，再 `addAttachments`。
- 移除前 `window.confirm`；成功后刷新列表。
- 打开用 `openAttachment(id)`。

- [ ] **Step 3: 验证**

Run: `pnpm exec tsc --noEmit && pnpm build`
Expected: 通过。
手动：① 从资源管理器拖 2 个文件到一条提醒 → 工作区 `attachments/<标题>#<id>/` 出现两份；
② 同名再拖一次 → 出现 ` (1)` 后缀；③ 拖到重复任务展开行 → 附件挂在该任务（`task_id` 是该任务，不是新任务）；
④ 拖到空白 → 提示不报错。

- [ ] **Step 4: Commit**

```bash
cat > /tmp/m10 <<'EOF'
feat: 附件拖拽与详情面板附件区
EOF
git add src/App.tsx src/TaskDetail.tsx src/styles.css
git commit -F /tmp/m10
```

---

### Task 11: 日/周/月完成度统计接口

**Files:**
- Modify: `src-tauri/src/db.rs`（`progress_rings` + 结构体）
- Modify: `src-tauri/src/commands.rs`（命令）
- Modify: `src-tauri/src/lib.rs`（注册）
- Modify: `src/api.ts`（类型 + 函数）

**Interfaces:**
- Produces:
  - `pub struct CountPair { pub done: i64, pub total: i64 }`（派生 `PartialEq, Debug, Serialize`）
  - `pub struct ProgressRings { pub day: CountPair, pub week: CountPair, pub month: CountPair }`
  - `pub fn progress_rings(conn: &Connection, today: &str) -> Result<ProgressRings>`
  - Tauri 命令 `progress_rings()`
  - TS: `type CountPair = { done: number; total: number }`、
    `type RingsSnapshot = { day: CountPair; week: CountPair; month: CountPair }`、
    `progressRings()`（类型叫 `RingsSnapshot`，避免和组件 `ProgressRings` 重名）

- [ ] **Step 1: 写失败测试**

```rust
#[test]
fn progress_rings_skip_empty_days_and_split_month() {
    let conn = mem();
    // 今天一条已完成、一条未完成
    let a = task_at(&conn, "已完成", 0, "[0]");
    set_done(&conn, a, true, "").unwrap();
    task_at(&conn, "未完成", 0, "[0]");
    // 昨天没有任务（空日）
    let today = crate::time::today_local();
    let r = progress_rings(&conn, &today).unwrap();
    assert_eq!(r.day, CountPair { done: 1, total: 2 });
    assert_eq!(r.week.total, 2, "空日不计分母");
}

#[test]
fn progress_rings_week_is_monday_to_sunday() {
    let conn = mem();
    // 用固定的一天：2026-12-31 是周四，本周一 = 2026-12-28
    let r = progress_rings(&conn, "2026-12-31").unwrap();
    assert_eq!(r.week, CountPair { done: 0, total: 0 });
    let mon = crate::time::week_start("2026-12-31");
    assert_eq!(mon, "2026-12-28");
    let sun = crate::time::shift_day(&mon, 6).unwrap();
    assert_eq!(sun, "2027-01-03", "跨年那周仍按周一~周日");
}
```

（`CountPair` 需 `PartialEq`。）

- [ ] **Step 2: 跑测试确认失败**

Run: `cargo test --manifest-path src-tauri/Cargo.toml progress_rings -- --nocapture`
Expected: 编译失败。

- [ ] **Step 3: 实现**

- `time.rs` 加 `pub fn week_start(day: &str) -> String`：用 `parse_day` + `weekday().num_days_from_monday()`，`shift_day(day, -(n as i64))`。
- `db::progress_rings(conn, today)`：
  - day：`count_by_day(conn, today, today)` 求和 → `done = sum(total - undone)`。
  - week：`from = week_start(today)`，`to = shift_day(from,6)`，`count_by_day` 求和。
  - month：`from = format!("{}-01", &today[..7])`，`to = 月末`（用 `chrono` 算当月天数），求和。
  - 三次都复用 `count_by_day`（空日不会出现在返回里 → 自然不计分母）。
- 命令 `progress_rings(state)` → `db::progress_rings(&conn, &time::today_local())`。

- [ ] **Step 4: 跑测试确认通过**

Run: `cargo test --manifest-path src-tauri/Cargo.toml progress_rings -- --nocapture`
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
cat > /tmp/m11 <<'EOF'
feat: 日周月完成度统计接口
EOF
git add src-tauri/src/db.rs src-tauri/src/time.rs src-tauri/src/commands.rs src-tauri/src/lib.rs src/api.ts
git commit -F /tmp/m11
```

---

### Task 12: 三圆环 + 标题栏设置入口

**Files:**
- Create: `src/ProgressRings.tsx`
- Modify: `src/App.tsx:560-780`（hero 布局、圆环块、移除设置按钮、`onSettings`/`onOverview` 传递）
- Modify: `src/TitleBar.tsx`（`onSettings` + 齿轮，移除日历图标）
- Modify: `src/styles.css`（`.rings-*`、hero grid 改两列）

**Interfaces:**
- Consumes: Task 11 的 `progressRings()` 与 `RingsSnapshot`；现有 `Overview.tsx`
- Produces: `<ProgressRings rings={RingsSnapshot} onClick={() => void} />`、`TitleBar` 新增 `onSettings` 与 `failures` 两个 prop

- [ ] **Step 1: 写 `ProgressRings.tsx`**

- SVG `viewBox="0 0 100 100"`；三条 `<circle>`：r=40/31/22，`strokeWidth=7`，
  `strokeDasharray={c}`、`strokeDashoffset={c * (1 - pct)}`，`transform="rotate(-90 50 50)"`，
  `strokeLinecap="round"`。
- `pct = total === 0 ? 0 : done / total`；`total === 0` 时环空心并把中心数字显示为 `—`。
- 中心显示日完成率文件名（`Math.round(dayPct*100) + "%"`）。
- 下方三行小图例：`日 3/4 · 周 12/20 · 月 41/60`。
- 颜色走 CSS 变量 `--ring-day/--ring-week/--ring-month`，在 `styles.css` 的 `:root` 与
  `[data-theme="light"]` 各定义一组。

- [ ] **Step 2: 改 hero 与 TitleBar**

- `App.tsx` hero：
  ```tsx
  <div className="hero">
    <button type="button" className="rings-block tap" title="日/周/月完成度，点开月总览"
            onClick={() => setShowOverview(true)}>
      <ProgressRings rings={rings} />
    </button>
    <div className="hero-block">…下一条提醒…</div>
  </div>
  ```
  删除原「设置」`hero-btn` 与「今日进度」块；`styles.css` 的 `.hero` 改成
  `grid-template-columns: 118px minmax(0,1fr)`。
- `rings` 来源：`useEffect` 挂载与 `reload` 后 `progressRings().then(setRings)`。
- `TitleBar`：新 prop `onSettings?: () => void` 与 `failures?: number`；在「主题」前插齿轮按钮
  （`<IconSliders size={15} />`，`title="设置"`），`failures > 0` 时在齿轮右上渲染 `.badge` 数字；
  删除 `onOverview` 的日历按钮与 prop。
- `App.tsx` 传 `onSettings={() => setShowSettings(true)} failures={failures}`，不再传 `onOverview`。

- [ ] **Step 3: 验证**

Run: `pnpm exec tsc --noEmit && pnpm build`
Expected: 通过。
手动：① 顶部左格是三环，数字与「全部/未完成」筛选后的统计一致；
② 点环进月总览；③ 右上角齿轮进设置；④ 主题/外观/浮窗/置顶按钮仍在且可用；
⑤ 460px 窗口下按钮不换行、不重叠。

- [ ] **Step 4: Commit**

```bash
cat > /tmp/m12 <<'EOF'
feat: 三圆环工作情况与标题栏设置入口
EOF
git add src/ProgressRings.tsx src/App.tsx src/TitleBar.tsx src/styles.css
git commit -F /tmp/m12
```

---

### Task 13: 文档、版本号与整体验证

**Files:**
- Modify: `README.md`（功能表、截图说明、设置位置、删微信、工作区、完成结果、圆环）
- Modify: `CHANGELOG.md`（新增 v0.3 段落，明写移除微信推送）
- Modify: `src-tauri/Cargo.toml:3`、`src-tauri/tauri.conf.json`、`package.json:3`（版本 0.3.0）
- Create: `docs/M7-workspace-rings-report.md`

- [ ] **Step 1: 更新文档**

- README：功能表加 4 条（工作区/完成结果/系统通知始终弹/三圆环），删「微信」相关句子，
  「设置」入口描述改为右上角；「📤 导入导出」说明 CSV 多一列 `done_note`。
- CHANGELOG：新增 `## 0.3.0`，含 **移除：微信推送（WxPusher）**、**迁移提示：旧库自动删除微信渠道行，
  发送记录保留**、工作区、完成结果、系统通知、圆环、设置位置。
- `docs/M7-workspace-rings-report.md`：按现有 `M6-*-report.md` 的格式写「做了什么 / 关键决策 / 验证结果」。

- [ ] **Step 2: 版本号三处同步**

`package.json`、`src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json` 都改 `0.3.0`。

- [ ] **Step 3: 全量验证（四条 Rust + 两条前端）**

```bash
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo check --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets
cargo test --manifest-path src-tauri/Cargo.toml
pnpm exec tsc --noEmit
pnpm build
```

Expected: 全部通过。`cargo clippy` 允许既有 warning，但**不得新增** warning。

- [ ] **Step 4: 手动回归清单**

- 首启引导 → 选文件夹 → 建任务 → 到点弹系统通知 + 发钉钉（若已配）。
- 勾完成（必填）→ 填结果 → 列表显示 → 导出 Markdown/CSV 含结果。
- 拖附件进任务 → 详情可见/可打开/可删。
- 迁移工作区 → 数据与附件都在 → 重启后仍指向新目录。
- 三圆环数字与筛选/总览一致；点环进总览。
- 设置从右上角进；微信卡片不存在。

- [ ] **Step 5: Commit**

```bash
cat > /tmp/m13 <<'EOF'
docs: v0.3 说明与发布记录
EOF
git add README.md CHANGELOG.md package.json src-tauri/Cargo.toml src-tauri/tauri.conf.json docs/M7-workspace-rings-report.md
git commit -F /tmp/m13
```

---

## 自检记录

- **Spec 覆盖**：工作区（T7/T9）、附件（T8/T10）、完成结果（T1–T4、T9 开关）、系统通知（T5）、
  删微信（T1 迁移 + T6）、设置右上角（T12）、三圆环（T11/T12）、文档（T13）。无遗漏。
- **类型一致性**：`set_done(conn,id,done,note)`、`set_occurrence_done(conn,task_id,day,done,note)`、
  `Attachment{id,task_id,name,rel_path,size,added_ms}`、`CountPair{done,total}`、
  `ProgressRings{day,week,month}`、`WorkspaceInfo{path,root,first_run,attachments_dir,exports_dir,previous}`
  在各任务中名称一致。
- **Review Focus 落点**：①T9 二次确认 + T7「目标已有 DB 报错」；②T10 手动项；
  ③T1 `set_done` 不清理结果 + T3 预填；④T1 `done_note_is_per_occurrence_day`；
  ⑤T11 `week_start` 跨年断言；⑥T5 手动项（权限被拒）+ 设计里「只在设置页提示」。

## Execution Handoff

计划已保存到 `docs/superpowers/plans/2026-12-07-workspace-rings.md`。
