import { convertFileSrc } from "@tauri-apps/api/core";
import { cmd } from "./ipc";

/**
 * 消息中的引用 → 可显示的图片 URL：
 * - 远程 URL 原样返回
 * - 相对缓存引用（images/…、results/…）经 resolve_asset_path 解析为绝对路径，
 *   再走 asset protocol（$APPCACHE scope）转换
 */
export async function assetUrl(reference: string): Promise<string> {
  if (reference.startsWith("http://") || reference.startsWith("https://")) {
    return reference;
  }
  return convertFileSrc(await resolveAssetPath(reference));
}

/** 引用（缓存相对路径 / 绝对路径 / URL）→ 绝对路径或 URL（右键菜单等场景用） */
export function resolveAssetPath(reference: string): Promise<string> {
  return cmd<string>("resolve_asset_path", { reference });
}

/**
 * 把文件对话框选定的图片放行给 asset protocol（单文件白名单）。
 * asset scope 仅 `$APPCACHE/**`，不放行则预览/乐观上屏的缩略图加载不了。
 */
export function allowAssetFile(path: string): Promise<void> {
  return cmd<void>("allow_asset_file", { path });
}
