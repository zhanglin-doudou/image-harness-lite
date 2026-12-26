import { createSignal } from 'solid-js';
import { For, Show, type JSX } from '@solidjs/web';
import { Bubble, BubbleContent } from '~/components/ui/bubble';
import { Button } from '~/components/ui/button';
import { Dialog, DialogContent, DialogTitle } from '~/components/ui/dialog';
import {
  Empty,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from '~/components/ui/empty';
import {
  Message,
  MessageContent,
  MessageFooter,
} from '~/components/ui/message';
import { Spinner } from '~/components/ui/spinner';
import {
  MessageScroller,
  MessageScrollerContent,
  MessageScrollerItem,
  MessageScrollerViewport,
} from '~/components/ui/message-scroller';
import { assetUrl } from '~/lib/assets';
import { formatDuration, formatTime } from '~/lib/format';
import type { Message as ChatMessage } from '~/lib/ipc';
import { createElapsedSeconds } from '~/lib/timer';

interface Props {
  messages: ChatMessage[];
  onRetry: (id: string) => void;
  retryingId?: string | null;
  sending?: boolean;
}

/** 思考中指示：Spinner + 文案 + 秒级计时 */
function ThinkingIndicator(props: { seconds: number }): JSX.Element {
  return (
    <div
      class="flex items-center gap-2 text-sm text-muted-foreground"
      role="status"
      aria-live="polite"
    >
      <Spinner />
      <span>模型正在思考中…</span>
      <span class="tabular-nums">已用时 {formatDuration(props.seconds)}</span>
    </div>
  );
}

/** 缩略图：相对缓存引用经 assetUrl 解析，点击放大 */
function Thumb(props: {
  reference: string;
  alt: string;
  onOpen: (url: string) => void;
}): JSX.Element {
  const [src, setSrc] = createSignal<string | null>(null);
  void assetUrl(props.reference).then(setSrc);
  return (
    <Show when={src()}>
      {(url) => (
        <img
          class="max-h-48 max-w-64 cursor-zoom-in rounded-lg object-cover"
          src={url()}
          data-asset-ref={props.reference}
          alt={props.alt}
          onClick={() => props.onOpen(url())}
        />
      )}
    </Show>
  );
}

function MessageItem(props: {
  message: ChatMessage;
  onRetry: (id: string) => void;
  retrying: boolean;
  elapsed: () => number;
  onOpen: (url: string) => void;
}): JSX.Element {
  const message = () => props.message;
  /** 用户上传的全部输入图；旧数据无 image_refs 时回退单张 image_ref */
  const imageRefs = (): string[] => {
    const current = message();
    if (current.role !== 'user') return [];
    if (current.image_refs && current.image_refs.length > 0) {
      return current.image_refs;
    }
    return current.image_ref ? [current.image_ref] : [];
  };
  /** 全部生成结果（图层拆分/组图多图）；旧数据无 result_refs 时回退单张 result_ref */
  const resultRefs = (): string[] => {
    const current = message();
    if (current.role !== 'assistant') return [];
    if (current.result_refs && current.result_refs.length > 0) {
      return current.result_refs;
    }
    return current.result_ref ? [current.result_ref] : [];
  };
  const failed = message().status === 'failed';
  return (
    <MessageScrollerItem>
      <Message
        align={failed ? 'center' : message().role === 'user' ? 'end' : 'start'}
      >
        <MessageContent>
          <Show when={message().text}>
            {(text) =>
              message().role === 'user' ? (
                <Bubble align="end" variant="muted">
                  <BubbleContent class="whitespace-pre-wrap break-words">
                    <Show when={imageRefs().length > 0}>
                      <div class="flex flex-wrap items-start gap-2">
                        <For each={imageRefs()}>
                          {(reference) => (
                            <Thumb
                              reference={reference}
                              alt="用户上传图片"
                              onOpen={props.onOpen}
                            />
                          )}
                        </For>
                      </div>
                    </Show>
                    {text()}
                  </BubbleContent>
                </Bubble>
              ) : (
                <p class="whitespace-pre-wrap break-words text-sm leading-relaxed">
                  {text()}
                </p>
              )
            }
          </Show>

          <Show
            when={resultRefs().length > 0}
            fallback={
              <Show
                when={
                  message().role === 'assistant' &&
                  message().ref_cleared &&
                  message().status === 'done'
                }
              >
                <p class="text-sm text-muted-foreground">图片已清理</p>
              </Show>
            }
          >
            <div class="flex flex-wrap items-start gap-2">
              <For each={resultRefs()}>
                {(reference) => (
                  <Thumb
                    reference={reference}
                    alt="生成结果"
                    onOpen={props.onOpen}
                  />
                )}
              </For>
            </div>
          </Show>

          <Show when={failed}>
            <Show
              when={props.retrying}
              fallback={
                <Button
                  variant="outline"
                  size="sm"
                  class="max-w-[240px]"
                  onClick={() => props.onRetry(message().id)}
                >
                  重试
                </Button>
              }
            >
              <ThinkingIndicator seconds={props.elapsed()} />
            </Show>
          </Show>
        </MessageContent>
        <Show when={!failed}>
          <MessageFooter class="gap-2 text-xs text-muted-foreground">
            <Show when={message().provider_name}>
              {(name) => <span>{name()}</span>}
            </Show>
            <span>{formatTime(message().created_at)}</span>
          </MessageFooter>
        </Show>
      </Message>
    </MessageScrollerItem>
  );
}

export default function MessageList(props: Props): JSX.Element {
  const [lightbox, setLightbox] = createSignal<string | null>(null);
  const elapsed = createElapsedSeconds(
    () => Boolean(props.sending) || props.retryingId != null,
  );

  return (
    <div class="min-h-0 flex-1">
      <Show
        when={props.messages.length > 0 || Boolean(props.sending)}
        fallback={
          <Empty class="h-full">
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <svg
                  width="24"
                  height="24"
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="2"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  aria-hidden="true"
                >
                  <rect width="18" height="18" x="3" y="3" rx="2" />
                  <circle cx="9" cy="9" r="2" />
                  <path d="m21 15-3.1-3.1a2 2 0 0 0-2.8 0L6 21" />
                </svg>
              </EmptyMedia>
              <EmptyTitle>开始第一次生成</EmptyTitle>
              <EmptyDescription>
                选择图片、输入提示词，对图片做 AI 二次修改或重绘。
              </EmptyDescription>
            </EmptyHeader>
          </Empty>
        }
      >
        <MessageScroller class="h-full">
          <MessageScrollerViewport>
            <MessageScrollerContent class="gap-6 px-6 py-4">
              <For each={props.messages}>
                {(message) => (
                  <MessageItem
                    message={message}
                    onRetry={props.onRetry}
                    retrying={props.retryingId === message.id}
                    elapsed={elapsed}
                    onOpen={setLightbox}
                  />
                )}
              </For>
              <Show when={props.sending}>
                <MessageScrollerItem>
                  <Message align="start">
                    <MessageContent>
                      <ThinkingIndicator seconds={elapsed()} />
                    </MessageContent>
                  </Message>
                </MessageScrollerItem>
              </Show>
            </MessageScrollerContent>
          </MessageScrollerViewport>
        </MessageScroller>
      </Show>

      <Dialog
        open={lightbox() != null}
        onOpenChange={(next) => {
          if (!next) setLightbox(null);
        }}
      >
        <DialogContent class="max-w-4xl">
          <DialogTitle class="sr-only">图片预览</DialogTitle>
          <Show when={lightbox()}>
            {(url) => (
              <img
                class="max-h-[80vh] w-full rounded-lg object-contain"
                src={url()}
                alt="预览"
              />
            )}
          </Show>
        </DialogContent>
      </Dialog>
    </div>
  );
}
