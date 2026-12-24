import { createSignal } from "solid-js";
import { Show, type JSX } from "@solidjs/web";
import { open, save } from "@tauri-apps/plugin-dialog";
import { toast } from "solid-sonner";
import ConfirmDialog from "~/components/ConfirmDialog";
import PresetPicker from "~/components/PresetPicker";
import ProviderForm from "~/components/ProviderForm";
import ProviderList from "~/components/ProviderList";
import { Button } from "~/components/ui/button";
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "~/components/ui/card";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "~/components/ui/dialog";
import { Input } from "~/components/ui/input";
import { Label } from "~/components/ui/label";
import { Textarea } from "~/components/ui/textarea";
import { formatBytes } from "~/lib/format";
import type { ProviderConfig, ProviderPreset } from "~/lib/ipc";
import { commitInput, commitValue } from "~/lib/text-input";
import {
  cacheStats,
  clearImageCache,
  refetchCacheStats,
} from "~/stores/cache";
import { clearConversation } from "~/stores/messages";
import {
  deleteProvider,
  duplicateProvider,
  exportProvider,
  importProvider,
  listPresets,
  providers,
  refetchProviders,
  saveProvider,
} from "~/stores/providers";
import {
  applyCurrentFile,
  DEFAULT_SYSTEM_PROMPT,
  saveSystemPrompt,
  setCurrentProvider,
  settings,
} from "~/stores/settings";

type ConfirmState = {
  title: string;
  message: string;
  confirmLabel?: string;
  danger?: boolean;
  onConfirm: () => void;
};

type FormState = {
  mode: "create" | "edit";
  file?: string | null;
  config?: ProviderConfig | null;
};

type ConflictState = {
  src: string;
  name: string;
  existingFile: string;
  newName: string;
};

const YAML_FILTERS = [{ name: "YAML", extensions: ["yaml", "yml"] }];

export default function Settings(): JSX.Element {
  const [form, setForm] = createSignal<FormState | null>(null);
  const [formError, setFormError] = createSignal<string | null>(null);
  const [formSubmitting, setFormSubmitting] = createSignal(false);
  const [confirm, setConfirm] = createSignal<ConfirmState | null>(null);
  const [conflict, setConflict] = createSignal<ConflictState | null>(null);
  const [presetList, setPresetList] = createSignal<ProviderPreset[] | null>(
    null,
  );
  const [promptDraft, setPromptDraft] = createSignal<string | null>(null);

  const currentFile = () => settings()?.current_provider_file ?? null;
  const promptValue = () => promptDraft() ?? settings()?.system_prompt ?? "";

  // ---------- 配置 CRUD ----------

  const submitForm = async (
    file: string | null,
    config: ProviderConfig,
  ): Promise<void> => {
    setFormSubmitting(true);
    setFormError(null);
    try {
      await saveProvider(file, config);
      setForm(null);
      toast.success(`配置“${config.name}”已保存`);
    } catch (e) {
      setFormError((e as Error).message);
    } finally {
      setFormSubmitting(false);
    }
  };

  const onDelete = (file: string, name: string): void => {
    setConfirm({
      title: "删除配置",
      message: `确定删除“${name}”（${file}）吗？删除后不可恢复。历史对话文本不受影响。`,
      confirmLabel: "删除",
      danger: true,
      onConfirm: async () => {
        setConfirm(null);
        try {
          const next = await deleteProvider(file);
          applyCurrentFile(next);
          toast.success(`配置“${name}”已删除`);
        } catch (e) {
          toast.error((e as Error).message);
        }
      },
    });
  };

  const onDuplicate = (file: string): void => {
    setConfirm({
      title: "复制配置",
      message: "复制将复用原 API Key，是否继续？",
      confirmLabel: "复制",
      onConfirm: async () => {
        setConfirm(null);
        try {
          const info = await duplicateProvider(file);
          toast.success(`已复制为“${info.config.name}”`);
        } catch (e) {
          toast.error((e as Error).message);
        }
      },
    });
  };

  const onExport = (file: string): void => {
    setConfirm({
      title: "导出配置",
      message: "导出的 YAML 包含明文 API Key，请勿共享该文件。",
      confirmLabel: "选择保存位置",
      onConfirm: async () => {
        setConfirm(null);
        const dest = await save({
          defaultPath: file,
          filters: YAML_FILTERS,
        });
        if (!dest) return;
        try {
          await exportProvider(file, dest);
          toast.success("配置已导出");
        } catch (e) {
          toast.error((e as Error).message);
        }
      },
    });
  };

  // ---------- 导入与冲突处理 ----------

  const onImport = async (): Promise<void> => {
    const src = await open({ multiple: false, filters: YAML_FILTERS });
    if (typeof src !== "string") return;
    await runImport(src);
  };

  const runImport = async (
    src: string,
    options?: { overwrite?: boolean; newName?: string },
  ): Promise<void> => {
    try {
      const info = await importProvider(src, options);
      setConflict(null);
      toast.success(`已导入“${info.config.name}”`);
    } catch (e) {
      const message = (e as Error).message;
      if (!options && message.includes("配置名已存在")) {
        const match = /配置名已存在：(.+?)（见 (.+?)）/.exec(message);
        setConflict({
          src,
          name: match?.[1] ?? "未知",
          existingFile: match?.[2] ?? "未知",
          newName: "",
        });
      } else {
        setConflict(null);
        toast.error(message);
      }
    }
  };

  // ---------- 从预置新增（dev-design §4.7） ----------

  const onPreset = async (): Promise<void> => {
    try {
      setPresetList(await listPresets());
    } catch (e) {
      toast.error((e as Error).message);
    }
  };

  // ---------- 清理操作 ----------

  const onClearCache = (): void => {
    setConfirm({
      title: "清理图片缓存",
      message:
        "将删除全部图片缓存与生成结果，对话中对应图片将标记为“图片已清理”。提供商配置与设置不受影响。",
      confirmLabel: "清理",
      danger: true,
      onConfirm: async () => {
        setConfirm(null);
        try {
          const removed = await clearImageCache();
          toast.success(`已清理 ${removed} 个缓存文件`);
        } catch (e) {
          toast.error((e as Error).message);
        }
      },
    });
  };

  const onClearConversation = (): void => {
    setConfirm({
      title: "清空对话",
      message:
        "清空后全部对话记录不可恢复，确定继续吗？提供商配置与设置不受影响。",
      confirmLabel: "清空",
      danger: true,
      onConfirm: async () => {
        setConfirm(null);
        try {
          await clearConversation();
          toast.success("对话已清空");
        } catch (e) {
          toast.error((e as Error).message);
        }
      },
    });
  };

  return (
    <section class="flex-1 overflow-y-auto">
      <div class="mx-auto flex w-full max-w-3xl flex-col gap-4 p-6">
        <Card>
          <CardHeader>
            <CardTitle>提供商配置</CardTitle>
            <CardDescription>
              每个配置是独立 YAML 文件，顶层固定四个字段。
            </CardDescription>
            <CardAction>
              <div class="flex items-center gap-2">
                <Button
                  size="sm"
                  onClick={() => {
                    setFormError(null);
                    setForm({ mode: "create", config: null });
                  }}
                >
                  新增配置
                </Button>
                <Button
                  variant="outline"
                  size="sm"
                  onClick={() => void onPreset()}
                >
                  从预置新增
                </Button>
                <Button variant="outline" size="sm" onClick={() => void onImport()}>
                  导入配置
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => {
                    refetchProviders();
                    refetchCacheStats();
                    toast.success("已刷新");
                  }}
                >
                  刷新
                </Button>
              </div>
            </CardAction>
          </CardHeader>
          <CardContent>
            <ProviderList
              entries={providers() ?? []}
              currentFile={currentFile()}
              onSetCurrent={(file) => {
                void setCurrentProvider(file)
                  .then(() => toast.success("已切换当前配置"))
                  .catch((e: Error) => toast.error(e.message));
              }}
              onEdit={(entry) => {
                setFormError(null);
                setForm({
                  mode: "edit",
                  file: entry.file,
                  config: entry.config,
                });
              }}
              onDuplicate={onDuplicate}
              onDelete={onDelete}
              onExport={onExport}
            />
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardTitle>应用设置</CardTitle>
            <CardDescription>
              系统提示词全局生效，注入每次请求的 prompt 前缀。
            </CardDescription>
          </CardHeader>
          <CardContent class="flex flex-col gap-3">
            <Textarea
              rows={4}
              value={promptValue()}
              placeholder={DEFAULT_SYSTEM_PROMPT}
              aria-label="系统提示词"
              {...commitInput(setPromptDraft)}
            />
            <div class="flex items-center gap-2">
              <Button
                size="sm"
                onClick={() => {
                  void saveSystemPrompt(promptValue())
                    .then(() => {
                      setPromptDraft(null);
                      toast.success("系统提示词已保存");
                    })
                    .catch((e: Error) => toast.error(e.message));
                }}
              >
                保存
              </Button>
              <Button
                variant="outline"
                size="sm"
                onClick={() => setPromptDraft(DEFAULT_SYSTEM_PROMPT)}
              >
                恢复默认
              </Button>
              <Show when={!settings()?.system_prompt}>
                <span class="text-xs text-muted-foreground">
                  当前使用默认系统提示词
                </span>
              </Show>
            </div>
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardTitle>清理操作</CardTitle>
            <CardDescription>
              两项操作互不影响，且都不会删除 providers/*.yaml 与 settings.yaml。
            </CardDescription>
            <CardAction>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => refetchCacheStats()}
              >
                刷新统计
              </Button>
            </CardAction>
          </CardHeader>
          <CardContent class="flex flex-col gap-3">
            <p class="text-sm">
              <Show
                when={cacheStats()}
                fallback={<span class="text-muted-foreground">统计中…</span>}
              >
                {(stats) => (
                  <>
                    图片缓存 {stats().images_count} 个 /{" "}
                    {formatBytes(stats().images_bytes)} · 生成结果{" "}
                    {stats().results_count} 个 /{" "}
                    {formatBytes(stats().results_bytes)}
                  </>
                )}
              </Show>
            </p>
            <div class="flex items-center gap-2">
              <Button variant="destructive" size="sm" onClick={onClearCache}>
                清理图片缓存
              </Button>
              <Button
                variant="destructive"
                size="sm"
                onClick={onClearConversation}
              >
                清空对话
              </Button>
            </div>
          </CardContent>
        </Card>
      </div>

      <Show when={form()}>
        {(state) => (
          <ProviderForm
            mode={state().mode}
            file={state().file ?? null}
            initial={state().config ?? null}
            submitting={formSubmitting()}
            error={formError()}
            onSubmit={(file, config) => void submitForm(file, config)}
            onCancel={() => setForm(null)}
          />
        )}
      </Show>

      <Show when={presetList()}>
        {(presets) => (
          <PresetPicker
            presets={presets()}
            onUse={(preset) => {
              setPresetList(null);
              setFormError(null);
              // 预填预置内容，api_key 由用户填写（dev-design §4.7）
              setForm({
                mode: "create",
                config: {
                  name: preset.name,
                  api: preset.api,
                  params_schema: preset.params_schema,
                  api_key: "",
                },
              });
            }}
            onCancel={() => setPresetList(null)}
          />
        )}
      </Show>

      <ConfirmDialog
        open={confirm() != null}
        title={confirm()?.title ?? ""}
        message={confirm()?.message ?? ""}
        confirmLabel={confirm()?.confirmLabel}
        danger={confirm()?.danger}
        onConfirm={() => confirm()?.onConfirm()}
        onCancel={() => setConfirm(null)}
      />

      <Show when={conflict()}>
        {(state) => (
          <Dialog
            open
            onOpenChange={(next) => {
              if (!next) setConflict(null);
            }}
          >
            <DialogContent>
              <DialogHeader>
                <DialogTitle>导入冲突</DialogTitle>
              </DialogHeader>
              <div class="flex flex-col gap-3">
                <p class="text-sm">
                  配置名“{state().name}”已存在（{state().existingFile}
                  ）。可以重命名后导入、覆盖原文件，或取消。
                </p>
                <div class="flex flex-col gap-1.5">
                  <Label for="conflict-new-name">新名称（重命名导入）</Label>
                  <Input
                    id="conflict-new-name"
                    value={state().newName}
                    placeholder="输入新的 name"
                    onValueChange={commitValue((value) =>
                      setConflict({ ...state(), newName: value }),
                    )}
                  />
                </div>
              </div>
              <DialogFooter>
                <Button variant="ghost" onClick={() => setConflict(null)}>
                  取消
                </Button>
                <Button
                  variant="destructive"
                  onClick={() => void runImport(state().src, { overwrite: true })}
                >
                  覆盖
                </Button>
                <Button
                  disabled={!state().newName.trim()}
                  onClick={() =>
                    void runImport(state().src, {
                      newName: state().newName.trim(),
                    })
                  }
                >
                  重命名导入
                </Button>
              </DialogFooter>
            </DialogContent>
          </Dialog>
        )}
      </Show>
    </section>
  );
}
