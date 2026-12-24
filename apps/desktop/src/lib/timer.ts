import { createEffect, createSignal } from "solid-js";

/**
 * 秒级计时：`active` 为 true 时从 0 开始每秒累加，转为 false 后归零。
 * 用于接口调用期间展示“已用时 N 秒”。
 */
export function createElapsedSeconds(active: () => boolean): () => number {
  const [seconds, setSeconds] = createSignal(0);

  createEffect(
    () => active(),
    (isActive) => {
      if (!isActive) {
        setSeconds(0);
        return;
      }
      const startedAt = Date.now();
      const handle = setInterval(() => {
        setSeconds(Math.floor((Date.now() - startedAt) / 1000));
      }, 1000);
      // 下一次执行前或销毁时清理定时器
      return () => clearInterval(handle);
    },
  );

  return seconds;
}
