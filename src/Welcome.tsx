import { useEffect, useState } from "react";
import {
  WorkspaceCheck,
  WorkspaceInfo,
  workspacePick,
  workspaceSet,
  workspaceValidate,
} from "./api";

function message(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

/**
 * 首次运行的工作区引导。
 *
 * 数据（待办 + 附件）全部放在用户选的文件夹里，所以第一次必须让用户知道这件事。
 * 不想被卡住的话可以直接用默认位置，之后在 设置 → 通用 → 工作区 里改。
 */
export default function Welcome({
  info,
  onDone,
}: {
  info: WorkspaceInfo;
  /** 选好之后让外面重新读一遍数据 */
  onDone: () => void;
}) {
  const [path, setPath] = useState(info.path);
  const [check, setCheck] = useState<WorkspaceCheck | null>(null);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");

  useEffect(() => {
    // 默认位置就是「本次启动已经在用的这个库」，它一定已经有 ringtone.db。
    // 对它报「已有数据」只会让新用户以为装过一次，所以只在用户选了别的文件夹时才预检。
    if (path === info.path) {
      setCheck(null);
      return;
    }
    workspaceValidate(path)
      .then(setCheck)
      .catch((e: unknown) => setErr(message(e)));
  }, [path, info.path]);

  async function pick() {
    try {
      const picked = await workspacePick();
      if (picked) {
        setErr("");
        setPath(picked);
      }
    } catch (e: unknown) {
      setErr(message(e));
    }
  }

  async function apply(target: string, confirmReuse = true) {
    setBusy(true);
    setErr("");
    try {
      const verdict = await workspaceValidate(target);
      if (!verdict.writable) {
        setErr(verdict.message);
        return;
      }
      if (verdict.has_db && confirmReuse) {
        const ok = window.confirm(
          "这个文件夹里已经有 Ringtone 数据。\n\n直接使用会打开这份已有数据（当前的空数据不会迁移过去）。继续？",
        );
        if (!ok) return;
      }
      await workspaceSet(target, false);
      onDone();
    } catch (e: unknown) {
      setErr(message(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="welcome" role="dialog" aria-modal="true">
      <div className="welcome-card">
        <h1>先选一个数据文件夹</h1>
        <p className="welcome-text">
          待办、附件、导出都会存在这个文件夹里。换电脑时把它整个拷走，再指到新位置就行——
          数据只在你自己机器上。
        </p>

        <div className="path-chip welcome-path" title={path}>
          {path}
        </div>

        <div className="row">
          <button type="button" className="ghost" disabled={busy} onClick={() => void pick()}>
            选择其他文件夹…
          </button>
          <span className="spacer" />
          <button type="button" disabled={busy} onClick={() => void apply(path)}>
            用这个文件夹
          </button>
        </div>

        {check ? <div className="hint">{check.message}</div> : null}
        {err ? <div className="error">{err}</div> : null}

        <div className="row">
          <span className="spacer" />
          <button
            type="button"
            className="ghost"
            disabled={busy}
            onClick={() => void apply(info.path, false)}
          >
            先用默认位置
          </button>
        </div>
        <p className="welcome-foot">
          之后可以在 设置 → 通用 → 工作区 里更换或迁移，旧文件夹不会被删除。
        </p>
      </div>
    </div>
  );
}
