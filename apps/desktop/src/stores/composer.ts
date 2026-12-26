import { createSignal } from "solid-js";

/**
 * 待发送图片的绝对路径列表：
 * - 文件选择器写入（Composer「选择图片」；`params_schema.image.type: string[]` 时可多选）
 * - 右键菜单「添加到对话」追加（lib/context-menu.ts）
 *
 * 只存路径不存图片字节（AGENT.md §3.3：IPC 只传文件路径与 JSON）。
 */
export const [draftImages, setDraftImages] = createSignal<string[]>([]);

/** 追加待发送图片（按路径去重，保持原顺序） */
export function addDraftImages(paths: string[]): void {
  setDraftImages((current) => {
    const next = [...current];
    for (const path of paths) {
      if (!next.includes(path)) next.push(path);
    }
    return next;
  });
}

/** 移除单张待发送图片 */
export function removeDraftImage(path: string): void {
  setDraftImages((current) => current.filter((item) => item !== path));
}

/** 清空待发送图片 */
export function clearDraftImages(): void {
  setDraftImages([]);
}
