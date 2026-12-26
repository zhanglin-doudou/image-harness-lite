import { For, Show, type JSX } from "@solidjs/web";
import { Checkbox } from "~/components/ui/checkbox";
import { Input } from "~/components/ui/input";
import { Label } from "~/components/ui/label";
import {
  NativeSelect,
  NativeSelectOption,
} from "~/components/ui/native-select";
import { normalizeOptions, type ParamSchemaEntry } from "~/lib/ipc";
import { commitValue } from "~/lib/text-input";

interface Props {
  schema: Record<string, ParamSchemaEntry>;
  value: Record<string, unknown>;
  onChange: (next: Record<string, unknown>) => void;
  disabled?: boolean;
}

const SUPPORTED_TYPES = ["string", "number", "integer", "boolean"];

/**
 * 高级参数区（dev-design §3.2.1）：按当前配置的 params_schema 渲染；
 * 保留项 `image` 不参与（决定传输格式，见 §7.1）。
 * 声明了 `options` 的参数用下拉框展示与切换（选项描述随选项展示）。
 */
export default function ParamFields(props: Props): JSX.Element {
  const entries = () =>
    Object.entries(props.schema).filter(
      ([key, entry]) => key !== "image" && SUPPORTED_TYPES.includes(entry.type),
    );

  const setValue = (key: string, type: string, raw: string | boolean): void => {
    const next = { ...props.value };
    if (typeof raw === "boolean") {
      next[key] = raw;
    } else if (raw === "") {
      delete next[key];
    } else if (type === "number" || type === "integer") {
      const parsed = Number(raw);
      if (!Number.isNaN(parsed)) {
        next[key] = type === "integer" ? Math.trunc(parsed) : parsed;
      }
    } else {
      next[key] = raw;
    }
    props.onChange(next);
  };

  return (
    <For
      each={entries()}
      fallback={
        <p class="text-xs text-muted-foreground">
          当前配置没有可覆盖的额外参数。
        </p>
      }
    >
      {([key, entry]) => (
        <div class="flex items-center gap-3">
          <Label
            class="w-48 shrink-0 truncate text-xs text-muted-foreground"
            title={entry.description}
          >
            {key}
          </Label>
          <Show
            when={normalizeOptions(entry).length > 0}
            fallback={
              <Show
                when={entry.type === "boolean"}
                fallback={
                  <Input
                    type={
                      entry.type === "number" || entry.type === "integer"
                        ? "number"
                        : "text"
                    }
                    disabled={props.disabled}
                    placeholder={
                      entry.default != null
                        ? `默认：${String(entry.default)}`
                        : "无默认值"
                    }
                    value={
                      props.value[key] != null ? String(props.value[key]) : ""
                    }
                    onValueChange={commitValue((value) =>
                      setValue(key, entry.type, value),
                    )}
                  />
                }
              >
                <Checkbox
                  disabled={props.disabled}
                  checked={props.value[key] === true}
                  onCheckedChange={(next) =>
                    setValue(key, entry.type, next === true)
                  }
                />
              </Show>
            }
          >
            {/* options 下拉框：选“默认”即清除覆盖值（dev-design §3.2） */}
            <NativeSelect
              class="flex-1"
              disabled={props.disabled}
              value={props.value[key] != null ? String(props.value[key]) : ""}
              onChange={(event) =>
                setValue(key, entry.type, event.currentTarget.value)
              }
            >
              <NativeSelectOption value="">
                {entry.default != null
                  ? `默认：${String(entry.default)}`
                  : "默认（不覆盖）"}
              </NativeSelectOption>
              <For each={normalizeOptions(entry)}>
                {(option) => (
                  <NativeSelectOption
                    value={String(option.value)}
                    title={option.description}
                  >
                    {option.description
                      ? `${String(option.value)}（${option.description}）`
                      : String(option.value)}
                  </NativeSelectOption>
                )}
              </For>
            </NativeSelect>
          </Show>
        </div>
      )}
    </For>
  );
}
