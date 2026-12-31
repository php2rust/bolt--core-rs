//! Port of `src/Repository/LogRepository.php`.

use crate::doctrine::Manager;
use crate::entity::Outcome;
use crate::repository::{Pager, query};

/// `findLatest()`: a page of the log, the newest entry first.
pub fn latest(manager: &Manager, page: i64, amount: i64) -> Outcome<Pager> {
    let dql = "SELECT log FROM Bolt\\Entity\\Log log ORDER BY log.createdAt DESC";
    Pager::new(query(manager, dql, Vec::new()), page, amount)
}
