import { invoke } from "@tauri-apps/api/core";

/** 与 docs/dev-design-v2.md §3 数据模型对齐的前端类型 */

/** params_schema 的 options 选项（dev-design §3.2）：值 + 可选描述 */
export interface ParamOption {
  value: string | number | boolean;
  description?: string;
}

export interface ParamSchemaEntry {
  type: string;
  default?: unknown;
  /** 参数描述（界面提示） */
  description?: string;
  /** 可选值枚举：声明后「高级参数」用下拉框展示与切换 */
  options?: Array<ParamOption | string | number | boolean>;
  /** 保留项 image 的 Base64 包装形态：raw | data-url（dev-design §3.2） */
  encoding?: string;
}

/** options 项归一化：纯标量项等价于 { value }（dev-design §3.2） */
export function normalizeOptions(entry: ParamSchemaEntry): ParamOption[] {
  return (entry.options ?? []).map((option) =>
    typeof option === "object" && option !== null ? option : { value: option },
  );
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
  /** 用户上传图片（第一张，兼容旧数据） */
  image_ref?: string | null;
  /** 用户上传的全部图片（多图场景）；旧数据为空时回退 image_ref */
  image_refs?: string[] | null;
  result_ref?: string | null;
  /** 全部生成结果（图层拆分/组图多图）；旧数据为空时回退 result_ref */
  result_refs?: string[] | null;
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
