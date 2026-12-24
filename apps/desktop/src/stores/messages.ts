import { createSignal } from "solid-js";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { createAsyncStore } from "~/lib/async";
import { cmd, type Message } from "~/lib/ipc";

const store = createAsyncStore<Message[]>(() => cmd<Message[]>("list_messages"));

export const messages = store.data;
export const messagesLoading = store.loading;

export function refetch(): Promise<void> {
  return store.refetch();
}

export const [sending, setSending] = createSignal(false);
export const [sendError, setSendError] = createSignal<string | null>(null);
export const [sendProgress, setSendProgress] = createSignal<string | null>(null);
export const [retryingId, setRetryingId] = createSignal<string | null>(null);

let progressUnlisten: UnlistenFn | undefined;

/** 订阅 send_progress 事件（compressing / requesting / saving） */
export async function initProgressListener(): Promise<void> {
  if (progressUnlisten) return;
  progressUnlisten = await listen<string>("send_progress", (event) => {
    setSendProgress(event.payload);
  });
}

export interface SendInput {
  imagePath: string;
  prompt: string;
  providerFile: string;
  paramOverrides?: Record<string, unknown>;
}

/**
 * 发送图片 + 提示词。
 * API 失败时后端已落盘 user(done)/assistant(failed) 消息（dev-design §10），
 * 因此错误后仍刷新列表，让用户看到可重试的失败消息。
 */
export async function sendMessage(input: SendInput): Promise<void> {
  await initProgressListener();
  setSending(true);
  setSendError(null);
  setSendProgress(null);
  try {
    await cmd("send_message", {
      imagePath: input.imagePath,
      prompt: input.prompt,
      providerFile: input.providerFile,
      paramOverrides: input.paramOverrides ?? {},
    });
    await store.refetch();
  } catch (e) {
    setSendError((e as Error).message);
    await store.refetch();
  } finally {
    setSending(false);
    setSendProgress(null);
  }
}

export async function retryMessage(messageId: string): Promise<void> {
  await initProgressListener();
  setSendError(null);
  setRetryingId(messageId);
  try {
    await cmd("retry_message", { messageId });
  } catch (e) {
    setSendError((e as Error).message);
  } finally {
    setRetryingId(null);
    await store.refetch();
  }
}

export async function clearConversation(): Promise<void> {
  await cmd("clear_conversation");
  store.set([]);
}
