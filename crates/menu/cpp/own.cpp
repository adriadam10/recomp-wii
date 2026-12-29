#include "own.h"

#include <SDL3/SDL.h>

#include "menu/ini.h"

static wii_menu_own own;

const wii_menu_own &Own() { return own; }

// Before anything else here, once. What it points at stays for as long as the program runs.
extern "C" void wii_menu_set(const wii_menu_own *given) {
    own = *given;
    AddCommonWords();
    rmenu::AddPhrases(own.words, own.word_count);
}

rmenu::Lang GameLanguage(const std::string &settings) {
    const std::string chosen = rmenu::Ini(settings).Get("language", "0");
    for (size_t i = 0; i < own.language_count; i++)
        if (own.languages[i].words >= 0 && chosen == own.languages[i].setting) return static_cast<rmenu::Lang>(own.languages[i].words);
    int count = 0;
    SDL_Locale **locales = SDL_GetPreferredLocales(&count);
    const rmenu::Lang lang = locales && count > 0 ? rmenu::LangFromCode(locales[0]->language) : rmenu::Lang::En;
    SDL_free(locales);
    return lang;
}

// The first language the player's system prefers ("es"), empty if it does not say: Windows has no LANG.
extern "C" void wii_menu_system_language(char *code, size_t size) {
    int count = 0;
    SDL_Locale **locales = SDL_GetPreferredLocales(&count);
    SDL_strlcpy(code, locales && count > 0 ? locales[0]->language : "", size);
    SDL_free(locales);
}

rmenu::Look GameLook(rmenu::Lang lang) {
    rmenu::SetLang(lang);
    rmenu::Look l;
    l.title = own.title, l.subtitle = rmenu::T("Recompiled for PC");
    l.version = std::string(own.id) + " " + own.version;
    l.colours = own.colours;
    l.backdrop = [](kit::Ui &u) {
        for (size_t i = 0; i < own.discs; i++) u.Disc(u.W() + 40, u.H() + 60, own.backdrop[i].radius, own.backdrop[i].colour);
    };
    return l;
}
