/* Shim for the original notepad.h: only LanguageType (copied verbatim) is needed. */
#ifndef XNOTE_SHIM_NOTEPAD_H
#define XNOTE_SHIM_NOTEPAD_H
#include <windows.h>
#include <tchar.h>
typedef enum {
    LANG_NONE = 0,
    LANG_C,
    LANG_CPP,
    LANG_JAVA,
    LANG_JAVASCRIPT,
    LANG_TYPESCRIPT,
    LANG_PYTHON,
    LANG_GO,
    LANG_RUST,
    LANG_HTML,
    LANG_CSS,
    LANG_JSON,
    LANG_XML,
    LANG_YAML,
    LANG_SQL,
    LANG_PHP,
    LANG_RUBY,
    LANG_SHELL,
    LANG_BATCH,
    LANG_POWERSHELL,
    LANG_MARKDOWN,
    LANG_COUNT
} LanguageType;
#endif
