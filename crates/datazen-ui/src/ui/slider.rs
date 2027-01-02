
use std::rc::Rc;

use rune::{el, row, Color, Drag, El, Key, KeyEvent, Phase, Shadow, Tx};

use crate::ui::kit::kit;

fn snap(min: f64, max: f64, step: f64, ratio: f64) -> f64 {
    let range = max - min;
    if range <= 0.0 || step <= 0.0 {
        return min.clamp(min.min(max), max.max(min));
    }
    let ratio = ratio.clamp(0.0, 1.0);
    let stepped = min + ((ratio * range) / step).round() * step;
    stepped.clamp(min.min(max), max.max(min))
}

fn ratio_for(value: f64, min: f64, max: f64) -> f64 {
    let range = max - min;
    if range <= 0.0 {
        return 0.0;
    }
    ((value - min) / range).clamp(0.0, 1.0)
}

type OnChange<S> = Rc<dyn Fn(&mut S, f64)>;
type OnGesture<S> = Rc<dyn Fn(&mut S, SliderGesture)>;

pub(crate) enum SliderGesture {
    Preview(f64),
    Commit(f64),
    Cancel,
}

fn gesture_phase(phase: Phase, cancelled: bool, value: f64) -> SliderGesture {
    match phase {
        Phase::Down | Phase::Move => SliderGesture::Preview(value),
        Phase::Up if cancelled => SliderGesture::Cancel,
        Phase::Up => SliderGesture::Commit(value),
    }
}

pub struct Slider<S: 'static> {
    key: String,
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    disabled: bool,
    label: Option<String>,
    width: Option<f32>,
    surface_thumb: bool,
    on_change: Option<OnChange<S>>,
    on_gesture: Option<OnGesture<S>>,
}

impl<S: 'static> Slider<S> {
    pub fn new(key: impl Into<String>, value: f64) -> Self {
        Self {
            key: key.into(),
            value,
            min: 0.0,
            max: 100.0,
            step: 1.0,
            disabled: false,
            label: None,
            width: None,
            surface_thumb: false,
            on_change: None,
            on_gesture: None,
        }
    }

    pub fn from_key(key: impl Into<String>) -> Self {
        Self::new(key, 0.0)
    }

    crate::ui::setters! {
        pub value: f64;
        pub min: f64;
        pub max: f64;
        pub disabled: bool;
    }

    pub fn step(mut self, step: f64) -> Self {
        self.step = if step <= 0.0 { 1.0 } else { step };
        self
    }

    crate::ui::setters! {
        pub label: impl Into<String> => Into::into => Some;
        pub width: f32 => Some;
    }

    pub(crate) fn surface_thumb(mut self) -> Self {
        self.surface_thumb = true;
        self
    }

    crate::ui::callbacks! {
        on_change(&mut S, f64);
    }

    pub(crate) fn on_gesture(mut self, on_gesture: impl Fn(&mut S, SliderGesture) + 'static) -> Self {
        self.on_gesture = Some(Rc::new(on_gesture));
        self
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let c = &k.c;

        let min = self.min;
        let max = self.max;
        let step = self.step;
        let value = self.value.clamp(min.min(max), max.max(min));
        let ratio = ratio_for(value, min, max);

        let track_h = 4.0_f32;
        let thumb_size = 16.0_f32;
        let hit_h = 36.0_f32;
        let track_radius = track_h / 2.0;
        let track_y = (hit_h - track_h) / 2.0;
        let thumb_y = (hit_h - thumb_size) / 2.0;

        let track_bg = el()
            .key(format!("{}-track-bg", self.key))
            .absolute(0.0, track_y)
            .w_full()
            .h(track_h)
            .radius(track_radius)
            .fill(c.surface_raised);

        let style_thumb = |thumb: El| {
            let thumb = thumb
                .size(thumb_size, thumb_size)
                .radius(thumb_size / 2.0)
                .fill(if self.surface_thumb {
                    c.surface_base
                } else {
                    c.knob
                })
                .border(1.0, c.border_strong);
            if self.surface_thumb {
                let ink = Color::BLACK.alpha(26.0 / 255.0);
                thumb.shadow(1.0, 3.0, ink).box_shadow(Shadow {
                    y: 1.0,
                    blur: 2.0,
                    spread: -1.0,
                    color: ink,
                    ..Shadow::default()
                })
            } else {
                thumb
            }
        };

        let (fill_el, thumb_el) = if let Some(w) = self.width {
            let fill_w = (ratio as f32 * w).clamp(0.0, w);
            let thumb_left = ratio as f32 * w - thumb_size / 2.0;
            let fill = el().absolute(0.0, 0.0).w(w).h(hit_h).child(
                el().absolute(0.0, track_y)
                    .w(fill_w.max(0.0))
                    .h(track_h)
                    .radius(track_radius)
                    .fill(c.bg_accent),
            );
            let thumb = el().absolute(0.0, 0.0).w(w).h(hit_h).child(
                style_thumb(el().absolute(thumb_left, thumb_y))
                    .child(el().key(format!("{}-thumb", self.key)).w_full().h_full()),
            );
            (fill, thumb)
        } else {
            let fill = el()
                .key(format!("{}-fill", self.key))
                .absolute(0.0, track_y)
                .w_full()
                .h(track_h)
                .child(
                    row()
                        .w_full()
                        .h(track_h)
                        .child(
                            el().grow(ratio.max(0.0) as f32)
                                .min_w(0.0)
                                .h(track_h)
                                .radius(track_radius)
                                .fill(c.bg_accent),
                        )
                        .child(
                            el().grow((1.0 - ratio).max(0.0) as f32)
                                .min_w(0.0)
                                .h(track_h),
                        ),
                );
            let thumb = el().absolute(0.0, thumb_y).w_full().h(thumb_size).child(
                row()
                    .w_full()
                    .h(thumb_size)
                    .child(el().grow(ratio.max(0.0) as f32).min_w(0.0).h(thumb_size))
                    .child(
                        el().w(0.0).h(thumb_size).child(style_thumb(
                            el().key(format!("{}-thumb", self.key))
                                .absolute(-thumb_size / 2.0, 0.0),
                        )),
                    )
                    .child(
                        el().grow((1.0 - ratio).max(0.0) as f32)
                            .min_w(0.0)
                            .h(thumb_size),
                    ),
            );
            (fill, thumb)
        };

        let mut track = el()
            .key(self.key.clone())
            .role("slider")
            .h(hit_h)
            .child(track_bg)
            .child(fill_el)
            .child(thumb_el)
            .range_value(value, min, max)
            .range_step(step);

        if let Some(w) = self.width {
            track = track.w(w);
        } else {
            track = track.w_full();
        }

        if let Some(label) = &self.label {
            track = track.label(label.clone());
        }

        if self.disabled {
            track = track.opacity(0.5);
            return track;
        }

        track = track.focusable(true).focus_ring(2.0, 2.0, c.border_focus);

        if let Some(on_change) = self.on_change {
            let drag_change = on_change.clone();
            let on_gesture = self.on_gesture;
            track = track.on_drag(move |s: &mut S, d: &mut Drag, _tx: &mut Tx| {
                let ratio = if d.w > 0.0 { (d.x / d.w) as f64 } else { 0.0 };
                let value = snap(min, max, step, ratio);
                if let Some(on_gesture) = &on_gesture {
                    on_gesture(s, gesture_phase(d.phase, d.cancelled(), value));
                } else if matches!(d.phase, Phase::Down | Phase::Move) {
                    drag_change(s, value);
                }
            });

            let key_change = on_change;
            let current = value;
            track = track.on_key(move |s: &mut S, ev: &KeyEvent, _tx: &mut Tx| match ev.key {
                Key::Left | Key::Down => {
                    key_change(s, (current - step).clamp(min.min(max), max.max(min)));
                    true
                }
                Key::Right | Key::Up => {
                    key_change(s, (current + step).clamp(min.min(max), max.max(min)));
                    true
                }
                Key::Home => {
                    key_change(s, min.min(max));
                    true
                }
                Key::End => {
                    key_change(s, max.max(min));
                    true
                }
                _ => false,
            });
        }

        track
    }
}

#[cfg(test)]
mod gesture_tests {
    use super::*;

    #[test]
    fn release_mode_distinguishes_actual_drag_up_from_escaped_or_cancelled_up() {
        assert!(matches!(gesture_phase(Phase::Down, false, 12.0), SliderGesture::Preview(12.0)));
        assert!(matches!(gesture_phase(Phase::Move, false, 18.0), SliderGesture::Preview(18.0)));
        assert!(matches!(gesture_phase(Phase::Up, true, 19.0), SliderGesture::Cancel));
        assert!(matches!(gesture_phase(Phase::Up, false, 20.0), SliderGesture::Commit(20.0)));
    }
}
