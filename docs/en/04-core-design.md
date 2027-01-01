# 04. Detailed design of the core (text, undo / redo, loading, saving, startup)

[English](04-core-design.md) | [日本語](../04-core-design.md)

> This is an English translation of the Japanese document [../04-core-design.md](../04-core-design.md). If the two differ, the Japanese version is correct (ADR-0073).

This document defines the central parts of v0.1 (ADR-0020): how text is held, editing and undo / redo, loading and saving, recovery from crashes, and startup and exit. The top priority is that no failure breaks the original file, and that the content is never changed silently when saving is not possible (NFR-1xx).

Status legend: **Confirmed** / **Proposed** / **Not started**. Items in this document are **Proposed** unless stated otherwise. Items decided in an ADR are marked "Confirmed" with the ADR as grounds. Values to be measured and reviewed with the M1 prototype are marked "(review at M1)".

## 1. How text is held (evo-text)

### 1.1 Text

| Item | Design |
|---|---|
| Container | A ropey 1.6 rope, wrapped in the evo-text type `Text`; ropey's types are not exposed (in preparation for a switch to 2.0) |
| Internal encoding | UTF-8. The approach of keeping the original encoding is not taken (confirmed, ADR-0039) |
| Line endings | **Not normalized**. Files with a mix of CRLF, LF and CR are kept as the bytes read. Line splitting uses ropey's `cr_lines` to treat CRLF as one line ending. ropey's default feature `unicode_lines` also counts U+000B, U+000C, U+0085, U+2028 and U+2029 as line endings, so it is turned off; only CR, LF and CRLF are line endings (05 §4.4) |
| Line endings for new input | Use the most common line ending in the file. For new files it is set in the settings; the default is CRLF on Windows and LF on other OSes (ADR-0022, ADR-0066). The rules for files without line endings and for ties are in §8.5 (confirmed, ADR-0036) |
| Final newline | Whether there is one is recorded, and saving never adds or removes it on its own |

Line endings are not normalized so that the bytes of lines that were not edited always match before and after saving. This also keeps untouched lines from looking changed when taking in differences (FR-503) and in Git diffs.

### 1.2 Positions

| Kind | Use |
|---|---|
| Byte position (UTF-8) | The internal source of truth. Always on a character boundary |
| Character position | Exchange with ropey |
| Line and column (columns counted in graphemes) | Display to the user, jumps |
| UTF-16 position | Exchange with LSP |
| Display column | Computed by evo-layout with the measurement trait. The core does not hold it |

The cursor is always on a grapheme boundary. It is never placed in the middle of combining characters, variation selectors or emoji ZWJ sequences.

### 1.3 Change sets

Every edit is expressed as a change set (`ChangeSet`). A change set is a sequence of "retain / delete / insert" operations, and supports the following.

- Composition: combining consecutive changes into one (an undo group, replace all)
- Inversion: making the change set that reverses it, for undo
- Position mapping: moving positions of selections, search results, diagnostics and diffs to after the change
  - **Confirmed** (v0.5.1, ADR-0072). When mapping many positions (selections, search matches, diagnostics, Git changed lines, syntax colors), use a single entry point in evo-text. The entry point maps positions sorted from the front by walking them once together with the change's sequence of operations. The cost is proportional to "number of positions + number of operations". Unsorted positions are sorted before mapping. The result is the same as mapping them one by one (checked by property tests). Mapping a single position may use the existing function as before
- How it is held (v0.6.18. **Confirmed**, ADR-0098): the list of operations is shared, and the history and the "recent changes" (§1.4) make no copies of it. When there are 1,000 operations or more and they are scattered more finely than one per 512 bytes of text on average, the tree of the text is not fixed one by one but built again from the start. The result is the same (checked by property tests)

A change set carries its origin (user, AI, external agent, LSP, external file change). It is used for undo grouping, marking ranges changed by AI, and recording operations. v0.1 uses only user and external file change, but the type has it from the start (ADR-0043). Commands also carry an origin and a caller (key, palette, external, extension) (ADR-0045, 05 §3.1). The ID and type of `edit.apply`, the command that applies a change set from outside (it receives a change set and the version number it was based on, and refuses if the version is old), are reserved in v0.1 (ADR-0045).

### 1.4 Documents, views, version numbers, text snapshots

**Confirmed** (ADR-0035).

| Item | Design |
|---|---|
| Documents and views | `Document` (text, undo, save state, version number) and `View` (selection, scroll anchor, sticky column) are separated and each held by ID. When the same document is shown split, each view can have its own cursor. Undo is per document |
| Version number | A document has a monotonically increasing version number. It goes up by one on every edit that changes the text (undo / redo also raise it as edits; the number is never turned back) |
| Text snapshot | Jobs that read the text (save, swap, search, diff, and so on) receive, as an immutable snapshot of the text, **ropey's O(1) clone** (sharing the tree; `Text`'s clone) and its version number. No full copy of the text is made (ADR-0039) |
| Job results | Returned with the version number they were based on. If it is older than the current version number, the core maps positions through the change sets in between, or discards the result. Which one is decided per kind of job (§5, §6, §7) |
| Document role | **Proposed** (v0.4.1, ADR-0057). Special tabs are expressed with a single type for the document's "role". There are six roles: normal, diff view, project-wide search results, Git change list, commit message, and index content (the right side of the diff between HEAD and the index). Data for each role (kinds of diff lines, destinations of results, and so on) is held in the role. The titles of special tabs are held in one field regardless of role. Tabs added in v0.5 (LSP diagnostics, reference results, and so on) are also expressed by adding roles |
| Recent changes | **Confirmed** (v0.5.1, ADR-0072). A document keeps recent change sets in order to map the positions of results from background jobs (highlighting, language servers, and so on). Up to 64 entries, and up to 16 MB in total size (the sum of inserted and deleted strings). When either is exceeded, the oldest are discarded. However, the last one is always kept. Results that cannot be mapped because entries are missing are discarded and computed again (as before) |
| Document events | **Proposed** (v0.4.1, ADR-0057). There is one function for each of four moments: the document finished loading, the text changed, it was saved, it was closed. Each calls the features (search matches, re-comparison in diff views, Git changed lines and status, swap, syntax highlighting, long-line markers). Generic processing such as open, save and edit calls these four instead of calling each feature directly. The v0.5 LSP notifications (opened, changed, saved, closed) are also called from here |

### 1.5 How paths are compared (v0.4.1)

**Proposed** (ADR-0057).

- When the Core compares paths, it uses only the functions of one module: whether they are the same, whether one is under the other (including the same), and the relative form.
- On Windows, comparison ignores case; on other OSes, paths are compared as they are. Both compare by component (folder name) (`C:\a\b` is not above `C:\a\bc`).
- The strict check of whether two paths are the same file (volume and file ID. 06 §3.1) is done by evo-app and evo-platform as before.
- Paths are normalized when opening, so everyday behavior does not change. Paths that differ only in case are also treated as under the same folder (the same treatment as the trust check in 06 §6.6).
- In v0.5, conversion to and from LSP file URIs is added to this module.
- The rule is checked with the clippy settings (v0.6.11. **Confirmed**, ADR-0090). Using `Path::starts_with` as it is makes CI fail. It may be used only inside this module and where the rules of a component apply, such as Git exclude rules.
- `Path::strip_prefix`, which makes the relative form, follows the same rule (v0.6.12. **Confirmed**, ADR-0092). Paths inside a Git repository (separated by `/`) are made by one function in evo-vcs. evo-vcs does not depend on the Core, so that function holds the same rule as well.
- Paths that are entered (input fields, command arguments, the saved session and trust list) are made usable with the functions of the same module (decided in the v0.5 implementation). On Windows, a bare `E:` is taken as `E:\`, and `E:foo` (relative to the drive's current folder) as `E:\foo` (the editor does not rely on the process's working folder). Other relative paths are taken from the tree root or the current document's folder. `.` and `..` are collapsed textually. Sessions and trust lists that an earlier version wrote in the `E:foo` form are also fixed when read.

## 2. Selection and cursor

- Selections are held as a list of `Range { anchor, head }` and the number of the primary selection. Overlapping ranges are merged automatically. Selections are held by the view (`View`) (§1.4).
- The display column kept during vertical movement (sticky column) is held by the core as view state. However, the value is an opaque value in measurement units, and its computation and interpretation are done by `LayoutQuery` (evo-layout) (ADR-0006, [05-ui-boundary.md](05-ui-boundary.md) §2).
- The IME's uncommitted text is not put into the text. It is inserted as one edit when committed (FR-304).

### 2.1 Go to line and line operations (v0.4.5)

**Confirmed** (ADR-0062).

- **Target lines**: if there is a selection, all lines the selection covers. However, if the selection ends at the start of a line (column 0), that line is not included. Without a selection, the cursor's line.
- **Go to line** (`cursor.goto_line`): accepts `line` or `line:column` (counted from 1; columns counted in graphemes). If larger than the last line, go to the last line; if the column is larger than the line length, go to the end of the line. The selection is removed. If the line is off screen, show it in the middle of the screen. 0, negative numbers and non-numbers are reported without closing the input field.
- **Toggle comment** (`edit.toggle_comment`):
  - The marker is decided by the language (04 §9.1). `//` for Rust, C, C++, C#, JavaScript, TypeScript, TSX, Go, Java, PHP (the last three from v0.6.13). `#` for Python, YAML, TOML, Bash, PowerShell. CSS, which has no line comments, uses `/* */`, and HTML, XML and Markdown use `<!-- -->`, wrapping each line. JSON and documents without a language (plain text): do nothing and report it.
  - If all non-empty target lines start (after indentation) with the marker, remove it. One space right after the marker is also removed. Otherwise, insert the marker and one space at the smallest indentation column of the non-empty lines. Nothing is inserted on empty lines.
  - Selections and cursors are shifted to point at the same characters.
- **Duplicate lines** (`edit.duplicate_lines_down`, `edit.duplicate_lines_up`): insert a copy of the target lines right below (for `up`, insert it right above and push the original down). Selections and cursors go to the copy for `down`, and stay in the original position (on the copy inserted above) for `up`. If the last line has no line ending, the document's line ending (§8.5) is added before inserting.
- **Move lines** (`edit.move_lines_up`, `edit.move_lines_down`): swap the block of target lines with the one line above or below. Selections and cursors move with them. Nothing happens at the start of the document (`up`) or the end (`down`). When the last line has no line ending, the presence or absence of the line ending stays at the end of the document (the moved lines' line endings do not disappear or multiply).
- **Common**: each makes one operation one transaction (§3), undoable with one undo. Repeated line moves are not merged; each is undone once. Not done in read-only documents or documents being loaded, and reported (the enabling condition is `editable`. 05 §3.2.2). Can also be used in the diff view on the editable side.

### 2.1.1 Indentation on a new line, and deleting, joining, and sorting lines (v0.6.8)

**Confirmed** (ADR-0087). The target lines and the common rules are the same as in §2.1.

- **Indentation on a new line** (`edit.newline`): the spaces and tabs at the start of the line that are before the cursor are put on the next line as they are. If the cursor is inside the indentation, only the part before the cursor. Full-width spaces are not treated as indentation. If the line has only spaces and tabs and the cursor is after them, they are moved to the next line so that no line with only spaces is left. The setting `editor.auto_indent` (default true) turns it off. It does not affect pasting.
- **Unit of indentation** (`edit.indent`, `edit.outdent`): what the Tab key inserts (tab or spaces) and the width of one level are decided per document in this order. The first one decided wins.
  1. `.editorconfig` (06 §6.5).
  2. Detection from the contents. When loading, up to the first 2,000 lines or 256 KB are looked at. Lines starting with a tab and lines starting with two or more spaces are counted, and the larger group wins. For spaces, the width of one level is the most frequent increase in indentation from the previous line (2–8), the smaller one if tied. If the width cannot be decided, the width in the settings is used. If there are no indented lines, or as many lines with tabs as with spaces, nothing is decided.
  3. The settings `editor.insert_spaces` and `editor.tab_width` (including per-language tables. 06 §6.5).
  - The width of one level is used only for Tab and Shift+Tab. The display width of tab characters comes from `editor.tab_width` or `tab_width` in `.editorconfig`, and detection does not change it.
- **Delete lines** (`edit.delete_lines`): deletes the target lines with their line endings. The cursor goes to the same column of the next line (or the previous line if there is none). When the last line is deleted, the line ending of the previous line is deleted too.
- **Join lines** (`edit.join_lines`): makes the target lines one line. If the target is one line, the next line is joined to it. The line ending at each joint and the spaces around it are replaced with one space. No space is inserted when both sides of the joint are full-width characters, or when one side is an empty line.
- **Sort lines** (`edit.sort_lines_ascending`, `edit.sort_lines_descending`): sorts the target lines in the order of character numbers (code points). Lines with the same contents keep their order. If there is only one target line, nothing is done and it is reported. The kinds of line endings, and whether the last line has one, stay with the place, not with the line.
- **Upper and lower case** (`edit.to_uppercase`, `edit.to_lowercase`): only the selected ranges. Full-width letters are converted too. The per-character Unicode mapping is used, and language-specific exceptions (such as the Turkish i) are not handled.
- **Count characters** (`view.count_characters`): for the whole document and, if there is a selection, the selected ranges, reports the number of characters (graphemes), the number without spaces, and the number of lines. Line endings are not counted. Spaces are Unicode white space such as half-width and full-width spaces and tabs. Counting is done in a background job.
- **Tests**: line operations are tested with a last line without a line ending, with CRLF, and with multiple selections. Detection and `.editorconfig` are tested with a table of typical forms.

### 2.1.2 Home and End in wrapped lines, matching brackets, and cleanup on save (v0.6.9)

**Confirmed** (ADR-0088).

- **Home and End when wrapping** (`cursor.line_start`, `cursor.line_end`): the first press goes to the start or end of the row seen on the screen (the display row). When the cursor is already there, it goes to the start or end of the logical line. At the start of the logical line, it switches between after the indentation and the start of the line, as before.
  - The end of a display row is before the last character of that row. The boundary position is the same place as the start of the next display row and is drawn there.
  - Views that do not wrap behave as before.
- **Matching bracket** (`cursor.matching_bracket`): if the character to the right of the cursor, or else the one to the left, is a bracket, go to before its partner. Pressing it again goes back to the original bracket. If there is no partner, this is reported.
  - The brackets are `()`, `[]`, `{}`, and the full-width `（）`, `［］`, `｛｝`, `「」`, `『』`, `【】`, `〈〉`, `《》`. `<>` is not included because it cannot be told apart from comparison signs.
  - Only brackets of the same kind are counted. Strings and comments are not told apart.
  - When the cursor touches a bracket, both brackets are shown with the decoration `bracket.match`. For drawing, up to 64 KB on one side is searched. If the partner is not found, nothing is shown. The setting `display.match_brackets` turns it off.
- **Cleanup on save**: `editor.trim_trailing_whitespace` removes spaces and tabs at the ends of lines. `editor.insert_final_newline` adds one line ending of the document if a document that is not empty does not end with one. Both are off by default. They can also be written per language.
  - Full-width spaces are not removed. A line ending of only CR also counts as the end of a line.
  - The cleanup is one edit applied to the text before saving, and one undo reverts it. If there is nothing to change, nothing is done.
  - It is not done in read-only documents, special documents such as commit messages, and documents larger than `LARGE_FILE_BYTES`. When it is skipped because of the size, this is reported.

### 2.1.3 Automatic closing of brackets and quotes (v0.6.14)

**Confirmed** (ADR-0094, FR-115). The setting is `editor.auto_close` (true by default. It can also be written per language).

- **Documents covered**: documents whose language is known (04 §9.1) and that can be edited. It does not work in documents without a language (prose and so on).
- **Pairs**: `()`, `[]`, `{}`, `""`, `''`, `` `` ``. Brackets are pairs in every language. Quotes differ by language: `"` in all but Markdown (because it is prose). `'` in all but Rust (lifetimes), JSON and Markdown. `` ` `` only in Go, JavaScript, TypeScript, TSX, Bash and Markdown.
- **When it is inserted**: when what is to the right of the cursor is the end of the line, a space, a closing bracket, `,`, `;`, `:` or `.`. A quote is also not inserted when what is to the left is a name character (letters, digits, `_`), the same quote, or a backslash, nor inside a string or comment (told from the syntax colors).
- **With a selection**: typing one of these characters surrounds the selected text with the pair. The selection stays on the contents.
- **Stepping over**: typing the same character in front of a closing one that was inserted automatically moves right without adding one. Only those inserted automatically are remembered, and they are forgotten when the cursor leaves the line.
- **Deleting the pair**: pressing Backspace between a pair that was inserted automatically deletes both.
- **A new line in between**: pressing Enter between `{`, `[` or `(` and its closing one sends the closing one to the line after next, and makes the line in between one level deeper. This also works for pairs that were not inserted automatically. It does not work when the setting `editor.auto_indent` is off.
- With multiple cursors, the conditions are checked for each cursor. It does not work for pasting, IME commits, and `edit.insert_text`.
- Undo takes back the opening and closing ones together.

### 2.1.4 Removing duplicate lines (v0.6.15)

**Confirmed** (ADR-0095, FR-118). `edit.remove_duplicate_lines` (Ctrl+K Shift+X).

- **Range**: the selected lines if there is a selection (each range of lines a selection touches), otherwise the whole document.
- **Comparison**: lines are duplicates when their contents, without the line ending, are the same in bytes. They do not have to be next to each other. The first is kept and the later ones are removed. Upper and lower case and trailing spaces are told apart.
- Empty lines are not removed, because they are often breaks between paragraphs.
- If the last line has no line ending, the last line has none after removal either. The kind of line ending of the remaining lines does not change.
- The number of removed lines is reported. If there are no duplicates, that is reported and nothing is done. One undo takes it back.
- In table view (§2.5), it works on records.
- **Tests**: CRLF, a last line without a line ending, duplicates apart from each other, empty lines, several selections, undo.

### 2.2 Multiple cursors and multiple selections (v0.5)

**Confirmed** (ADR-0068, FR-103). Selections are already held as a list of ranges and a primary selection (§2). v0.5 lets the user add to them.

- **Adding**:
  - `selection.add_next_match` (Ctrl+D): if the primary selection is empty, select the word at the cursor. Otherwise, add the next match of the same string as the primary selection (case-sensitive) to the selections and make it primary. After reaching the end, continue from the beginning.
  - `selection.select_all_matches` (Ctrl+Shift+L): select all matches of the same string as the primary selection.
  - `cursor.add_above`, `cursor.add_below` (Ctrl+K Shift+↑↓): add one on the line above or below the primary cursor, at the same display column.
  - Alt+click: add a cursor at that position. If there is already a cursor there, remove it.
- **Going back**: Esc (`view.cancel`) leaves only the primary cursor. Pressing it again clears the selection and highlights as before.
- **Editing**: typing, deleting, pasting, IME commit, indentation, toggling comments, duplicating and moving lines, and full-width/half-width conversion apply to all selections. One operation is one transaction, undone with one undo. Undo and redo also restore the list of selections. Overlapping ranges are merged as before. Line operations are done once on the combined range of lines the selections cover.
- **Pasting**: if the number of lines in the clipboard equals the number of cursors, distribute one line to each. Otherwise, insert the whole at each cursor. Copy and cut join the selected strings with the document's line ending.
- **Input that is too large** (v0.6.18. **Confirmed**, ADR-0098): when there are two or more cursors and the text to put in is over 256 MB in total, it is not put in, and this is reported. Even a small paste grows by the number of cursors and could use up the memory. With one cursor it is not refused.
- **Things that apply only to the primary selection**: the start of search and replace, go to line, LSP operations such as go to definition, and completion (committing a completion inserts the same characters at all cursors).
- **Limit**: up to 10,000. Beyond that, do not add and report it.
- **Screen**: non-primary cursors are drawn with the style `ui.cursor.secondary`. The status bar shows the number of cursors in the form "3 places" (when there are two or more). The terminal cursor is placed at the primary cursor.
- **Tests**: before implementation, add property tests of Core editing (proptest: for any list of selections and edits, undo returns the original text and selections, ranges do not overlap, and the primary selection is in the list).

### 2.3 Column selection (v0.6.14)

**Confirmed** (ADR-0094, FR-116).

- **Mode**: started with `selection.toggle_column` (Ctrl+K V). ↑↓←→, PageUp, PageDown, Home and End (the same with Shift) extend the rectangle. Home moves to the column of the start of the line, and End to the column of the end of the longest line in between. Esc ends it and leaves one cursor. Pressing Ctrl+K V again ends only the mode and keeps the selection. An edit such as typing or deleting ends the mode, and the cursors on each line remain as multiple cursors.
- **Mouse**: drag while holding Alt. Pressing alone adds a cursor as before. When the pointer leaves the pane at the top or bottom, the rectangle extends while scrolling (05 §2.12).
- **How it is held**: two corners of the rectangle are held as "line and display column". For each line between the corners, the range of columns becomes one selection (in the list of ranges of §2.2). The column of a corner can be to the right of the text of the line (up to the longest line in between).
- **Full-width characters and tabs**: when an edge comes in the middle of a character, it is moved to the start of that character. A character on the left edge is included, and one on the right edge is not. Rectangles next to each other do not overlap and leave no gap.
- **Short lines**: lines that do not reach the left edge are skipped. No spaces are added. Lines hidden by folding are also skipped.
- **Copy and paste**: copying joins the parts of the lines with line endings (the same as §2.2). For lines skipped because they are short, an empty line is put in so that the order of lines is kept. When contents copied as a rectangle are pasted with one cursor, they go in one line at a time, downward from the column of the cursor. Spaces are added to lines that do not reach it, and in lines with text after it, the gap is filled with spaces up to the width of the rectangle so that the columns that follow stay aligned. If there are not enough lines, they are added. This is one undo. Whether the contents were copied as a rectangle is judged without the spaces and empty lines at the end (terminals can remove them when pasting). What was copied in another app, and after a copy that is not a rectangle, is pasted as before.
- **Adding and deleting columns** (v0.6.21. Confirmed, ADR-0103): the whole text is read again, and the change is applied to the column with the same number in every row as one edit (one undo). Other cells do not change, down to whether they have quotes. Rows without a column of that number and empty rows are not changed, and their number is reported. A column can be added before the first column and after the last one. Not all columns can be deleted. The added column is empty, and you type its heading yourself.
- In views that wrap too, selection is by the columns of the logical line. The limit is 10,000 lines, the same as §2.2. Beyond that, the lines up to there are selected and this is reported.
- It cannot be used in diff views and list tabs.
- **Tests**: with text that includes full-width characters, tabs, short lines and folded lines, test that the selected ranges do not cut a character in the middle, the columns after pasting, and undo.

### 2.4 Folding (v0.6.14)

**Confirmed** (ADR-0094, FR-117).

- **How ranges are decided**: if the next non-empty line after a line is indented deeper than it, that line is the heading, and the lines up to just before the next line with the same or shallower indentation can be folded. Empty lines in between are included, and empty lines at the end are not. The depth of indentation is counted with tabs as `editor.tab_width`. The line with the closing bracket stays visible.
  - In Markdown, from the line of a `#` heading to just before the next heading of the same or a higher level. A `#` inside a code fence is not a heading. Lines that are not headings are decided by indentation.
- **Operations**:

| Command | Key | Description |
|---|---|---|
| `view.toggle_fold` | Ctrl+K [ | Close or open the range of the line with the cursor. On a line that is not a heading, close the innermost range that contains it |
| `view.fold_all` | Ctrl+K 0 | Close all |
| `view.unfold_all` | Ctrl+K 9 | Open all |

- **How they are held**: each view holds the hidden ranges as bytes of the text (from the end of the heading line to the end of the last line). Edits map them with the change set. An edit that changes the inside of a range, or adds a line ending on the heading line, opens that range. They are not saved in the session.
- **What is remembered** (v0.6.18. **Confirmed**, ADR-0098): the headings of Markdown are remembered per document and the hidden lines per view. They are thrown away when the version number or the ranges change. For an edit that contains no line ending and opens no range, the hidden lines are used as they are. "Close all" finds the ranges by going through the text once from the start.
- **Cursor**: moving up and down skips hidden lines. When moving left, right or by word would enter a range, the cursor goes to the other side of it. When search, go to line, go to definition, moving to the end of the document, undo and so on land inside, that range is opened. A cursor that is inside when the range is closed moves to the end of the heading line.
- **Line operations** (move, duplicate, delete, join, sort, comment, indent): the ranges on the target lines are opened first, so that hidden lines are not changed without being noticed.
- **Copy**: copying a selection across a range includes the hidden lines.
- **Scrolling**: moves by the number of visible lines, and the scroll bar is also drawn with the number of visible lines.
- It cannot be used in diff views, list tabs, and documents larger than `LARGE_FILE_BYTES`.
- **Tests**: test with and without wrapping, with CRLF, and with Markdown. Do folding, column selection, movement, edits and undo in random order, and check that no cursor stays on a hidden line.

### 2.5 Table view of CSV and TSV (v0.6.15)

**Confirmed** (ADR-0095, FR-119).

- **Idea**: the text is not changed. The columns are aligned only by drawing each delimiter as "spaces up to the start of the next column, and a vertical line". Editing, search, replace, undo, multiple cursors and saving work with the same mechanisms as ordinary documents. So parts that were not touched are saved as they were, including the encoding, BOM, line endings and whether there are quotes.
- **How it starts**: documents with the extension `.csv`, `.tsv` or `.tab` are shown as a table once they are loaded (setting `table.auto`, true by default). An empty document is not made a table. `view.toggle_table` (Ctrl+K Shift+V) switches it. It is held by the document, and applies to every view of it.
- **Delimiter**: a tab for `.tsv` and `.tab`. For others, the first 64 KB is read with `,`, tab, `;` and `|`, and the one with the most even number of columns is used. In a tie, `,` comes first. If it cannot be decided for `.csv`, it is `,`. If it cannot be decided for other files, this is reported and no table is made. It can also be given with the argument `delimiter` (one ASCII character or `\t`).
- **Parsing**: follows RFC 4180. A quote `"` starts a quoted cell only at the start of a cell. `""` inside quotes is one `"`. A line ending inside quotes continues the cell. If there is no closing `"` within 64 KB, it is not taken as a quoted cell but read as plain characters (so that a half-typed `"` does not break the table after it). If there is a cell that starts with an unclosed `"`, the reading may change when something after it is edited.
- **Column width**: for each column, the largest display width of its cells plus one column of space. A column is at most `table.max_column_width` (40 by default) wide. A cell beyond that is not cut but sticks out, and only that row catches up in later columns. For a cell with a line ending inside its quotes, the widest line is counted. The continuation lines are drawn from the column after the cell's opening `"`, aligned with the first line. The space before them is not in the text, and clicking it moves to the head of the line. A tab inside a cell is fixed at `editor.tab_width` columns.
- **Measuring again**: up to 256 KB, it is measured again on every edit. Beyond that it is measured by a background job, and the previous widths are used in the meantime. When a document is opened, it is first shown with the widths of the first 256 KB.
- **Heading row**: the first row is taken as the heading, and stays at the top when scrolling down. The status bar shows the number of the cursor's column and its heading, in the form "Col 3/12 Price".
- **Documents that cannot use it**: documents beyond `LARGE_FILE_BYTES`, special tabs such as lists, and diff views. Lines are not wrapped in table view.
- **Operations** (context `table`):

| Command | Key | Description |
|---|---|---|
| `table.next_cell`, `table.previous_cell` | Tab, Shift+Tab | Move to the next or previous cell and select its contents. At the end of a row, go to the next or previous row. Empty lines are skipped |
| `table.cell_below` | Enter | Move to the same column of the row below and select its contents |
| `table.insert_row` | Ctrl+K Enter | Add an empty row with the same number of columns below |
| `table.insert_column_right`, `table.insert_column_left` | Ctrl+K +, none | Add an empty column to the right or left of the column at the cursor (v0.6.21. ADR-0103. Confirmed) |
| `table.delete_column` | Ctrl+K - | Delete the column at the cursor. If the selection is inside one row, delete all the columns it covers (same) |
| `table.next_irregular`, `table.previous_irregular` | F7, Shift+F7 | Move to a row whose number of columns differs from the first row. At the end, continue from the other end |

- **Typing**: typing a delimiter first surrounds the cell with `"`. `"` is inserted as `""` inside the surrounded cell. If it is already surrounded, the text is just inserted inside. When the cursor is outside the surrounding `"`, the text goes inside. IME commits and pasting are the same.
  - Pasting text with line endings inserts rows at the start of a line, and a value in the middle of a cell. Pasting onto an empty line inserts a row even without a line ending.
  - Enter moves to the cell below, so a line ending inside a cell is inserted with `edit.newline` (command palette) or by pasting.
  - When the selection covers two or more cells, the selected part is replaced as plain text.
- **Deleting**: without a selection, Backspace and Delete work only inside the cell (delimiters, the surrounding `"`, and the ends of rows are not deleted). `""` is deleted as a pair.
- **Copying**: when only the inside of one quoted cell is selected, `""` is turned back into `"`.
- Column selection (§2.3) selects by the columns of the table. In table view, pasting a rectangle does not add spaces.
- Removing trailing spaces on save (§2.1.2) is not done in table view (because empty cells at the end of TSV rows would disappear).
- The number of rows with a different number of columns is shown when the table view is turned on, and in the status bar. Empty lines are not counted.
- **Tests**: after random edits, widths measured again and widths carried over by mapping split the cells in the same way (property test). Quotes, line endings inside quotes, CRLF, tabs, full-width characters, unclosed quotes, empty columns, BOM. When one cell is edited and saved, no other bytes change (Shift_JIS, CRLF). Random typing does not change the values of other cells, the number of columns, or the number of rows (property test).

### 2.6 Passing through an external command (v0.6.16)

**Confirmed** (ADR-0096, FR-120). `edit.filter_command` (Ctrl+K Shift+P).

- A field asks for a one-line command. The selection is passed to standard input and replaced with standard output. With no selection, the whole document is passed. Several selections (including a column selection) are passed one by one in order, and one undo takes them all back. Up to 100 selections.
- The text is passed as UTF-8, with line endings to match the OS (CRLF on Windows, LF elsewhere). Output that is valid UTF-8 is used as is; otherwise it is read in the encoding found by detection (§4.2) (from v0.6.19, line by line, even if UTF-8 lines and Shift_JIS lines are mixed). Line endings are aligned to the document. Color sequences starting with ESC are removed.
- The final newline follows the range that was passed. If the range does not end with a newline, one final newline is removed from the output. If the range ends with a newline and the output is not empty, a final newline is added.
- If the exit code is not 0, the text is not changed, and the exit code and the first line of standard error are reported. The text is not changed either when the output exceeds 10 MB. After replacing, the replaced parts stay selected (so another command can follow). When the whole document was passed, the cursor goes to the same character (v0.6.22. §11.3.1. Confirmed). If that is not known, it stays on the same line. Characters that the encoding of the document cannot represent are replaced all the same, and are reported on save as before (§5.3).
- If the document changes while the command runs, nothing is replaced and this is reported. `task.stop` (Ctrl+K Shift+Q) stops it. There is no time limit.
- The command runs in the opened folder, or else the folder of the document, or else the folder where evoeditor was started. The path of the document is put in the environment variable `EVO_FILE` (not set for a document without a name). How it is run is in 06 §6.3.1.
- In the field, ↑ and ↓ bring back commands typed before. They are not kept across starts (they may contain secrets).
- **Tests**: with and without a selection, several selections, the final newline, CRLF, output in Shift_JIS, failure and cancellation, editing partway, and a single undo.

### 2.7 Snippets (v0.6.17)

**Confirmed** (ADR-0097, FR-124). The screen is in 05 §2.17.

A snippet is a string with marks for the places to fill in. Snippets come from two sources: the completion candidates of language servers, and the user's own snippets.

| Mark | Meaning |
|---|---|
| `$1`, `${1}` | A place to fill in. Visited in the order of the numbers |
| `${1:default}` | Inserts the default text, which is selected on arrival. Other marks can be written inside |
| `${1\|a,b\|}` | Choices. The first one is inserted |
| `$0` | Where it ends. If there is none, the end of the inserted string |
| `$TM_FILENAME`, `$TM_FILENAME_BASE`, `$TM_SELECTED_TEXT` | The file name, the name without the extension, and the text that was selected. Can also be written as `${name:default}`. For other names, the default is inserted if there is one; otherwise it is inserted as written |
| `\$`, `\}`, `\\` | The character itself |

- **Inserting**: the indentation of the line where it goes is added to the head of the second and later lines. Tabs at the head of a line become the indentation of the document (§2.1.1). Line endings become those of the document. For candidates that the language server marks to be inserted as is (`insertTextMode` is 1), the indentation is not changed. One undo takes it back.
- **Moving**: after insertion, the place with the smallest number is selected. Tab goes to the next, Shift+Tab to the previous. Reaching `$0` ends it. When the same number appears more than once, all of them are selected and typed at the same time (multiple cursors. §2.2).
- **When it ends**: Esc, reaching `$0`, the cursor leaving the snippet, moving to another tab, or all of the inserted text disappearing (undo and so on).
- **Nesting**: when another snippet is inserted inside a place, the inner one is visited first, and when it ends you return to the outer one. Up to 8 levels.
- With several cursors, it is inserted only at the primary cursor.
- **Limit on the size** (v0.6.18. **Confirmed**, ADR-0098): the expanded string is up to about 1 MB plus four times the text that was selected. Beyond that, it stops there. Even a short body can become very large when a long default is copied many times.
- While the completion list is shown, Tab accepts the completion first.

**The user's own snippets**. They are written in `snippets.toml` at the settings location and in `.evoeditor\snippets.toml` of the open folder. For the same `prefix` and language, the one in the folder wins.

```toml
[[snippet]]
prefix = "fn"
name = "function"          # can be omitted
language = "rust"          # any language if omitted. ["c", "cpp"] also works
body = """
fn ${1:name}($2) {
\t$0
}
"""
```

- `body` is a string or an array of lines. One final newline of a string is removed.
- One file can be up to 256 KB and 500 items. Items that cannot be read are reported and skipped.
- They are read at startup and when settings are reread (06 §6.5). Saving the file in evoeditor applies it at once.
- The completion list shows those whose `prefix` matches the typed characters (setting `completion.snippets`). They are not shown after `.` (a member name is being typed). A `prefix` with spaces or symbols does not match as you keep typing, so choose it from the frame. `snippet.insert` (Ctrl+K Shift+S) lists those usable in the current language in a frame. When text is selected first, the snippet replaces it, and it goes into `$TM_SELECTED_TEXT`.
- `snippet.edit` opens `snippets.toml` at the settings location. If there is none, it shows an unsaved document with examples.

### 2.8 Recording and playing key operations (v0.6.21)

**Confirmed** (ADR-0103, FR-126. The details are also **confirmed**). `macro.toggle_record` (Ctrl+K Shift+K, Shift+F9), `macro.play` (Ctrl+K Shift+G, F9), `macro.play_times` (Ctrl+K Shift+H).

- **What is remembered**: not the pressed keys but the commands that ran and the characters that were entered are remembered as "steps", so that their meaning does not change with the key assignments or the frame that is shown. Commands chosen from the menu or the palette are remembered in the same way. There is only one recording. A new one replaces it, and it is gone when evoeditor closes. Up to 10,000 steps.

| Operation while recording | Handling |
|---|---|
| Moving the cursor and selecting, characters, committed Japanese input, pasting, editing, table operations, folding, the search and replace fields, go to line | Recorded |
| Undo | The steps it took back are removed from the recording. It cannot go back past the start of the recording |
| Redo, replace all, passing through an external command, snippets, completion, formatting, code actions, rename, resolving conflicts, fixes in the character check, following the end | Cannot be used (reported), because they wait for an answer or do not always give the same result |
| Other commands such as files, tabs, the screen and Git, the mouse, back and forward | Work, but are not recorded (reported) |
| Opening and closing the menu, the palette and help | Work, and are not recorded (not reported) |

- **Where it can start**: the text of a normal document. It cannot start in a diff view, a list, the tree or an input field. It can also be stopped inside the search field.
- **Playing**: the steps run one by one in the usual way. `macro.play_times` asks for the number of times (1 to 10,000; full-width digits also work). It can also be given as the argument `times`.
- **When it stops**: in any of these cases it stops there, and reports how many times it finished and why.
  - It cannot go on: moving up or down does not move at the edge of the document, there is no next match or the search passed the edge, there is no next cell, there is no matching bracket, the document is read-only, or a warning appeared.
  - One round finished and neither the text nor the selection changed. Or there is a step that moves down, and it reached the empty line at the end of the document.
  - A confirmation opened, or another tab came to the front.
  - A key or a mouse button was pressed. The key is used only to stop, and is not entered as a character.
- **Undo**: one undo takes back one playback, including its repeats. The same goes for what was done before it stopped partway.
- **Giving the same result**: while recording and playing, the completion list and the parameter hints are not shown automatically, and automatic closing of quotes does not look at the syntax colors (which arrive later). Searching goes to the end at once even in large documents. Switches of the search conditions are remembered as on or off. States left halfway, such as column selection, are cleared at the start.
- **Clipboard**: text copied while playing is held inside and used for pasting, and only the last one is written to the clipboard at the end. A step that pastes text copied before playing waits for the clipboard to be read (up to 3 seconds). Text entered with the paste key of the terminal is remembered as "paste" if it is the same as what was copied while recording, and as that text if not.
- **Long playback**: it pauses every 200 steps to draw the screen and accept a key to stop. The status bar shows "Recording" and the key to stop while recording, and the current round and the total while playing.
- **Not included**: saving, managing by name, and running over many files (candidates for the paid edition).
- **Tests**: choose steps at random, play them from the same place, and check that the text is the same as when recorded and that one undo takes it back. Each case of stopping, pausing and interrupting, the limit of the history, copy and paste, and undo while recording.

### 2.9 Marking the same name (v0.6.21)

**Confirmed** (ADR-0103, FR-127. The details are also **confirmed**).

- The same name as the one just to the right or left of the cursor is marked in the visible lines (including the place of the cursor). A name is a run of letters, digits and `_` that does not start with a digit, up to 400 bytes. Case matters, and matches of only part of a name are not marked.
- Only the visible lines are searched, each time they are drawn. Neither the language server nor a background job is asked. For long lines, up to 64 KB per screen row.
- Nothing is marked when there is a selection, when there are two or more cursors, while search matches are shown, during Japanese input, in lists and diff views, and in panes that are not in front.
- Places colored as keywords, strings and comments are not marked, whether the cursor or the same characters are there. Japanese text is not marked either.
- The decoration is `word.match` (05 §5.4). The colors of the selection and search take priority. The setting `display.highlight_word` (default true) turns it off (06 §6.4).

### 2.10 Converting \uXXXX (v0.6.22)

**Confirmed** (ADR-0104, FR-128). Commands for editing files that write Japanese as `\uXXXX`, such as Java `.properties` files and JSON. They have no default keys. Only the selected ranges change, and the changed ranges stay selected. Each selection is converted, with one undo for all.

| Command | Content |
|---|---|
| `edit.to_unicode_escape` | Turns non-ASCII characters into `\uXXXX` (4 lowercase hexadecimal digits). Characters from U+10000 up become two, a surrogate pair. A character right after a `\` is not changed, because the result `\\uXXXX` would mean something else |
| `edit.from_unicode_escape` | Turns `\uXXXX` back into characters. A surrogate pair becomes one character. The form `\u{1F600}` and repeated u, as in `\uu3042`, are also read |

- Not turned back: the ASCII range (`\u0022` and `\u000a` would become a quotation mark and a line break, which changes the meaning), control characters, characters for writing direction, characters without width (they would become invisible), and surrogates without a pair.
- What starts with a `\` that is itself escaped, as in `\\u3042`, is not turned back (in a run of `\`, only an odd one counts as the start).

## 3. Undo / redo

| Item | Design |
|---|---|
| Unit | Transaction = change set + selections before and after the edit (those of the view that was edited) + time. History is per document (ADR-0035) |
| Structure | v0.1 has a linear history (confirmed, ADR-0023). If you edit after undoing, the redo part is discarded. Whether to make it a tree is reconsidered from v0.2 |
| Grouping | Consecutive typing is broken by a pause of 1 second, moving the cursor, or typing a space or line ending. An IME commit is one unit. A paste is one unit. Replace all is one unit (§7) |
| Relation to saving | Record the history number at the time of saving. When undo / redo returns to that number, the document becomes "unmodified" again. Undo works across saves (FR-102). If the saved point is on the redo side discarded by a new edit, or on the old side discarded by the limits, the document never returns to "unmodified" afterwards. Even if editing continues during a save job, what is recorded is the history position that corresponds to the saved version, so the modified state does not drift (step 10 of §5.1, ADR-0044) |
| Reloading | Reloading external changes is also one transaction and can be undone. The change set is made from the **minimal line-level diff** (evo-diff) between the current text and the reloaded text. It is not a change set that deletes everything and inserts it again. Selections, search results and undo positions on untouched lines do not shift, and the undo record stays small (confirmed, ADR-0040) |
| Memory | Only change sets are kept; no full copies of the text are made. Limits on count and bytes (the sum of the space allocated for the inserted and deleted strings held by change sets, the lists of operations, and the lists of selections before and after. Before v0.6.18 it was only the length of the strings. **Confirmed**, ADR-0098) are set in the settings (the "undo limits" of ADR-0036), and when either is exceeded, **the oldest history is discarded** (confirmed, ADR-0039). However, even beyond the limits, **the last operation is always kept** (so that undo is still possible right after a large paste. Confirmed, ADR-0044). The proposed default limits are 10,000 entries and 64 MB (review at M1) |
| Persistence | Undo is not saved across sessions in v0.1 |

## 4. Loading

**Confirmed** (ADR-0032). Loading a file is done by a job, and the result is returned to the core as an event (the core has no I/O). mmap is not used (NFR-107).

### 4.1 Procedure

1. Open the file. The share mode allows read, write and delete (06 §3.2). From the opened handle, record the modification time, size and file ID (the comparison values in §5.1).
2. Read the first chunk and detect the encoding from its first 64 KB (the whole file if it is smaller) (§4.2). If that does not decide, the rest of the chunk is also examined (v0.6.19). If it is judged not to be text, stop opening and ask the user (§4.3).
3. Read the rest **in chunks (1–4 MB)**. For each chunk, do the following.
   - Convert to UTF-8 with encoding_rs's Decoder, and append to ropey's `RopeBuilder`.
   - **Round-trip check**: convert the converted string back to the original encoding and compare it with the original bytes. Characters split at chunk boundaries, and intermediate state of stateful encodings (ISO-2022-JP), are carried over to the next chunk and compared there.
   - Compute the hash (xxh3) of the original bytes as a stream.
   - Get the size and modification time from the handle and compare them with the record (§4.4).
   - Discard the original bytes of each chunk once read. Neither the original bytes nor a copy of the whole text is kept (ADR-0039).
4. When reading is done, finalize the result of the round-trip check. If it did not match (bytes that cannot be converted, characters that do not round-trip), open read-only and show the reason and the first position (NFR-104).
5. Record information from opening: encoding, whether there is a BOM, breakdown of line endings, whether there is a final newline, modification time, size, file ID, content hash (xxh3), and how confident detection was (§4.2).
6. Report to the core that loading is done. Only now do saving and swap become possible (§4.4).

- The aim is to show the first screen once the first chunk has been read (NFR-203). RopeBuilder does not hand over the text until reading is done, so the first screen is built from the first chunk by a path separate from assembling the text. In v0.1 the document is read-only until loading finishes (ADR-0046, ADR-0051). Editing while loading is decided in v0.2 or later. Progress is shown while the rest is read.
- encoding_rs's encoders do not output UTF-16 (per the WHATWG specification they output UTF-8), so encoding to UTF-16 (for the round-trip check and saving) is implemented in evo-encoding.
- Shift_JIS is handled per the WHATWG definition (equivalent to Windows-31J). Some characters such as "〜" map differently from other implementations, so the round-trip check also serves to detect them.
- User-defined characters and JIS X 0212 characters (v0.6.19. **Confirmed**, ADR-0099): encoding_rs can read the user-defined characters of Shift_JIS (F040–F9FC, U+E000–U+E757) and the JIS X 0212 characters of EUC-JP, but cannot write them. evo-core writes them, so that files with them can also be turned back into the original bytes.
- Characters that have two codes (v0.6.21. Confirmed, ADR-0103): in Shift_JIS and EUC-JP, some characters have two or more codes ("髙" is FBFC and EEE0; the NEC selection of IBM extensions and others). The encoder writes only one of them. While reading, the code used for each character is remembered, and writing uses the same code. Characters that are not in the file are written with the code of the encoder (the same as Windows). What is remembered is held as part of the encoding of the document, and is used for saving, the swap, and writing back to the Git index. It is forgotten when the document is saved in another encoding.
- Files that mix the codes (same): if the same character appears with two codes, it does not round-trip, so the file opens read-only and the first position where the second code appears is shown. "Enable Editing" makes it editable, and saving uses the code that appeared first for all of them.
- The "file size" used as the basis for memory targets is the size after conversion to UTF-8 (ADR-0032, ADR-0039).

### 4.2 Encoding detection

**Confirmed** (ADR-0032). What v0.6.19 adds is also **confirmed** (ADR-0099). Looking at the first 64 KB, decide in the following order. Once a stage decides, later stages are not consulted.

| Order | Stage | How it is decided |
|---|---|---|
| 0 | User's choice | If specified with `--encoding` (§8.1) or "Reopen with another encoding" (§4.5), use it without detection |
| 1 | BOM | If there is a UTF-8, UTF-16LE or UTF-16BE BOM, use that |
| 2 | UTF-16 without BOM | Looking in 2-byte units, if NULs are concentrated at either even or odd positions (20% or more NULs at one position and less than 1% at the other), it is UTF-16, and the side of the concentration decides LE or BE. Without such a concentration, the bytes are read as UTF-16, and it is UTF-16 if almost all of the text is kana, common kanji and symbols (v0.6.19. Text written only in Japanese has almost no NULs). If the part being looked at has no NUL and is only ASCII, this trial reading is skipped (v0.6.22. It never decides on UTF-16 then. Confirmed, ADR-0104) |
| 3 | UTF-8 | If it is valid UTF-8, it is UTF-8. However, if it consists only of ASCII and contains ISO-2022-JP escape sequences (`ESC $ B`, `ESC $ @`, `ESC ( J`, and so on), it is ISO-2022-JP (ISO-2022-JP is 7-bit, so it also looks like valid UTF-8). Even with invalid bytes, if there are at least four times as many valid UTF-8 characters (and at least four), it is taken as partly broken UTF-8 (v0.6.19) |
| 4 | Declaration in the file (v0.6.19) | `charset` in HTML, `encoding` in XML and `@charset` in CSS within the first 1,024 bytes, and `coding:` and `fileencoding=` in the first two lines. Followed only when the whole text can be read in that encoding. If it is a non-Japanese encoding, the user is asked |
| 5 | chardetng and how Japanese it looks | Detect with chardetng and check with "how Japanese it looks" below. If it is not clearly Japanese, the user is asked which encoding to open with |

- **How Japanese it looks** (v0.6.19): the bytes are read in Shift_JIS and in EUC-JP, and the share of kana, common kanji (the kanji taught in primary school and those common in names and business text, about 1,300) and Japanese symbols among the characters is found.
  - Even if chardetng returns Shift_JIS or EUC-JP, the other one is used when it looks clearly more Japanese.
  - Even if chardetng returns a non-Japanese encoding, the text opens as Japanese without asking when it looks very Japanese and has two or more such characters in a row somewhere. Text in other languages can look Japanese by chance, so the check is stricter when there are fewer characters.
  - This replaces the "short Shift_JIS" rule of v0.6.16 (ADR-0096).
- **How to ask** (v0.6.19): the choices are the encodings that can be read as Japanese (most Japanese-looking first), then the one chardetng returned. Each shows the first line with non-ASCII characters read in that encoding (up to 24 characters). The user picks the one that reads correctly.
- **Places that cannot ask** (search, replace, batch conversion, comparison, Git, command output, configuration files) use an encoding that can be read as Japanese if there is one, even when it is not clear. Otherwise they use the one chardetng returned.
- **When the first 64 KB does not decide** (v0.6.19): if it was only ASCII or confidence is low, up to 64 KB of lines with non-ASCII characters are gathered from the rest of the first chunk, and detection runs again. If the first chunk is all ASCII, reading goes on undecided, and the encoding is decided from where the first non-ASCII character appears. Everything before it is ASCII, so the encoding can be switched without reading again. If the file is ASCII to the end, it is UTF-8 (or the declared encoding if that is a Japanese one).
- **Using the earlier encoding as a clue** (v0.6.19): reloading (§5.6), session restore (§8.7), the history, comparison with the saved version or commits, and Git (§10.4) pass the encoding of the document as a clue. The detected encoding is used only in these cases, and otherwise the clue is kept: there is a BOM; the bytes are valid UTF-8; more bytes are unreadable in the clue than in the detected encoding; the detected one looks clearly more Japanese.
- A character cut off at the end of the first 64 KB is not considered invalid in the UTF-8 check.
- If the beginning is valid UTF-8 but invalid bytes appear in a later chunk, they are detected by the round-trip check and the file is opened read-only (step 4 of §4.1). In this case, "Reopen with another encoding" is suggested.
- **When confidence is low**, a warning is shown in the status bar after opening, guiding the user to "Reopen with another encoding". Confidence is low when a Japanese encoding was guessed from fewer than 32 non-ASCII bytes, when a non-Japanese encoding was returned and the user chose to open it, when stage 2 guessed UTF-16, and when the file was taken as partly broken UTF-8.
- Small texts (configuration files, commit messages, command output) can have a different encoding on each line. Lines that are valid UTF-8 are read as they are, and the other lines are detected together (v0.6.19).
- **Names**: besides the WHATWG names, `cp932`, `sjis-win`, `eucjp-win`, `cp51932`, `jis`, `cp50221` and others are accepted (v0.6.19).

### 4.3 Conditions for judging a file not to be text

**Confirmed** (ADR-0032). If all of the following hold, the file is judged not to be text (binary).

- The first 64 KB (the whole file if smaller) has at least a certain ratio of NUL bytes (proposal: 1% or more. Review at M1).
- It is not guessed to be UTF-16 at stage 2 of §4.2 (not a UTF-16 pattern either).
- There is no BOM, and the user has not specified an encoding.

If judged not to be text, the user chooses between "Don't open" and "Open as text". When opened as text, control characters such as NUL are shown as virtual text in the form `<U+0000>` and never sent to the terminal as they are (ADR-0031, 05 §4).

### 4.4 Restrictions while loading

**Confirmed** (ADR-0032).

| Item | Handling |
|---|---|
| Save, save as, swap | **Forbidden** until loading and the round-trip check finish. This prevents accidentally overwriting and truncating the original file with partial content. The save command reports the reason and does nothing |
| External changes while loading | For each chunk, get the size and modification time from the handle and compare with the record from opening. If either changed, **cancel loading** and suggest reloading. A cancelled document stays in a state where it can be neither saved nor swapped |
| Cancelling a load | The user can cancel loading. A cancelled document is closed |
| Editing while loading | In v0.1, read-only until loading finishes (ADR-0046, ADR-0051). Editing while loading is decided from v0.2 based on user feedback |

### 4.5 Two operations that change the encoding

**Confirmed** (ADR-0032). The following two are separate commands (FR-302).

| Operation | What it does | Text |
|---|---|---|
| Reopen with another encoding | Read the original file's bytes again with the specified encoding (redo the procedure in §4.1) | Replaced by the reread content. If there are unsaved edits, first confirm "Discard edits and reopen / Cancel" |
| Change the save encoding | Keep the current text as it is, and change the encoding (and BOM) used for the next save | Unchanged. Characters that cannot be represented are detected when saving (step 2 of §5.1) |

Reopening discards the undo history (the reread text is treated as a different document).

### 4.6 Files and lines over the limits

**Confirmed** (ADR-0033). The NFR-205 limits are 10 MB per file and 100,000 bytes per line (review at M1; the same treatment as ADR-0026). Sizes are counted after conversion to UTF-8.

| Item | Handling in v0.1 |
|---|---|
| Notice | When a file over the limit, or a file containing a line over the limit, is opened, report it once in the status bar. Opening itself is not stopped |
| Decorations | Reduced. Lines over the limit get only the selection, cursor, search matches and control character marks (ADR-0031) |
| Wrap calculation | Limited to the visible range. For very long lines, calculation starts partway from evo-layout's markers (pairs of display line number and byte position at fixed byte intervals). The view model handles part of a logical line (a byte range), and the scroll anchor can hold a position within a line |
| Swap | Lengthen the write interval (proposal: 30 seconds. Review at M1). Writing on failure is not guaranteed (ADR-0030, §6) |
| Parsing and LSP | Not in v0.1. Stopped from v0.2 |

A 1 GB file (NFR-203) is also opened with this handling.

## 5. Saving

**Confirmed** (ADR-0029). The core only issues a request for a save job (a service effect, ADR-0035), and evo-app runs it. The job receives ropey's O(1) clone of the text and the version number (§1.4).

The save procedure is placed in evo-app as an OS-independent procedure combining the basic operations of evo-platform's `FileSystem` (creating a temporary file, writing, flushing, replacing, metadata) with evo-encoding's encoding (06 §2). evo-platform maps Win32 error codes to kinds of replacement failure before returning them to the procedure. This lets the fake file system inject failures per error code (09 §2.3). Writing the settings file uses the same procedure (ADR-0038). However, settings and swap use the version that does not ask the user (§5.5, ADR-0044). **Only one save job runs per document**, and a second request waits until the previous job finishes (confirmed, ADR-0044).

### 5.1 Procedure (Windows)

1. **Check that saving is possible**: loading and the round-trip check have finished (§4.4). Documents opened read-only cannot be saved.
2. **Write to a temporary file while encoding**: create a temporary file (`.<name>.evoeditor-<random>.tmp`) in the same folder, and write the text in chunks while encoding it with the encoding, BOM and line endings from opening (or as changed in §4.5). Compute the hash (xxh3) of the written bytes at the same time. If a character that cannot be represented is found, delete the temporary file, stop, and return the position. The user chooses between moving to that position, saving in another encoding (such as UTF-8), and cancelling the save (NFR-104).
3. **Flush**: `FlushFileBuffers` the temporary file.
4. **Check for external changes**: open the original file by handle and compare the comparison values (table below) with the record. If they differ, do not overwrite; show a diff and let the user choose (NFR-106). If the original file has disappeared, that is also treated as an external change ("Loss of the original file" below).
5. **Replace**: replace the original file with the temporary file using `ReplaceFileW`. **Always pass a backup name (`lpBackupFileName`)** (`.<name>.evoeditor-<random>.bak`, in the same folder). Without a backup name, a failure with `ERROR_UNABLE_TO_MOVE_REPLACEMENT` leaves the original file gone. `REPLACEFILE_WRITE_THROUGH` is not passed (Microsoft's documentation says it is "not supported"). On failure, follow the table in §5.3.
6. **Check the old version**: compare the comparison values of the old version moved aside by the replacement (the backup) with the record from opening. If they differ, the file may have been changed externally after step 4 and that change overwritten. Tell the user so, **keep the old version without deleting it**, and show where it is.
7. **Flush the result**: reopen the replaced file and `FlushFileBuffers` it (instead of `REPLACEFILE_WRITE_THROUGH`).
8. **Cleanup**: if the old version matches the record, delete the backup. If it cannot be deleted, treat the save as successful and report where the backup remains.
9. **Take the comparison values again**: take the modification time, size and file ID again from the written file. For the hash, use the value computed in step 2. Without this, the next save would wrongly judge "changed externally".
10. **Return the result**: return the result to the core as an event, with the version number it was based on. The core records the "saved point" not by version number but by **position in the undo history** (§3, ADR-0044). If the document was edited during the save (the current version number is newer), it stays unsaved, based on the difference from the history position of the saved version. There is one save job per document, so results never arrive out of order.

#### Values compared for external changes

| Value | Reason |
|---|---|
| Modification time | Basic detection. FAT32 has only 2-second precision, so this alone is not enough |
| Size | Cheap to compare |
| File ID (volume serial number and `FileIdInfo`) | Another editor's atomic save (replacement) changes the ID even when content and time are close |
| Hash (xxh3) | The final check when time precision is coarse. Computed by reading the original file only when the other three are all the same (if they differ, a change is already known). Taken only when checking documents on coarse-timestamp file systems (FAT and the like) and just before saving (step 4; on any file system). Not taken when returning to the screen (`Focus`) (ADR-0044) |

- On file systems whose file IDs are not reliable (network drives and the like), IDs are not compared (ADR-0044).
- Just before replacement (step 4), check once more through the handle. This is separate from the checks on opening and on gaining focus (`Focus` in 05 §3).
- **The remaining gap**: a small gap remains between the check in step 4 and the replacement in step 5, in which another process could write. By comparing the old version in step 6 and keeping it, content is not lost. The gap itself is not removed (Windows has no way to check and replace in one operation).

#### Loss of the original file

If the original file does not exist when trying to save (step 4) or at replacement (`ERROR_FILE_NOT_FOUND`), it is treated as an external change and not as overwritten. The user is told "the original file was deleted or moved externally" and chooses from the following.

- Create it new at the same path (move the temporary file to the original name with `MoveFileExW`, without replacement)
- Save as
- Cancel the save (delete the temporary file)

#### What changes on replacement

| Item | After replacement |
|---|---|
| Content | The new version |
| Attributes, ACL, creation time | Kept (NFR-101) |
| Alternate data streams (Zone.Identifier and so on) | Whether they are kept is checked on a real machine (06 §3.3) |
| **Owner** | **Changes to the person who saved** |
| **File ID** | **Changes** (becomes the temporary file's ID). Other programs that track the file by ID will see it as a different file |
| Hard links | Broken. That is why files with hard links are not replaced (§5.2) |

### 5.2 When replacement is not possible (direct write)

In the following cases, replacement is not used; instead, **a backup is made first and then the original file is written directly** (NFR-102).

- Places where `ReplaceFileW` fails, such as some network drives and WSL's DrvFs
- Files with hard links (replacing breaks the links)
- When there is no permission to write to the folder, so the temporary file cannot be created, but the file itself can be written (v0.6.12. **Confirmed**, ADR-0092). Whether it can be written is checked before making the backup, by opening it without truncating

The procedure is as follows (confirmed, ADR-0029).

1. Encode the text once without writing, to check that there are no characters that cannot be represented (so the write is never stopped after it has started).
2. Check for external changes (the same as step 4 of §5.1).
3. Copy the original file to `.<name>.evoeditor-<random>.bak` on **the same volume** (the same folder), flush it, and check that its hash matches the record. When the copy cannot be made because there is no permission to write to the folder, put it in the same folder as the marker in the per-PC location (v0.6.12. **Confirmed**, ADR-0092).
4. Atomically write a **"saving" marker** to the per-PC location (`%LOCALAPPDATA%\evoeditor\`, ADR-0038). It contains the target path, the backup path, the hash of the backup (the old version) and the hash of the content to be written.
5. Open the original file and write from the beginning **without truncating it first**. After writing, set the length with `SetEndOfFile` and `FlushFileBuffers`.
6. Take the comparison values again (step 9 of §5.1). With this method, the owner and file ID do not change, and hard links are kept.
7. Delete the backup, and finally delete the marker.

If anything fails partway, show where the backup is (§5.3).

When restoring from the backup and replacement is not possible, the contents of the backup are likewise written directly to the original file (v0.6.12. **Confirmed**).

**If the marker remains at the next start** (the process crashed or power was lost while writing), the following is done during startup (§8.2).

| State of the target file | Handling |
|---|---|
| Its hash matches "the content that was to be written" | Writing had finished. Clean up the backup and the marker, and report it |
| Otherwise (partly written, missing) | Show the diff against the backup, and let the user choose "Restore from backup / Keep it as it is (keep the backup) / Decide later (keep the marker)" |
| No backup | Do not delete the marker; report the target path and that there is no backup |

Symbolic links are written to their target. Read-only files are not written; this is reported and the user chooses whether to remove the attribute and save.

### 5.3 How failures are reported

**Confirmed** (ADR-0029). On failure, report accurately **what happened to the original file**. "The original file is unchanged" may only be said when the original file was never touched. For failures not in the tables, re-examine whether the original path, temporary file and backup actually exist, and never say "safe" by guessing.

Failures in replacement (§5.1):

| Stage / error code | Original file | Temporary file | Backup | Message (summary) | What happens next |
|---|---|---|---|---|---|
| Creating the temporary file (no permission to write to the folder, but the original file can be written) | Unchanged | Not created | None | Nothing is reported | Move to the direct-write procedure (§5.2) (v0.6.12) |
| Creating the temporary file (other than the above: path too long, and so on) | Unchanged | Not created | None | Could not save. The original file is unchanged. Reason | Suggest save as |
| Writing (`ERROR_DISK_FULL`, `ERROR_HANDLE_DISK_FULL`, and so on) | Unchanged | Deleted | None | Could not save (not enough free space, and so on). The original file is unchanged | Delete the temporary file, then report |
| Flushing the temporary file | Unchanged | Deleted | None | Same as above | Same as above |
| Sharing violation (`ERROR_SHARING_VIOLATION`, `ERROR_LOCK_VIOLATION`) | Unchanged | Deleted | None | Could not save because another program is using it. The original file is unchanged | Retry a few times at short intervals (about 1 second in total), then report (06 §3.3) |
| `ERROR_ACCESS_DENIED` | Unchanged | Deleted | None | No permission to write. The original file is unchanged | Suggest save as |
| `ERROR_UNABLE_TO_REMOVE_REPLACED` | Unchanged (under its original name) | Remains under its own name → deleted | Not created | Could not replace the original file. The original file is unchanged | Retry as for a sharing violation, then report |
| `ERROR_UNABLE_TO_MOVE_REPLACEMENT` (a backup name is passed, so both keep their names) | Unchanged | Remains under its own name → deleted | Not created | Same as above | Same as above |
| `ERROR_UNABLE_TO_MOVE_REPLACEMENT_2` | **Moved to the backup name** (not at the original path) | Remains under its own name (the new content, having inherited the original's attributes and streams) | The original file itself | (If restored) Could not save. The original file was moved back to its place. (If not) The original file is at <backup path>, and the new content is at <temporary file path> | Move the backup back to the original path with `MoveFileExW`. If that fails, delete neither |
| `ERROR_FILE_NOT_FOUND` (no original file) | Missing (deleted externally) | Remains | Not created | The original file was deleted or moved externally | "Loss of the original file" in §5.1 |
| Flushing after replacement (step 7) | Replaced with the new content | None | Kept | Saved, but writing to disk could not be confirmed. The old version is at <backup path> | Do not delete the backup |
| Old version differs from the record (step 6) | Replaced with the new content | None | Kept | Saved, but content changed externally just before may have been overwritten. The old version is at <backup path> | Do not delete the backup. Make it possible to show the diff |
| Cannot delete the backup (step 8) | Replaced with the new content | None | Remains | Saved. Could not delete the backup (<backup path>) | Treat the save as successful |

Failures in the direct-write procedure (§5.2):

| Stage | Original file | Backup | Message (summary) | What happens next |
|---|---|---|---|---|
| Creating, flushing and checking the backup | Unchanged | Deleted if partly created | Could not save. The original file is unchanged | Do not proceed to the direct write |
| Writing the saving marker | Unchanged | Deleted | Same as above | Do not proceed to the direct write |
| Direct write, setting the length, flush | **May be partly written** | Kept | Saving failed partway. The original file may be damaged. The old version is at <backup path> | Keep the marker. Let the user choose whether to restore from the backup |
| Cannot delete the backup or marker | New content | Remains | Saved. Could not delete the backup (or marker) | Treat the save as successful |

Messages are returned to the core as message IDs and arguments, and translation is done by the frontend (ADR-0012). Paths and OS error messages are shown after removing control characters (ADR-0031).

### 5.4 Tests

The details are in 09 §2.3.

- Inject save failures **per error code** (each row of the tables in §5.3), and check that the state of the original file, temporary file and backup and what is reported are correct (confirmed, ADR-0029).
- Check that after crashing partway through a direct write, the next start can restore from the backup using the marker (confirmed, ADR-0029).
- Check each case of external change (differences in time, size or only the hash, a change of file ID, loss of the original file, a change just before replacement, retaking values after saving).
- Check round trips of encodings, line endings and BOMs with property tests and fuzzing.
- Check serialization of saves (the second job waits), the modified state when editing continues during a save, and rereading and re-merging settings (ADR-0044, 09 §2.3).

### 5.5 The version of writing that does not ask, and leftover temporary files

**Confirmed** (ADR-0044).

| Item | Design |
|---|---|
| Version that does not ask | The write procedure of §5.1 without the branches that let the user choose (the diff for external changes, unrepresentable characters, handling of the old version). Used for settings and swap. If replacement fails, the original is kept and only a record is made |
| Writing settings | Reread the settings file just before writing, merge our changes, then write (so changes by other processes or by hand are not lost) |
| Leftover temporary files | Temporary files (`.tmp`) and backups (`.bak`) left partway through the procedure are looked for before reading settings and when opening the user's files (§8.2, §8.3). When found, the user chooses whether to restore them, together with the "saving" marker of §5.2 |
| Long names (v0.6.18. **Confirmed**, ADR-0098) | When the name of a temporary file or a backup would be over 255 (UTF-16 units on Windows, bytes elsewhere), only the start of the original name is kept, and `~` and a hash of the whole name (16 digits) are added. When looking for leftover temporary files, the names of the files in the same folder are shortened in the same way to find the original file |
| Permissions of temporary files (v0.6.12. **Confirmed**, ADR-0092) | When replacing an existing file, the temporary file and the backup are created with 0600 on Linux, and the original permissions are copied after writing finishes. This keeps other users from reading the contents while they are being written. New files follow the umask |
| FAT and exFAT | Atomic replacement is not guaranteed (06 §3.3). The search above makes it possible to find leftovers from a crash partway through |

### 5.6 File watching (v0.2)

**Confirmed** (ADR-0053). v0.1 checked for external changes only when returning to the screen (`Focus`) and just before saving. v0.2 watches the files of open documents and reports changes at once. The way of checking (the comparison values in §5.1) and the check just before saving do not change. Watching only adds more "triggers for checking".

| Item | Content |
|---|---|
| What is watched | Only open documents that have a path. Instead of the file, **the parent folder is watched non-recursively** and filtered by name (because other editors' atomic saves replace the file). Several documents in the same folder share one watch. When a document is closed, its watch is removed |
| Places not watched | Network drives, WSL's DrvFs, removable drives. As in v0.1, these are checked only when returning to the screen and just before saving. The decision is made by `Watcher` in 06 §2 |
| Implementation | evo-platform's `Watcher` (notify. 06 §2). evo-app's watch thread receives events and passes them to the Core as shell notifications (05 §3.2) |
| What is passed to the Core | Only "this path may have changed" (kinds: changed, removed, renamed, watch overflowed). Neither text nor comparison values are passed |
| Coalescing | For notifications about the same document, wait 300 ms (proposal) after the last notification and check only once (a timer. 05 §6.2). Even if many notifications arrive from a save or a git switch, there is only one check |
| How to check | Issue v0.1's `CheckExternal` job (the comparison values of §5.1) for that document. After our own save the comparison values have been retaken (§5.1), so notifications from our own saves cause nothing. Notifications that arrive during a save job are checked after the save finishes |
| Watch overflow | It is unknown which document changed, so all watched documents are checked |

How results of the check are handled (§5.1 and NFR-106. Changes from v0.1):

| Result | Documents without unsaved changes | Documents with unsaved changes |
|---|---|---|
| Content changed | If the setting `files.auto_reload` (default true) is true, **reload automatically**. It can be undone with one undo, and a Notice reports it. If false, ask as in v0.1 | The same prompt as v0.1 (Reload / Show diff / Ignore) |
| Removed, renamed | Report with a Notice as in v0.1. The document is not closed and is not marked unsaved. Saving follows "Loss of the original file" in §5.1 | The same |

- Prompts for documents in background tabs are shown when that tab is brought to the front (05 §2.5.3). The tab gets a mark.
- Automatic reload uses the load procedure (§4) as is. The encoding from opening is used as a clue (§4.2. Changed in v0.6.19 from "not detected again". **Confirmed**, ADR-0099). If it has changed, the encoding of the document changes too and a Notice reports it. If the round-trip check fails, the file is not reloaded and a prompt is shown. Reloading by hand (`file.reload`) works the same way.
- Documents being loaded ignore watch notifications and are checked once after loading finishes (ADR-0032's "cancel on external change" stays as is).
- Folders in the tree (v0.6.11. **Confirmed**, ADR-0090): do not reread on every notification; collect the folders that changed. Read them together 100 ms after the first notification, and while notifications continue, leave 500 ms after the previous read. It does not wait for notifications to stop, so the list does not stay old even when they continue for a long time, as in a build.

### 5.7 Following the end (v0.6.16)

**Confirmed** (ADR-0096, FR-122). `view.toggle_follow` (Ctrl+K Shift+L). It can also be started with the argument `--follow`.

| Item | Details |
|---|---|
| Starting | Only for a document that has a location and no unsaved changes. The cursor moves to the end. The undo history is dropped |
| While following | Read-only. The confirmation for external changes (§5.6) is not shown. No swap is written |
| When it checks | Every 0.5 seconds, and when a watch notification arrives. The 0.5-second check only looks at the file size, and does nothing if it has not changed |
| Reading | Reads only from where it stopped before. If it is cut in the middle of a character, it waits for the rest. The encoding is that of the document. If it is not decided yet, it is detected at the start (§4.2). If everything so far was ASCII and assumed to be UTF-8, it is decided again at the first line with a non-ASCII character |
| Scrolling | Only views whose cursor is at the end scroll with the additions. Moving the cursor up stops it, and moving to the end of the document (Ctrl+End, Ctrl+K End) starts it again |
| The file got smaller or was replaced by another | Read again from the start, and report it (log rotation) |
| The file disappeared | Keep the current text and wait. When a file with the same name appears, read it from the start |
| Large files | The text held is limited to 10 MB (NFR-205). If the file is larger at the start, the last 10 MB are read from the beginning of the next line. Beyond the limit, the oldest quarter is dropped. Line numbers count from the start of what was read |
| Ending | `view.toggle_follow` again. The file is read normally (§4) and becomes editable. The cursor stays on the same line, or at the end if the line cannot be found |

- A file that is written to continuously stops with "changed while loading" when opened normally (§4.4). Its end can still be followed from that document.
- Language servers and the Git change markers get the text held while following. It never exceeds 10 MB, so the rules for highlighting (§9.3) do not change either.
- **Tests**: a cut in the middle of a Shift_JIS character, UTF-16, the middle of a CRLF, truncation and replacement, disappearing and coming back, the lines when the limit is exceeded, not moving when the cursor is partway, and editing and saving after it ends.

## 6. Recovering from crashes (swap)

The swap format writes the whole text (confirmed, ADR-0027). How it is written and its confidentiality follow ADR-0030 (confirmed).

| Item | Design |
|---|---|
| Location | Per-PC `%LOCALAPPDATA%\evoeditor\swap\`. The portable version uses the same place, and swap files **do not travel** (confirmed, ADR-0038). On Linux, `$XDG_STATE_HOME/evoeditor/swap/` (06 §9.1, ADR-0054). macOS is the same as Linux (06 §9.3, ADR-0101) |
| File name | A hash of the original path plus a per-process identifier (process ID and creation time). The path is never shown in plain text in the file name (ADR-0030, ADR-0044). Unnamed documents get a random name. After save as, the old swap is deleted. If the new name matches a confidential pattern, the swap is deleted at once and not written again |
| Permissions | Swap files and their folder are created with an explicit DACL readable only by the user (inheritance broken). If the original file is EFS-encrypted, the swap is also created as an EFS-encrypted file (ADR-0044; replaces the DPAPI of ADR-0030). If the swap cannot be written, this is reported in the status bar |
| Files not written | No swap is written for files matching patterns in the settings. The default is `.env`, `*.pem`, `*.key`, `*.kdbx`, and so on (ADR-0030, ADR-0036) |
| When it is written | When there are unsaved changes, after a fixed time (proposal: 2 seconds) once editing stops (NFR-105). Nothing is written if the version number has not changed since the last write. Deleted when saved. Deleted only when the saved version is the same as or newer than the version written to the swap, and the deletion is also requested from the swap thread, in order with the writes (never delete while writing, never write an old version after deleting. ADR-0044). Not written until loading finishes (§4.4). For files over the limit, the interval is lengthened (§4.6) |
| How it is written | ropey's O(1) clone of the text and the version number are passed to the swap thread to write (§1.4). The previous good swap is not overwritten; write under another name, then replace (atomic write). The text is written in order, chunk by chunk, without making a full copy (v0.6.12. ADR-0092) |
| Content | The original path, records such as the encoding (from v0.6.21, also the codes of characters that have two codes. §4.1), the hash of the original content, the version number, and the whole text (ADR-0027) |
| On panic or console close | Only finish writing the clone already handed to the swap thread. Do not go and read a possibly broken state (the core's text) (ADR-0030). For large files, writing is not guaranteed |
| At startup | If remaining swap files are found, show the diff against the original file and let the user choose to recover or discard. **If declined, delete at once**. Swap files of living processes are excluded from the recovery candidates (ADR-0044) |
| Old swap files | Those past a time limit (proposal: 30 days) are reported at startup and deleted |
| Opening twice | The swap records the pair of process ID and **process creation time**. Whether another process is editing the same file is decided by this pair (process IDs are reused). When the same file is opened in two processes, a warning is shown and the one that opened later opens read-only (it can be edited if the user says so explicitly. ADR-0044). One "being edited" marker is kept per open file. When a file is closed or saved under another name, only the marker of that file is removed (v0.6.12. **Confirmed**, ADR-0092) |

## 7. Search and replace

- regex is the default engine, and regex-cursor searches the rope without copying it (ADR-0013). Search jobs receive ropey's O(1) clone of the text and the version number (§1.4).
- For search-as-you-type, the visible range is searched first, and the rest by a job. There is a limit on the number of results. If results are for an old version number, positions are mapped through the change sets in between.
  - **Large documents** (v0.6.18. **Confirmed**, ADR-0098): on each key, only 4 MB from the starting point is searched on the spot. If nothing is there, the match after the starting point is selected once the job that counts matches has finished. It is not selected if the field was closed, or the word, the document or the starting point changed while waiting. In documents of 4 MB or less, the search goes to the end on the spot as before.
  - When counting has finished for the current text and the current conditions, moving to the next and previous match picks from the counted matches. The result is the same as searching again.
  - The counting job can be cancelled at once even while it is searching a text that has no match at all.
- The regex engine cache has a limit (confirmed, ADR-0039).
- When searching from the middle, walk the tree of the text and move directly to that position, without reading from the beginning (v0.6.12. **Confirmed**, ADR-0092). The job that counts matches and the "Replace all" job can be cancelled partway. When the field is changed, counting for the previous term stops.
- **"Replace all"**: the replacement change set is made by the search job, and the core only applies it once (confirmed, ADR-0035). It is one transaction and can be undone with one undo. If the job result's version number differs from the current version number (the document was edited during the replace), the result is discarded and this is reported (not mapped, because if the replacement overlaps the edits, its meaning changes).
- **Rules** (confirmed, ADR-0046): case sensitivity, whole words and regular expressions can be toggled.
  - Line endings: `^` and `$` match at any line ending (CR, LF, CRLF). `.` does not match a line ending.
  - Multiple lines: matches across several lines are allowed. `\n` in a pattern matches any line ending in the document (CR, LF, CRLF).
  - Replacement syntax: `$1`, `${name}`, `$$`. Line endings in the replacement string are converted to the document's line ending (§8.5).
  - Wrap-around: if nothing is found up to the end, continue from the beginning, and report it in the status bar.
  - Replace all: combined into one undo ("Replace all" above).
  - Number of matches: the limit is 100,000 (confirmed, ADR-0048). Search stops counting at the limit and shows "100,000 or more". Moving to the next and previous match still works. Replace all replaces nothing if matches exceed the limit, and reports the reason.
  - fancy-regex is not included in v0.1 (backreferences and lookahead cannot be used).
- **Search ignoring full-width/half-width and similar differences** (FR-203) uses a copy normalized for search and a map back to the original positions. The copy is **made and discarded per chunk**, not for the whole text (confirmed, ADR-0039). Chunks are split at line boundaries. The handling of matches across chunks and the details of the normalization rules are not started.
  - **v0.2 implementation** (2026-12-17, proposal. The memory goal of ADR-0039 is unchanged): make neither a copy nor a map; instead, expand each character of the pattern into an alternation of "equivalent spellings" (for example `が` → `が|ガ|ｶﾞ`) and search the text as is with regex-cursor. Positions stay those of the original text, so the chunk-boundary problem does not arise, and memory does not grow.
  - What is treated as equivalent: full-width and half-width letters, digits and symbols, full-width and normal spaces, hiragana, katakana and half-width katakana (including half-width voiced and semi-voiced mark pairs), kana followed by a combining voiced or semi-voiced mark (U+3099, U+309A) and the single character (v0.6.20, ADR-0101), and full-width and half-width forms of the long vowel mark, punctuation and corner brackets. Upper and lower case follow the "case sensitive" toggle. When a half-width katakana is followed by a voiced or semi-voiced mark, the two are taken as one character, and the first half alone does not match (v0.6.23. Confirmed, ADR-0105).
  - In regex search, only non-ASCII characters outside character classes (`[...]`), repetition counts (`{...}`) and right after `(?` are expanded. ASCII characters cannot be told apart from syntax, so they are not expanded (to also match full-width letters, use plain-text search).
  - Toggled with Ctrl+K K (`search.toggle_width_insensitive`) in the input field.
- **Fewer steps to enter a search** (v0.6.9. **Confirmed**, ADR-0088):
  - When search or project-wide search opens, the selection is put in the field if it is within one line; otherwise the word at the cursor (to the right of the cursor, or else to the left). All of it is selected. When there is no word, or when the selection covers two or more lines, the term searched for last is put in.
  - Up to 50 search terms and 50 replacement terms are remembered while running. ↑ in the field goes to the previous term, and ↓ to the newer one. ↓ from the newest one goes back to the text being typed. The same term is kept as one. Terms are remembered when accepted, when going to the next or previous match, when replacing, and when a changed field is closed.
- **Replacing only inside the selected range** (v0.6.9. **Confirmed**, ADR-0088): when replace opens with a selection covering two or more lines, only that range is the target. Ctrl+K S in the field (`search.toggle_in_selection`) switches it. Without a selection it cannot be switched, and this is reported. When used while the field is not open, it opens the replace field with the selection as the target.
  - Only matches that lie entirely in the range are counted, highlighted, moved to, and replaced. `^` and `$` are decided by the lines of the document, not by the ends of the range.
  - The range is mapped through edits. It is forgotten when the field closes. The range is shown faintly with the decoration `search.scope`.

### 7.1 Diff in v0.1

**Confirmed** (ADR-0046). The scope is comparing two files, or a buffer against its saved content, line by line (imara-diff). The result is shown in a read-only temporary view with `DiffLine` decorations (05 §5). In-line diff (`DiffInline`), hunk operations and side-by-side display come in v0.2. Built in M2 before search and replace (08). The diff shown when choosing whether to recover a swap (§6) also uses this mechanism.

How large documents are compared (v0.6.18. **Confirmed**, ADR-0098):

- Before comparing, the equal lines at the start and the end are taken off, and only the differing part is compared. The lines taken off are still treated as equal lines in the counts and the display. The way equal lines are paired may differ from comparing without taking them off, but applying the added and removed lines always gives the right text (checked by tests).
- When the differing part is over 20,000 lines on both sides, the Myers method is used instead of Histogram.
- The value used to check whether lines are equal does not depend on the chunk boundaries of the tree of the text. The same goes for the Git changed lines (§10.2), which are compared without line endings.
- The parts of the left text that equal the right text are held by sharing the tree of the right text. Editing one does not change the other.

### 7.2 Project-wide search (v0.4)

**Confirmed** (ADR-0056, FR-204). Searches under the opened folder (05 §2.7).

- `search.in_project` shows the input field. The conditions are the same as for search in §7 (case, word, regex, full-width/half-width, and so on), plus a file-name filter (glob, several separated by `,`; a leading `!` excludes).
- The list of files is made with the ignore crate, and files matched by .gitignore and the like are excluded (the same decision as 05 §2.7). Ctrl+K I in the input field (`search.toggle_include_ignored`) includes them.
- The search runs as a background job. Files are read one at a time, and files over 2 MB (ADR-0055) and files judged not to be text (§4.3) are skipped. The encoding is detected as in §4.2. Open documents are searched in their unsaved text rather than in the file.
- Results are shown in a read-only results tab, grouped by file, with line numbers and part of the line. Enter opens the match's position in that file. The limit on results is 10,000 (proposal). Beyond that, the search stops and shows "10,000 or more".
- Editing remains possible during the search. Esc or `search.cancel_project` stops it. Even when stopped, the results so far are kept.
- Replace is not included in v0.4 (a safety specification for rewriting many files at once is needed).
- Replacing uses the conditions the list was made with. Even if the search conditions change while the list is being checked, nothing other than what is listed is replaced (v0.6.23. Confirmed, ADR-0105).
- Details decided in implementation (v0.4 implementation. **Confirmed**, checked by the user on 2026-12-18): a line is shown as one result line however many matches it has (the destination is the first match in the line). Results are added in batches every 150 ms. The key context of the results tab is `results` (Enter opens, Esc stops).
- Searching in parallel (v0.6.11. **Confirmed**, ADR-0090): first collect the list of files, then read and search them with as many threads as there are CPUs (up to 8). Results are shown in the order of the file list. The limit on their number is also counted in that order, so the results are the same as when searching with one thread. When stopped, every thread ends at the file it is reading. Whether a file is an open document is decided with the path comparison (§1.5).
- Leaving out files without the word first (v0.6.22. **Confirmed**, ADR-0104): before decoding, look for the word in the raw bytes of the file. A file that certainly does not have it counts as "searched, no match". The results are the same as when every file is decoded.
  - Used for words that are not regular expressions, that tell full-width from half-width, and that have no line breaks.
  - If the word is only ASCII, look for its bytes. The same goes for ignoring case. In every encoding ASCII characters are written as the same bytes, so if the bytes are not there, neither is the word. However, when ignoring case, `k` and `s` also match `K` (U+212A) and `ſ` (U+017F), so with a word that has `k` or `s`, those two characters are also checked to be absent (this can be checked only in UTF-8 or all-ASCII files, so other files are not left out).
  - If the word has a non-ASCII character, leave out files that are all ASCII.
  - Files with NUL (UTF-16, or not text) or ESC (ISO-2022-JP) are not left out, and are read as before.
  - A file that could not be left out is read from the start again while it stays open, so it is not opened twice.
- When opened from results (added in v0.4.8, addendum to ADR-0065. **Confirmed**, decided by the user on 2026-12-19): the match at that position is selected (cursor at its end), and the other matches in the file are highlighted and counted, the same as in-file search (the start of §7). Esc clears the highlights. F3 and Shift+F3 move to the next and previous match.
- When no folder is open (v0.6.9. **Confirmed**, ADR-0088): search under the folder of the current file. If the current document has no location (new), report that a folder should be opened.

### 7.3 Extracting lines (v0.6.15)

**Confirmed** (ADR-0095, FR-205). `search.extract_lines` (Ctrl+K Shift+F).

- The condition is asked for in the same field as search. The toggles for case, whole words, regular expressions, and full and half width, and the terms used before, are also the same. However, the "replace all" key does not work in this field. In addition, "Not matching" (`search.toggle_invert`, Ctrl+K N in the field) can be switched. The term filled in at first is also the same as in search.
- On Enter, the matching lines are collected in order and shown in a new tab without a name. The original document does not change. When a match spans several lines, all of them are included.
- The encoding, BOM and line endings of the new document follow the original. The contents of the lines do not change.
- If two or more lines are selected, only those lines are searched.
- The lines are collected by a background job, which is dropped when the original document is closed. If no line matches, this is reported without making a tab. Otherwise the number of lines is reported.
- In table view (§2.5), it works on records, and the heading (the first record) always comes first. The new document is also shown as a table with the same delimiter.
- **Tests**: combinations of the toggles, inversion, CRLF, a last line without a line ending, carrying over Shift_JIS, records with line endings inside quotes.

### 7.4 Character check (v0.6.15)

**Confirmed** (ADR-0095, FR-305). `view.check_characters` (Ctrl+K Shift+C).

- The whole document, or the selection if there is one, is checked by a background job, and the results are shown in a list tab. The original document does not change until the user decides to fix it.
- **Kinds** (when a character falls under two or more, the one higher in the table is used):

| Kind | Contents | Fixed form | Marked at first |
|---|---|---|---|
| Cannot be saved | Characters that the current encoding cannot represent, and those that become another character when saved and opened again (`¥` and `‾` in Shift_JIS, and so on) | A character of the same appearance that can be represented, if any (〜 → ～, − → －, — → ―, and so on) | If there is a fixed form |
| Separated voicing marks | Kana + a combining voiced or semi-voiced mark (U+3099, U+309A) | The single character (`が`) | Yes |
| Half-width katakana | A run of half-width katakana and punctuation. A run is one item | Full width (`ｶﾞ` → `ガ`) | Yes |
| Vendor-specific characters | NEC and IBM extensions, enclosed characters and squared words that are not in JIS X 0208 (① ㈱ ㍉ № 髙 and so on) | A settled way of writing, if any (`(1)`, `(株)`, `ミリ`, `No.`). None for kanji | No |
| Look-alike characters | The table below | The table below | No |

- Rules for **look-alike characters**:

| What is found | Fixed form |
|---|---|
| `―`, `—`, `–`, `−`, `‐`, `-`, `─`, `－` after katakana. Not when followed by a half-width letter, digit or space, or when the same symbol repeats | `ー` |
| `ー`, `―`, `—`, `─` between digits | `-` |
| The kanji `力`, `夕`, `工`, `二`, `口`, `八`, `卜`, `一`, `才`, `千`, `三` between katakana | `カ`, `タ`, `エ`, `ニ`, `ロ`, `ハ`, `ト`, `ー`, `オ`, `チ`, `ミ` |
| The katakana `カ`, `タ`, `エ`, `ニ`, `ロ` after kanji and not followed by katakana. Not the `カ` of counting words such as 「三カ月」 and 「数カ国」, nor when the kanji before is itself a stray in a katakana word (the `タ` of 「コンピュ一タ」) | `力`, `夕`, `工`, `二`, `口` |
| `ヘ`, `ベ`, `ペ` not next to katakana | Hiragana |
| Cyrillic and Greek letters of the same shape mixed into a word in Latin letters | Latin letters |
| Spaces other than ordinary ones, such as the no-break space (U+00A0) | A half-width space |
| Zero-width spaces (U+200B, U+2060, U+FEFF not at the start of the document, U+00AD) | Removed |
| Symbols of the same shape mixed in one document (`〜` and `～`, `―` and `—`, `−` and `－`, `‖` and `∥`) | The more frequent one. In a tie, `～`, `―`, `－`, `∥` |

- These are only hints that look at the characters before and after, and correct uses can be among them. That is why they are not marked at first.
- **List**: for each kind there is a heading row (mark, name, count), and below it rows with "mark, line:column, current character and code → fixed form and code, surrounding text". Items without a fixed form are shown with `[!]` and cannot be marked.
- **Operations** (context `char_check`): Space toggles the mark (on a heading row, all of that kind), Enter goes to that position in the document, Ctrl+D (Ctrl+Enter) fixes the marked ones, F5 checks again, and Esc closes. Using `view.check_characters` again while still at the position opened with Enter returns to the list with the marks kept.
- The fix is one edit, and one undo takes it back. After the fix, the document is checked again and what remains is shown. If the document changed after the check, nothing is fixed; it is checked again and this is reported. If the document was closed, this is reported.
- The limit is 10,000 items. Beyond that, the items up to the limit are shown and this is reported. The rest appears in the check after a fix.
- Read-only documents can also be checked (but not fixed).
- **Tests**: a table of what is and is not found for each kind, Shift_JIS and UTF-8, a selected range, the text after a fix, undo, an outdated list, the limit.

## 8. Startup, opening, exit

**Confirmed** (ADR-0036). All values in the tables of this section follow ADR-0036.

### 8.1 Command line

| Argument | Behavior |
|---|---|
| (none) | Start with a new empty document |
| `<file>` | Open that file. v0.1 has no tabs, so if several are passed, only the first is opened and the user is told the rest were not opened. v0.2 opens all of them in tabs (05 §2.5.3. ADR-0053) |
| `<file>:<line>`, `<file>:<line>:<column>` | Open that file and go to the line and column (both counted from 1; columns in graphemes). If a file with exactly that name exists, it is treated as a file name, not a line (v0.6.8. ADR-0087. Confirmed) |
| `-` | Read standard input into a document without a name (v0.6.16. §8.9. ADR-0096. Confirmed) |
| `--follow` | Follow the end of the given files (v0.6.16. §5.7. Confirmed). Has no effect on `-` and folders |
| `--encoding <name>` | Open with that encoding without detection (stage 0 of §4.2). The name is accepted as an encoding_rs label (`shift_jis`, `euc-jp`, `utf-16le`, and so on). For an unknown name, show the reason and do not start (proposal) |
| `--version` | Print the version and the settings location, then exit (ADR-0041) |
| `--help` | Print usage and the settings location, then exit (ADR-0041) |
| `--log` | Write a log to the per-PC location (ADR-0038). Not written by default. Text, tokens and HTTP headers are not written |
| `--keys` | Print the key bindings in effect (defaults plus `keymap.toml`) to standard output in a form that can be pasted into `keymap.toml`, then exit. Nothing is written to the settings folder (v0.6.0. ADR-0078) |
| `--update` | Check for a new version, ask y/N, and update (v0.5. 06 §6.9) |

For unknown arguments, show the reason and a pointer to `--help`, and do not start (proposal).

Reading the arguments, and the calls that end without showing a screen, are collected in `cli` of evo-app. This includes `--git-credential` (06 §6.10) and `--git-sequence-editor` (§10.7.6), which git calls. The name and version of the product in the texts come from the product information (v0.7.0. Proposed, ADR-0116).

### 8.2 Startup order

**Confirmed** (ADR-0046). Done in the following order.

1. Read the arguments. `--version` and `--help` print here and exit, without creating folders.
2. Install the panic hook and the handling for Ctrl+C and console close (06 §6.2).
3. Check the terminal. If it is the legacy console (conhost), show a warning (ADR-0025). Set the terminal modes (06 §4.1).
4. Check the settings location (`evoeditor-config\` for the portable version, `%APPDATA%\evoeditor\` for the installed version) and create it if missing (ADR-0041, ADR-0110, 06 §6.1). Look for leftover temporary files (`.tmp`) and backups (`.bak`) (§5.5, ADR-0044). Backups in the per-PC location (§5.2) that no marker points to are deleted after one day (v0.6.12. **Confirmed**, ADR-0092). Read the settings. Unknown keys only produce warnings (NFR-502).
5. Decide the per-PC location and prepare logging (written only with `--log`).
6. If a "saving" marker remains, handle it according to the table in §5.2. Next, if swap files remain, handle them according to "At startup" in §6. Report and delete expired swap files.
7. Open the files from the arguments (§8.3). If a file is the same as a swap recovery candidate, ask first whether to recover. If it cannot be opened, report the reason and start with an empty document. A recovered document goes into the current tab if it is untouched, or into a new tab. It never replaces one recovered earlier (v0.6.23. Confirmed, ADR-0105).
8. Draw the first screen. Startup time (NFR-201) is measured until this drawing finishes (ADR-0040, 09 §5). Loading continues after the first screen (§4.1).

Reading the settings in step 4, and steps 6 and 7, are the same for the terminal and a GUI, so they are collected in `startup` in evo-app. Preparing the terminal or window and applying the theme stay in the executable (v0.6.27. ADR-0109. The order does not change). Step 1, and the part of step 5 that starts the log, also moved to evo-app in v0.7.0 (`cli` and `startup`. Proposed, ADR-0116).

### 8.3 Opening

| What is being opened | Handling |
|---|---|
| A path that does not exist | Opened as a **new file**. The file is created when saved (if the folder does not exist at that time, this is reported then) |
| A folder | v0.1 and v0.2 report the reason and do not open it. v0.3 opens the file tree with that folder as its root (05 §2.7, confirmed in ADR-0054). When files and folders are passed together, the first folder becomes the root and the files open in tabs |
| No permission | Report the reason and do not open |
| Locked by another process (sharing violation) | Report the reason and do not open |
| Not text | §4.3 |
| Reserved names (`CON`, `NUL`, and so on) | Report the reason and do not open (06 §3.1) |
| Something that is neither a regular file nor a folder (named pipes, sockets and devices on Linux) | Report the reason without opening it, because opening may wait for the other side and never return (v0.6.12. **Confirmed**, ADR-0092) |

- v0.1 shows only one document. When opening (Ctrl+O) while the current document has unsaved changes, the user chooses "Save / Don't save / Cancel" as in §8.6. v0.2 opens in a new tab, so it does not ask (05 §2.5.3. ADR-0053).
- When opening the user's files, leftover temporary files (`.tmp`) and backups (`.bak`) for that file are also looked for (§5.5, ADR-0044).
- If another evoeditor process is editing the same file ("Opening twice" in §6), show a warning, and the one that opened later opens read-only (ADR-0044).
- Messages giving reasons for opening failures may include OS error messages, but with control characters removed (ADR-0031).

### 8.4 Defaults for new files

| Item | Default |
|---|---|
| Encoding | UTF-8, **without BOM** |
| Line ending | CRLF on Windows, LF on other OSes (ADR-0022, ADR-0066). Can be changed in the settings |

These defaults are used both when opening a path that does not exist (§8.3) and when starting without arguments.

### 8.5 Line-ending rules

| Case | Line ending for new input |
|---|---|
| New file | The default from the settings (CRLF on Windows, LF elsewhere. ADR-0022, ADR-0066) |
| Existing file with one or more line endings | The most common line ending in the file |
| Existing file with equal counts of each kind | Chosen in the order CRLF, LF, CR |
| Existing file with no line endings | The same default as for new files (CRLF) |
| Pasted strings | Line endings in the string are converted to the document's line ending decided by the rules above (supplement to ADR-0022) |

Existing line endings are not rewritten (§1.1). However, when the user chooses a line ending with `file.set_eol` (05 §3.3), the whole file is aligned as one edit that changes only line endings (undoable with one undo. **Confirmed**, ADR-0048, ADR-0100). Undo and redo also restore the line ending kind of the document and the "mixed" mark (v0.6.19. **Confirmed**, ADR-0100).

### 8.6 Exit

| Situation | Handling |
|---|---|
| Quit (Ctrl+Q) with no unsaved documents | Exit as is |
| There are unsaved documents | For each document, the user chooses "Save / Don't save / Cancel" |
| "Save" | Save with the procedure in §5. New documents without a name use "Save as". **If saving fails, do not exit** |
| "Don't save" | Ask the swap thread to delete that document's swap, then exit (§6) |
| "Cancel" | Cancel the exit |
| During a file operation (v0.6.11. **Confirmed**, ADR-0090) | Before asking about unsaved documents, let the user choose "Wait, then quit", "Stop it and quit", or "Go back" (05 §2.7.1). Either way of ending leaves no half-written file. If, after waiting, something failed or could not go to the trash, do not exit, and say so |
| A task or an external command is running (v0.6.16. Confirmed. ADR-0096) | Before asking about unsaved documents, let the user choose "Stop and quit" or "Go back" (§12.2) |
| There are documents being loaded | They cannot be saved (§4.4), so cancel loading and exit. Documents being loaded are read-only (ADR-0046, ADR-0051) |
| Console close, logoff, shutdown | No confirmation is possible, so leave it to the swap (§6, 06 §6.2) |

### 8.7 Session restore (v0.4.6)

**Confirmed** (ADR-0063).

| Item | Content |
|---|---|
| When it is saved | On normal exit (with `app.quit`, after the unsaved-changes prompts). Not saved on console close or abnormal exit (the previous one remains) |
| When it is restored | When neither files nor folders are passed at startup, and `session.restore` is true. When they are passed, nothing is restored (on exit, the state of that run overwrites it) |
| Location | `session.toml` in the per-PC location (06 §6.1). Written atomically (06 §3.3). Readable only by the user (the same as swap files. NFR-108). It has a format version (`version = 1`); if it cannot be read or the version is newer, show a warning and do not restore |
| What is saved | The tree's root path and whether it is shown. The split tree (orientation and order of panes). For each pane, the order of tabs and the front tab. For each tab, the file path, the encoding the user specified (only when `file.reopen_with_encoding` was used. From v0.6.19, the encoding of the document at the end is written, and it is used as a clue when restoring. §4.2), the cursor position (line and column), the top line shown, and the soft wrap and whitespace display toggles. The front pane |
| What is not saved | Unsaved changes (asked about in §8.6). New documents without a name. Diff view, search results, change list, commit document and index content tabs. Search conditions, undo history |
| Loading | For each pane, only the front tab is loaded at once; other tabs show only their names and are loaded when first brought to the front (§4). The first screen appears within NFR-201's time regardless of how many tabs are restored |
| Files not found | Not restored; the count is reported once. If all tabs of a pane are gone, an empty document is placed there (05 §2.5.3) |
| Position | If the line exceeds the number of lines in the file, it is placed on the last line; if the column exceeds the length, at the end of the line |
| Relation to swap | Restored after leftover swap files are handled in step 6 of the startup procedure (§8.2). If a restored file has a swap recovery candidate, ask first, as in step 7 of §8.2 |
| Other processes | The state of the last process that exited normally remains |
| Workspace trust | Restoring the root does not change how trust is handled (06 §6.6) |

- Step 7 of the startup procedure (§8.2) is read as "if there are no arguments and there is a session to restore, restore it".
- Sizes of splits (v0.6.9. ADR-0088): `sizes` (a list of per-mille values) is written for each split. When it is missing, the count does not match, or a value is out of range, the split is equal. The format version stays 1.
- Tests: check that a saved state reads back the same, missing files and positions out of range, an unreadable `session.toml`, that nothing is restored when arguments are passed, and that tabs are not loaded until brought to the front.

### 8.8 Closed tabs and recent files (v0.6.9)

**Confirmed** (ADR-0088).

- **Reopen a closed tab** (`tab.reopen_closed`): up to 20 closed tabs that show files are remembered, newest first. What is remembered is the location, the encoding the user specified, the line and column of the cursor, and the top line shown. It opens in the current pane. Using it repeatedly opens the ones closed before that. They are not kept across starts.
- **Recent files** (`file.recent`): the locations of opened files are remembered, newest first, and listed in the palette box. Typing narrows them and Enter opens one. The file that is in front now is put last.
  - They are kept in `recent-files.toml` in the per-PC location (06 §6.1). It is written on normal exit. It is reread before writing and merged with what other processes added. Only the user can read it (the same as swap files).
  - The number is `session.recent_files` (default 50; 0 keeps nothing). When set to 0, what was kept is also removed on the next exit. It works separately from `session.restore`.
  - A file that no longer exists when it is opened is reported and removed from the list.
- **Save all** (`file.save_all`): saves every document that has unsaved changes and a location. Unnamed documents and read-only documents are left, and their number is reported. If something has to be asked while saving (such as when the file changed outside), it is asked for each such document.
- **Close other tabs** (`tab.close_others`): closes the tabs of the current pane except the one in front. Unsaved changes are asked about one by one (§8.6). Cancelling stops there, and the document that was asked about stays in front.

### 8.9 Opening from standard input (v0.6.16)

**Confirmed** (ADR-0096, FR-121). `evoeditor -`.

- With the argument `-`, standard input is read to the end into a document without a name. It can be given together with other files. A second `-` is ignored. A file named `-` is opened with `./-`.
- The encoding, BOM and line endings are detected as for files (§4.2). `--encoding` also works. Even if it is judged not to be text, it is opened without asking and this is reported, because it cannot be read again. If some bytes cannot be restored to the original, the position is reported. It can be edited.
- It is treated as an unsaved document. Closing it asks, and it is written to swap as well (§6). Saving becomes "Save as". The encoding and line endings are the ones that were read.
- While reading, it is treated as a document being loaded (§4.4), and the first part is shown early. `task.stop` (Ctrl+K Shift+Q) stops there and uses what has arrived. `file.cancel_load` does the same instead of discarding it. Output that never ends (such as `tail -f`) can be opened this way. Up to 1 GB is read.
- Key input is read directly from the terminal, not from standard input (`CONIN$` on Windows, `/dev/tty` on Linux).
- If `-` is given while standard input is the terminal, the usage is shown and the editor does not start.
- When `-` is given, the tabs of the last session are not restored, as when files are given (§8.7).
- Up to PowerShell 7.3, `|` converts the output of a command into strings before passing it, so Japanese text may be broken. With the 5.1 that comes with Windows, it has already become `?` when it arrives, so evoeditor cannot restore it. Go through `cmd`, as in `cmd /c "git log | evoeditor -"`, or use PowerShell 7.4 or later.

## 9. Syntax highlighting (v0.3)

**Confirmed** (ADR-0054). tree-sitter (ADR-0018) is confined to evo-syntax. The Core does not know tree-sitter, and issues parsing and color computation as jobs (05 §6.2).

### 9.1 Languages

| Item | Content |
|---|---|
| Bundled languages | 19, including Go, Java and PHP added in v0.6.13 (ADR-0093): Rust, C, C++, C#, Python, JavaScript, TypeScript and TSX, JSON, TOML, YAML, Markdown, HTML, CSS, XML, Bash, PowerShell. v0.6.17 adds seven languages with simple highlighting only (§9.6). The grammars are crates.io crates (all MIT) built into the executable. They are not fetched later (NFR-304 is not used in v0.3) |
| Highlighting rules (queries) | The ones included in the grammar crates are used. If they are lacking, we write our own. Their source and license are recorded in the inventory (07 §3.3) |
| Language names | `bash`, `c`, `cpp`, `csharp`, `css`, `go`, `html`, `java`, `javascript`, `json`, `markdown`, `php`, `powershell`, `python`, `rust`, `toml`, `tsx`, `typescript`, `xml`, `yaml` (TypeScript and TSX have different grammars, so their names are separate). The extension table is held by the `language` module of `evo-core` |
| How the language is decided | By a table of extensions and file names. If not in the table, by `#!` on the first line. Modelines are not read (NFR-307). If undecided, no highlighting |
| Changing the language | The keyless command `view.set_language` (the argument is the language name; `none` turns highlighting off, and `auto` goes back to automatic detection). Without an argument, it is chosen in the palette box (v0.6.8. ADR-0087. Confirmed). Held per document and not saved |
| Status bar | Shows the language name (05 §7.3) |

### 9.2 Parsing and computing colors

| Item | Content |
|---|---|
| Parsing | When loading finishes, the whole document is parsed by a background job. On each edit, the change is passed to the previous tree and only the changed part is reparsed. The job receives a clone of the text (ropey's O(1) clone) and the version number (ADR-0035) |
| Holding trees | Trees are held per document by evo-syntax's thread. Discarded as soon as the document is closed (ADR-0039). Trees are tens of times the size of the text (09 §5), so trees of documents not visible in any pane (background tabs) are discarded too. Colors are kept, and the whole document is reparsed when brought to the front |
| Time limit | If one parse exceeds 500 ms (proposal), it is cut off and that document is not highlighted. Reported in the status bar |
| Range for computing colors | Only the visible range plus a few screens before and after; colors (ranges with style names) are computed by a job. Results carry the version number and are discarded if old |
| While waiting | The previous colors are shifted to match the edit position and used. Replaced when the new ones arrive. No colorless state in between |
| How text is passed | Passed to tree-sitter as ropey's chunks. The text is not copied into one string (ADR-0039). For this reason, tree-sitter-highlight is not used; queries are run by our own code |
| Embedded languages | Code inside Markdown, and script and style inside HTML, are not highlighted in v0.3. Markdown uses only the block grammar for headings, code blocks and the like; inline syntax such as emphasis and links is not highlighted in v0.3 |
| Combining rules | TypeScript chains the JavaScript rules after the TypeScript rules, TSX additionally the JSX rules, and C++ the C rules after the C++ rules. If several rules match the same range, the earlier rule wins; when nested, the inner one wins |
| Style names | The names the rules assign (`keyword.function`, `punctuation.bracket`, `text.title`, and so on) are mapped to the roughly 20 names in 05 §5.3. Names not in the table use the longest matching dot-separated prefix (`keyword.function` becomes `keyword`), and different spellings such as Markdown's `text.title` are mapped. Names that match none (`variable` and so on) and names starting with `_` are not colored |

### 9.3 Conditions for stopping

- Documents over the ADR-0033 limits (10 MB per file, 100,000 bytes per line) are not parsed. In addition, documents over 2 MB are not parsed with tree-sitter (because of tree size. ADR-0055). Documents over 2 MB up to 10 MB get simple highlighting (§9.5) from v0.4.2.
- Documents being loaded are not parsed. Parsing starts after loading finishes.
- If the setting `syntax.enabled` (default true) is false, no document is parsed.
- Diff views are not highlighted (diff decorations take priority).

### 9.4 Tests

- Prepare a small file for each language and check how style names are assigned with snapshots (insta).
- Check with arbitrary edits that incremental parsing after an edit gives the same result as reparsing the whole (proptest). With text that contains errors, tree-sitter's error recovery may differ between incremental and full parses, so only error-free text is compared.
- Check with fuzzing that arbitrary bytes do not cause a panic (09 §3).
- For a 1 MB file, measure the time until the first colors and the parse time for each input (09 §5).
- Working around a bug in the Bash grammar (v0.4. **Confirmed**, checked by the user on 2026-12-18): the external scanner of tree-sitter-bash 0.25.1 can call C's `isdigit` on non-ASCII characters, for example right after `{`, read outside its table and crash the whole process (found with proptest). For Bash only, each byte of non-ASCII characters is replaced with `x` of the same length before passing it to the parser. Byte positions do not change, so the color ranges can be used as they are. Remove this once a newer grammar version fixes it.

### 9.5 Simple highlighting (v0.4.2)

**Confirmed** (ADR-0058). Documents over 2 MB up to 10 MB are colored with a light lexer that keeps per-line state.

| Item | Content |
|---|---|
| Target | Documents over 2 MB up to 10 MB. All 19 languages in §9.1 (the seven languages in §9.6 always use this, whatever the size). The stop conditions in §9.3 (loading, `syntax.enabled`, diff views) are the same |
| Switching | When an edit takes a document over 2 MB, the tree is discarded and this method is used. Even if it drops below 2 MB, it stays with this method until reopened. When the language is chosen again with `view.set_language`, the decision is made again based on the size at that time. Beyond 10 MB, highlighting stops |
| Where it lives | Inside evo-syntax. The lexical rules are written per language with logos. The Core receives color ranges by the same job path as now. The Core does not know logos |
| State | The state at the start of a line (inside a comment, inside a string, nesting depth, and so on) is kept in markers every 1,000 lines. Colors for the visible range plus a few screens before and after are computed by reading from the nearest marker |
| When markers are made | Made by reading forward from the nearest marker up to just before the range to color (the whole file is not read in advance after loading. Reading 10 MB takes about 100 ms, and only when first looking near the end). Done on the highlighting thread |
| Editing | Markers after the edited line are kept, shifted by lines, as unverified markers. When reading forward next time, once the state matches the previous one, everything beyond (up to the next edit) is treated as verified at once. While waiting, the previous colors are shifted and used (the same as §9.2) |
| Long lines | Lines over 100,000 bytes are not colored (only that line). The state at the end of the line is passed on to the next line |
| Color names | Comments, strings, escapes, numbers, keywords and built-in constants (`constant.builtin`) in all languages. By guessing: built-in types (`type.builtin`; a table of names), functions (`function`; an identifier followed directly by `(`), and types (`type`; identifiers starting with an upper-case letter; Rust, C#, TypeScript, JavaScript and Java only). Tags and attributes in XML and HTML, headings and links in Markdown, and keys in JSON, YAML and TOML as `property`. Variables, operators and punctuation are not colored |
| Per-language handling | Rust raw strings and nested block comments, Python triple quotes, JavaScript and TypeScript template strings (nested `${}`) and regular expressions (told apart from division by the preceding token), C# verbatim strings, Bash here-documents, PowerShell here-strings, YAML block strings (end decided by indentation), Go raw strings, Java multi-line strings, PHP here-documents. In PHP only the part from `<?php` or `<?=` to `?>` is colored, and the HTML outside is not. The inside of HTML script and style and of Markdown code blocks is not colored |
| Status bar | "(簡易)" is added after the language name. When the UI language is English, "(basic)" (05 §7.3) |
| Memory | Only markers, so it is included in the NFR-204 guideline (a few KB for 10 MB) |

The order of building is in 08 §6.6.2. Tests are as follows.

- Prepare a small sample for each language and check the color names given to the main tokens.
- Check with arbitrary edits that colors and markers rebuilt after an edit are the same as rereading everything from the beginning (proptest).
- Check with fuzzing that arbitrary bytes do not cause a panic (09 §3).
- Check switching when edits cross 2 MB and 10 MB.
- For a 10 MB file, measure the time until the first colors, the time for each input, and memory (09 §5).

### 9.6 Languages with simple highlighting only (v0.6.17)

**Confirmed** (ADR-0097). The following seven do not use a syntax tree and are colored with the method in §9.5 whatever the size. The limit of 10 MB and the handling of long lines are the same as in §9.5. "(simple)" is not shown in the status display.

| Name | Shown as | Extensions and file names | Comment (Ctrl+/) |
|---|---|---|---|
| `batch` | Batch | `.bat`, `.cmd` | `REM` (`::` is colored too) |
| `dockerfile` | Dockerfile | `Dockerfile`, `Containerfile`, `Dockerfile.*`, `.dockerfile` | `#` |
| `ini` | INI | `.ini`, `.cfg`, `.inf`, `.reg`, `.editorconfig`, `.gitconfig`, `.gitmodules` | `;` (`#` is colored too) |
| `makefile` | Makefile | `Makefile`, `GNUmakefile`, `.mk`, `.mak` | `#` |
| `properties` | Properties | `.properties`, `.conf`, `.cnf`, `.env`, `.env.*`, `.npmrc`, systemd files such as `.service`, `.desktop` | `#` (`;` is colored too) |
| `sql` | SQL | `.sql`, `.ddl`, `.dml`, `.pls`, `.plsql`, `.pks`, `.pkb` | `--` |
| `vb` | Visual Basic | `.vb`, `.vbs`, `.bas`, `.cls`, `.frm` | `'` |

- What is colored: comments, strings, numbers, keywords, built-in names, variable expansion (`%x%` and `!x!` in batch files, `$(x)` in Makefiles, `${x}` in Dockerfiles), keys (INI and Properties), headings (`[section]`), labels (`:name` in batch files), and targets (Makefile).
- SQL keywords are the standard ones and those often used in Oracle, SQL Server, MySQL, PostgreSQL and SQLite. Case is ignored. `/* … */` and `'…'` can span lines.
- Document symbols (§11.3.1) are not made for these languages. A language server can be used if it is written in the setting `[lsp.<language>]`.

## 10. Git (v0.4)

**Confirmed** (ADR-0056, FR-501, FR-601). The screens are in 05 §2.8.

### 10.1 How it is held

- Git operations are confined to evo-vcs, using only gix (ADR-0014). v0.4 does not call an external git.
- The repository is found by walking up from the opened folder (05 §2.7). If none is found, Git features are not shown. When no folder is open, it is looked for from the folder of the current file when a Git operation is used. When it is found, that operation is carried out (v0.6.9. Confirmed, ADR-0088). The trust confirmation (06 §6.6) is the same. In v0.4, the inside of a submodule is treated as a folder of the outer repository.
- The status (list of changed files, branch name) is computed by a background job. It is triggered on opening, on saving, and on changes in Git status (below).
- **Remaining shell notifications** (08 §6.1): `index`, `HEAD` and `refs/heads/` inside `.git` are watched (the same `Watcher` as 04 §5.6), and when they change, "Git status changed" is passed to the Core. Commits and staging done with outside tools are also reread this way. In places that cannot be watched, the status is reread when focus returns. Job progress (search, Git status) is also passed by the same shell notifications.

### 10.2 Changed lines

- For each document, the index content and the unsaved text are compared line by line (imara-diff). If the index has no content (an untracked file), the whole is treated as added lines.
- Compared again 300 ms after editing stops. Until then, the previous result is mapped through change sets.
- To keep the whole file from looking changed because of line-ending conversion (`core.autocrlf`) or encoding differences, both are aligned to the document's line ending and encoding before comparing.
- No marks are shown for documents over 2 MB or documents being loaded.

### 10.3 Stage and commit

- Staging writes the content of the working-tree file to the index. If the open document has unsaved changes, the saved content is staged and this is reported. Staging a hunk writes the index content with only that hunk applied.
- The index is written with gix after creating a lock file (`index.lock`). If the lock cannot be taken, nothing is written and this is reported (an outside git is running).
- A commit makes a tree from the index, makes a commit with HEAD as its parent, and advances the current branch. Hooks are not run (NFR-307). In repositories with signing enabled (`commit.gpgsign`), v0.4 cannot sign, so it refuses and reports it.
- Even on failure, the working-tree files and open documents are not changed.

### 10.4 Details decided in implementation (v0.4 implementation. **Confirmed**, checked by the user on 2026-12-18)

- No external programs are run: gix may run `filter.<name>.clean`, `smudge` and `process` (Git LFS and the like) in the repository's configuration as external commands. Every time it opens a repository, evo-vcs removes the `filter` sections of the configuration in memory, and uses only built-in processing such as line-ending conversion (`core.autocrlf`, `text` and `eol` in `.gitattributes`). For files that need filters (Git LFS and the like), changed lines and diffs may look different from an external git.
- Changed lines are compared without the line endings of each line (so even in repositories where `core.autocrlf` changes line endings, the whole file does not look changed). The index content is read with the document's encoding as a clue (§4.2. v0.6.19), and a leading BOM is removed.
- The diff view between the index and the working content also does not treat line-ending differences as changes. The index content is read in working-tree form (after conversion by `core.autocrlf` and the like), so when the document uses one kind of line ending, the index content's line endings are aligned to the document's before comparing.
- Watching looks non-recursively at the `.git` and `.git/refs/heads` folders, and only changes to `index`, `HEAD` and under `refs/heads/` count as Git status changes. Notifications are coalesced for 300 ms before rereading.
- If a new reason to compute the status arises while it is being computed, it is computed once more after it finishes.
- Staging a hunk applies it to the index content and writes it back in the document's encoding and BOM. If there are characters that cannot be represented, it refuses. Unstaging from the staged changes writes it back in the encoding and BOM of the index (v0.6.19).
- The encodings of the two sides being compared (HEAD, the index, commits, both sides of a conflict, the working file) are decided separately (v0.6.19. **Confirmed**, ADR-0099). A file changed from Shift_JIS to UTF-8 in some commit can still be compared by its characters.
- One line ending is added at the end of the commit message. Repositories with signing enabled (`commit.gpgsign`) and repositories without a name and email are refused, and this is reported.

### 10.5 Tests

- Create repositories in a temporary folder (under `EVO_TMP`), and check the results of status, staging, hunk staging and commits by reading them back with gix.
- In environments with an external git, compare the results of the same operations with `git status --porcelain` (CI only. The v0.4 product does not call an external git).
- Compare the changed-line results after arbitrary edits with the results of comparing the whole again (proptest).
- v0.4 implementation tests (**Confirmed**, checked by the user on 2026-12-18): evo-vcs tests and terminal-less screen tests (in a temporary repository: tree marks, changed lines, staging from the change list, staging and unstaging hunks, commits) use an external git only for setup and checking answers, and are skipped in environments without git. They also check that `filter` drivers do not run. The changed-line proptest checks that "lines without marks form a subsequence of the index content".

### 10.6 Replacing with the PC's git (v0.5)

**Confirmed** (ADR-0069). From v0.5, the gix parts of §10.1 to §10.4 are replaced with the following calls to an external git. The screens and commands do not change (05 §2.8).

| Operation | Call (proposal) |
|---|---|
| Finding the repository | `git rev-parse --show-toplevel --git-dir` |
| Status | `git --no-optional-locks status --porcelain=v2 -z --branch` (the branch name and the difference from upstream are also read here) |
| Index content (the basis for changed lines and the diff view) | `git cat-file --filters :<path>` (working-tree form, with line-ending conversion and filters applied) |
| HEAD content | `git cat-file --filters HEAD:<path>` |
| Staging and unstaging files | `git add -- <path>`, `git restore --staged -- <path>` |
| Staging a hunk | Write the text with the hunk applied to the index content with `git hash-object -w --stdin --path=<path>`, and put it in the index with `git update-index --cacheinfo <mode>,<hash>,<path>` |
| Commit | `git commit -F <temporary file> --cleanup=strip` (`--no-verify` to skip hooks) |
| fetch | `git fetch --progress` (the current branch's remote) |
| push | `git push --progress` (if there is no upstream, ask whether to push to `origin` with the same name and set up tracking, then `git push -u origin <branch>`) |

- **Common**: children are started with `ProcessSpawner` (06 §6.3), with the repository root as the working folder. `GIT_TERMINAL_PROMPT=0` and `GIT_OPTIONAL_LOCKS=0` (for status) are added to the environment. Output is read in `-z` form, and paths are treated as UTF-8. Commit messages are received and written with `i18n.logOutputEncoding` and `i18n.commitEncoding` set to UTF-8. Lines that are not UTF-8, such as hook output and old commits made without recording their encoding, are detected and read (§4.2. v0.6.19). On failure, the last 20 lines of standard error are reported. Environment variables that change which repository is used (`GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE` and so on) are not passed, and messages are received in English (`LANGUAGE=en`. v0.6.23. Confirmed, ADR-0105).
- **Jobs**: in one repository, operations that write the index (stage, commit), fetch and push are done one at a time in order. Status operations can run in the meantime. fetch and push show their progress (`--progress` output) in the status bar as job progress; Esc does not stop them, `git.cancel` does.
- **Changed lines**: the index content is read once when a document is opened and on Git status changes. During editing, comparison is done locally (as in §10.2). `--filters` gives working-tree form, so the line-ending alignment in §10.4 is no longer needed.
- **Status bar**: next to the branch name, show how many commits it is ahead of and behind upstream in the form `↑2 ↓1` (not shown when 0). Updated after fetch.
- **When there is no git**: the status bar shows `git:未対応` (not supported). Git commands are dimmed by their enabling condition, and choosing one reports "git was not found. You can specify its location with `git.path`". Versions older than 2.30 are also treated as "not supported", with the version shown.
- **When not trusted**: git is not run. The status bar shows `git:制限モード` (restricted mode).
- **Tests**: the tests in §10.5 pass as they are with the external git implementation (CI has git). With `FakeSpawner`, test the arguments and environment variables passed, and how failures are reported. fetch and push are tested with a bare repository in a temporary folder as the remote (no networking).

#### 10.6.1 Using one path (v0.6.12)

**Confirmed** (ADR-0092). The screens and commands do not change.

- Stage, commit, fetch and push also go through the same path as the operations added in v0.6. Every operation treats the repository settings the same way (removing unsafe settings, hooks, checking the owner).
- After an operation that changes the history or branches, such as commit, integration, or moving a branch, the open history and branch lists are reread. Staging files and hunks is often done many times in a row, so only the status and the diff are reread.
- Turning the text into the bytes of a file (encoding, BOM, line endings) is one function. Saving, staging a hunk, and blame give the same result.
- The nature of an operation (what changes, whether it rewrites the working tree, whether it talks to a remote, whether it only reads) is decided in one function that lists every operation. Forgetting it when adding an operation does not build.
- Paths returned by git and paths held by the editor are compared with the functions of §1.5. On Windows, paths that differ only in case are treated as the same file. git looks up names in the index and the history with case, so names passed to git are given the case of the names on disk. macOS works the same way, and voiced marks are passed combined into one character, following the default of git (v0.6.20, ADR-0101).

### 10.7 Adding Git operations (v0.6)

**Confirmed** (ADR-0074–ADR-0076). The screens are in 05 §2.8.1. Every operation follows the common rules of §10.6 (`ProcessSpawner`, `GIT_TERMINAL_PROMPT=0`, the repository root as the working folder, jobs one at a time). In addition, `GIT_EDITOR=:` is passed so that git does not open an editor (ADR-0075).

#### 10.7.1 Additions to how state is held

- **Operations in progress**: When computing the status, look at `MERGE_HEAD`, `CHERRY_PICK_HEAD`, `REVERT_HEAD`, `rebase-merge/`, and `rebase-apply/` inside `.git`, and hold the current operation (none, merge, rebase, cherry-pick, revert) and, for rebase, which step it is at. Add these and `refs/tags/`, `refs/remotes/`, and `refs/stash` to the `.git` watch (§10.1).
- **Checking unsaved documents**: Before an operation that rewrites the working tree, Core collects the unsaved documents inside the repository and asks (ADR-0075). On "Save and continue", git runs after the save jobs finish. If a save fails, the operation is cancelled.
- **After rewriting**: After the operation, files rewritten by git are reloaded by the same path as file watching (§5.6). Without waiting for watch notifications, the open documents are checked for external changes all at once at the end of the operation.
- **Credentials**: Operations that use the network (pull, force push, `git.fetch_all`, clone, pushing and deleting tags) also get GitHub credentials, the same as fetch and push (06 §6.10).
- **How names are passed** (v0.6.18. **Confirmed**, ADR-0098): `--` or `--end-of-options` is put before the names of branches, tags and remotes, so that git does not read a name starting with `-` as an option.
- **Finding the repository (v0.6.2)**: The repository is still found from the opened folder (the tree root) (§10.1). To work inside a submodule, the tree root moves to the submodule (§10.7.5). Choosing the repository per document, walking up from the document's folder, is considered in a later version (ADR-0081).

#### 10.7.2 v0.6.0 Branches and integration

| Operation | git command |
|---|---|
| Branch list | `git for-each-ref --format=... refs/heads refs/remotes` (name, upstream, ahead and behind counts, time and subject of the last commit) |
| Create | `git branch <name> [<start>]`. To create and switch at once, `git switch -c <name> [<start>]` |
| Switch | `git switch <name>`. For a remote branch, `git switch -c <name> --track <remote>/<name>` (if a local branch of the same name exists, switch to it) |
| Rename | `git branch -m <old> <new>` |
| Delete | `git branch -d <name>`. If refused because it is not merged, confirm and then `-D` |
| pull | `git pull --progress` (follows git's settings). See "pull method" below |
| Merge | `git merge --no-edit <branch>` |
| stash | `git stash push [-u] [-m <message>]` |
| Stash list | `git stash list -z --format=...` |
| Apply, pop, drop | `git stash apply <name>`, `git stash pop <name>`, `git stash drop <name>` |
| Discard changes | `git restore -- <path>`. To discard staged changes too, `git restore --staged --worktree -- <path>`. Untracked files go to the recycle bin (06 §6.7) |
| amend | `git commit --amend -F <temporary file> --cleanup=strip` |
| Force push | `git push --force-with-lease --progress` |
| Continue, abort, skip | Choose `git merge --continue` and so on by the current operation. A merge after resolving conflicts passes the contents confirmed in the commit document with `git commit -F` |
| Commit contents | `git show --format=... --name-status -z <commit>`. File contents with `git cat-file --filters <commit>:<path>` |

- **pull method**: If git has settings (`pull.rebase`, `pull.ff`), run `git pull` as is. If it has neither, try `git pull --ff-only`, and if it is refused because local and remote have diverged, ask "Merge", "Rebase", or "Cancel". The setting `git.pull_divergent` (`"ask"` by default, `"merge"`, `"rebase"`) decides without asking. If there is no upstream, refuse and let the user choose an upstream from the list of remote branches (`git branch --set-upstream-to`).
- **Abort, skip**: `git.abort` and `git.skip` show a confirmation box (default button "Cancel". ADR-0077). They cannot be used when no operation is in progress (shown dim).
- **Purpose of the branch picker**: When the list is read for a merge or a switch and reading fails, the purpose is cleared (the picker is not shown the next time the list is opened).
- **When switching is refused**: If git refuses because local changes clash with the target, ask "Stash and switch" or "Cancel". After stashing, report "Left in the stash" after switching (it is not applied back automatically).
- **amend**: Open the commit document with the HEAD message in it. If HEAD is already in the upstream, a confirmation box says that pushing will need force.
- **Discarding changes**: Before discarding, copy the current file to the local history (ADR-0075). Each kind of row is handled as follows (added in the ADR-0077 review): a newly added and staged file (`A`) is unstaged and then sent to the recycle bin like an untracked file (git does not delete it). A conflict row (`U`) is not discarded; "take one side for the whole file" (O, T) is suggested instead. When the working tree has no change and only staged changes exist, the confirmation box offers "Unstage and discard". When there is nothing to discard, report "No changes to discard" (do not say "Discarded"). `git.discard_all` discards the unstaged changes except untracked and conflicted files (untracked files are for `git.clean`, conflicts for §10.7.3). Discarding a single hunk uses the existing `diff.revert_hunk` of the Git diff view (an edit to the document, which undo reverts); no new command is added.

#### 10.7.3 Conflict blocks (v0.6.0)

- **Finding them**: When a document finishes loading, if the file is in conflict (`U`) in the Git status, look for `<<<<<<<`, `|||||||`, `=======`, and `>>>>>>>` at the start of lines (followed by a space or the end of the line), and treat each complete set as a block. The marker length follows `merge.conflictMarkerSize` (7 by default). The start of a line is looked at as bytes, and is never cut in the middle of a character (v0.6.24. Confirmed, ADR-0106).
- **Holding them**: A block holds the line numbers of its four marker lines (three when not diff3). In a document of a conflicted file, blocks are searched again from the text after every edit (only the first few characters of each line are read, so long lines stay cheap). If an edit breaks a marker line, the set is no longer complete and that block drops out. Blocks are also searched again when the Git status changes.
- **Operations**: `conflict.take_*` is one edit that replaces the whole block (including the marker lines) with the lines of the chosen side. `take_both` puts the current side first, then the incoming side.
- **Marking resolved**: `git add -- <path>`. If blocks remain in the document, confirm. For files where one side deleted them (status `DU`, `UD`, and so on), ask "Keep" (`git add`) or "Delete" (`git rm`).
- **Per file**: `git checkout --ours -- <path>`, `git checkout --theirs -- <path>`. To compare, read `:2:<path>` and `:3:<path>` with `git cat-file --filters` into read-only documents.

#### 10.7.4 v0.6.1 Viewing history

| Operation | git command |
|---|---|
| History list | `git log --graph --date-order --format=<delimited format> -n 500 --skip=<n> [<range>]` (graph characters, hash, parents, author, time, subject, ref names) |
| File history | `git log --follow --format=... -- <path>` |
| Compare with a past version | Read `git cat-file --filters <commit>:<path>` into a read-only document and compare it with the current document in a diff view |
| blame | `git blame --porcelain --contents - -- <path>` (the current text is passed on standard input) |
| Switch to a past commit | `git switch --detach <commit>` |

- **History list**: Read 500 entries at a time. Pressing Enter on the last row "… read more" adds the next 500 and reads again (ADR-0079. Confirmed. Changed from reading automatically at the bottom). The graph uses the characters git prints (`*`, `|`, `/`, `\`) one column each, with a color per column. Version names are passed after `--end-of-options` (ADR-0079).
- **blame**: Because the text is passed in, lines not yet committed show as "Uncommitted". While editing, the previous result is mapped with change sets, and edited lines become "Uncommitted". It is computed again on save and 1 second after editing stops. Not available for documents over 2MB (same as ADR-0055).
- **Detached HEAD**: A confirmation box says that HEAD will become detached. The status bar shows a short hash (as §2.8 does now).

#### 10.7.5 v0.6.2 Managing repositories

| Operation | git command |
|---|---|
| Tag list | `git for-each-ref --format=... refs/tags` |
| Create a tag | `git tag <name> [<commit>]`. With a message, an annotated tag (`git tag -a -m <message> <name> [<commit>]`). Signing follows `tag.gpgSign` |
| Delete a tag | `git tag -d <name>`. From a remote, `git push <remote> --delete refs/tags/<name>` |
| Push a tag | `git push <remote> refs/tags/<name>` |
| Remote list | `git remote -v` |
| Add, remove, rename, change URL | `git remote add`, `git remote remove`, `git remote rename`, `git remote set-url` |
| Fetch from all remotes | `git fetch --all --progress` (plus `--prune` when the setting `git.fetch_prune` is true) |
| clone | `git clone --progress -- <URL> <folder>` |
| init | `git init` (in the folder selected in the tree when it is shown, else the tree root. Refused inside an existing repository. ADR-0081) |
| Submodule status | The submodule field of the `git status` output (`S...`). The list is read with `git config --file .gitmodules --get-regexp` |
| Update submodules | `git submodule update --init --recursive --progress` |
| Add a submodule | `git submodule add -- <URL> <path>` |
| Name and email | `git config [--global] user.name`, `user.email` (the same for reading) |

- **Handling URLs**: A URL containing a password or token (`https://user:secret@...`) is refused when adding or changing a URL, and the credential mechanism (ADR-0071) is suggested. When shown, the password part becomes `***`. Core holds only the masked URL, so the input for changing a URL starts empty (ADR-0081).
- **Target remote**: Pushing a tag and deleting a remote tag use the upstream remote of the current branch, else `origin`, else the first remote. With no remote, a notice is shown (ADR-0081).
- **clone input**: The input has three fields: URL, parent folder and folder name. The URL may be GitHub's short form `owner/repo` (made into `https://github.com/owner/repo.git`). The default parent is the same place as init (the repository's parent when that is inside a repository), and the default folder name comes from the URL. After clone, the folder is opened as the tree root and the trust confirmation screen is shown. clone and init work without an opened repository.
- **Name and email**: Asked in a two-field input filled with the current values, then "This repository" or "All repositories (`--global`)" is chosen.
- **Submodules**: The tree shows an `S` mark on submodule folders (`S*` if there are changes inside). In the change list, a submodule row has kind `S`, and Enter moves the tree root to that submodule (Backspace goes back). Once the root moves, the change list, staging and commits use the submodule's repository. The branch in the status bar reads `git:<name>:<branch>`. Trust reuses the trust of the outer repository's folder (because it is inside).

#### 10.7.6 v0.6.3 Rewriting history

| Operation | git command |
|---|---|
| rebase | `git rebase <onto>` |
| Interactive rebase | evoeditor makes the todo list (`git log --reverse --format=... <base>..HEAD`), the user edits it in a document, and then `git rebase -i <base>` runs with evoeditor itself in `GIT_SEQUENCE_EDITOR` (`--git-sequence-editor <edited list file>`) |
| cherry-pick | `git cherry-pick <commit>` |
| revert | `git revert --no-edit <commit>`. For a merge commit, `-m 1` (the first parent is the mainline) |
| reset | `git reset -q --soft`, `--mixed`, `--hard <commit> --` (`reset` does not accept a revision after `--end-of-options`, so a revision starting with `-` is refused. ADR-0082) |
| Undo the last commit | `git reset --soft HEAD~1` |

- **Interactive rebase list**: From v0.6.4, the plan is a read-only list (context `rebase_todo`). The action of each line (`pick`, `reword`, `edit`, `squash`, `fixup`, `drop`) is changed with letter keys, and Shift+↑↓ reorders (ADR-0083; in v0.6.3 the words were rewritten in a text document). Start with Ctrl+D or Ctrl+Enter; the confirmation box shows the resulting number of commits. evoeditor's own `--git-sequence-editor` entry only copies the given file over git's todo file and shows no screen (built like the `--git-credential` entry. ADR-0071).
- **reword**: The subject is decided in an input field when R is pressed in the plan list. evoeditor passes `reword` as `edit`, and when git stops there, it changes the subject of HEAD (`commit --amend`; the lines from the second stay) and runs `rebase --continue` automatically (ADR-0083; v0.6.3 opened the commit document).
- **squash and fixup**: git's default message (for squash, both joined) is used as is (`GIT_EDITOR=:`). It can be fixed later with amend.
- **Pushed commits**: When rebase, reset, or amend rewrites commits that are in the upstream, a confirmation box says that a force push will be needed.
- **`reset --hard`**: Files with changes to be discarded are copied to the local history first (ADR-0075).
- **v0.6.3 details (ADR-0082. Confirmed)**:
  - The todo list is built with `git log --reverse --no-merges --format=<short hash and subject> <base>..HEAD`. The edited plan is written to `.git/evoeditor-rebase-todo`, and `GIT_SEQUENCE_EDITOR` is set to `"<executable>" --git-sequence-editor "<that file>"` (paths joined with `/` and quoted). The file is removed afterward.
  - The plan is read before it is passed. Lines with an unknown word or a commit not in the list, an empty plan, and squash or fixup as the first entry are refused. The short forms (`p`, `r`, `e`, `s`, `f`, `d`) are accepted.
  - Where git stopped is read from the last line of `rebase-merge/done` (it keeps the original hash, so it can be matched against the commits marked reword). When it is not a reword, only the stop is reported.
  - Whether commits are pushed is decided by whether the oldest commit of the range to rewrite (`<target>..HEAD`) is an ancestor of `@{upstream}`. Without an upstream, nothing counts as pushed.
  - What `--hard` copies to the local history is the working tree files listed by `git diff --name-only <target>`.

#### 10.7.7 Tests

- Use a repository in a temporary folder with a bare repository as the remote, and check the result of each operation by reading it back with `git` (no network). CI has git.
- Create conflicts with each of merge, pull, applying a stash, rebase, cherry-pick, and revert, and run finding blocks, `conflict.take_*`, marking resolved, continue, and abort. Also test the diff3 style and a changed `merge.conflictMarkerSize`.
- For finding conflict blocks, check with arbitrary text and edits that the mapped block positions equal the result of searching again (proptest).
- With `FakeSpawner`, test the arguments and environment variables passed (`GIT_EDITOR=:`, `GIT_SEQUENCE_EDITOR`), how refusals are reported, and when confirmation boxes appear.
- With unsaved documents present, test that operations rewriting the working tree ask, and that "Cancel" changes nothing.
- Test that the original contents can be restored from what was copied to the local history before a discard.
- Test reading blame and the history graph with sample git output (made in a temporary repository).

#### 10.7.8 Additional everyday operations (addendum to ADR-0074)

**Confirmed** (2026-12-20. The user decided to add them and confirmed the details).

| Operation | git command | Version |
|---|---|---|
| Stage all | `git add -A` | v0.6.0 |
| Unstage all | `git restore --staged -- .` (before the first commit, `git rm --cached -r -q -- .`) | v0.6.0 |
| Remove untracked files at once | Read the list of targets with `git clean -n`, and show the count and the first few files in a confirmation box. When allowed, send each file to the recycle bin (git does not delete them). Ignored files (`-x`) and other repositories inside folders are not targets | v0.6.0 |
| Add to `.gitignore` | Add one line at the end of `.gitignore` at the repository root. Choose the form from "This file" (`/path`), "Same extension" (`*.ext`), and "This folder" (`/path/`). If it is open, edit the document (undo reverts it); otherwise write it with the save procedure (04 §5.1). If the file is already tracked, also ask whether to stop tracking it with `git rm --cached`. `\`, `*`, `?`, `[` and trailing spaces in the name are escaped with `\` (v0.6.23. Confirmed, ADR-0105) | v0.6.0 |
| Merge method | `git merge --no-ff --no-edit <branch>`, `git merge --squash <branch>`. After squash, open a commit document filled with `.git/SQUASH_MSG` | v0.6.0 |
| Delete a remote branch | `git push <remote> --delete <branch>` (shows a confirmation box) | v0.6.0 |
| Compare ranges | `git diff --name-status -z <A>..<B>` (comparison from the fork point with `<A>...<B>` can also be chosen). The result has the same form as the commit contents tab; Enter on a file row opens a diff view of the two versions (both sides read-only) | v0.6.1 |
| Filter the history | `git log --grep=<word> --author=<word> --regexp-ignore-case [-- <path>]`. Words are fixed strings, not regular expressions (`--fixed-strings`) | v0.6.1 |
| Ignore whitespace | git is not used. Before comparing, the diff job normalizes whitespace differences in lines (trailing whitespace, the number of spaces, tabs vs. spaces). Display and taking changes use the original lines. Details (line-ending differences are ignored too, staging is refused while ignoring) are in ADR-0079; that leading indentation is ignored entirely, whether present or not, is in ADR-0105 (Confirmed) | v0.6.1 |
| Line-level staging | Written the same way as hunk staging (§10.6): only the changes of the selected lines are applied to the index content. The diff lines are walked in order to rebuild the index content with only the selected removals and additions applied (ADR-0079. Confirmed) | v0.6.1 |
| prune | `git fetch --prune` (when the setting `git.fetch_prune` is true. Even when it is false, git does so if git's `fetch.prune` is true) | v0.6.2 |
| Name and email | `git config [--global] user.name <name>`, `git config [--global] user.email <email>` | v0.6.2 |

- **Unstage all**: Removes all staged changes from the index. The working tree contents do not change.
- **clean**: For files in places that cannot use the recycle bin (06 §6.7), the confirmation box says so, and asks separately whether to delete them completely.
- **Ignore whitespace**: `diff.toggle_ignore_whitespace` switches it per diff view. The default is the setting `diff.ignore_whitespace` (false by default). While ignoring, lines that differ only in whitespace are not shown as changes. While ignoring in a Git diff view, hunk and line staging are disabled and using them is reported (because whitespace differences that are not visible would be staged too).
- **Line-level staging**: In a Git diff view (index vs. working tree), the targets are the aligned rows (rows of §2.6) touched by the selection. Only selected added lines are added, and only selected removed lines are removed. Removed lines that were not selected stay. If the selection does not touch any changed row, report it. In the diff view of HEAD vs. index, by the same rule, only the selected lines are returned to the HEAD contents (unstaging by line).
- **Name and email**: Ask for the name and email in the input box, and choose "This repository only" or "All repositories (global)". When a commit is refused because the name or email is missing (§10.3), suggest this command.
- **Tests**: Test stage all and unstage all (also before the first commit), that clean sends files to the recycle bin and keeps ignored files, the three forms of `.gitignore` and the case of stopping tracking, `--no-ff` and `--squash`, deleting a branch and prune with a bare remote, the two forms of range comparison, combinations of filters, comparison ignoring whitespace (proptest: text changed only in whitespace shows no changed rows), line-level staging (proptest: selecting all lines gives the same result as hunk staging, and selecting nothing leaves the index unchanged), and setting the name and email.

#### 10.7.9 v0.6.7 The remaining Git features

**Confirmed** (ADR-0086).

| Operation | git command |
|---|---|
| reflog | `git log -g -n <count> HEAD` (500 at a time) |
| List and add worktrees | `git worktree list --porcelain`, `git worktree add -- <folder> <branch>`. A branch that does not exist is created with `-b`; one that exists only on a remote is tracked. With an empty branch, `--detach` |
| Remove a worktree | Send the folder to the recycle bin, then `git worktree prune`. If the recycle bin cannot be used, ask again and use `git worktree remove` |
| Lock and clean up worktrees | `git worktree lock`, `unlock`, `git worktree prune -v` |
| bisect | `git bisect start <bad> <good> --`, `good`, `bad`, `skip`, `reset`. The remaining count and estimated steps come from `git rev-list --bisect-vars` |
| Create patches from commits | `git format-patch <range>` |
| Create a patch from local changes | `git diff --binary` (`--cached` for staged changes, from `HEAD` for both) |
| Apply a patch | `git apply` for changes only, `git apply --3way` for 3-way, `git am --3way` for commits |
| Partial clone | `git clone --filter=blob:none [--sparse]` |
| sparse checkout | `git sparse-checkout init --cone`, `set --stdin`, `disable` |
| LFS | `git lfs track`, `untrack`, `ls-files --size`, `locks`, `lock`, `unlock`, `pull`, `prune --verify-remote`, `install --local` |

- **Operation in progress**: The detection of §10.7.1 gains bisect (`BISECT_LOG`) and applying patches (`rebase-apply/applying`). For patches, the position is shown too. `BISECT_LOG` is added to the watching of `.git`. `git.skip` and `git.abort` also work for bisect and patches. During a bisect, `git.continue` opens the bisect tab.
- **Unsaved documents**: Unsaved documents are also asked about before starting and marking a bisect, applying patches, changing the sparse checkout, adding an LFS pattern, and fetching LFS contents (ADR-0075).
- **worktree**:
  - Inside an added worktree, branches (`refs/`) live in the common `.git`. Changes to branches are watched in the common `.git`.
  - An empty folder means `<repository>-<branch>` next to the repository. Characters that cannot be used in a folder name become `-`.
  - Before removing, uncommitted changes are counted and shown in the confirmation. When deleting completely, `--force` is not used, so git refuses if there are changes.
- **bisect**: Before starting, check that both revisions exist and that the good one comes before the bad one. The list of candidates holds up to 500. When the cause is found, ask "Finish" or "Keep looking".
- **Creating patches**: They are first made in `.git/evoeditor-patches` and copied from there to the chosen folder. If even one file of the same name exists there, nothing is written and it is reported. Merge commits do not become patches, so zero patches is reported. A patch from local changes does not include untracked files or unsaved contents.
- **Applying patches**: The contents are first read with `git apply --numstat`, and the number of files is shown in the confirmation. `git apply` changes nothing if any part does not apply, and then it asks whether to try 3-way. Parts that do not match in 3-way become conflicts (§10.7.3). `git am` is not started when there are staged changes. For a patch with LF headers and CRLF in the body, `--keep-cr` is added to keep the line endings.
- **After a partial clone**: Even operations that only view history or diffs make git fetch missing contents. In a partially cloned repository (`remote.*.promisor`), the GitHub credentials are passed to every operation.
- **sparse checkout**: What is checked out is everything under the chosen folders, plus the files placed directly in the folders above them. Choosing everything is the same as `disable`. Clearing one folder inside a parent chosen as a whole leaves its siblings chosen. Before changing, the ignored files in the folders being removed are counted with `git ls-files --others --ignored`.
- **LFS**: If `git lfs version` fails, it reports that git-lfs is not installed. LFS patterns contain `*`, so `GIT_LITERAL_PATHSPECS=0` is set only when calling git-lfs. Lock owners are remembered when the remote is asked with `locks --verify`. Other people's locks are removed with `--force` after a confirmation.
- **Tests**: With temporary repositories and a `file://` remote, the result of each operation is read back with git. For the screen, headless tests go through the lists, confirmation boxes, and keys. LFS locks need an HTTP server as the remote, so they are checked by hand. Without git-lfs, the LFS tests are skipped.

## 11. LSP (v0.5)

**Confirmed** (ADR-0068, FR-402). The screens are in 05 §2.9. Communication with language servers is confined to the new crate evo-lsp (layer 3 in 02).

### 11.1 Finding and starting language servers

- The built-in table (proposal): Rust `rust-analyzer`, C and C++ `clangd`, C# `csharp-ls`, Python `pyright-langserver --stdio` (if missing, `basedpyright-langserver --stdio`), JavaScript, TypeScript and TSX `typescript-language-server --stdio`, Go `gopls`, Java `jdtls`, PHP `intelephense --stdio` (if missing, `phpactor language-server`), JSON `vscode-json-language-server --stdio`, CSS `vscode-css-language-server --stdio`, HTML `vscode-html-language-server --stdio`, YAML `yaml-language-server --stdio`, TOML `taplo lsp stdio`, Bash `bash-language-server start`, Markdown `marksman server`, XML `lemminx`. PowerShell is not built in (it can be used if configured). Go, Java and PHP are from v0.6.13 (ADR-0093). To run `jdtls`, the PC needs a Java as new as that version requires.
- Can be changed with `command`, `args` and `enabled` under `[lsp.<language>]` in the user settings. Cannot be changed in workspace settings (even when trusted; so a repository cannot make the editor run arbitrary commands). Only `initialization_options` can also be written in workspace settings.
- A server is started the first time a document in that language is opened in a trusted folder. One per language and root (the opened folder; if no folder is open, the place found by walking up from the file to `.git`, `Cargo.toml`, `package.json`, `pyproject.toml`, `go.mod`, `pom.xml`, `build.gradle`, `build.gradle.kts` or `composer.json`; the last five from v0.6.13). If not found, "Language server not found" is reported once per language.
- Implementation details (decided in the v0.5 implementation): the language server manager is a single thread in evo-app that processes requests from the Core and messages from language servers in order. `didOpen` waits until initialization is done. When all of a language server's documents are closed, that language server is shut down. Documents in languages that are neither in the built-in table nor in the settings are silently not sent. Documents under folders whose trust was removed also stop being sent.
- If it crashes, it is restarted up to 3 times within 3 minutes. Beyond that, it is stopped and this is reported. It can be operated by hand with `lsp.restart` and `lsp.stop`. On exiting the editor, `shutdown` and `exit` are sent, and it is stopped if it does not end within 1 second.
- If it ends before initialization is done, it is stopped without being restarted, and the reason is reported (v0.6.28. **Confirmed**, ADR-0111). The reason is the first line containing `error` (or else the first line) in the first 4 KB of the server's standard error, up to 200 characters. If nothing was printed, the exit code is shown. If the cause is found to be that `rust-analyzer` is not in the rustup toolchain, the command that installs it (`rustup component add rust-analyzer --toolchain <name>`) is shown.
- Writing to a language server is done on a dedicated thread per server, and the manager does not wait (v0.6.12. **Confirmed**, ADR-0092). When more than 64 MB is waiting for a server that does not respond, it is treated as crashed. Exiting the editor waits up to 2 seconds for the manager to finish, and beyond that exits without waiting. One header line from a language server is read up to 8 KB; beyond that, the server is treated as crashed.

### 11.2 Communication

- JSON-RPC over standard input and output. Types use lsp-types. Reading and writing happen on background threads, and results are passed to the Core as events (tokio is not used).
- For position encoding, request UTF-8 with `positionEncodings`, and switch to UTF-16 if it is not accepted.
- Text is sent incrementally (`didChange` with ranges). Documents whose encoding is not UTF-8 are also sent with the text converted to UTF-8. Documents over 10 MB and documents being loaded are not sent.
- Responses that have become stale (the text changed after sending) are discarded. For hover, issuing a new request cancels the previous one (`$/cancelRequest`). Completion is the exception: while the same name is being typed, the request is not canceled, and the answer is mapped onto the current text and used (v0.6.13. §11.3, ADR-0093).
- When the language server crashes, is stopped or is restarted, waiting queries are ended as having no answer (v0.6.23. Confirmed, ADR-0105).
- A document that was renamed or moved, or whose language was chosen again, is closed once and handed over again (v0.6.23. Confirmed, ADR-0105).
- When the language server refuses with "content modified" (`ContentModified`), the request is sent again up to 5 times if the text is the same (v0.6.14. **Confirmed**, ADR-0094), because this happens easily while a project is loading. Completion, function parameters and symbols of the project are requested again on typing, so they are not sent again. Commands of the language server are not sent again either.

### 11.3 Features

| Feature | Content |
|---|---|
| Diagnostics | `publishDiagnostics` is held per document (up to 1,000 per document). Files that are not open are in §11.3.3. After edits, positions are mapped through change sets until new diagnostics arrive. Positions are converted to byte positions in the text as of when the manager received them, and the message is prefixed with its source (`rustc` and so on). For documents connected to a language server, the line number column is widened by one and a mark is shown at the far left. Diagnostics for an earlier version of the text are not used (v0.6.23. Confirmed, ADR-0105) |
| Completion | Requested on trigger characters (`triggerCharacters`) and Ctrl+Space. While typing a name it is also requested, without waiting (v0.6.13, ADR-0093. Up to v0.6.12, after 150 ms of no input. Setting `lsp.auto_completion`, default true). Snippets are inserted so that Tab moves through the places to fill in (v0.6.17. §2.7. Confirmed. Up to v0.6.16, as strings with the marks removed). `additionalTextEdits` (adding use statements and the like) are applied in the same transaction |
| Go to definition | If there is one, open it and move there. If several, list them in a results tab. The position before moving is remembered, and `cursor.back` (Ctrl+K B) returns to it |
| Go to implementation, go to type definition (v0.6.21. Confirmed, ADR-0103) | `textDocument/implementation` and `textDocument/typeDefinition`. `lsp.goto_implementation` (Ctrl+K Shift+J, Ctrl+F12), `lsp.goto_type_definition` (Ctrl+K Shift+Y). How it moves, and the list when there are several, are the same as go to definition. If the language server does not support it, this is reported |
| References | Listed in a results tab (the same form as project-wide search) |
| Hover | The description at the cursor position is shown in a floating element. Markdown is shown as text, and only fenced code is highlighted. Closed with Esc or by moving the cursor |
| Rename | Ask for the new name, and list the `WorkspaceEdit` in a results tab. Space excludes a line, and Ctrl+Enter or Ctrl+D performs it. Open documents have their text changed (one undo per document), and files not open are written with the save procedure, keeping the previous version in the local history (the same as project-wide replace. ADR-0065). If it includes file renames (`RenameFile`), it is refused. Inserted line breaks follow the line breaks of each file (v0.6.23. Confirmed, ADR-0105) |

- Implementation details (decided in the v0.5 implementation):
  - Queries are numbered by the Core and sent to the manager (`LspRequest::Query`), and answers are received as `LspEvent::Answer`. All positions are returned as bytes in the text. Answers for which the text changed after sending (and, for hover, answers after the cursor moved) are discarded.
  - Completion candidates are ordered by the language server's `sortText` (or the label if missing). Local filtering is a case-insensitive subsequence match, with matches from the start listed first. Name characters are letters and digits (including Japanese and other characters) and `_`. Candidates without a range replace the name before the cursor. Closed when the cursor leaves the name. Not requested automatically with multiple cursors.
  - How completion is requested (v0.6.13. **Confirmed**, ADR-0093):
    - Requested at the first character of a name or at a trigger character. While the same name is being typed, wait for the answer and do not pile up requests. The ranges in the answer are mapped onto the current text through the changes made after asking, and the candidates are filtered by what was typed.
    - When the answer is old and the list is incomplete (`isIncomplete`), no candidate matches, or the cursor is before the position asked about, ask again while keeping the current list shown. Also ask again when typing continues while an incomplete list is shown. If the answer is for the current version of the text, do not ask again (so as not to repeat).
    - When the language server gave up on the answer because the text changed or for a similar reason (errors -32800 to -32802), ask again if something was typed after asking.
    - The selected candidate stays selected if the new list has a candidate with the same label and detail.
    - The order is: equal to what was typed, matches from the start, other matches.
    - While the candidate equal to what was typed is selected, Enter closes the list and inserts a line break. Tab accepts as before.
    - After closing with Esc, the list is not shown automatically for the rest of that name. It is shown when the next name is started, or when requested with Ctrl+Space.
    - Up to 1,000 candidates are kept per answer. Beyond that, the ones matching what was typed are kept first, and the list is treated as incomplete.
    - Failures of automatic requests are written to the log without a notice (only the code).
    - The capabilities say that `documentation` can be requested later (`resolveSupport`). Descriptions are not shown in the list now, so they are not requested.
  - Hover does not show the fence marker lines of code blocks, and shows the lines inside in the single color `ui.popup.code` (syntax highlighting inside the fence is considered in a later version). PageUp and PageDown are resolved in the context `hover`.
  - Multiple definitions, references and the rename list use the project-wide search results tab (in line order per file). The results tab's `r` (replace) cannot be used in these lists.
  - Up to 50 positions for `cursor.back` are remembered by path, line and column.
  - When a language server command is used in a document that is not connected, the reason is reported (not trusted, language server not found, language unknown, too large, disabled in settings, not a saved file, diff view). When not trusted, the trust prompt is shown if it has not yet been asked. `lsp.restart` also searches again for language servers that were not found.
  - For files not open, rename checks the original content of the ranges to be replaced before writing. If it has changed, the file is skipped and this is reported. Open documents are checked the same way.

### 11.3.1 Formatting, code actions, function parameters, and symbols (v0.6.14)

**Confirmed** (ADR-0094, FR-406 to FR-409). For the screen see 05 §2.14.

| Feature | Description |
|---|---|
| Formatting | `lsp.format` (the whole document) uses `textDocument/formatting`, and `lsp.format_selection` (the selection) uses `textDocument/rangeFormatting`. The indentation width and whether to use tabs or spaces are passed as they are in effect for the document (§2.1.1) |
| Formatting on save | The setting `editor.format_on_save` (false by default. It can also be written per language). Formatting is requested before saving, and the document is saved after the answer is applied |
| Code actions | `lsp.code_action`. Requests `textDocument/codeAction` for the cursor position or the selection, and lists them in a picker |
| Organizing imports | `lsp.organize_imports`. Requests only the kind `source.organizeImports` and applies the first one |
| Function parameters | `textDocument/signatureHelp`. Shown automatically when a character decided by the language server (`(`, `,`) is typed (setting `lsp.signature_help`, true by default). `lsp.signature_help` also shows it by hand |
| Symbols of the document | `lsp.document_symbols`. `textDocument/documentSymbol`. If there is none, the syntax tree; in Markdown, the headings |
| Symbols of the project | `lsp.workspace_symbols`. Requests `workspace/symbol` with the text typed |

- **How formatting is applied**:
  - If the text has changed since the request, the answer is discarded and this is reported.
  - The line endings of the new strings are changed to those of the document (the line ending newly inserted on save. §8.5). The text before and after is compared line by line, and only the changed lines become edits. Even if the language server returns an answer that replaces the whole document, the cursor, folds and diagnostics keep their positions, and the undo record is small.
  - Placing the cursor and selections (v0.6.22. **Confirmed**, ADR-0104): for one that was inside a changed range, the characters of the range before and after are compared without spaces and line breaks, and it is placed at the same character. A cursor goes before the character on its right if that is part of a name or a number; if not, after the character on its left if that is; otherwise before the next character on its right on the same line. With nothing on its right, it goes after the character on its left, and from an empty line it goes to an empty line. A selection follows its first and last characters. If the character is gone, it goes to the characters that came in its place. If fewer than half of the characters remain, or the part that differs is too large (more than 20,000 characters without spaces), it is placed at the start of the range as before. The same goes for code actions, for replacing the whole document with an external command (§2.6), and for reloading a file (§5.6). It also goes for the cursors of other views of the same document.
  - If nothing changes, "Already formatted. Nothing changed." is reported. It is one undo.
  - The encoding and BOM do not change. If formatting puts in characters that cannot be represented, this is checked on save as before.
- **Details of formatting on save**: the answer is waited for up to 2 seconds. If it does not come, fails, or the text has changed, the document is saved without formatting and this is reported. When the language server is not connected or does not support formatting, the document is saved without a report. It is not done for "Save as" and for the saves of the encoding and line ending conversion of a folder (ADR-0067). The cleanup on save (§2.1.2) is done after formatting.
- **Details of code actions**:
  - The request passes the diagnostics that overlap the range, in the form received from the language server.
  - Those that cannot be used (`disabled`) are not listed. The preferred ones (`isPreferred`) come first. The rest are in the order received.
  - For those without an edit, `codeAction/resolve` is requested when they are chosen.
  - If the edit is only in the current document, it is applied at once (one undo). If it also covers other files, it is shown in the same list as rename (§11.3) and applied with Ctrl+Enter or Ctrl+D. Those that include creating, renaming or deleting files are refused.
  - For those with a command, `workspace/executeCommand` is sent after the edit is applied. A `workspace/applyEdit` from the language server is accepted only while waiting for the answer to this command. An edit of only the current document is applied at once and answered as "applied". An edit that also covers other files is shown in the list for the user to check, so it is answered as "not applied". At other times it is refused. Commands run inside the language server; evoeditor never starts a program for them.
- **Details of function parameters**: while shown, they are requested again on each input and cursor movement. Only one request waits at a time, and if the answer is old when it arrives, one more request is made. When the language server answers "none", they disappear. Esc also closes them. When the same name has several forms, the count is shown in the form "1/3", and pressing `lsp.signature_help` again shows the next form.
- **Details of the symbols of the document**:
  - The order of sources: in Markdown, the headings (lines with `#`, except inside code fences). Otherwise, the connected language server if it supports this. If not, the syntax tree (short rules for each language that evoeditor has: Bash, C, C++, C#, Go, Java, JavaScript, TypeScript, TSX, PHP, PowerShell, Python and Rust). If none is available, this is reported.
  - They are in document order, with the depth shown by indentation. The one selected at first is the one that contains the cursor. Typing narrows them down (matching is the same as the command palette of §7).
  - The limit is 10,000. They are made from the syntax tree only in documents that do not use simple highlighting (§9.5).
- **Details of the symbols of the project**: requested when at least one character is typed. Only one request waits at a time, and if the input has changed when the answer arrives, it is requested again. Up to 200 are shown. The position in the text is worked out when one is chosen (so that all of the files that appear are not read for each list).

### 11.3.2 Completion in documents without a language server (v0.6.17)

**Confirmed** (ADR-0097, FR-123). In documents not connected to a language server (there is none for the language, it is not found, the folder is not trusted, or it has stopped), and in documents whose language server does not support completion, the words in the documents are the candidates.

| Item | Details |
|---|---|
| Candidates | Runs of letters, digits and `_` (including accented European letters) of 3 characters or more. Those starting with a digit, the word being typed, and hiragana, katakana, kanji and hangul are left out |
| Where from | 256 KB before and after the cursor in the current document, plus 256 KB in total from open documents in the same language |
| Order | Equal to what was typed, matching from the head, then other matches. Within these, those nearer to the cursor come first and those from other documents come last. Words from other documents show the file name |
| Shown automatically | In documents whose language is known (except Markdown), when two characters of a word have been typed. Not shown if the setting `lsp.auto_completion` is false |
| Shown by hand | Ctrl+Space (`lsp.complete`). Also in documents without a language and in Markdown. If there are no candidates, this is reported |
| Accepting | Tab. In a list that appeared automatically, Enter accepts only after choosing with ↑ or ↓; otherwise it is a line break |

- The user's own snippets (§2.7) appear in the same list. One whose `prefix` equals what was typed comes first. They are also added to the list of candidates from language servers under the same rules.
- Words are gathered when the list is shown. While the same word is being typed they are not gathered again but narrowed locally. Only words whose first character matches (ignoring case) are gathered. Up to 1,000 candidates. Only when some were left out for this reason are they gathered again as typing continues.
- The word that has just been finished is not shown. If nothing else is left, the list closes.
- When the list is asked for by hand and there are no candidates, this is reported. If the language can use a language server but none is connected, the reason is reported instead.
- If the setting `completion.words` is false, words are not candidates. In that case, the reason for not being connected is reported as before.

### 11.3.3 List of the diagnostics of the whole project (v0.6.17)

**Confirmed** (ADR-0097, FR-411). `lsp.diagnostics` (Ctrl+K Shift+M) shows, in one list, the diagnostics of open documents and those that language servers have reported for files that are not open.

- For each language server, the manager holds the diagnostics that arrived last, per file (up to 1,000 per file, and 5,000 files and 50,000 diagnostics in total per language server). Files for which empty diagnostics arrive are removed. When the language server ends, crashes or is restarted, all of them are removed.
- When the list is shown, the core asks the manager. The manager leaves out open documents, reads the files, works out the lines and columns, and answers. For open documents, the positions in the current text held by the core are used.
- The list is up to 10,000. Going over is reported. The order is by path, and by line within a file. The severity (`E`, `W`, `i`) is shown at the head of each line.
- F5 asks again. Enter opens the file and moves there.
- Files outside the open folder are shown too if they are reported.
- How much is reported depends on the language server. rust-analyzer reports the results of `cargo check` on save, and gopls reports those of the open module. Some report only the files that were opened.

### 11.3.4 Going to definitions and uses in documents without a language server (v0.6.22)

**Confirmed** (ADR-0104, FR-413). In documents not connected to a language server (it is not found, the folder is not trusted, or a setting stops it), `lsp.goto_definition` (F12) and `lsp.references` (Shift+F12) search by name. While a language server is starting, no search is made, and "getting ready" is reported as before.

| Item | Details |
|---|---|
| Languages | The languages with rules that make symbols from the syntax tree (the 13 languages in "Details of document symbols" in §11.3.1). In other languages, the reason for not being connected is reported as before |
| The name | The run of letters, digits and `_` just to the right or left of the cursor (the same as §2.9; keywords, strings and comments are left out). In PowerShell and Bash, `-` is also part of a name |
| Where | Files of the same language under the same folder as project search (§7.2), or under the folder of the document if it is outside. C and C++ count as the same language, and so do JavaScript, TypeScript and TSX. Files that match the ignore rules or `tree.exclude`, that are larger than 2 MB, or that are not text are left out. Open documents are searched in their unsaved text |
| Definitions | For each file, make the syntax tree and take the symbols with the same name. A name such as `A::b` is compared by its last part. Case matters (except in PowerShell) |
| Uses | Places where the whole name is the same. Strings and comments are left out. Definitions are included. Up to 10,000 |

- Files that do not have the name are skipped by the rule in §7.2, so the syntax tree is made only for files with the name.
- If there is one definition, go there and report "No language server, so searched by name" (or that the folder is not trusted, if that is why). If the cursor is on that definition, only report it. If there are several, list them in the results tab.
- The order is: the current file, files in the same folder, then files that share the longest part of the path. Within a file, by line.
- The title of the results tab also says that the result was found by name.
- The search is a background job, shown in the status bar while it runs. Searching again stops the previous one. `search.cancel_project` also stops it. If the document changed before the answer arrives, the answer is dropped and this is reported.
- If nothing is found, this is reported. Definitions of variables inside functions and of parameters are not found.
- Going to implementations, going to type definitions and renaming cannot be decided correctly by name alone, so they need a language server as before.

### 11.4 Tests

- evo-lsp is tested with a fake language server (evo-testkit) that returns predetermined responses: startup, incremental sending, position conversion (UTF-8, UTF-16, surrogate pairs, combining characters), cancellation, and restarting after a crash.
- In CI, diagnostics, go to definition and rename are tested once each with a real rust-analyzer (skipped in environments where it is not installed).
- The features added in v0.6.14 are tested with the fake language server: how answers are read, how old answers are handled, how line endings are changed, the timeout of formatting on save, and the cases where `applyEdit` is refused. With a real rust-analyzer, formatting, code actions, function parameters and symbols are tested once each.

## 12. Tasks (v0.6.16)

**Confirmed** (ADR-0096, FR-410). The screen is in 05 §2.16, and how commands are run is in 06 §6.3.1.

### 12.1 The list of tasks

`task.run` (Ctrl+K Shift+R) collects the following in a background job and lists them in a frame. The order is the task run last, then the order of the table below.

| Source | Contents |
|---|---|
| Folder settings | `.evoeditor\tasks.toml` in the opened folder |
| User settings | `tasks.toml` at the settings location. Shown in every folder |
| Found | Decided from the files directly under the opened folder (the table below) |

```toml
[[task]]
name = "test"
command = "cargo test"
cwd = "crates/core"   # optional. A path relative to the folder
```

- One file can be up to 64 KB with 200 items. Files that cannot be read, and items without `name` or `command`, are reported and skipped. Unknown keys are ignored.
- `cwd` in the folder settings cannot point outside the folder.

| File | Candidates |
|---|---|
| `Cargo.toml` | `cargo build`, `cargo test`, `cargo check`, `cargo clippy`, `cargo run` |
| `package.json` | `npm run <name>` for each name in `scripts` (in name order). pnpm if there is a `pnpm-lock.yaml`, yarn if there is a `yarn.lock`. Only names made of letters, digits and `_ - : . /` |
| `go.mod` | `go build ./...`, `go test ./...`, `go vet ./...` |
| `pom.xml` | `mvn compile`, `mvn test`, `mvn package`. Uses `mvnw` if present |
| `build.gradle`, `build.gradle.kts` | `gradle build`, `gradle test`. Uses `gradlew` if present |
| `*.sln`, `*.csproj` | `dotnet build`, `dotnet test` |
| `composer.json` | `composer run <name>` for each name in `scripts` (the same rule for names as `package.json`) |
| `pyproject.toml`, `pytest.ini`, `setup.py` | `python -m pytest` (`python3` on Linux) |
| `Makefile` | `make` and the targets with fixed names (up to 30) |

- The frame ends with "Type a command to run…" (`task.run_command`). Commands typed there go to the same history as in §2.6.
- `task.edit` opens `.evoeditor\tasks.toml` of the folder. If it does not exist, an unsaved document with an example is shown. Saving it also creates the `.evoeditor` folder.

### 12.2 Running

- If the folder is not trusted, the user is asked (06 §6.6).
- If there are unsaved documents under the opened folder, the user chooses "Save and run", "Run without saving" or "Cancel". If saving fails, the task is not run.
- If the previous task is still running, the user chooses "Stop and run" or "Cancel".
- Standard output and standard error are joined into one pipe and received in the order they were written. Nothing is passed to standard input (it ends at once).
- `task.rerun` (Ctrl+K Shift+A, or F5 in the output tab) runs the last task again under the same conditions. `task.stop` (Ctrl+K Shift+Q, or Esc in the output tab) stops the child process and its descendants. Closing the output tab also stops them.
- When quitting while something is running, the user chooses "Stop and quit" or "Go back". The same goes for external commands (§2.6).

### 12.3 The output tab

- There is only one tab, and its contents are replaced on each run. The first line is the key guide, the second is the command that was run, then comes the output, and last the exit code and the time taken.
- Output is added as it arrives. If the cursor is at the end, the view scrolls (same as §5.7). When output is too fast for the screen, the child process is made to wait.
- Each line is turned into text. Valid UTF-8 is used as is; otherwise the encoding is detected together with the earlier lines that were not UTF-8. A line that has not ended is shown too, and is replaced when the rest arrives. Color and other sequences (starting with ESC) are removed. A CR in the middle of a line discards what came before it (progress displays). A line over 100,000 bytes is broken there.
- The text held is limited to 10 MB. Beyond that, the oldest lines are dropped. The first two lines are kept.

### 12.4 Going from the output

- The following forms are looked for in a line, from the left. The first one whose file actually exists is used.

| Form | Example |
|---|---|
| `path:line:column`, `path:line` | `src/main.rs:3:5`, `C:\src\a.go:12`, `Foo.java:[12,5]` |
| `path(line,column)`, `path(line)` | `a.ts(3,5)`, `main.cpp(12)` |
| `"path", line N` | Python's `File "a.py", line 3` |
| `path on line N` | PHP |

- A relative path is looked for in the folder where the task was run, then in the opened folder. `file://` is removed. Something like the URL `http://localhost:8080` does not match because there is no such file.
- Up to 4,000 bytes from the start of the line are examined. Paths whose existence was checked are remembered only while the task runs. On Windows, paths of the form `\\server\` are not checked, so that the editor does not connect to a server only because it was written in the output.
- `task.open_result` (Enter) opens the place on the line of the cursor. Columns count from 1 and are read as a number of characters.
- `task.next_result` (F4) and `task.previous_result` (Shift+F4) go to the next and previous place in the output from any tab. At either end this is reported. Consecutive lines that point to the same place are skipped.
- **Tests**: the forms in the table above, forms that must not match, paths with Japanese and spaces, fast output, the limit, stopping, the exit code, an untrusted folder, and unsaved documents.

## 13. Open questions

| Number | Subject |
|---|---|
| ~~OQ-11~~ | Confirmed in ADR-0051 (v0.1 stays read-only). The original record follows: whether to allow editing while a large file (NFR-203) is loading (measured and decided at the end of M1). v0.1 is read-only until loading finishes, and the first screen is built from the first chunk by a separate path (ADR-0046). Reading in chunks, forbidding save and swap while loading, and cancelling on external change were confirmed in ADR-0032 (§4) |
