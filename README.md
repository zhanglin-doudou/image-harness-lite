# image-harness-lite

轻量 macOS 图片 AI 重绘桌面应用（Tauri 2 + SolidJS + Rust）。「上传图片 + 提示词」调用图像生成/编辑 API，完成二次修改或重绘。
<img src="./docs/image_harness_chat.png" width="300" height="200" alt="聊天界面"><img src="./docs/image_harness_setting.png" width="300" height="200" alt="聊天界面">

## 文档

- 需求：[`docs/prd-v2.md`](docs/prd-v2.md)
- 设计：[`docs/dev-design-v2.md`](docs/dev-design-v2.md)
- 协作约束：[`AGENT.md`](AGENT.md)

## 仓库结构

```text
apps/desktop/            SolidJS + Vite 前端
apps/desktop/src-tauri/  Rust 后端（Tauri 2）
docs/                    PRD 与开发设计
```

pnpm workspace + cargo workspace 双清单 monorepo。

## 开发环境准备

安装 `Xcode Command Line Tools`

``` bash
# 安装命令
xcode-select --install

# 验证
xcode-select -p
# 预期输出：/Library/Developer/CommandLineTools
```

使用 `rustup` 管理工具链
``` bash
# 安装
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# 安装后务必重启终端，然后再验证
rustc --version
cargo --version
```
安装 `Tauri CLI`
``` bash
# 安装
cargo install tauri-cli --version "^2"

# 验证，会输出当前环境的诊断信息
cargo tauri info
```

最后，确认 `Node.js` 版本 `>= 20`
## 常用命令

```bash
pnpm install              # 安装前端依赖
pnpm dev                  # 前端开发（Vite）
pnpm tauri dev            # 启动桌面应用开发模式
pnpm tauri build          # 打包 DMG ，适配intel芯片添加参数 --target universal-apple-darwin
pnpm typecheck            # TS 类型检查

cargo test                # Rust 单测（仓库根执行，workspace）
cargo clippy -- -D warnings
```

## 打包前准备

首次打包前生成应用图标（dev-design §12 Q5）：

```bash
pnpm --filter @image-harness-lite/desktop tauri icon <1024x1024.png>
```

体积预算：DMG ≤ 25MB，打包后可用 `scripts/size-check.sh` 校验（M6）。
