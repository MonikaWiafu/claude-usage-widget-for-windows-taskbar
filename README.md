[![GitHub Downloads (all assets, all releases)](https://img.shields.io/github/downloads/AbdoSarmini/claude-usage-widget-for-windows-taskbar/total?style=for-the-badge&logo=claudecode&logoColor=white&labelColor=%23C15F3C)
](https://github.com/AbdoSarmini/claude-usage-widget-for-windows-taskbar/releases/latest/download/ClaudeUsageWidget.exe)
# Claude Usage Widget For Windows Taskbar

> **Windows 10 fork.** This build also runs on the Windows 10 taskbar: it moves the app
> buttons aside so the widget doesn't cover them, and updates itself from this fork's
> releases. Download `ClaudeUsageWidget.exe` from this fork's
> [Releases](https://github.com/MonikaWiafu/claude-usage-widget-for-windows-taskbar/releases/latest).

See your Claude **5-hour** and **weekly** usage right on the Windows 11 taskbar, next to the clock.
It can also show your PC's **CPU**, **memory** and **network speed**, so it's useful even if you don't use Claude.

<p>
  <img src="docs/screenshot-light.png" alt="Widget on a light taskbar" width="490"><br>
  <img src="docs/screenshot-dark.png" alt="Widget on a dark taskbar" width="490">
</p>

### ⬇️ [Download ClaudeUsageWidget.exe](https://github.com/AbdoSarmini/claude-usage-widget-for-windows-taskbar/releases/latest/download/ClaudeUsageWidget.exe)

One small file (~500 KB). No installer, nothing else to download.

## Features

- Always visible in the taskbar, not hidden in the tray.
- Tiny: a few MB of memory and near-zero CPU.
- Turns orange above 75% and red above 95%, like Claude Code.
- Hover for reset times and details.
- **PC monitor:** CPU, memory (RAM) and network upload/download speed, updated every second. Hover to see which apps use the most; click to open Task Manager.
- Show the Claude numbers, the PC monitor, or both side by side.
- Follows your light or dark Windows theme.
- Customizable size, icon, labels and rings.
- Updates itself with one click (only when you ask).

## Requirements

- Windows 10 or 11.
- For the Claude numbers: [Claude Code](https://code.claude.com/docs/en/setup) signed in with a Claude subscription (Pro, Max, Team or Enterprise). Run `claude` once and sign in; it doesn't need to stay open.

API keys and the Claude desktop app / claude.ai alone aren't supported. The PC monitor needs nothing else: without a Claude Code login, the widget starts with just the PC monitor.

## Install

1. Download the exe and put it somewhere permanent, e.g. `%LOCALAPPDATA%\Programs\ClaudeUsageWidget\`.
2. Double-click it. The widget appears left of the tray icons.
3. Right-click it and tick **Start with Windows**.

> **"Windows protected your PC"?** The exe isn't code-signed. Click **More info → Run anyway**, or [build it yourself](#build-from-source).

## Usage

<img src="docs/screenshot-menu.png" alt="The widget's right-click menu" width="377">

- **Hover** for details: reset times over the Claude numbers; the busiest apps and your network adapter over the PC monitor.
- **Left-click** the Claude numbers to open your usage page on claude.ai, or the PC monitor to open Task Manager.
- **Right-click** for everything else: what to show, update interval, show remaining instead of used, customize the look, start with Windows, set up Claude usage, check for updates and exit.

### PC monitor

Right-click → **Show** and tick **CPU**, **Memory (RAM)** or **Network speed**. They sit next to the Claude numbers; untick **Claude usage** to show the PC monitor on its own (usage checks pause while it's hidden).

- CPU and memory turn orange at 80% and 85%, and red at 95%, when your PC is maxed out.
- Network speed shows upload (↑) and download (↓) across your Wi-Fi and Ethernet adapters, in KB/s and MB/s. Tick **Network speed in bits (Mbps)** for the unit internet plans use.
- With Claude Code signed in, the PC monitor starts switched off, so the widget looks as before. Without a login, it starts on.

### Signing in

The widget uses the login Claude Code saved on your PC (in `%USERPROFILE%\.claude`, or `CLAUDE_CONFIG_DIR` if you set it). No Claude Code yet? Right-click → **Set up Claude usage…** does it in one click: it installs Claude Code with Anthropic's official installer if it's missing, adds it to your PATH so `claude` works in new terminals, and opens it so you can sign in. Your usage shows up as soon as you're signed in.

## Troubleshooting

| Problem | Fix |
|---|---|
| Numbers dimmed, tooltip says to sign in | Run `claude` and sign in again. |
| `–` instead of numbers | Check your internet, or hover for the error. |
| Widget overlaps app icons | Make it narrower under **Customize** (hide labels or icon, smaller font). |
| Not on my second monitor | Only the main taskbar is supported. |
| Network speed differs from a speed test | The widget shows what's moving right now, not your line's top speed. Internet plans count in Mbps: tick **Show → Network speed in bits (Mbps)**. |

## Privacy

Your usage is read from Anthropic (`api.anthropic.com`, `platform.claude.com`), the same servers Claude Code uses. Update checks go to GitHub. Your login stays on your PC. CPU, memory and network numbers are read from Windows on your PC and never sent anywhere. No analytics or telemetry.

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
