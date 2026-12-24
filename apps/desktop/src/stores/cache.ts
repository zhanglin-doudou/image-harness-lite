import { createAsyncStore } from "~/lib/async";
import { cmd, type CacheStats } from "~/lib/ipc";

const store = createAsyncStore<CacheStats>(() => cmd<CacheStats>("get_cache_stats"));

export const cacheStats = store.data;
export const cacheStatsLoading = store.loading;

export function refetchCacheStats(): Promise<void> {
  return store.refetch();
}

/** 清理图片缓存（含消息引用置换），返回删除文件数 */
export async function clearImageCache(): Promise<number> {
  const removed = await cmd<number>("clear_image_cache");
  await store.refetch();
  return removed;
}
