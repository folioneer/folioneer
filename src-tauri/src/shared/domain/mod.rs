//! Shared kernel — cross-BC domain vocabulary (B1, ddd-reference.md § Shared Kernel).

/// The largest figure of money a record carries (TRX-020).
pub mod amount;
/// A calendar date as the application writes it (MKT-022, TRX-020, FXR-022).
pub mod iso_date;
/// Whether two names a user typed are one name (ACC-003, PFL-020, CAT-001), and their order.
pub mod name;
/// The default profile's identifier (PFL-011).
pub mod profile_id;
pub mod quantity;
