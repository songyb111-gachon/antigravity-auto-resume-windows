//! The advanced edition's surfaces and what they command: the Dashboard's cards, the views the status and the tray carry, a
//! model's tools and the compatibility report. The runtime is lent to them (`control::context`).

#![forbid(unsafe_code)]

pub mod app;
pub mod asked;
pub mod control;
pub mod report;
pub mod surfaces;

use car_adv_codex::{autocheck, codex};
use car_adv_courier::courier;
use car_adv_hook::hook;
use car_adv_machine::{jsonx, pytime, vocabulary};
use car_adv_platform::credentials;
use car_adv_policy::{arming, assessment, policy, proof, registry};
use car_adv_store::{images, profiles, state, watchlog};
