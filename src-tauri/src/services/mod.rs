// Legacy helper APIs have no production callers in the shell.
#![cfg_attr(test, allow(dead_code))]

pub mod config;
pub mod keystore;

// Only the regression suites need the legacy services in 0.3.
#[cfg(test)]
pub mod agent;
#[cfg(test)]
pub mod board;
#[cfg(test)]
pub mod check;
#[cfg(test)]
pub mod completion;
#[cfg(test)]
pub mod dispatch;
#[cfg(test)]
pub mod git;
#[cfg(test)]
pub mod login_path;
#[cfg(test)]
pub mod review;
