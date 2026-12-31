//! Access to the database during a claim (P11).

use super::ReadFailed;
use car_machine::json::Value;

/// The claim's own connection, under its authorizer, savepoint and transaction.
/// The authorizer allows writes to the plug's own database and protects core's schemas.
pub trait Ledger {
    /// `connection.execute(statement, parameters)`, its rows read out whole.
    fn execute(
        &mut self,
        _statement: &str,
        _parameters: &[Value],
    ) -> Result<Vec<Vec<Value>>, ReadFailed> {
        Err(ReadFailed("ProgrammingError"))
    }

    /// Lend the connection for this callback only, to a plug using the same database library.
    /// Call `with` once and return true, or leave it uncalled and return false if unavailable.
    fn lend(&mut self, _with: &mut dyn FnMut(&dyn std::any::Any)) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::Ledger;

    #[test]
    fn the_default_lends_nothing() {
        struct Empty;
        impl Ledger for Empty {}
        let ledger: &mut dyn Ledger = &mut Empty;
        assert!(!ledger.lend(&mut |_| panic!("no connection to lend")));
    }
}
