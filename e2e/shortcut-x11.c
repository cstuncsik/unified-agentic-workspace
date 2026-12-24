// Test-only Xvfb client. Reserve one conflicting shortcut, or send the
// window manager's normal Close request (xdotool windowclose destroys it).
#include <X11/Xlib.h>
#include <X11/keysym.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

int main(int argc, char **argv) {
    const char *name = getenv("DISPLAY");
    if (argc != 2 || !name || strcmp(name, ":99") ||
        (!getenv("UAW_XVFB_SHORTCUTS") && !getenv("UAW_XVFB_CAPTURE"))) return 1;
    Display *display = XOpenDisplay(name);
    if (!display) return 2;
    if (!strcmp(argv[1], "reserve")) {
        XGrabKey(display, XKeysymToKeycode(display, XK_j), ControlMask | ShiftMask,
                 DefaultRootWindow(display), False, GrabModeAsync, GrabModeAsync);
        XSync(display, False);
        puts("ready");
        fflush(stdout);
        alarm(40);
        getchar();
    } else {
        Window target = strtoul(argv[1], NULL, 10);
        if (!target) return 3;
        XEvent event = {0};
        event.xclient.type = ClientMessage;
        event.xclient.window = target;
        event.xclient.message_type = XInternAtom(display, "WM_PROTOCOLS", False);
        event.xclient.format = 32;
        event.xclient.data.l[0] = XInternAtom(display, "WM_DELETE_WINDOW", False);
        event.xclient.data.l[1] = CurrentTime;
        if (!XSendEvent(display, target, False, NoEventMask, &event)) return 4;
    }
    XCloseDisplay(display);
    return 0;
}
