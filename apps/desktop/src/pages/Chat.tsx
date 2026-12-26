import { createSignal } from 'solid-js';
import { For, Show, type JSX } from '@solidjs/web';
import Composer from '~/components/Composer';
import MessageList from '~/components/MessageList';
import ParamFields from '~/components/ParamFields';
import { Button, buttonVariants } from '~/components/ui/button';
import {
  NativeSelect,
  NativeSelectOption,
} from '~/components/ui/native-select';
import {
  Popover,
  PopoverContent,
  PopoverTitle,
  PopoverTrigger,
} from '~/components/ui/popover';
import type { ProviderEntry } from '~/lib/ipc';
import { cn } from '~/lib/utils';
import {
  messages,
  retryMessage,
  retryingId,
  sendError,
  sendMessage,
  sending,
  sendProgress,
} from '~/stores/messages';
import { providers } from '~/stores/providers';
import {
  currentProviderFile,
  settingsLoading,
  setCurrentProvider,
} from '~/stores/settings';

export default function Chat(props: {
  onOpenSettings: () => void;
}): JSX.Element {
  const [retryError, setRetryError] = createSignal<string | null>(null);

  const validProviders = () =>
    (providers() ?? []).filter(
      (entry): entry is Extract<ProviderEntry, { status: 'valid' }> =>
        entry.status === 'valid',
    );

  const currentConfig = () =>
    validProviders().find((entry) => entry.file === currentProviderFile())
      ?.config;

  // 高级参数（Popover 内 ParamFields 的值）：发送时随请求提交并清空（dev-design §11.2）
  const [paramOverrides, setParamOverrides] = createSignal<
    Record<string, unknown>
  >({});
  const paramSchema = () => currentConfig()?.params_schema ?? {};
  const hasParams = () => Object.keys(paramSchema()).length > 0;

  const onSend = async (input: {
    imagePath: string;
    prompt: string;
  }): Promise<void> => {
    const file = currentProviderFile();
    if (!file) return;
    const overrides = paramOverrides();
    setParamOverrides({});
    await sendMessage({
      ...input,
      providerFile: file,
      providerName: currentConfig()?.name,
      paramOverrides: overrides,
    });
  };

  const onRetry = async (id: string): Promise<void> => {
    setRetryError(null);
    try {
      await retryMessage(id);
    } catch (e) {
      setRetryError((e as Error).message);
    }
  };

  return (
    <section class="flex h-full min-h-0 flex-col">
      <header class="flex items-center gap-3 border-b border-border px-6 py-3">
        <div class="flex gap-3 items-center">
          <span class="text-sm text-muted-foreground">图片生成服务配置</span>
          <Show
            when={validProviders().length > 0}
            fallback={
              <span class="flex items-center gap-2 text-sm text-muted-foreground">
                未配置 — 请先在设置页配置提供商
                <Button
                  variant="outline"
                  size="xs"
                  onClick={props.onOpenSettings}
                >
                  去设置
                </Button>
              </span>
            }
          >
            <NativeSelect
              class="w-56"
              value={currentProviderFile() ?? ''}
              disabled={sending()}
              onChange={(e) => void setCurrentProvider(e.currentTarget.value)}
            >
              <Show when={!currentProviderFile()}>
                <NativeSelectOption value="" disabled>
                  请选择配置
                </NativeSelectOption>
              </Show>
              <For each={validProviders()}>
                {(entry) => (
                  <NativeSelectOption value={entry.file}>
                    {entry.config.name}
                  </NativeSelectOption>
                )}
              </For>
            </NativeSelect>
          </Show>
          <span class="flex-1" />
          <Show when={settingsLoading()}>
            <span class="text-sm text-muted-foreground">加载中…</span>
          </Show>
        </div>

        {/* 高级参数入口：header 直接子节点、排在「当前配置」下拉之后、靠最右 */}
        <Show when={hasParams()}>
          <Popover>
            <PopoverTrigger
              aria-label="高级参数"
              title="高级参数"
              class={cn(
                buttonVariants({ variant: 'ghost' }),
                'text-muted-foreground',
              )}
            >
              {/* Inline SVG icon from Lucide (https://lucide.dev), ISC License */}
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
                data-slot="icon"
              >
                <line x1="21" x2="14" y1="4" y2="4" />
                <line x1="10" x2="3" y1="4" y2="4" />
                <line x1="21" x2="12" y1="12" y2="12" />
                <line x1="8" x2="3" y1="12" y2="12" />
                <line x1="21" x2="16" y1="20" y2="20" />
                <line x1="12" x2="3" y1="20" y2="20" />
                <line x1="14" x2="14" y1="2" y2="6" />
                <line x1="8" x2="8" y1="10" y2="14" />
                <line x1="16" x2="16" y1="18" y2="22" />
              </svg>
              高级参数（单次生效）
            </PopoverTrigger>
            <PopoverContent side="bottom" align="end" class="w-120">
              <PopoverTitle class="mb-3">高级参数</PopoverTitle>
              <div class="flex flex-col gap-2">
                <ParamFields
                  schema={paramSchema()}
                  value={paramOverrides()}
                  onChange={setParamOverrides}
                  disabled={
                    !currentProviderFile() || settingsLoading() || sending()
                  }
                />
              </div>
            </PopoverContent>
          </Popover>
        </Show>
      </header>

      <MessageList
        messages={messages() ?? []}
        onRetry={(id) => void onRetry(id)}
        retryingId={retryingId()}
        sending={sending()}
      />

      <Show when={sendError() ?? retryError()}>
        {(error) => (
          <p class="mx-4 rounded-lg bg-destructive/10 px-3 py-2 text-sm text-destructive">
            {error()}
          </p>
        )}
      </Show>

      <Composer
        disabled={!currentProviderFile() || settingsLoading()}
        sending={sending()}
        progress={sendProgress()}
        onSend={(input) => void onSend(input)}
      />
    </section>
  );
}
