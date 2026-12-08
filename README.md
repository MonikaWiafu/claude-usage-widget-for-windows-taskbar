[![GitHub Downloads (all assets, all releases)](https://img.shields.io/github/downloads/AbdoSarmini/claude-usage-widget-for-windows-taskbar/total?style=for-the-badge&logo=claudecode&logoColor=white&labelColor=%23C15F3C)
](https://github.com/AbdoSarmini/claude-usage-widget-for-windows-taskbar/releases/latest/download/ClaudeUsageWidget.exe)
# Claude Usage Widget For Windows Taskbar

> **Windows 10 fork.** This build also runs on the Windows 10 taskbar: it moves the app
> buttons aside so the widget doesn't cover them, and updates itself from this fork's
> releases. Download `ClaudeUsageWidget.exe` from this fork's
> [Releases](https://github.com/MonikaWiafu/claude-usage-widget-for-windows-taskbar/releases/latest).

See your Claude **5-hour** and **weekly** usage right on the Windows 11 taskbar, next to the clock.

<p>
  <img src="docs/screenshot-light.png" alt="Widget on a light taskbar" width="490"><br>
  <img src="docs/screenshot-dark.png" alt="Widget on a dark taskbar" width="490">
</p>

### ⬇️ [Download ClaudeUsageWidget.exe](https://github.com/AbdoSarmini/claude-usage-widget-for-windows-taskbar/releases/latest/download/ClaudeUsageWidget.exe)

One small file (~450 KB). No installer, nothing else to download.

## Features

- Always visible in the taskbar, not hidden in the tray.
- Tiny: about 5 MB of memory and near-zero CPU.
- Turns orange above 75% and red above 95%, like Claude Code.
- Hover for reset times and details.
- Follows your light or dark Windows theme.
- Multiple Claude Code accounts at once.
- Optional CPU and RAM rings for this PC (Customize → Show CPU and RAM usage).
- Customizable size, icon, labels and rings.
- Updates itself with one click (only when you ask).

## Requirements

- Windows 10 or 11.
- A Claude subscription (Pro, Max, Team or Enterprise), and either:
  - [Claude Code](https://code.claude.com/docs/en/setup) signed in on this PC (run `claude` once and sign in; it doesn't need to stay open), or
  - no Claude Code at all: right-click the widget → **Accounts → Sign in to Claude…** and sign in in your browser.

API keys and the Claude desktop app / claude.ai alone aren't supported.

## Install

1. Download the exe and put it somewhere permanent, e.g. `%LOCALAPPDATA%\Programs\ClaudeUsageWidget\`.
2. Double-click it. The widget appears left of the tray icons.
3. Right-click it and tick **Start with Windows**.

> **"Windows protected your PC"?** The exe isn't code-signed. Click **More info → Run anyway**, or [build it yourself](#build-from-source).

## Usage

<img src="docs/screenshot-menu.png" alt="The widget's right-click menu" width="377">

- **Hover** for details, **left-click** to open your usage page on claude.ai.
- **Right-click** for everything else: update interval, show remaining instead of used, customize the look, add accounts, start with Windows, check for updates and exit.

### Sign in without Claude Code

Right-click → **Accounts → Sign in to Claude…** opens your browser to sign in to your Claude account. The widget keeps that login in `%LOCALAPPDATA%\ClaudeUsageWidget\account` and renews it by itself.

### Multiple accounts

If you run Claude Code with another config folder (e.g. `CLAUDE_CONFIG_DIR=$HOME\.claude-work`), right-click → **Accounts → Add Claude Code folder…** and pick that folder. Each account gets its own row.

## Troubleshooting

| Problem | Fix |
|---|---|
| Numbers dimmed, tooltip says to sign in | Right-click → **Accounts → Sign in to Claude…**, or run `claude` and sign in again. |
| `–` instead of numbers | Check your internet, or hover for the error. |
| Widget covers another taskbar tool (e.g. CPU or RAM meters) | It moves next to it by itself within a second; if it doesn't, send `%LOCALAPPDATA%\ClaudeUsageWidget\debug.log`. |
| Widget overlaps app icons | Make it narrower under **Customize** (hide labels or icon, smaller font). |
| Not on my second monitor | Only the main taskbar is supported. |

## Privacy

Your usage is read from Anthropic (`api.anthropic.com`, `platform.claude.com`), the same servers Claude Code uses. Update checks go to GitHub. Your login stays on your PC. No analytics or telemetry.

## Uninstall

Untick **Start with Windows**, click **Exit**, and delete the exe. Settings live in `HKEY_CURRENT_USER\Software\ClaudeUsageWidget`.

## Build from source

Needs [Rust](https://rustup.rs/) (MSVC toolchain) and the Windows SDK.

```
git clone https://github.com/AbdoSarmini/claude-usage-widget-for-windows-taskbar
cd claude-usage-widget-for-windows-taskbar
cargo build --release
```

## Disclaimer

Unofficial community project, not affiliated with or endorsed by Anthropic. "Claude" is a trademark of Anthropic.

## License

[MIT](LICENSE)
