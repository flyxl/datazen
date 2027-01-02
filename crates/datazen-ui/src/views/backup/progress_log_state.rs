
pub const ROW_HEIGHT: f64 = 20.0;

pub const OVERSCAN: usize = 20;

pub const COPIED_FEEDBACK_MS: u64 = 1500;

pub const NEAR_BOTTOM_MARGIN: f64 = ROW_HEIGHT * 2.0;

pub fn visible_range(scroll_top: f64, viewport_height: f64, count: usize) -> (usize, usize) {
    if count == 0 || viewport_height <= 0.0 {
        return (0, 0);
    }
    let scroll_offset = scroll_top.max(0.0);
    let last = count - 1;
    let (start_index, end_index) = if count == 1 {
        (0, last)
    } else {
        let start_index = nearest_row_start(count, scroll_offset);
        let mut end_index = start_index;
        let bottom = scroll_offset + viewport_height;
        while end_index < last && (end_index + 1) as f64 * ROW_HEIGHT < bottom {
            end_index += 1;
        }
        (start_index, end_index)
    };
    let start = start_index.saturating_sub(OVERSCAN);
    let end_inclusive = end_index.saturating_add(OVERSCAN).min(last);
    (start, end_inclusive + 1)
}

fn nearest_row_start(count: usize, value: f64) -> usize {
    let mut low = 0isize;
    let mut high = count as isize - 1;
    while low <= high {
        let middle = (low + high) / 2;
        let current = middle as f64 * ROW_HEIGHT;
        if current < value {
            low = middle + 1;
        } else if current > value {
            high = middle - 1;
        } else {
            return middle as usize;
        }
    }
    if low > 0 {
        (low - 1) as usize
    } else {
        0
    }
}

pub fn total_size(count: usize) -> f64 {
    count as f64 * ROW_HEIGHT
}

pub fn row_offset(index: usize) -> f64 {
    index as f64 * ROW_HEIGHT
}

pub fn is_near_bottom(scroll_top: f64, client_height: f64, scroll_height: f64) -> bool {
    scroll_top + client_height >= scroll_height - NEAR_BOTTOM_MARGIN
}

pub fn should_auto_scroll(lines_empty: bool, near_bottom: bool) -> bool {
    !lines_empty && near_bottom
}

pub fn copy_text(lines: &[String]) -> Option<String> {
    let text = lines.join("\n");
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgressLogState {
    pub copied: bool,
    pub copy_request: u64,
    pub auto_scroll: bool,
}

impl Default for ProgressLogState {
    fn default() -> Self {
        Self {
            copied: false,
            copy_request: 0,
            auto_scroll: true,
        }
    }
}

impl ProgressLogState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn copy_pressed(&mut self) -> u64 {
        self.copy_request += 1;
        self.copied = true;
        self.copy_request
    }

    pub fn expire_copy_feedback(&mut self, request: u64) -> bool {
        if request == self.copy_request {
            self.copied = false;
            true
        } else {
            false
        }
    }

    pub fn fail_copy(&mut self, request: u64) -> bool {
        if request == self.copy_request {
            self.copied = false;
            true
        } else {
            false
        }
    }

    pub fn on_scroll(&mut self, scroll_top: f64, client_height: f64, scroll_height: f64) -> bool {
        self.auto_scroll = is_near_bottom(scroll_top, client_height, scroll_height);
        self.auto_scroll
    }

    pub fn should_scroll(&self, lines_empty: bool) -> bool {
        should_auto_scroll(lines_empty, self.auto_scroll)
    }
}
