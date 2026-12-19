#!/usr/bin/env bash
# 重建期兼容入口。日常在主仓使用短分支，见 docs/WORKFLOW.md。
# 历史演练须显式指定工作树根目录，不能从仓库名推导后自动创建同级目录。
# 用法：FSL_WT_ROOT=<隔离目录> tools/cards/new-card.sh <卡号-短名> [历史基线分支]
set -euo pipefail

if [ -z "${FSL_WT_ROOT:-}" ]; then
  echo "这是旧版派工脚本。请在主仓使用短分支，见 docs/WORKFLOW.md。历史演练需显式指定 FSL_WT_ROOT。" >&2
  exit 2
fi

HERE="$(CDPATH= cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
# shellcheck source=./_paths.sh
source "$HERE/_paths.sh"

ID="${1:?用法: new-card.sh <卡号-短名> [基线分支]}"
BASE="${2:-fox-integration}"
REPO="$FSL_REPO_DIR"
WT_ROOT="$FSL_WT_ROOT"
WT="$WT_ROOT/$ID"
BRANCH="card/$ID"

cd "$REPO"
git rev-parse --verify -q "$BASE" >/dev/null || { echo "没有基线分支 $BASE" >&2; exit 1; }
git cat-file -e "$BASE:docs/rebuild/任务卡/$ID.md" 2>/dev/null || { echo "基线分支 $BASE 上没有任务卡 docs/rebuild/任务卡/$ID.md（先在集成区写好并提交）" >&2; exit 1; }
[ ! -e "$WT" ] || { echo "工作区已存在：$WT" >&2; exit 1; }

mkdir -p "$WT_ROOT/_logs"
git worktree add -b "$BRANCH" "$WT" "$BASE"
bash "$REPO/tools/cards/warm.sh" "$WT"

echo "工作区就绪：$WT（分支 $BRANCH，基于 $BASE 的 $(git rev-parse --short "$BASE")）"
