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
  const absolute = await cmd<string>("resolve_asset_path", { reference });
  return convertFileSrc(absolute);
}
