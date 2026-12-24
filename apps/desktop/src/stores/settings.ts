import { createAsyncStore } from "~/lib/async";
import { cmd, type AppSettings } from "~/lib/ipc";

export const DEFAULT_SYSTEM_PROMPT =
  "你是一个图像编辑助手，根据用户的提示词对输入图片进行修改或重绘。";

const store = createAsyncStore<AppSettings>(() => cmd<AppSettings>("get_settings"));

export const settings = store.data;
export const settingsLoading = store.loading;

/** 当前激活的提供商配置文件名 */
export const currentProviderFile = () =>
  settings()?.current_provider_file ?? null;

export async function setCurrentProvider(file: string): Promise<void> {
  const next = await cmd<AppSettings>("set_current_provider", { file });
  store.set(next);
}

export async function saveSettings(next: AppSettings): Promise<void> {
  const saved = await cmd<AppSettings>("save_settings", { settings: next });
  store.set(saved);
}

/** 仅更新 system_prompt（设置页） */
export async function saveSystemPrompt(text: string): Promise<void> {
  const current = settings() ?? {
    current_provider_file: null,
    system_prompt: "",
  };
  await saveSettings({ ...current, system_prompt: text });
}

/** 删除配置后同步当前配置（delete_provider 的返回值） */
export function applyCurrentFile(file: string | null): void {
  const current = settings() ?? {
    current_provider_file: null,
    system_prompt: "",
  };
  store.set({ ...current, current_provider_file: file });
}
