//! Jellyfin API client for the Luminance desktop player.
//!
//! Built for speed on a TV UI: browse calls take a [`Source`] so the UI can draw the cached copy
//! from disk instantly ([`Source::Cache`]) and then refresh it ([`Source::Network`]). Only the
//! fields and image kinds a screen needs are requested, and images are fetched at display size
//! and cached in memory and on disk.
//!
//! All methods are async and runtime-agnostic apart from needing tokio for file I/O; call them
//! from a background tokio runtime, never from the UI thread.

#![warn(missing_docs)]

mod account;
mod cache;
mod client;
mod error;
mod extra;
mod models;
mod profile;
mod studios;

pub use client::{DeviceInfo, JellyfinClient, Session, Source, auth_header, default_cache_dir, http_builder, normalize_server_url};
pub use account::UserInfo;
pub use studios::{StudioArt, studio_art_url};
pub use error::{Error, Result};
pub use extra::{iso_from_ms, iso_now, now_ms, parse_iso_ms};
pub use models::*;
