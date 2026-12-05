//! Connections to mail servers: TLS (rustls with the Mozilla root certificates) or, for tests, plain TCP.

use std::io;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use tokio::net::TcpStream;

use crate::imap::client::Stream;

/// Where a server is reached.
#[derive(Clone, Debug)]
pub enum Endpoint {
    Tls {
        host: String,
        port: u16,
    },
    /// Unencrypted, for the in-process test servers only.
    Plain {
        host: String,
        port: u16,
    },
}

/// The client TLS configuration: rustls with ring (no C toolchain beyond what ring needs, no OpenSSL) and the Mozilla
/// root certificates. ring offers no post-quantum key exchange, hence the deprecation allowance.
#[allow(deprecated)]
pub fn tls_config() -> Arc<rustls::ClientConfig> {
    static CONFIG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let roots = rustls::RootCertStore {
                roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
            };
            let config = rustls::ClientConfig::builder_with_provider(Arc::new(
                rustls::crypto::ring::default_provider(),
            ))
            .with_safe_default_protocol_versions()
            .expect("ring supports the default protocol versions")
            .with_root_certificates(roots)
            .with_no_client_auth();
            Arc::new(config)
        })
        .clone()
}

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);

/// Opens a TLS connection (certificate checked against `host`).
pub async fn connect_tls(
    host: &str,
    port: u16,
) -> io::Result<tokio_rustls::client::TlsStream<TcpStream>> {
    let tcp = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect((host, port)))
        .await
        .map_err(|_| {
            io::Error::new(
                io::ErrorKind::TimedOut,
                format!("connecting to {host}:{port} timed out"),
            )
        })??;
    let _ = tcp.set_nodelay(true);
    let name = rustls::pki_types::ServerName::try_from(host.to_string())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e.to_string()))?;
    let connector = tokio_rustls::TlsConnector::from(tls_config());
    tokio::time::timeout(CONNECT_TIMEOUT, connector.connect(name, tcp))
        .await
        .map_err(|_| {
            io::Error::new(
                io::ErrorKind::TimedOut,
                format!("TLS handshake with {host} timed out"),
            )
        })?
}

/// Connects to an endpoint.
pub async fn connect(ep: &Endpoint) -> io::Result<Box<dyn Stream>> {
    match ep {
        Endpoint::Tls { host, port } => Ok(Box::new(connect_tls(host, *port).await?)),
        Endpoint::Plain { host, port } => {
            let tcp =
                tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect((host.as_str(), *port)))
                    .await
                    .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "connect timed out"))??;
            let _ = tcp.set_nodelay(true);
            Ok(Box::new(tcp))
        }
    }
}
