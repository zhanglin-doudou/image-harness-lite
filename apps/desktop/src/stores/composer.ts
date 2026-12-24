import { createSignal } from "solid-js";

/**
 * 待发送图片的绝对路径：
 * - 文件选择器写入（Composer「选择图片」）
 * - 右键菜单「添加到对话」写入（lib/context-menu.ts）
 */
export const [draftImage, setDraftImage] = createSignal<string | null>(null);
