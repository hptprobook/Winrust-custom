pub mod cmdline;
pub mod elevation;
pub mod icons;
pub mod inventory;
pub mod links;
pub mod msi;

pub mod pipe;
pub mod procs;
pub mod safety;
pub mod scan;
pub mod sources;
pub mod startup;

mod journal;
pub mod policy;
#[cfg(test)]
pub mod testutil;
pub mod uninstall;
pub mod vault;
pub mod worker;
