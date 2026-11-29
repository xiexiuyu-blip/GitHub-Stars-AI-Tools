#!/usr/bin/env bash
# 统一解析仓库根目录、工作区根目录、集成区目录、临时目录与开发版队列控制文件路径。
# 所有变量均可通过环境变量覆盖，不再硬编码个人本机目录；同时清理 BASH_ENV / CDPATH 防止子 Shell 跳目录。

unset BASH_ENV ENV CDPATH

_FSL_CARDS_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
_FSL_DEFAULT_REPO="$(git -C "$_FSL_CARDS_DIR/../.." rev-parse --show-toplevel 2>/dev/null || (cd "$_FSL_CARDS_DIR/../.." && pwd -P))"

FSL_REPO_DIR="${FSL_REPO_DIR:-$_FSL_DEFAULT_REPO}"
FSL_WT_ROOT="${FSL_WT_ROOT:-$(dirname "$FSL_REPO_DIR")/$(basename "$FSL_REPO_DIR")-wt}"
FSL_INTEGRATION_DIR="${FSL_INTEGRATION_DIR:-$FSL_WT_ROOT/_integration}"
FSL_TMP_DIR="${FSL_TMP_DIR:-${TMPDIR:-/tmp}}"

if [ -z "${FSL_DEV_QUEUE:-}" ]; then
  case "$(uname -s 2>/dev/null || echo unknown)" in
    Darwin)
      FSL_DEV_QUEUE="$HOME/Library/Application Support/com.foxwork.fox-stars-lab.dev/fox-stars-lab.queue.json"
      ;;
    MINGW*|MSYS*|CYGWIN*|Windows_NT)
      FSL_DEV_QUEUE="${APPDATA:-$HOME/AppData/Roaming}/com.foxwork.fox-stars-lab.dev/fox-stars-lab.queue.json"
      ;;
    *)
      FSL_DEV_QUEUE="${XDG_DATA_HOME:-$HOME/.local/share}/com.foxwork.fox-stars-lab.dev/fox-stars-lab.queue.json"
      ;;
  esac
fi
