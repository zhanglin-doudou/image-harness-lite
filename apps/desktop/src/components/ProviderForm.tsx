import { createSignal } from "solid-js";
import { For, Show, type JSX } from "@solidjs/web";
import { Button } from "~/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "~/components/ui/dialog";
import { Input } from "~/components/ui/input";
import { Label } from "~/components/ui/label";
import {
  NativeSelect,
  NativeSelectOption,
} from "~/components/ui/native-select";
import type { ParamSchemaEntry, ProviderConfig } from "~/lib/ipc";
import { normalizeOptions } from "~/lib/ipc";
import { commitValue } from "~/lib/text-input";

interface Props {
  mode: "create" | "edit";
  file?: string | null;
  initial?: ProviderConfig | null;
  submitting?: boolean;
  error?: string | null;
  onSubmit: (file: string | null, config: ProviderConfig) => void;
  onCancel: () => void;
}

interface OptionRow {
  id: number;
  value: string;
  description: string;
}

interface ParamRow {
  /** 行的稳定标识：供 `<For keyed>` 原位更新行，避免打字时重建 DOM 丢焦点 */
  id: number;
  key: string;
  type: string;
  default: string;
  description: string;
  /** 下拉选项（params_schema.options，dev-design §3.2） */
  options: OptionRow[];
}

const PARAM_TYPES = ["string", "number", "integer", "boolean"];
const IMAGE_TYPES = [
  { value: "", label: "未指定（multipart 二进制）" },
  { value: "multipart", label: "multipart（二进制文件字段）" },
  { value: "string", label: "string（JSON + Base64 字符串）" },
  { value: "string[]", label: "string[]（JSON + Base64 数组）" },
];
const ENCODING_TYPES = [
  { value: "raw", label: "raw（纯 Base64 字符串）" },
  { value: "data-url", label: "data-url（data:image/…;base64,…）" },
];

let nextRowId = 0;
let nextOptionId = 0;

function createRow(init: Partial<ParamRow> = {}): ParamRow {
  nextRowId += 1;
  return {
    id: nextRowId,
    key: "",
    type: "string",
    default: "",
    description: "",
    options: [],
    ...init,
  };
}

function createOptionRow(init: Partial<OptionRow> = {}): OptionRow {
  nextOptionId += 1;
  return { id: nextOptionId, value: "", description: "", ...init };
}

/** 参数取值按声明类型解析（default / options 共用） */
function parseValue(type: string, raw: string): string | number | boolean {
  if (type === "number" || type === "integer") {
    const parsed = Number(raw);
    return type === "integer" ? Math.trunc(parsed) : parsed;
  }
  if (type === "boolean") {
    return raw === "true";
  }
  return raw;
}

function initRows(schema?: Record<string, ParamSchemaEntry>): ParamRow[] {
  if (!schema) return [];
  return Object.entries(schema)
    .filter(([key]) => key !== "image")
    .map(([key, entry]) =>
      createRow({
        key,
        type: PARAM_TYPES.includes(entry.type) ? entry.type : "string",
        default: entry.default != null ? String(entry.default) : "",
        description: entry.description ?? "",
        options: normalizeOptions(entry).map((option) =>
          createOptionRow({
            value: String(option.value),
            description: option.description ?? "",
          }),
        ),
      }),
    );
}

function initImageType(schema?: Record<string, ParamSchemaEntry>): string {
  return schema?.image?.type ?? "";
}

function initImageEncoding(schema?: Record<string, ParamSchemaEntry>): string {
  return schema?.image?.encoding ?? "raw";
}

/** 四字段配置表单（dev-design §3.1.3）：params_schema 用结构化行编辑 */
export default function ProviderForm(props: Props): JSX.Element {
  const [name, setName] = createSignal(props.initial?.name ?? "");
  const [api, setApi] = createSignal(props.initial?.api ?? "");
  const [apiKey, setApiKey] = createSignal(props.initial?.api_key ?? "");
  const [rows, setRows] = createSignal<ParamRow[]>(
    initRows(props.initial?.params_schema),
  );
  const [imageType, setImageType] = createSignal(
    initImageType(props.initial?.params_schema),
  );
  const [imageEncoding, setImageEncoding] = createSignal(
    initImageEncoding(props.initial?.params_schema),
  );
  const [localError, setLocalError] = createSignal<string | null>(null);

  const updateRow = (index: number, patch: Partial<ParamRow>): void => {
    setRows(rows().map((row, i) => (i === index ? { ...row, ...patch } : row)));
  };

  const updateOption = (
    index: number,
    optionIndex: number,
    patch: Partial<OptionRow>,
  ): void => {
    setRows(
      rows().map((row, i) =>
        i === index
          ? {
              ...row,
              options: row.options.map((option, j) =>
                j === optionIndex ? { ...option, ...patch } : option,
              ),
            }
          : row,
      ),
    );
  };

  const buildParamsSchema = (): Record<string, ParamSchemaEntry> => {
    const schema: Record<string, ParamSchemaEntry> = {};
    for (const row of rows()) {
      const key = row.key.trim();
      if (!key) continue;
      const entry: ParamSchemaEntry = { type: row.type };
      const raw = row.default.trim();
      if (raw !== "") {
        entry.default = parseValue(row.type, raw);
      }
      const description = row.description.trim();
      if (description !== "") {
        entry.description = description;
      }
      const options = row.options
        .map((option) => ({
          value: option.value.trim(),
          description: option.description.trim(),
        }))
        .filter((option) => option.value !== "");
      if (options.length > 0) {
        // 无描述的选项序列化为纯标量（dev-design §3.2）
        entry.options = options.map((option) =>
          option.description
            ? {
                value: parseValue(row.type, option.value),
                description: option.description,
              }
            : parseValue(row.type, option.value),
        );
      }
      schema[key] = entry;
    }
    const style = imageType();
    if (style === "string" || style === "string[]") {
      // encoding 仅对 JSON + Base64 有意义（dev-design §3.2）
      schema.image = { type: style, encoding: imageEncoding() };
    } else if (style) {
      schema.image = { type: style };
    }
    return schema;
  };

  const validate = (): string | null => {
    if (!name().trim()) return "name 不能为空";
    if (!/^https?:\/\/.+/.test(api().trim()))
      return "api 必须是合法的 http(s) URL";
    if (!apiKey().trim()) return "api_key 不能为空";
    const keys = rows()
      .map((row) => row.key.trim())
      .filter(Boolean);
    if (new Set(keys).size !== keys.length) return "参数名不能重复";
    for (const row of rows()) {
      const label = row.key.trim() || "（未命名）";
      const values = row.options
        .map((option) => option.value.trim())
        .filter(Boolean);
      if (row.type === "boolean" && values.length > 0) {
        return `参数 ${label} 是开关类型，不需要下拉选项`;
      }
      if (new Set(values).size !== values.length) {
        return `参数 ${label} 的选项值不能重复`;
      }
      if (
        (row.type === "number" || row.type === "integer") &&
        values.some((value) => Number.isNaN(Number(value)))
      ) {
        return `参数 ${label} 的选项值必须是数字`;
      }
    }
    return null;
  };

  const submit = (): void => {
    const error = validate();
    if (error) {
      setLocalError(error);
      return;
    }
    setLocalError(null);
    props.onSubmit(props.file ?? null, {
      name: name().trim(),
      api: api().trim(),
      params_schema: buildParamsSchema(),
      api_key: apiKey().trim(),
    });
  };

  return (
    <Dialog
      open
      onOpenChange={(next) => {
        if (!next) props.onCancel();
      }}
    >
      <DialogContent class="max-h-[85vh] overflow-y-auto sm:max-w-xl lg:max-w-3xl">
        <DialogHeader>
          <DialogTitle>
            {props.mode === "create" ? "新增配置" : `编辑配置（${props.file}）`}
          </DialogTitle>
          <DialogDescription>
            保存为独立 YAML 文件，顶层固定 name / api / params_schema / api_key 四个字段。
          </DialogDescription>
        </DialogHeader>

        <div class="flex flex-col gap-4">
          <div class="flex flex-col gap-1.5">
            <Label for="provider-name">name（展示名，全局唯一）</Label>
            <Input
              id="provider-name"
              value={name()}
              placeholder="如：OpenAI Images"
              onValueChange={commitValue(setName)}
            />
          </div>

          <div class="flex flex-col gap-1.5">
            <Label for="provider-api">api（图像生成/编辑接口完整 URL）</Label>
            <Input
              id="provider-api"
              value={api()}
              placeholder="https://api.example.com/v1/images/edits"
              onValueChange={commitValue(setApi)}
            />
          </div>

          <div class="flex flex-col gap-1.5">
            <Label for="provider-key">api_key</Label>
            <Input
              id="provider-key"
              type="password"
              value={apiKey()}
              placeholder="sk-..."
              onValueChange={commitValue(setApiKey)}
            />
            <p class="text-xs text-muted-foreground">
              API Key 将保存在本地 YAML 文件中（权限 0600），请勿共享该文件。
            </p>
          </div>

          <div class="flex flex-col gap-2">
            <Label>params_schema（该 API 接受的额外参数）</Label>
            <div class="flex items-center gap-3">
              <span class="w-32 shrink-0 text-xs text-muted-foreground">
                image（图片传输格式）
              </span>
              <NativeSelect
                class="flex-1"
                value={imageType()}
                onChange={(e) => setImageType(e.currentTarget.value)}
              >
                <For each={IMAGE_TYPES}>
                  {(option) => (
                    <NativeSelectOption value={option.value}>
                      {option.label}
                    </NativeSelectOption>
                  )}
                </For>
              </NativeSelect>
            </div>

            <Show when={imageType() === "string" || imageType() === "string[]"}>
              <div class="flex items-center gap-3">
                <span class="w-32 shrink-0 text-xs text-muted-foreground">
                  Base64 编码形态
                </span>
                <NativeSelect
                  class="flex-1"
                  value={imageEncoding()}
                  onChange={(e) => setImageEncoding(e.currentTarget.value)}
                >
                  <For each={ENCODING_TYPES}>
                    {(option) => (
                      <NativeSelectOption value={option.value}>
                        {option.label}
                      </NativeSelectOption>
                    )}
                  </For>
                </NativeSelect>
              </div>
            </Show>

            <For each={rows()} keyed={(row) => row.id}>
              {(row, index) => (
                <div class="flex flex-col gap-1.5 rounded-lg border border-border/60 p-2">
                  <div class="flex items-center gap-2">
                    <Input
                      placeholder="参数名"
                      value={row().key}
                      onValueChange={commitValue((value) =>
                        updateRow(index(), { key: value }),
                      )}
                    />
                    <NativeSelect
                      value={row().type}
                      class="min-w-24"
                      onChange={(e) =>
                        updateRow(index(), { type: e.currentTarget.value })
                      }
                    >
                      <For each={PARAM_TYPES}>
                        {(type) => (
                          <NativeSelectOption value={type}>
                            {type}
                          </NativeSelectOption>
                        )}
                      </For>
                    </NativeSelect>
                    <Input
                      placeholder="默认值（可空）"
                      value={row().default}
                      onValueChange={commitValue((value) =>
                        updateRow(index(), { default: value }),
                      )}
                    />
                    <Button
                      variant="ghost"
                      size="sm"
                      class="shrink-0"
                      onClick={() =>
                        setRows(rows().filter((_, i) => i !== index()))
                      }
                    >
                      删除
                    </Button>
                  </div>
                  <div class="flex flex-col gap-1.5">
                    <div class="flex items-center gap-2">
                      <Input
                        placeholder="参数描述（可空，界面提示）"
                        value={row().description}
                        onValueChange={commitValue((value) =>
                          updateRow(index(), { description: value }),
                        )}
                      />
                      <Button
                        variant="ghost"
                        size="sm"
                        class="shrink-0"
                        title="添加下拉选项：声明后对话页用下拉框展示与切换"
                        onClick={() =>
                          updateRow(index(), {
                            options: [...row().options, createOptionRow()],
                          })
                        }
                      >
                        + 选项
                      </Button>
                    </div>
                    <For each={row().options} keyed={(option) => option.id}>
                      {(option, optionIndex) => (
                        <div class="flex items-center gap-2 pl-2">
                          <Input
                            class="h-7 text-xs"
                            placeholder="选项值"
                            value={option().value}
                            onValueChange={commitValue((value) =>
                              updateOption(index(), optionIndex(), {
                                value,
                              }),
                            )}
                          />
                          <Input
                            class="h-7 text-xs"
                            placeholder="选项描述（可空，下拉框中展示）"
                            value={option().description}
                            onValueChange={commitValue((value) =>
                              updateOption(index(), optionIndex(), {
                                description: value,
                              }),
                            )}
                          />
                          <Button
                            variant="ghost"
                            size="sm"
                            class="shrink-0"
                            onClick={() =>
                              updateRow(index(), {
                                options: row().options.filter(
                                  (_, i) => i !== optionIndex(),
                                ),
                              })
                            }
                          >
                            删除
                          </Button>
                        </div>
                      )}
                    </For>
                  </div>
                </div>
              )}
            </For>
            <Button
              variant="outline"
              size="sm"
              class="w-fit"
              onClick={() => setRows([...rows(), createRow()])}
            >
              + 添加参数
            </Button>
          </div>

          <Show when={localError() ?? props.error}>
            {(error) => <p class="text-sm text-destructive">{error()}</p>}
          </Show>
        </div>

        <DialogFooter>
          <Button variant="outline" onClick={() => props.onCancel()}>
            取消
          </Button>
          <Button disabled={props.submitting} onClick={submit}>
            {props.submitting ? "保存中…" : "保存"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
