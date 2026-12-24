import { invoke } from "@tauri-apps/api/core";

/** 与 docs/dev-design-v2.md §3 数据模型对齐的前端类型 */

export interface ParamSchemaEntry {
  type: string;
  default?: unknown;
  /** 保留项 image 的 Base64 包装形态：raw | data-url（dev-design §3.2） */
  encoding?: string;
}

/** 内置预置模板（dev-design §4.7）：不含 api_key */
export interface ProviderPreset {
  id: string;
  name: string;
  api: string;
  params_schema: Record<string, ParamSchemaEntry>;
}

export interface ProviderConfig {
  name: string;
  api: string;
  params_schema: Record<string, ParamSchemaEntry>;
  api_key: string;
}

export type ProviderEntry =
  | { status: "valid"; file: string; config: ProviderConfig }
  | { status: "invalid"; file: string; error: string };

export interface AppSettings {
  current_provider_file: string | null;
  system_prompt: string;
}

export type MessageRole = "user" | "assistant";
export type MessageStatus = "pending" | "done" | "failed";

export interface Message {
  id: string;
  role: MessageRole;
  text: string;
  image_ref?: string | null;
  result_ref?: string | null;
  provider_name?: string | null;
  provider_file?: string | null;
  params?: Record<string, unknown> | null;
  created_at: number;
  status: MessageStatus;
  ref_cleared?: boolean;
}

export interface ProviderInfo {
  file: string;
  config: ProviderConfig;
}

export interface CacheStats {
  images_count: number;
  images_bytes: number;
  results_count: number;
  results_bytes: number;
}

/**
 * 统一 IPC 封装（AGENT.md §5：invoke 只允许出现在本文件）。
 * Rust 侧 AppError 以字符串形式返回，这里转为 Error 保留文案。
 */
export async function cmd<T>(
  name: string,
  args?: Record<string, unknown>,
): Promise<T> {
  try {
    return await invoke<T>(name, args);
  } catch (e) {
    throw new Error(typeof e === "string" ? e : ((e as Error).message ?? String(e)));
  }
}
