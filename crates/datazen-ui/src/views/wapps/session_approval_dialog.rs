//! Explicit host approval for a Wapp's retained database session.

use crate::{
    i18n::t,
    state_def::AppState,
    ui::{dialog::Dialog, kit::kit},
    views::workspace::wapp_page_host::WappSessionApprovalRequest,
};
use rune::text;
use rune_kit::{Button, ButtonVariant, ControlSize};

/// The host prompt shown before any stateful database resource is opened.
pub fn view(request: &WappSessionApprovalRequest, epoch: u64, dark: bool) -> Dialog {
    let message = approval_message(request);
    let k = kit(dark);
    Dialog::new(
        "wapp-session-approval-dialog",
        t("extensions.sessionApproval.title"),
    )
    .open(true)
    .open_epoch(epoch)
    .width(512.0)
    .fit()
    .child(
        text(message)
            .key("wapp-session-approval-message")
            .font(k.ty.body)
            .color(k.c.text_muted)
            .wrap()
            .selectable(true),
    )
    .footer(
        Button::new(t("common.cancel"))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Large)
            .on_press(|state: &mut AppState| state.answer_wapp_session_approval(false))
            .build(&k)
            .key("wapp-session-approval-cancel"),
    )
    .footer(
        Button::new(t("extensions.sessionApproval.allow"))
            .variant(ButtonVariant::Contrast)
            .control_size(ControlSize::Large)
            .on_press(|state: &mut AppState| state.answer_wapp_session_approval(true))
            .build(k)
            .key("wapp-session-approval-allow"),
    )
    .on_close(|state: &mut AppState| state.answer_wapp_session_approval(false))
}

fn approval_message(request: &WappSessionApprovalRequest) -> String {
    t("extensions.sessionApproval.message")
        .replace("{wapp}", &request.wapp_id)
        .replace("{connection}", &request.connection_id)
        .replace("{database}", &request.database)
        .replace(
            "{schema}",
            request
                .schema
                .as_deref()
                .filter(|schema| !schema.is_empty())
                .unwrap_or_else(|| t("extensions.sessionApproval.defaultSchema")),
        )
}

#[cfg(test)]
mod tests {
    use super::{approval_message, view};
    use crate::{
        ui::kit::kit,
        views::workspace::{
            wapp_page_host::{
                WappPageSurfaceEvent, WappPageSurfaceHost, WappSessionApprovalRequest,
            },
            wapp_page_shell::WorkspaceTabVm,
        },
        AppState,
    };
    use rune::{col, Cx, Env, Key, KeyEvent, Mods, Runtime};
    use rune_kit::{Button, ButtonVariant};
    use std::{cell::RefCell, rc::Rc};

    #[derive(Default)]
    struct HostProbe(RefCell<Vec<bool>>);

    impl WappPageSurfaceHost for HostProbe {
        fn resolve_entry(&self, _: &str) -> Option<(String, String)> {
            None
        }

        fn reconcile(&self, _: &[WorkspaceTabVm], _: Option<&str>) {}

        fn surface(&self, _: &WorkspaceTabVm, _: &str, _: bool, _: u32) -> Option<rune::El> {
            None
        }

        fn post_message(&self, _: &str, _: u32, _: &serde_json::Value) {}

        fn update_bridge_context(&self, _: Option<String>, _: String, _: bool) {}

        fn take_events(&self) -> Vec<WappPageSurfaceEvent> {
            Vec::new()
        }

        fn respond_session_approval(
            &self,
            _: &str,
            _: &str,
            _: &str,
            _: u32,
            approved: bool,
        ) -> bool {
            self.0.borrow_mut().push(approved);
            true
        }
    }

    fn request() -> WappSessionApprovalRequest {
        WappSessionApprovalRequest {
            request_id: "approval".into(),
            tab_key: "acme.test:main".into(),
            wapp_id: "acme.test".into(),
            reload_nonce: 1,
            connection_id: "isolated".into(),
            database: "isolated_db".into(),
            schema: Some("private_fixture".into()),
        }
    }

    fn scene(state: &AppState, _: &mut Cx<AppState>) -> rune::El {
        let k = kit(false);
        let mut layer = Vec::new();
        let request_session = Button::new("Request database session")
            .variant(ButtonVariant::Outline)
            .on_press(|state: &mut AppState| {
                state.wapp_session_approval = Some(request());
                state.wapp_session_approval_epoch =
                    state.wapp_session_approval_epoch.wrapping_add(1);
            })
            .build(k)
            .key("wapp-session-approval-origin");
        if let Some(request) = state.wapp_session_approval.as_ref() {
            view(request, state.wapp_session_approval_epoch, false).build(k, &mut layer);
        }
        rune_kit::root(col().w_full().h_full().child(request_session), layer)
    }

    fn click(rt: &mut Runtime<AppState>, key: &str) {
        rt.settle_all();
        rt.frame(0.0);
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_move(x, y);
        rt.frame(0.0);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
    }

    fn focused(rt: &Runtime<AppState>, key: &str) -> bool {
        rt.elements().iter().any(|element| {
            element.key.as_deref() == Some(key) && element.focused && !element.exiting
        })
    }

    #[test]
    fn approval_message_names_the_requested_schema() {
        assert!(approval_message(&request()).contains("private_fixture"));
    }

    #[test]
    fn approval_actions_and_escape_close_the_real_dialog_and_restore_focus() {
        for action in ["allow", "cancel", "close", "escape"] {
            let host = Rc::new(HostProbe::default());
            let mut state = AppState::default();
            state.wapp_page_surface_host = Some(host.clone());
            let mut rt = Runtime::new(state, scene, (720.0, 520.0), Env::new(false, 1.0));
            click(&mut rt, "wapp-session-approval-origin");
            assert!(
                rt.state.wapp_session_approval.is_some(),
                "{action} opens a request"
            );
            assert!(rt.find("wapp-session-approval-dialog").is_some());
            assert!(rt.find("wapp-session-approval-message").is_some());
            assert!(rt.find("wapp-session-approval-allow").is_some());
            assert!(rt.find("wapp-session-approval-cancel").is_some());

            match action {
                "allow" => click(&mut rt, "wapp-session-approval-allow"),
                "cancel" => click(&mut rt, "wapp-session-approval-cancel"),
                "close" => click(&mut rt, "wapp-session-approval-dialog-close"),
                "escape" => {
                    rt.key(KeyEvent {
                        key: Key::Escape,
                        mods: Mods::default(),
                    });
                    rt.frame(0.0);
                }
                _ => unreachable!(),
            }

            assert!(
                rt.state.wapp_session_approval.is_none(),
                "{action} dismisses the request"
            );
            assert!(
                focused(&rt, "wapp-session-approval-origin"),
                "{action} restores focus"
            );
            assert_eq!(host.0.borrow().as_slice(), &[action == "allow"]);
        }
    }

    #[test]
    fn production_main_window_mounts_the_approval_in_its_modal_layer() {
        let host = Rc::new(HostProbe::default());
        let mut state = AppState::default();
        state.wapp_page_surface_host = Some(host.clone());
        state.wapp_session_approval = Some(request());
        state.wapp_session_approval_epoch = 1;
        let mut rt = Runtime::new(
            state,
            crate::app::view,
            (960.0, 640.0),
            Env::new(false, 1.0),
        );
        rt.frame(0.0);

        for key in [
            "wapp-session-approval-dialog",
            "wapp-session-approval-message",
            "wapp-session-approval-allow",
            "wapp-session-approval-cancel",
        ] {
            assert!(
                rt.find(key).is_some(),
                "missing production approval element {key}"
            );
        }
        click(&mut rt, "wapp-session-approval-allow");

        assert!(rt.state.wapp_session_approval.is_none());
        assert_eq!(host.0.borrow().as_slice(), &[true]);
    }
}
