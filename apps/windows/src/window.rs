//! The native Win32 window. Background threads deliver only immutable snapshots to the interface
//! and never read arbitrary paths supplied by users. Control handlers keep only the current
//! snapshot, scope, and item IDs. The core rechecks source files before reading them on demand.
use super::{
    scope::{Scope, ScopeTools, load_scope},
    view,
};
use layerglass_core::{
    PreviewDirectory, ReadScope, Roots, Scan,
    model::{ProjectRow, ToolId},
    rules,
};
use native_windows_gui as nwg;
use std::{cell::Cell, path::PathBuf, rc::Rc, sync::mpsc, thread};

/// Native tool and project drop-downs and three columns for kinds, declarations, and details.
#[derive(Default)]
struct Browser {
    window: nwg::Window,
    /// Win32 borrows the icon handle. The icon stays alive for the window's lifetime, and the
    /// window is released first.
    icon: nwg::Icon,
    tools: nwg::ComboBox<String>,
    scope: nwg::ComboBox<String>,
    find: nwg::TextInput,
    preview: nwg::Button,
    reload: nwg::Button,
    language: nwg::Button,
    pages: nwg::ListBox<String>,
    rows: nwg::ListBox<String>,
    detail: nwg::TextBox,
    source: nwg::Button,
    dialog: nwg::FileDialog,
    grid: nwg::GridLayout,
    ready: nwg::Notice,
}

/// Changing the selection updates only the lists. Only a refresh from disk replaces the snapshot.
#[derive(Default)]
struct State {
    scan: Option<Scan>,
    /// Temporary access limited to the current project chosen in the native picker. Writes nothing
    /// to configuration or project records.
    preview: Option<PreviewDirectory>,
    projects: Vec<ProjectRow>,
    /// Tool IDs for the current scope, replaced together with the drop-down.
    tools: ScopeTools,
    pages: Vec<view::Page>,
    visible: Vec<usize>,
    zh: bool,
}

impl Browser {
    fn create() -> Result<Self, nwg::NwgError> {
        // Share the native icon asset with macOS. Embed it in the app so it never loads from a
        // location specified in user configuration.
        let mut ui = Self {
            icon: nwg::Icon::from_bin(include_bytes!("../resources/Layerglass.png"))?,
            ..Self::default()
        };
        nwg::Window::builder()
            .icon(Some(&ui.icon))
            .title("Layerglass")
            .size((1120, 720))
            .center(true)
            .build(&mut ui.window)?;
        let parent = &ui.window;
        nwg::ComboBox::builder()
            .parent(parent)
            .build(&mut ui.tools)?;
        nwg::ComboBox::builder()
            .parent(parent)
            .build(&mut ui.scope)?;
        nwg::TextInput::builder()
            .parent(parent)
            .build(&mut ui.find)?;
        for button in [
            &mut ui.preview,
            &mut ui.reload,
            &mut ui.language,
            &mut ui.source,
        ] {
            nwg::Button::builder().parent(parent).build(button)?;
        }
        for list in [&mut ui.pages, &mut ui.rows] {
            nwg::ListBox::builder().parent(parent).build(list)?;
        }
        nwg::TextBox::builder()
            .parent(parent)
            .readonly(true)
            .build(&mut ui.detail)?;
        nwg::FileDialog::builder()
            .action(nwg::FileDialogAction::OpenDirectory)
            .build(&mut ui.dialog)?;
        ui.ready = nwg::Notice::create(parent)?;
        use nwg::GridLayoutItem as Cell;
        nwg::GridLayout::builder()
            .parent(parent)
            .spacing(4)
            .margin([12; 4])
            .child_item(Cell::new(&ui.tools, 0, 0, 4, 1))
            .child_item(Cell::new(&ui.scope, 4, 0, 7, 1))
            .child_item(Cell::new(&ui.preview, 11, 0, 3, 1))
            .child_item(Cell::new(&ui.find, 14, 0, 5, 1))
            .child_item(Cell::new(&ui.reload, 19, 0, 2, 1))
            .child_item(Cell::new(&ui.language, 21, 0, 3, 1))
            .child_item(Cell::new(&ui.pages, 0, 1, 5, 18))
            .child_item(Cell::new(&ui.rows, 5, 1, 8, 18))
            .child_item(Cell::new(&ui.detail, 13, 1, 11, 17))
            .child_item(Cell::new(&ui.source, 13, 18, 11, 1))
            .build(&ui.grid)?;
        Ok(ui)
    }

    fn labels(&self, zh: bool) {
        self.window.set_text(if zh { "层镜" } else { "Layerglass" });
        self.preview
            .set_text(if zh { "查看项目…" } else { "Inspect…" });
        self.refresh_label(zh);
        self.language
            .set_text(if zh { "English" } else { "简体中文" });
        self.source.set_text(&view::source_label(None, None, zh));
        self.find.set_placeholder_text(Some(if zh {
            "筛选当前列表"
        } else {
            "Filter this list"
        }));
    }

    /// Restores the Refresh label without touching the source or text when a rejected selection
    /// leaves the snapshot unchanged.
    fn refresh_label(&self, zh: bool) {
        self.reload.set_text(if zh { "刷新" } else { "Refresh" });
    }

    /// Interprets the drop-down selection in the current scope. Shared files have their own tool
    /// entry points.
    fn tool(&self, s: &State) -> Option<ToolId> {
        s.tools.tool(self.tools.selection())
    }

    /// Only index zero represents This PC. An invalid project must never be interpreted as This PC.
    fn project_row<'a>(&self, s: &'a State) -> Option<&'a ProjectRow> {
        s.projects.get(self.scope.selection()?.checked_sub(1)?)
    }

    fn project<'a>(&self, s: &'a State) -> Option<&'a str> {
        self.project_row(s).map(|row| row.id.as_str())
    }

    /// Rebuilds the list from actual tool IDs when switching scopes or replacing the snapshot so an
    /// index from the previous scope can't point to a different tool.
    fn set_tools(&self, s: &mut State) {
        let Some(scan) = &s.scan else { return };
        let row = self.project_row(s);
        s.tools = if row.is_some() || self.scope.selection() == Some(0) {
            ScopeTools::for_scope(scan.report(), row, self.tool(s))
        } else {
            ScopeTools::default()
        };
        self.tools.set_collection(
            s.tools
                .choices
                .iter()
                .map(|&id| layerglass_core::tool_name(id).to_owned())
                .collect(),
        );
        self.tools.set_selection(s.tools.selected);
    }

    fn set_projects(&self, s: &State, selected: Option<usize>) {
        let labels = std::iter::once(if s.zh {
            "本机".into()
        } else {
            "This PC".into()
        })
        .chain(
            s.projects
                .iter()
                .map(|p| format!("{} · {}", p.name, p.path)),
        )
        .collect();
        self.scope.set_collection(labels);
        self.scope.set_selection(selected);
    }

    fn categories(&self, s: &mut State) {
        let Some(scan) = s.scan.as_ref() else {
            return;
        };
        let project = self.project(s);
        s.pages = self
            .tool(s)
            .map(|tool| view::pages(scan.report(), tool, project, s.zh))
            .unwrap_or_default();
        self.pages.set_collection(
            s.pages
                .iter()
                .map(|page| format!("{}   {}", page.title, page.rows.len()))
                .collect(),
        );
        self.pages.set_selection((!s.pages.is_empty()).then_some(0));
        self.filter(s);
    }

    fn filter(&self, s: &mut State) {
        let term = self.find.text().to_lowercase();
        s.visible.clear();
        let mut titles = Vec::new();
        if let Some(page) = self.pages.selection().and_then(|n| s.pages.get(n)) {
            for (i, row) in page.rows.iter().enumerate() {
                if row.title.to_lowercase().contains(&term) {
                    titles.push(row.title.clone());
                    s.visible.push(i);
                }
            }
        }
        self.rows.set_collection(titles);
        self.rows
            .set_selection((!s.visible.is_empty()).then_some(0));
        self.select(s, false);
    }

    fn select(&self, s: &State, source: bool) {
        self.source.set_enabled(false);
        let empty = if self.scope.selection().is_none() {
            if s.zh {
                "请选择范围"
            } else {
                "Choose a scope"
            }
        } else if s.zh {
            "当前范围没有匹配的条目"
        } else {
            "No matching entries in this scope"
        };
        let Some(row) = self
            .pages
            .selection()
            .and_then(|n| s.pages.get(n))
            .and_then(|p| {
                self.rows
                    .selection()
                    .and_then(|n| s.visible.get(n))
                    .and_then(|index| p.rows.get(*index))
            })
        else {
            self.source.set_text(&view::source_label(None, None, s.zh));
            self.detail.set_text(empty);
            return;
        };
        self.source.set_enabled(row.file.is_some());
        self.source.set_text(&view::source_label(
            self.tool(s),
            row.file.as_ref().map(|(tool, _)| *tool),
            s.zh,
        ));
        if source && let (Some((tool, id)), Some(scan)) = (&row.file, &s.scan) {
            let _scope = ReadScope::windows();
            match scan.read_file_for_tool(id, Some(*tool)) {
                Ok(file) => self.detail.set_text(view::file_text(&file, s.zh)),
                Err(_) => self.detail.set_text(if s.zh {
                    "文件已更改或不可读取，请刷新。"
                } else {
                    "File changed or unavailable. Refresh to try again."
                }),
            }
        } else {
            self.detail.set_text(&row.detail);
        }
    }
}

/// Keeps scans off the message loop's main thread. Rejects duplicate scans for the same window so
/// old results can't overwrite a new selection.
pub fn run() -> Result<(), nwg::NwgError> {
    nwg::init()?;
    nwg::Font::set_global_family("Segoe UI")?;
    let ui = Rc::new(Browser::create()?);
    let widget = ui.clone();
    let (tx, rx) = mpsc::channel();
    let busy = Rc::new(Cell::new(false));
    let scan = {
        let busy = busy.clone();
        let widget = ui.clone();
        move |selected: Option<PathBuf>, previous: Option<PreviewDirectory>| {
            if busy.replace(true) {
                return;
            }
            widget.reload.set_enabled(false);
            widget.preview.set_enabled(false);
            widget.reload.set_text("…");
            let sender = tx.clone();
            let done = widget.ready.sender();
            thread::spawn(move || {
                let _scope = ReadScope::windows();
                let snapshot = Roots::current().map(|roots| load_scope(&roots, selected, previous));
                if sender.send(snapshot).is_ok() {
                    done.notice();
                }
            });
        }
    };
    ui.labels(false);
    ui.source.set_enabled(false);
    scan(None, None);
    let state = std::cell::RefCell::new(State::default());
    let handler = nwg::full_bind_event_handler(&ui.window.handle, move |event, _, handle| {
        use nwg::Event as E;
        let ui = &*widget;
        let Ok(mut state) = state.try_borrow_mut() else {
            return;
        };
        let s = &mut *state;
        match event {
            E::OnWindowClose => nwg::stop_thread_dispatch(),
            E::OnNotice if handle == ui.ready.handle => {
                let Ok(result) = rx.try_recv() else {
                    return;
                };
                busy.set(false);
                ui.reload.set_enabled(true);
                ui.preview.set_enabled(true);
                ui.refresh_label(s.zh);
                if let Some(change) = result {
                    if let Some(next) = change.snapshot {
                        let selection = next.focus.map(Scope::Project).or_else(|| {
                            if s.scan.is_none() {
                                Some(Scope::Home)
                            } else {
                                Scope::selected(&s.projects, ui.scope.selection())
                            }
                        });
                        s.preview = next.preview;
                        s.projects = rules::project_rows(next.scan.report(), &[]);
                        s.scan = Some(next.scan);
                        ui.set_projects(s, selection.and_then(|scope| scope.index(&s.projects)));
                        ui.set_tools(s);
                        ui.categories(s);
                    }
                    if change.unavailable {
                        nwg::modal_info_message(
                            &ui.window,
                            &ui.window.text(),
                            if s.zh {
                                "所选项目已变更或无法安全读取。请重新选择本地项目目录。"
                            } else {
                                "The selected directory changed or could not be checked. Choose a local project folder again."
                            },
                        );
                    }
                } else {
                    ui.detail.set_text(if s.zh {
                        "找不到主目录"
                    } else {
                        "Home directory unavailable"
                    });
                }
            }
            E::OnButtonClick if handle == ui.reload.handle => scan(None, s.preview.clone()),
            E::OnButtonClick if handle == ui.preview.handle => {
                if ui.dialog.run(Some(&ui.window))
                    && let Ok(folder) = ui.dialog.get_selected_item()
                {
                    scan(Some(PathBuf::from(folder)), s.preview.clone());
                }
            }
            E::OnButtonClick if handle == ui.source.handle => ui.select(s, true),
            E::OnButtonClick if handle == ui.language.handle => {
                s.zh = !s.zh;
                ui.labels(s.zh);
                ui.set_projects(s, ui.scope.selection());
                ui.set_tools(s);
                ui.categories(s);
            }
            E::OnComboxBoxSelection if handle == ui.scope.handle => {
                ui.set_tools(s);
                ui.categories(s)
            }
            E::OnComboxBoxSelection if handle == ui.tools.handle => ui.categories(s),
            E::OnListBoxSelect if handle == ui.pages.handle => ui.filter(s),
            E::OnListBoxSelect if handle == ui.rows.handle => ui.select(s, false),
            E::OnTextInput if handle == ui.find.handle => ui.filter(s),
            _ => {}
        }
    });
    nwg::dispatch_thread_events();
    nwg::unbind_event_handler(&handler);
    Ok(())
}
