//! E-mailing documents (ADR 0039): the organisation's SMTP settings, a queue of messages written in the caller's transaction
//! together with an outbox event and an audit entry, and a delivery step the worker runs. Every attempt is an append-only row.
mod address;
mod docs;
mod queue;
mod settings;
mod smtp;

pub use docs::{spec, SPECS};
pub use queue::{
    context, deliver, list, queue, send_test, EmailContext, EmailMessage, EmailTestInput,
    EmailTestResult, SendEmailInput, MAX_ATTEMPTS,
};
pub use settings::{get_settings, put_settings, EmailSettings, EmailSettingsInput};

pub(crate) fn bad(m: impl Into<String>) -> atlas_errors::ApiError {
    atlas_errors::ApiError::Validation(m.into())
}
