# Launcher

Launcher is a native macOS app launcher built with Rust and AppKit. It keeps app names in memory for fuzzy search. It searches apps only.

## Build and run

Install Rust with Cargo and the Xcode Command Line Tools. From the repository root, run the following commands.

```sh
make app
open target/release/Launcher.app
```

The build creates a locally signed app for your Mac. Launcher runs in the background without a Dock icon.

## Open an app

1. Press **Option + Space** to show the search field.
2. Type part of an app name. For example, `gh` matches Ghostty.
3. Use **↑** or **↓** to select an app. **Control + K** and **Control + J** also work.
4. Press **Return** or click a result to open the app.

Press **Escape** to dismiss the panel. Press **Command + Q** while the panel is open to quit Launcher.

Launcher looks in the system and user Applications folders, including Utilities. It also includes Finder and apps in the CoreServices Applications folder.

Launcher scans for apps in the background at startup. If the last scan finished at least 15 seconds ago, opening the panel starts another scan. You can keep searching during the scan.

Launcher stores launch counts and last launch times in local macOS preferences. It uses these to rank apps when the search field is empty or when matches have the same score.

## Configure Launcher

Launcher works without a configuration file. It reads `~/.config/launcher/config.toml` each time you show the panel. The [example configuration](config.example.toml) lists the available options.

### Appearance

The default `macos` theme follows the system appearance. For a compact dark panel with the Omarchy theme, use these settings.

```toml
[appearance]
theme = "omarchy"
mode = "dark"
```

Both themes support `auto`, `light`, and `dark` modes. Override only the settings you want to change. This example hides the icons and shows up to six results at a time. The arrow keys move through all matches.

```toml
[appearance]
theme = "macos"
show_icons = false
max_results = 6

[font]
size = 15

[colors]
selection = "#1862c6"
selection_text = "#ffffff"
```

### Use Command + Space

Launcher leaves Spotlight settings unchanged. To use **Command + Space**, first free the shortcut in **System Settings → Keyboard → Keyboard Shortcuts → Spotlight**.

Add the following line at the top of the configuration file, before any section heading.

```toml
hotkey = "cmd+space"
```

Press the current shortcut once to load the change. If the new shortcut is invalid, Launcher shows a warning and keeps the current shortcut. To restore the default shortcut, use `hotkey = "option+space"`.

## Development

Run `make check` to check formatting, run the unit tests, and run Clippy.
