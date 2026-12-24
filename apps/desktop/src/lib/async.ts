import { createSignal } from "solid-js";

export interface AsyncStore<T> {
  /** 当前数据（未加载完成为 undefined） */
  data: () => T | undefined;
  /** 是否加载中 */
  loading: () => boolean;
  /** 重新加载 */
  refetch: () => Promise<void>;
  /** 本地覆写（如发送后就地更新） */
  set: (value: T) => void;
}

/**
 * 轻量异步数据源。
 * Solid 2 移除了 createResource（异步改由 frames/Loading 模型承担），
 * 这里用纯 signal 复刻本项目需要的 data/loading/refetch/set 契约。
 */
export function createAsyncStore<T>(loader: () => Promise<T>): AsyncStore<T> {
  const [data, setData] = createSignal<T | undefined>(undefined);
  const [loading, setLoading] = createSignal(true);

  const refetch = async (): Promise<void> => {
    setLoading(true);
    try {
      const value = await loader();
      setData(() => value);
    } catch {
      // 加载失败保留旧值；调用方按需弹错
    } finally {
      setLoading(false);
    }
  };

  void refetch();

  return {
    data,
    loading,
    refetch,
    set: (value: T) => setData(() => value),
  };
}
