import { listen } from "@tauri-apps/api/event";
import { save } from "@tauri-apps/plugin-dialog";
import { toast } from "solid-sonner";
import { resolveAssetPath } from "~/lib/assets";
import { cmd } from "~/lib/ipc";
import { addDraftImages } from "~/stores/composer";

/** Rust `menu::MenuAction` 的前端形态（dev-design §10 事件 `context_menu_action`） */
export type MenuAction =
  | { action: "save_image"; reference: string }
  | { action: "add_to_conversation"; reference: string }
  | { action: "copy_image"; ok: boolean }
  | { action: "copy_text"; ok: boolean; cut: boolean }
  | { action: "paste"; text: string };

/** 右键目标判定结果（dev-design §11.2 右键菜单） */
type Target =
  | { kind: "image"; reference: string }
  | { kind: "text"; text: string }
  | { kind: "input"; element: HTMLInputElement | HTMLTextAreaElement };

interface ShowRequest {
  kind: string;
  reference: string | null;
  text: string | null;
}

const ACTION_EVENT = "context_menu_action";

/** 右键时的输入框：粘贴插入目标 */
let pasteTarget: HTMLInputElement | HTMLTextAreaElement | null = null;
let initialized = false;

/** 目标判定优先级：图片 > 选中文字 > 输入框；其余区域不弹菜单 */
function detect(event: MouseEvent): Target | null {
  const target = event.target as HTMLElement | null;
  if (!target) return null;

  const image = target.closest<HTMLImageElement>("img[data-asset-ref]");
  const reference = image?.dataset.assetRef;
  if (image && reference) return { kind: "image", reference };

  const editable = target.closest<HTMLInputElement | HTMLTextAreaElement>(
    "input, textarea",
  );
  if (editable && !editable.disabled && !editable.readOnly) {
    const start = editable.selectionStart ?? 0;
    const end = editable.selectionEnd ?? 0;
    if (end > start) return { kind: "text", text: editable.value.slice(start, end) };
    return { kind: "input", element: editable };
  }

  const selected = window.getSelection()?.toString() ?? "";
  if (selected.trim().length > 0) return { kind: "text", text: selected };
  return null;
}

async function onContextMenu(event: MouseEvent): Promise<void> {
  // 屏蔽 WebView 自带右键菜单（返回/重新加载等）；无对应目标时不弹任何菜单
  event.preventDefault();
  const target = detect(event);
  if (!target) return;

  pasteTarget = target.kind === "input" ? target.element : null;
  const request: ShowRequest = {
    kind: target.kind,
    reference: null,
    text: null,
  };
  if (target.kind === "image") {
    // 交给 Rust 侧（保存/复制/添加到对话）用的都是绝对路径
    request.reference = await resolveAssetPath(target.reference);
  } else if (target.kind === "text") {
    request.text = target.text;
  }

  try {
    await cmd("show_context_menu", { request });
  } catch (e) {
    toast.error((e as Error).message);
  }
}

/** 剪切：删掉选中内容（输入框删值，页面删 DOM 选区） */
function deleteSelection(): void {
  const active = document.activeElement;
  if (
    active instanceof HTMLInputElement ||
    active instanceof HTMLTextAreaElement
  ) {
    const start = active.selectionStart ?? 0;
    const end = active.selectionEnd ?? 0;
    if (end > start) {
      active.setRangeText("", start, end, "end");
      active.dispatchEvent(new Event("input", { bubbles: true }));
    }
    return;
  }
  window.getSelection()?.deleteFromDocument();
}

/** 粘贴：在输入框光标处插入剪贴板文字并提交状态 */
function insertText(text: string): void {
  const element = pasteTarget;
  if (!element || !element.isConnected) return;
  const start = element.selectionStart ?? element.value.length;
  const end = element.selectionEnd ?? start;
  element.focus();
  element.setRangeText(text, start, end, "end");
  element.dispatchEvent(new Event("input", { bubbles: true }));
}

async function handleAction(payload: MenuAction): Promise<void> {
  switch (payload.action) {
    case "save_image": {
      const suggested = payload.reference.split(/[\\/]/).pop() ?? "image.png";
      const dest = await save({
        title: "保存图片",
        defaultPath: suggested,
        filters: [{ name: "图片", extensions: ["png", "jpg", "jpeg", "webp"] }],
      });
      if (!dest) return;
      try {
        await cmd("save_image_file", { path: payload.reference, dest });
        toast.success("图片已保存");
      } catch (e) {
        toast.error((e as Error).message);
      }
      break;
    }
    case "add_to_conversation":
      addDraftImages([payload.reference]);
      toast.success("已添加到对话");
      break;
    case "copy_image":
      if (payload.ok) toast.success("已复制图片");
      else toast.error("复制失败，请重试");
      break;
    case "copy_text":
      if (!payload.ok) {
        toast.error("复制失败，请重试");
        break;
      }
      if (payload.cut) {
        deleteSelection();
        toast.success("已剪切");
      } else {
        toast.success("已复制");
      }
      break;
    case "paste":
      insertText(payload.text);
      break;
  }
}

/** App 启动时调用一次：接管右键菜单（tauri::menu 原生菜单，动作经事件回传） */
export function initContextMenu(): void {
  if (initialized) return;
  initialized = true;
  document.addEventListener(
    "contextmenu",
    (event) => void onContextMenu(event as MouseEvent),
    true,
  );
  void listen<MenuAction>(ACTION_EVENT, (event) =>
    void handleAction(event.payload),
  );
}
