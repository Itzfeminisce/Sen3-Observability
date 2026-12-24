//! End-to-end tests module
//!
//! Contains tests that use the real Sentry SDK to send events to Sen3, and
//! the ones that need a real PostgreSQL: CI runs only this suite on it.

#[cfg(all(feature = "sqlite", unix))]
mod bootstrap_file_test;
#[cfg(all(feature = "sqlite", unix))]
mod crash_test;
#[cfg(feature = "postgres")]
mod monitor_locks_test;
#[cfg(feature = "postgres")]
mod replay_purge_test;
#[cfg(all(feature = "sqlite", unix))]
mod sentry_cli_test;
mod sentry_sdk_test;
#[cfg(all(feature = "sqlite", unix))]
mod update_backup_test;
