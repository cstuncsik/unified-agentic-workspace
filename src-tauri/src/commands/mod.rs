// Retain the 0.1 adapters and regression tests without shipping their IPC
// endpoints. In tests the generated commands have no Tauri invoke handler.
#![cfg_attr(test, allow(dead_code))]

pub mod accounts;
pub mod artifact_docs;
pub mod chat;
pub mod config;
pub mod library;
pub mod tools;

#[cfg(test)]
pub mod agent_sessions;
#[cfg(test)]
pub mod artifacts;
#[cfg(test)]
pub mod board;
#[cfg(test)]
pub mod coding_workspaces;
#[cfg(test)]
pub mod dispatch;
#[cfg(test)]
pub mod projects;
#[cfg(test)]
pub mod provider_accounts;
#[cfg(test)]
pub mod repositories;
#[cfg(test)]
pub mod reviews;
#[cfg(test)]
pub mod sessions;
#[cfg(test)]
pub mod workspaces;
