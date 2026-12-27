//! Editors validate drafts before committing them to the active library.
use super::*;
use gpui_kit::component::{
    Disableable, Sizable,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    menu::DropdownMenu,
    scroll::ScrollableElement,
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
        .child(
            control_label(label.clone(), BODY_SIZE, FontWeight::NORMAL)
                .when(!grow, |d| d.max_w(px(154.)))
                .truncate(),
        )
        .tooltip(label.clone())
        .dropdown_caret(true)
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
    manager: Option<tags::Manager>,
    more: Option<usize>,
    expanded_filter: bool,
    expanded_tags: bool,
    list: gpui_kit::ScrollHandle,
    phrase: Option<phrases::PhraseEditor>,
    active_app: Option<String>,
}

impl Library {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Dashboard>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("搜索"));
        cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.library.deleting = None;
                this.library.profile_preview = None;
                cx.notify();
            }
        })
        .detach();
        Self {
            search,
            search_prompt: "搜索",
            editor: None,
            deleting: None,
            assigning: None,
            binding: None,
            profile_preview: None,
            tag_filter: vec![],
            manager: None,
            more: None,
            expanded_filter: false,
            expanded_tags: false,
            list: Default::default(),
            phrase: None,
            active_app: None,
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
        .child(
            caption(description, cx)
                .font_weight(FontWeight::NORMAL)
                .line_height(px(15.))
                .truncate(),
        )
}

impl Dashboard {
    fn undo_controls(&self, cx: &Context<Self>) -> Option<Div> {
        let name = self.undo.last_name()?;
        Some(
            row()
                .child(
                    caption(format!("已删除「{name}」"), cx)
                        .text_size(px(BODY_SIZE))
                        .truncate()
                        .flex_1(),
                )
                .child(
                    Button::new("undo-delete")
                        .small()
                        .sized_label("撤销删除", 11.)
                        .on_click(cx.listener(|this, _, _, cx| this.change_library(None, cx))),
                ),
        )
    }

    pub(crate) fn library_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let prompt = match self.page {
            Page::Profiles => "搜索方案或应用",
            Page::Macros => "搜索组合动作",
            Page::Phrases => "搜索常用语",
            _ => "搜索",
        };
        if self.library.search_prompt != prompt {
            self.library.search_prompt = prompt;
            self.library
                .search
                .update(cx, |field, cx| field.set_placeholder(prompt, window, cx));
        }
        let subpage = |width, content: Div| {
            div()
                .flex()
                .justify_center()
                .when(self.page == Page::Macros, |d| d.p_5())
                .child(card(cx).w_full().max_w(px(width)).p(px(19.)).child(content))
        };
        if let Some(manager) = &self.library.manager {
            return scrolled("tag-manager", subpage(440., manager.render(self, cx)));
        }
        if let Some(binding) = &self.library.binding {
            return scrolled(
                "assignment",
                subpage(440., binding.render(&self.settings, cx)),
            );
        }
        if let Some(editor) = &self.library.editor
            && self.page != Page::Macros
        {
            let width = if self.page == Page::Profiles {
                420.
            } else {
                520.
            };
            return scrolled("library-editor", subpage(width, editor.render(self, cx)));
        }
        let content = match self.page {
            Page::Apps => self.applications(cx),
            Page::Phrases => self.phrases(window, cx).into_any_element(),
            Page::Profiles => self.profiles(cx).into_any_element(),
            Page::Macros => self.macros(window, cx).into_any_element(),
            _ => unreachable!(),
        };
        div()
            .size_full()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h(px(0.))
                    .child(content)
                    .when(self.page == Page::Macros, |page| {
                        page.children(self.shortcut_picker(cx))
                    }),
            )
            .children(self.undo_controls(cx))
            .into_any_element()
    }

    fn library_row(&self, i: usize, row: Div, can_delete: bool, cx: &Context<Self>) -> Div {
        if !can_delete {
            return row;
        }
        if self.library.deleting == Some(i) {
            let target = match self.page {
                Page::Phrases => Some(Action::Phrase(self.settings.phrases[i].id.clone())),
                Page::Macros => Some(Action::Macro(self.settings.macros[i].id.clone())),
                _ => None,
            };
            if let Some(target) = target {
                return self.deletion_preview(i, target, cx);
            }
            return row
                .child(
                    Button::new(("cancel-delete", i))
                        .small()
                        .body_label("取消")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.library.deleting = None;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new(("confirm-delete", i))
                        .small()
                        .danger()
                        .body_label("确认删除")
                        .on_click(cx.listener(move |this, _, _, cx| this.remove_item(i, cx))),
                );
        }
        let id = ("delete", i);
        let remove = match self.page {
            Page::Macros => Button::new(id)
                .xsmall()
                .ghost()
                .text_color(cx.theme().danger)
                .sized_label("删除组合动作", CAPTION_SIZE),
            Page::Profiles => action_button(id, "删除方案").text_color(cx.theme().danger),
            Page::Apps => Button::new(id).small().ghost().body_label("移除应用绑定"),
            _ => Button::new(id)
                .xsmall()
                .h(px(18.))
                .w(px(36.))
                .sized_label("删除", 11.),
        };
        row.child(remove.on_click(cx.listener(move |this, _, _, cx| {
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
        let persist = |next: &Settings| next.save(&self.path);
        let result = match item {
            Some(item) => self
                .undo
                .delete(&mut self.settings, item, &self.runtime.front, persist),
            None => self
                .undo
                .undo(&mut self.settings, &self.runtime.front, persist),
        };
        match result {
            Ok(()) => {
                self.runtime.dirty = None;
                self.library.editor = None;
                self.library.more = None;
                self.library.phrase = None;
                self.library
                    .tag_filter
                    .retain(|id| self.settings.tags().any(|tag| &tag.id == id));
                self.status = if item.is_some() {
                    "已删除"
                } else {
                    "已撤销删除"
                }
                .into();
            }
            Err(e) => self.status = e,
        }
        self.library.deleting = None;
        self.library.profile_preview = None;
        cx.notify();
    }

    fn save_library(&mut self, mut next: Settings, cx: &mut Context<Self>) {
        if self.page == Page::Apps && !self.runtime.front.is_empty() {
            next.activate_app(&self.runtime.front);
        }
        if let Err(message) = next.save(&self.path) {
            self.status = message;
            cx.notify();
            return;
        }
        if self.library.binding.is_none() {
            self.library.editor = None;
        }
        self.library.binding = None;
        self.library.assigning = None;
        self.settings = next;
        self.runtime.dirty = None;
        self.status = "已保存".into();
        cx.notify();
    }
}

fn edit_button(i: usize, title: &'static str, cx: &Context<Dashboard>) -> Button {
    action_button(("edit", i), title)
        .on_click(cx.listener(move |this, _, w, cx| this.edit_item(Some(i), false, w, cx)))
}
