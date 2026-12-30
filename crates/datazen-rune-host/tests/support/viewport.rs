//! Exercise the real settings scroller before pressing an off-screen control.
use datazen_ui::AppState;
use rune::Runtime;

pub fn reveal(rt: &mut Runtime<AppState>, key: &str) {
    rt.settle_all();
    let [x, y, w, h] = rt
        .elements()
        .into_iter()
        .find(|node| !node.exiting && node.key.as_deref() == Some("settings-content-scroll-area"))
        .expect("settings viewport")
        .rect;
    let (_, target) = rt
        .find(key)
        .unwrap_or_else(|| panic!("missing setting {key}"));
    if !(y..y + h).contains(&target) {
        let center = y + h / 2.0;
        rt.wheel(x + w / 2.0, center, center - target);
        rt.settle_all();
        rt.frame(0.0);
    }
    let (_, target) = rt.find(key).expect("preference survives scroll");
    assert!(
        (y..y + h).contains(&target),
        "{key} is outside the viewport"
    );
}
