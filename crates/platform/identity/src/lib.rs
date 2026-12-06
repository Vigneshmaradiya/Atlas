//! Identity: who is calling (OIDC token verification) and which Atlas user and tenant that is.
mod users;
mod verifier;

pub use users::{find_user, permissions, User};
pub use verifier::{AuthError, Claims, Verifier};
