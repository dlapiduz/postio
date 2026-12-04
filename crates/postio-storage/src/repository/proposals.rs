use postio_model::ids::{AccountId, ProposalId};
use postio_model::proposal::{Proposal, ProposalState};

use super::{from_millis, to_millis, unknown_enum};
use crate::error::Result;
use crate::sql::{self, RowExt as _, bind};
use crate::store::Connection;
use turso::Row;

pub struct ProposalRepository<'a> {
    connection: &'a Connection,
}

const COLUMNS: &str = "id, account_id, query, proposed_count, created_at, state";

impl<'a> ProposalRepository<'a> {
    pub fn new(connection: &'a Connection) -> Self {
        Self { connection }
    }

    pub async fn propose(
        &self,
        account: AccountId,
        query: &str,
        count: u64,
        at: jiff::Timestamp,
        cap: u32,
    ) -> Result<Option<ProposalId>> {
        sql::in_scope(self.connection, |scope| async move {
            let inserted = sql::execute(
                &scope,
                "INSERT INTO proposals (account_id, query, proposed_count, created_at, state)
                 SELECT ?1, ?2, ?3, ?4, 'waiting'
                  WHERE (SELECT count(*) FROM proposals
                          WHERE account_id = ?1 AND state = 'waiting') < ?5",
                bind![
                    account.get(),
                    query,
                    i64::try_from(count).unwrap_or(i64::MAX),
                    to_millis(at),
                    i64::from(cap)
                ],
            )
            .await?;
            Ok((inserted > 0).then(|| ProposalId::new(scope.last_insert_rowid())))
        })
        .await
    }

    pub async fn get(&self, id: ProposalId) -> Result<Option<Proposal>> {
        sql::first(
            self.connection,
            &format!("SELECT {COLUMNS} FROM proposals WHERE id = ?1"),
            [id.get()],
            read_proposal,
        )
        .await
    }

    pub async fn waiting(&self) -> Result<Vec<Proposal>> {
        sql::all(
            self.connection,
            &format!(
                "SELECT {COLUMNS} FROM proposals WHERE state = 'waiting'
                  ORDER BY created_at, id"
            ),
            (),
            read_proposal,
        )
        .await
    }

    pub async fn settle(&self, id: ProposalId, state: ProposalState) -> Result<bool> {
        let settled = sql::execute(
            self.connection,
            "UPDATE proposals SET state = ?2 WHERE id = ?1 AND state = 'waiting'",
            bind![id.get(), state.as_str()],
        )
        .await?;
        Ok(settled > 0)
    }
}

fn read_proposal(row: &Row) -> Result<Proposal> {
    let state: String = row.col(5)?;
    Ok(Proposal {
        id: ProposalId::new(row.col(0)?),
        account: AccountId::new(row.col(1)?),
        query: row.col(2)?,
        proposed: u64::try_from(row.col::<i64>(3)?).unwrap_or(0),
        created_at: from_millis(row.col(4)?),
        state: ProposalState::parse(&state)
            .ok_or_else(|| unknown_enum("proposals.state", state))?,
    })
}
