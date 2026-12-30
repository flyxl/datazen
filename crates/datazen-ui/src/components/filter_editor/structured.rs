use super::*;
use crate::ui::kit::KitBorder;
use crate::ui::typography::KitText;

impl<'a, S: 'static> FilterEditor<'a, S> {
    /// The structured pane: the logic row (the and/or toggles, the
    /// connector reset, add, export/preview, collapse, apply) and the
    /// chip list with its banners.
    pub(super) fn structured_pane(&self, dark: bool) -> El {
        crate::ui::layout::stack("filter-structured-pane", 6.0)
            .items_stretch()
            .child(self.logic_row(dark))
            .child(self.chip_list(dark))
    }

    /// The logic row: `mb-1.5 flex flex-nowrap items-center gap-1.5` with
    /// the and/or toggles, the connector reset, add, and the right side
    /// (export / preview / collapse / apply).
    fn logic_row(&self, dark: bool) -> El {
        let k = kit(dark);
        let per_condition_logic = self.per_condition_logic();
        let mut row_el = crate::ui::layout::aligned_row("filter-logic-row", 6.0);

        // The and/or toggle pair in a bordered pill.
        let mut toggles = row().key("filter-logic").outlined(k, k.radius.sm).shrink();
        for (connector, key) in [
            (FilterConnector::And, "filter-logic-and"),
            (FilterConnector::Or, "filter-logic-or"),
        ] {
            let selected = self.draft_logic == connector;
            let mut toggle =
                row()
                    .key(key)
                    .role("button")
                    .label(connector.label())
                    .px(6.0)
                    .py(2.0)
                    .child(text(connector.label()).key("label").font(k.ty.small).color(
                        if selected {
                            k.c.text_accent
                        } else {
                            k.c.text_faint
                        },
                    ));
            if selected {
                toggle = toggle.fill(k.alpha(k.c.bg_accent, 0.15));
            }
            // The request-wide logic is meaningless while some condition
            // carries its own; React disables and titles it.
            if self.loading || per_condition_logic {
                toggle = toggle.disabled(true);
                if per_condition_logic {
                    toggle = toggle.help(t("filter.globalLogicDisabledHint"));
                }
            } else if let Some(on_logic_change) = &self.callbacks.on_logic_change {
                let on_logic_change = Rc::clone(on_logic_change);
                toggle = toggle.on_press(move |s: &mut S| on_logic_change(s, connector));
            }
            toggles = toggles.child(toggle);
        }
        row_el = row_el.child(toggles);

        // The connector reset, only while some condition carries its own.
        if per_condition_logic {
            let label = t("filter.connectorReset").replacen(
                "{logic}",
                &self.draft_logic.label().to_uppercase(),
                1,
            );
            row_el = row_el.child(small_text_button(
                k,
                "filter-connector-reset",
                &label,
                self.loading,
                self.reset_connectors_callback(),
            ));
        }

        row_el = row_el.child(self.add_button(k, "filter-add"));

        // The right-aligned group (React's `ml-auto`): a grow filler
        // pushes it to the row's right edge.
        row_el = row_el.child(row().key("filter-actions-spacer").grow(1.0).min_w(0.0));
        let mut right = row().key("filter-actions").gap(6.0).shrink();
        if let Some(on_export) = &self.callbacks.on_export_filtered {
            right = right.child(small_ghost_button(
                k,
                "filter-export-filtered",
                Some(&ICON_DOWNLOAD),
                t("filter.exportFiltered"),
                self.loading,
                Some(Rc::clone(on_export)),
            ));
        }
        if let Some(on_preview) = &self.callbacks.on_preview_sql {
            right = right.child(preview_sql_button(
                dark,
                self.loading,
                Rc::clone(on_preview),
            ));
        }
        right = right.child(small_ghost_button(
            k,
            "filter-collapse",
            None,
            t("filter.collapse"),
            self.loading,
            self.callbacks
                .on_open_change
                .as_ref()
                .map(|on_open_change| {
                    let on_open_change = Rc::clone(on_open_change);
                    Rc::new(move |s: &mut S| on_open_change(s, false)) as Rc<dyn Fn(&mut S)>
                }),
        ));
        // Apply is blocked by an incomplete condition; its title says
        // which column.
        let incomplete = self.incomplete();
        let apply_disabled = !self.dirty() || self.loading || incomplete.is_some();
        let on_apply = self.callbacks.on_apply.clone();
        let apply_host = self.host.clone();
        let apply = on_apply.map(|on_apply| {
            Rc::new(move |s: &mut S| {
                if let Some(host) = &apply_host {
                    host(s).editing_index = None;
                }
                on_apply(s);
            }) as Rc<dyn Fn(&mut S)>
        });
        right = right
            .child(small_ghost_button(
                k,
                "filter-apply",
                None,
                t("filter.apply"),
                apply_disabled,
                apply,
            ))
            .help(match incomplete {
                Some(filter) => t("filter.errorIncomplete").replacen("{column}", &filter.column, 1),
                None => String::new(),
            });
        row_el.child(right)
    }

    /// React's `resetConnectors`: drop every own connector — one
    /// `onChange` per rewritten condition.
    fn reset_connectors_callback(&self) -> Option<Rc<dyn Fn(&mut S)>> {
        let on_change = self.callbacks.on_change.clone()?;
        let conditions: Vec<(usize, FilterCondition)> = self
            .draft_filters
            .iter()
            .enumerate()
            .filter(|(_, filter)| filter.connector.is_some())
            .map(|(index, filter)| {
                (
                    index,
                    FilterCondition {
                        connector: None,
                        ..filter.clone()
                    },
                )
            })
            .collect();
        Some(Rc::new(move |s: &mut S| {
            for (index, next) in &conditions {
                on_change(s, *index, next.clone());
            }
        }))
    }

    /// The chip list: `flex flex-wrap content-start gap-1.5` capped at
    /// two rows (76pt) with the error banners, the no-active empty
    /// state, and one row per condition — the connector toggle, the
    /// condition (chip; the expanded editor is T056's), and the
    /// incomplete marker.
    fn chip_list(&self, dark: bool) -> El {
        let k = kit(dark);
        let mut list = crate::ui::layout::full_row("filter-list")
            .flex_wrap()
            .items_start()
            .gap(6.0)
            .max_h(76.0);
        if let Some(banner) = error_banner("filter-error", self.apply_error, &k) {
            list = list.child(banner);
        }
        if let Some(incomplete) = self.incomplete() {
            let message = t("filter.errorIncomplete").replacen("{column}", &incomplete.column, 1);
            if let Some(banner) = error_banner("filter-incomplete-error", Some(&message), &k) {
                list = list.child(banner);
            }
        }
        if self.draft_filters.is_empty() {
            list = list.child(
                k.muted_text(t("filter.noActive"), k.ty.text_xsmall)
                    .key("filter-no-active")
                    .px(4.0)
                    .py(4.0),
            );
        } else {
            for (index, filter) in self.draft_filters.iter().enumerate() {
                let complete = is_complete_filter(filter);
                let connector = if index > 0 {
                    Some(filter.connector.unwrap_or(self.draft_logic))
                } else {
                    None
                };
                let mut condition_row =
                    crate::ui::layout::control_group(format!("filter-row-{index}"), 4.0).shrink();
                if let Some(connector) = connector {
                    let mut toggle = FilterConnectorToggle::new(
                        format!("filter-connector-{index}"),
                        index,
                        connector,
                    )
                    .explicit(filter.connector.is_some())
                    .differs_from_global(
                        filter.connector.is_some() && connector != self.draft_logic,
                    )
                    .disabled(self.loading);
                    if let Some(on_connector) =
                        set_connector_callback(self.callbacks.on_change.clone(), index, filter)
                    {
                        let on_and = Rc::clone(&on_connector);
                        let on_or = on_connector;
                        toggle = toggle
                            .on_and(move |s: &mut S| on_and(s, FilterConnector::And))
                            .on_or(move |s: &mut S| on_or(s, FilterConnector::Or));
                    }
                    condition_row = condition_row.child(toggle.build(dark));
                }
                let mut chip =
                    FilterConditionChip::new(format!("filter-chip-{index}"), filter.clone())
                        .disabled(self.loading);
                if let Some(host) = self.host.clone() {
                    chip = chip.on_edit(move |s: &mut S| host(s).editing_index = Some(index));
                }
                if let Some(remove) = self.callbacks.on_remove.clone() {
                    chip = chip.on_remove(move |s: &mut S| remove(s, index));
                }
                condition_row = condition_row.child(chip.build(dark));
                if !complete {
                    condition_row = condition_row.child(
                        text(t("filter.incomplete"))
                            .key("filter-incomplete")
                            .ml(4.0)
                            .px(4.0)
                            .radius(k.radius.xs)
                            .font(k.ty.small)
                            .color(k.c.warning.fg)
                            .fill(k.alpha(k.c.warning.fg, 0.15)),
                    );
                }
                list = list.child(condition_row);
            }
        }
        list
    }
}

// ---- the small shared builders -----------------------------------------------

/// React's `setConnector(index, next)`: one condition rewritten with
/// the connector. The condition itself is captured at build time — the
/// rewrite only sets the connector, keeping the rest of the shape.
fn set_connector_callback<S: 'static>(
    on_change: Option<Rc<dyn Fn(&mut S, usize, FilterCondition)>>,
    index: usize,
    condition: &FilterCondition,
) -> Option<Rc<dyn Fn(&mut S, FilterConnector)>> {
    let on_change = on_change?;
    let base = condition.clone();
    Some(Rc::new(move |s: &mut S, connector: FilterConnector| {
        let mut next = base.clone();
        next.connector = Some(connector);
        on_change(s, index, next);
    }))
}
