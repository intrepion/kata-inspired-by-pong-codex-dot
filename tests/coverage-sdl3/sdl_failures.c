/* Coverage-only link fixture for the four fallible SDL calls made by this app.
 * The regular executable never links this file. */
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

typedef struct SDL_Window SDL_Window;
typedef struct SDL_Renderer SDL_Renderer;
typedef struct SDL_Surface SDL_Surface;
typedef struct SDL_Rect SDL_Rect;
typedef struct SDL_FRect SDL_FRect;
extern bool SDL_SetError(const char *format, ...);
extern SDL_Window *__real_SDL_CreateWindowWithProperties(uint32_t props);
extern bool __real_SDL_RenderFillRect(SDL_Renderer *renderer, const SDL_FRect *rect);
extern SDL_Surface *__real_SDL_RenderReadPixels(SDL_Renderer *renderer, const SDL_Rect *rect);
extern SDL_Surface *__real_SDL_ConvertSurface(SDL_Surface *surface, uint32_t format);

static SDL_Surface *readback;
static bool reject(const char *name) {
    const char *selected = getenv("PONG_TEST_SDL_FAILURE");
    if (!selected || strcmp(selected, name) != 0)
        return false;
    SDL_SetError("Pong SDL test fixture: %s", name);
    return true;
}

SDL_Window *__wrap_SDL_CreateWindowWithProperties(uint32_t props) {
    if (reject("window")) return NULL;
    return __real_SDL_CreateWindowWithProperties(props);
}
bool __wrap_SDL_RenderFillRect(SDL_Renderer *renderer, const SDL_FRect *rect) {
    if (reject("rectangle")) return false;
    return __real_SDL_RenderFillRect(renderer, rect);
}
SDL_Surface *__wrap_SDL_RenderReadPixels(SDL_Renderer *renderer, const SDL_Rect *rect) {
    if (reject("readback")) return NULL;
    readback = __real_SDL_RenderReadPixels(renderer, rect);
    return readback;
}
SDL_Surface *__wrap_SDL_ConvertSurface(SDL_Surface *surface, uint32_t format) {
    if (surface && surface == readback && reject("convert")) return NULL;
    return __real_SDL_ConvertSurface(surface, format);
}
