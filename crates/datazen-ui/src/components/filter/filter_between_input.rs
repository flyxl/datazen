

use rune::TextEdit;

use crate::ui::prelude::*;

pub struct FilterBetweenInput<'a, S> {
    key: String,
    lower: &'a TextEdit,
    upper: &'a TextEdit,
    on_lower: fn(&mut S) -> &mut TextEdit,
    on_upper: fn(&mut S) -> &mut TextEdit,
    placeholder: String,
    connector_label: String,
    inverted_label: String,
}

impl<'a, S: 'static> FilterBetweenInput<'a, S> {
    pub fn new(
        key: impl Into<String>,
        lower: &'a TextEdit,
        upper: &'a TextEdit,
        on_lower: fn(&mut S) -> &mut TextEdit,
        on_upper: fn(&mut S) -> &mut TextEdit,
    ) -> FilterBetweenInput<'a, S> {
        FilterBetweenInput {
            key: key.into(),
            lower,
            upper,
            on_lower,
            on_upper,
            placeholder: String::new(),
            connector_label: crate::i18n::t("filter.and").to_owned(),
            inverted_label: crate::i18n::t("filter.betweenInverted").to_owned(),
        }
    }

    crate::ui::setters! {
        pub placeholder: impl Into<String> => Into::into;
        pub connector_label: impl Into<String> => Into::into;
        pub inverted_label: impl Into<String> => Into::into;
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let inverted = is_inverted(&self.lower.text, &self.upper.text);

        let mut line = row().key(self.key.clone()).gap(4.0).center_y().min_w(0.0);

        line = line.child(
            TextField::standard(format!("{}-lower", self.key), self.lower)
                .width(80.0)
                .pad_x(8.0)
                .placeholder(self.placeholder.clone())
                .on_edit(self.on_lower)
                .build(dark),
        );
        line = line.child(
            k.muted_text(self.connector_label.clone(), k.ty.small)
                .key(format!("{}-connector", self.key)),
        );
        line = line.child(
            TextField::standard(format!("{}-upper", self.key), self.upper)
                .width(80.0)
                .pad_x(8.0)
                .placeholder(self.placeholder)
                .on_edit(self.on_upper)
                .build(dark),
        );
        line.push_if(inverted, || {
            k.warning_text(self.inverted_label.clone(), k.ty.small)
                .key(format!("{}-inverted", self.key))
                .help(self.inverted_label)
        });
        line
    }
}

pub fn is_inverted(lower: &str, upper: &str) -> bool {
    let low = lower.trim();
    let high = upper.trim();
    if low.is_empty() || high.is_empty() {
        return false;
    }

    if let (Ok(a), Ok(b)) = (low.parse::<f64>(), high.parse::<f64>()) {
        return a > b;
    }

    match (parse_instant(low), parse_instant(high)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

fn parse_instant(s: &str) -> Option<i64> {
    let (date, time) = match s.split_once(['T', ' ']) {
        Some((d, t)) => (d, Some(t)),
        None => (s, None),
    };
    let mut parts = date.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let (mut hour, mut minute, mut second) = (0, 0, 0);
    if let Some(time) = time {
        let mut hms = time.split(':');
        hour = hms.next()?.parse::<i64>().ok()?;
        minute = hms.next()?.parse::<i64>().ok()?;
        if let Some(sec) = hms.next() {
            second = sec.parse::<i64>().ok()?;
        }
        if hms.next().is_some()
            || !(0..24).contains(&hour)
            || !(0..60).contains(&minute)
            || !(0..60).contains(&second)
        {
            return None;
        }
    }
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second)
}

fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}
