//! Port of `Executor/ORMExecutor.php` and `Executor/DryRunORMExecutor.php`:
//! runs all fixtures in one transaction.

use php2rs_doctrine_orm::run_now::run_now;

use crate::purger::Purger;
use crate::{Fixture, Manager, References, Result};

/// What to do before and after the fixtures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Keeps the rows that the database has.
    Append,
    /// Deletes all rows first.
    Replace,
}

/// The two parts of an execution.
pub struct Executor<'a> {
    pub manager: &'a Manager,
    pub purger: Purger,
    pub mode: Mode,
    /// Whether the database stays as it was.
    pub is_dry_run: bool,
    /// Shows a message.
    pub log: &'a mut dyn FnMut(&str) -> Result<()>,
}

impl Executor<'_> {
    fn run(&mut self, fixtures: &[&dyn Fixture]) -> Result<()> {
        if self.mode == Mode::Replace {
            (self.log)("purging database")?;
            self.purger.purge(self.manager)?;
        }
        let references = References::new(Manager::clone(self.manager));
        for fixture in fixtures {
            (self.log)(&format!("loading {}", fixture.class()))?;
            fixture.load(self.manager, &references)?;
            references.remember()?;
            self.manager.clear()?;
        }
        run_now(self.manager.flush())
    }

    /// `execute()`.
    pub fn execute(&mut self, fixtures: &[&dyn Fixture]) -> Result<()> {
        run_now(self.manager.begin_transaction())?;
        match self.run(fixtures) {
            Ok(()) if !self.is_dry_run => run_now(self.manager.commit()),
            Ok(()) => run_now(self.manager.rollback()),
            Err(error) => {
                self.manager.close();
                // MySQL ends the transaction when it empties a table. As PHP
                // does in `finally`, keep the first error with the second.
                if self.manager.get_connection().is_transaction_active() {
                    let undone = run_now(self.manager.rollback());
                    undone.map_err(|second| second.append_previous(error.clone()))?;
                }
                Err(error)
            }
        }
    }
}
