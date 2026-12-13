#ifndef XNOTE_SHIM_TCHAR_H
#define XNOTE_SHIM_TCHAR_H
#include <wchar.h>
#define _tcsrchr wcsrchr
#define _tcsicmp wcscasecmp
#define _tcslen wcslen
#define _tcscpy wcscpy
#define _tcscmp wcscmp
#endif
