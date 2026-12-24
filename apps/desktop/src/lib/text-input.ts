/**
 * 受控文本输入的值提交辅助（dev-design §11.2）。
 *
 * 契约要点（回归必看）：
 * 1. ui-sdk 受控文本组件（如 `Input`）只认 `value` + `onValueChange`：传 `onChange`
 *    不会更新状态，且组件会把 DOM 值回写为旧值，表现为“输入框无法输入”。
 * 2. 原生 `<input>/<textarea>` 用 `onInput` 逐键提交状态（`onChange` 只在失焦时触发，
 *    ⌘+Enter 发送等路径会读到旧值）。
 * 3. 输入法（IME）组合期间不提交，避免写回 `value` 打断中文输入；组合结束后
 *    再一次性提交（组件/浏览器会在 compositionend 或随后的 input 事件补报）。
 */

/** ui-sdk `onValueChange` 回调：跳过输入法组合中间态 */
export function commitValue(set: (value: string) => void) {
  return (value: string, details: { event?: Event }): void => {
    const event = details.event as InputEvent | undefined;
    if (event?.isComposing) return;
    set(value);
  };
}

/** 原生 `<input>/<textarea>` 的受控提交：input 逐键提交 + compositionend 兜底 */
export function commitInput(set: (value: string) => void) {
  return {
    onInput: (event: InputEvent): void => {
      if (event.isComposing) return;
      set((event.currentTarget as HTMLInputElement | HTMLTextAreaElement).value);
    },
    onCompositionEnd: (event: CompositionEvent): void => {
      set((event.currentTarget as HTMLInputElement | HTMLTextAreaElement).value);
    },
  };
}
