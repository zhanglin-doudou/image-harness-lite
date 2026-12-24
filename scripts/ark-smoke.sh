#!/usr/bin/env bash
# 火山方舟预置联调冒烟：加载本地 .env（ARK_API_KEY，已 gitignore，严禁提交）后，
# 用内置预置「火山方舟图片生成API」跑一次真实 API 调用（api/mod.rs 的 live_ 用例）。
#
# 用法：scripts/ark-smoke.sh
# 说明：用例需外网与有效 ARK_API_KEY；失败时错误信息已脱敏，不会回显 Key。
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ -f .env ]]; then
  set -a
  # shellcheck disable=SC1091
  . ./.env
  set +a
fi

: "${ARK_API_KEY:?请在 .env 中配置 ARK_API_KEY（参考 .env.example）}"

cargo test live_火山方舟 -- --ignored --nocapture
