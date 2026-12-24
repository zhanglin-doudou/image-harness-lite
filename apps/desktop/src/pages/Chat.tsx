import { createSignal } from "solid-js";
import { For, Show, type JSX } from "@solidjs/web";
import Composer from "~/components/Composer";
import MessageList from "~/components/MessageList";
import { Button } from "~/components/ui/button";
import {
  NativeSelect,
  NativeSelectOption,
} from "~/components/ui/native-select";
import type { ProviderEntry } from "~/lib/ipc";
import {
  messages,
  retryMessage,
  retryingId,
  sendError,
  sendMessage,
  sending,
  sendProgress,
} from "~/stores/messages";
import { providers } from "~/stores/providers";
import {
  currentProviderFile,
  settingsLoading,
  setCurrentProvider,
} from "~/stores/settings";

export default function Chat(props: { onOpenSettings: () => void }): JSX.Element {
  const [retryError, setRetryError] = createSignal<string | null>(null);

  const validProviders = () =>
    (providers() ?? []).filter(
      (entry): entry is Extract<ProviderEntry, { status: "valid" }> =>
        entry.status === "valid",
    );

  const currentConfig = () =>
    validProviders().find((entry) => entry.file === currentProviderFile())
      ?.config;

  const onSend = async (input: {
    imagePath: string;
    prompt: string;
    paramOverrides: Record<string, unknown>;
  }): Promise<void> => {
    const file = currentProviderFile();
    if (!file) return;
    await sendMessage({
      ...input,
      providerFile: file,
      providerName: currentConfig()?.name,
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
        <span class="text-sm text-muted-foreground">当前配置</span>
        <Show
          when={validProviders().length > 0}
          fallback={
            <span class="flex items-center gap-2 text-sm text-muted-foreground">
              未配置 — 请先在设置页配置提供商
              <Button variant="outline" size="xs" onClick={props.onOpenSettings}>
                去设置
              </Button>
            </span>
          }
        >
          <NativeSelect
            class="w-56"
            value={currentProviderFile() ?? ""}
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
        paramsSchema={currentConfig()?.params_schema}
        onSend={(input) => void onSend(input)}
      />
    </section>
  );
}
