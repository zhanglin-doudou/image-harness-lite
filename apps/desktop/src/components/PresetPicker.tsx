import { For, type JSX } from "@solidjs/web";
import { Button } from "~/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "~/components/ui/dialog";
import type { ProviderPreset } from "~/lib/ipc";

interface Props {
  presets: ProviderPreset[];
  onUse: (preset: ProviderPreset) => void;
  onCancel: () => void;
}

/**
 * 从预置新增（dev-design §4.7）：选择内置预置模板，
 * 回调后由设置页预填 ProviderForm（api_key 留空，由用户填写）。
 */
export default function PresetPicker(props: Props): JSX.Element {
  return (
    <Dialog
      open
      onOpenChange={(next) => {
        if (!next) props.onCancel();
      }}
    >
      <DialogContent class="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>从预置新增配置</DialogTitle>
          <DialogDescription>
            预置模板提取自厂商公开接口文档，已填好 name、api 与
            params_schema；下一步在表单中填写 API Key 即可保存。
          </DialogDescription>
        </DialogHeader>

        <div class="flex flex-col gap-2">
          <For
            each={props.presets}
            fallback={
              <p class="text-sm text-muted-foreground">暂无预置模板。</p>
            }
          >
            {(preset) => (
              <button
                type="button"
                class="flex flex-col items-start gap-1 rounded-lg border border-border p-3 text-left transition-colors hover:bg-muted"
                onClick={() => props.onUse(preset)}
              >
                <span class="text-sm font-medium">{preset.name}</span>
                <span class="truncate text-xs text-muted-foreground">
                  {preset.api}
                </span>
              </button>
            )}
          </For>
        </div>

        <DialogFooter>
          <Button variant="outline" onClick={() => props.onCancel()}>
            取消
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
