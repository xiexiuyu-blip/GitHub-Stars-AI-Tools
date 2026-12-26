# FoxFlow Desktop CLI

A fast, offline-first utility for inspecting local media pipelines without uploading private files.

> [!NOTE]
> Configuration files are stored under `~/.config/foxflow/settings.toml` and companion skills live in `~/.agents/skills/foxflow` (two tildes in one paragraph must NOT trigger GFM single-tilde strikethrough!).
>
> - Supports macOS 14+ and Windows 11 x64.
> - See [`docs/cli-flags.md`](./docs/cli-flags.md) for all flags.

> [!TIP]
> Run `foxflow doctor --json` before reporting environment issues, or set `FOXFLOW_CACHE_DIR=~/Library/Caches/foxflow` to relocate temporary frames.

> [!IMPORTANT]
> Never commit `FOXFLOW_API_TOKEN` or `~/.netrc` into public projects. Use the native OS keychain instead.

> [!WARNING]
> Enabling `--overwrite-source` modifies input files in place. Always test on a scratch directory first:
>
> ```bash
> foxflow transcode \
>   --input "./raw clips/scene (01).mov" \
>   --output "./out/scene_01.mp4" \
>   --crf 20 \
>   --preserve-timestamps
> ```

> [!CAUTION]
> Passing `--purge-all --yes` permanently deletes cached indices and cannot be undone.

## Nested Checklist & Multi-Step Pipeline

1. Prepare the environment:
   - Install runtime (`node >= 22`, `ffmpeg >= 7.0`).
   - Verify checksums:
     - `sha256sum ./release/foxflow-win64.zip`
     - Confirm no trailing spaces are lost when copying commands.
2. Review the processing pipeline architecture (Mermaid source MUST stay untouched and raw-copyable):

```mermaid
flowchart LR
  A["Local Media Input"] --> B{"Audio Track?"}
  B -- Yes --> C["Whisper Local ASR"]
  B -- No --> D["Direct Keyframe Split"]
  C --> E["Export SRT + Chapters"]
```

## Quick Verification Command

```powershell
$env:FOXFLOW_NO_TELEMETRY = "1"
.\foxflow.exe verify --strict --format json
```
