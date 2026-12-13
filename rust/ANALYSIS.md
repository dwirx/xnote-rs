# rust-anything analysis

Output of `rust-anything@5.3.1 analyze` on a temporary copy of the original C sources (dwirx/xnote @ 2914779), kept verbatim. See DECISIONS.md for why the port is a full rewrite rather than the suggested unit-by-unit C-ABI bridge.

---

# Rust migration plan: src-copy (C)

1 package, 16 source files (9268 lines), 0 test files, 0 UI files, grouped into 10 units.

| Ready | Caution | Blocked | Keep in source language |
| ---: | ---: | ---: | ---: |
| 2 | 7 | 0 | 1 |

> 6 files had parse errors: units that hold one have partial results, and are marked caution unless they were already blocked or kept.

## Start here

Best first ports: safe to port (readiness) and worth porting (loops and string work, tests, size).

| # | Unit | Lines | Priority | Readiness | Tests | Bridge | Main risks |
| ---: | --- | ---: | ---: | ---: | ---: | --- | --- |
| 1 | `src/edit_ops.c` | 279 | 42 | 58 | 0 | C ABI | Pointers and manual memory (15); Integer width and overflow (70); Division and modulo (1) |
| 2 | `src/settings.c` | 236 | 42 | 42 | 0 | C ABI | Pointers and manual memory (47); String offsets and slicing (9); Integer width and overflow (5) |
| 3 | `src/line_numbers.c` | 389 | 38 | 52 | 0 | C ABI | Pointers and manual memory (21); Integer width and overflow (20); Null references (18) |
| 4 | `src/json_format.c` | 5182 | 10 | 0 | 0 | C ABI | Pointers and manual memory (395); String offsets and slicing (27); Integer width and overflow (137) |

### `src/edit_ops.c`

279 lines in 1 file, wave 2, priority 42, readiness 58, bridge **C ABI**.

- 1 system libraries dependency not in the crate table: check it by hand.
- Imports `src/json_format.c`: port it first, or port them together.
- No tests found: write characterization tests against the original code first.
- Pointers and manual memory x15: `src/edit_ops.c:48`, `src/edit_ops.c:51`, `src/edit_ops.c:60`
- Integer width and overflow x70: `src/edit_ops.c:43`, `src/edit_ops.c:44`, `src/edit_ops.c:45`
- Division and modulo x1: `src/edit_ops.c:380`

### `src/settings.c`

236 lines in 1 file, wave 2, priority 42, readiness 42, bridge **C ABI**.

- 1 system libraries dependency not in the crate table: check it by hand.
- Imports `src/json_format.c`: port it first, or port them together.
- No tests found: write characterization tests against the original code first.
- Status caution: listed under start here only because fewer than three units are ready. Read its risks before you pick it.
- Pointers and manual memory x47: `src/settings.c:25`, `src/settings.c:35`, `src/settings.c:45`
- String offsets and slicing x9: `src/settings.c:61`, `src/settings.c:62`, `src/settings.c:64`
- Integer width and overflow x5: `src/settings.c:40`, `src/settings.c:52`, `src/settings.c:53`
- Null references x5: `src/settings.c:26`, `src/settings.c:28`, `src/settings.c:176`

### `src/line_numbers.c`

389 lines in 1 file, wave 2, priority 38, readiness 52, bridge **C ABI**.

- 1 parse error: results for this unit are partial.
- Imports `src/json_format.c`: port it first, or port them together.
- No tests found: write characterization tests against the original code first.
- Status caution: listed under start here only because fewer than three units are ready. Read its risks before you pick it.
- Pointers and manual memory x21: `src/line_numbers.c:50`, `src/line_numbers.c:112`, `src/line_numbers.c:117`
- Integer width and overflow x20: `src/line_numbers.c:78`, `src/line_numbers.c:97`, `src/line_numbers.c:133`
- Null references x18: `src/line_numbers.c:18`, `src/line_numbers.c:43`, `src/line_numbers.c:44`
- Division and modulo x1: `src/line_numbers.c:198`

### `src/json_format.c`

5182 lines in 7 files, wave 1, priority 10, readiness 0, bridge **C ABI**.

- 2 parse errors: results for this unit are partial.
- 7 system libraries dependencies not in the crate table: check them by hand.
- One unit with `src/multi_cursor.c`, `src/notepad.h`, `src/session.c`, `src/syntax.c`, `src/theme.c`, `src/vim_mode.c`: they import each other, so they are ported together.
- Imports `src/resource.h`: port it first, or port them together.
- No tests found: write characterization tests against the original code first.
- Status caution: listed under start here only because fewer than three units are ready. Read its risks before you pick it.
- Pointers and manual memory x395: `src/json_format.c:16`, `src/json_format.c:26`, `src/json_format.c:32`
- String offsets and slicing x27: `src/session.c:224`, `src/session.c:233`, `src/session.c:242`
- Integer width and overflow x137: `src/json_format.c:44`, `src/json_format.c:99`, `src/json_format.c:121`
- Null references x85: `src/json_format.c:109`, `src/json_format.c:202`, `src/json_format.c:209`
- Division and modulo x24: `src/vim_mode.c:585`, `src/vim_mode.c:588`, `src/vim_mode.c:607`

## Why these picks, and what is left to decide

- `src/edit_ops.c`: Pick 1 of 4: priority 42, readiness 58, 279 lines, status ready.
  - Ties with `src/settings.c` on priority; it comes first by its higher readiness. If the user needs `src/settings.c` sooner, take that one first.
  - No Rust crate is known for `<richedit.h>`: find one, or port it first.
  - 17 of 18 exports cannot cross the bridge as declared: `bridge` keeps them in the original and says why.
  - Look at `src/edit_ops.c:48`, `src/edit_ops.c:51`, `src/edit_ops.c:60`.
- `src/settings.c`: Pick 2 of 4: priority 42, readiness 42, 236 lines, status caution.
  - Status caution: read its risks before you pick it.
  - No Rust crate is known for `<shlobj.h>`: find one, or port it first.
  - 10 of 11 exports cannot cross the bridge as declared: `bridge` keeps them in the original and says why.
  - Look at `src/settings.c:25`, `src/settings.c:35`, `src/settings.c:45`, `src/settings.c:61`, `src/settings.c:62`.
- `src/line_numbers.c`: Pick 3 of 4: priority 38, readiness 52, 389 lines, status caution.
  - Status caution: read its risks before you pick it.
  - 8 of 9 exports cannot cross the bridge as declared: `bridge` keeps them in the original and says why.
  - Parse errors in `src/line_numbers.c`: its export list may be incomplete.
  - Look at `src/line_numbers.c`, `src/line_numbers.c:50`, `src/line_numbers.c:112`, `src/line_numbers.c:117`.
- `src/json_format.c`: Pick 4 of 4: priority 10, readiness 0, 5182 lines, status caution, and takes in `src/multi_cursor.c`, `src/notepad.h`, `src/session.c`, `src/syntax.c`, `src/theme.c`, `src/vim_mode.c` that it imports in a cycle.
  - Status caution: read its risks before you pick it.
  - No Rust crate is known for `<commctrl.h>`, `<commdlg.h>`, `<richedit.h>`, `<shlobj.h>`, `<tchar.h>`, `<windows.h>`, `<windowsx.h>`: find one, or port them first.
  - 142 of 145 exports cannot cross the bridge as declared: `bridge` keeps them in the original and says why.
  - Parse errors in `src/notepad.h`, `src/vim_mode.c`: its export list may be incomplete.
  - Look at `src/notepad.h`, `src/vim_mode.c`, `src/json_format.c:16`, `src/json_format.c:26`, `src/json_format.c:32`.

## Order by package

Packages come after the workspace packages they use. Inside a package, port by wave: a unit's imports are in earlier waves.

### 1. src-copy (`.`, portable, 0 test files)

| Wave | Unit | Status | Lines | Readiness | Bridge | Main risks |
| ---: | --- | --- | ---: | ---: | --- | --- |
| 0 | `src/resource.h` | ready | 108 | 96 | C ABI | - |
| 1 | `src/json_format.c` | caution | 5182 | 0 | C ABI | Pointers and manual memory (395); String offsets and slicing (27) |
| 2 | `src/dragdrop.c` | caution | 141 | 68 | C ABI | Pointers and manual memory (9); Null references (9) |
| 2 | `src/statusbar.c` | caution | 195 | 64 | C ABI | Pointers and manual memory (10); Integer width and overflow (25) |
| 2 | `src/edit_ops.c` | ready | 279 | 58 | C ABI | Pointers and manual memory (15); Integer width and overflow (70) |
| 2 | `src/line_numbers.c` | caution | 389 | 52 | C ABI | Pointers and manual memory (21); Integer width and overflow (20) |
| 2 | `src/dialogs.c` | caution | 386 | 46 | C ABI | Pointers and manual memory (20); Integer width and overflow (22) |
| 2 | `src/settings.c` | caution | 236 | 42 | C ABI | Pointers and manual memory (47); String offsets and slicing (9) |
| 2 | `src/file_ops.c` | keep | 996 | 2 | C ABI | Pointers and manual memory (71); Platform-specific C (asm, volatile, bitfields, packing) (7) |
| 2 | `src/main.c` | caution | 1356 | 1 | C ABI | Pointers and manual memory (82); Null references (54) |

## system libraries dependencies

| Package | Units | Rust | Fit | Note |
| --- | ---: | --- | --- | --- |
| `<richedit.h>` | 4 | ? | unknown |  |
| `<shellapi.h>` | 2 | ? | unknown |  |
| `<shlobj.h>` | 2 | ? | unknown |  |
| `<windowsx.h>` | 2 | ? | unknown |  |
| `<commctrl.h>` | 1 | ? | unknown |  |
| `<commdlg.h>` | 1 | ? | unknown |  |
| `<shlwapi.h>` | 1 | ? | unknown |  |
| `<tchar.h>` | 1 | ? | unknown |  |
| `<windows.h>` | 1 | ? | unknown |  |

## Risk guide

- **String offsets and slicing** (High): Rust slices strings at UTF-8 byte offsets that fall on character boundaries. Convert offsets from the source's indexing units as needed and test with non-ASCII text.
- **Integer width and overflow** (Medium): Python ints never overflow; C, Go and Java ints wrap or are undefined on overflow. Pick i64, i128 or a bignum crate deliberately, and use wrapping_* where the source wraps.
- **Division and modulo** (Medium): C integer `/` and `%` truncate toward zero and the remainder takes the sign of the dividend, like Rust: do not add a floor correction or switch to `div_euclid`, each changes some results when an operand is negative. Integer division by zero and `INT_MIN / -1` (also `INT_MIN % -1`) are undefined behavior in C, and Rust panics on them: check the divisor first, or use `checked_div` and `checked_rem`. A `short` or `char` divides as `int`: widen it first.
- **Pointers and manual memory** (High): Pointer arithmetic and manual memory become slices, indices and owned types. Code that exposes pointers across the boundary needs `unsafe`, isolated and explained.
- **Null references** (Medium): Any reference may be null in the source: decide per parameter whether it is `Option` and what null means, instead of mapping every value to `Option`.
- **Platform-specific C (asm, volatile, bitfields, packing)** (High): This C depends on its target: register access, memory layout, the compiler's type sizes or its assembly. A recording on this machine says nothing about the target, and battle-tested driver or firmware code gains little from a rewrite: keep it in C and port the portable logic around it.
