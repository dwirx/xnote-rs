#ifndef XNOTE_SHIM_RICHEDIT_H
#define XNOTE_SHIM_RICHEDIT_H
#include <windows.h>
#define EM_SETSEL 0x00B1
#define EM_SETEVENTMASK (WM_USER + 69)
#define EM_SETCHARFORMAT (WM_USER + 68)
#define SCF_SELECTION 0x0001
#define SCF_ALL 0x0004
#define CFM_COLOR 0x40000000
typedef struct {
    UINT cbSize;
    DWORD dwMask;
    DWORD dwEffects;
    LONG yHeight;
    LONG yOffset;
    COLORREF crTextColor;
} CHARFORMAT2;
#endif
