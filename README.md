<h1 align="center">Flick</h1>

<p align="center">
  A native macOS app launcher with fuzzy search. Built with Rust and AppKit.
</p>

<p align="center">
  <kbd>⌘ Space</kbd> → type <strong>ca</strong> → <kbd>Return</kbd> → Calendar
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/macos-dark.png">
    <img src="docs/screenshots/macos-light.png" width="686" alt="Flick selects Calendar for the query ca.">
  </picture>
</p>

## Install with Homebrew

Requires Apple Silicon and macOS 12 or later.

```sh
brew install --cask 11me/tap/flick-launcher
open "/Applications/Flick Launcher.app"
```

To update, run `brew upgrade --cask 11me/tap/flick-launcher`.

Apple has not notarized Flick. If macOS blocks it, [build from source](#build-and-test).

## Use Flick

- Press **⌘ Space** to open Flick. If that shortcut is in use, try **⌥ Space**.
- Type `trm` to find Terminal. Leave the field empty to see recent and frequent apps.
- Use **↑** and **↓** to select an app. Press **Return** to open it or **Esc** to cancel.

If nothing matches, Flick tries the same keys on U.S. QWERTY for Russian ЙЦУКЕН input. For example, `еудупкфь` finds Telegram.

Flick then checks for typos. It allows one typo from 5 characters and two from 8. Converted and corrected matches require confirmation.

### App preferences

Put these settings at the top of `~/.config/flick/config.toml`. Reopen the panel to apply changes.

```toml
instant = true
priority = ["Terminal", "Safari"]
hidden = ["Chess"]
```

- **[Instant](https://tools.suckless.org/dmenu/patches/instant/)** skips **Return** when only one app matches and its name starts with what you typed.
- **Priority** lists matching apps first, in your chosen order.
- **Hidden** removes apps from results, even if they also have priority.

Use app names or bundle IDs. Fuzzy abbreviations like `trm` still need **Return**.

## Themes

Flick follows your Mac’s appearance by default. For the compact theme below, set `theme = "omarchy"` under `[appearance]` in `~/.config/flick/config.toml`.

<p align="center">
  <img src="docs/screenshots/omarchy.png" width="520" alt="The Omarchy theme highlights the letters t, r and m in Terminal.">
</p>

[View all settings](config.example.toml)

## Build and test

With Rust and the Xcode Command Line Tools installed, run these commands from the repository root.

```sh
make check app
open target/release/Flick.app
```
