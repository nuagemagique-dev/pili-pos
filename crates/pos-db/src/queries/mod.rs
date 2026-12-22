pub mod allergens;
pub mod badges;
pub mod bill_splits;
pub mod booking;
pub mod bowls;
pub mod covers;
pub mod deliveries;
pub mod eft;
pub mod favourites;
pub mod fiscal;
pub mod gift_vouchers;
#[cfg(feature = "hubrise")]
pub mod integrations;
pub mod invoicing;
pub mod menu;
#[cfg(feature = "catalog-sync")]
pub mod menu_admin;
pub mod orders;
pub mod owner_settings;
pub mod pending_signs;
#[cfg(feature = "hubrise")]
pub mod price_changes;
pub mod prints;
pub mod reports;
pub mod scale;
pub mod shifts;
pub mod sold_out;
pub mod table_plan;
pub mod takeaway;
#[cfg(feature = "hubrise")]
pub mod till_discounts;
pub mod users;

/// Run `f` atomically: all its writes or none. A SAVEPOINT, so it nests: it works
/// the same inside a transaction or another savepoint the caller started (the
/// engine groups several queries in one transaction), where `unchecked_transaction`
/// would fail. On an error everything `f` wrote is rolled back and the error is
/// returned.
///
/// Outside any transaction it opens one with `BEGIN IMMEDIATE` first (review P23): a bare
/// SAVEPOINT starts a deferred transaction, which reads, then fails at once with
/// `SQLITE_BUSY` ("database is locked") when it tries to write while another connection
/// committed meanwhile; an immediate one takes the write lock up front and waits for it
/// (busy timeout).
pub fn with_savepoint<T>(
    conn: &rusqlite::Connection,
    f: impl FnOnce(&rusqlite::Connection) -> Result<T, rusqlite::Error>,
) -> Result<T, rusqlite::Error> {
    let outermost = conn.is_autocommit();
    if outermost {
        conn.execute_batch("BEGIN IMMEDIATE")?;
    }
    conn.execute_batch("SAVEPOINT pili_atomic")?;
    let result = match f(conn) {
        Ok(v) => match conn.execute_batch("RELEASE pili_atomic") {
            Ok(()) => Ok(v),
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK TO pili_atomic; RELEASE pili_atomic");
                Err(e)
            }
        },
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK TO pili_atomic; RELEASE pili_atomic");
            Err(e)
        }
    };
    if !outermost {
        return result;
    }
    match result {
        Ok(v) => match conn.execute_batch("COMMIT") {
            Ok(()) => Ok(v),
            Err(e) => {
                // A deferred constraint can refuse the COMMIT: the transaction would
                // stay open and break every later BEGIN.
                let _ = conn.execute_batch("ROLLBACK");
                Err(e)
            }
        },
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::with_savepoint;
    use rusqlite::Connection;

    fn conn() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE t (a INTEGER)").unwrap();
        c
    }

    fn count(c: &Connection) -> i64 {
        c.query_row("SELECT COUNT(*) FROM t", [], |r| r.get(0))
            .unwrap()
    }

    /// A deferred foreign key only fails when the outermost RELEASE commits:
    /// the error comes back, nothing is kept and no transaction stays open.
    #[test]
    fn a_refused_release_is_rolled_back_and_leaves_no_open_transaction() {
        let c = conn();
        c.execute_batch(
            "PRAGMA foreign_keys=ON;
             CREATE TABLE parent (id INTEGER PRIMARY KEY);
             CREATE TABLE child (p INTEGER REFERENCES parent(id) DEFERRABLE INITIALLY DEFERRED);",
        )
        .unwrap();
        let result = with_savepoint(&c, |c| {
            c.execute("INSERT INTO child VALUES (42)", []).map(|_| ())
        });
        assert!(result.is_err());
        assert!(c.is_autocommit(), "no savepoint or transaction left open");
        assert_eq!(
            c.query_row("SELECT COUNT(*) FROM child", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            0
        );
        c.execute_batch("BEGIN; COMMIT;").unwrap();
    }

    fn fail() -> Result<(), rusqlite::Error> {
        Err(rusqlite::Error::QueryReturnedNoRows)
    }

    #[test]
    fn it_commits_on_success_and_rolls_back_on_error() {
        let c = conn();
        with_savepoint(&c, |c| {
            c.execute("INSERT INTO t VALUES (1)", []).map(|_| ())
        })
        .unwrap();
        assert_eq!(count(&c), 1);
        let err = with_savepoint(&c, |c| {
            c.execute("INSERT INTO t VALUES (2)", [])?;
            fail()
        });
        assert!(err.is_err());
        assert_eq!(count(&c), 1);
    }

    #[test]
    fn it_nests_inside_itself_and_inside_a_transaction() {
        let c = conn();
        c.execute_batch("BEGIN").unwrap();
        c.execute("INSERT INTO t VALUES (1)", []).unwrap();
        // An inner failure rolls back only the inner work.
        let inner = with_savepoint(&c, |c| {
            c.execute("INSERT INTO t VALUES (2)", [])?;
            with_savepoint(c, |c| {
                c.execute("INSERT INTO t VALUES (3)", [])?;
                Ok(())
            })?;
            fail()
        });
        assert!(inner.is_err());
        assert_eq!(count(&c), 1);
        // A success inside the caller's transaction is undone with it.
        with_savepoint(&c, |c| {
            c.execute("INSERT INTO t VALUES (4)", []).map(|_| ())
        })
        .unwrap();
        assert_eq!(count(&c), 2);
        c.execute_batch("ROLLBACK").unwrap();
        assert_eq!(count(&c), 0);
    }

    /// P23: two connections on one WAL database. `a` reads then writes; `b` writes in
    /// between. In a deferred transaction `a`'s write failed at once with `SQLITE_BUSY`
    /// (its read snapshot was stale); `with_savepoint` takes the write lock up front, so
    /// `b` waits for it (busy timeout) and both writes land.
    #[test]
    fn two_connections_writing_wait_for_each_other_instead_of_failing() {
        let dir = std::env::temp_dir().join(format!(
            "pili-savepoint-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("db.sqlite");
        let _ = std::fs::remove_file(&path);
        let open = || {
            let c = Connection::open(&path).unwrap();
            c.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
            c
        };
        let a = open();
        a.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t (a INTEGER)")
            .unwrap();
        let b = open();
        // `a` reads in its transaction, then `b` commits a write, then `a` writes.
        let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();
        let (read_tx, read_rx) = std::sync::mpsc::channel::<()>();
        let writer = std::thread::spawn(move || {
            read_rx.recv().unwrap();
            let r = with_savepoint(&b, |b| {
                b.execute("INSERT INTO t VALUES (2)", []).map(|_| ())
            });
            go_tx.send(()).unwrap();
            r
        });
        let r = with_savepoint(&a, |a| {
            let _: i64 = a.query_row("SELECT COUNT(*) FROM t", [], |r| r.get(0))?;
            read_tx.send(()).unwrap();
            // Give `b` the time to try; it has to wait for `a`'s lock.
            std::thread::sleep(std::time::Duration::from_millis(200));
            a.execute("INSERT INTO t VALUES (1)", []).map(|_| ())
        });
        r.unwrap();
        writer.join().unwrap().unwrap();
        go_rx.recv().unwrap();
        assert_eq!(count(&a), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
