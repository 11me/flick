<h1 align="center">Flick</h1>

<p align="center">
  A fast, keyboard-first app launcher for macOS. Built with Rust and AppKit.
</p>

<p align="center">
  <strong>0.031 ms</strong> median search across 500 generated names ·
  <strong>339 KiB</strong> download
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/macos-dark.png">
    <img src="docs/screenshots/macos-light.png" width="640" alt="The macOS theme shows Calendar and Calculator for the search “cal”.">
  </picture>
</p>

## Performance

Flick builds its app list in the background and searches it in memory as you type.

| Searches | Generated names | Median | 95th percentile |
| ---: | ---: | ---: | ---: |
| 3,000 | 500 | 0.031 ms | 0.205 ms |

The benchmark uses equal numbers of prefix, fuzzy, and typo searches after warmup. It measures matching and ranking only. All names and queries come from generated data.

## Install with Homebrew

Requires Apple Silicon and macOS 12 or later.

```sh
brew install --cask 11me/tap/flick-launcher
open "/Applications/Flick Launcher.app"
```

To update, run `brew upgrade --cask 11me/tap/flick-launcher`.

Apple has not notarized Flick. If macOS blocks it, [build from source](#build-and-test).

## Use Flick

- Press **⌘ Space** to open Flick. Try **⌥ Space** if that shortcut is in use.
- Type part of an app name or leave the field empty for recent and frequent apps.
- Use **↑** and **↓** to select an app. Press **Return** to open it or **Esc** to cancel.

If nothing matches, Flick checks for a keyboard layout mismatch and then tries typo correction.

### Skip Return with Instant

Add these settings at the top of `~/.config/flick/config.toml`. Reopen Flick’s panel to apply changes.

```toml
instant = true
priority = []
hidden = []
```

- **[Instant](https://tools.suckless.org/dmenu/patches/instant/)** opens an app when only one match remains and its name starts with your query. Fuzzy shortcuts, layout conversions, and typo corrections still require confirmation.
- **Priority** lists matching apps first, in your chosen order.
- **Hidden** excludes apps from search, even if they also have priority.

Add app names or bundle IDs to either list. [View all settings](config.example.toml)

## Themes

The default theme follows your Mac’s light or dark appearance. For the same search in the compact theme below, set `theme = "omarchy"` under `[appearance]`.

<p align="center">
  <img src="docs/screenshots/omarchy.png" width="520" alt="The Omarchy theme highlights “cal” in Calendar and Calculator.">
</p>

## Build and test

With Rust and the Xcode Command Line Tools installed, run these commands from the repository root.

```sh
make check app
open target/release/Flick.app
```
