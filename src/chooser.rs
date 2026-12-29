//! Standalone native review dialog. No implicit folder traversal or writes.
use bd_gui::{
    ActionAvailability, ButtonVariant, Icon, Role, TextField, action_button, button_variant, col,
    color, divider_h, drag_spacer, icon_button, icon_view, keyboard_group, resize_grips, row,
    section_label, titlebar_shell,
};
use bd_portal::choice::{self, Entry, Mode, Selection, Spec};
use gpui::{
    App, AppContext, Context, Div, Entity, Focusable, IntoElement, UniformListScrollHandle, Window,
    div, prelude::*, px,
};
use std::{cell::RefCell, collections::BTreeSet, path::PathBuf, rc::Rc};

pub fn run(spec: Spec) -> Result<Option<Selection>, Box<dyn std::error::Error>> {
    let result = Rc::new(RefCell::new(None));
    let returned = result.clone();
    bd_gui::application().run(move |cx: &mut App| {
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        bd_gui::start_theme_sync(cx, bd_gui::DesktopTheme::Vesper, None);
        let Ok(window_spec) = bd_gui::AppWindowSpec::standard("org.babydragon.portal") else {
            cx.quit();
            return;
        };
        let opened = cx.open_window(window_spec.options(cx, None), move |w, cx| {
            w.set_window_title("Baby Dragon · Review file access");
            cx.new(|cx| Chooser::new(spec, returned, w, cx))
        });
        cx.spawn(async move |cx| {
            if opened.await.is_ok() {
                cx.update(|cx| cx.activate(true));
            } else {
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
    Ok(result.borrow_mut().take())
}
struct Chooser {
    spec: Spec,
    result: Rc<RefCell<Option<Selection>>>,
    location: Entity<TextField>,
    name: Entity<TextField>,
    search: Entity<TextField>,
    folder: Option<PathBuf>,
    entries: Vec<Entry>,
    visible: Vec<usize>,
    selected: BTreeSet<PathBuf>,
    filter: Option<usize>,
    mime: Vec<(String, glob::Pattern)>,
    review: Option<Selection>,
    scroll: UniformListScrollHandle,
    status: String,
    busy: bool,
}
impl Chooser {
    fn new(
        spec: Spec,
        result: Rc<RefCell<Option<Selection>>>,
        _w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let location = spec
            .folder
            .as_ref()
            .map(|p| p.display().to_string())
            .or_else(|| std::env::var("HOME").ok())
            .unwrap_or_default();
        let location = cx.new(|cx| {
            TextField::new("Folder", "Enter an absolute folder", location, 4096, cx)
                .expect("bounded folder text")
        });
        let name = cx.new(|cx| {
            TextField::new("Filename", "Filename…", spec.name.clone(), 255, cx)
                .expect("bounded name")
        });
        let search = cx.new(|cx| {
            TextField::new("Search", "Filter file names…", "", 1024, cx).expect("bounded search")
        });
        cx.observe(&search, |v, _, cx| {
            v.rebuild(cx);
            cx.notify();
        })
        .detach();
        cx.observe(&name, |v, _, cx| {
            v.review = None;
            cx.notify();
        })
        .detach();
        let filter = spec
            .current_filter
            .or_else(|| (!spec.filters.is_empty()).then_some(0));
        Self {
            spec,
            result,
            location,
            name,
            search,
            folder: None,
            entries: vec![],
            visible: vec![],
            selected: BTreeSet::new(),
            filter,
            mime: choice::mime_globs(),
            review: None,
            scroll: UniformListScrollHandle::new(),
            status: "Choose Browse to view the suggested folder. Nothing is shared until Allow."
                .into(),
            busy: false,
        }
    }
    fn rebuild(&mut self, cx: &mut Context<Self>) {
        let Ok(query) = bd_search::Query::parse(self.search.read(cx).text()) else {
            self.visible.clear();
            return;
        };
        self.visible = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                (e.directory
                    || choice::filter_accepts(&self.spec, self.filter, &e.path, &self.mime))
                .then(|| {
                    query
                        .find(&e.path.file_name()?.to_string_lossy())
                        .map(|m| (m.cost, i))
                })
                .flatten()
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|(_, i)| i)
            .collect();
        self.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
    }
    fn browse(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.review = None;
        let task = cx
            .background_executor()
            .spawn(async move { choice::list(&path) });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |v, cx| {
                v.busy = false;
                match result {
                    Ok((folder, entries, capped)) => {
                        v.selected.clear();
                        v.location.update(cx, |f, cx| {
                            let _ = f.set_text(folder.display().to_string(), cx);
                        });
                        v.folder = Some(folder);
                        v.entries = entries;
                        v.rebuild(cx);
                        v.status = format!(
                            "{} entries{}",
                            v.entries.len(),
                            if capped {
                                " · bounded listing; enter a more specific folder"
                            } else {
                                ""
                            }
                        );
                    }
                    Err(e) => v.status = format!("Folder unavailable: {e}"),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn select(&mut self, path: PathBuf, directory: bool, cx: &mut Context<Self>) {
        self.review = None;
        if self.spec.multiple && (self.spec.mode == Mode::OpenFolder) == directory {
            if !self.selected.remove(&path) && self.selected.len() < choice::MAX_CHOICE {
                self.selected.insert(path.clone());
            }
        } else {
            self.selected.clear();
            self.selected.insert(path.clone());
        }
        if self.spec.mode == Mode::SaveFile
            && !directory
            && let Some(name) = path.file_name().and_then(|s| s.to_str())
        {
            self.name.update(cx, |f, cx| {
                let _ = f.set_text(name.to_owned(), cx);
            });
        }
        cx.notify();
    }
    fn browse_selected(&mut self, cx: &mut Context<Self>) {
        if self.selected.len() == 1
            && let Some(path) = self.selected.first().cloned()
            && self.entries.iter().any(|e| e.path == path && e.directory)
        {
            self.browse(path, cx);
        }
    }
    fn cycle_filter(&mut self, cx: &mut Context<Self>) {
        if self.spec.filters.is_empty() {
            return;
        }
        self.filter = match self.filter {
            Some(n) if n + 1 < self.spec.filters.len() => Some(n + 1),
            Some(_) => None,
            None => Some(0),
        };
        self.selected.clear();
        self.review = None;
        self.rebuild(cx);
        cx.notify();
    }
    fn prepare(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(folder) = &self.folder else {
            self.status = "Browse to a folder first.".into();
            cx.notify();
            return;
        };
        let mut overwrite = false;
        let paths = match self.spec.mode {
            Mode::OpenFile => self.selected.iter().cloned().collect(),
            Mode::OpenFolder if self.selected.is_empty() => vec![folder.clone()],
            Mode::OpenFolder => self.selected.iter().cloned().collect(),
            Mode::SaveFile => {
                let name = self.name.read(cx).text();
                if !choice::valid_name(name) {
                    self.status = "Enter a valid filename.".into();
                    cx.notify();
                    return;
                }
                let path = folder.join(name);
                overwrite = std::fs::symlink_metadata(&path).is_ok();
                vec![path]
            }
            Mode::SaveFiles => self
                .spec
                .names
                .iter()
                .map(|name| folder.join(name))
                .collect(),
        };
        match Selection::prepare(&self.spec, paths, self.filter, overwrite) {
            Ok(review) => {
                self.status = if overwrite {
                    "Review the existing file carefully. The requesting app may overwrite it."
                        .into()
                } else {
                    "Review every requested path before allowing access.".into()
                };
                self.review = Some(review);
            }
            Err(e) => {
                self.status = format!("Cannot review selection: {e}");
            }
        }
        cx.notify();
    }
    fn apply(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(review) = self.review.take() else {
            return;
        };
        if let Err(e) = choice::verify(&self.spec, &review) {
            self.status = format!("Selection changed: {e}");
            cx.notify();
            return;
        }
        *self.result.borrow_mut() = Some(review);
        w.remove_window();
    }
    fn key(&mut self, e: &gpui::KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if e.keystroke.key == "escape" && !e.is_held {
            if self.review.take().is_some() {
                cx.notify();
            } else {
                w.remove_window();
            }
            w.prevent_default();
            cx.stop_propagation();
        } else if e.keystroke.key == "enter"
            && self.location.read(cx).focus_handle(cx).is_focused(w)
            && !e.is_held
        {
            self.browse(PathBuf::from(self.location.read(cx).text()), cx);
            w.prevent_default();
            cx.stop_propagation();
        }
    }
}
fn avail(b: bool) -> ActionAvailability {
    if b {
        ActionAvailability::Ready
    } else {
        ActionAvailability::Disabled
    }
}
impl Chooser {
    fn chrome(&self, w: &Window) -> Div {
        let client = matches!(w.window_decorations(), gpui::Decorations::Client { .. });
        titlebar_shell()
            .child(
                row()
                    .gap_2()
                    .h_full()
                    .px_2()
                    .child(icon_view(Icon::Review, 18., Role::Accent))
                    .child("Baby Dragon · Portal")
                    .when(client, |d| {
                        d.on_mouse_down(gpui::MouseButton::Left, |e, w, _| {
                            if e.click_count == 2 {
                                w.zoom_window();
                            } else {
                                w.start_window_move();
                            }
                        })
                        .on_mouse_down(gpui::MouseButton::Right, |e, w, _| {
                            w.show_window_menu(e.position)
                        })
                    }),
            )
            .child(drag_spacer(client))
            .when(client, |d| {
                d.child(
                    icon_button("close", Icon::Close, "Cancel request", false)
                        .on_click(|_, w, _| w.remove_window()),
                )
            })
    }
    fn listing(&self, cx: &mut Context<Self>) -> Div {
        let host = cx.entity();
        let list = bd_gui::interaction::virtual_list(
            "file-rows",
            self.visible.len(),
            &self.scroll,
            move |i, _, cx| {
                let v = host.read(cx);
                let Some(e) = v.visible.get(i).and_then(|i| v.entries.get(*i)) else {
                    return div().h(px(35.)).into_any_element();
                };
                let path = e.path.clone();
                let dir = e.directory;
                let clicked = host.clone();
                bd_gui::list_row(("entry", i), v.selected.contains(&path))
                    .w_full()
                    .h(px(35.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icon_view(
                        if dir { Icon::Files } else { Icon::Review },
                        17.,
                        if dir { Role::Accent } else { Role::Muted },
                    ))
                    .child(
                        div().flex_1().overflow_hidden().whitespace_nowrap().child(
                            path.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned(),
                        ),
                    )
                    .on_click(move |_, _, cx| {
                        clicked.update(cx, |v, cx| v.select(path.clone(), dir, cx))
                    })
                    .into_any_element()
            },
        )
        .size_full();
        col()
            .flex_1()
            .min_h(px(0.))
            .gap_2()
            .child(
                row()
                    .gap_2()
                    .child(action_button(
                        "up",
                        "Up",
                        ButtonVariant::Secondary,
                        avail(
                            !self.busy && self.folder.as_ref().and_then(|p| p.parent()).is_some(),
                        ),
                        cx.listener(|v, _, _, cx| {
                            if let Some(p) = v
                                .folder
                                .as_ref()
                                .and_then(|p| p.parent())
                                .map(|p| p.to_owned())
                            {
                                v.browse(p, cx);
                            }
                        }),
                    ))
                    .child(div().flex_1().min_w(px(0.)).child(self.location.clone()))
                    .child(action_button(
                        "browse",
                        "Browse",
                        ButtonVariant::Primary,
                        avail(!self.busy),
                        cx.listener(|v, _, _, cx| {
                            v.browse(PathBuf::from(v.location.read(cx).text()), cx)
                        }),
                    )),
            )
            .child(
                row()
                    .gap_2()
                    .child(div().flex_1().child(self.search.clone()))
                    .when(!self.spec.filters.is_empty(), |d| {
                        d.child(
                            button_variant(
                                "filter",
                                self.filter
                                    .and_then(|i| self.spec.filters.get(i))
                                    .map(|f| f.0.clone())
                                    .unwrap_or("All files".into()),
                                ButtonVariant::Secondary,
                            )
                            .on_click(cx.listener(|v, _, _, cx| v.cycle_filter(cx))),
                        )
                    })
                    .child(action_button(
                        "enter-folder",
                        "Open selected folder",
                        ButtonVariant::Secondary,
                        avail(
                            !self.busy
                                && self.selected.len() == 1
                                && self
                                    .entries
                                    .iter()
                                    .any(|e| e.directory && self.selected.contains(&e.path)),
                        ),
                        cx.listener(|v, _, _, cx| v.browse_selected(cx)),
                    )),
            )
            .child(divider_h())
            .child(div().flex_1().min_h(px(0.)).child(list))
            .when(self.spec.mode == Mode::SaveFile, |d| {
                d.child(
                    row()
                        .gap_2()
                        .child(section_label("Filename"))
                        .child(div().flex_1().child(self.name.clone())),
                )
            })
            .when(self.spec.mode == Mode::SaveFiles, |d| {
                d.child(div().text_color(color(Role::Muted)).child(format!(
                    "{} proposed new files. Existing files will not be accepted.",
                    self.spec.names.len()
                )))
            })
            .child(
                row()
                    .gap_2()
                    .child(div().flex_1().text_color(color(Role::Muted)).child(format!(
                        "{} selected · no contents opened",
                        self.selected.len()
                    )))
                    .child(
                        button_variant("cancel", "Cancel", ButtonVariant::Secondary)
                            .on_click(|_, w, _| w.remove_window()),
                    )
                    .child(action_button(
                        "review",
                        if matches!(self.spec.mode, Mode::SaveFile | Mode::SaveFiles) {
                            "Review destination"
                        } else {
                            "Review selection"
                        },
                        ButtonVariant::Primary,
                        avail(!self.busy && self.folder.is_some()),
                        cx.listener(|v, _, _, cx| v.prepare(cx)),
                    )),
            )
    }
    fn review_panel(&self, cx: &mut Context<Self>) -> Div {
        let Some(review) = &self.review else {
            return div();
        };
        let mut paths = col().gap_1();
        for path in &review.paths {
            paths = paths.child(
                div()
                    .text_color(color(Role::Body))
                    .child(path.display().to_string()),
            );
        }
        col().flex_1().min_h(px(0.)).gap_3()
            .child(section_label(if review.overwrite{"Allow application to replace this existing file?"}else{"Allow application to access these exact paths?"}))
            .child(div().text_color(color(Role::Muted)).child("Only these locations will be returned to the portal frontend. Baby Dragon does not write a file."))
            .child(div().id("review-paths").flex_1().overflow_y_scroll().child(paths))
            .child(row().gap_2()
                .child(button_variant("back","Back",ButtonVariant::Secondary).on_click(cx.listener(|v,_,_,cx|{v.review=None;cx.notify();})))
                .child(div().flex_1())
                .child(button_variant("cancel-review","Cancel request",ButtonVariant::Secondary).on_click(|_,w,_|w.remove_window()))
                .child(action_button("allow",if review.overwrite{"Allow replacement"}else{"Allow selected paths"},ButtonVariant::Primary,avail(!self.busy),cx.listener(|v,_,w,cx|v.apply(w,cx)))))
    }
}
impl gpui::Render for Chooser {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        keyboard_group(div().relative())
            .on_key_down(cx.listener(Self::key))
            .size_full()
            .flex()
            .flex_col()
            .bg(bd_gui::canvas_bg())
            .text_color(color(Role::Body))
            .child(self.chrome(w))
            .child(divider_h())
            .child(
                col()
                    .p_4()
                    .gap_2()
                    .flex_1()
                    .min_h(px(0.))
                    .child(
                        div()
                            .text_size(px(22.))
                            .text_color(color(Role::Accent))
                            .child("Application requests file access"),
                    )
                    .child(row().gap_2().child(section_label("Requester")).child(
                        if self.spec.app.is_empty() {
                            "Unknown application".to_owned()
                        } else {
                            self.spec.app.clone()
                        },
                    ))
                    .child(
                        div()
                            .text_color(color(Role::Muted))
                            .child(self.spec.title.clone()),
                    )
                    .child(divider_h())
                    .child(if self.review.is_some() {
                        self.review_panel(cx)
                    } else {
                        self.listing(cx)
                    })
                    .child(divider_h())
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(color(Role::Muted))
                            .child(self.status.clone()),
                    ),
            )
            .children(resize_grips(w))
    }
}
