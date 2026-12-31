//! Advanced state, saved accounts, claim ledger and local files.

#![forbid(unsafe_code)]

pub mod images;
pub mod ledger;
pub mod profiles;
pub mod state;
pub mod watchlog;

use car_adv_machine::vocabulary;
use car_adv_platform::win;
use car_adv_policy::{registry, seam};
