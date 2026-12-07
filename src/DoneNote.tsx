import { useEffect, useRef, useState } from "react";

/**
 * 「完成结果」小弹框。
 *
 * 勾完成时先弹这个：写一句这次到底干成了什么，事后列表、总览、导出都能看到。
 * 必填由 `done.note_required` 决定（设置里可关）；关掉后多一个「跳过」。
 */
export default function DoneNote({
  title,
  initial,
  required,
  onCancel,
  onConfirm,
}: {
  /** 任务标题（只用来告诉用户「完成的是哪条」） */
  title: string;
  /** 上次写过的结果（取消完成后再勾选时预填） */
  initial: string;
  required: boolean;
  onCancel: () => void;
  /** `null` = 用户点了「跳过」（只有非必填时才有这个按钮） */
  onConfirm: (note: string | null) => void;
}) {
  const [text, setText] = useState(initial);
  const ref = useRef<HTMLTextAreaElement | null>(null);

  useEffect(() => {
    ref.current?.focus();
    // 预填了就把光标放到末尾：用户多半是接着改，而不是全删重写
    const n = ref.current?.value.length ?? 0;
    ref.current?.setSelectionRange(n, n);
  }, []);

  const empty = text.trim() === "";
  const blocked = required && empty;

  return (
    <div
      className="modal-mask"
      role="dialog"
      aria-modal="true"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onCancel();
      }}
    >
      <div className="modal">
        <div className="modal-head">
          <strong>完成：{title}</strong>
        </div>
        <p className="modal-hint">
          记一句完成结果，方便以后回看（Enter 保存 · Shift+Enter 换行 · Esc 取消）。
        </p>
        <textarea
          ref={ref}
          className="modal-input"
          rows={3}
          value={text}
          placeholder={required ? "必填：这件事最后干成什么样了？" : "完成结果（可跳过）"}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              if (!blocked) onConfirm(text.trim());
            }
            if (e.key === "Escape") {
              e.preventDefault();
              onCancel();
            }
          }}
        />
        {blocked ? <div className="modal-warn">请填写完成结果</div> : null}
        <div className="modal-row">
          <button type="button" className="ghost" onClick={onCancel}>
            取消
          </button>
          <span className="spacer" />
          {required ? null : (
            <button type="button" className="ghost" onClick={() => onConfirm(null)}>
              跳过
            </button>
          )}
          <button
            type="button"
            className="primary"
            disabled={blocked}
            onClick={() => onConfirm(text.trim())}
          >
            完成
          </button>
        </div>
      </div>
    </div>
  );
}
