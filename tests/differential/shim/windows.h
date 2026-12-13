/* Minimal Win32 shim so the original pure-logic C files compile on Linux for the
 * differential test. Only what json_format.c and syntax.c touch is declared. */
#ifndef XNOTE_SHIM_WINDOWS_H
#define XNOTE_SHIM_WINDOWS_H
#include <stddef.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>
#include <wctype.h>
#include <stdio.h>

typedef int BOOL;
#define TRUE 1
#define FALSE 0
typedef wchar_t WCHAR;
typedef WCHAR TCHAR;
typedef const WCHAR* LPCWSTR;
typedef unsigned int DWORD;
typedef unsigned int UINT;
typedef unsigned int COLORREF;
typedef unsigned short WORD;
typedef unsigned char BYTE;
typedef long LONG;
typedef void* HWND;
typedef void* HANDLE;
typedef void* HINSTANCE;
typedef void* HFONT;
typedef void* HBRUSH;
typedef void* HDC;
typedef unsigned long WPARAM;
typedef long LPARAM;
typedef long LRESULT;
#define TEXT(x) L##x
#define _T(x) L##x
#define RGB(r, g, b) ((COLORREF)(((BYTE)(r) | ((WORD)((BYTE)(g)) << 8)) | (((DWORD)(BYTE)(b)) << 16)))
#define HEAP_ZERO_MEMORY 0x8
#define ZeroMemory(p, n) memset((p), 0, (n))
#define WM_SETREDRAW 0x000B
#define WM_USER 0x0400

HANDLE GetProcessHeap(void);
void* HeapAlloc(HANDLE heap, DWORD flags, size_t bytes);
void* HeapReAlloc(HANDLE heap, DWORD flags, void* mem, size_t bytes);
BOOL HeapFree(HANDLE heap, DWORD flags, void* mem);
LRESULT SendMessage(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp);
#define SendMessageW SendMessage
int GetWindowTextLengthW(HWND hwnd);
int GetWindowTextW(HWND hwnd, WCHAR* buf, int max);

/* Message boxes and window text: only the editor-integration helpers use these. */
#define MB_OK 0x0
#define MB_YESNO 0x4
#define MB_ICONERROR 0x10
#define MB_ICONWARNING 0x30
#define MB_ICONINFORMATION 0x40
#define IDYES 6
int MessageBoxW(HWND hwnd, const WCHAR* text, const WCHAR* caption, UINT type);
HWND GetParent(HWND hwnd);
BOOL SetWindowTextW(HWND hwnd, const WCHAR* text);
BOOL InvalidateRect(HWND hwnd, const void* rect, BOOL erase);

/* MSVC CRT names used by the originals. */
#define _wtof(s) wcstod((s), NULL)
#define wcscpy_s(dst, n, src) (wcsncpy((dst), (src), (n) - 1), (dst)[(n) - 1] = 0)
#endif
