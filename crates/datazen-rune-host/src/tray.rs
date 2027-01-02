
use rune::{AppHandle, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec};

fn disc_icon(size: u32) -> (u32, Vec<u8>) {
    let center = (size as f32 - 1.0) / 2.0;
    let radius = size as f32 * 0.42;
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let inside = dx * dx + dy * dy <= radius * radius;
            rgba.extend_from_slice(if inside {
                &[38, 108, 208, 255]
            } else {
                &[0, 0, 0, 0]
            });
        }
    }
    (size, rgba)
}

fn icon_pixels(size: u32) -> TrayIcon {
    let (size, rgba) = disc_icon(size);
    TrayIcon::rgba(size, size, rgba)
}

fn menu() -> Vec<TrayItem> {
    vec![
        TrayItem::action("show", "Show DataZen"),
        TrayItem::Separator,
        TrayItem::action("quit", "Quit"),
    ]
}

pub fn spec() -> TraySpec {
    TraySpec::new("datazen-native", "DataZen", icon_pixels(32))
        .tooltip("DataZen")
        .menu(menu())
}

pub fn install<S: 'static>(handle: AppHandle<S>) -> bool {
    match Tray::new(spec(), move |event| match event {
        TrayEvent::Activate { .. } => {
            handle.show();
            handle.focus();
        }
        TrayEvent::Menu(id) if id != "quit" => {
            handle.show();
            handle.focus();
        }
        TrayEvent::Menu(_) => handle.quit(),
        _ => {}
    }) {
        Ok(tray) => {
            std::mem::forget(tray);
            true
        }
        Err(error) => {
            eprintln!(
                "the system tray is unavailable ({error}); the window interface continues without it"
            );
            false
        }
    }
}

#[cfg(test)]
mod tests;
