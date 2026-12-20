<h1 align="center">Flick</h1>

<p align="center">
  A small, native macOS launcher that searches only your apps.
</p>

<p align="center">
  <kbd>⌘ Space</kbd> &nbsp;→&nbsp; type <strong>ca</strong> &nbsp;→&nbsp; <kbd>Return</kbd> &nbsp;→&nbsp; Calendar
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/macos-dark.png">
    <img src="docs/screenshots/macos-light.png" width="686" alt="Flick with Calendar selected above Calculator, Claude, ChatGPT and Contacts. The letters c and a are highlighted in each name.">
  </picture>
</p>

<p align="center">
  <a href="#install-with-homebrew">Install with Homebrew</a> ·
  <a href="#keyboard-shortcuts">Keyboard shortcuts</a> ·
  <a href="#themes">Themes</a> ·
  <a href="config.example.toml">All settings</a>
</p>

## Why Flick?

- **Type fewer letters.** A fuzzy search matches letters in order, even with gaps. Try `trm` for Terminal.
- **Keep common apps close.** Flick ranks recent and frequent launches first when the field is empty. It also uses that history to break ties.
- **Search while the app list updates.** Flick keeps names in memory and scans for new apps in the background.
- **Keep your Dock clear.** Flick runs without a Dock icon. The native Rust and AppKit build for Apple Silicon is under 1 MB.
- **Keep searches local.** Flick stores launch counts and times in macOS preferences. It needs no account or network connection.

## Get started

### Install with Homebrew

The [Apple Silicon release](https://github.com/11me/flick/releases/latest) requires macOS 12 or later. Install it from the [11me tap](https://github.com/11me/homebrew-tap).

```sh
brew install --cask 11me/tap/flick-launcher
open "/Applications/Flick Launcher.app"
```

Use the full cask name. The Homebrew cask named `flick` installs a different app.

> [!IMPORTANT]
> Flick 0.1.0 has an ad hoc signature. Apple has not notarized it, so Gatekeeper may block the downloaded app.
> If that happens, [build Flick locally](#build-and-test) or read [Apple’s guidance on opening downloaded apps](https://support.apple.com/en-us/102445).

### Open an app

Press **Command + Space** to open Flick. Type part of an app name. Press **Return** to open the selected app or bring it forward.

> [!TIP]
> If another app or macOS uses **Command + Space**, Flick tries **Option + Space** at startup.
> To free the shortcut, open **System Settings → Keyboard → Keyboard Shortcuts**.
> Check the shortcuts for Spotlight and Launchpad. Disable only the conflicting shortcut. Open Flick once with its current shortcut to apply the change.

## Keyboard shortcuts

| Key | Action |
| --- | --- |
| <kbd>⌘ Space</kbd> | Show or hide Flick |
| <kbd>↓</kbd> or <kbd>Ctrl J</kbd> | Select the next match |
| <kbd>↑</kbd> or <kbd>Ctrl K</kbd> | Select the previous match |
| <kbd>Return</kbd> | Open the selected app |
| <kbd>Esc</kbd> | Return to the previous window |
| <kbd>⌘ Q</kbd> | Quit Flick while the panel is open |

You can also click a result. The arrow keys move through every match, including results below the visible rows.

## Themes

The default **macOS** theme follows your system appearance. **Omarchy** uses a compact layout, a monospace font, and a match count.

<p align="center">
  <img src="docs/screenshots/omarchy.png" width="520" alt="Flick in the dark Omarchy theme. Typing trm selects Terminal and highlights the matching letters in five apps.">
</p>

Flick works without a configuration file. To use the theme above, save this in `~/.config/flick/config.toml`.

```toml
[appearance]
theme = "omarchy"
mode = "dark"
max_results = 5
```

Open Flick again to load your changes. Both themes support `auto`, `light`, and `dark` modes.

The [example configuration](config.example.toml) covers fonts, colors, icons, window width, borders, shadows, and blur. To use **Option + Space**, put `hotkey = "option+space"` before the first section heading.

<details>
<summary>Where does Flick find apps?</summary>

Flick scans the system and user Applications folders, including Utilities. It also includes Finder and apps in the CoreServices Applications folder.

Flick scans at startup. Opening the panel starts a new scan if the last one finished at least 15 seconds ago.

</details>

## Build and test

You need a Mac, Rust with Cargo, and the Xcode Command Line Tools.

```sh
git clone https://github.com/11me/flick.git
cd flick
make app
open target/release/Flick.app
```

Run `make check` for formatting, unit tests, and Clippy. The `make app` command builds and locally signs `target/release/Flick.app`.
