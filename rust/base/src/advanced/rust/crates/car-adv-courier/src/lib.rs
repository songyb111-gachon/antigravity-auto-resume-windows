//! The advanced edition's courier: its notices, the status feed, the loopback API and Telegram, over a runtime it is lent.

#![forbid(unsafe_code)]

pub mod courier;

use car_adv_machine::{jsonx, vocabulary};
use car_adv_platform::credentials;
use car_adv_policy::{arming, registry, statement};
use car_adv_store::state;
