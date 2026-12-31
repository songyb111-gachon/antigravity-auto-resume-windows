//! The advanced edition's capability registry, assessment, arming and evidence rules.

#![forbid(unsafe_code)]

use car_adv_machine::{jsonx, kept, vocabulary};

pub mod arming;
pub mod assessment;
pub mod compat_views;
pub mod measured;
pub mod policy;
pub mod proof;
pub mod proof_view;
pub mod registry;
pub mod seam;
pub mod standards;
pub mod statement;
pub mod try_result;

#[rustfmt::skip]
mod measured_gen;
#[rustfmt::skip]
mod registry_gen;
#[rustfmt::skip]
mod standards_gen;
#[rustfmt::skip]
mod statement_gen;
