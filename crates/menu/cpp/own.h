// What of the menu is the port's own (src/own.rs gives it), and what is worked out of it: its name, colours and drawings, the
// languages its game has and its words.
#pragma once

#include <cstddef>
#include <cstdint>
#include <string>

#include "menu/menu.h"
#include "menu/words.h"

extern "C" {
struct wii_menu_disc {
    float radius;
    uint32_t colour;
};
struct wii_menu_language {
    const char *setting;  // its value in the settings file
    int words;            // rmenu::Lang, or -1: the menu has no words in it
};
struct wii_menu_own {
    const char *id, *title, *version, *releases;  // `version`, after the id at the foot; `releases`, a page
    const unsigned char *icon;                    // a PNG
    size_t icon_size;
    rmenu::Colours colours;
    const wii_menu_disc *backdrop;  // round the lower right corner, the first at the back
    size_t discs;
    const wii_menu_language *languages;
    size_t language_count;
    const rmenu::Phrase *words;  // beside those every port has
    size_t word_count;
};
}

const wii_menu_own &Own();
rmenu::Lang GameLanguage(const std::string &settings);  // as the settings file says, else the system's
rmenu::Look GameLook(rmenu::Lang lang);                 // it adds the port's words too, in that language
void AddCommonWords();                                  // words.cpp
