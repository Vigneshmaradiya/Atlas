//! Identity: who is calling (verifying Atlas's own access tokens) and which Atlas user and tenant that is.
mod modules;
mod users;
mod verifier;

pub use modules::{is_switched_off, module, Module, MODULES};
pub use users::{find_user, permissions, User};
pub use verifier::{AuthError, Claims, Verifier};

pub mod native;
pub mod org;
