# Changelog

## 1.3.0

### Added
- Drag tab titles to reorder them. An insertion marker shows the drop position; the tab bar scrolls near its edges, and Escape cancels the drag.
- Use **Move Left** or **Move Right** in the tab context menu to reorder without dragging.
- Reordering keeps the active document and unsaved edits intact. The session restores the new order of tabs backed by files.

## 1.2.0

### Added
- Find and Replace can stop at the document edge instead of wrapping. The Replace dialog can search upward as well as downward.
- `Ctrl+G` accepts `line:column` (for example, `42:7`). Plain line numbers still jump to the start of the requested line.

### Performance
- Find Next/Previous read the rope buffer directly without copying the entire document. Replace looks for the following match only once.
- Mouse hit-testing uses binary search to find the caret position in a long line instead of scanning all preceding columns.
- Rendering, wrapping, and hit-testing read line characters directly from the rope buffer, avoiding a temporary string per line.

### Fixed
- Replace respects Whole word and no longer skips an occurrence after finding or replacing a match.
- `Ctrl+G` now lands on the requested line rather than the preceding one, and scrolls the caret into view when word wrap is off.
- Saving UTF-16 preserves CRLF line endings and leading `U+FEFF` characters that are part of the document.
- Loading large files in chunks no longer splits CRLF or UTF-16 surrogate pairs at chunk boundaries.