pub(crate) mod accounts;
pub(crate) mod ai_config;
pub(crate) mod ai_probe;
pub(crate) mod backup;
pub(crate) mod batch_documents;
pub(crate) mod capture_inbox;
pub(crate) mod credentials;
pub(crate) mod discovery;
pub(crate) mod documents;
pub(crate) mod embedding_maintenance;
pub(crate) mod embedding_runtime;
pub(crate) mod gist;
pub(crate) mod inbox;
pub(crate) mod jobs;
pub(crate) mod library;
pub(crate) mod local_api;
pub(crate) mod packs;
pub(crate) mod post_sync;
pub(crate) mod rankings;
pub(crate) mod readiness;
pub(crate) mod readmes;
pub(crate) mod recommendation_plan;
pub(crate) mod recommendations;
pub(crate) mod repositories;
pub(crate) mod scenarios;
pub(crate) mod search;
pub(crate) mod settings;
pub(crate) mod solve;
pub(crate) mod spend;
pub(crate) mod sync;
pub(crate) mod system;
pub(crate) mod tag_network;
pub(crate) mod vector_build;
#[cfg(any(windows, test))]
mod windows_open;

#[cfg(test)]
mod permissions_tests;
pub(crate) mod reading;
