//! First-run setup and invitations (ADR 0037). Setup only calls existing domain functions, in the caller's one
//! tenant transaction; invitations add a hashed one-time token on top of the user rules of `atlas_administration`.
pub mod invitations;
pub mod organisation;
pub mod setup;
