use super::*;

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
    let terms: Vec<_> = query.split_whitespace().collect();
    let mut order: Vec<_> = settings
        .phrases
        .iter()
        .enumerate()
        .filter(|(_, phrase)| {
            if terms.is_empty() {
                return true;
            }
            let fields = [
                &phrase.title,
                &phrase.text,
                &phrase.english_title,
                &phrase.english_text,
            ]
            .map(|field| field.to_lowercase());
            terms
                .iter()
                .all(|term| fields.iter().any(|text| text.contains(term)))
        })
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

impl Dashboard {
    pub(super) fn phrase_pad(&self, cx: &Context<Self>) -> Div {
        let active = self.library.assigning;
        let keys = PAD_KEYS.into_iter().enumerate().map(|(i, key)| {
            let assigned = self
                .settings
                .phrase_pad
                .get(key)
                .and_then(|id| self.settings.phrases.iter().find(|p| &p.id == id));
            let name = assigned.map_or("未分配", |p| p.title.as_str());
            let short = if name.chars().count() > 6 {
                format!("{}…", name.chars().take(5).collect::<String>())
            } else {
                name.to_owned()
            };
            let selected = active == Some(key);
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.))
                .gap_1()
                .child(caption(key_name(key).to_owned(), cx))
                .child(
                    Button::new(("phrase-pad", i))
                        .small()
                        .w_full()
                        .label(short)
                        .tooltip(name.to_owned())
                        .when(selected, |button| button.primary())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.library.deleting = None;
                            this.library.assigning = (!selected).then_some(key);
                            cx.notify();
                        })),
                )
        });
        let group = column()
            .p_3()
            .bg(cx.theme().muted)
            .rounded_lg()
            .child(
                row()
                    .justify_between()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("五向分配"))
                    .child(caption(
                        "常用语浮层中，单击输入内容 1，双击输入内容 2。",
                        cx,
                    )),
            )
            .child(row().children(keys));
        if let Some(key) = active {
            group.child(
                row()
                    .child(
                        div()
                            .flex_1()
                            .child(format!("从下方选择要分配给「{}」的常用语", key_name(key))),
                    )
                    .child(Button::new("cancel-assign").small().label("取消").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.library.assigning = None;
                            cx.notify();
                        }),
                    ))
                    .child(
                        Button::new("unassign")
                            .small()
                            .label("不分配")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.library.assigning = None;
                                this.settings.phrase_pad.remove(key);
                                this.save(cx);
                            })),
                    ),
            )
        } else {
            group
        }
    }

    pub(super) fn phrase_rows(&self, query: &str, cx: &Context<Self>) -> Vec<Div> {
        let order = phrase_order(&self.settings, query);
        let unpinned = order
            .iter()
            .position(|&index| {
                slots(&self.settings, &self.settings.phrases[index].id)
                    .next()
                    .is_none()
            })
            .unwrap_or(order.len());
        order
            .iter()
            .enumerate()
            .map(|(pos, &i)| {
                let phrase = &self.settings.phrases[i];
                let assigned = slots(&self.settings, &phrase.id)
                    .map(key_name)
                    .collect::<Vec<_>>()
                    .join("、");
                let preview = phrase
                    .text
                    .lines()
                    .next()
                    .unwrap_or("")
                    .chars()
                    .take(90)
                    .collect::<String>();
                let mut entry = row().child(details(phrase.title.clone(), preview, cx));
                if pos < unpinned {
                    let labels = if self.library.deleting == Some(i) {
                        format!("将解除{assigned}分配")
                    } else {
                        assigned
                    };
                    entry = entry.child(caption(labels, cx));
                }
                if let Some(key) = self.library.assigning {
                    return entry.child(Button::new(("assign", i)).small().label("分配").on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.settings
                                .phrase_pad
                                .insert(key.to_owned(), this.settings.phrases[i].id.clone());
                            this.library.assigning = None;
                            this.save(cx);
                        }),
                    ));
                }
                if pos >= unpinned {
                    entry = entry
                        .child(move_button(
                            i,
                            if pos > unpinned {
                                Some(order[pos - 1])
                            } else {
                                None
                            },
                            true,
                            cx,
                        ))
                        .child(move_button(i, order.get(pos + 1).copied(), false, cx));
                }
                self.library_row(i, entry.child(edit_button(i, "编辑", cx)), true, cx)
            })
            .collect()
    }
}

fn move_button(i: usize, target: Option<usize>, up: bool, cx: &Context<Dashboard>) -> Button {
    Button::new((if up { "up" } else { "down" }, i))
        .small()
        .ghost()
        .label(if up { "上移" } else { "下移" })
        .disabled(target.is_none())
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(j) = target {
                this.library.deleting = None;
                this.settings.phrases.swap(i, j);
                this.save(cx);
            }
        }))
}

#[cfg(test)]
mod tests {
    use super::{PAD_KEYS, Settings, phrase_order, slots};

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
    fn search_can_match_both_sets_of_fields() {
        let mut s = Settings::default();
        let first = &mut s.phrases[0];
        first.title = "自定义".into();
        first.english_text = "Test the second message".into();
        assert_eq!(phrase_order(&s, "自定义 second"), vec![0]);
        assert!(phrase_order(&s, "自定义 missing").is_empty());
    }
}
