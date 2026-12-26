import { createEffect, createSignal } from "solid-js";
import { For, Show, type JSX } from "@solidjs/web";
import { convertFileSrc } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { Button } from "~/components/ui/button";
import { allowAssetFile } from "~/lib/assets";
import {
  addDraftImages,
  clearDraftImages,
  draftImages,
  removeDraftImage,
  setDraftImages,
} from "~/stores/composer";
import {
  InputGroup,
  InputGroupAddon,
  InputGroupButton,
  InputGroupTextarea,
} from "~/components/ui/input-group";
import { commitInput } from "~/lib/text-input";

interface Props {
  disabled?: boolean;
  sending?: boolean;
  progress?: string | null;
  /** 当前配置 `params_schema.image.type` 为 `string[]`（Base64 数组）时开放多选 */
  multiImage?: boolean;
  /** 高级参数入口（Popover），由页面提供、渲染在「选择图片」旁边 */
  paramsSlot?: JSX.Element;
  onSend: (input: {
    imagePaths: string[];
    prompt: string;
  }) => void;
}

const PROGRESS_LABELS: Record<string, string> = {
  compressing: "压缩图片中…",
  requesting: "请求 API 中…",
  saving: "保存结果中…",
};

export default function Composer(props: Props): JSX.Element {
  const [prompt, setPrompt] = createSignal("");

  const pickImages = async (): Promise<void> => {
    const picked = await open({
      multiple: Boolean(props.multiImage),
      filters: [{ name: "图片", extensions: ["png", "jpg", "jpeg", "webp"] }],
    });
    const paths = typeof picked === "string" ? [picked] : (picked ?? []);
    if (paths.length === 0) return;
    // 放行给 asset protocol，预览与消息缩略图才能加载
    await Promise.all(paths.map((path) => allowAssetFile(path)));
    if (props.multiImage) {
      addDraftImages(paths);
    } else {
      setDraftImages(paths.slice(-1));
    }
  };

  // 切换到单图传输形态（string/multipart）时草稿收敛为最新一张
  createEffect(
    () => ({ multi: Boolean(props.multiImage), images: draftImages() }),
    ({ multi, images }) => {
      if (!multi && images.length > 1) {
        setDraftImages((current) => current.slice(-1));
      }
    },
  );

  const canSend = () =>
    !props.disabled &&
    !props.sending &&
    draftImages().length > 0 &&
    prompt().trim().length > 0;

  const send = (): void => {
    const images = draftImages();
    if (!canSend() || images.length === 0) return;
    props.onSend({
      imagePaths: images,
      prompt: prompt().trim(),
    });
    setPrompt("");
    clearDraftImages();
  };

  return (
    <div class="flex flex-col gap-2 border-t border-border bg-background p-4">
      <Show when={draftImages().length > 0}>
        <div class="flex flex-wrap items-center gap-2">
          <For each={draftImages()}>
            {(path) => (
              <div class="relative">
                <img
                  class="size-16 rounded-lg border border-border object-cover"
                  src={convertFileSrc(path)}
                  data-asset-ref={path}
                  alt="待发送图片"
                />
                <button
                  type="button"
                  aria-label="移除图片"
                  title="移除图片"
                  class="absolute -right-1.5 -top-1.5 flex size-5 items-center justify-center rounded-full border border-border bg-background text-muted-foreground shadow-sm hover:text-destructive"
                  onClick={() => removeDraftImage(path)}
                >
                  {/* Inline SVG icon from Lucide (https://lucide.dev), ISC License */}
                  <svg
                    width="12"
                    height="12"
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    stroke-width="2"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                    aria-hidden="true"
                    data-slot="icon"
                  >
                    <path d="M18 6 6 18" />
                    <path d="m6 6 12 12" />
                  </svg>
                </button>
              </div>
            )}
          </For>
          <Show when={draftImages().length > 1}>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => clearDraftImages()}
            >
              清空图片
            </Button>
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
            <div class="flex gap-1">
              <Button
                type="button"
                variant="outline"
                size="sm"
                disabled={props.disabled || props.sending}
                class="hover:text-sky-600 hover:border-sky-600"
                onClick={() => void pickImages()}
              >
                选择图片
              </Button>
              {props.paramsSlot}
            </div>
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
