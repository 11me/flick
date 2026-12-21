<h1 align="center">Flick</h1>

<p align="center">
  A fast, keyboard-first app launcher for macOS. Built with Rust and AppKit.
</p>

<p align="center">
  <strong>0.03 ms</strong> median search for <code>trm</code> across 500 sample apps ·
  <strong>339 KiB</strong> download
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/macos-dark.png">
    <img src="docs/screenshots/macos-light.png" width="686" alt="Flick selects Calendar for the query ca.">
  </picture>
</p>

## Performance

Flick finds apps in the background and searches the list in memory as you type. If nothing matches, it tries Russian-to-U.S. key mapping, then typo correction.

| Search | Query | Finds | Median | 95th percentile |
| --- | --- | --- | ---: | ---: |
| Fuzzy | `trm` | Terminal | 0.03 ms | 0.04 ms |
| Russian keyboard layout | `еудупкфь` | Telegram | 0.04 ms | 0.05 ms |
| Typo correction | `fierfox` | Firefox | 0.11 ms | 0.14 ms |

The benchmark used [Flick 0.4.0](https://github.com/11me/flick/releases/tag/v0.4.0) on an Apple M5 with 500 synthetic app names. Each query ran 1,001 times after warmup. Timings cover matching and ranking only. They exclude panel rendering and app launch.

## Install with Homebrew

Requires Apple Silicon and macOS 12 or later.

```sh
brew install --cask 11me/tap/flick-launcher
open "/Applications/Flick Launcher.app"
```

To update, run `brew upgrade --cask 11me/tap/flick-launcher`.

Apple has not notarized Flick. If macOS blocks it, [build from source](#build-and-test).

## Use Flick

- Press **⌘ Space** to open Flick. Try **⌥ Space** if Spotlight uses that shortcut.
- Type part of an app name or leave the field empty for recent and frequent apps.
- Use **↑** and **↓** to select an app. Press **Return** to open it or **Esc** to cancel.

Flick allows one typo from 5 characters and two from 8.

### Skip Return with Instant

Add these settings at the top of `~/.config/flick/config.toml`. Reopen Flick’s panel to apply changes.

```toml
instant = true
priority = ["Terminal", "Safari"]
hidden = ["Chess"]
```

- **[Instant](https://tools.suckless.org/dmenu/patches/instant/)** opens an app when only one match remains and its name starts with your query. Fuzzy shortcuts, layout conversions, and typo corrections still require confirmation.
- **Priority** lists matching apps first, in your chosen order.
- **Hidden** excludes apps from search, even if they also have priority.

Use app names or bundle IDs. [View all settings](config.example.toml)

## Themes

Flick follows your Mac’s appearance. For the compact theme below, set `theme = "omarchy"` under `[appearance]`.

<p align="center">
  <img src="docs/screenshots/omarchy.png" width="520" alt="The Omarchy theme highlights the letters t, r and m in Terminal.">
</p>

## Build and test

With Rust and the Xcode Command Line Tools installed, run these commands from the repository root.

```sh
make check app
open target/release/Flick.app
```
