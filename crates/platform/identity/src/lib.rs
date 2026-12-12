//! Identity: who is calling (OIDC token verification) and which Atlas user and tenant that is.
mod modules;
mod provisioner;
mod users;
mod verifier;

pub use modules::{is_switched_off, module, Module, MODULES};
pub use provisioner::{temporary_password, ProvisionError, Provisioner};
pub use users::{find_user, permissions, User};
pub use verifier::{AuthError, Claims, Verifier};

pub mod native;
pub mod org;
