// Compiled instead of the normal host object only for isolated CI coverage.
// The test build includes the unmodified host source; the packaged build is unaffected.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define pong_host_poll pong_host_real_poll
#define pong_host_metrics pong_host_real_metrics
#include PONG_COVERAGE_HOST_SOURCE
#undef pong_host_poll
#undef pong_host_metrics

static unsigned draws;
static BOOL inserted_zero;
static BOOL requested_exit;
static BOOL sent_early;
static BOOL saw_early_return;

static BOOL fixture_is_escape(void) {
    const char *mode = getenv("PONG_APPKIT_WINDOW_COVERAGE");
    if (mode && strcmp(mode, "escape") == 0) return YES;
    if (mode && strcmp(mode, "close") == 0) return NO;
    abort();
}

void pong_host_metrics(void *host, uint32_t *width, uint32_t *height, double *scale) {
    pong_host_real_metrics(host, width, height, scale);
    if (draws++ == 0 && *width && *height) {
        *width = 0;
        inserted_zero = YES;
        fputs("AppKit fixture delivered one zero-width metrics response.\n", stderr);
    }
}

void pong_host_poll(void *ptr, double seconds, PongHostEvent *event) {
    PongSoftbufferHost *host = (__bridge PongSoftbufferHost *)ptr;
    @autoreleasepool {
        // App-owned queue only; no remote input or permission prompt.
        if (seconds > 0.004 && !sent_early) {
            NSEvent *wake = [NSEvent otherEventWithType:NSEventTypeApplicationDefined
                location:NSZeroPoint modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime
                windowNumber:host.window.windowNumber context:nil subtype:0 data1:0 data2:0];
            [NSApp postEvent:wake atStart:YES];
            sent_early = YES;
            pong_host_real_poll(ptr, seconds, event);
            if (event->action == 4) saw_early_return = YES;
            return;
        }
        if (draws >= 3 && inserted_zero && !requested_exit) {
            BOOL escape = fixture_is_escape();
            if (!escape || host.window.isKeyWindow) {
                if (escape) {
                    NSEvent *key = [NSEvent keyEventWithType:NSEventTypeKeyDown
                        location:NSZeroPoint modifierFlags:0
                        timestamp:NSProcessInfo.processInfo.systemUptime
                        windowNumber:host.window.windowNumber context:nil
                        characters:@"\033" charactersIgnoringModifiers:@"\033"
                        isARepeat:NO keyCode:53];
                    [NSApp postEvent:key atStart:YES];
                } else {
                    [host.window performClose:nil];
                }
                requested_exit = YES;
            }
        }
        pong_host_real_poll(ptr, seconds, event);
        if (requested_exit && saw_early_return &&
            (event->action == 3 || (event->action == 1 && event->key == 7))) {
            fprintf(stderr, "AppKit fixture observed native %s event.\n",
                    event->action == 3 ? "close" : "Escape");
        }
    }
}
