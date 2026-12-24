import { createSignal } from "solid-js";
import { Show, type JSX } from "@solidjs/web";
import { convertFileSrc } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import ParamFields from "~/components/ParamFields";
import { Button } from "~/components/ui/button";
import { allowAssetFile } from "~/lib/assets";
import { draftImage, setDraftImage } from "~/stores/composer";
import {
  InputGroup,
  InputGroupAddon,
  InputGroupButton,
  InputGroupTextarea,
} from "~/components/ui/input-group";
import type { ParamSchemaEntry } from "~/lib/ipc";
import { commitInput } from "~/lib/text-input";

interface Props {
  disabled?: boolean;
  sending?: boolean;
  progress?: string | null;
  paramsSchema?: Record<string, ParamSchemaEntry>;
  onSend: (input: {
    imagePath: string;
    prompt: string;
    paramOverrides: Record<string, unknown>;
  }) => void;
}

const PROGRESS_LABELS: Record<string, string> = {
  compressing: "压缩图片中…",
  requesting: "请求 API 中…",
  saving: "保存结果中…",
};

export default function Composer(props: Props): JSX.Element {
  const [prompt, setPrompt] = createSignal("");
  const [overrides, setOverrides] = createSignal<Record<string, unknown>>({});
  const [showAdvanced, setShowAdvanced] = createSignal(false);

  const pickImage = async (): Promise<void> => {
    const picked = await open({
      multiple: false,
      filters: [{ name: "图片", extensions: ["png", "jpg", "jpeg", "webp"] }],
    });
    if (typeof picked === "string") {
      // 放行给 asset protocol，预览与消息缩略图才能加载
      await allowAssetFile(picked);
      setDraftImage(picked);
    }
  };

  const canSend = () =>
    !props.disabled &&
    !props.sending &&
    draftImage() != null &&
    prompt().trim().length > 0;

  const send = (): void => {
    const image = draftImage();
    if (!canSend() || image == null) return;
    props.onSend({
      imagePath: image,
      prompt: prompt().trim(),
      paramOverrides: overrides(),
    });
    setPrompt("");
    setOverrides({});
    setDraftImage(null);
    setShowAdvanced(false);
  };

  return (
    <div class="flex flex-col gap-2 border-t border-border bg-background p-4">
      <Show when={draftImage()}>
        {(path) => (
          <div class="flex items-center gap-3">
            <img
              class="size-16 rounded-lg border border-border object-cover"
              src={convertFileSrc(path())}
              data-asset-ref={path()}
              alt="待发送图片"
            />
            <Button
              variant="ghost"
              size="sm"
              onClick={() => setDraftImage(null)}
            >
              清空图片
            </Button>
          </div>
        )}
      </Show>

      <Show when={props.paramsSchema && Object.keys(props.paramsSchema).length > 0}>
        <div class="flex flex-col gap-2">
          <Button
            variant="ghost"
            size="sm"
            class="w-fit px-0 text-muted-foreground"
            onClick={() => setShowAdvanced(!showAdvanced())}
          >
            高级参数 {showAdvanced() ? "▲" : "▼"}
          </Button>
          <Show when={showAdvanced()}>
            <div class="flex flex-col gap-2 rounded-lg border border-dashed border-border p-3">
              <ParamFields
                schema={props.paramsSchema!}
                value={overrides()}
                onChange={setOverrides}
                disabled={props.disabled || props.sending}
              />
            </div>
          </Show>
        </div>
      </Show>

      <form
        class="w-full"
        onSubmit={(event) => {
          event.preventDefault();
          send();
        }}
      >
        <InputGroup>
          <InputGroupTextarea
            value={prompt()}
            rows={3}
            class="min-h-14"
            placeholder="输入提示词，描述要对图片做的修改…"
            aria-label="提示词"
            disabled={props.disabled || props.sending}
            {...commitInput(setPrompt)}
            onKeyDown={(e) => {
              if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
                e.preventDefault();
                send();
              }
            }}
          />
          <InputGroupAddon align="block-end" class="justify-between">
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={props.disabled || props.sending}
              class="hover:text-sky-600 hover:border-sky-600"
              onClick={() => void pickImage()}
            >
              选择图片
            </Button>
            <span class="text-xs text-muted-foreground">
              {props.disabled
                ? "请先在设置页配置提供商"
                : props.sending
                  ? (props.progress && PROGRESS_LABELS[props.progress]) || "发送中…"
                  : "⌘/Ctrl + Enter 发送"}
            </span>
            <InputGroupButton type="submit" size="sm" disabled={!canSend()}>
              发送
            </InputGroupButton>
          </InputGroupAddon>
        </InputGroup>
      </form>
    </div>
  );
}
