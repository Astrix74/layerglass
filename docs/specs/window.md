# Mac windows and preferences

Each window and native tab keeps its own selection, reading position, history, search and temporary access permissions. All windows share the appearance, language, menu bar icon, module switches and configuration folders you add.

## Opening a window

Layerglass opens to **Configuration › Overview** by default on first launch. It reads preferences and local configuration in the background and shows the scope and tool it's checking without waiting for all the tool icons to load. You can open **Settings** while it works.

- On first launch, Layerglass gives preference to tools it finds. On later launches, it restores the last available selection. If it can't find a tool, the window explains why. You can still add a folder or preview a project temporarily.
- The sidebar starts expanded. Click a module name or disclosure triangle to collapse its group. The main column, details, history and selection stay in place. The group stays collapsed even if you hide and show the sidebar.
- When you open another page from search, history or the tool menu, the sidebar expands the corresponding group. If you turn off every module, the window stops scanning. You can turn modules back on in **Settings**.

## Choosing a scope, tool and configuration

1. **Choose a scope.** In the toolbar, select **This Mac** or filter projects by name or path. Use the path to tell projects with the same name apart. You can open an existing project the tool trusts even if it has no sessions yet.
2. **Choose a tool.** The native menu next to the project name and the main column use results from the same check. Tools found only in a project appear only in that project. Version, trust and last use come from each tool's own records.
3. **Choose a client.** Standalone command-line programs and desktop apps have separate entries. If a command points to a program inside an app bundle, it appears only as a label next to that app. Switching clients rechecks the version, sources, issues and search results.
4. **Choose a configuration folder.** If a tool has several personal setups, **Overview** shows the current folder and how Layerglass found it. For a project, Layerglass also applies configuration from the project folder and its parents according to the tool's rules.

When you switch tools or scopes, the same kind stays open if there's a match. Otherwise, you return to **Overview**. The project overview shows the project name and path. If you're previewing a project temporarily or the tool doesn't trust it, a reminder appears on every project page.

**Configuration** and **Improve** share the selection at the top of the window. Each keeps its own history and permissions. Switching tools, projects or configuration folders in **Improve** also updates the configuration kinds in the sidebar. After you return to **Configuration**, go back once to reach the page you left.

## Previewing a project temporarily

Press ⌘O or choose **Inspect project…** from the scope menu, menu bar or Dock. Select a local folder in the system dialog attached to the main window. Layerglass checks that folder, its parents and known references. It doesn't walk the workspace source tree or mark the project as trusted in the tool. It ignores repeat requests while the dialog is open.

| Action | Result |
| --- | --- |
| Choose a folder | The scope list and project page show **Temporary preview**. **Configuration** keeps one temporary project per window at a time. |
| Switch tools, projects or modules | You can still return to the preview. When you switch to **This Mac**, the temporary project's files disappear from view, though **Configuration** may still refresh the project in the background. |
| Choose another folder | The new project replaces the old one only after it loads successfully. If you cancel or loading fails, the previous selection stays in place if it's still valid. |
| Click **End preview** in the list or on the project page | Layerglass stops watching the folder, revokes access and clears the associated history, search and details. Details for other scopes stay in place. |
| The folder's identity becomes invalid, you turn off **Configuration** or you quit Layerglass | Temporary access ends. Projects the tool recorded independently still appear with their existing trust and approval status. |

Choosing the same path again grants fresh access. Earlier pages and queries can't use that grant to access files or revoke it. See [Which results survive a change of selection](reading.md#which-results-survive-a-change-of-selection).

## Menus and window state

The menus and toolbar share history and sidebar state. The current workspace handles each action. If the window is minimized, Layerglass restores it first and waits for it to gain focus. See [Keyboard shortcuts](../guide.md#keyboard-shortcuts).

| Entry point or action | Behavior |
| --- | --- |
| **View** menu | Switch between modules in sidebar order. You can collapse the sidebar or drag the divider to resize it. |
| Menu bar and Dock | Both offer project previews, search and **Settings**. Search is disabled when there's nothing to search. You can also open a new window from the Dock. |
| Menu bar icon | **Show Layerglass** restores your reading position. **Search** focuses the search field. You can also quit directly. The menu shows only general commands and states such as loading or a missing home folder. |
| Hide, minimize or close a window | Layerglass stops watching files and running queries for that window. It releases the contents, temporary access, search state and any credentials you revealed. When the window returns, Layerglass rescans first. It can restore ordinary navigation within the same process. |
| Close the last window | Reviews, discussions and edits you've submitted continue. Only turning off **Improve** or quitting the app stops these tasks. |

The menu bar never shows filenames, project paths, search terms or credentials. **Show Layerglass in the menu bar** is on by default. If you turn it off, you can still use the window or Dock. Even after a restart, you can press ⌘, to open **Settings** and turn it back on. When you quit, Layerglass leaves no login item or background service behind.

## Settings and saving

| Setting | Where it's saved |
| --- | --- |
| Appearance, last selected tool and its configuration | `preferences.json` |
| Folders you add | `added-folders.json`. Removing an entry leaves the folder untouched. |
| Language, module switches and menu bar icon | macOS preferences |

If Layerglass can't open a preferences file, it keeps the original and prompts you to try again. If the contents are corrupt, it uses defaults and saves a separate copy of the original before the next save. Unknown fields from older versions don't prevent startup.

Layerglass waits for saves to finish before quitting. If a save fails, you can cancel quitting or quit without saving.

## Layout and motion

The toolbar reserves space based on the selected names. You can still read the full names in the menus. **Search** and **Settings** sit on the right. Details, proposed edits and annotations wrap to fit. The information stays in the same order in narrow windows, in dark mode and in both languages.

When you switch pages, the new content briefly fades in and settles into place. Background refreshes don't replay the transition. Switching scopes leaves no trace of the previous view. Cards expand in place, revealing their contents as they open. With **Reduce Motion** on, pages and the details pane switch instantly. Selection, expansion and prompts use only changes in brightness.

The **Settings** window resizes to fit its contents. When you expand **Folders you added**, the top edge stays put and the bottom edge moves down. The contents scroll inside the window only when they no longer fit. For control choices and system APIs, see [Interface appearance](../code-style.md#interface-appearance).
