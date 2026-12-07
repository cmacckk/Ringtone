import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  Attachment,
  addAttachments,
  advanceToJson,
  listAttachments,
  openAttachment,
  removeAttachment,
  revealAttachment,
  deleteTasks,
  notifyKindsToJson,
  parseAdvance,
  parseNotifyKinds,
  parseRepeat,
  repeatToJson,
  setOccurrenceDone,
  setTaskDone,
  stopRepeat,
  updateTask,
  type RepeatRule,
  type Task,
} from "./api";
import { hmFromMs, msFromHm } from "./day";
import AdvanceSelect from "./Advance";
import NotifyPicker from "./Notify";
import RepeatEditor from "./Repeat";

function message(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

function humanSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

/**
 * 任务的「详细编辑」面板。
 *
 * 编辑框里那些内联的输入框只够改标题 / 时间；这里放全量字段：
 * 备注、日期、重复规则、提前提醒、通知渠道、重点、**完成结果**。
 * 保存走 `update_task`，结果另走 `set_task_done` / `set_occurrence_done`——
 * 后者不在 `TaskInput` 里，因为「填写结果」和「改任务定义」是两件事。
 */
export default function TaskDetail({
  task,
  day,
  kinds,
  onClose,
  onSaved,
}: {
  task: Task;
  /** 正在看的那一天：重复任务的完成结果按天记，必须用它 */
  day: string;
  /** 当前启用中的渠道类型（决定通知渠道勾选框显示哪些） */
  kinds: string[];
  onClose: () => void;
  /** 保存成功或删除后回调；`null` = 任务没了 */
  onSaved: (next: Task | null) => void;
}) {
  const [title, setTitle] = useState(task.title);
  const [body, setBody] = useState(task.body);
  const [d, setD] = useState(task.day);
  const [hm, setHm] = useState(hmFromMs(task.due_at_ms));
  const [rule, setRule] = useState<RepeatRule | null>(parseRepeat(task.repeat_rule));
  const [advance, setAdvance] = useState<number | null>(parseAdvance(task.remind_offsets));
  const [note, setNote] = useState(task.done_note);
  const [notify, setNotify] = useState<string[] | null>(parseNotifyKinds(task.notify_channels));
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  const [atts, setAtts] = useState<Attachment[]>([]);

  useEffect(() => {
    let alive = true;
    listAttachments(task.id)
      .then((list) => {
        if (alive) setAtts(list);
      })
      .catch((e: unknown) => {
        if (alive) setErr(message(e));
      });
    return () => {
      alive = false;
    };
  }, [task.id]);

  async function addFiles() {
    try {
      const picked = await open({ multiple: true, title: "选择附件" });
      if (picked === null) return;
      const paths = Array.isArray(picked) ? picked : [picked];
      if (paths.length === 0) return;
      const added = await addAttachments(task.id, paths);
      setAtts((prev) => [...prev, ...added]);
    } catch (e: unknown) {
      setErr(message(e));
    }
  }

  async function removeAtt(a: Attachment) {
    if (!window.confirm(`移除附件「${a.name}」？文件会从工作区里删掉。`)) return;
    try {
      await removeAttachment(a.id);
      setAtts((prev) => prev.filter((x) => x.id !== a.id));
    } catch (e: unknown) {
      setErr(message(e));
    }
  }

  const noteChanged = note !== task.done_note;

  async function onSave() {
    const t = title.trim();
    if (!t) {
      setErr("标题不能为空");
      return;
    }
    setBusy(true);
    setErr("");
    try {
      await updateTask(task.id, {
        title: t,
        body,
        day: d,
        due_at_ms: msFromHm(d, hm),
        repeat_rule: repeatToJson(rule),
        // null = 没动那个下拉，后端保持原值
        remind_offsets: advance === null ? null : advanceToJson(advance),
        notify_channels: notifyKindsToJson(notify),
      });
      // 完成结果和任务定义分开存：只有「已完成的这一次」才有意义
      if (task.done && noteChanged) {
        if (task.repeat_rule !== null) {
          await setOccurrenceDone(task.id, day, true, note);
        } else {
          await setTaskDone(task.id, true, note);
        }
      }
      onSaved(null);
    } catch (e: unknown) {
      setErr(message(e));
    } finally {
      setBusy(false);
    }
  }

  async function onDelete() {
    if (!window.confirm(`删除「${task.title}」？`)) return;
    setBusy(true);
    setErr("");
    try {
      await deleteTasks([task.id]);
      onSaved(null);
    } catch (e: unknown) {
      setErr(message(e));
      setBusy(false);
    }
  }

  async function onStopRepeat() {
    if (!window.confirm("停止重复？以后不再生成新的提醒，任务和已经勾过的记录都保留。")) return;
    setBusy(true);
    setErr("");
    try {
      await stopRepeat(task.id);
      setRule(null);
      onSaved(null);
    } catch (e: unknown) {
      setErr(message(e));
      setBusy(false);
    }
  }

  return (
    <div className="panel">
      <div className="panel-head">
        <strong>详细编辑</strong>
        <span className="spacer" />
        <button type="button" className="ghost" disabled={busy} onClick={onClose}>
          返回
        </button>
      </div>

      <div className="card">
        <label className="field">
          <span>标题</span>
          <input value={title} onChange={(e) => setTitle(e.target.value)} autoFocus />
        </label>
        <label className="field">
          <span>备注（到点会一起推出去）</span>
          <textarea rows={3} value={body} onChange={(e) => setBody(e.target.value)} />
        </label>
        <div className="row">
          <label className="field">
            <span>日期</span>
            <input type="date" value={d} onChange={(e) => setD(e.target.value)} />
          </label>
          <label className="field">
            <span>时刻</span>
            <input type="time" value={hm} onChange={(e) => setHm(e.target.value)} />
          </label>
        </div>

        <RepeatEditor
          rule={rule}
          day={d}
          onChange={setRule}
          from={{ value: d, onChange: setD }}
          extra={
            <>
              <AdvanceSelect value={advance} onChange={setAdvance} />
              <NotifyPicker kinds={notify} available={kinds} onChange={setNotify} />
            </>
          }
        />

        {task.repeat_rule !== null ? (
          <div className="row">
            <button type="button" disabled={busy} onClick={() => void onStopRepeat()}>
              停止重复
            </button>
            <span className="muted">
              {task.repeated ? "这是重复任务展开出来的一天，改的是整个系列" : "勾选 = 完成本次，系列继续"}
            </span>
          </div>
        ) : null}
      </div>

      <div className="card">
        <div className="card-head">
          <strong>完成结果</strong>
          <span className="muted">
            {task.done ? "这一次已经完成" : "勾选完成后才能填写"}
            {task.repeat_rule !== null ? ` · ${day}` : ""}
          </span>
        </div>
        <textarea
          rows={3}
          value={note}
          disabled={!task.done}
          placeholder={task.done ? "这次最后干成什么样了？" : "先勾完成，再回来补结果"}
          onChange={(e) => setNote(e.target.value)}
        />
      </div>

      <div className="card">
        <div className="card-head">
          <strong>附件</strong>
          <span className="muted">{atts.length > 0 ? `${atts.length} 个` : "也可以直接把文件拖到列表里的这条提醒上"}</span>
          <span className="spacer" />
          <button type="button" className="ghost" onClick={() => void addFiles()}>
            添加文件…
          </button>
        </div>
        {atts.length === 0 ? (
          <p className="hint">还没有附件。</p>
        ) : (
          <div className="att-list">
            {atts.map((a) => (
              <div className="att" key={a.id}>
                <span className="att-name" title={a.name}>
                  {a.name}
                </span>
                <span className="att-size">{humanSize(a.size)}</span>
                <button type="button" className="mini" onClick={() => void openAttachment(a.id)}>
                  打开
                </button>
                <button type="button" className="mini" onClick={() => void revealAttachment(a.id)}>
                  定位
                </button>
                <button type="button" className="mini" onClick={() => void removeAtt(a)}>
                  移除
                </button>
              </div>
            ))}
          </div>
        )}
      </div>

      {err ? <div className="error">{err}</div> : null}

      <div className="row">
        <button type="button" className="primary" disabled={busy} onClick={() => void onSave()}>
          保存
        </button>
        <span className="spacer" />
        <button type="button" className="ghost" disabled={busy} onClick={() => void onDelete()}>
          删除
        </button>
      </div>
    </div>
  );
}
