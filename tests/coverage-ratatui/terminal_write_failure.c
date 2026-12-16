#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <limits.h>
#include <string.h>
#include <sys/syscall.h>
#include <unistd.h>

/* Used only for one report subprocess and one write to its own private PTY. */
ssize_t write(int fd, const void *data, size_t len) {
    static int injected;
    static ssize_t (*real_write)(int, const void *, size_t);
    if (real_write == NULL) real_write = dlsym(RTLD_NEXT, "write");
    const char *capture = getenv("PONG_RATATUI_TEST_FAIL_CAPTURE");
    if (capture != NULL && fd > STDERR_FILENO && !injected) {
        char target[PATH_MAX], fd_path[48];
        snprintf(fd_path, sizeof(fd_path), "/proc/self/fd/%d", fd);
        ssize_t count = readlink(fd_path, target, sizeof(target) - 1);
        if (count >= 0) {
            target[count] = '\0';
            if (strcmp(capture, target) == 0) {
                static const char marker[] = "Ratatui fixture rejected cell file output\n";
                injected = 1;
                syscall(SYS_write, STDERR_FILENO, marker, sizeof(marker) - 1);
                errno = EIO;
                return -1;
            }
        }
    }
    if (capture == NULL && fd == STDOUT_FILENO && !injected && memmem(data, len, "\033[>11u", 6)) {
        static const char marker[] = "Ratatui fixture rejected keyboard-mode output\n";
        injected = 1;
        syscall(SYS_write, STDERR_FILENO, marker, sizeof(marker) - 1);
        errno = EIO;
        return -1;
    }
    return real_write(fd, data, len);
}
