

use rune::{El, Icon, Tx};
use rune_kit::toast_stack::{ToastEffect, ToastEvent, ToastStack};
use rune_kit::{Kit, Toast as KitToast, ToastRegion as KitToastRegion};

pub use rune_kit::toast_stack::{ToastEntry, ToastPage, ToastPlacement, ToastTimer};

pub struct Toast {
    key: String,
    title: String,
    description: Option<String>,
    icon: Option<&'static Icon>,
    lead: Option<El>,
    close_handler: bool,
    closable: bool,
    actions: Vec<Box<dyn FnOnce(&Kit, KitToast) -> KitToast>>,
}

impl Toast {
    pub fn new(key: impl Into<String>, title: impl Into<String>) -> Toast {
        Toast {
            key: key.into(),
            title: title.into(),
            description: None,
            icon: None,
            lead: None,
            close_handler: false,
            closable: false,
            actions: Vec::new(),
        }
    }

    pub fn description(mut self, description: impl Into<String>) -> Toast {
        self.description = Some(description.into());
        self
    }

    crate::ui::setters! {
        pub icon: &'static Icon => Some;
        pub lead: El => Some;
    }

    pub fn on_close<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Toast {
        self.close_handler = true;
        self.closable = true;
        self.actions.push(Box::new(move |_k, t| t.on_close(f)));
        self
    }

    pub fn closable(mut self) -> Toast {
        self.closable = true;
        self
    }

    pub fn action<S: 'static>(
        mut self,
        label: impl Into<String>,
        primary: bool,
        f: impl Fn(&mut S, &mut Tx) + 'static,
    ) -> Toast {
        let label = label.into();
        self.actions
            .push(Box::new(move |k, t| t.action(k, &label, primary, f)));
        self
    }

    pub fn build(self, k: &Kit) -> El {
        let mut kit = KitToast::new(&self.key, &self.title);
        if let Some(description) = self.description.as_deref() {
            kit = kit.description(description);
        }
        if let Some(icon) = self.icon {
            kit = kit.icon(k, icon);
        }
        if let Some(lead) = self.lead {
            kit = kit.lead(lead);
        }
        for bind in self.actions {
            kit = bind(k, kit);
        }
        if self.closable && !self.close_handler {
            kit = kit.closable();
        }
        kit.build(k)
    }
}

pub struct ToastRegion {
    toasts: Vec<El>,
}

pub fn toast_region(toasts: Vec<El>) -> ToastRegion {
    ToastRegion { toasts }
}

impl ToastRegion {
    pub fn toast(mut self, toast: El) -> ToastRegion {
        self.toasts.push(toast);
        self
    }

    pub fn build(self, k: &Kit) -> El {
        self.toasts
            .into_iter()
            .fold(KitToastRegion::new(), |r, t| r.toast(t))
            .build(k)
    }
}

crate::state_macros::state_with_defaults! {
    #[derive(Clone, Debug)]
    pub struct ToastHost<O> {
        stack: ToastStack<O>,
    }
}

impl<O> ToastHost<O> {
    pub fn new() -> ToastHost<O> {
        ToastHost::default()
    }

    pub fn stack(&self) -> &ToastStack<O> {
        &self.stack
    }

    pub fn stack_mut(&mut self) -> &mut ToastStack<O> {
        &mut self.stack
    }

    pub fn entries(&self) -> &[ToastEntry<O>] {
        self.stack.entries()
    }

    pub fn is_empty(&self) -> bool {
        self.stack.entries().is_empty()
    }

    pub fn step(&mut self, event: ToastEvent<O>) -> rune::machine::Effects<ToastEffect> {
        self.stack.step(event)
    }

    pub fn show(
        &mut self,
        key: impl Into<String>,
        options: O,
        secs: Option<f64>,
        now: f64,
    ) -> rune::machine::Effects<ToastEffect> {
        self.step(ToastEvent::Shown {
            key: key.into(),
            options,
            secs,
            now,
        })
    }

    pub fn dismiss(&mut self, id: u64, now: f64) -> rune::machine::Effects<ToastEffect> {
        self.step(ToastEvent::Dismissed { id: Some(id), now })
    }

    pub fn dismiss_all(&mut self, now: f64) -> rune::machine::Effects<ToastEffect> {
        self.step(ToastEvent::Dismissed { id: None, now })
    }

    pub fn tick(&mut self, now: f64) -> rune::machine::Effects<ToastEffect> {
        self.step(ToastEvent::Tick { now })
    }

    pub fn pointer_over(&mut self, now: f64) -> rune::machine::Effects<ToastEffect> {
        self.step(ToastEvent::PointerOver { now })
    }

    pub fn pointer_left(&mut self, now: f64) -> rune::machine::Effects<ToastEffect> {
        self.step(ToastEvent::PointerLeft { now })
    }

    pub fn render(&self, k: &Kit, mut build: impl FnMut(&ToastEntry<O>) -> El) -> El {
        let cards = self
            .entries()
            .iter()
            .filter(|entry| {
                self.stack
                    .place(entry.id, |_| 0.0)
                    .is_some_and(|p| p.visible)
            })
            .map(|entry| build(entry))
            .collect::<Vec<_>>();
        toast_region(cards).build(k)
    }
}
