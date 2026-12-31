//! car-adv: the advanced edition's composition crate (D19), the one a program names. Mirrors the Python package
//! `codex_auto_resume_advanced`, of which it keeps what is live: the engine's capabilities ([`engine`]), the runtime that
//! asks them at the plug's points ([`runtime`], [`capabilities`]), the plug core reaches ([`plug`]), the measurements
//! ([`measure`], [`evidence`]) and the installed edition's worlds ([`product`]).
//!
//! The rest is in eight libraries below it, each with one direction of dependency, and is named there: car-adv-machine
//! (the vocabulary, Python's JSON and time, the shared turn), car-adv-platform (saved secrets, Windows), car-adv-policy (the
//! registry, arming, statements, proof), car-adv-store (advanced.sqlite, saved accounts, the claim's ledger),
//! car-adv-codex (reading and talking to Codex), car-adv-courier (notices, the local API, Telegram), car-adv-hook (the Stop
//! hook) and car-adv-control (the surfaces, their cards, the report). `product` composes them.

#![forbid(unsafe_code)]

pub mod app;
pub mod capabilities;
pub mod engine;
pub mod evidence;
pub mod measure;
#[cfg(feature = "soak-probe")]
mod memprobe;
pub mod plug;
pub mod product;
pub mod runtime;
use car_adv_codex::{autocheck, codex, compatdata};
use car_adv_control::{asked, control, report, surfaces};
use car_adv_courier::courier;
use car_adv_hook::hook;
use car_adv_machine::kept;
#[cfg(test)]
use car_adv_machine::reference as vocabulary_gen;
use car_adv_machine::vocabulary;
use car_adv_platform::{credentials, win};
use car_adv_policy::{
    arming, assessment, compat_views, measured, policy, proof, registry, seam, statement,
    try_result,
};
use car_adv_store::{images, ledger, profiles, state};
