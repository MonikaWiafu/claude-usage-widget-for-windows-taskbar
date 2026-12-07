#!/usr/bin/env bash
# Build, test and look at the widget from Linux (e.g. a Claude Code cloud
# session): cross-compiles with MinGW and runs the Windows exe under Wine.
#
#   scripts/cloud.sh setup        install tools, prepare the Wine prefix (automatic)
#   scripts/cloud.sh build        dev build (--features dev)  -> dist/ClaudeUsageWidget-dev.exe
#   scripts/cloud.sh build --release   release build          -> dist/ClaudeUsageWidget.exe
#   scripts/cloud.sh test [args]  cargo test, run under Wine
#   scripts/cloud.sh snapshots    pixel-exact renders         -> dist/snapshots.png
#   scripts/cloud.sh screenshot [--light] [--menu] [--set Name=Value]...
#                                 run the dev build in a Wine taskbar with fake data
#                                 -> dist/screen.png, dist/widget.png (+ dist/menu.png)
#   scripts/cloud.sh all          build + test + snapshots + screenshot
#   scripts/cloud.sh stop         quit the widget, Wine and the virtual display
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CLOUD="$ROOT/scripts/cloud"
DIST="$ROOT/dist"
TARGET=x86_64-pc-windows-gnu
BIN="$ROOT/target/$TARGET/release/claude-usage-widget.exe"
DEV_EXE="$DIST/ClaudeUsageWidget-dev.exe"
SCREEN=1280x720

export WINEPREFIX="${WINEPREFIX:-$HOME/.wine-claude-usage-widget}"
export WINEDEBUG="${WINEDEBUG:--all}"
# No Mono / Gecko install prompts.
export WINEDLLOVERRIDES="${WINEDLLOVERRIDES:-mscoree=;mshtml=}"
# Ubuntu's `wine` wrapper only adds a "wine32 is missing" warning before
# running the 64-bit loader, so use the loader directly when it's there.
WINE_BIN=wine
[ -x /usr/lib/wine/wine64 ] && WINE_BIN=/usr/lib/wine/wine64
# Wine 9.0's loader aborts ("free(): invalid pointer") whenever TMPDIR is set.
WINE=(env -u TMPDIR "$WINE_BIN")
WINESERVER=(env -u TMPDIR wineserver)
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER="env -u TMPDIR $WINE_BIN"
XDISPLAY="${CLOUD_DISPLAY:-:99}"
# Bump to redo the Wine prefix configuration in existing prefixes.
STAMP="$WINEPREFIX/.cloud-setup-v1"

log() { printf '\033[1;34m==>\033[0m %s\n' "$*" >&2; }
die() { printf '\033[1;31merror:\033[0m %s\n' "$*" >&2; exit 1; }
as_root() { if [ "$(id -u)" -eq 0 ]; then "$@"; else sudo "$@"; fi; }
cargo_win() { (cd "$ROOT" && cargo "$1" --release --target "$TARGET" "${@:2}"); }

# ---------- setup ----------

cmds_ok() {
    local c
    for c in x86_64-w64-mingw32-gcc wine wineserver Xvfb xdotool import convert fc-match; do
        command -v "$c" >/dev/null || return 1
    done
}

target_ok() { rustup target list --installed 2>/dev/null | grep -qx "$TARGET"; }

tools_ok() { cmds_ok && target_ok; }

ready() { tools_ok && [ -f "$STAMP" ]; }

cmd_setup() {
    if ! cmds_ok; then
        log "Installing MinGW, Wine, Xvfb, xdotool and ImageMagick"
        as_root apt-get update -qq
        as_root env DEBIAN_FRONTEND=noninteractive apt-get install -y -qq \
            mingw-w64 wine wine64 xvfb xdotool imagemagick fontconfig >/dev/null
    fi
    if ! target_ok; then
        log "Adding the $TARGET Rust target"
        rustup target add "$TARGET"
    fi
    tools_ok || die "tools still missing after install"
    [ -f "$STAMP" ] && { log "Wine prefix ready: $WINEPREFIX"; return; }

    log "Creating Wine prefix $WINEPREFIX"
    "${WINE[@]}" wineboot --init >/dev/null 2>&1 || true
    "${WINESERVER[@]}" -w
    [ -d "$WINEPREFIX/drive_c/windows/Fonts" ] || die "wineboot failed to create $WINEPREFIX"

    log "Installing Selawik as Segoe UI and configuring the Wine desktop"
    cp "$CLOUD"/fonts/*.ttf "$WINEPREFIX/drive_c/windows/Fonts/"
    local reg="$WINEPREFIX/cloud-setup.reg"
    # Desktop "shell": every program runs in a virtual desktop with a taskbar
    # (Shell_TrayWnd), which the widget docks into. Font smoothing as on Windows.
    cat >"$reg" <<EOF
Windows Registry Editor Version 5.00

[HKEY_CURRENT_USER\\Software\\Wine\\Explorer]
"Desktop"="shell"

[HKEY_CURRENT_USER\\Software\\Wine\\Explorer\\Desktops]
"shell"="$SCREEN"

[HKEY_CURRENT_USER\\Software\\Wine\\Fonts\\Replacements]
"Segoe UI"="Selawik"
"Segoe UI Semibold"="Selawik Semibold"

[HKEY_CURRENT_USER\\Control Panel\\Desktop]
"FontSmoothing"="2"
"FontSmoothingType"=dword:00000002
"FontSmoothingGamma"=dword:00000578
"FontSmoothingOrientation"=dword:00000001
EOF
    "${WINE[@]}" regedit /S "$reg"
    "${WINESERVER[@]}" -w
    touch "$STAMP"
    log "Setup done"
}

ensure_ready() { ready || cmd_setup; }

# ---------- build / test ----------

# Copies via rename, so a copy running under Wine is never overwritten in place.
publish() {
    mkdir -p "$DIST"
    cp "$BIN" "$2.tmp" && mv -f "$2.tmp" "$2"
    log "$1: ${2#"$ROOT"/} ($(du -h "$2" | cut -f1), sha256 $(sha256sum "$2" | cut -c1-16)…)"
}

cmd_build() {
    ensure_ready
    if [ "${1:-}" = "--release" ]; then
        log "Release build (no dev feature)"
        cargo_win build
        publish "Release exe" "$DIST/ClaudeUsageWidget.exe"
    else
        log "Dev build (--features dev)"
        cargo_win build --features dev
        publish "Dev exe" "$DEV_EXE"
    fi
}

cmd_test() {
    ensure_ready
    log "cargo test under Wine"
    cargo_win test "$@"
}

cmd_snapshots() {
    ensure_ready
    log "Rendering snapshots under Wine"
    rm -rf "$ROOT/target/snapshots"
    cargo_win test snapshots -- --ignored
    local src="$ROOT/target/snapshots" out="$DIST/snapshots"
    rm -rf "$out" && mkdir -p "$out" && cp "$src"/*.png "$out/"
    # One row per variant: name, dark, light.
    local bg='#5a5a5a' font rows=() f name
    font="$(fc-match -f '%{file}' sans)"
    for f in "$out"/*-dark.png; do
        name="$(basename "$f" -dark.png)"
        rows+=( "(" -background "$bg" -fill white -font "$font" -pointsize 13
                "label:$name" -gravity west -extent 170x
                "(" "$f" -bordercolor "$bg" -border 6 ")"
                "(" "$out/$name-light.png" -bordercolor "$bg" -border 6 ")"
                -gravity center +append ")" )
    done
    convert "${rows[@]}" -background "$bg" -gravity west -append -bordercolor "$bg" -border 8 "$DIST/snapshots.png"
    log "Snapshots: dist/snapshots.png (sheet), dist/snapshots/*.png"
}

# ---------- live run ----------

start_display() {
    export DISPLAY="$XDISPLAY"
    if ! pgrep -f "Xvfb $XDISPLAY " >/dev/null; then
        log "Starting virtual display $XDISPLAY"
        rm -f "/tmp/.X${XDISPLAY#:}-lock"
        setsid nohup Xvfb "$XDISPLAY" -screen 0 "${SCREEN}x24" -nolisten tcp >/dev/null 2>&1 </dev/null &
        for _ in $(seq 50); do
            xdotool getdisplaygeometry >/dev/null 2>&1 && return
            sleep 0.1
        done
        die "Xvfb didn't start on $XDISPLAY"
    fi
}

probe_exe() {
    local exe="$ROOT/target/cloud/probe.exe"
    if [ ! -f "$exe" ] || [ "$CLOUD/probe.c" -nt "$exe" ]; then
        mkdir -p "$(dirname "$exe")"
        x86_64-w64-mingw32-gcc -O2 -s -o "$exe" "$CLOUD/probe.c"
    fi
    echo "$exe"
}

reg_dword() { "${WINE[@]}" reg add "$1" /v "$2" /t REG_DWORD /d "$3" /f >/dev/null 2>&1; }

cmd_screenshot() {
    local light=0 menu=0 sets=()
    while [ $# -gt 0 ]; do
        case "$1" in
            --light) light=1 ;;
            --menu) menu=1 ;;
            --set) [ $# -ge 2 ] || die "--set needs Name=Value"; sets+=("$2"); shift ;;
            *) die "unknown screenshot option: $1" ;;
        esac
        shift
    done
    cmd_build
    start_display
    "${WINESERVER[@]}" -k 2>/dev/null || true
    "${WINESERVER[@]}" -w 2>/dev/null || true

    # Fresh widget settings each run: fake data plus any --set overrides.
    local key='HKCU\Software\ClaudeUsageWidget' s
    "${WINE[@]}" reg delete "$key" /f >/dev/null 2>&1 || true
    reg_dword "$key" FakeData 1
    for s in "${sets[@]}"; do
        [[ "$s" == *=* ]] || die "--set needs Name=Value, got '$s'"
        reg_dword "$key" "${s%%=*}" "${s#*=}"
    done
    local theme='HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
    reg_dword "$theme" SystemUsesLightTheme "$light"
    reg_dword "$theme" AppsUseLightTheme "$light"

    log "Launching the dev build in the Wine taskbar (fake data)"
    mkdir -p "$DIST"
    rm -f "$DIST"/screen.png "$DIST"/widget.png "$DIST"/widget-zoom.png "$DIST"/menu.png
    setsid "${WINE[@]}" "$DEV_EXE" >"$DIST/app.log" 2>&1 </dev/null &

    local probe out pos="none"
    probe="$(probe_exe)"
    out="$ROOT/target/cloud/probe.txt"
    for _ in $(seq 40); do
        sleep 0.5
        rm -f "$out"
        "${WINE[@]}" "$probe" "$("${WINE[@]}" winepath -w "$out" 2>/dev/null)" >/dev/null 2>&1 || true
        pos="$(tr -d '\r' <"$out" 2>/dev/null || echo none)"
        [ "$pos" != none ] && break
    done
    [ "$pos" != none ] || { import -window root "$DIST/screen.png"; die "widget never appeared in the taskbar (see dist/screen.png, dist/app.log)"; }
    read -r _tx _ty tw th wx wy ww wh <<<"$pos"
    log "Widget docked: ${ww}x${wh} at $wx,$wy in a ${tw}x${th} taskbar"
    sleep 1.5 # first paint

    # Wine draws layered child windows at their taskbar-relative position on
    # the screen (top left), without alpha blending: crop them from there.
    import -window root "$DIST/screen.png"
    convert "$DIST/screen.png" -crop "${ww}x${wh}+${wx}+${wy}" +repage "$DIST/widget.png"
    convert "$DIST/widget.png" -filter point -resize 400% "$DIST/widget-zoom.png"
    local files="dist/screen.png, dist/widget.png, dist/widget-zoom.png"

    if [ "$menu" = 1 ]; then
        xdotool mousemove $((wx + ww / 2)) $((wy + wh / 2)) click 3
        sleep 1
        import -window root "$DIST/menu.png"
        xdotool key Escape
        files="$files, dist/menu.png"
    fi
    log "Screenshots: $files"
    [ "$light" = 1 ] && log "Note: Wine doesn't blend the widget's transparency, so light-theme text sits on black here; use 'snapshots' to judge the light theme."
    log "The widget keeps running (DISPLAY=$XDISPLAY); 'scripts/cloud.sh stop' quits it."
}

cmd_stop() {
    "${WINESERVER[@]}" -k 2>/dev/null || true
    pkill -f "Xvfb $XDISPLAY " 2>/dev/null || true
    log "Stopped Wine and the virtual display"
}

cmd_all() {
    cmd_build
    cmd_test
    cmd_snapshots
    cmd_screenshot "$@"
}

cmd_help() { sed -n '2,14p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; }

cmd="${1:-help}"
[ $# -gt 0 ] && shift
case "$cmd" in
    setup | build | test | snapshots | screenshot | all | stop) "cmd_$cmd" "$@" ;;
    help | -h | --help) cmd_help ;;
    *) cmd_help; die "unknown command: $cmd" ;;
esac
