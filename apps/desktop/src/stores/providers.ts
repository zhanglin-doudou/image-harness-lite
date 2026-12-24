import { createAsyncStore } from "~/lib/async";
import {
  cmd,
  type ProviderConfig,
  type ProviderEntry,
  type ProviderInfo,
  type ProviderPreset,
} from "~/lib/ipc";

const store = createAsyncStore<ProviderEntry[]>(() =>
  cmd<ProviderEntry[]>("list_providers"),
);

export const providers = store.data;
export const providersLoading = store.loading;

export function refetchProviders(): Promise<void> {
  return store.refetch();
}

/** 内置预置模板列表（dev-design §4.7），供“从预置新增”预填表单 */
export async function listPresets(): Promise<ProviderPreset[]> {
  return cmd<ProviderPreset[]>("list_presets");
}

/** 新增（file=null，后端生成 slug）或编辑（file=文件名，不重命名） */
export async function saveProvider(
  file: string | null,
  config: ProviderConfig,
): Promise<ProviderInfo> {
  const info = await cmd<ProviderInfo>("save_provider", { file, config });
  await store.refetch();
  return info;
}

/** 删除；返回删除后新的当前配置文件名（可能为 null） */
export async function deleteProvider(file: string): Promise<string | null> {
  const next = await cmd<string | null>("delete_provider", { file });
  await store.refetch();
  return next;
}

/** 复制配置（name 自动追加“副本”，api_key 复用需前端先确认） */
export async function duplicateProvider(file: string): Promise<ProviderInfo> {
  const info = await cmd<ProviderInfo>("duplicate_provider", { file });
  await store.refetch();
  return info;
}

/** 导入 YAML；name 冲突时后端返回 NameConflict 错误（文案含“配置名已存在”） */
export async function importProvider(
  src: string,
  options?: { overwrite?: boolean; newName?: string },
): Promise<ProviderInfo> {
  const info = await cmd<ProviderInfo>("import_provider", {
    src,
    overwrite: options?.overwrite ?? null,
    newName: options?.newName ?? null,
  });
  await store.refetch();
  return info;
}

/** 导出单个 YAML 到 dest（内容含明文 API Key，调用方需提示） */
export async function exportProvider(file: string, dest: string): Promise<void> {
  await cmd("export_provider", { file, dest });
}
