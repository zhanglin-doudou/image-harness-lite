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
  /** 输入图片绝对路径数组；多图仅 `params_schema.image.type: string[]` 配置可用 */
  imagePaths: string[];
  prompt: string;
  providerFile: string;
  /** 发送时配置名快照，用于乐观上屏消息的 footer */
  providerName?: string;
  paramOverrides?: Record<string, unknown>;
}

/**
 * 发送图片 + 提示词。
 * 点击发送即乐观上屏用户消息（status=pending），调用期间消息区由
 * Spinner + 秒级计时提示“模型正在思考中”；结束后以 refetch 的落盘消息替换临时消息。
 * API 失败时后端已落盘 user(done)/assistant(failed) 消息（dev-design §10），
 * 因此错误后仍刷新列表，让用户看到可重试的失败消息。
 */
export async function sendMessage(input: SendInput): Promise<void> {
  // 优先上屏：不等接口返回，先把消息显示出来
  store.set([
    ...(store.data() ?? []),
    {
      id: `pending-${Date.now()}`,
      role: "user",
      text: input.prompt,
      image_ref: input.imagePaths[0] ?? null,
      image_refs: input.imagePaths,
      result_ref: null,
      result_refs: [],
      provider_name: input.providerName ?? null,
      provider_file: input.providerFile,
      params: null,
      created_at: Math.floor(Date.now() / 1000),
      status: "pending",
      ref_cleared: false,
    },
  ]);
  setSending(true);
  setSendError(null);
  setSendProgress(null);
  await initProgressListener();
  try {
    await cmd("send_message", {
      imagePaths: input.imagePaths,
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
