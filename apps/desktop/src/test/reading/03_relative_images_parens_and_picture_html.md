# VisionBoard Documentation (`docs/README.md` on branch `trunk`)

VisionBoard turns local Markdown specs into clean architectural diagrams.

## Live Preview

![Main Workspace Demo (Light)](./assets/demo(1).png)

![Dark Architecture Flow](../images/arch diagram (dark).webp)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./assets/hero-dark(2x).png 2x, ./assets/hero-dark(1x).png 1x">
  <source media="(prefers-color-scheme: light)" srcset="./assets/hero-light(2x).png 2x">
  <img alt="VisionBoard Responsive Hero" src="./assets/hero-light(1x).png" width="720">
</picture>

## Code Examples (MUST Trigger Zero Image Fetches!)

Do NOT fetch image paths mentioned inside fenced code blocks or inline code spans:

```markdown
![Fake Fenced Image](./assets/should_not_fetch_fenced.png)
<img src="https://evil.invalid/tracking-pixel.gif" alt="Fake HTML inside fence" />
```

Inline example: write `![inline-example](./assets/should_not_fetch_inline.png)` or `<img src="./assets/inline_html.png">` in your own notes.

Also check links with parentheses: [Download Reference Spec](./specs/protocol(v2).pdf).

## Badges & Status

[![CI Status](https://img.shields.io/github/actions/workflow/status/example/visionboard/ci.yml)](https://github.com/example/visionboard/actions)

## Sponsors

Thank you to our community sponsors (images under this heading MUST NOT be picked as tool preview covers!):

![Sponsor Banner](./assets/sponsor-gold.png)
![WeChat QR](./assets/donate-qrcode.png)
