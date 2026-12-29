use super::*;

const SPINNER: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/icons/sidebar-cmd-spinner.svg"
));

fn paint_spinner(bounds: Bounds<Pixels>, color: Hsla, window: &mut Window, cx: &App) {
    if !shapes::paint_icon(
        SPINNER,
        "composer-loading-spinner",
        bounds,
        false,
        color,
        Some(bounds.origin),
        window,
        cx,
    ) {
        window
            .paint_svg(
                bounds,
                "composer-loading-spinner".into(),
                Some(SPINNER),
                gpui::TransformationMatrix::default(),
                color,
                cx,
            )
            .ok();
    }
}

fn loading_send(background: Hsla, foreground: Hsla) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| {},
        move |bounds, (), window, cx| {
            shapes::with_composited_opacity(127, bounds, window, cx, |window| {
                shapes::paint(
                    &deco(9999., background, vec![]),
                    Some(bounds.origin),
                    bounds,
                    window,
                    cx,
                );
                let icon_bounds = Bounds::new(
                    bounds.center() - point(px(8.), px(8.)),
                    size(px(16.), px(16.)),
                );
                paint_spinner(icon_bounds, foreground, window, cx);
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn loading_model(color: Hsla) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| {},
        move |bounds, (), window, cx| {
            shapes::with_composited_opacity(102, bounds, window, cx, |window| {
                paint_spinner(bounds, color, window, cx);
            });
        },
    )
    .size(px(12.))
    .flex_none()
}

const INTERNAL_FLYOUT_WIDTH: f32 = 360.;
const INTERNAL_FLYOUT_GAP: f32 = 9.;
const INTERNAL_FLYOUT_TOP_OFFSET: f32 = -4.;
const INTERNAL_FLYOUT_MARGIN: f32 = 8.;

fn clamp_axis(preferred: Pixels, size: Pixels, limit: Pixels, margin: Pixels) -> Pixels {
    let max = (limit - margin - size).max(margin);
    let mut snapped = preferred.round().max(margin).min(max);
    if limit >= size + margin * 2. && snapped + size > limit - margin {
        let floored = snapped.floor();
        snapped = (if floored < snapped {
            floored
        } else {
            snapped - px(1.)
        })
        .max(margin);
    }
    snapped
}

fn flyout_origin(
    trigger: Bounds<Pixels>,
    flyout_height: Pixels,
    viewport: Size<Pixels>,
) -> Point<Pixels> {
    let width = px(INTERNAL_FLYOUT_WIDTH);
    let gap = px(INTERNAL_FLYOUT_GAP);
    let margin = px(INTERNAL_FLYOUT_MARGIN);
    let right_x = trigger.right() + gap;
    let left_x = trigger.left() - gap - width;
    let x = if right_x + width <= viewport.width - margin {
        right_x
    } else if left_x >= margin {
        left_x
    } else if viewport.width - trigger.right() >= trigger.left() {
        right_x
    } else {
        left_x
    };
    let y = trigger.top() + px(INTERNAL_FLYOUT_TOP_OFFSET);
    point(
        clamp_axis(x, width, viewport.width, margin),
        clamp_axis(y, flyout_height, viewport.height, margin),
    )
}

struct FlyoutPlacement {
    child: AnyElement,
}

impl gpui::Element for FlyoutPlacement {
    type RequestLayoutState = gpui::LayoutId;
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&gpui::GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui::LayoutId, Self::RequestLayoutState) {
        let child_id = self.child.request_layout(window, cx);
        let style = gpui::Style {
            position: gpui::Position::Absolute,
            inset: gpui::Edges::all(gpui::Length::Definite(
                gpui::AbsoluteLength::Pixels(px(0.)).into(),
            )),
            display: gpui::Display::Flex,
            ..Default::default()
        };
        let layout_id = window.request_layout(style, [child_id], cx);
        (layout_id, child_id)
    }

    fn prepaint(
        &mut self,
        _id: Option<&gpui::GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        child_id: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let child_bounds = window.layout_bounds(*child_id);
        let target = flyout_origin(bounds, child_bounds.size.height, window.viewport_size());
        let offset = point(
            target.x - child_bounds.origin.x,
            target.y - child_bounds.origin.y,
        );
        window.with_element_offset(offset, |window| self.child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _id: Option<&gpui::GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _child_id: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

impl IntoElement for FlyoutPlacement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Composer {
    /// The microphone, with the original's tooltip for its dictation state.
    pub(super) fn dictation_button(
        &self,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> crate::tooltip::Tooltip {
        let label = self.dictation_label();
        let button = pill("dictate", t)
            .debug_selector(|| "dictate".into())
            .justify_center()
            .child(if self.dictation.is_some() {
                div()
                    .size(px(8.8))
                    .rounded(px(1.))
                    .bg(t.text)
                    .into_any_element()
            } else {
                icon("mic", 16., t.text)
                    .when(self.docked, |i| i.own_layer(None))
                    .into_any_element()
            })
            .role(gpui::Role::Button)
            .aria_label(label)
            .aria_disabled(label == "Transcribing")
            .track_focus(&self.dictate_focus)
            .focus_visible(crate::focus::trigger_focus)
            .size(px(28.))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    this.dictate(window, cx);
                    cx.stop_propagation();
                }
            }))
            .on_click(cx.listener(|this, _, window, cx| this.dictate(window, cx)));
        crate::tooltip::tooltip(
            button,
            self.dictation_tooltip(),
            None,
            crate::tooltip::Side::Top,
        )
        .focus_handle(&self.dictate_focus)
    }

    /// The ChatGPT Chat composer's model picker (`chatgptConversations.modelPicker.*`), the
    /// `composerPill` ghost trigger (`ps-3 pe-3.5 gap-1.5`, 16/26 text). With the account's
    /// model list it shows the selected label and the `Thinking effort` tooltip, and opens the
    /// version list; without it the original's load-error state: disabled, 40% opacity, the
    /// error as label and tooltip.
    fn chatgpt_model_picker(&self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let (label, color, tooltip): (SharedString, _, _) = match &self.chatgpt_models {
            Some(models) => (
                models.current.trigger_label.clone(),
                t.text,
                "Thinking effort",
            ),
            None => (
                "Could not load ChatGPT models".into(),
                t.text_tertiary,
                "Could not load ChatGPT models",
            ),
        };
        let error = self.chatgpt_models.is_none();
        let open = self.menu == Some(Menu::ChatGptModels);
        let trigger = div()
            .id("chatgpt-model-picker")
            .role(gpui::Role::Button)
            .aria_label("Select ChatGPT model")
            .aria_disabled(error)
            .aria_expanded(open)
            .flex_none()
            .h(px(28.))
            .flex()
            .items_center()
            .rounded_full()
            .pl(px(12.))
            .pr(px(14.))
            .gap(px(6.))
            .when(error, |d| d.opacity(0.4).layer())
            .when(open, |d| d.bg(t.ghost_hover))
            .when(!error, |d| {
                d.track_focus(&self.model_focus)
                    .focus_visible(crate::focus::trigger_focus)
                    .on_key_down(cx.listener(|this, event, window, cx| {
                        this.trigger_key(Menu::ChatGptModels, event, window, cx)
                    }))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_menu(Menu::ChatGptModels, window, cx)
                    }))
            })
            .child(text(label, 16., 26., 400., color))
            .child(icon("chevron-down-small", 16., t.text_tertiary));
        div()
            .id("chatgpt-model-picker-slot")
            .relative()
            .when(!error, |d| {
                d.on_hover(
                    cx.listener(|this, hovered: &bool, _, _| this.menu_trigger_hovered = *hovered),
                )
            })
            .child(if open {
                trigger.into_any_element()
            } else {
                crate::tooltip::tooltip(trigger, tooltip, Some("⌃⇧M"), crate::tooltip::Side::Top)
                    .into_any_element()
            })
            // `S5e`: `align: end`, `alignOffset: (trigger width - 254) / 2` centers the menu.
            .when(open, |d| {
                d.child(self.anchored_menu(
                    self.chatgpt_models_menu(t, cx),
                    menus::MenuAnchor::Center(EFFORT_MENU_SLOT),
                    cx,
                ))
            })
            .into_any_element()
    }

    /// The Chat picker's version list: `S5e`'s model list without the Work-only `Select model`
    /// heading and `Default` row; each `menuitemradio` row checks the selection. With internal
    /// models (`U3`'s `internalOptions`) an `Internal models` sub trigger follows the rows.
    // shortcut: no limits or effort view yet (#1544).
    fn chatgpt_models_menu(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let hover = t.menu_item_hover;
        let Some(models) = &self.chatgpt_models else {
            return div();
        };
        opaque_popover(t, 254., |d| {
            d.children(models.rows.iter().enumerate().map(|(i, row)| {
                let selected = models.current.row == Some(i);
                let limit = self.chatgpt_row_limit(row);
                let item = div()
                    .id(("chatgpt-model", i))
                    .role(gpui::Role::MenuItemRadio)
                    .aria_label(row.label.clone())
                    .aria_toggled(if selected {
                        gpui::Toggled::True
                    } else {
                        gpui::Toggled::False
                    })
                    .aria_disabled(limit.is_some())
                    .px(px(8.))
                    .py(px(5.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .rounded(px(15.))
                    .hover(move |s| s.bg(hover))
                    .track_focus(&self.menu_focus.items[i])
                    .focus(move |s| s.bg(hover))
                    .when(limit.is_some(), |d| d.opacity(0.5))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.activate_menu_item(i, window, cx)
                    }))
                    .child(div().flex_1().min_w_0().child(text(
                        row.label.clone(),
                        13.,
                        18.5714,
                        430.,
                        t.text,
                    )))
                    .when(selected, |d| {
                        d.child(icon("menu-check", 16., t.text).opacity(0.75))
                    });
                limit_tooltip(item, limit)
            }))
            .when(!models.internal.is_empty(), |d| {
                d.child(self.chatgpt_internal_trigger(models, t, cx))
            })
        })
        .debug_selector(|| "chatgpt-models-menu".into())
    }

    /// `mh.FlyoutSubmenuItem` `Internal models` and, while open, its `panelWide` (360 px)
    /// flyout: the search field, then up to 50 models whose title or slug matches (`xt`),
    /// else `No internal models found`.
    fn chatgpt_internal_trigger(
        &self,
        models: &ChatGptModels,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let hover = t.menu_item_hover;
        let i = models.rows.len();
        let trigger = div()
            .id("chatgpt-internal-models")
            .debug_selector(|| "chatgpt-internal-models".into())
            .relative()
            .role(gpui::Role::MenuItem)
            .px(px(8.))
            .py(px(5.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(15.))
            .hover(move |s| s.bg(hover))
            .track_focus(&self.menu_focus.items[i])
            .focus(move |s| s.bg(hover))
            .when(self.chatgpt_internal.is_some(), |d| d.bg(hover))
            .on_click(
                cx.listener(move |this, _, window, cx| this.activate_menu_item(i, window, cx)),
            )
            .child(div().flex_1().min_w_0().child(text(
                "Internal models",
                13.,
                18.5714,
                430.,
                t.text,
            )))
            .child(icon("chevron-right", 16., t.text_tertiary));
        let Some(search) = &self.chatgpt_internal else {
            return trigger;
        };
        let query = search.read(cx).field_text().trim().to_lowercase();
        let matches: Vec<&ChatGptModelOption> = models
            .internal
            .iter()
            .filter(|o| {
                o.title.to_lowercase().contains(&query)
                    || o.pick.slug.to_lowercase().contains(&query)
            })
            .take(50)
            .collect();
        let body =
            if matches.is_empty() {
                div().px(px(8.)).py(px(5.)).child(text(
                    "No internal models found",
                    12.,
                    16.,
                    400.,
                    t.text_tertiary,
                ))
            } else {
                let selected = &models.current.slug;
                div().max_h(px(250.)).flex().flex_col().children(
                    matches.into_iter().enumerate().map(|(n, o)| {
                        let pick = o.pick.clone();
                        // `disabled: Be.get(e.slug) != null`.
                        let limit = self.chatgpt_limit(&o.pick.slug);
                        let item = div()
                            .id(("chatgpt-internal-model", n))
                            .role(gpui::Role::MenuItem)
                            .aria_disabled(limit.is_some())
                            .px(px(8.))
                            .py(px(5.))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .rounded(px(15.))
                            .hover(move |s| s.bg(hover))
                            .when(limit.is_some(), |d| d.opacity(0.5))
                            .when(limit.is_none(), |d| {
                                d.on_click(cx.listener(move |this, _, window, cx| {
                                    this.pick_chatgpt_internal(pick.clone(), window, cx)
                                }))
                            })
                            .child(div().flex_1().min_w_0().child(text(
                                o.title.clone(),
                                13.,
                                18.5714,
                                430.,
                                t.text,
                            )))
                            .when(&o.pick.slug == selected, |d| {
                                d.child(icon("menu-check", 16., t.text).opacity(0.75))
                            });
                        limit_tooltip(item, limit)
                    }),
                )
            };
        let flyout = opaque_popover(t, INTERNAL_FLYOUT_WIDTH, |d| {
            d.child(search.clone()).child(body)
        });
        let flyout = div()
            .id("chatgpt-internal-flyout")
            .debug_selector(|| "chatgpt-internal-flyout".into())
            .absolute()
            .left_0()
            .top_0()
            .flex_none()
            .hover_listener_mode(gpui::HoverListenerMode::InputModalityIndependent)
            .on_hover(
                cx.listener(|this, hovered: &bool, _, _| this.menu_trigger_hovered = *hovered),
            )
            .child(flyout);
        trigger.child(
            div().absolute().inset_0().child(
                deferred(FlyoutPlacement {
                    child: flyout.into_any_element(),
                })
                .with_priority(2),
            ),
        )
    }

    pub(super) fn footer(&self, window: &mut Window, t: &Theme, cx: &mut Context<Self>) -> Div {
        let open = matches!(self.menu, Some(Menu::Effort | Menu::Models));
        let hotkey_home = self.hotkey_controls.is_some();
        let model = self.current_model();
        let loading = model.is_none();
        let model_label = model.map_or("Loading model…".into(), |m| m.label.clone());
        // The original keeps the open trigger at least as wide as it was at open and as its
        // `Select effort` placeholder (`minimumContentWidth`), so picking an effort or a model
        // does not move the trigger or the menu centered on it. Widths are in LayoutUnits: the
        // model's text ceiled, as layout measures text, and the effort's box truncated.
        let closed_width = window.use_keyed_state("model-trigger-width", cx, |_, _| px(0.));
        let placeholder = "Select effort";
        let unit = window.scale_factor() * 64.;
        let measure = |s: &str, features: gpui::FontFeatures| {
            let font = gpui::Font {
                features,
                ..gpui::font(crate::SANS)
            };
            let run = TextRun {
                len: s.len(),
                font,
                color: t.text,
                ..Default::default()
            };
            window
                .text_system()
                .layout_line(s, px(13.), &[run], None)
                .width
        };
        let ceil = |width: Pixels| px((f32::from(width) * unit).ceil() / unit);
        let effort = effort_label(self.displayed_effort());
        let effort_width =
            px((f32::from(measure(effort, Default::default())) * unit).floor() / unit);
        if let Some(model) = model.filter(|_| !open) {
            let width = ceil(measure(&model.label, tabular_features())) + px(4.) + effort_width;
            closed_width.update(cx, |w, _| *w = width);
        }
        let min_width = open
            .then(|| (*closed_width.read(cx)).max(ceil(measure(placeholder, Default::default()))));
        let labels = div()
            .relative()
            .flex()
            .items_center()
            .gap(px(4.))
            .when_some(min_width, |d, w| d.min_w(w).justify_center())
            // The simple view shows the placeholder; the advanced view the live selection.
            .map(|d| {
                if self.menu == Some(Menu::Effort) {
                    d.child(text(placeholder, 13., 18., 400., t.text_tertiary))
                } else {
                    d.child(
                        tabular(text(model_label, 13., 18., 400., t.text))
                            .when(self.docked, |d| d.top_layer()),
                    )
                    .when_some(model, |d, _| {
                        d.child(
                            div()
                                .flex_none()
                                .w(effort_width)
                                .flex()
                                .justify_end()
                                .child(label(effort.to_string(), t.text_tertiary).flex_none()),
                        )
                    })
                }
            });
        let trigger = if loading {
            let value = "Loading model…";
            let width = crate::run_width(
                window
                    .text_system()
                    .layout_line(
                        value,
                        px(13.),
                        &[TextRun {
                            len: value.len(),
                            font: gpui::font(crate::SANS),
                            color: t.text_tertiary,
                            ..Default::default()
                        }],
                        None,
                    )
                    .width,
                window,
            );
            pill("model-picker", t)
                .debug_selector(|| "model-picker".into())
                .aria_label(value)
                .aria_disabled(true)
                .px(px(8.))
                .gap(px(4.))
                .child(loading_model(t.text_tertiary))
                .child(label(value, t.text_tertiary.opacity(0.4)).w(width))
        } else {
            pill("model-picker", t)
                .debug_selector(|| "model-picker".into())
                .px(px(8.))
                .gap(px(4.))
                .child(labels)
        };
        let model_button = div()
            .id("model-picker-slot")
            .relative()
            // The tooltip owns the trigger's hover listener; the slot's matches its bounds.
            .when(!loading, |d| {
                d.on_hover(
                    cx.listener(|this, hovered: &bool, _, _| this.menu_trigger_hovered = *hovered),
                )
            })
            // Chromium clips the open pill's fill to its 14 px rounded box: a rect under that
            // anti-aliased clip.
            .when(open, |d| {
                d.child(crate::rounded_clip(
                    px(14.),
                    shapes::Corner::Round,
                    div()
                        .absolute()
                        .inset_0()
                        .child(shapes::decoration(shapes::Decoration {
                            fill: Some(t.ghost_hover),
                            ..Default::default()
                        })),
                ))
            })
            .child({
                let trigger = trigger
                    .track_focus(&self.model_focus)
                    .focus_visible(crate::focus::trigger_focus)
                    .when(!loading, |d| {
                        d.on_key_down(cx.listener(|this, event, window, cx| {
                            this.trigger_key(Menu::Effort, event, window, cx)
                        }))
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .on_click(cx.listener(
                            |this, event: &gpui::ClickEvent, window, cx| {
                                this.toggle_menu(Menu::Effort, window, cx);
                                if !event.is_keyboard() {
                                    this.slider_focus.read(cx).set_ring(false);
                                }
                            },
                        ))
                    });
                // The original passes the menu's open state to its tooltip, which stays closed.
                if loading || open {
                    trigger.into_any_element()
                } else {
                    // `codex.command.composer.openModelPicker` (recorded in f1c step 32).
                    crate::tooltip::tooltip(
                        trigger,
                        "Select effort",
                        Some("⌃⇧M"),
                        crate::tooltip::Side::Top,
                    )
                    .focus_handle(&self.model_focus)
                    .into_any_element()
                }
            })
            .when(open, |d| {
                d.child(self.anchored_menu(
                    self.picker_menu(t, window, cx),
                    menus::MenuAnchor::Right(EFFORT_MENU_SLOT),
                    cx,
                ))
            });
        let has_input = !self.content.is_empty()
            || !self.attachments.is_empty()
            || !self.diff_comments.is_empty();
        let stopping = self.running && !has_input;
        let waiting_for_model = self.requires_model && loading && !self.running;
        let shell_disabled = self.shell_disabled_reason().is_some();
        let armed = stopping && self.stop_armed.is_some();
        // An empty draft turns Send into `Start new voice chat` (hotkey composers keep Send).
        let voice = !has_input && !hotkey_home && !self.running && !waiting_for_model;
        // The docked body is a cc layer: its icons blend onto its transparent tile, not onto
        // the card as the home composer's do (whose fitted pixels those are).
        let docked = self.docked;
        let voice_ring = t.text;
        let footer_icon =
            move |name: &str, color| icon(name, 16., color).when(docked, |i| i.own_layer(None));
        let left = div()
            .flex()
            .items_center()
            .child(
                crate::tooltip::tooltip(
                    pill("add-files", t)
                        .debug_selector(|| "add-files".into())
                        .role(gpui::Role::Button)
                        .aria_label("Add files and more")
                        .aria_expanded(self.slash.open && self.slash.mention)
                        .track_focus(&self.add_focus)
                        .focus_visible(crate::focus::trigger_focus)
                        .w(px(28.))
                        .justify_center()
                        .child(footer_icon("plus", t.text))
                        .capture_any_mouse_down(cx.listener(|this, _, _, _| {
                            this.slash.add_mouse_open = this.slash.open && this.slash.mention;
                        }))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                this.slash.add_mouse_open = false;
                                this.toggle_add(window, cx);
                                cx.stop_propagation();
                            }
                        }))
                        .on_click(cx.listener(|this, _, window, cx| this.toggle_add(window, cx))),
                    "Add files and more",
                    Some("@"),
                    crate::tooltip::Side::Top,
                )
                .focus_handle(&self.add_focus)
                // The 1 px trigger border leaves a 4 px visible gap with this content-edge offset.
                .side_offset(px(5.)),
            )
            .when(!self.chat, |d| {
                d.child(
                    div()
                        .id("permissions-slot")
                        .relative()
                        // The tooltip owns the trigger's hover listener; the slot's matches its bounds.
                        .on_hover(cx.listener(|this, hovered: &bool, _, _| {
                            this.menu_trigger_hovered = *hovered
                        }))
                        .child({
                            let trigger = pill("permissions", t)
                                .debug_selector(|| "permissions".into())
                                .role(gpui::Role::Button)
                                .aria_label("Change permissions")
                                .track_focus(&self.permissions_focus)
                                .focus_visible(crate::focus::trigger_focus)
                                .on_key_down(cx.listener(|this, event, window, cx| {
                                    this.trigger_key(Menu::Permissions, event, window, cx)
                                }))
                                .when(self.menu == Some(Menu::Permissions), |d| {
                                    d.bg(t.ghost_hover)
                                })
                                .px(px(6.))
                                .gap(px(4.))
                                // `iconOnlyWhenCollapsed`: the icon replaces the label.
                                .map(|d| {
                                    if self.footer_width > SM_WIDTH {
                                        d.child(
                                            text(
                                                self.permission.short_label().to_owned(),
                                                13.,
                                                18.,
                                                400.,
                                                t.text_tertiary,
                                            )
                                            .when(self.docked, |d| d.top_layer()),
                                        )
                                    } else {
                                        d.child(footer_icon(
                                            if self.permission == Permission::Ask {
                                                "composer-permission-ask"
                                            } else {
                                                "permissions"
                                            },
                                            t.text_tertiary,
                                        ))
                                    }
                                })
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_menu(Menu::Permissions, window, cx)
                                }));
                            if self.menu == Some(Menu::Permissions) {
                                trigger.into_any_element()
                            } else {
                                crate::tooltip::tooltip(
                                    trigger,
                                    // `composer.permissionsDropdown.managed.tooltip`
                                    if self.permission == Permission::Managed {
                                        "Managed by enterprise policy"
                                    } else {
                                        "Change permissions"
                                    },
                                    None,
                                    crate::tooltip::Side::Top,
                                )
                                .focus_handle(&self.permissions_focus)
                                .into_any_element()
                            }
                        })
                        .when(self.menu == Some(Menu::Permissions), |d| {
                            d.child(self.anchored_menu(
                                self.permissions_menu(t, cx),
                                menus::MenuAnchor::Left,
                                cx,
                            ))
                        }),
                )
            })
            .when(self.hooks_to_review > 0, |d| {
                // `ComposerHookReview`: a ghost square with a 6 px yellow dot at its top right.
                let count = self.hooks_to_review;
                d.child(crate::tooltip::tooltip(
                    pill("review-hooks", t)
                        .role(gpui::Role::Button)
                        .aria_label("Review hooks")
                        .tab_index(0)
                        .focus_visible(crate::focus::trigger_focus)
                        .relative()
                        .w(px(28.))
                        .justify_center()
                        .child(footer_icon("composer-hooks", t.text_tertiary))
                        .child(
                            div()
                                .absolute()
                                .top(px(4.))
                                .right(px(4.))
                                .size(px(6.))
                                .rounded_full()
                                .bg(t.accent_yellow),
                        )
                        .on_click(|_, window, cx| {
                            window.dispatch_action(Box::new(ReviewHooks), cx)
                        }),
                    if count == 1 {
                        "Review hooks · 1 needs approval".to_owned()
                    } else {
                        format!("Review hooks · {count} need approval")
                    },
                    None,
                    crate::tooltip::Side::Top,
                ))
            })
            .when(self.plan && !self.chat, |d| {
                // `composer.planModeIndicator`: a divider, then a chip whose click turns plan
                // mode off; hovering swaps its icon for the close icon. Each indicator is its
                // own `flex items-center gap-1` group.
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .child(div().h(px(16.)).w(px(1.)).bg(t.border.opacity(0.7)))
                        .child(crate::tooltip::tooltip(
                            pill("plan-mode", t)
                                .group("plan-mode")
                                .role(gpui::Role::Button)
                                .aria_label("Plan")
                                .tab_index(0)
                                .focus_visible(crate::focus::trigger_focus)
                                .px(px(6.))
                                .gap(px(4.))
                                .child(div().group_hover("plan-mode", |s| s.hidden()).child(
                                    footer_icon("settings-personalization", t.text_tertiary),
                                ))
                                .child(
                                    div()
                                        .hidden()
                                        .group_hover("plan-mode", |s| s.block())
                                        .child(footer_icon("close", t.text_tertiary)),
                                )
                                .when(self.footer_width > SM_WIDTH, |d| {
                                    d.child(
                                        text("Plan", 13., 18., 400., t.text_tertiary)
                                            .when(self.docked, |d| d.top_layer()),
                                    )
                                })
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_plan(cx))),
                            "Create a plan",
                            None,
                            crate::tooltip::Side::Top,
                        )),
                )
            })
            .when(self.slash.goal_mode.is_some(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .child(div().h(px(16.)).w(px(1.)).bg(t.border.opacity(0.7)))
                        .child(crate::tooltip::tooltip(
                            pill("goal-mode", t)
                                .group("goal-mode")
                                .role(gpui::Role::Button)
                                .aria_label("Clear goal")
                                .tab_index(0)
                                .focus_visible(crate::focus::trigger_focus)
                                .px(px(6.))
                                .gap(px(4.))
                                .child(
                                    div()
                                        .group_hover("goal-mode", |s| s.hidden())
                                        .child(footer_icon("mention-goal", t.text_tertiary)),
                                )
                                .child(
                                    div()
                                        .hidden()
                                        .group_hover("goal-mode", |s| s.block())
                                        .child(footer_icon("close", t.text_tertiary)),
                                )
                                .when(self.footer_width > SM_WIDTH, |d| {
                                    d.child(text("Goal", 13., 18., 400., t.text_tertiary))
                                })
                                .on_key_down(cx.listener(
                                    |this, event: &gpui::KeyDownEvent, _, cx| {
                                        if matches!(event.keystroke.key.as_str(), "enter" | "space")
                                        {
                                            this.set_goal_mode(false, cx);
                                            cx.stop_propagation();
                                        }
                                    },
                                ))
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.set_goal_mode(false, cx)),
                                ),
                            "Clear goal",
                            None,
                            crate::tooltip::Side::Top,
                        )),
                )
            });
        let send = div()
            .id("send")
            .debug_selector(|| "send".into())
            .role(gpui::Role::Button)
            .aria_label(if voice {
                "Start new voice chat"
            } else {
                self.send_label()
            })
            .aria_disabled(waiting_for_model || (hotkey_home && !has_input) || shell_disabled)
            .track_focus(&self.send_focus)
            .rounded(Theme::RADIUS_FULL)
            .focus_visible(move |style| {
                style.shadow(vec![gpui::BoxShadow {
                    color: voice_ring,
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(0.),
                    spread_radius: px(2.),
                    inset: false,
                }])
            })
            .ml(px(8.))
            .flex_none()
            .size(px(28.))
            .p(px(2.))
            .when(hotkey_home && !has_input, |button| {
                button.opacity(0.5).layer()
            })
            .when(shell_disabled, |button| button.opacity(0.5).layer())
            .flex()
            .items_center()
            .justify_center()
            .relative()
            .child(if waiting_for_model {
                loading_send(t.composer_primary, t.text_composer_primary).into_any_element()
            } else {
                shapes::decoration(deco(9999., t.composer_primary, vec![])).into_any_element()
            })
            .when(armed, |d| {
                // `keyboardShortcutLabel`: a 12 px `Esc` replaces the square while armed.
                d.child(text("Esc", 12., 16., 400., t.text_composer_primary))
            })
            .when(stopping && !armed, |d| {
                d.child(
                    div()
                        .size(px(8.8))
                        .rounded(px(1.))
                        .bg(t.text_composer_primary),
                )
            })
            .when(!stopping && !waiting_for_model, |d| {
                d.child(
                    icon(
                        if voice { "voice" } else { "composer-arrow-up" },
                        16.,
                        t.text_composer_primary,
                    )
                    .when(docked, |i| i.runtime()),
                )
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                if waiting_for_model {
                    cx.stop_propagation();
                    return;
                }
                if stopping {
                    this.stop_armed = None;
                    this.focus_handle.focus(window, cx);
                    window.dispatch_action(Box::new(Stop), cx);
                } else if voice {
                    window.dispatch_action(Box::new(crate::StartVoiceChat), cx);
                } else {
                    this.submit(&Submit, window, cx);
                }
            }));
        // The submit labels are accessible names only; the voice start has a tooltip.
        let send = if voice {
            crate::tooltip::tooltip(
                send,
                "Start new voice chat",
                None,
                crate::tooltip::Side::Top,
            )
            .focus_handle(&self.send_focus)
            .into_any_element()
        } else {
            send.into_any_element()
        };
        // The original's right group: the model picker's slot is `flex-1 min-w-0` and takes what
        // the microphone and send (`shrink-0`) leave, so it clips to nothing in a narrow
        // footer; the fixed pair overflows to the left of the footer's end.
        let right = div()
            .flex()
            .flex_1()
            .min_w_0()
            .justify_end()
            .items_center()
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .justify_end()
                    .py(px(2.))
                    .my(px(-2.))
                    .pr(px(2.))
                    .mr(px(-2.))
                    .overflow_hidden()
                    .children(self.context_donut(t))
                    .map(|d| {
                        if self.chat {
                            d.child(self.chatgpt_model_picker(t, cx))
                        } else if self.requires_model {
                            d.child(model_button)
                        } else {
                            d
                        }
                    }),
            )
            .children(self.hotkey_controls.clone())
            .child(self.dictation_button(t, cx))
            .child(send);
        // Grid columns: controls, an empty column, then the right group, 5 px apart. The
        // ChatGPT pill puts the editor in the middle column, 5 px from each side.
        if self.chat {
            return div()
                .flex()
                .items_center()
                .gap(px(5.))
                .p(px(8.))
                .child(left)
                .child(
                    self.card_editor(false, window, cx)
                        .flex_1()
                        .min_w_0()
                        .px_0()
                        .pb_0()
                        .min_h(px(20.)),
                )
                .child(right.flex_none());
        }
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(if self.hotkey_controls.is_some() {
                0.
            } else {
                8.
            }))
            .pb(px(if self.hotkey_controls.is_some() {
                0.
            } else {
                8.
            }))
            .child(left.min_w_0().flex_shrink(1.))
            .child(right)
    }
}

/// A limited model row (`disabled`) and its `V3` limit tooltip, else the row as it is.
fn limit_tooltip(item: Stateful<Div>, limit: Option<&ChatGptLimit>) -> AnyElement {
    match limit {
        Some(limit) => crate::tooltip::tooltip(
            item,
            chatgpt_limit_text(&limit.resets_after, chrono::Local::now()),
            None,
            crate::tooltip::Side::Right,
        )
        .into_any_element(),
        None => item.into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{AppContext as _, HeadlessAppContext, MouseButton, MouseDownEvent, MouseUpEvent};
    use std::sync::Arc;

    fn sample_models() -> ChatGptModels {
        let pick_6 = ChatGptPick {
            slug: "gpt-6".into(),
            effort: None,
            row: Some(0),
            trigger_label: "6".into(),
            change_from: "Change from 6".into(),
        };
        let pick_5 = ChatGptPick {
            slug: "gpt-6-thinking".into(),
            effort: None,
            row: Some(1),
            trigger_label: "5".into(),
            change_from: "Change from 5".into(),
        };
        let internal_1 = ChatGptPick {
            slug: "o3-internal".into(),
            effort: None,
            row: None,
            trigger_label: "Alpha Reasoning".into(),
            change_from: "Change from Alpha Reasoning".into(),
        };
        let internal_2 = ChatGptPick {
            slug: "alpha-limited".into(),
            effort: None,
            row: None,
            trigger_label: "Alpha Limited".into(),
            change_from: "Change from Alpha Limited".into(),
        };
        ChatGptModels {
            rows: vec![
                ChatGptModelRow {
                    label: "6".into(),
                    pick: pick_6.clone(),
                    slugs: vec!["gpt-6".into()],
                },
                ChatGptModelRow {
                    label: "5".into(),
                    pick: pick_5,
                    slugs: vec!["gpt-6-thinking".into()],
                },
            ],
            options: vec![],
            internal: vec![
                ChatGptModelOption {
                    title: "Alpha Reasoning".into(),
                    description: "Internal test model".into(),
                    pick: internal_1,
                },
                ChatGptModelOption {
                    title: "Alpha Limited".into(),
                    description: "Rate-limited internal model".into(),
                    pick: internal_2,
                },
            ],
            current: pick_6,
        }
    }

    struct PickerScene {
        composer: Entity<Composer>,
        left_aligned: bool,
        backdrop: Option<Hsla>,
    }

    impl Render for PickerScene {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let t = cx.theme().clone();
            let card = div().w(px(640.)).child(self.composer.clone());
            let body = div()
                .relative()
                .flex_1()
                .h_full()
                .bg(t.surface)
                .flex()
                .flex_col()
                .justify_center()
                .when(self.left_aligned, |d| d.items_start().pl(px(16.)))
                .when(!self.left_aligned, |d| d.items_center())
                .when_some(self.backdrop, |d, color| {
                    d.child(div().absolute().inset_0().bg(color))
                })
                .child(div().mb(px(14.)).child(text(
                    "What’s on your mind today?",
                    32.,
                    40.,
                    400.,
                    t.text,
                )))
                .child(card);
            div()
                .on_key_down(crate::focus::tab)
                .size_full()
                .flex()
                .bg(t.surface)
                .when(!self.left_aligned, |d| {
                    d.child(
                        div()
                            .w(px(340.))
                            .h_full()
                            .border_r_1()
                            .border_color(t.border)
                            .bg(t.sidebar_background),
                    )
                })
                .child(body)
        }
    }

    fn open_picker_window(
        theme: Theme,
        viewport: Size<Pixels>,
        left_aligned: bool,
        backdrop: Option<Hsla>,
    ) -> (HeadlessAppContext, gpui::AnyWindowHandle, Entity<Composer>) {
        let mut app = HeadlessAppContext::with_platform(
            textsys::text_system(),
            Arc::new(theme::Assets),
            gpui_platform::current_headless_renderer,
        );
        app.update(|cx| {
            cx.set_global(theme);
            theme::load_fonts(cx);
            bind_keys(cx);
        });
        let mut out_composer = None;
        let window = app
            .open_window(viewport, |window, cx| {
                let composer = cx.new(|cx| {
                    let mut c = Composer::home(window, cx);
                    c.set_chat(true, cx);
                    c.set_chatgpt_models(Some(sample_models()), cx);
                    c.add_chatgpt_limits(
                        vec![
                            ChatGptLimit {
                                slug: "gpt-6-thinking".into(),
                                resets_after: (chrono::Utc::now() + chrono::Duration::hours(2))
                                    .to_rfc3339()
                                    .into(),
                            },
                            ChatGptLimit {
                                slug: "alpha-limited".into(),
                                resets_after: (chrono::Utc::now() + chrono::Duration::hours(2))
                                    .to_rfc3339()
                                    .into(),
                            },
                        ],
                        cx,
                    );
                    c
                });
                out_composer = Some(composer.clone());
                cx.new(|_| PickerScene {
                    composer,
                    left_aligned,
                    backdrop,
                })
            })
            .unwrap();
        app.run_until_parked();
        (app, window.into(), out_composer.unwrap())
    }

    fn render_frame(app: &mut HeadlessAppContext, window: gpui::AnyWindowHandle) {
        app.test_window(window)
            .simulate_frame_request(gpui::RequestFrameOptions {
                require_presentation: true,
                ..Default::default()
            });
        app.run_until_parked();
    }

    fn save_evidence(app: &mut HeadlessAppContext, window: gpui::AnyWindowHandle, name: &str) {
        if let Some(dir) = std::env::var_os("CGX_PICKER_TEST_EVIDENCE") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::create_dir_all(&dir).unwrap();
            app.capture_screenshot(window)
                .unwrap()
                .save(dir.join(format!("{name}.png")))
                .unwrap();
        }
    }

    fn debug_bounds(
        app: &mut HeadlessAppContext,
        window: gpui::AnyWindowHandle,
        selector: &str,
    ) -> Bounds<Pixels> {
        app.debug_bounds(window, selector)
            .unwrap()
            .unwrap_or_else(|| panic!("missing debug bounds for {selector}"))
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn sample_rgb(image: &image::RgbaImage, x: f32, y: f32, label: &str) -> [u8; 3] {
        let px = x.round() as i32;
        let py = y.round() as i32;
        assert!(
            px >= 0 && py >= 0 && (px as u32) < image.width() && (py as u32) < image.height(),
            "{label} sample ({px}, {py}) outside image {}x{}",
            image.width(),
            image.height()
        );
        let pixel = image.get_pixel(px as u32, py as u32);
        [pixel[0], pixel[1], pixel[2]]
    }

    #[test]
    fn chatgpt_picker_is_opaque_and_internal_submenu_stays_in_viewport() {
        let (mut dark_app, dark_window, dark_composer) =
            open_picker_window(Theme::dark(), size(px(1280.), px(832.)), false, None);
        dark_app
            .update_window(dark_window, |_, window, cx| {
                dark_composer.update(cx, |c, cx| {
                    c.toggle_menu(Menu::ChatGptModels, window, cx);
                    c.open_chatgpt_internal(window, cx);
                });
            })
            .unwrap();
        render_frame(&mut dark_app, dark_window);
        save_evidence(&mut dark_app, dark_window, "internal-submenu-dark");

        let (mut app, window, composer) =
            open_picker_window(Theme::light(), size(px(1280.), px(832.)), false, None);
        app.update_window(window, |_, window, cx| {
            composer.update(cx, |c, cx| c.toggle_menu(Menu::ChatGptModels, window, cx));
        })
        .unwrap();
        render_frame(&mut app, window);
        save_evidence(&mut app, window, "picker-open-light");

        app.update_window(window, |_, window, cx| {
            composer.update(cx, |c, cx| c.open_chatgpt_internal(window, cx));
        })
        .unwrap();
        render_frame(&mut app, window);
        save_evidence(&mut app, window, "internal-submenu-light");

        let trigger = debug_bounds(&mut app, window, "chatgpt-internal-models");
        let flyout = debug_bounds(&mut app, window, "chatgpt-internal-flyout");
        assert!(
            f32::from(flyout.left()) >= 8.,
            "flyout left {} clipped below 8",
            f32::from(flyout.left())
        );
        assert!(
            f32::from(flyout.right()) <= 1272.,
            "flyout right {} clipped past 1272",
            f32::from(flyout.right())
        );
        assert!(
            f32::from(flyout.right()) <= f32::from(trigger.left()) - 8.,
            "flyout right {} overlaps trigger left {}",
            f32::from(flyout.right()),
            f32::from(trigger.left())
        );
        assert!(f32::from(flyout.top()) >= 8.);
        assert!(f32::from(flyout.bottom()) <= 824.);

        let click_point = point(flyout.left() + px(80.), flyout.top() + px(50.));
        app.update_window(window, |_, window, cx| {
            window.dispatch_event(
                gpui::PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position: click_point,
                    ..Default::default()
                }),
                cx,
            );
            window.dispatch_event(
                gpui::PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Left,
                    position: click_point,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
        app.run_until_parked();
        let selected = app.update(|cx| {
            composer
                .read(cx)
                .chatgpt_models
                .as_ref()
                .unwrap()
                .current
                .slug
                .clone()
        });
        assert_eq!(selected, "o3-internal");
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn chatgpt_picker_and_submenu_backgrounds_are_opaque() {
        for (theme, backdrop, expected) in [
            (Theme::light(), gpui::rgb(0x123456).into(), [255, 255, 255]),
            (Theme::dark(), gpui::rgb(0xeeeeee).into(), [45, 45, 45]),
        ] {
            let (mut app, window, composer) =
                open_picker_window(theme, size(px(1280.), px(832.)), false, Some(backdrop));
            app.update_window(window, |_, window, cx| {
                composer.update(cx, |c, cx| {
                    c.toggle_menu(Menu::ChatGptModels, window, cx);
                    c.open_chatgpt_internal(window, cx);
                });
            })
            .unwrap();
            render_frame(&mut app, window);
            let menu = debug_bounds(&mut app, window, "chatgpt-models-menu");
            let flyout = debug_bounds(&mut app, window, "chatgpt-internal-flyout");
            let image = app.capture_screenshot(window).unwrap();
            let scale = app
                .update_window(window, |_, window, _| window.scale_factor())
                .unwrap();
            let menu_sample = sample_rgb(
                &image,
                f32::from(menu.left() + px(140.)) * scale,
                f32::from(menu.top() + px(18.)) * scale,
                "menu",
            );
            assert_eq!(
                menu_sample, expected,
                "model picker background leaked backdrop"
            );
            let flyout_sample = sample_rgb(
                &image,
                f32::from(flyout.left() + px(260.)) * scale,
                f32::from(flyout.top() + px(50.)) * scale,
                "flyout",
            );
            assert_eq!(
                flyout_sample, expected,
                "internal submenu background leaked backdrop"
            );
        }
    }

    #[test]
    fn internal_submenu_opens_right_when_space_allows_and_clamps_when_narrow() {
        let (mut app, window, composer) =
            open_picker_window(Theme::light(), size(px(1280.), px(832.)), true, None);
        app.update_window(window, |_, window, cx| {
            composer.update(cx, |c, cx| {
                c.toggle_menu(Menu::ChatGptModels, window, cx);
                c.open_chatgpt_internal(window, cx);
            });
        })
        .unwrap();
        render_frame(&mut app, window);
        let trigger = debug_bounds(&mut app, window, "chatgpt-internal-models");
        let flyout = debug_bounds(&mut app, window, "chatgpt-internal-flyout");
        assert!(
            f32::from(flyout.left()) >= f32::from(trigger.right()) + 8.,
            "expected flyout right of trigger: flyout={flyout:?} trigger={trigger:?}"
        );
        assert!(f32::from(flyout.right()) <= 1272.);

        let (mut narrow_app, narrow_window, narrow_composer) =
            open_picker_window(Theme::light(), size(px(500.), px(300.)), false, None);
        narrow_app
            .update_window(narrow_window, |_, window, cx| {
                narrow_composer.update(cx, |c, cx| {
                    c.toggle_menu(Menu::ChatGptModels, window, cx);
                    c.open_chatgpt_internal(window, cx);
                });
            })
            .unwrap();
        render_frame(&mut narrow_app, narrow_window);
        let narrow_flyout = debug_bounds(&mut narrow_app, narrow_window, "chatgpt-internal-flyout");
        assert!(f32::from(narrow_flyout.left()) >= 8.);
        assert!(f32::from(narrow_flyout.right()) <= 492.);
        assert!(f32::from(narrow_flyout.top()) >= 8.);
        assert!(f32::from(narrow_flyout.bottom()) <= 292.);
    }

    #[test]
    fn flyout_origin_stays_in_viewport_and_prefers_right_then_left() {
        let mut seed = 0xC061_2600_5EED_0001_u64;
        let mut next = || {
            seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = seed;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            (z ^ (z >> 31)) as f64 / u64::MAX as f64
        };
        let flipped = flyout_origin(
            Bounds::new(point(px(908.), px(370.)), size(px(246.), px(29.))),
            px(96.),
            size(px(1280.), px(832.)),
        );
        assert_eq!(flipped, point(px(539.), px(366.)));
        let right = flyout_origin(
            Bounds::new(point(px(100.), px(370.)), size(px(246.), px(29.))),
            px(96.),
            size(px(1280.), px(832.)),
        );
        assert_eq!(right, point(px(355.), px(366.)));
        let fractional = flyout_origin(
            Bounds::new(point(px(100.), px(700.)), size(px(246.), px(29.))),
            px(153.199_07),
            size(px(1280.), px(716.077_45)),
        );
        assert!(f32::from(fractional.y) + 153.199_07 <= 716.077_45 - INTERNAL_FLYOUT_MARGIN);
        for _ in 0..10_000 {
            let vw = (next() * 2560.) as f32;
            let vh = (next() * 1600.) as f32;
            let tw = 40. + (next() * 320.) as f32;
            let th = 20. + (next() * 60.) as f32;
            let tx = -100. + (next() * (vw + 200.) as f64) as f32;
            let ty = -100. + (next() * (vh + 200.) as f64) as f32;
            let fh = (next() * 1200.) as f32;
            let trigger = Bounds::new(point(px(tx), px(ty)), size(px(tw), px(th)));
            let origin = flyout_origin(trigger, px(fh), size(px(vw), px(vh)));
            let x = f32::from(origin.x);
            let y = f32::from(origin.y);
            if vw >= INTERNAL_FLYOUT_WIDTH + 2. * INTERNAL_FLYOUT_MARGIN {
                assert!(x >= INTERNAL_FLYOUT_MARGIN, "x={x} vw={vw}");
                assert!(
                    x + INTERNAL_FLYOUT_WIDTH <= vw - INTERNAL_FLYOUT_MARGIN,
                    "x={x} vw={vw}"
                );
                let right_x = tx + tw + INTERNAL_FLYOUT_GAP;
                let left_x = tx - INTERNAL_FLYOUT_GAP - INTERNAL_FLYOUT_WIDTH;
                if right_x >= INTERNAL_FLYOUT_MARGIN
                    && right_x + INTERNAL_FLYOUT_WIDTH <= vw - INTERNAL_FLYOUT_MARGIN
                {
                    assert!((x - right_x).abs() <= 1., "x={x} right_x={right_x} vw={vw}");
                } else if left_x >= INTERNAL_FLYOUT_MARGIN
                    && left_x + INTERNAL_FLYOUT_WIDTH <= vw - INTERNAL_FLYOUT_MARGIN
                {
                    assert!((x - left_x).abs() <= 1., "x={x} left_x={left_x} vw={vw}");
                }
            } else {
                assert_eq!(x, INTERNAL_FLYOUT_MARGIN);
            }
            if vh >= fh + 2. * INTERNAL_FLYOUT_MARGIN {
                assert!(y >= INTERNAL_FLYOUT_MARGIN, "y={y} vh={vh} fh={fh}");
                assert!(
                    y + fh <= vh - INTERNAL_FLYOUT_MARGIN,
                    "y={y} vh={vh} fh={fh}"
                );
            } else {
                assert_eq!(y, INTERNAL_FLYOUT_MARGIN);
            }
        }
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn composer_footer_focus_rings_outline_without_filling_pills() {
        let mut app = HeadlessAppContext::with_platform(
            textsys::text_system(),
            Arc::new(theme::Assets),
            gpui_platform::current_headless_renderer,
        );
        app.update(|cx| {
            cx.set_global(Theme::dark());
            theme::load_fonts(cx);
            bind_keys(cx);
        });
        let mut out_composer = None;
        let window: gpui::AnyWindowHandle = app
            .open_window(size(px(1280.), px(832.)), |window, cx| {
                let composer = cx.new(|cx| {
                    let mut c = Composer::home(window, cx);
                    c.models.push(ModelOption {
                        id: "gpt-6-astra".into(),
                        label: "GPT-6 Astra".into(),
                        efforts: vec!["light".into()],
                        images: true,
                    });
                    c.effort = Some("light".into());
                    c
                });
                out_composer = Some(composer.clone());
                cx.new(|_| PickerScene {
                    composer,
                    left_aligned: false,
                    backdrop: None,
                })
            })
            .unwrap()
            .into();
        let composer = out_composer.unwrap();
        render_frame(&mut app, window);
        let scale = app
            .update_window(window, |_, window, _| window.scale_factor())
            .unwrap();
        let is_ring_blue = |rgb: [u8; 3], tol: u8| {
            [0x3a_u8, 0x83, 0xf7]
                .iter()
                .zip(rgb)
                .all(|(want, got)| want.abs_diff(got) <= tol)
        };
        app.update_window(window, |_, window, cx| {
            composer.read(cx).focus_handle(cx).focus(window, cx);
        })
        .unwrap();
        let evidence_dir =
            std::env::var_os("CGX_FOOTER_FOCUS_EVIDENCE").map(std::path::PathBuf::from);
        if let Some(dir) = &evidence_dir {
            std::fs::create_dir_all(dir).unwrap();
        }
        let pills = ["add-files", "permissions", "model-picker", "dictate"];
        let mut failures = Vec::new();
        for name in pills {
            app.update_window(window, |_, window, cx| {
                window.dispatch_keystroke(gpui::Keystroke::parse("tab").unwrap(), cx);
            })
            .unwrap();
            render_frame(&mut app, window);
            let focused = app
                .update_window(window, |_, window, cx| {
                    let c = composer.read(cx);
                    match name {
                        "add-files" => c.add_focus.is_focused(window),
                        "permissions" => c.permissions_focus.is_focused(window),
                        "model-picker" => c.model_focus.is_focused(window),
                        "dictate" => c.dictate_focus.is_focused(window),
                        _ => false,
                    }
                })
                .unwrap();
            if !focused {
                failures.push(format!("{name}: tab did not focus pill"));
                continue;
            }
            let bounds = debug_bounds(&mut app, window, name);
            let image = app.capture_screenshot(window).unwrap();
            if let Some(dir) = &evidence_dir {
                image
                    .save(dir.join(format!("footer-focus-{name}.png")))
                    .unwrap();
                let add_b = debug_bounds(&mut app, window, "add-files");
                let dict_b = debug_bounds(&mut app, window, "dictate");
                let x0 = ((f32::from(add_b.left()) - 24.).max(0.) * scale).floor() as u32;
                let y0 = ((f32::from(add_b.top()) - 72.).max(0.) * scale).floor() as u32;
                let x1 = ((f32::from(dict_b.right()) + 60.) * scale)
                    .ceil()
                    .min(image.width() as f32) as u32;
                let y1 = ((f32::from(add_b.bottom()) + 24.) * scale)
                    .ceil()
                    .min(image.height() as f32) as u32;
                image::imageops::crop_imm(&image, x0, y0, x1 - x0, y1 - y0)
                    .to_image()
                    .save(dir.join(format!("footer-focus-{name}-crop.png")))
                    .unwrap();
            }
            let left = f32::from(bounds.left());
            let right = f32::from(bounds.right());
            let top = f32::from(bounds.top());
            let bottom = f32::from(bounds.bottom());
            let mid_x = ((left + right) / 2.) * scale;
            let mid_y = ((top + bottom) / 2.) * scale;
            let top_y = (top * scale).round() - scale;
            let bottom_y = (bottom * scale).round() + scale - 1.;
            let left_x = (left * scale).round() - scale;
            let right_x = (right * scale).round() + scale - 1.;
            for (side, sx, sy) in [
                ("top", mid_x, top_y),
                ("bottom", mid_x, bottom_y),
                ("left", left_x, mid_y),
                ("right", right_x, mid_y),
            ] {
                let rgb = sample_rgb(&image, sx, sy, name);
                if !is_ring_blue(rgb, 8) {
                    failures.push(format!("{name} {side} outer ring pixel {rgb:?} != #3a83f7"));
                }
            }
            let radius = ((bottom - top) / 2.).min((right - left) / 2.);
            let cap_left = left + radius;
            let cap_right = right - radius;
            let center_y = (top + bottom) / 2.;
            let ix0 = ((left + 1.) * scale).ceil() as u32;
            let iy0 = ((top + 1.) * scale).ceil() as u32;
            let ix1 = ((right - 1.) * scale).floor() as u32;
            let iy1 = ((bottom - 1.) * scale).floor() as u32;
            let mut inside_blue = 0usize;
            for py in iy0..iy1 {
                for px in ix0..ix1 {
                    let cx = (px as f32 + 0.5) / scale;
                    let cy = (py as f32 + 0.5) / scale;
                    let dx = cx - cx.clamp(cap_left, cap_right);
                    let dy = cy - center_y;
                    if (dx * dx + dy * dy).sqrt() > radius - 1. {
                        continue;
                    }
                    let p = image.get_pixel(px, py);
                    if is_ring_blue([p[0], p[1], p[2]], 16) {
                        inside_blue += 1;
                    }
                }
            }
            if inside_blue != 0 {
                failures.push(format!("{name} interior has {inside_blue} #3a83f7 pixels"));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("; "));
    }
}
