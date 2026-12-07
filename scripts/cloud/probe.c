/* Reports where the widget sits in the taskbar, for scripts/cloud.sh.
 * Built with MinGW and run under Wine; writes one line to argv[1]:
 *   <taskbar x y w h> <widget x y w h, relative to the taskbar>
 * or "none" if the taskbar or widget isn't there yet. */
#include <windows.h>
#include <stdio.h>

int main(int argc, char **argv) {
    FILE *out = fopen(argc > 1 ? argv[1] : "probe.txt", "w");
    if (!out) return 1;
    HWND tb = FindWindowA("Shell_TrayWnd", NULL);
    HWND w = tb ? FindWindowExA(tb, NULL, "ClaudeUsageWidget", NULL) : NULL;
    RECT t, r;
    if (!w || !IsWindowVisible(w) || !GetWindowRect(tb, &t) || !GetWindowRect(w, &r)) {
        fputs("none\n", out);
    } else {
        fprintf(out, "%ld %ld %ld %ld %ld %ld %ld %ld\n",
                t.left, t.top, t.right - t.left, t.bottom - t.top,
                r.left - t.left, r.top - t.top, r.right - r.left, r.bottom - r.top);
    }
    fclose(out);
    return 0;
}
