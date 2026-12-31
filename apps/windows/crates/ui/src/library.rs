//! Editors validate drafts before committing them to the active library.
use super::*;
use gpui_kit::Focusable;
use gpui_kit::component::{
    Disableable, Sizable,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    menu::DropdownMenu,
    popover::Popover,
    scroll::ScrollableElement,
    tooltip::Tooltip,
};
use rcharness_core::model::Action;
use std::rc::Rc;

use gpui_kit::{assets::IconName as Symbol, component::Icon};

mod applications;
pub(crate) use applications::app_icon;
mod binding;
mod editor;
mod pad;
mod phrases;
mod tags;
mod workspace;
use editor::Editor;
pub(super) use editor::profile_name_error;
pub(super) use rcharness_core::model::UndoHistory;

pub(crate) fn picker<T: Clone + 'static>(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    choices: Vec<(String, T)>,
    cx: &Context<Dashboard>,
    select: impl Fn(&mut Dashboard, T, &mut Window, &mut Context<Dashboard>) + 'static,
) -> AnyElement {
    shared_picker(Button::new(id), label, choices.into(), cx, select)
}

// A long macro and the application list each reuse the same menu in many rows.
pub(crate) fn shared_picker<T: Clone + 'static>(
    mut trigger: Button,
    label: impl Into<SharedString>,
    choices: Rc<[(String, T)]>,
    cx: &Context<Dashboard>,
    select: impl Fn(&mut Dashboard, T, &mut Window, &mut Context<Dashboard>) + 'static,
) -> AnyElement {
    let label = label.into();
    // DropdownMenuPopover lays the button out inside a separate trigger.
    // Grow its slot in the parent row, then fill that slot with the button.
    let grow = trigger.style().flex_grow == Some(1.);
    let owner = cx.weak_entity();
    let select = Rc::new(select);
    let picker = trigger
        .small()
        .when(grow, |b| b.flex_none().w_full())
        .accessibility_label(label.clone())
        .pl(px(7.))
        .pr(px(2.))
        .child(
            row()
                .w_full()
                .min_w(px(0.))
                .child(
                    control_label(label.clone(), BODY_SIZE, FontWeight::NORMAL)
                        .flex_1()
                        .truncate(),
                )
                .child(picker_indicator(cx)),
        )
        .tooltip(label.clone())
        .disabled(choices.is_empty())
        .dropdown_menu(move |mut menu, _, _| {
            menu = menu.scrollable(true).max_h(px(320.)).min_w(px(154.));
            for (name, value) in choices.iter() {
                let (owner, select, value) = (owner.clone(), select.clone(), value.clone());
                menu = menu.item(
                    menu_item(name.clone())
                        .checked(name.as_str() == label.as_ref())
                        .on_click(move |_, window, cx| {
                            let _ = owner.update(cx, |this, cx| {
                                select(this, value.clone(), window, cx);
                            });
                        }),
                );
            }
            menu
        });
    if grow {
        div()
            .flex_1()
            .min_w(px(0.))
            .child(picker)
            .into_any_element()
    } else {
        picker.into_any_element()
    }
}

pub(crate) struct Library {
    search: Entity<InputState>,
    search_prompt: &'static str,
    editor: Option<Editor>,
    deleting: Option<usize>,
    assigning: Option<&'static str>,
    binding: Option<binding::Assignment>,
    profile_preview: Option<usize>,
    pub(super) tag_filter: Vec<String>,
    macro_filter: workspace::MacroFilter,
    manager: Option<tags::Manager>,
    more: Option<usize>,
    list_focus: FocusHandle,
    revealed: Option<(usize, usize)>,
    list: gpui_kit::ScrollHandle,
    phrase: Option<phrases::PhraseEditor>,
}

impl Library {
    pub(super) fn dismiss_assignment(&mut self) {
        self.binding = None;
    }

    fn reveal_selection(&mut self, index: usize, row: usize) {
        if self.revealed != Some((index, row)) {
            self.revealed = Some((index, row));
            self.list.scroll_to_item(row);
        }
    }

    pub(crate) fn new(window: &mut Window, cx: &mut Context<Dashboard>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("搜索", "Search")));
        cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.library.deleting = None;
                this.library.revealed = None;
                cx.notify();
            }
        })
        .detach();
        Self {
            search,
            search_prompt: tr("搜索", "Search"),
            editor: None,
            deleting: None,
            assigning: None,
            binding: None,
            profile_preview: None,
            tag_filter: vec![],
            macro_filter: Default::default(),
            manager: None,
            more: None,
            list_focus: cx.focus_handle(),
            revealed: None,
            list: Default::default(),
            phrase: None,
        }
    }
}

fn card(cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .min_w(px(0.))
        .min_h(px(0.))
        .rounded(px(10.))
        .border_1()
        .border_color(cx.theme().border)
        .bg(panel_bg(cx))
}

fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(15.))
        .line_height(px(19.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

fn action_button(id: impl Into<ElementId>, label: &'static str) -> Button {
    Button::new(id)
        .secondary()
        .small()
        .h(px(28.))
        .px(px(9.))
        .action_label(label)
}

fn title_input(state: &Entity<InputState>, label: &'static str) -> Input {
    Input::new(state)
        .small()
        .min_h(px(22.))
        .max_h(px(22.))
        .text_size(px(BODY_SIZE))
        .aria_label(label)
}

fn search_input(state: &Entity<InputState>, label: &'static str, cx: &App) -> Input {
    Input::new(state)
        .cleanable(true)
        .prefix(
            Icon::new(Symbol::Search)
                .size(px(14.))
                .text_color(cx.theme().muted_foreground),
        )
        .small()
        .min_h(px(30.))
        .max_h(px(30.))
        .text_size(px(BODY_SIZE))
        .aria_label(label)
}

fn scrolled(id: &'static str, content: impl IntoElement) -> AnyElement {
    div()
        .size_full()
        .min_h(px(0.))
        .overflow_y_scrollbar()
        .id(id)
        .child(content)
        .into_any_element()
}

fn details(title: String, description: String, cx: &App) -> Div {
    div()
        .flex_1()
        .min_w(px(0.))
        .flex()
        .flex_col()
        .gap(px(3.))
        .font_weight(FontWeight::MEDIUM)
        .child(div().truncate().line_height(px(16.)).child(title))
        .when(!description.is_empty(), |d| {
            d.child(
                caption(description, cx)
                    .font_weight(FontWeight::NORMAL)
                    .line_height(px(15.))
                    .truncate(),
            )
        })
}

fn empty_state(icon: Icon, title: &'static str, detail: &'static str, cx: &App) -> Div {
    column()
        .items_center()
        .gap_2()
        .py(px(35.))
        .text_center()
        .child(
            div().mb(px(5.)).child(
                icon.size(px(32.))
                    .text_color(cx.theme().muted_foreground.opacity(0.65)),
            ),
        )
        .child(heading(title).text_size(px(13.)))
        .child(caption(detail, cx).max_w(px(360.)).line_height(px(16.)))
}

fn arrow_delta(event: &KeyDownEvent) -> Option<isize> {
    if event.keystroke.modifiers.modified() {
        return None;
    }
    match event.keystroke.key.as_str() {
        "up" => Some(-1),
        "down" => Some(1),
        _ => None,
    }
}

impl Dashboard {
    pub(super) fn has_pending_edit(&self, cx: &App) -> bool {
        self.edit.is_some()
            || self.confirm_reset.is_some()
            || self.confirm_clear
            || self.pending.is_some()
            || self.feedback.is_some()
            || self.tools.picking()
            || self.tools.recording().is_some()
            || self.library.manager.is_some()
            || self.library.more.is_some()
            || self.library.binding.is_some()
            || self.library.assigning.is_some()
            || self.library.deleting.is_some()
            || self
                .library
                .editor
                .as_ref()
                .is_some_and(|editor| editor.has_draft(&self.settings, cx))
            || self
                .library
                .phrase
                .as_ref()
                .is_some_and(|editor| editor.has_draft(&self.settings))
    }

    pub(super) fn undo_controls(&self, cx: &Context<Self>) -> Option<Div> {
        let name = self.undo.last_name()?.to_owned();
        let blocked = self.has_pending_edit(cx);
        Some(
            row()
                .flex_shrink_0()
                .h(px(46.))
                .gap_3()
                .px(px(PAGE_PADDING))
                .border_t_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().foreground.opacity(0.045))
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_size(px(BODY_SIZE))
                        .child(tr_format!("已删除「{name}」", "Deleted “{name}”"))
                        .id("undo-name")
                        .tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx)),
                )
                .child(
                    Button::new("undo-delete")
                        .xsmall()
                        .h(px(22.))
                        .sized_label(tr("撤销删除", "Undo"), 11.)
                        .tooltip(tr("恢复最近删除的项目、顺序及分配；本次运行内可连续撤销", "Restore the last deleted item, its position and assignments. Undo is available until you quit."))
                        .disabled(blocked)
                        .on_click(cx.listener(|this, _, _, cx| this.change_library(None, cx))),
                )
                .child(
                    Button::new("dismiss-undo")
                        .xsmall()
                        .ghost()
                        .sized_label("×", CAPTION_SIZE)
                        .accessibility_label(tr("关闭删除撤销提示", "Dismiss undo prompt"))
                        .tooltip(tr("关闭删除撤销提示", "Dismiss undo prompt"))
                        .disabled(blocked)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.undo = UndoHistory::default();
                            cx.notify();
                        })),
                ),
        )
    }

    pub(super) fn library_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !matches!(
            self.page,
            Page::Macros | Page::Profiles | Page::Apps | Page::Phrases
        ) || self.feedback.is_some()
            || event.is_held
            || event.keystroke.modifiers.modified()
        {
            return false;
        }
        if let Some(manager) = &self.library.manager {
            if event.keystroke.key == "escape" {
                if manager.is_catalog() {
                    self.library.manager = None;
                } else {
                    self.manage_tags(w, cx);
                }
            } else if matches!(event.keystroke.key.as_str(), "enter" | "return")
                && manager.is_catalog()
            {
                self.library.manager = None;
            } else {
                return false;
            }
        } else if event.keystroke.key == "escape" {
            if self.library.deleting.is_some() {
                self.library.deleting = None;
            } else if self.library.binding.is_some() {
                self.library.binding = None;
            } else if self.library.assigning.is_some() {
                self.library.assigning = None;
            } else if self.page != Page::Macros && self.library.editor.is_some() {
                self.library.editor = None;
            } else if self.library.search.focus_handle(cx).is_focused(w)
                && !self.library.search.read(cx).value().is_empty()
            {
                self.library
                    .search
                    .update(cx, |f, cx| f.set_value("", w, cx));
                self.library.revealed = None;
                cx.notify();
                return true;
            } else {
                return false;
            }
        } else {
            return false;
        }
        self.focus.focus(w, cx);
        cx.notify();
        true
    }

    pub(super) fn library_sheet(&self, cx: &Context<Self>) -> Option<Div> {
        if let Some(manager) = &self.library.manager {
            return Some(sheet("tag-manager", 440., manager.render(self, cx), cx));
        }
        if let Some(binding) = &self.library.binding {
            return Some(sheet(
                "assignment",
                440.,
                binding.render(&self.settings, cx),
                cx,
            ));
        }
        if let Some(i) = self.library.deleting {
            let (title, detail, action) = match self.page {
                Page::Phrases => {
                    return Some(sheet(
                        "phrase-delete",
                        528.,
                        self.deletion_preview(
                            i,
                            Action::Phrase(self.settings.phrases.get(i)?.id.clone()),
                            cx,
                        ),
                        cx,
                    ));
                }
                Page::Macros => {
                    return Some(sheet(
                        "macro-delete",
                        528.,
                        self.deletion_preview(
                            i,
                            Action::Macro(self.settings.macros.get(i)?.id.clone()),
                            cx,
                        ),
                        cx,
                    ));
                }
                Page::Apps => (
                    tr("移除应用绑定？", "Unlink app?").to_owned(),
                    Some(tr_format!(
                        "将移除「{}」并解除方案绑定。按键方案和应用本身会保留。",
                        "Remove “{}” from the list and unlink its profile. The app and profile are kept.",
                        self.settings.apps.get(i)?.name
                    )),
                    tr("移除应用绑定", "Unlink app"),
                ),
                Page::Profiles => (
                    tr_format!(
                        "删除「{}」？",
                        "Delete “{}”?",
                        self.settings
                            .profile_label(self.settings.current().profiles.get(i)?)
                    ),
                    None,
                    tr("删除方案", "Delete profile"),
                ),
                _ => return None,
            };
            return Some(sheet(
                "remove-confirm",
                420.,
                column()
                    .gap_4()
                    .child(heading(title).text_size(px(18.)).line_height(px(22.)))
                    .when_some(detail, |d, t| {
                        d.child(caption(t, cx).text_size(px(BODY_SIZE)))
                    })
                    .child(self.delete_buttons(i, Some(action), cx)),
                cx,
            ));
        }
        let editor = self.library.editor.as_ref()?;
        if self.page == Page::Macros {
            return None;
        }
        let width = if self.page == Page::Profiles {
            420.
        } else {
            520.
        };
        Some(sheet("library-editor", width, editor.render(self, cx), cx))
    }

    fn delete_buttons(&self, i: usize, action: Option<&'static str>, cx: &Context<Self>) -> Div {
        row()
            .justify_end()
            .child(
                action_button(("cancel-delete", i), tr("取消", "Cancel")).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.library.deleting = None;
                        cx.notify();
                    },
                )),
            )
            .when_some(action, |d, title| {
                d.child(
                    action_button(("confirm-delete", i), title)
                        .danger()
                        .on_click(cx.listener(move |this, _, _, cx| this.remove_item(i, cx))),
                )
            })
    }

    pub(crate) fn library_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let prompt = match self.page {
            Page::Profiles => tr("搜索方案或应用", "Search profiles or apps"),
            Page::Macros => tr("搜索组合动作", "Search macros"),
            Page::Phrases => tr("搜索标题或正文", "Search titles or text"),
            _ => tr("搜索", "Search"),
        };
        if self.library.search_prompt != prompt {
            self.library.search_prompt = prompt;
            self.library
                .search
                .update(cx, |field, cx| field.set_placeholder(prompt, window, cx));
        }
        let content = match self.page {
            Page::Apps => self.applications(cx),
            Page::Phrases => self.phrases(window, cx).into_any_element(),
            Page::Profiles => self.profiles(window, cx).into_any_element(),
            Page::Macros => self.macros(window, cx).into_any_element(),
            _ => unreachable!(),
        };
        div()
            .size_full()
            .relative()
            .min_h(px(0.))
            .child(content)
            .into_any_element()
    }

    fn library_row(&self, i: usize, row: Div, can_delete: bool, cx: &Context<Self>) -> Div {
        if !can_delete {
            return row;
        }
        let id = ("delete", i);
        let remove = match self.page {
            Page::Macros => Button::new(id)
                .xsmall()
                .ghost()
                .text_color(cx.theme().danger)
                .sized_label(tr("删除组合动作", "Delete macro"), CAPTION_SIZE),
            Page::Profiles => {
                action_button(id, tr("删除方案", "Delete profile")).text_color(cx.theme().danger)
            }
            Page::Apps => Button::new(id)
                .small()
                .w_full()
                .ghost()
                .text_color(cx.theme().danger)
                .body_label(tr("移除应用绑定", "Unlink app")),
            _ => Button::new(id)
                .xsmall()
                .h(px(18.))
                .min_w(px(36.))
                .sized_label(tr("删除", "Delete"), 11.),
        };
        row.child(remove.on_click(cx.listener(move |this, _, w, cx| {
            this.tools.stop();
            this.library.more = None;
            this.focus.focus(w, cx);
            this.library.deleting = Some(i);
            cx.notify();
        })))
    }

    fn remove_item(&mut self, i: usize, cx: &mut Context<Self>) {
        let item = match self.page {
            Page::Profiles => LibraryItem::Profile(i),
            Page::Apps => LibraryItem::App(i),
            Page::Phrases => LibraryItem::Phrase(i),
            Page::Macros => LibraryItem::Macro(i),
            _ => return,
        };
        self.change_library(Some(item), cx);
    }

    fn change_library(&mut self, item: Option<LibraryItem>, cx: &mut Context<Self>) {
        let removed_tag = match item {
            Some(LibraryItem::Tag(i)) => self.settings.macro_tags.get(i).map(|t| t.id.clone()),
            _ => None,
        };
        self.refresh_foreground();
        let persist = |next: &Settings| next.save(&self.path);
        let result = match item {
            Some(item) => self.undo.delete(
                &mut self.settings,
                item,
                self.runtime.front().unwrap_or_default(),
                persist,
            ),
            None => self.undo.undo(
                &mut self.settings,
                self.runtime.front().unwrap_or_default(),
                persist,
            ),
        };
        match result {
            Ok(()) => {
                self.runtime.refresh_shortcuts(&self.settings);
                self.runtime.dirty = None;
                // Deleting a tag does not reorder macros. Keep an unfinished step
                // and any draft name while pruning the now-invalid selection.
                if let Some(tag) = removed_tag {
                    if let Some(editor) = &mut self.library.editor {
                        editor.remove_tag(&tag);
                        if editor.has_draft(&self.settings, cx) {
                            self.library.macro_filter.remove_tag(&tag);
                        }
                    }
                } else {
                    self.library.editor = None;
                }
                self.library.more = None;
                self.library.revealed = None;
                self.library.phrase = None;
                self.library
                    .tag_filter
                    .retain(|id| self.settings.tags().any(|tag| &tag.id == id));
                if item.is_none() {
                    self.notices.success(tr("已撤销删除", "Deletion undone"));
                }
            }
            Err(e) => self.notices.error(e),
        }
        self.library.deleting = None;
        self.library.profile_preview = None;
        cx.notify();
    }

    fn save_library(&mut self, mut next: Settings, cx: &mut Context<Self>) {
        self.refresh_foreground();
        next.activate_app(self.runtime.front().unwrap_or_default());
        if let Err(message) = next.save(&self.path) {
            self.notices.error(message);
            cx.notify();
            return;
        }
        if self.library.binding.is_none() {
            self.library.editor = None;
        }
        self.library.binding = None;
        self.library.assigning = None;
        self.settings = next;
        self.runtime.refresh_shortcuts(&self.settings);
        self.runtime.dirty = None;
        cx.notify();
    }
}

fn edit_button(i: usize, title: &'static str, cx: &Context<Dashboard>) -> Button {
    action_button(("edit", i), title)
        .on_click(cx.listener(move |this, _, w, cx| this.edit_item(Some(i), w, cx)))
}
