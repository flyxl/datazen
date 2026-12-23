//! Convert the shared SSH fields into the host's credential-aware edit.
use super::ssh_tunnel_fields::{SshAuthMethod, SshFieldsState};
use datazen_ui_api::{
    NativeSshLeg, NativeSshLegEdit, NativeTunnelPassword, SshAuthMethod as ApiAuth,
};
use rune::TextEdit;

pub(crate) struct Leg<'a> {
    host: &'a TextEdit,
    port: &'a TextEdit,
    user: &'a TextEdit,
    pub(crate) auth: SshAuthMethod,
    password: &'a TextEdit,
    path: &'a TextEdit,
    pub(crate) passphrase: &'a TextEdit,
}

impl<'a> Leg<'a> {
    pub(crate) fn target(f: &'a SshFieldsState) -> Self {
        Self {
            host: &f.host,
            port: &f.port,
            user: &f.username,
            auth: f.auth_method,
            password: &f.password,
            path: &f.key_path,
            passphrase: &f.passphrase,
        }
    }

    pub(crate) fn jump(f: &'a SshFieldsState) -> Self {
        Self {
            host: &f.jump_host,
            port: &f.jump_port,
            user: &f.jump_username,
            auth: f.jump_auth_method,
            password: &f.jump_password,
            path: &f.jump_key_path,
            passphrase: &f.jump_passphrase,
        }
    }

    pub(crate) fn edit(
        &self,
        saved: Option<&NativeSshLeg>,
        clear_passphrase: bool,
    ) -> Option<NativeSshLegEdit> {
        let host = self.host.text.trim();
        let user = self.user.text.trim();
        let port = self.port.text.trim().parse().ok()?;
        let path = self.path.text.trim();
        if host.is_empty() || user.is_empty() || port == 0 {
            return None;
        }
        let auth = match self.auth {
            SshAuthMethod::Agent => ApiAuth::Agent,
            SshAuthMethod::Password
                if !self.password.text.is_empty()
                    || saved.is_some_and(|leg| {
                        leg.auth == ApiAuth::Password && leg.password_configured
                    }) =>
            {
                ApiAuth::Password
            }
            SshAuthMethod::PrivateKey if !path.is_empty() => ApiAuth::PrivateKey,
            _ => return None,
        };
        let password = match auth {
            ApiAuth::Password if !self.password.text.is_empty() => {
                NativeTunnelPassword::Replace(self.password.text.clone())
            }
            ApiAuth::Password => NativeTunnelPassword::Keep,
            _ => NativeTunnelPassword::Clear,
        };
        let passphrase = match auth {
            ApiAuth::PrivateKey if !self.passphrase.text.is_empty() => {
                NativeTunnelPassword::Replace(self.passphrase.text.clone())
            }
            ApiAuth::PrivateKey if !clear_passphrase => NativeTunnelPassword::Keep,
            _ => NativeTunnelPassword::Clear,
        };
        Some(NativeSshLegEdit {
            host: host.into(),
            port,
            username: user.into(),
            auth,
            password,
            passphrase,
            key_path: (auth == ApiAuth::PrivateKey).then(|| path.to_owned()),
        })
    }
}
