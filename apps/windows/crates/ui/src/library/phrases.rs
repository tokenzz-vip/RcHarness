use super::*;

// Match ordered characters in a field, never crossing between a title and a
// body. Different search terms can be satisfied by different fields.
fn folded(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars()
        .map(|c| match c {
            '！'..='～' => char::from((c as u32 - 0xfee0) as u8),
            _ => c,
        })
        .flat_map(char::to_lowercase)
        .filter(|c| {
            !c.is_whitespace()
                && !c.is_ascii_punctuation()
                && !matches!(
                    c,
                    '\u{300}'
                        ..='\u{36f}' | '、' | '。' | '“' | '”' | '‘' | '’' | '…' | '—' | '·'
                )
        })
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ǎ' | 'ą' => 'a',
            'ç' | 'ć' | 'č' => 'c',
            'ď' => 'd',
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ě' | 'ę' | 'ė' => 'e',
            'ğ' => 'g',
            'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ǐ' => 'i',
            'ñ' | 'ń' | 'ň' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ō' | 'ǒ' | 'ő' => 'o',
            'ř' => 'r',
            'ś' | 'š' | 'ş' => 's',
            'ť' => 't',
            'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ǔ' | 'ǖ' | 'ǘ' | 'ǚ' | 'ǜ' | 'ů' | 'ű' => {
                'u'
            }
            'ý' | 'ÿ' => 'y',
            'ź' | 'ż' | 'ž' => 'z',
            _ => c,
        })
}

fn matches_phrase(phrase: &Phrase, terms: &[String]) -> bool {
    let fields = [
        &phrase.title,
        &phrase.english_title,
        &phrase.text,
        &phrase.english_text,
    ];
    terms.iter().all(|term| {
        fields.iter().any(|field| {
            let mut chars = folded(field);
            term.chars().all(|wanted| chars.any(|c| c == wanted))
        })
    })
}

// Keep the persisted list in manual order. Pinning is a projection, so a
// phrase returns to its previous position as soon as its last slot is cleared.
fn slots<'a>(settings: &'a Settings, id: &'a str) -> impl Iterator<Item = &'static str> + 'a {
    PAD_KEYS.into_iter().filter(move |key| {
        settings
            .phrase_pad
            .get(*key)
            .is_some_and(|value| value == id)
    })
}

fn phrase_order(settings: &Settings, query: &str) -> Vec<usize> {
    let terms: Vec<_> = query
        .split_whitespace()
        .map(|term| folded(term).collect::<String>())
        .filter(|term| !term.is_empty())
        .collect();
    let mut order: Vec<_> = settings
        .phrases
        .iter()
        .enumerate()
        .filter(|(_, phrase)| matches_phrase(phrase, &terms))
        .map(|(i, _)| i)
        .collect();
    order.sort_by_cached_key(|i| {
        let id = &settings.phrases[*i].id;
        PAD_KEYS
            .iter()
            .position(|key| settings.phrase_pad.get(*key) == Some(id))
            .unwrap_or(PAD_KEYS.len())
    });
    order
}

#[derive(Clone)]
struct DragPhrase {
    id: String,
    title: String,
}

impl Render for DragPhrase {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .bg(cx.theme().background)
            .border_1()
            .border_color(cx.theme().primary)
            .rounded_md()
            .px_3()
            .py_2()
            .max_w(px(260.))
            .truncate()
            .text_size(px(BODY_SIZE))
            .font_weight(FontWeight::MEDIUM)
            .child(self.title.clone())
    }
}

// Rotate visible, unassigned entries only. Hidden and pinned items keep their
// exact manual indices, even when the user has narrowed the list by search.
fn reorder(settings: &mut Settings, query: &str, source: &str, target: &str) -> bool {
    let order: Vec<_> = phrase_order(settings, query)
        .into_iter()
        .filter(|&i| slots(settings, &settings.phrases[i].id).next().is_none())
        .collect();
    let index = |id: &str| order.iter().position(|&i| settings.phrases[i].id == id);
    let (Some(from), Some(to)) = (index(source), index(target)) else {
        return false;
    };
    if from < to {
        for pair in order[from..=to].windows(2) {
            settings.phrases.swap(pair[0], pair[1]);
        }
    } else {
        for pair in order[to..=from].windows(2).rev() {
            settings.phrases.swap(pair[0], pair[1]);
        }
    }
    from != to
}

fn preview(phrase: &Phrase) -> String {
    phrase
        .preview_text()
        .lines()
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .chars()
        .take(120)
        .collect()
}

pub(super) struct PhraseEditor {
    id: String,
    titles: [Entity<InputState>; 2],
    texts: [Entity<TextareaState>; 2],
    error: Option<String>,
}

impl PhraseEditor {
    pub(super) fn has_draft(&self, settings: &Settings) -> bool {
        self.error.is_some() || !settings.phrases.iter().any(|p| p.id == self.id)
    }
    fn new(id: String, data: Option<&Phrase>, w: &mut Window, cx: &mut Context<Dashboard>) -> Self {
        let titles = [
            (
                data.map_or(tr("新常用语", "New phrase"), |p| p.title.as_str()),
                tr("内容1标题", "Title 1"),
            ),
            (
                data.map_or("", |p| p.english_title.as_str()),
                tr("内容2标题", "Title 2"),
            ),
        ]
        .map(|(value, prompt)| {
            let input = cx.new(|cx| {
                InputState::new(w, cx)
                    .placeholder(prompt)
                    .default_value(value.to_owned())
            });
            cx.subscribe(&input, |this, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.store_phrase(cx)
                }
            })
            .detach();
            input
        });
        let texts = [
            (
                data.map_or("", |p| p.text.as_str()),
                tr("内容1正文", "Text 1"),
            ),
            (
                data.map_or("", |p| p.english_text.as_str()),
                tr("内容2正文", "Text 2"),
            ),
        ]
        .map(|(value, prompt)| {
            let input = cx.new(|cx| {
                TextareaState::new(w, cx)
                    .placeholder(prompt)
                    .rows(6)
                    .default_value(value.to_owned())
            });
            cx.subscribe(&input, |this, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.store_phrase(cx)
                }
            })
            .detach();
            input
        });
        Self {
            id,
            titles,
            texts,
            error: None,
        }
    }

    fn render(&self, dashboard: &Dashboard, cx: &Context<Dashboard>) -> Div {
        let index = dashboard
            .settings
            .phrases
            .iter()
            .position(|p| p.id == self.id);
        let title = if let Some(i) = index.filter(|_| self.error.is_none()) {
            dashboard.settings.phrases[i].display_title().to_owned()
        } else {
            self.titles
                .iter()
                .map(|field| field.read(cx).value().to_string())
                .find(|t| !t.trim().is_empty())
                .unwrap_or_else(|| tr("未命名常用语", "Untitled phrase").to_owned())
        };
        let mut body = column().gap_4();
        for i in 0..2 {
            let text = self.texts[i].clone();
            let title_label = [tr("内容1标题", "Title 1"), tr("内容2标题", "Title 2")][i];
            let text_label = [tr("内容1正文", "Text 1"), tr("内容2正文", "Text 2")][i];
            body = body.child(
                column()
                    .gap_2()
                    .when(i == 1, |d| {
                        d.pt_4().border_t_1().border_color(cx.theme().border)
                    })
                    .child(
                        row()
                            .line_height(px(16.))
                            .justify_between()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(tr_format!(
                                "内容 {}",
                                "Text {}",
                                i + 1
                            )))
                            .child(
                                Button::new(("copy", i))
                                    .xsmall()
                                    .h(px(16.))
                                    .px_0()
                                    .ghost()
                                    .text_color(
                                        dashboard::palette(
                                            dashboard.settings.accent,
                                            cx.theme().is_dark(),
                                        )
                                        .ink,
                                    )
                                    .accessibility_label(tr_format!(
                                        "复制内容 {}正文",
                                        "Copy text {}",
                                        i + 1
                                    ))
                                    .child(control_label(
                                        tr("复制", "Copy").into(),
                                        CAPTION_SIZE,
                                        FontWeight::MEDIUM,
                                    ))
                                    .icon(Icon::new(Symbol::Copy))
                                    .disabled(text.read(cx).value().is_empty())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            text.read(cx).value().to_string(),
                                        ));
                                        this.notices.success(tr("常用语已复制", "Phrase copied"));
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        column()
                            .gap(px(6.))
                            .child(
                                caption(tr("标题", "Title"), cx)
                                    .font_weight(FontWeight::MEDIUM)
                                    .line_height(px(15.)),
                            )
                            .child(title_input(&self.titles[i], title_label)),
                    )
                    .child(
                        column()
                            .gap(px(6.))
                            .child(
                                caption(tr("正文", "Text"), cx)
                                    .font_weight(FontWeight::MEDIUM)
                                    .line_height(px(15.)),
                            )
                            .child(
                                Textarea::new(&self.texts[i])
                                    .aria_label(text_label)
                                    .text_size(px(BODY_SIZE))
                                    .line_height(px(16.))
                                    .h(px(130.)),
                            ),
                    ),
            );
        }
        let mut panel = card(cx)
            .flex_1()
            .p(px(15.))
            .gap_4()
            .child(
                row()
                    .justify_between()
                    .child(
                        heading(title.clone())
                            .id("phrase-editor-title")
                            .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
                            .text_size(px(18.))
                            .line_height(px(22.))
                            .truncate()
                            .flex_1(),
                    )
                    .child(caption(tr("修改后自动保存", "Autosaved"), cx).flex_shrink_0()),
            )
            .when_some(self.error.clone(), |d, e| {
                d.child(caption(e, cx).text_color(cx.theme().danger))
            })
            .child(
                div()
                    .overflow_y_scrollbar()
                    .id("phrase-edit")
                    .flex_1()
                    .min_h(px(0.))
                    .child(body),
            );
        if let Some(i) = index {
            panel = panel.child(
                dashboard.library_row(
                    i,
                    row()
                        .justify_end()
                        .pt_4()
                        .border_t_1()
                        .border_color(cx.theme().border),
                    true,
                    cx,
                ),
            );
        } else {
            panel = panel.child(
                row()
                    .justify_between()
                    .child(caption(tr("填写正文后保存", "Enter text to save"), cx))
                    .child(
                        Button::new("cancel-phrase")
                            .small()
                            .body_label(tr("取消", "Cancel"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.library.phrase = None;
                                cx.notify();
                            })),
                    ),
            );
        }
        panel
    }
}

impl Dashboard {
    fn store_phrase(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.library.phrase else {
            return;
        };
        let phrase = Phrase {
            id: editor.id.clone(),
            title: editor.titles[0].read(cx).value().trim().to_owned(),
            text: editor.texts[0].read(cx).value().to_string(),
            english_title: editor.titles[1].read(cx).value().trim().to_owned(),
            english_text: editor.texts[1].read(cx).value().to_string(),
        };
        self.library.deleting = None;
        let mut next = self.settings.clone();
        let new = if let Some(item) = next.phrases.iter_mut().find(|p| p.id == editor.id) {
            *item = phrase;
            false
        } else {
            next.phrases.push(phrase);
            true
        };
        if let Err(e) = next.validate() {
            editor.error = Some(if editor.texts[0].read(cx).value().is_empty() {
                tr("内容 1 正文为空，暂未保存", "Enter text 1 to save").into()
            } else {
                tr_format!("暂未保存 · {e}", "Unsaved · {e}")
            });
        } else {
            editor.error = None;
            self.settings = next;
            self.runtime.refresh_shortcuts(&self.settings);
            self.runtime.dirty.get_or_insert_with(Instant::now);
            if new {
                self.library.list.scroll_to_bottom();
            }
        }
        cx.notify();
    }

    fn move_phrase(&mut self, source: &str, target: &str, cx: &mut Context<Self>) {
        let mut next = self.settings.clone();
        if reorder(&mut next, "", source, target) {
            self.library.deleting = None;
            self.save_library(next, cx);
            let order = phrase_order(&self.settings, "");
            if let Some(index) = order
                .iter()
                .position(|&i| self.settings.phrases[i].id == source)
            {
                self.library.list.scroll_to_item(index);
            }
        }
    }

    fn assignment_picker(&self, key: &'static str, cx: &Context<Self>) -> AnyElement {
        let colors = dashboard::palette(self.settings.accent, cx.theme().is_dark());
        let query = self.library.search.read(cx).value();
        let ordered = phrase_order(&self.settings, &query);
        let count = ordered.len();
        let unassign = row()
            .id("unassign")
            .rounded_md()
            .cursor_pointer()
            .p_2()
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::MEDIUM)
                    .child(tr("不分配", "Unassign")),
            )
            .when(!self.settings.phrase_pad.contains_key(key), |d| {
                d.bg(colors.selection).child(
                    Icon::new(Symbol::Check)
                        .size(px(14.))
                        .text_color(colors.ink),
                )
            })
            .hover(|d| d.bg(cx.theme().muted))
            .on_click(cx.listener(move |this, _, _, cx| {
                let mut next = this.settings.clone();
                next.phrase_pad.remove(key);
                this.save_library(next, cx);
            }));
        let mut list = column().gap_1();
        if ordered.is_empty() {
            let (title, detail) = if query.is_empty() {
                (
                    tr("还没有常用语", "No phrases yet"),
                    tr(
                        "先在常用语库中新建一条",
                        "Create a phrase in the library first",
                    ),
                )
            } else {
                (
                    tr("没有匹配的常用语", "No matching phrases"),
                    tr(
                        "试试更短的关键词，或清除搜索",
                        "Try a shorter search or clear it",
                    ),
                )
            };
            list = list.child(empty_state(Icon::new(Symbol::Search), title, detail, cx));
        }
        for i in ordered {
            let p = &self.settings.phrases[i];
            let selected = self.settings.phrase_pad.get(key) == Some(&p.id);
            let title = p.display_title().to_owned();
            let hint = title.clone();
            list = list.child(
                row()
                    .id(("assign", i))
                    .rounded_md()
                    .cursor_pointer()
                    .p_2()
                    .when(selected, |d| d.bg(colors.selection))
                    .when(!selected, |d| d.hover(|d| d.bg(cx.theme().muted)))
                    .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                    .child(details(title, preview(p), cx).gap_1())
                    .when(selected, |d| {
                        d.child(
                            Icon::new(Symbol::Check)
                                .size(px(14.))
                                .text_color(colors.ink),
                        )
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let mut next = this.settings.clone();
                        next.phrase_pad
                            .insert(key.into(), next.phrases[i].id.clone());
                        this.save_library(next, cx);
                    })),
            );
        }
        let popup = card(cx)
            .w(px(300.))
            .p(px(15.))
            .gap_3()
            .shadow_lg()
            .id("phrase-popup")
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.library.assigning = None;
                cx.notify();
            }))
            .child(
                row().child(mapping::symbol(key).size(px(14.))).child(
                    heading(tr_format!(
                        "{} · 选择常用语",
                        "{} · Choose a phrase",
                        key_name(key)
                    ))
                    .text_size(px(14.))
                    .flex_1()
                    .truncate(),
                ),
            )
            .child(search_input(
                &self.library.search,
                tr("搜索常用语", "Search phrases"),
                cx,
            ))
            .child(unassign)
            .child(
                row()
                    .pt_3()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .justify_between()
                    .child(caption(
                        if query.is_empty() {
                            tr("常用语库", "Phrase library")
                        } else {
                            tr("搜索结果", "Results")
                        },
                        cx,
                    ))
                    .child(caption(tr_format!("{count} 条", "{count} total"), cx)),
            )
            .child(
                div()
                    .id("phrase-popup-results")
                    .h(px(260.))
                    .min_h(px(0.))
                    .overflow_y_scrollbar()
                    .child(list),
            );
        div()
            .absolute()
            .left(px(244.))
            .top_0()
            .bottom(relative(0.25))
            .flex()
            .flex_col()
            .justify_center()
            .child(popup)
            .into_any_element()
    }

    pub(super) fn phrases(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let colors = dashboard::palette(self.settings.accent, cx.theme().is_dark());
        let order = phrase_order(&self.settings, "");
        if self.library.phrase.is_none()
            && let Some(&i) = order.first()
        {
            let p = &self.settings.phrases[i];
            self.library.phrase = Some(PhraseEditor::new(p.id.clone(), Some(p), w, cx));
        }
        let current = order.iter().position(|&i| {
            self.library
                .phrase
                .as_ref()
                .is_some_and(|e| e.id == self.settings.phrases[i].id)
        });
        if let Some(row) = current {
            self.library.reveal_selection(order[row], row);
        }
        let chosen = self.library.phrase.as_ref().map(|e| e.id.as_str());
        let free = order
            .iter()
            .copied()
            .filter(|&i| {
                slots(&self.settings, &self.settings.phrases[i].id)
                    .next()
                    .is_none()
            })
            .collect::<Vec<_>>();
        let pos = free
            .iter()
            .position(|&i| Some(self.settings.phrases[i].id.as_str()) == chosen);
        let mut controls = row();
        for (n, delta) in [-1, 1].into_iter().enumerate() {
            let target = pos
                .and_then(|i| i.checked_add_signed(delta))
                .and_then(|i| free.get(i))
                .map(|&i| self.settings.phrases[i].id.clone());
            controls = controls.child(
                action_button(("move", n), [tr("上移", "Up"), tr("下移", "Down")][n])
                    .min_w(px(67.))
                    .icon(Icon::new(if n == 0 {
                        Symbol::ArrowUp
                    } else {
                        Symbol::ArrowDown
                    }))
                    .disabled(target.is_none())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let (Some(editor), Some(to)) = (&this.library.phrase, &target) {
                            this.move_phrase(&editor.id.clone(), to, cx);
                        }
                    })),
            );
        }
        let mut list = div()
            .id("phrase-list")
            .track_focus(&self.library.list_focus)
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, w, cx| {
                if let Some(delta) = arrow_delta(event) {
                    cx.stop_propagation();
                    w.prevent_default();
                    if let Some(row) = current.and_then(|i| i.checked_add_signed(delta))
                        && let Some(&i) = phrase_order(&this.settings, "").get(row)
                    {
                        let p = &this.settings.phrases[i];
                        this.library.phrase = Some(PhraseEditor::new(p.id.clone(), Some(p), w, cx));
                        cx.notify();
                    }
                }
            }))
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .p(px(9.))
            .pr(px(23.))
            .track_scroll(&self.library.list);
        if order.is_empty() {
            list = list.child(empty_state(
                Page::Phrases.symbol(),
                tr("还没有常用语", "No phrases yet"),
                tr("点击“新建”开始添加。", "Click New to add one."),
                cx,
            ));
        }
        for i in order {
            let phrase = &self.settings.phrases[i];
            let markers = slots(&self.settings, &phrase.id).collect::<Vec<_>>();
            let id = phrase.id.clone();
            let title = phrase.display_title();
            let drag = markers.is_empty();
            let entry = row()
                .id(("phrase", i))
                .h(px(50.))
                .mb_1()
                .rounded(px(8.))
                .px(px(6.))
                .cursor_pointer()
                .when(Some(id.as_str()) == chosen, |d| d.bg(colors.selection))
                .when(Some(id.as_str()) != chosen, |d| {
                    d.hover(|d| d.bg(cx.theme().muted))
                })
                .when(drag, |d| {
                    d.child(
                        Icon::new(Symbol::Menu)
                            .size(px(12.))
                            .text_color(cx.theme().muted_foreground),
                    )
                })
                .child(details(title.to_owned(), preview(phrase), cx))
                .children(
                    markers
                        .into_iter()
                        .map(|s| mapping::symbol(s).size(px(12.)).text_color(colors.ink)),
                )
                .on_click(cx.listener(move |this, _, w, cx| {
                    this.library.list_focus.focus(w, cx);
                    let p = &this.settings.phrases[i];
                    if this.library.phrase.as_ref().is_some_and(|e| e.id == p.id) {
                        return;
                    }
                    this.library.deleting = None;
                    this.library.phrase = Some(PhraseEditor::new(p.id.clone(), Some(p), w, cx));
                    cx.notify();
                }))
                .when(drag, |d| {
                    d.tooltip(|w, cx| {
                        Tooltip::new(tr("拖动此行调整顺序", "Drag to reorder")).build(w, cx)
                    })
                    .on_drag(
                        DragPhrase {
                            id: id.clone(),
                            title: title.to_owned(),
                        },
                        |item, _, _, cx| cx.new(|_| item.clone()),
                    )
                    .drag_over::<DragPhrase>(|d, _, _, cx| d.bg(cx.theme().primary.opacity(0.15)))
                    .on_drop(cx.listener(
                        move |this, source: &DragPhrase, _, cx| {
                            this.move_phrase(&source.id, &id, cx)
                        },
                    ))
                });
            list = list.child(entry);
        }
        let center = card(cx)
            .w(px(232.))
            .flex_shrink_0()
            .child(
                column()
                    .px(px(15.))
                    .pb_3()
                    .gap_0()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        row()
                            .h(px(47.))
                            .justify_between()
                            .child(heading(tr("常用语库", "Phrase library")))
                            .child(
                                action_button("library-add", tr("新建", "New"))
                                    .w(px(68.))
                                    .icon(Icon::new(Symbol::Plus))
                                    .on_click(cx.listener(|this, _, w, cx| {
                                        let id = editor::fresh_id(
                                            "phrase",
                                            this.settings.phrases.iter().map(|p| p.id.as_str()),
                                            &this.undo,
                                        );
                                        this.library.phrase =
                                            Some(PhraseEditor::new(id, None, w, cx));
                                        this.library.deleting = None;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        row()
                            .line_height(px(17.))
                            .mb_2()
                            .justify_between()
                            .child(caption(
                                tr("未绑定项可拖动排序", "Drag free items to sort"),
                                cx,
                            ))
                            .child(caption(
                                tr_format!("{} 条", "{} total", self.settings.phrases.len()),
                                cx,
                            )),
                    )
                    .when(current.is_some(), |d| d.child(controls)),
            )
            .child(list.vertical_scrollbar(&self.library.list));
        let editor = self.library.phrase.as_ref().map_or_else(
            || {
                card(cx)
                    .flex_1()
                    .p_4()
                    .child(
                        row()
                            .child(Icon::new(Symbol::Pencil).size(px(15.)))
                            .child(heading(tr("常用语内容", "Phrase details"))),
                    )
                    .child(div().flex_1().flex().items_center().child(empty_state(
                        Page::Phrases.symbol(),
                        tr("选择一条常用语", "Select a phrase"),
                        tr(
                            "选择后可编辑两组标题和正文。",
                            "Edit both titles and text entries here.",
                        ),
                        cx,
                    )))
            },
            |e| e.render(self, cx),
        );
        div()
            .flex()
            .relative()
            .size_full()
            .gap(px(16.))
            .child(self.assignment_panel(cx))
            .child(center)
            .child(editor)
            .when_some(self.library.assigning, |d, k| {
                d.child(self.assignment_picker(k, cx))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{PAD_KEYS, Settings, phrase_order, reorder, slots};

    #[test]
    fn assigning_to_two_slots_pins_a_phrase_once_and_keeps_its_manual_position() {
        let mut s = Settings::default();
        s.phrases.truncate(4);
        s.phrase_pad.clear();
        let id = s.phrases[3].id.clone();
        s.phrase_pad.insert(PAD_KEYS[2].into(), id.clone());
        s.phrase_pad.insert(PAD_KEYS[0].into(), id.clone());
        s.phrase_pad
            .insert(PAD_KEYS[1].into(), s.phrases[2].id.clone());
        assert_eq!(phrase_order(&s, ""), vec![3, 2, 0, 1]);
        assert_eq!(
            slots(&s, &id).collect::<Vec<_>>(),
            [PAD_KEYS[0], PAD_KEYS[2]]
        );
        s.phrase_pad.remove(PAD_KEYS[0]);
        assert_eq!(phrase_order(&s, ""), vec![2, 3, 0, 1]);
        s.phrase_pad.remove(PAD_KEYS[2]);
        assert_eq!(phrase_order(&s, ""), vec![2, 0, 1, 3]);
    }

    #[test]
    fn list_and_assignment_preview_the_first_body_line_instead_of_the_second_title() {
        let mut settings = Settings::default();
        let p = &mut settings.phrases[0];
        p.text = "\n正文一\n正文二".to_owned();
        p.english_title = "标题二".to_owned();
        p.english_text = "备用内容".to_owned();
        assert_eq!(super::preview(p), "正文一");
        p.text = "  ".to_owned();
        assert_eq!(super::preview(p), "备用内容");
    }

    #[test]
    fn search_can_match_both_sets_of_fields() {
        let mut s = Settings::default();
        assert_eq!(phrase_order(&s, "继续执行 Continue"), vec![0]);
        let first = &mut s.phrases[0];
        first.title = "自定义".into();
        first.english_text = "Test the second message".into();
        assert_eq!(phrase_order(&s, "自定义 second"), vec![0]);
        assert!(phrase_order(&s, "自定义 missing").is_empty());
    }

    #[test]
    fn ordered_search_folds_width_common_accents_and_punctuation_without_joining_fields() {
        let mut s = Settings::default();
        s.phrases.truncate(1);
        let p = &mut s.phrases[0];
        p.title = "需求澄清".into();
        p.text = "第一行".into();
        p.english_title = "Ｃａｆé".into();
        p.english_text = "Re\u{301}sume\u{301} of A-B-C".into();
        assert_eq!(phrase_order(&s, "需清 cafe ＲＳＭÉ a.c"), [0]);
        assert!(phrase_order(&s, "清需").is_empty());
        assert!(phrase_order(&s, "清第").is_empty());
        assert_eq!(phrase_order(&s, " ，。 "), [0]);
    }

    #[test]
    fn drag_ignores_pinned_and_filtered_entries_in_both_directions() {
        let mut s = Settings::default();
        s.phrases.truncate(5);
        let ids: Vec<_> = s.phrases.iter().map(|p| p.id.clone()).collect();
        s.phrase_pad.clear();
        s.phrase_pad.insert(PAD_KEYS[1].into(), ids[1].clone());
        for i in [0, 1, 2, 4] {
            s.phrases[i].title = "可见".into();
        }
        s.phrases[3].title = "隐藏".into();
        let before = s.clone();
        assert!(!reorder(&mut s, "可见", &ids[1], &ids[4]));
        assert!(reorder(&mut s, "可见", &ids[0], &ids[4]));
        let now: Vec<_> = s.phrases.iter().map(|p| &p.id).collect();
        assert_eq!(now, [&ids[2], &ids[1], &ids[4], &ids[3], &ids[0]]);
        assert!(reorder(&mut s, "可见", &ids[0], &ids[2]));
        assert_eq!(s, before);
    }
}
