# 图片 AI 重绘工具 · 开发设计文档（MVP）

**版本**：v0.1（对应 PRD v0.2）
**状态**：草案，待评审
**上游文档**：`docs/prd-v2.md`

本文档在 PRD 基础上给出可直接开发的技术设计：模块划分、数据结构、IPC 契约、请求协议、错误处理、测试与里程碑。PRD 是需求来源；本文与 PRD 冲突时以 PRD 为准，并在 §12 登记差异。

***

## 1. 范围与设计目标

* 覆盖 PRD §3 全部 MVP 功能：多提供商配置管理、对话页、图片处理、对话存储与保留策略。
* 满足 PRD §5 非功能需求：DMG ≤ 25 MB、冷启动 ≤ 2 s、3 MB PNG 压缩 + Base64 ≤ 3 s、空闲内存 ≤ 150 MB。
* 遵守 PRD 的硬约束：
  * 提供商 YAML **顶层仅四字段**：`name`、`api`、`params_schema`、`api_key`；
  * 系统提示词、当前配置存 `settings.yaml`，不进提供商 YAML；
  * 图片压缩与 Base64 编码在 **Rust 侧**完成；
  * Base64 **不持久化**；API Key **不进日志/错误信息**；
  * 单 session，不做多会话并行。

***

## 2. 总体架构

### 2.1 分层与依赖方向

```text
┌──────────────────────────────────────────────────────────┐
│ SolidJS 前端（WebView）                                    │
│   pages/Chat  pages/Settings  components/  stores/        │
└──────────────┬───────────────────────────────────────────┘
               │ Tauri IPC（invoke / emit，仅传 JSON 与文件路径）
┌──────────────▼───────────────────────────────────────────┐
│ Rust 后端（tauri commands，单 crate，模块化）                │
│   config   image   api   conversation   cache   error     │
└──────────────┬───────────────────────────────────────────┘
               │ std::fs / 原子写
┌──────────────▼───────────────────────────────────────────┐
│ 本地文件系统（app_config_dir / app_cache_dir）              │
│   providers/*.yaml  settings.yaml  conversations.json     │
│   cache/images/  cache/results/                           │
└──────────────────────────────────────────────────────────┘
```

依赖方向单向：前端 → IPC → Rust 模块 → 文件系统/网络。Rust 模块之间仅 `config`、`error` 被横向引用；`api` 不直接读文件（由 `pipeline` 编排层喂数据）。

### 2.2 Rust 模块划分

```text
src-tauri/src/
  main.rs            # 入口、插件注册、启动时裁剪任务
  commands.rs        # 全部 #[tauri::command]，薄壳，只做参数转换 + 调 service
  error.rs           # AppError、Result<T>、脱敏 Display
  config/
    mod.rs           # provider 扫描/读/写/校验/导入导出
    schema.rs        # ProviderConfig、AppSettings、params_schema 校验
    slug.rs          # 稳定 slug 生成
    presets.rs       # 内置预置模板解析（dev-design §4.7）
  presets/           # 预置 YAML 资源（仅 name/api/params_schema，编译期内置）
  image/
    mod.rs           # 压缩入口、格式分派
    compress.rs      # oxipng / mozjpeg / webp 无损
    cache.rs         # 内容哈希去重、cache/images 管理
    base64.rs        # 流式 Base64 编码
  api/
    mod.rs           # 请求组装、multipart、响应解析
    types.rs         # 请求/响应结构
  conversation/
    mod.rs           # tauri-plugin-store 读写、消息模型
    trim.rs          # 100 条 / 30 天裁剪
  cache/
    mod.rs           # cache/images、cache/results 清理、孤儿回收、大小统计
  pipeline.rs        # 发送流程编排（§6）
  menu.rs            # 右键菜单（tauri::menu 构建/弹出、动作分发、剪贴板，§11.2）
```

前端不直接读写任何数据文件，一律经 IPC；文件路径只以引用形式在消息中流转。

### 2.3 关键决策记录（ADR 摘要）

| # | 决策 | 理由 |
| - | ---- | ---- |
| D1 | 图片压缩/Base64 在 Rust | PRD 明确；避免 WebView JS 堆膨胀（3 MB→~4 MB Base64） |
| D2 | 请求协议由 `params_schema.image` 决定：`string`/`string[]` → JSON + Base64；`multipart` 或未指定 → `multipart/form-data`；认证统一 Bearer（§7） | PRD §6：不抽象认证头；`params_schema` 描述额外参数，并以 `image` 保留项声明图片传输格式 |
| D3 | 提供商 YAML 写入采用 tempfile + `rename` 原子替换 | PRD §6 并发/外部修改风险 |
| D4 | 文件名 slug 首次生成后冻结 | PRD：避免对话历史 `provider_file` 引用失效 |
| D5 | 消息引用存**内容哈希 + 相对缓存路径**双字段语义（`image_ref` 存相对路径） | 清理/迁移缓存目录时不破坏引用 |
| D6 | 压缩无收益时保留原文件 | PRD §3.3 |
| D7 | 单元测试用 `tempfile` 隔离目录，命令层薄壳便于测 service | 可测性 |

***

## 3. 数据模型

### 3.1 Rust 结构（serde）

```rust
// config/schema.rs
#[derive(Serialize, Deserialize, Clone)]
pub struct ProviderConfig {
    pub name: String,                 // 非空、全局唯一
    pub api: String,                  // 合法 http(s) URL
    #[serde(default)]
    pub params_schema: serde_yaml::Mapping,  // 可为空 mapping
    pub api_key: String,              // 非空，明文，0600
}

// 顶层四字段白名单校验：serde_yaml 解析为 Mapping 后检查 key 集合 == {name, api, params_schema, api_key}

#[derive(Serialize, Deserialize, Clone)]
pub struct AppSettings {
    #[serde(default)]
    pub current_provider_file: Option<String>,
    #[serde(default)]
    pub system_prompt: String,        // 为空时使用 DEFAULT_SYSTEM_PROMPT
}

pub const DEFAULT_SYSTEM_PROMPT: &str = "你是一个图像编辑助手，根据用户的提示词对输入图片进行修改或重绘。";

// conversation/mod.rs
#[derive(Serialize, Deserialize, Clone)]
pub struct Message {
    pub id: String,                   // uuid v4（uuid crate，无 JS 依赖）
    pub role: Role,                   // User | Assistant
    pub text: String,
    pub image_ref: Option<String>,    // cache/images/<hash>.<ext>（相对缓存根；第一张，兼容旧数据）
    pub image_refs: Vec<String>,      // 用户上传的全部图片（多图场景）；旧数据为空时前端回退 image_ref
    pub result_ref: Option<String>,   // cache/results/<id>-1.png 或远程 URL（第一张，兼容旧数据）
    pub result_refs: Vec<String>,     // 全部生成结果（多图场景）；旧数据为空时前端回退 result_ref
    pub provider_name: Option<String>,
    pub provider_file: Option<String>,
    pub params: Option<serde_json::Value>,
    pub created_at: i64,              // Unix 秒
    pub status: Status,               // Pending | Done | Failed
}
```

### 3.2 `params_schema` 校验规则

每个 entry：key 为 string；value 为 mapping 且至少含 `type`（`string` | `number` | `integer` | `boolean`）与可选 `default`。校验失败→该配置标记“无效”（`ProviderEntry::Invalid { file, error }`），隔离展示，不阻塞其他配置。

**普通参数 entry 键白名单**：`type` / `default` / `description` / `options`，未知键拒绝（与保留项 `image` 同等严格）：

* `description`（可选，string）：参数说明，前端作提示展示；
* `options`（可选）：可选值枚举，声明后前端「高级参数」用下拉框展示与切换，且取值（含 `default` 与用户覆盖值）必须命中枚举：

```yaml
params_schema:
  background:
    type: string
    description: "透明通道模式"
    options:
      - value: "auto"
        description: "自动判断是否需要透明背景"
      - value: "transparent"        # 纯标量项等价于 {value: …}（无描述）
      - value: "opaque"
        description: "输出不透明图片"
```

`options` 校验规则：仅 `string`/`number`/`integer`（`boolean` 本身即二值，不接受）；非空列表；每项为标量或 `{value, description?}`（未知键拒绝）；`value` 类型必须与 `type` 匹配且不重复；`description` 必须是 string；`default` 若存在必须命中枚举。非法取值→该配置标记“无效”。

**嵌套键（点号）**：参数键可用点号表达请求体的嵌套对象，如 `layer_decomposition_options.max_images` 在 JSON 请求体中生成 `{"layer_decomposition_options": {"max_images": …}}`。校验规则：每段非空；首段不得是保留项 `image`；同一 schema 内不得既有 `a` 又有 `a.b`（嵌套冲突报错）。

非法取值（其他 type、其他 encoding、未知键、非法 options/嵌套键）→ 该配置标记“无效”。

**保留项 `image`**：`params_schema.image` 不是普通参数，而是图片传输格式声明，参与校验并从“额外参数”集合中排除：

```yaml
params_schema:
  image:
    type: string        # 或 string[]、multipart；省略整项等价于 multipart
  model:
    type: string
    default: "gpt-image-1"
```

| `image.type` 取值 | 传输方式 | 说明 |
| ---------------- | -------- | ---- |
| `string` | JSON + Base64 字符串 | 图片字段为单个 Base64 字符串 |
| `string[]` | JSON + Base64 数组 | 图片字段为 Base64 字符串数组（多图接口），多张输入图逐张编码入数组 |
| `multipart` | multipart 文件字段 | 二进制上传 |
| 省略该项 | multipart 文件字段 | MVP 默认（D2） |

`image` 项可选 `encoding` 键（仅 `string`/`string[]` 有效），声明 Base64 的包装形态：

| `image.encoding` 取值 | `image` 字段值 | 说明 |
| -------------------- | -------------- | ---- |
| `raw`（默认/省略） | `<base64>` | 纯 Base64 字符串 |
| `data-url` | `data:image/<格式>;base64,<base64>` | 格式按文件扩展名取小写（`jpg`→`jpeg`、`tif`→`tiff`），如火山方舟要求该格式 |

非法取值（其他 type、其他 encoding、未知键）→ 该配置标记“无效”。

### 3.3 磁盘布局

```text
app_config_dir()/            # ~/Library/Application Support/<bundle-id>/
  providers/
    openai-images.yaml       # 0600
    my-api.yaml
  settings.yaml              # 0600（含 system_prompt，同样不外泄）
  conversations.json         # tauri-plugin-store 默认位置
app_cache_dir()/             # ~/Library/Caches/<bundle-id>/
  images/<sha256>.<ext>      # 压缩结果，按内容哈希命名
  results/<message-id>-<n>.png  # 生成结果（n 从 1 起；多图/图层拆分逐张落盘）
```

> 缓存放 `app_cache_dir` 便于 macOS 系统级清理；对话放 config dir 保证“清缓存不删对话”。

***

## 4. 配置管理模块（`config`）

### 4.1 扫描与加载

* `list_providers() -> Vec<ProviderEntry>`：启动与“刷新”时扫描 `providers/*.yaml`。
  * 解析成功且校验通过 → `ProviderEntry::Valid(ProviderConfig { file, .. })`；
  * YAML 语法错误 / 四字段白名单失败 / 字段校验失败 → `ProviderEntry::Invalid { file, error }`，`error` 为脱敏后的可读原因。
* `file` 字段为文件名（如 `openai-images.yaml`），是所有引用的稳定键。

### 4.2 slug 生成（`slug.rs`）

```text
输入 name → NFKC 小写 → 非 [a-z0-9] 字符替换为 '-' → 合并连续 '-' → 去首尾 '-'
→ 空结果则用 "provider" → 若 <slug>.yaml 已存在则依次尝试 <slug>-2、<slug>-3 …
```

编辑 `name` 时**不重命名**文件（D4）。

### 4.3 写入路径（新增/编辑/复制/导入共用）

1. 校验：四字段白名单 → `name` 非空 → `name` 全局唯一（排除自身文件）→ `api` 合法 URL（`url::Url`，仅 `http/https`）→ `params_schema` 合法 → `api_key` 非空。
2. 序列化为 YAML（`serde_yaml`，字段顺序固定为 name/api/params_schema/api_key）。
3. 写 `providers/.<slug>.tmp` → `fsync` → `rename` 覆盖目标（D3）。
4. Unix 下 `set_permissions(0o600)`（含 tmp 文件，rename 后权限保留）。
5. 任一步失败返回 `AppError::Config(msg)`，不产生半写文件。

### 4.4 删除与“设为当前”

* 删除：二次确认由前端负责；Rust 删除文件后，若 `settings.current_provider_file == 该文件`：
  * 取剩余第一个 `Valid` 配置写入 `settings.yaml`；
  * 若无剩余，置 `current_provider_file: null`（“未配置”态，前端禁用发送）。
* `set_current(file)`：仅当该文件存在且 `Valid` 时写入 `settings.yaml`。

### 4.5 导入 / 导出

* 导出：由前端用系统保存对话框选定路径，Rust `export_provider(file, dest)` 复制文件内容（不改权限语义），并在 UI 提示“包含明文 API Key”。
* 导入：`import_provider(src_path)` → 解析校验 → `name` 冲突时返回 `AppError::NameConflict { name, existing_file }`，由前端弹窗让用户选择“重命名”（用户填新 name 后重新走新增）或“覆盖”（写入冲突文件）。不静默覆盖。

### 4.6 外部修改

“刷新”即重新扫描（4.1）。不做文件监听（MVP 非目标），避免 FS 事件带来的状态复杂度。

### 4.7 预置模板（`config/presets.rs`）

内置提供商模板，供设置页“从预置新增”快速创建配置（PRD §3.1.6）：

* 定义文件：`src-tauri/presets/<id>.yaml`，顶层仅 `name`、`api`、`params_schema` 三键（**无 `api_key`**），编译期 `include_str!` 内置；文件名（去扩展名）即稳定 `id`。
* `list_presets() -> Vec<ProviderPreset { id, name, api, params_schema }>`：解析内置 YAML；`name`/`api`/`params_schema` 复用 §4.3 校验（不含 `api_key` 与 name 唯一性）。
* 预置不是 `providers/*.yaml`，不参与配置扫描；应用预置 = 前端预填表单 → 走 `save_provider` 新建流程（slug、唯一性、0600 语义不变）。
* 首个预置：**火山方舟图片生成API**（`volcano-ark-image-generation.yaml`），依据火山方舟「图片生成」API 文档（`https://ark.volcengine.com/ark/region:cn-beijing/docs/image-generation-api`）提取 `api` 与 `params_schema`：`model`/`size`/`watermark`/`safety_identifier` 标量参数；`output_format`/`response_format`/`background` 声明 `options` 可选值与描述（§3.2，下拉框展示）；图层拆分 `layer_decomposition`（boolean 开关）与 `layer_decomposition_options.max_images`（integer）/`layer_decomposition_options.text_recognition`（boolean）配置（点号嵌套键，§3.2）；`image` 为 `type: string` + `encoding: data-url`（文档要求 Base64 以 `data:image/<格式>;base64,<数据>` 传入）。
* 不纳入的文档参数：`optimize_prompt_options`/`sequential_image_generation_options` 仍为对象类型且子字段超出本应用需求，不纳入；`stream`（流式响应）与应用“一次性响应”解析语义冲突。图层拆分（`layer_decomposition`）与组图（`sequential_image_generation`）返回多图，已由 §7.2 多图解析 + §11.3 多图展示支持（预置仅纳入图层拆分参数）。

***

## 5. 图片处理模块（`image`）

### 5.1 压缩策略（`compress.rs`）

| 格式 | 工具 | 行为 |
| ---- | ---- | ---- |
| PNG | `oxipng` | 无损重编码（level 2，兼顾速度/收益） |
| JPEG | `mozjpeg`（quality 85 重编码） | 已实现；`default-features = false`（无 SIMD，免 nasm）；仅当体积变小时采用 |
| WebP | `image::codecs::webp::WebPEncoder::new_lossless` | 无损重编码；无收益保留原文件 |
| 其他 | — | 原样使用，仅编码 Base64 |

统一出口 `compress(input: &Path) -> Compressed { path, sha256, bytes_before, bytes_after }`：压缩产物与原文件比较体积，**无收益则缓存原文件字节**（D6）。

> 注：PRD 列出的 `smallpeg` 非 crates.io 常规依赖；已按降级路线落地 `mozjpeg 0.10` 重编码（§12 Q1 已关闭）。

### 5.2 缓存去重（`cache.rs`）

* 计算原图 SHA-256 → `images/<sha256>.<ext>` 存在即命中，直接返回（验收标准 5）。
* 命中/新写入均更新 `last_used_at`（文件 mtime 即可，供孤儿回收参考）。
* 8 MB 限制：**对编码前的压缩结果**检查 `bytes > 8 * 1024 * 1024` → `AppError::ImageTooLarge`，前端提示“降低分辨率或换图”（PRD §6）。

### 5.3 Base64（`base64.rs`）

`base64::engine::general_purpose::STANDARD` 流式编码（`Read` + `EncoderWriter`），不整体读入 JS；产物仅存在于内存请求体中，不落盘（PRD §3.3）。

**触发条件**：仅当当前配置 `params_schema.image.type` 为 `string` 或 `string[]` 时才走 Base64 编码（`string[]` 时逐张编码并组装为数组）；`multipart` 或未指定时跳过编码，直接以二进制文件字段发送压缩文件字节（§7.1）。**编码形态**由 `params_schema.image.encoding` 决定：`raw`（默认）输出纯 Base64；`data-url` 输出 `data:image/<格式>;base64,<数据>`（`image/base64.rs::encode_data_url`）。

***

## 6. 发送流水线（`pipeline.rs`）

`send_message(input) -> SendResult` 一次完成 PRD §3.2.3 的 1–7 步，前端只负责第 8 步刷新：

```text
1.  load settings.yaml → 当前 provider_file；无 → AppError::NoProvider
2.  load providers/<file> → 校验四字段；无效 → AppError::ConfigInvalid
3.  image::compress + cache（命中跳过；多图逐张处理，重复内容去重到同一缓存文件）
4.  体积检查（每张 ≤ 8MB）；按 params_schema.image.type 决定编码：string → base64 字符串，string[] → 逐张 base64 组装数组，multipart/未指定 → 直接用压缩文件字节（单图）
5.  组装请求（§7，BodyStyle 由 params_schema.image.type 决定）：
      - system_prompt（settings，空则 DEFAULT_SYSTEM_PROMPT）
      - prompt = 用户提示词
      - image = Base64 字符串/数组（JSON 路线）或二进制文件字段（multipart 路线）
      - params = params_schema 默认值 ← 被用户覆盖值覆盖（仅接受 schema 内的 key，排除保留项 image，类型校验）
6.  api::call() → 响应图片写 cache/results/<user-msg-id>.png
7.  追加 user(Pending→Done) 与 assistant 消息，带 provider_name/provider_file/params 快照
```

**失败语义**：

* 第 5 步 API 失败 → 仍写入 user 消息（`status: done`，输入不丢）与 assistant 消息 `status: failed, text: <脱敏错误摘要>`；前端对 failed 消息显示“重试”按钮，重试=以该 user 消息的 `image_refs`（旧数据 `image_ref`）`/text/params` 重跑 5–7（复用压缩缓存）。
* 第 1–4 步失败 → 不写消息，仅返回错误（输入仍留在输入框，PRD“不丢用户输入”）。
* 错误信息统一经 `error.rs` 脱敏（§9）。

***

## 7. API 调用协议（`api`）

### 7.1 请求组装（BodyStyle 由 schema 决定，D2）

对 `api` URL 发起 `POST`，认证统一 `Authorization: Bearer <api_key>`；请求体形态由当前配置 `params_schema.image.type` 决定：

| `image.type` | BodyStyle | 图片承载 |
| ------------ | --------- | -------- |
| `string` | `application/json` | 字段 `image` = Base64 字符串 |
| `string[]` | `application/json` | 字段 `image` = `["<base64>", …]`（多图逐张编码，保持输入顺序） |
| `multipart` 或省略 | `multipart/form-data` | 文件字段 `image`，二进制压缩图（单图） |

```http
POST <api> HTTP/1.1
Authorization: Bearer <api_key>
Content-Type: multipart/form-data; boundary=...

--boundary
Content-Disposition: form-data; name="image"; filename="<sha256>.<ext>"
Content-Type: image/png            # 按实际格式

<二进制压缩图>                      # multipart 路线：二进制文件字段
--boundary
Content-Disposition: form-data; name="prompt"

<用户提示词>
--boundary
Content-Disposition: form-data; name="<schema key>"
...
```

JSON + Base64 路线（`image.type` 为 `string`/`string[]`）请求体：

```jsonc
Content-Type: application/json
{
  "prompt": "{system_prompt}\n\n{user_prompt}",
  "image": "<base64>",          // string[] 时为 ["<base64>", …]（多图）；encoding: data-url 时元素为 "data:image/<格式>;base64,<base64>"
  "<schema key>": <value>
}
```

> 说明：两种 BodyStyle 共享同一参数合并与响应解析逻辑（`api/types.rs` 的 `BodyStyle::Multipart | BodyStyle::Json`）；默认（未声明 `image`）走 multipart 二进制，更省带宽。四字段结构不变，传输格式完全由 `params_schema` 内的保留项声明。**多张输入图仅 `image.type: string[]` 支持**（前端仅在该形态开放多选，后端对其他形态收到多图时报错拒绝）。

**system_prompt 注入**：拼入 `prompt` 前缀（`{system_prompt}\n\n{user_prompt}`），因为 images/edits 类接口通常无独立 system 字段。

**params 合并**：`params_schema` 的 `default` 与用户覆盖值按 key 逐个作为额外参数（multipart 表单字段 / JSON 字段）；保留项 `image` 不参与合并；key 为 schema 白名单之外的输入直接丢弃并 warn；声明了 `options` 的参数取值不在枚举内直接报错；点号嵌套键（§3.2）在 JSON 路线展开为嵌套对象，multipart 路线展开为点号字段名文本字段（如 `layer_decomposition_options.max_images=30`）。

### 7.2 响应解析

```jsonc
// 期望形态（OpenAI images/edits 风格）
{ "data": [ { "b64_json": "..." } ] }
// 或 { "data": [ { "url": "https://..." }, { "url": "https://..." } ] }
```

* `data` 数组**全量解析**：每项取 `b64_json` 或 `url`，顺序保持接口返回顺序（图层拆分场景为底图 + 各图层，含 `z_index`/`name`/`description`/`bounding_box` 等元信息，MVP 只取图片本体）；兼容顶层 `b64_json`/`url` 单图形态；
* `b64_json` → 解码写 `cache/results/<id>-<n>.png`（n 从 1 起）；
* `url` → 下载落盘同路径；下载失败时该条引用保留 URL 供前端直显；
* 无任何图片且无 `error.message` → `AppError::ApiUnexpectedResponse`（附 HTTP 状态码与截断的响应前 512 字节，**过 api_key 一律剔除**）。
* 消息侧：`result_refs` 存全部引用，`result_ref` 同步置为第一张（向后兼容），前端全部展示（§11.3）。

### 7.3 HTTP 客户端

`ureq`（阻塞式，体积远小于 reqwest+tokio 全家桶，符合 DMG ≤ 25MB）；超时：连接 10 s、整体 120 s；重试：MVP 不自动重试（由用户手动重试，语义更清晰）。

**响应体上限**：`read_to_vec` 默认 10MB 不够容纳图层拆分/组图的多张 Base64 图，统一用 `with_config().limit(256MB)` 读取（请求体与 `url` 下载同上限）；响应整体读入内存后解析，超大结果建议配置 `response_format=url`（链接下载同样受限但单张可控）。

***

## 8. 对话存储模块（`conversation`）

### 8.1 存储

* `tauri-plugin-store` 的 `conversations.json`，单键 `messages: Message[]`。
* 持久化契约：`conversation::store::MessageStore { load, save }`；运行时实现 `PluginStore`（tauri-plugin-store），测试/工具用 `JsonFileStore`（同格式 JSON 文件，`{"messages":[...]}`，原子写）。
* 写入为 append；每次 `send_message` 成功/失败后写入并立即执行裁剪（8.2）。

### 8.2 裁剪（`trim.rs`）

```text
保留 = messages 按 created_at 倒序
       .filter(created_at >= now - 30d)
       .take(100)
```

* 启动时与每次写入后执行；裁剪语义为“保留最新 100 条 **且** 30 天内”，两者取交集（即先按时间过滤再截 100）——**已评审确认**。
* 裁剪掉的消息其 `image_ref`/`result_ref` 进入孤儿候选；真正删除由“清理图片缓存”一并完成（PRD §3.4），避免隐式删图。

### 8.3 清理与缓存统计（`cache/mod.rs`）

* `get_cache_stats() -> CacheStats`：遍历 `cache/images/`、`cache/results/` 统计文件数与总字节数（递归求和 `metadata.len()`，按目录分别计），返回：

  ```rust
  pub struct CacheStats {
      pub images_count: u64,
      pub images_bytes: u64,
      pub results_count: u64,
      pub results_bytes: u64,
  }
  ```

  设置页展示缓存占用（人类可读格式，如 `12.3 MB`），进入设置页时获取，清理后立即刷新。
* `clear_image_cache()`：删除 `cache/images/`、`cache/results/` 全部文件；将现存消息中指向被删文件的 `image_ref`/`result_ref` 置空并标记 `ref_cleared: true`（附加字段，JSON 前向兼容，展示为“图片已清理”）；需前端确认。
* `clear_conversation()`：`messages = []`；需前端确认；**不触碰**任何 cache 与 yaml。
* 两者都不读不写 `providers/`、`settings.yaml`（在测试中显式断言，验收标准 8）。

***

## 9. 错误处理与脱敏

### 9.1 统一错误类型

```rust
#[derive(thiserror::Error, Debug)]
pub enum AppError {
    #[error("未配置当前提供商，请先在设置页配置")]        NoProvider,
    #[error("配置无效：{0}")]                          ConfigInvalid(String),
    #[error("配置名已存在：{name}")]                    NameConflict { name: String, existing_file: String },
    #[error("图片超过 8MB，请降低分辨率或换图")]          ImageTooLarge,
    #[error("图片处理失败：{0}")]                       Image(String),
    #[error("API 调用失败（HTTP {status}）：{summary}")] Api { status: u16, summary: String },
    #[error("接口返回格式无法解析")]                     ApiUnexpectedResponse(String),
    #[error("存储失败：{0}")]                          Storage(String),
}
```

`Serialize` 后作为 IPC 错误返回；`Display` 文案即前端提示语。

### 9.2 脱敏规则（硬性）

* `api_key` 及 `Authorization` 头**永不**进入 `Display`、日志、IPC payload；
* `summary` 为响应体前 512 字节，写入前用正则替换 `sk-[A-Za-z0-9_-]+` 及配置中实际 `api_key` 值为 `***`；
* 日志（`tauri-plugin-log`，仅 warn 以上，文件在 cache dir）同样经该脱敏管道；
* 该规则以单测覆盖（构造含 key 的错误，断言输出不含 key）。

***

## 10. IPC 契约（`commands.rs`）

| 命令 | 入参 | 返回 | 说明 |
| ---- | ---- | ---- | ---- |
| `list_providers` | — | `Vec<ProviderEntry>` | 扫描+校验 |
| `list_presets` | — | `Vec<ProviderPreset>` | 内置预置模板（§4.7），供“从预置新增” |
| `save_provider` | `{ file?: string, config: ProviderConfig }` | `ProviderInfo` | file 为空=新建（生成 slug）；含唯一性校验 |
| `delete_provider` | `file` | `Option<string>` 新的当前配置 | 触发 §4.4 切换 |
| `duplicate_provider` | `file` | `ProviderInfo` | name 追加“副本”，api_key 复用（前端先确认） |
| `set_current_provider` | `file` | `AppSettings` | |
| `get_settings` / `save_settings` | `AppSettings` | `AppSettings` | `system_prompt` 可空→默认 |
| `export_provider` | `file, dest` | — | |
| `import_provider` | `src, overwrite?: bool, new_name?: string` | `ProviderInfo` | 冲突返回 NameConflict |
| `list_messages` | — | `Message[]` | 启动加载；助手消息含 `result_refs`（全部生成结果，多图场景，§7.2） |
| `send_message` | `{ image_paths, prompt, provider_file, param_overrides }` | `{ user: Message, assistant: Message }` | §6 流水线；`image_paths` 为图片绝对路径数组（多图仅 `image.type: string[]` 配置可用）；**API 失败时消息已落盘**（user=done，assistant=failed 脱敏摘要），命令返回脱敏错误，前端刷新后可重试；**阻塞工作（压缩 + API 调用）在 `spawn_blocking` 线程池执行**，不阻塞主线程（否则 WebView 卡死、鼠标转圈） |
| `retry_message` | `message_id`（failed 的 assistant 消息 id） | `Message` | 以前序 user 消息的 image_refs（旧数据 image_ref）/text/params 重跑；不新增消息，原地更新该 assistant 消息；同 `send_message` 走 `spawn_blocking` |
| `get_cache_stats` | — | `CacheStats` | 图片/结果缓存条数与字节数 |
| `clear_image_cache` | — | `number` 清理文件数 | 顺带刷新缓存统计 |
| `resolve_asset_path` | `reference` | `string` | 相对缓存引用 → 绝对路径（前端 convertFileSrc 加载缩略图）；URL 原样返回 |
| `allow_asset_file` | `path` | — | 把用户在文件对话框中选定的**单个文件**放行给 asset protocol（否则 scope `$APPCACHE/**` 会拦下缩略图）；发送后由 cache 副本接管 |
| `show_context_menu` | `{ request: { kind, reference?, text? } }` | — | kind=image/text/input；`reference` 为图片绝对路径、`text` 为选中文字；构建 tauri::menu 并在光标处弹出（**必须非主线程调用**，见 §11.2 右键菜单） |
| `save_image_file` | `{ path, dest }` | — | 保存图片：复制到用户在保存对话框中选定的 `dest`（用户显式选择的路径，见 §12 Q13） |
| `clear_conversation` | — | — | |

事件（`emit`）：`send_progress`（`compressing`/`requesting`/`saving`），用于消息区 Spinner/计时与输入区状态提示；`context_menu_action`（右键菜单动作回传，见 §11.2 右键菜单）。消息结果用命令返回值，不用事件推。

**约定**：所有 IPC 只传文件路径与 JSON，不传图片字节/Base64（D1）。

***

## 11. 前端设计（SolidJS）

### 11.1 目录

```text
src/
  App.tsx                 # 路由（对话 / 设置 两个视图，无路由库，用信号切换）
  pages/
    Chat.tsx              # 顶部当前配置 + 下拉、高级参数 Popover、消息流、输入区
    Settings.tsx          # 配置列表、编辑表单、应用设置、清理操作
  components/
    MessageList.tsx  MessageItem.tsx  Composer.tsx  ParamFields.tsx
    ProviderList.tsx  ProviderForm.tsx  ConfirmDialog.tsx  PresetPicker.tsx
  stores/
    providers.ts          # createSignal/Resource：配置列表、当前配置
    messages.ts           # 消息列表、发送/重试动作
    settings.ts
  lib/ipc.ts              # invoke 封装 + AppError 文案映射
  styles.css
```

* UI：已接入 `solid-ui`（nova 主题，copy-paste 组件落于 `src/components/ui/`）；对话页使用其 AI 元素（Message / MessageScroller / Bubble / Empty / InputGroup）。（已实现）
* 状态：`createResource` + `createSignal`，不引入状态库；发送中以 `sending` 信号禁用输入区，并在消息区助手侧显示 solid-ui `Spinner` + “模型正在思考中…” + 秒级计时（`lib/timer.ts` 的 `createElapsedSeconds`，发送/重试期间计时、结束后归零）。

### 11.2 关键交互映射

| PRD 要求 | 实现 |
| -------- | ---- |
| 顶部当前配置 + 快速切换 | `settings.current_provider_file` 驱动下拉；切换调 `set_current_provider`，历史消息不动 |
| 高级参数 Popover | 入口按钮位于 Composer「选择图片」按钮旁（ghost 图标按钮，`aria-label=高级参数`）；`ui/popover.tsx`（`@ui-sdk/solid/popover` 包装，`side=top` `align=start`）内渲染 `ParamFields`（string/number/boolean 控件 + 默认值回填；声明 `options` 的参数用 `NativeSelect` 下拉展示与切换，选项描述随选项展示、`description` 以 title 提示展示）；参数值状态在 `pages/Chat.tsx`（`paramOverrides` 信号），发送时随 `send_message` 提交并清空；`params_schema` 无可用字段时不显示入口 |
| 多图上传 | 当前配置 `params_schema.image.type` 为 `string[]` 时 Composer 开放多选/追加图片（`stores/composer.ts` 的 `draftImages` 路径数组），缩略图右上角**常驻**删除图标按钮可单张移除；其他传输形态保持单图（切换配置后草稿自动收敛为最新一张） |
| 失败重试 | `MessageItem` 对 `status=failed` 显示“重试”，调 `retry_message` |
| 发送即上屏 | 点击发送先清空输入并乐观上屏用户消息（`status=pending`，image_refs 为选定图片绝对路径列表，image_ref 取第一张），结束（成功/失败）后以 `refetch` 的落盘消息替换；调用期消息区显示 Spinner + 秒级计时，界面不阻塞（无系统等待鼠标） |
| 右键菜单 | 前端 `contextmenu` 判定目标 → `show_context_menu` 弹 tauri::menu 原生菜单（光标处）；图片=保存/复制/添加到对话，选中文字=复制/剪切，输入框=粘贴（剪贴板空则禁用）；剪贴板与图片解码在 Rust，DOM 侧效果（插入/删除选区、“添加到对话”）经 `context_menu_action` 回 `lib/context-menu.ts` 执行 |
| 接口调用中提示 | `MessageList` 在助手侧（左）渲染 solid-ui `Spinner` + “模型正在思考中…”，右侧附秒级计时“已用时 N 秒”；`sending`（新请求）与 `retryingId`（重试）均计时 |
| 无配置禁用发送 | `providers` 列表为空或当前无效 → Composer 禁用 + “请先在设置页配置” |
| api_key 密码型 | `type="password"` + 保存后不回显（列表只显示 `sk-…末4位` 或“已设置”） |
| 明文 Key 提示 | ProviderForm 底部常驻提示文案（PRD §3.1.5） |
| 复制配置确认 | ConfirmDialog：“复制将复用原 API Key，是否继续？” |
| 从预置新增 | PresetPicker 选择预置 → ProviderForm 预填 name/api/params_schema（含 `image.encoding`），api_key 留空由用户填写 |
| 受控输入契约 | ui-sdk 文本组件（`Input` 等）用 `value` + `onValueChange`（传 `onChange` 会被回写清空，无法输入）；原生 `<input>/<textarea>` 逐键 `onInput` 提交；组合期不提交以兼容中文输入（`src/lib/text-input.ts`）；参数行列表用 `<For keyed={(row) => row.id}>` 原位更新，避免打字时重建 DOM 丢焦点 |
| 清理二次确认 | 两个独立 ConfirmDialog，清空对话提示不可恢复 |
| 缓存统计展示 | 设置页“清理操作”区常驻显示 `图片缓存 x 个 / a MB · 生成结果 y 个 / b MB`；进入设置页调 `get_cache_stats`，清理后刷新 |

### 11.3 消息展示

* 图片缩略图走 `convertFileSrc`（asset protocol）加载本地 `image_ref`/`result_ref`；`ref_cleared` 时显示占位“图片已清理”。
* 用户消息的**多张输入图**（`image_refs`）逐张缩略图横排展示，全部可点开预览；旧数据无 `image_refs` 时回退单张 `image_ref`。
* 助手消息的**多图**（`result_refs`，图层拆分/组图）按接口返回顺序逐张缩略图横排展示，全部可点开预览；旧数据无 `result_refs` 时回退单张 `result_ref`。
* 点击缩略图用系统预览（`shell.open` 或前端 lightbox，MVP 取前者）。

***

## 12. 待决问题与已知偏差

| # | 事项 | 状态/建议 |
| - | ---- | -------- |
| Q1 | `smallpeg` 非常规 crates.io 依赖 | **已关闭**：降级落地 mozjpeg 0.10 重编码（quality 85，default-features=false 免 nasm），见 §5.1 |
| Q2 | 图片传输格式 | **已定**：由 `params_schema.image.type` 决定（`string`/`string[]` → JSON+Base64，`multipart`/省略 → multipart），见 §3.2、§7.1 |
| Q3 | `ref_cleared` 为消息附加字段，超出 PRD 消息模型 | **已实现**：`ref_cleared` + 引用置空；JSON 前向兼容，前端展示“图片已清理” |
| Q4 | 裁剪语义“100 条 ∩ 30 天” | **已确认**按交集解释（§8.2） |
| Q5 | 资产协议需 `tauri.conf.json` 开启 `assetProtocol` 并配置 scope（仅 cache 目录） | **已落地**：`tauri.conf.json`（`$APPCACHE/**`）+ `tauri` crate `protocol-asset` 特性；图标为占位，M6 前用 `tauri icon` 生成正式图标 |
| Q5a | 图标须同时作用于 dev（Dock）与 bundle（`.app`/DMG） | **已落地**：`tauri icon` 产出 `src-tauri/icons/`（含 `icon.icns`）；注意 Tauri 2 `bundle.icon` 默认为空，必须在 `tauri.conf.json` 显式列出图标，否则 bundler 不打包且 `Info.plist` 无 `CFBundleIconFile` |
| Q6 | 依赖登记：`tauri-plugin-dialog`（文件选择/保存对话框，前端选图与导入导出必需） | **已登记并落地**；对应能力 `dialog:default` |
| Q7 | UI 组件：solid-ui 需引入 Tailwind 体系 | **已关闭**：solid-ui（nova）已接入——Solid 2.0 + Tailwind 4（`@tailwindcss/vite`）+ `@ui-sdk/solid` 原语，17 个组件落于 `src/components/ui/` |
| Q8 | 依赖登记：Solid 1.9 → 2.0 升级（`solid-js@2`、`@solidjs/web`、`@solidjs/vite-plugin` 替换 `vite-plugin-solid`）、Tailwind 4、solid-ui 共享包（`@ui-sdk/core`、`@ui-sdk/solid`、`class-variance-authority`、`clsx`、`tailwind-merge`、`tw-animate-css`、`solid-sonner`、`@fontsource-variable/geist`） | **已登记**：Solid 2 移除 `createResource`/`onMount`，以 `src/lib/async.ts` 的 `createAsyncStore`（signal 实现 data/loading/refetch/set）替代；Vite 8 构建默认 oxc 压缩（esbuild minify 已废弃） |
| Q9 | 预置提供商模板 + `params_schema.image.encoding` 扩展（火山方舟预置） | **已登记并落地**：预置见 §4.7；`image.encoding`（`raw` 默认 / `data-url`）见 §3.2，JSON+Base64 路线按需输出 `data:image/<格式>;base64,<数据>`（火山方舟文档要求该形态） |
| Q10 | dev 联调环境变量与真实 API 冒烟（火山方舟） | **已登记并落地**：根目录 `.env` 放 `ARK_API_KEY`（gitignore + 0600，**不提交 git**；参考 `.env.example`）；`scripts/ark-smoke.sh` 加载 `.env` 运行 `#[ignore]` 的 `live_` 冒烟用例（§13.1）。Key 只经环境变量注入，不入代码/日志/错误输出 |
| Q11 | 新增配置弹窗输入框无法输入（缺陷修复） | **已关闭**：根因是 ui-sdk 受控文本组件契约为 `value` + `onValueChange`，传 `onChange` 后状态不更新、组件按微任务把 DOM 回写为旧值；且参数行 `<For>` 按引用 key、行对象每次输入都是新引用导致 DOM 重建丢焦点。已改用 `onValueChange`（含输入法组合期不提交）+ `<For keyed>` 稳定行 id，见 §11.2 受控输入契约 |
| Q12 | 依赖登记：`tauri-plugin-clipboard-manager`（右键菜单的复制/剪切/粘贴、复制图片到剪贴板、粘贴可用性判断） | **已登记并落地**：剪贴板读写走该插件（arboard 封装）；图片由 Rust 解码为 RGBA 后写入剪贴板，**不经过 IPC 传图片字节**（D1）。注意菜单项创建/弹出内部走 `run_on_main_thread_blocking`，`show_context_menu` 必须在非主线程调用 |
| Q13 | 「保存图片」写入用户在保存对话框选定的路径，超出 AGENT.md「文件读写仅 app_config_dir/app_cache_dir」 | **已确认为用户显式选择的例外**（同 `export_provider(file, dest)`）：目标路径来自系统保存对话框而非前端任意指定，实现为纯文件拷贝，不改写缓存 |
| Q14 | 图层拆分（火山方舟 `layer_decomposition`/`layer_decomposition_options`）+ 多图展示 + `params_schema.options` 下拉 | **已登记并落地**：`params_schema` 支持 `options`/`description` 与点号嵌套键（§3.2），`merge_params` 校验枚举并展开嵌套（§7.1）；响应 `data[]` 全量解析（§7.2），消息增 `result_refs`（`result_ref` 兼容旧数据），前端全部展示（§11.3）；预置含图层拆分开关与配置（§4.7）。注意：图层拆分仅支持单张输入图，且任一图层失败整体请求报错（接口约束，应用不额外拦截） |

***

## 13. 测试策略

### 13.1 Rust 单测（`cargo test`）

* `config`：slug 生成/冲突追加；四字段白名单（多/少/未知字段）；name 唯一冲突；非法 URL；导入冲突；原子写失败不残留 tmp；预置模板解析与校验（§4.7）；`image.encoding` 取值校验。
* `image`：各格式压缩“无收益保留原文件”；内容哈希去重命中；8MB 超限错误；Base64 与原字节 round-trip；data-url 编码形态（格式映射）；按 `image.type` 分派正确（string/string[] 走编码，multipart/省略跳过）。
* `conversation/trim`：边界（恰好 100 条、恰好 30 天、交集）。
* `cache`：清理后 yaml 与 settings 完好（验收 8）；`ref_cleared` 置换正确；`get_cache_stats` 计数与字节数准确、清理后归零。
* `error`：脱敏断言（输出不含 api_key）。
* `api`：用 `mockito`/本地 `TcpListener` 桩响应测 `b64_json`/`url`/异常三种解析。
* 联调冒烟（`#[ignore]`，默认跳过）：`api::tests::live_` 用例以真实预置 + 环境变量 `ARK_API_KEY`（`.env`，gitignore + 0600）打通真实链路，手动运行 `scripts/ark-smoke.sh`；Key 只经环境变量读取，不入代码/日志/测试夹具（AGENT.md §3.2、§8）。

### 13.2 集成 / E2E

* Rust 集成测：`pipeline::send_message` 全链路（本地 HTTP 桩）。
* 前端：Vitest + `@solidjs/testing-library` 测表单校验与禁用态。
* E2E（MVP 后期）：`tauri-driver` 跑冒烟脚本“建配置→发消息→重启后仍在→清理互不影响”。

### 13.3 非功能验收脚本

* `scripts/size-check.sh`：打包后 DMG ≤ 25 MB 断言。
* 3 MB PNG 压缩耗时基准（`criterion`，M1 ≤ 3 s）。

***

## 14. 开发里程碑

**实现状态**：M2–M5 已完成，前端已用 solid-ui 重写（对话页 AI 元素 + 设置页 Card/Dialog/AlertDialog 表单）；后端接口（IPC 命令、pipeline、存储、缓存）通过 62 个 `cargo test`，前端通过 tsc + vite build + 启动冒烟；剩余 M6 打磨打包（图标、DMG、体积核验）。

| 里程碑 | 内容 | 出口标准 |
| ------ | ---- | -------- |
| M1 脚手架 | Tauri 2 + SolidJS + 插件（store/log）跑通；目录与 AppError 就位 | 空窗口启动 ≤ 2 s；CI（fmt/clippy/test）绿 |
| M2 配置管理 | §4 全部 + 设置页配置列表/表单/导入导出/刷新 | 验收 1–3、6 |
| M3 图片管线 | §5 压缩/缓存/Base64/8MB 检查 | 基准达标；单测覆盖 §13.1 image |
| M4 对话闭环 | §6–§7 流水线 + 对话页消息流/发送/重试 | 验收 4–5；桩 API 全链路通 |
| M5 存储与清理 | §8 裁剪、清理、`ref_cleared`、缓存统计与设置页展示 | 验收 7–8；缓存大小实时可见 |
| M6 打磨与打包 | 脱敏审计、日志、DMG 打包、体积/内存核验 | 验收 9；DMG ≤ 25 MB |

依赖关系：M2/M3 可并行；M4 依赖 M2+M3；M5 依赖 M4；M6 收尾。

***

## 15. 风险对策落地对照（PRD §6）

| PRD 风险 | 本文落点 |
| -------- | -------- |
| API Key 明文 | 0600（§4.3）+ 脱敏（§9.2）+ UI 警示（§11.2） |
| 并发/外部修改 | 原子写（§4.3）+ 刷新（§4.6）+ 无效条目隔离（§4.1） |
| name 唯一 / 文件名稳定 | §4.2、§4.3 |
| 协议差异 | 固定 multipart 协议（§7.1），schema 仅额外参数 |
| Base64 超限 | 8MB 预检（§5.2） |
| 压缩无收益 | 体积比较回落（§5.1） |
| Solid AI 组件可用性 | 前端降级预案（§11.1） |
