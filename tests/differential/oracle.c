/* Differential oracle: runs the ORIGINAL xnote C code (json_format.c, syntax.c)
 * on stdin and prints the result, so the Rust port can be compared byte for byte.
 *
 *   oracle json-pretty | json-min | hl:<language id>
 *
 * Text is exchanged as UTF-8 (BMP only; WCHAR is 32-bit here). */
#include <windows.h>
#include <richedit.h>
#include "notepad.h"
#include "json_format.h"
#include "syntax.h"
#include "theme.h"

/* g_bSyntaxHighlight is defined (TRUE) in syntax.c. */
static WCHAR* g_text;
static int g_len;
static char* g_tokens;
static int g_sel_start, g_sel_end;

HANDLE GetProcessHeap(void) { return (HANDLE)1; }
void* HeapAlloc(HANDLE h, DWORD flags, size_t n) { (void)h; return (flags & HEAP_ZERO_MEMORY) ? calloc(1, n ? n : 1) : malloc(n ? n : 1); }
void* HeapReAlloc(HANDLE h, DWORD flags, void* p, size_t n) { (void)h; (void)flags; return realloc(p, n); }
BOOL HeapFree(HANDLE h, DWORD flags, void* p) { (void)h; (void)flags; free(p); return TRUE; }
int GetWindowTextLengthW(HWND h) { (void)h; return g_len; }
int GetWindowTextW(HWND h, WCHAR* buf, int max) {
    (void)h;
    int n = g_len < max - 1 ? g_len : max - 1;
    memcpy(buf, g_text, n * sizeof(WCHAR));
    buf[n] = 0;
    return n;
}

int MessageBoxW(HWND h, const WCHAR* t, const WCHAR* c, UINT u) { (void)h; (void)t; (void)c; (void)u; return IDYES; }
HWND GetParent(HWND h) { return h; }
BOOL InvalidateRect(HWND h, const void* r, BOOL e) { (void)h; (void)r; (void)e; return TRUE; }
BOOL SetWindowTextW(HWND h, const WCHAR* t) { (void)h; (void)t; return TRUE; }

static char color_code(COLORREF c) {
    switch (c) {
        case 1: return 'K';
        case 2: return 'S';
        case 3: return 'C';
        case 4: return 'N';
        case 5: return 'P';
        default: return '.';
    }
}

LRESULT SendMessage(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    (void)h;
    if (msg == EM_SETSEL) {
        g_sel_start = (int)wp;
        g_sel_end = (int)lp;
    } else if (msg == EM_SETCHARFORMAT && g_tokens) {
        const CHARFORMAT2* cf = (const CHARFORMAT2*)lp;
        int a = g_sel_start, b = g_sel_end;
        if (wp == SCF_ALL) { a = 0; b = g_len; }
        if (b < 0 || b > g_len) b = g_len;
        if (a < 0) a = 0;
        for (int i = a; i < b; i++) g_tokens[i] = color_code(cf->crTextColor);
    }
    return 0;
}

static ThemeColors g_colors;
const ThemeColors* GetThemeColors(void) {
    g_colors.crForeground = 0;
    g_colors.crKeyword = 1;
    g_colors.crString = 2;
    g_colors.crComment = 3;
    g_colors.crNumber = 4;
    g_colors.crPreprocessor = 5;
    g_colors.crFunction = 6;
    g_colors.crType = 7;
    g_colors.crOperator = 8;
    return &g_colors;
}

static WCHAR* decode_utf8(const unsigned char* s, size_t n, int* out_len) {
    WCHAR* w = calloc(n + 1, sizeof(WCHAR));
    int k = 0;
    for (size_t i = 0; i < n;) {
        unsigned c = s[i];
        unsigned cp; int extra;
        if (c < 0x80) { cp = c; extra = 0; }
        else if ((c >> 5) == 6) { cp = c & 0x1F; extra = 1; }
        else if ((c >> 4) == 14) { cp = c & 0x0F; extra = 2; }
        else { cp = c & 0x07; extra = 3; }
        i++;
        for (int j = 0; j < extra && i < n; j++, i++) cp = (cp << 6) | (s[i] & 0x3F);
        w[k++] = (WCHAR)cp;
    }
    *out_len = k;
    return w;
}

static void put_utf8(const WCHAR* w) {
    for (; *w; w++) {
        unsigned cp = (unsigned)*w;
        if (cp < 0x80) putchar((int)cp);
        else if (cp < 0x800) { putchar(0xC0 | (cp >> 6)); putchar(0x80 | (cp & 0x3F)); }
        else if (cp < 0x10000) { putchar(0xE0 | (cp >> 12)); putchar(0x80 | ((cp >> 6) & 0x3F)); putchar(0x80 | (cp & 0x3F)); }
        else { putchar(0xF0 | (cp >> 18)); putchar(0x80 | ((cp >> 12) & 0x3F)); putchar(0x80 | ((cp >> 6) & 0x3F)); putchar(0x80 | (cp & 0x3F)); }
    }
}

int main(int argc, char** argv) {
    if (argc < 2) return 2;
    size_t cap = 1 << 16, n = 0;
    unsigned char* buf = malloc(cap);
    size_t r;
    while ((r = fread(buf + n, 1, cap - n, stdin)) > 0) {
        n += r;
        if (n == cap) buf = realloc(buf, cap *= 2);
    }
    g_text = decode_utf8(buf, n, &g_len);
    if (strcmp(argv[1], "json-pretty") == 0 || strcmp(argv[1], "json-min") == 0) {
        BOOL ok = FALSE;
        WCHAR err[256] = {0};
        WCHAR* out = strcmp(argv[1], "json-pretty") == 0 ? JsonPrettyPrint(g_text, 4, &ok, err, 256)
                                                         : JsonMinifyString(g_text, &ok, err, 256);
        if (ok && out) { fputs("OK\n", stdout); put_utf8(out); }
        else { fputs("ERR\n", stdout); put_utf8(err); }
        return 0;
    }
    if (strncmp(argv[1], "hl:", 3) == 0) {
        int lang = atoi(argv[1] + 3);
        g_tokens = malloc(g_len + 1);
        memset(g_tokens, '.', g_len);
        g_tokens[g_len] = 0;
        ApplySyntaxHighlighting((HWND)1, (LanguageType)lang);
        fputs(g_tokens, stdout);
        return 0;
    }
    return 2;
}
