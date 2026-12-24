# AGENT.md — 项目协作约束

> 适用范围：`image-harness-lite` 仓库内所有 AI 代理与协作者。动手改代码前必须先读完本文，并按需查阅 `docs/prd-v2.md` 与 `docs/dev-design-v2.md`。

## 1. 项目定位

轻量 macOS 桌面应用：**上传图片 + 提示词 → 调用图像生成/编辑 API → 二次修改/重绘**。核心诉求是安装包轻量、本地数据可控、多提供商配置可切换。

文档索引（需求/设计变更必须先改文档再动代码）：

| 文档 | 作用 |
| ---- | ---- |
| `docs/prd-v2.md` | 产品需求（需求来源，冲突以它为准） |
| `docs/dev-design-v2.md` | 开发设计（架构、模块、数据模型、IPC、协议、里程碑） |

## 2. 技术栈（锁定，不得擅自更换）

| 层 | 选型 | 禁止 |
| -- | ---- | ---- |
| 应用框架 | Tauri 2（系统 WebView） | Electron / 任何打包 Chromium 的方案 |
| 后端 | Rust（edition 2021） | 在 WebView 侧做重计算 |
| 前端 | SolidJS 2（`@solidjs/web`）+ Vite + TypeScript（strict） | React / Vue / 重型状态库 |
| UI | solid-ui 体系（nova 主题 + Tailwind 4 + `@ui-sdk/solid` 原语，组件 copy-paste 落 `src/components/ui/`） | 为 UI 问题换框架；擅自增删 UI 体系依赖 |
| 对话存储 | tauri-plugin-store（`conversations.json`） | 自建 DB / SQLite |
| 提供商配置 | `providers/*.yaml`（顶层四字段） | 数据库、JSON 配置 |
| 应用设置 | `settings.yaml` | 把系统提示词塞进提供商 YAML |
| HTTP | `ureq`（阻塞式） | tokio / reqwest 全家桶 |

**依赖新增规则**：MVP 内不得引入 dev-design 未登记的运行时依赖；确需新增先在 `docs/dev-design-v2.md` §12 登记理由。

## 3. 硬性约束（违反即返工）

1. **四字段约束**：提供商 YAML 顶层有且仅有 `name`、`api`、`params_schema`、`api_key`；未知字段保存时拒绝。系统提示词、当前配置只存 `settings.yaml`。
2. **API Key 安全**：不写日志、不进错误信息、不进 IPC 错误 payload、不进 panic 消息；对外错误文案一律经 `error::redact` 脱敏；配置文件权限 `0600`；界面密码型输入不回显明文。
3. **图片处理在 Rust 侧**：压缩与 Base64 编码只在 Rust 做；Base64 不落盘；IPC 只传文件路径与 JSON，永不传图片字节。
4. **传输格式由 schema 决定**：`params_schema.image.type` 为 `string`/`string[]` → JSON + Base64（`string[]` 为数组）；`multipart` 或未指定 → multipart 二进制。`image` 是保留项，不参与普通参数合并。
5. **单 session**：不做多会话、本地模型推理、标注/遮罩编辑、账号体系、云同步。
6. **数据语义**：消息裁剪 = 「最新 100 条 **且** 30 天内」取交集；「清理图片缓存」与「清空对话」互不影响，且都**不删除** `providers/*.yaml` 与 `settings.yaml`。
7. **体积上限**：发送前对压缩结果做 8MB 检查，超限拒绝并提示降低分辨率或换图。
8. **命名规则**：provider 文件名 slug 首次生成后冻结，编辑 `name` 不重命名文件；`name` 全局唯一，冲突拒绝保存。
9. **原子写**：所有 YAML 写入走 tempfile + rename 原子替换，失败不留半写文件。
10. **性能预算**：DMG ≤ 25MB；冷启动 ≤ 2s（Apple Silicon）；3MB PNG 压缩 + Base64 ≤ 3s；空闲内存 ≤ 150MB；配置扫描渲染 ≤ 500ms。

## 4. 工程结构（改动保持在此骨架内）

```text
image-harness-lite/                  # monorepo：pnpm workspace + cargo workspace
  AGENT.md  README.md  docs/
  package.json  pnpm-workspace.yaml  Cargo.toml  tsconfig.base.json
  apps/
    desktop/                         # SolidJS 前端（Vite）
      src/
        pages/      # Chat / Settings
        components/
        stores/     # providers / messages / settings（createSignal/createResource）
        lib/        # ipc.ts 统一 invoke 封装
    desktop/src-tauri/               # Rust 后端（单 crate，模块化）
      src/
        commands.rs   # #[tauri::command] 薄壳，只做参数转换
        pipeline.rs   # 发送流程编排
        config/  image/  api/  conversation/  cache/
        error.rs      # AppError + redact
```

分层依赖单向：`commands` → `pipeline` → `{config, image, api, conversation, cache}`。逻辑函数以 `&Path` 接收目录、不依赖 `AppHandle`，保证可单测。

## 5. 代码规范

- **Rust**：`cargo fmt` 必须通过；`cargo clippy -- -D warnings` 必须干净；错误统一 `AppError`/`AppResult`；模块职责对照 dev-design §2.2。
- **TypeScript**：strict；组件文件 PascalCase，其余 kebab-case；`invoke` 只允许出现在 `src/lib/ipc.ts`。
- **文案**：面向用户的提示必须是完整中文句子，且可操作（说明下一步做什么）。
- **TODO**：必须带里程碑标记（如 `// TODO(M4)`），禁止留死代码或注释掉的代码。

## 6. 测试要求

- 纯逻辑（slug、schema 校验、裁剪、脱敏、缓存统计）必须有 `cargo test` 单测。
- 脱敏必须有「输出不含 api_key」的显式断言。
- 清理类操作必须有「不删 providers/*.yaml 与 settings.yaml」的断言（验收标准 8）。
- 改动 IPC 契约 → 同步 `docs/dev-design-v2.md` §10；新增 service 函数 → 同步补测。
- 提交前自检：`pnpm typecheck && cargo test && cargo clippy`。

## 7. 变更流程

1. 需求变更先改 `docs/prd-v2.md`；设计变更先改 `docs/dev-design-v2.md`（含 §12 待决问题登记）；再动代码。
2. 里程碑按 dev-design §14（M1–M6）推进，跨里程碑的顺手改动需说明。
3. 文件读写只允许在 `app_config_dir()` 与 `app_cache_dir()` 范围内，禁止写应用目录之外的路径。

## 8. 明令禁止

- 把 `api_key` 以任何形式（日志、错误、调试打印、测试夹具）泄露到输出。
- 在 WebView/JS 侧做图片压缩或 Base64。
- 静默覆盖同名 provider 配置（导入/复制必须走确认与冲突处理流程）。
- 为绕过 UI 组件问题切换 React 或引入重型运行时。
- 越过 dev-design 的模块边界直接互相调用（如 `api` 直接读文件）。
