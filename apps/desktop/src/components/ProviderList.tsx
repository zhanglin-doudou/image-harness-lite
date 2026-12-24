import { For, Show, type JSX } from "@solidjs/web";
import { Badge } from "~/components/ui/badge";
import { Button } from "~/components/ui/button";
import type { ProviderEntry } from "~/lib/ipc";

interface Props {
  entries: ProviderEntry[];
  currentFile: string | null;
  onSetCurrent: (file: string) => void;
  onEdit: (entry: Extract<ProviderEntry, { status: "valid" }>) => void;
  onDuplicate: (file: string) => void;
  onDelete: (file: string, name: string) => void;
  onExport: (file: string) => void;
}

export default function ProviderList(props: Props): JSX.Element {
  return (
    <div class="flex flex-col divide-y divide-border">
      <For
        each={props.entries}
        fallback={
          <p class="py-4 text-sm text-muted-foreground">
            还没有提供商配置，点击“新增配置”开始。
          </p>
        }
      >
        {(entry) => {
          const valid = () => (entry.status === "valid" ? entry : null);
          const name = () => valid()?.config.name ?? entry.file;
          const error = () => (entry.status === "invalid" ? entry.error : null);
          const isCurrent = () => entry.file === props.currentFile;
          return (
            <div class="flex items-start justify-between gap-4 py-3">
              <div class="min-w-0">
                <div class="flex items-center gap-2">
                  <span class="font-medium">{name()}</span>
                  <Show when={isCurrent()}>
                    <Badge>当前</Badge>
                  </Show>
                  <Badge variant={entry.status === "valid" ? "secondary" : "destructive"}>
                    {entry.status === "valid" ? "有效" : "无效"}
                  </Badge>
                </div>
                <Show when={valid()}>
                  {(item) => (
                    <div class="mt-1 max-w-xl truncate text-xs text-muted-foreground">
                      {item().config.api}
                    </div>
                  )}
                </Show>
                <Show when={error()}>
                  {(text) => (
                    <div class="mt-1 text-xs text-destructive">{text()}</div>
                  )}
                </Show>
              </div>
              <div class="flex shrink-0 items-center gap-1.5">
                <Show when={valid() && !isCurrent()}>
                  <Button
                    variant="outline"
                    size="xs"
                    onClick={() => props.onSetCurrent(entry.file)}
                  >
                    设为当前
                  </Button>
                </Show>
                <Show when={valid()}>
                  <Button
                    variant="ghost"
                    size="xs"
                    onClick={() => props.onEdit(valid()!)}
                  >
                    编辑
                  </Button>
                  <Button
                    variant="ghost"
                    size="xs"
                    onClick={() => props.onDuplicate(entry.file)}
                  >
                    复制
                  </Button>
                  <Button
                    variant="ghost"
                    size="xs"
                    onClick={() => props.onExport(entry.file)}
                  >
                    导出
                  </Button>
                </Show>
                <Button
                  variant="destructive"
                  size="xs"
                  onClick={() => props.onDelete(entry.file, name())}
                >
                  删除
                </Button>
              </div>
            </div>
          );
        }}
      </For>
    </div>
  );
}
