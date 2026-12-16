// Hosted-only probe of the production Objective-C bridge; no OS input injection.
#include <assert.h>
#include <pthread.h>
#include <string.h>
#include "../../experiments/softbuffer/src/appkit_host.m"

static void *attempt_off_main(void *unused) {
    (void)unused;
    return pong_host_new();
}

static PongHostEvent key(void *handle, NSWindow *window, unsigned code,
                         BOOL down, BOOL repeat, NSEventModifierFlags flags) {
    NSEvent *event = [NSEvent keyEventWithType:down ? NSEventTypeKeyDown : NSEventTypeKeyUp
        location:NSZeroPoint modifierFlags:flags
        timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:window.windowNumber
        context:nil characters:@"" charactersIgnoringModifiers:@""
        isARepeat:repeat keyCode:code];
    assert(event != nil);
    [NSApp postEvent:event atStart:YES];
    PongHostEvent result;
    pong_host_poll(handle, 0.02, &result);
    return result;
}

static void *free_off_main(void *handle) {
    pong_host_free(handle);
    return NULL;
}

int main(int argc, const char **argv) {
    if (argc == 2 && strcmp(argv[1], "--off-main-teardown") == 0) {
        void *handle = pong_host_new();
        assert(handle != NULL);
        pthread_t worker;
        assert(pthread_create(&worker, NULL, free_off_main, handle) == 0);
        pthread_join(worker, NULL);
        return 2; // The bridge must reject off-thread teardown, not return.
    }
    @autoreleasepool {
        pthread_t worker;
        void *rejected = NULL;
        assert(pthread_create(&worker, NULL, attempt_off_main, NULL) == 0);
        assert(pthread_join(worker, &rejected) == 0);
        assert(rejected == NULL);
        void *handle = pong_host_new();
        assert(handle != NULL);
        PongSoftbufferHost *host = (__bridge PongSoftbufferHost *)handle;
        NSWindow *window = host.window;
        pong_host_title(handle, "Softbuffer isolated bridge fixture");
        assert([window.title isEqualToString:@"Softbuffer isolated bridge fixture"]);
        assert(pong_host_view(handle) == (__bridge void *)window.contentView);
        uint32_t w = 0, h = 0;
        double scale = 0;
        pong_host_metrics(handle, &w, &h, &scale);
        assert(w > 0 && h > 0 && scale > 0);
        PongHostEvent status;
        for (unsigned i = 0; i < 30; ++i) {
            pong_host_poll(handle, 0.02, &status);
            if (status.focused) break;
        }
        assert(status.focused);
        for (unsigned i = 0; i < 30; ++i) {
            pong_host_poll(handle, 0.002, &status);
            if (status.action == 0) break;
        }
        assert(status.action == 0 && status.focused);

        const unsigned scan[] = {13, 126, 1, 125, 49, 15, 53};
        for (unsigned i = 0; i < sizeof(scan) / sizeof(*scan); ++i) {
            const PongHostEvent press = key(handle, window, scan[i], YES, i == 0, 0);
            const PongHostEvent release = key(handle, window, scan[i], NO, NO, 0);
            assert(press.action == 1 && press.key == i + 1 && press.repeat == (i == 0));
            assert(release.action == 2 && release.key == i + 1 && !release.repeat);
        }
        assert(key(handle, window, 0, YES, NO, 0).action == 4);
        assert(key(handle, window, 13, YES, NO, NSEventModifierFlagCommand).action == 4);
        assert(key(handle, window, 13, NO, NO, NSEventModifierFlagControl).key == 1);
        assert(key(handle, window, 49, NO, NO, NSEventModifierFlagControl).action == 4);
        assert(key(handle, window, 0, NO, NO, NSEventModifierFlagCommand).action == 4);
        NSWindow *other = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 200, 100)
             styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
        other.releasedWhenClosed = NO;
        [other orderFront:nil];
        assert(key(handle, other, 13, YES, NO, 0).action == 4);
        [other makeKeyAndOrderFront:nil];
        BOOL saw_blur = NO;
        for (unsigned i = 0; i < 30; ++i) {
            pong_host_poll(handle, 0.02, &status);
            saw_blur |= status.lost_focus != 0;
            if (!status.focused && saw_blur) break;
        }
        assert(!status.focused && saw_blur);
        assert(key(handle, window, 13, YES, NO, 0).action == 4);
        [other close];
        [window performClose:nil];
        pong_host_poll(handle, 0.02, &status);
        assert(status.action == 3);
        pong_host_free(handle);
    }
    puts("Objective-C AppKit bridge verified mappings, modifiers, focus, close and retained view metrics.");
    return 0;
}
