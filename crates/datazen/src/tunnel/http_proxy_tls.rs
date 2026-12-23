//! TLS handling for HTTPS CONNECT proxies.

use datazen_driver_api::DriverError;
use std::time::Duration;
use tokio_rustls::rustls::{
    pki_types::{IpAddr, ServerName},
    ClientConfig, RootCertStore,
};
use tokio_rustls::TlsConnector;

/// Wrap a connected proxy socket in TLS and validate the certificate against the configured host.
pub(super) async fn tls_connect<S>(
    proxy_host: &str,
    socket: S,
    timeout: Duration,
) -> Result<tokio_rustls::client::TlsStream<S>, DriverError>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    super::install_default_crypto_provider();
    let roots = RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.iter().cloned().collect(),
    };
    let tls_config = ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    tls_connect_with_config(proxy_host, socket, timeout, tls_config).await
}

fn server_name(proxy_host: &str) -> Result<ServerName<'static>, DriverError> {
    if let Ok(ip) = proxy_host.parse::<std::net::IpAddr>() {
        Ok(ServerName::IpAddress(IpAddr::from(ip)))
    } else {
        ServerName::try_from(proxy_host.to_owned()).map_err(|error| {
            DriverError::HttpProxyTunnelError(format!("invalid HTTPS proxy host: {error}"))
        })
    }
}

async fn tls_connect_with_config<S>(
    proxy_host: &str,
    socket: S,
    timeout: Duration,
    tls_config: ClientConfig,
) -> Result<tokio_rustls::client::TlsStream<S>, DriverError>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let connector = TlsConnector::from(std::sync::Arc::new(tls_config));
    tokio::time::timeout(timeout, connector.connect(server_name(proxy_host)?, socket))
        .await
        .map_err(|_| DriverError::HttpProxyTunnelError("TLS proxy handshake timed out".into()))?
        .map_err(|error| {
            DriverError::HttpProxyTunnelError(format!("TLS proxy handshake failed: {error}"))
        })
}

#[cfg(test)]
mod tests {
    use super::{server_name, tls_connect_with_config};
    use std::time::Duration;
    use tokio::net::{TcpListener, TcpStream};
    use tokio_rustls::rustls::{
        pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
        ClientConfig, RootCertStore, ServerConfig,
    };
    use tokio_rustls::TlsAcceptor;

    fn fixture_certificate() -> CertificateDer<'static> {
        CertificateDer::from(include_bytes!("testdata/https_proxy_test_cert.der").to_vec())
    }

    fn fixture_root() -> CertificateDer<'static> {
        CertificateDer::from(include_bytes!("testdata/https_proxy_test_root.der").to_vec())
    }

    fn client_config() -> ClientConfig {
        super::super::install_default_crypto_provider();
        let mut roots = RootCertStore::empty();
        roots
            .add(fixture_root())
            .expect("fixture certificate is valid DER");
        ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth()
    }

    fn server_acceptor() -> TlsAcceptor {
        super::super::install_default_crypto_provider();
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
            include_bytes!("testdata/https_proxy_test_key.der").to_vec(),
        ));
        let server = ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(vec![fixture_certificate()], key)
            .expect("fixture certificate and key match");
        TlsAcceptor::from(std::sync::Arc::new(server))
    }

    async fn handshake(proxy_host: &'static str) -> Result<(), String> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback TLS fixture");
        let address = listener.local_addr().expect("fixture address");
        let acceptor = server_acceptor();
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.expect("accept TLS client");
            acceptor.accept(socket).await.map(|_| ())
        });
        let socket = TcpStream::connect(address)
            .await
            .expect("connect loopback TLS fixture");
        let outcome =
            tls_connect_with_config(proxy_host, socket, Duration::from_secs(2), client_config())
                .await;
        let client_error = outcome.as_ref().err().map(ToString::to_string);
        drop(outcome);
        let server_outcome = tokio::time::timeout(Duration::from_secs(2), server)
            .await
            .expect("TLS fixture must finish its handshake")
            .expect("TLS fixture task must not panic");
        let server_error = server_outcome.err().map(|error| error.to_string());
        match (client_error, server_error) {
            (None, None) => Ok(()),
            (Some(client), Some(server)) => Err(format!(
                "client TLS error: {client}; server TLS error: {server}"
            )),
            (client, server) => Err(format!(
                "TLS peers disagreed: client error={client:?}, server error={server:?}"
            )),
        }
    }

    #[tokio::test]
    async fn https_proxy_checks_certificate_hostname_against_proxy_host() {
        let matching = handshake("proxy.test").await;
        assert!(matching.is_ok(), "matching proxy certificate: {matching:?}");
        let mismatched = handshake("wrong.test").await;
        assert!(
            mismatched.is_err(),
            "certificate for proxy.test was accepted for wrong.test"
        );
    }

    #[test]
    fn https_proxy_server_name_rejects_invalid_hosts() {
        assert!(server_name("proxy.test").is_ok());
        assert!(server_name("127.0.0.1").is_ok());
        assert!(server_name("not a host").is_err());
    }
}
