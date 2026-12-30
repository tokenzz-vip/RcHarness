use super::*;

impl Dashboard {
    pub(super) fn global_keys(&self, cx: &Context<Self>) -> Div {
        let s = &self.settings;
        let defaults = if s.remote().is_g10() {
            "电源键、返回 / 主页、菜单 / 背光"
        } else if s.remote().supports("inputSource") {
            "电源键、主页键、输入源键"
        } else {
            "电源键、主页键、TV 键"
        };
        let key_label = |key: &str| mapping::mapping_name(s.remote(), key).to_owned();
        let mut group = column().gap(px(8.));
        let slots = s.global_inputs();
        for (index, &source) in slots.iter().enumerate() {
            let mut choices = Vec::new();
            if index > 0 {
                choices.push(("未设置".into(), String::new()));
            }
            for name in s.remote().physical_inputs() {
                if name != "options"
                    && (Some(name.as_str()) == source || !s.current().globals.contains_key(name))
                {
                    choices.push((key_label(name), name.clone()));
                }
            }
            let symbol = source.map_or_else(|| Symbol::Unknown.icon(cx), mapping::symbol);
            let selected = source.map_or_else(|| "未设置".into(), key_label);
            let old = source.map(str::to_owned);
            let remote = s.selected_remote.clone();
            let choice = select_button(("global-target", index), selected.clone(), cx)
                .w(px(180.))
                .accessibility_label(format!("全局按键 {}，{selected}", index + 1))
                .tooltip("选择全局按键，在「按键」页配置动作")
                .disabled(index > 0 && slots[0].is_none());
            let owner = cx.weak_entity();
            let choice = choice.dropdown_menu(move |mut menu, _, _| {
                menu = menu.scrollable(true).max_h(px(320.)).min_w(px(180.));
                for (label, name) in &choices {
                    let (owner, remote, name, old) =
                        (owner.clone(), remote.clone(), name.clone(), old.clone());
                    menu = menu.item(
                        menu_item(label.clone())
                            .checked(*label == selected)
                            .on_click(move |_, _, cx| {
                                let _ = owner.update(cx, |this, cx| {
                                    let s = &mut this.settings;
                                    if s.selected_remote == remote
                                        && s.global_inputs().get(index) == Some(&old.as_deref())
                                        && s.set_global_input(
                                            index,
                                            (!name.is_empty()).then_some(name.as_str()),
                                        )
                                    {
                                        this.save(cx);
                                    }
                                });
                            }),
                    );
                }
                menu
            });
            let remove = div().w(px(24.)).when(index >= REQUIRED_GLOBAL_SLOTS, |d| {
                d.child(
                    Button::new(("remove-global", index))
                        .ghost()
                        .size(px(24.))
                        .accessibility_label(format!("删除全局按键 {}", index + 1))
                        .tooltip("删除此全局按键")
                        .child(
                            Symbol::Remove
                                .icon(cx)
                                .size(px(15.))
                                .text_color(error_color(cx)),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.settings.remove_global_slot(index) {
                                this.save(cx);
                            }
                        })),
                )
            });
            group = group.child(
                row()
                    .gap(px(8.))
                    .child(
                        row()
                            .w(px(180.))
                            .font_weight(FontWeight::MEDIUM)
                            .when(source.is_none(), |d| {
                                d.text_color(cx.theme().muted_foreground)
                            })
                            .child(symbol.size(px(15.)))
                            .child(source.map_or_else(|| "未设置按键".into(), key_label)),
                    )
                    .child(div().flex_1().min_w(px(18.)))
                    .child(choice)
                    .child(remove),
            );
        }
        group = group.child(
            row().child(
                Button::new("global-add")
                    .ghost()
                    .small()
                    .h(px(16.))
                    .px(px(0.))
                    .accessibility_label("增加全局按键")
                    .disabled(s.current().globals.is_empty())
                    .child(
                        row()
                            .text_size(px(BODY_SIZE))
                            .line_height(px(16.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(cx.theme().ring)
                            .child(
                                Symbol::Plus
                                    .icon(cx)
                                    .text_color(cx.theme().ring)
                                    .size(px(15.)),
                            )
                            .child("增加全局按键"),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.settings.add_global_slot() {
                            this.save(cx);
                        }
                    })),
            ),
        );
        card(Symbol::Global, "全局按键 · 当前遥控器", cx)
            .child(div().text_color(cx.theme().muted_foreground).child(format!(
                "仅对当前遥控器的所有方案和应用生效。前三项固定保留，默认为{defaults}。第一项必选，后两项可留空。可继续增加全局按键，各项按键不能重复。动作在「按键」页配置。语音键固定用于语音触发。")))
            .child(group)
    }
}
