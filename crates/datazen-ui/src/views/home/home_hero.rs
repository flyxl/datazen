//! The connections landing and the component preview share the same counts,
//! driver icons, badge cap and accessible labels.

use rune::{col, rich, row, text, tok, Color, El, Span, TextStyle};

use crate::components::db_type_badge::driver_badge;
use crate::i18n::t;
use crate::views::{engine_label, react_key};

/// Host-owned projection of React's `HomeHeroProps`. The host fills the counts
/// from live store data each frame; no fake async or timers live here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HomeHeroVm {
    /// React `connectionCount`.
    pub connection_count: usize,
    /// React `groupCount`.
    pub group_count: usize,
    /// Distinct database types across saved connections (React `dbTypes`).
    pub db_types: Vec<String>,
}

impl HomeHeroVm {
    /// React `dbTypes.length` in the subtitle count.
    pub fn type_count(&self) -> usize {
        self.db_types.len()
    }

    /// React `dbTypes.slice(0, 4)` for the badge cluster.
    pub fn badge_types(&self) -> &[String] {
        let end = self.db_types.len().min(4);
        &self.db_types[..end]
    }
}

/// The "N connections · M groups · K database types" line with the leading
/// numbers bold, mirroring React's three `<b>` segments. Returns the content
/// and byte spans for [`rich`]; the separators are plain text (React's `·`).
pub fn counts_line(vm: &HomeHeroVm, strong: Color) -> (String, Vec<Span>) {
    let segments = [
        (
            vm.connection_count,
            t("connWin.home.hero.subtitleConnections"),
        ),
        (vm.group_count, t("connWin.home.hero.subtitleGroups")),
        (vm.type_count(), t("connWin.home.hero.subtitleTypes")),
    ];
    let mut line = String::new();
    let mut spans = Vec::with_capacity(segments.len());
    for (count, word) in segments {
        if !line.is_empty() {
            line.push_str(" · ");
        }
        let start = line.len();
        line.push_str(&count.to_string());
        spans.push(Span::new(start, line.len()).bold().color(strong));
        line.push(' ');
        line.push_str(word);
    }
    (line, spans)
}

/// Up to four overlapping engine badges (React's cluster).
pub fn badge_cluster(vm: &HomeHeroVm, theme: tok::Theme, dark: bool) -> El {
    let mut cluster = row()
        .key("connections-badge-cluster")
        .items_center()
        .pb(4.0);
    for (index, engine) in vm.badge_types().iter().enumerate() {
        let badge = row()
            .key(format!("home-hero-badge-{engine}"))
            .size(26.0, 26.0)
            .center()
            .radius(13.0)
            .fill(theme.bg)
            .ml(if index == 0 { 0.0 } else { -6.0 })
            .help(engine_label(engine))
            .child(driver_badge(
                engine,
                format!("conn-badge-{engine}"),
                22.0,
                dark,
            ));
        cluster = cluster.child(badge);
    }
    cluster
}

pub fn build_home_hero(vm: &HomeHeroVm, theme: tok::Theme, dark: bool) -> El {
    render(vm, theme, dark, false)
}

pub(crate) fn render(vm: &HomeHeroVm, theme: tok::Theme, dark: bool, parity_layout: bool) -> El {
    let (line, spans) = counts_line(vm, theme.text);
    let mut hero = row()
        .key("connections-home-hero")
        .w_full()
        .items_end()
        .gap(16.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(
                    text(t("connWin.home.selectConnectionTitle"))
                        .key("connections-home-title")
                        .font(if parity_layout {
                            TextStyle::new(20.0, 700.0).lh(28.0)
                        } else {
                            TextStyle::new(20.0, 700.0)
                        })
                        .color(theme.text),
                )
                .child(
                    rich(line, spans)
                        .key("connections-home-subtitle")
                        .font(if parity_layout {
                            TextStyle::new(13.0, 400.0).lh(20.0)
                        } else {
                            TextStyle::new(13.0, 400.0)
                        })
                        .color(theme.text_secondary),
                )
                .child(react_key("home-hero-subtitle")),
        );
    if vm.type_count() != 0 {
        hero = hero.child(badge_cluster(vm, theme, dark));
    }
    hero
}
