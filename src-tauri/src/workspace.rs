//! 工作区：数据放哪儿、怎么迁移。
//!
//! 用户要求「整个文件夹拷走就能换电脑」，所以 SQLite 与附件都放在同一个工作区里。
//! 工作区根由 `%APPDATA%/.../workspace.json` 这个指针决定：
//! 启动时先读指针，再决定 `ringtone.db` 的路径；指针不存在 = 首次运行。

use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde::Serialize;
use tauri::{AppHandle, Manager};

/// 指针文件名（放在 `app_config_dir`，不放在工作区里——否则就是「指针指向自己」）。
pub const POINTER_FILE: &str = "workspace.json";
/// 附件根目录名（相对工作区）。
pub const ATTACH_DIR: &str = "attachments";
/// 导出默认落点名。
pub const EXPORT_DIR: &str = "exports";
/// 工作区里的说明文件。
pub const README_FILE: &str = "工作区说明.txt";

const README_TEXT: &str = "这个文件夹是 Ringtone 的工作区。\n\
\n\
里面会有：\n\
- ringtone.db      待办、提醒、设置（SQLite）\n\
- attachments/     每条提醒的附件（一个提醒一个子目录）\n\
- exports/         导出的 Markdown / CSV\n\
\n\
备份或换电脑：把整个文件夹拷走，然后在 Ringtone 里把工作区指到新位置即可。\n\
";

/// 给前端用的当前工作区信息。
#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceInfo {
    /// 工作区根（绝对路径）
    pub path: String,
    /// 是否还没选过（首次运行）
    pub first_run: bool,
    pub attachments_dir: String,
    pub exports_dir: String,
    /// 上一处工作区（迁移后可一键切回）
    pub previous: Option<String>,
}

/// 选目录时的预检结果。
#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceCheck {
    pub writable: bool,
    /// 目标里已经有 `ringtone.db`：前端要问「复用已有数据还是换一个」。
    pub has_db: bool,
    pub message: String,
}

/// 启动时解析出来的工作区。
#[derive(Debug, Clone)]
pub struct Resolved {
    pub root: PathBuf,
    pub first_run: bool,
}

/// `RINGTONE_DATA_DIR`：保留给截图/演示（用干净数据起一个实例）。
fn env_root() -> Option<PathBuf> {
    std::env::var("RINGTONE_DATA_DIR")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn pointer_path(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|d| d.join(POINTER_FILE))
        .map_err(|e| format!("取配置目录失败：{e}"))
}

/// 读指针；不存在返回 `None`。
///
/// 返回值是 `(当前工作区, 上一处工作区)`。
pub fn read_pointer(app: &AppHandle) -> Result<Option<(PathBuf, Option<PathBuf>)>, String> {
    let file = pointer_path(app)?;
    let text = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("读不到工作区指针（{}）：{e}", file.display())),
    };
    let parsed: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("工作区指针格式不对：{e}"))?;
    let Some(path) = parsed.get("path").and_then(|v| v.as_str()) else {
        return Ok(None);
    };
    if path.trim().is_empty() {
        return Ok(None);
    }
    let previous = parsed
        .get("previous")
        .and_then(|v| v.as_str())
        .filter(|p| !p.trim().is_empty())
        .map(PathBuf::from);
    Ok(Some((PathBuf::from(path), previous)))
}

/// 写指针。迁移时先复制数据、**最后**才写指针：指针写成功才算迁移完成。
pub fn write_pointer(app: &AppHandle, root: &Path, previous: Option<&Path>) -> Result<(), String> {
    let file = pointer_path(app)?;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("建配置目录失败：{e}"))?;
    }
    let body = serde_json::json!({
        "path": root.to_string_lossy(),
        "previous": previous.map(|p| p.to_string_lossy().to_string()),
        "version": 1,
    });
    let text = serde_json::to_string_pretty(&body).map_err(|e| e.to_string())?;
    // 先写临时文件再 rename：断电/被杀不会留下半截 JSON（那会让下次启动读不到工作区）。
    let tmp = file.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("写工作区指针失败：{e}"))?;
    std::fs::rename(&tmp, &file).map_err(|e| format!("替换工作区指针失败：{e}"))
}

/// 解析当前工作区：环境变量 → 指针 → 系统默认目录（首次运行）。
pub fn resolve(app: &AppHandle) -> Result<Resolved, String> {
    if let Some(root) = env_root() {
        return Ok(Resolved {
            root,
            // 截图用：`RINGTONE_FORCE_FIRST_RUN=1` 时把引导也拍下来（与 RINGTONE_DATA_DIR 同级别口子）
            first_run: std::env::var("RINGTONE_FORCE_FIRST_RUN")
                .map(|v| v.trim() == "1")
                .unwrap_or(false),
        });
    }
    // 指针损坏不能让应用起不来：退回默认目录并让用户重新选一次。
    let pointer = match read_pointer(app) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("[ringtone] 工作区指针读不了，先用默认目录：{e}");
            None
        }
    };
    if let Some((root, _)) = pointer {
        return Ok(Resolved {
            root,
            first_run: false,
        });
    }
    let fallback = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("取应用数据目录失败：{e}"))?;
    Ok(Resolved {
        root: fallback,
        first_run: true,
    })
}

/// 建好工作区该有的子目录与说明文件（已存在不覆盖）。
pub fn ensure_layout(root: &Path) -> Result<(), String> {
    std::fs::create_dir_all(root.join(ATTACH_DIR))
        .map_err(|e| format!("建附件目录失败（{}）：{e}", root.display()))?;
    std::fs::create_dir_all(root.join(EXPORT_DIR))
        .map_err(|e| format!("建导出目录失败（{}）：{e}", root.display()))?;
    let readme = root.join(README_FILE);
    if !readme.exists() {
        std::fs::write(&readme, README_TEXT).map_err(|e| format!("写工作区说明失败：{e}"))?;
    }
    Ok(())
}

/// 组装给前端的信息。
pub fn info(root: &Path, first_run: bool, previous: Option<PathBuf>) -> WorkspaceInfo {
    WorkspaceInfo {
        path: root.to_string_lossy().to_string(),
        first_run,
        attachments_dir: root.join(ATTACH_DIR).to_string_lossy().to_string(),
        exports_dir: root.join(EXPORT_DIR).to_string_lossy().to_string(),
        previous: previous.map(|p| p.to_string_lossy().to_string()),
    }
}

/// 检查目标目录能不能当工作区。
pub fn check(path: &Path) -> WorkspaceCheck {
    if !path.is_absolute() {
        return WorkspaceCheck {
            writable: false,
            has_db: false,
            message: "请选择一个绝对路径的文件夹".to_string(),
        };
    }
    let mut created = false;
    if !path.exists() {
        if let Err(e) = std::fs::create_dir_all(path) {
            return WorkspaceCheck {
                writable: false,
                has_db: false,
                message: format!("建不了这个文件夹：{e}"),
            };
        }
        created = true;
    }
    if !path.is_dir() {
        return WorkspaceCheck {
            writable: false,
            has_db: false,
            message: "这是一个文件，不是文件夹".to_string(),
        };
    }
    let probe = path.join(".ringtone-write-test");
    let writable = match std::fs::write(&probe, b"ok") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    };
    let has_db = path.join("ringtone.db").exists();
    WorkspaceCheck {
        writable,
        has_db,
        message: if !writable {
            "这个文件夹不可写（权限或只读）".to_string()
        } else if has_db {
            "这个文件夹里已经有 Ringtone 数据，可以直接复用".to_string()
        } else if created {
            "文件夹不存在，已为你创建".to_string()
        } else {
            "可以用".to_string()
        },
    }
}

/// 把标题清洗成可用于目录名的形式。
pub fn sanitize(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        let ch = match ch {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        };
        out.push(ch);
    }
    let out = out.trim().trim_matches('.').trim();
    let out: String = out.chars().take(60).collect();
    if out.is_empty() {
        "任务".to_string()
    } else {
        out
    }
}

/// 一个提醒的附件目录：`<工作区>/attachments/<标题>#<id>`。
pub fn task_dir(root: &Path, task_id: i64, title: &str) -> PathBuf {
    root.join(ATTACH_DIR)
        .join(format!("{}#{}", sanitize(title), task_id))
}

/// 同名文件加 ` (1)` / ` (2)` 后缀，绝不覆盖已有文件。
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let candidate = dir.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".to_string());
    let ext = path.extension().map(|s| s.to_string_lossy().to_string());
    for i in 1..10_000 {
        let file = match &ext {
            Some(e) => format!("{stem} ({i}).{e}"),
            None => format!("{stem} ({i})"),
        };
        let candidate = dir.join(file);
        if !candidate.exists() {
            return candidate;
        }
    }
    // 一万个同名文件都占满了：交给调用方报错，但这里仍返回一个不冲突的兜底名
    dir.join(format!("{stem}-{}", crate::time::now_ms()))
}

/// 把一个外部文件复制进某条提醒的附件目录。
///
/// 返回 `(文件名, 相对工作区的路径, 字节数)`。原文件**不动**。
pub fn copy_into_task_dir(
    root: &Path,
    task_id: i64,
    title: &str,
    src: &Path,
) -> Result<(String, String, i64), String> {
    let meta =
        std::fs::metadata(src).map_err(|e| format!("读不到文件（{}）：{e}", src.display()))?;
    if !meta.is_file() {
        return Err(format!("这不是文件：{}", src.display()));
    }
    let dir = task_dir(root, task_id, title);
    std::fs::create_dir_all(&dir).map_err(|e| format!("建附件目录失败：{e}"))?;
    let name = src
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .ok_or_else(|| format!("文件名取不出来：{}", src.display()))?;
    let dest = unique_path(&dir, &name);
    std::fs::copy(src, &dest).map_err(|e| format!("复制失败（{}）：{e}", src.display()))?;
    let final_name = dest
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or(name);
    let rel = dest
        .strip_prefix(root)
        .map_err(|_| "附件路径不在工作区内".to_string())?
        .to_string_lossy()
        .replace('\\', "/");
    Ok((final_name, rel, meta.len() as i64))
}

/// 热迁移：把数据库与附件复制到新工作区。
///
/// **不换连接**：调用方在指针写成功之后再换（否则指针失败会留下
/// 「连接=新库 / 指针=旧目录」的分裂状态）。
/// **旧目录一笔都不删**：迁移出错时旧库还能继续用，用户也能一键切回。
pub fn migrate(conn: &Connection, from: &Path, to: &Path) -> Result<(), String> {
    let from_c = from
        .canonicalize()
        .map_err(|e| format!("取当前工作区路径失败：{e}"))?;
    std::fs::create_dir_all(to).map_err(|e| format!("建目标文件夹失败：{e}"))?;
    let to_c = to
        .canonicalize()
        .map_err(|e| format!("取目标文件夹路径失败：{e}"))?;
    if to_c == from_c || to_c.starts_with(&from_c) || from_c.starts_with(&to_c) {
        return Err("新工作区不能是当前工作区本身、它的内部或它的上层目录".to_string());
    }

    let target_db = to.join("ringtone.db");
    if target_db.exists() {
        return Err(
            "目标文件夹里已经有 ringtone.db；要复用请选「直接切换」，要迁移请换一个空文件夹"
                .to_string(),
        );
    }
    ensure_layout(to)?;

    // WAL 里的内容要落进主库文件，否则 VACUUM INTO 会漏掉最近的写入
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .map_err(|e| format!("checkpoint 失败：{e}"))?;
    let sql = format!(
        "VACUUM INTO '{}'",
        target_db.to_string_lossy().replace('\'', "''")
    );
    if let Err(e) = conn.execute_batch(&sql) {
        // VACUUM 可能已经建出半成品，删掉这一次的产物（明确单个路径，不碰别的）
        let _ = std::fs::remove_file(&target_db);
        return Err(format!("复制数据库失败：{e}"));
    }
    if let Err(e) = copy_tree(&from.join(ATTACH_DIR), &to.join(ATTACH_DIR)) {
        // 附件没复制完就不能留下这份「看起来能用」的库，否则重试会被拒
        let _ = std::fs::remove_file(&target_db);
        return Err(e);
    }
    Ok(())
}

/// 递归复制目录内容（只复制，不删除任何东西）。
fn copy_tree(from: &Path, to: &Path) -> Result<u64, String> {
    if !from.exists() {
        return Ok(0);
    }
    std::fs::create_dir_all(to).map_err(|e| format!("建目录失败（{}）：{e}", to.display()))?;
    let mut copied = 0;
    let entries = std::fs::read_dir(from).map_err(|e| format!("读目录失败：{e}"))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("读目录项失败：{e}"))?;
        let src = entry.path();
        let dest = to.join(entry.file_name());
        let meta = entry.metadata().map_err(|e| e.to_string())?;
        if meta.is_dir() {
            copied += copy_tree(&src, &dest)?;
        } else {
            std::fs::copy(&src, &dest)
                .map_err(|e| format!("复制失败（{}）：{e}", src.display()))?;
            copied += 1;
        }
    }
    Ok(copied)
}

#[cfg(test)]
pub(crate) fn temp_dir_for_test(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("rt-{tag}-{}", crate::time::now_ms()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    #[test]
    fn sanitize_replaces_windows_illegal_chars() {
        assert_eq!(sanitize(r#"a/b\c:d*e?f"g<h>i|j"#), "a_b_c_d_e_f_g_h_i_j");
        assert!(!sanitize("").is_empty(), "空标题要有个兜底名");
        assert!(
            sanitize(&"长".repeat(200)).chars().count() <= 60,
            "目录名不能无限长"
        );
    }

    #[test]
    fn unique_path_adds_counter() {
        let dir = temp_dir_for_test("unique");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), b"x").unwrap();
        let p = unique_path(&dir, "a.txt");
        assert_eq!(p.file_name().unwrap(), "a (1).txt");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrate_copies_db_and_attachments() {
        let from = temp_dir_for_test("from");
        let to = temp_dir_for_test("to");
        ensure_layout(&from).unwrap();
        ensure_layout(&to).unwrap();
        let conn = Connection::open(from.join("ringtone.db")).unwrap();
        crate::db::migrate(&conn).unwrap();
        conn.execute(
            "INSERT INTO tasks (title, day, remind_offsets, created_ms, updated_ms) \
             VALUES ('旧任务', ?1, '[0]', 1, 1)",
            params![crate::time::today_local()],
        )
        .unwrap();
        std::fs::create_dir_all(from.join("attachments/x#1")).unwrap();
        std::fs::write(from.join("attachments/x#1/f.txt"), b"hello").unwrap();

        migrate(&conn, &from, &to).unwrap();

        // migrate 不换连接（调用方在指针写成功后才换），所以这里自己打开新库核对
        let fresh = Connection::open(to.join("ringtone.db")).unwrap();
        let n: i64 = fresh
            .query_row("SELECT COUNT(*) FROM tasks", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1, "新库要带上原有数据");
        assert!(to.join("attachments/x#1/f.txt").exists(), "附件要复制过去");
        assert!(from.join("ringtone.db").exists(), "旧库不能删，要能回退");

        let _ = std::fs::remove_dir_all(&from);
        let _ = std::fs::remove_dir_all(&to);
    }

    #[test]
    fn migrate_refuses_nested_target() {
        let from = temp_dir_for_test("nest-from");
        ensure_layout(&from).unwrap();
        let conn = Connection::open(from.join("ringtone.db")).unwrap();
        crate::db::migrate(&conn).unwrap();

        // 目标在当前工作区内部：必须拒绝，否则 copy_tree 会自我复制
        let inside = from.join(ATTACH_DIR).join("更深一层");
        let err = migrate(&conn, &from, &inside).unwrap_err();
        assert!(err.contains("不能是当前工作区"), "错误文案要说清楚：{err}");

        let _ = std::fs::remove_dir_all(&from);
    }
}
