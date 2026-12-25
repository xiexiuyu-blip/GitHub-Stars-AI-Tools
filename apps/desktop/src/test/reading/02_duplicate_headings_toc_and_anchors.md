# Multi-Target Sync Guide

## Table of Contents

- [Installation](#installation)
  - [Configuration](#configuration)
- [Windows Setup](#windows-setup)
  - [Installation (Windows)](#installation-1)
  - [Configuration (Windows)](#configuration-1)
- [Advanced `api_v2_options`](#api_v2_options)
- [Custom HTML Anchor FAQ](#user-content-faq-legacy)
- [Configuration (Final)](#configuration-2)

## Installation

Install the macOS binary from the latest signed release archive and place it in `/usr/local/bin/msync`.

### Configuration

Create `~/.config/msync/mac.toml` and specify your local watch directory. Keep file permissions at `0600`.

## Windows Setup

Follow the Windows-specific instructions below when running on Windows 11 with NTFS paths.

## Installation

Download `msync-windows-x64-setup.exe` from Releases and run the guided installer.

### Configuration

Open PowerShell and edit `%APPDATA%\msync\windows.toml` to enable incremental delta scanning.

## api_v2_options

The `api_v2_options` section documents underscore-bearing slugs that MUST preserve `_` in `headings[].originalSlug` even after the heading text is translated into Chinese.

<a id="user-content-faq-legacy" name="faq-legacy"></a>

## Frequently Asked Questions

Why does switching between English and Chinese preserve scroll position? Because single-tree rendering replaces only text slots while keeping `originalSlug` and anchor targets identical.

### Configuration

Global fallback configuration applies when neither platform-specific file is present.
