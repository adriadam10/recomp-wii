// A newer version of the program, under Play, and the switch that stops looking for it: recomp-menu's rows over the work of
// Rust's part (src/update.rs).
#include "update.h"

#include <SDL3/SDL.h>

#include "own.h"
#include "menu/ini.h"
#include "menu/update_rows.h"

extern "C" {
int wii_menu_update_state(char *version, char *error, size_t size, float *done, bool *writable);
void wii_menu_update_download();
void wii_menu_update_install();
}

std::vector<rmenu::Row> UpdateRows(rmenu::Menu &menu) {
    char version[512] = "", error[sizeof version] = "";
    rmenu::UpdateState state;
    state.step = static_cast<rmenu::UpdateState::Step>(wii_menu_update_state(version, error, sizeof version, &state.done, &state.installable));
    state.version = version, state.error = error;
    const auto page = [] { SDL_OpenURL(Own().releases); };
    return rmenu::UpdateRows(menu, state, {[] { wii_menu_update_download(); }, [] { wii_menu_update_install(); }, page, ""});
}

rmenu::Row UpdateSwitch(const std::string &settings) {
    return rmenu::UpdateSwitch(rmenu::Ini(settings).Get("check_updates", "1") != "0",
                               [settings](int on) { rmenu::Ini(settings).Set("check_updates", on ? "1" : "0"); });
}
