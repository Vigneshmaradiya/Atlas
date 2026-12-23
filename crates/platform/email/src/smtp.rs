//! The SMTP side: one connection per message, to an address checked first, with a time limit.
use atlas_webhooks::is_public;
use lettre::{
    message::{header::ContentType, Attachment, Mailbox, MultiPart, SinglePart},
    transport::smtp::{
        authentication::Credentials,
        client::{Tls, TlsParameters},
    },
    Address, AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(15);

/// `ATLAS_EMAIL_ALLOW_PRIVATE=1` lets the mail server be on a private network or this machine (an internal relay, development).
/// Without it a server that resolves to such an address is refused, so an administrator cannot probe the internal network.
pub fn allow_private() -> bool {
    std::env::var("ATLAS_EMAIL_ALLOW_PRIVATE").is_ok_and(|v| v == "1")
}

pub struct Config {
    pub host: String,
    pub port: u16,
    pub security: String,
    pub username: Option<String>,
    pub password: Option<String>,
    pub from: Mailbox,
    pub reply_to: Option<Address>,
}

/// Why a send failed. `permanent` means retrying cannot help (the server said no, or sign-in was refused).
pub struct SendError {
    pub permanent: bool,
    pub text: String,
}

fn transient(text: impl Into<String>) -> SendError {
    SendError {
        permanent: false,
        text: text.into(),
    }
}

/// Plain-text message, with an optional PDF attached (`multipart/mixed`: the text stays the readable part), and a stable
/// `Message-ID` (derived from the message row), so a repeated delivery is recognisable. The file name must already be safe.
pub fn build(
    cfg: &Config,
    id: uuid::Uuid,
    to: &[String],
    cc: &[String],
    subject: &str,
    body: &str,
    pdf: Option<(&str, &[u8])>,
) -> Result<Message, String> {
    let mut m = Message::builder()
        .from(cfg.from.clone())
        .subject(subject)
        .message_id(Some(format!("<{id}@{}>", cfg.from.email.domain())));
    if let Some(r) = &cfg.reply_to {
        m = m.reply_to(Mailbox::new(None, r.clone()));
    }
    for a in to {
        m = m.to(Mailbox::new(
            None,
            a.parse().map_err(|_| format!("bad recipient {a}"))?,
        ));
    }
    for a in cc {
        m = m.cc(Mailbox::new(
            None,
            a.parse().map_err(|_| format!("bad cc {a}"))?,
        ));
    }
    match pdf {
        None => m
            .header(ContentType::TEXT_PLAIN)
            .body(body.to_string())
            .map_err(|e| e.to_string()),
        Some((name, bytes)) => m
            .multipart(
                MultiPart::mixed()
                    .singlepart(SinglePart::plain(body.to_string()))
                    .singlepart(Attachment::new(name.to_string()).body(
                        bytes.to_vec(),
                        ContentType::parse("application/pdf").map_err(|e| e.to_string())?,
                    )),
            )
            .map_err(|e| e.to_string()),
    }
}

/// Sends one message. The host is resolved and checked here and the connection goes to that address, so what was checked is
/// what is connected to (certificates are still checked against the host name).
pub async fn send(cfg: &Config, message: Message) -> Result<(), SendError> {
    let addrs: Vec<_> = tokio::net::lookup_host((cfg.host.as_str(), cfg.port))
        .await
        .map_err(|e| transient(format!("cannot find the mail server {}: {e}", cfg.host)))?
        .collect();
    let Some(ip) = addrs.first().map(|a| a.ip()) else {
        return Err(transient(format!(
            "cannot find the mail server {}",
            cfg.host
        )));
    };
    if !allow_private() && addrs.iter().any(|a| !is_public(a.ip())) {
        return Err(SendError {
            permanent: true,
            text: "the mail server is on a private or local network address; the server administrator must set ATLAS_EMAIL_ALLOW_PRIVATE=1 to allow that".into(),
        });
    }
    let tls = |wrap: bool| -> Result<Tls, SendError> {
        let p = TlsParameters::new(cfg.host.clone()).map_err(|e| transient(e.to_string()))?;
        Ok(if wrap {
            Tls::Wrapper(p)
        } else {
            Tls::Required(p)
        })
    };
    let mut b = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(ip.to_string())
        .port(cfg.port)
        .timeout(Some(TIMEOUT));
    b = match cfg.security.as_str() {
        "tls" => b.tls(tls(true)?),
        "none" => b.tls(Tls::None),
        _ => b.tls(tls(false)?),
    };
    if let (Some(u), Some(p)) = (&cfg.username, &cfg.password) {
        b = b.credentials(Credentials::new(u.clone(), p.clone()));
    }
    match b.build().send(message).await {
        Ok(_) => Ok(()),
        Err(e) => {
            let mut text = e.to_string();
            if let Some(p) = cfg.password.as_deref().filter(|p| !p.is_empty()) {
                text = text.replace(p, "***");
            }
            text = text.chars().take(300).collect();
            Err(SendError {
                permanent: e.is_permanent(),
                text,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_private_address_is_refused_unless_the_operator_allows_it() {
        // Not set in this test binary (the integration tests that need it run in another process).
        assert!(!allow_private());
        let cfg = Config {
            host: "127.0.0.1".into(),
            port: 9,
            security: "none".into(),
            username: None,
            password: None,
            from: "a@example.com".parse().unwrap(),
            reply_to: None,
        };
        let msg = build(
            &cfg,
            uuid::Uuid::new_v4(),
            &["b@example.com".into()],
            &[],
            "s",
            "b",
            None,
        )
        .unwrap();
        let e = send(&cfg, msg).await.unwrap_err();
        assert!(
            e.permanent && e.text.contains("ATLAS_EMAIL_ALLOW_PRIVATE"),
            "{}",
            e.text
        );
    }

    #[test]
    fn a_pdf_makes_the_mail_multipart_mixed_with_the_text_first() {
        let cfg = Config {
            host: "h".into(),
            port: 25,
            security: "none".into(),
            username: None,
            password: None,
            from: "a@example.com".parse().unwrap(),
            reply_to: None,
        };
        let m = build(
            &cfg,
            uuid::Uuid::new_v4(),
            &["b@example.com".into()],
            &[],
            "s",
            "the readable summary",
            Some(("Invoice-INV-1.pdf", b"%PDF-1.7 test")),
        )
        .unwrap();
        let t = String::from_utf8(m.formatted()).unwrap();
        assert!(t.contains("multipart/mixed"), "{t}");
        assert!(
            t.find("text/plain").unwrap() < t.find("application/pdf").unwrap(),
            "{t}"
        );
        assert!(t.contains("filename=\"Invoice-INV-1.pdf\""), "{t}");
        assert!(t.contains("the readable summary"), "{t}");
    }
}
