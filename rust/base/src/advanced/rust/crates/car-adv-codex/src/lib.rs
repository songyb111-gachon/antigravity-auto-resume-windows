//! The advanced edition's Codex sessions, account tools and compatibility checks.

#![forbid(unsafe_code)]

pub mod autocheck;
pub mod codex;
pub mod compatdata;

use car_adv_machine::{pytime, vocabulary};
use car_adv_platform::{credentials, win};
#[cfg(test)]
use car_adv_policy::proof;
use car_adv_policy::{assessment, measured};
use car_adv_store::{profiles, state};
