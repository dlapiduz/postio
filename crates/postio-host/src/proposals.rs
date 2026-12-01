use postio_model::proposal::{
    Proposal, ProposalRefusal, ProposalReview, ProposalState, WAITING_CAP,
};
use postio_model::{AccountId, MailboxId, MailboxRole, MessageId, ProposalId};
use postio_storage::Store;
use postio_storage::repository::{AccountRepository, MailboxRepository, ProposalRepository};

fn store(error: impl std::fmt::Display) -> ProposalRefusal {
    ProposalRefusal::Store(error.to_string())
}

fn today() -> jiff::civil::Date {
    postio_ui::clock::now().date()
}

async fn shared_folders_but_trash(
    database: &Store,
    config: Option<&std::path::Path>,
    account: AccountId,
) -> Result<Vec<MailboxId>, ProposalRefusal> {
    let mcp = config
        .and_then(|path| postio_config::Config::load_from_path(path).ok())
        .map(|config| config.mcp)
        .ok_or(ProposalRefusal::NotShared)?;
    let connection = database.read().await.map_err(store)?;
    let address = AccountRepository::new(&connection)
        .get(account)
        .await
        .map_err(store)?
        .ok_or(ProposalRefusal::NotShared)?
        .address
        .address;
    let folders: Vec<MailboxId> = MailboxRepository::new(&connection)
        .list_for_account(account)
        .await
        .map_err(store)?
        .into_iter()
        .filter(|mailbox| mailbox.role != MailboxRole::Trash && mcp.shares(&address, &mailbox.path))
        .map(|mailbox| mailbox.id)
        .collect();
    if folders.is_empty() {
        return Err(ProposalRefusal::NotShared);
    }
    Ok(folders)
}

async fn matches(
    database: &Store,
    account: AccountId,
    query: &str,
    folders: &[MailboxId],
) -> Result<(u64, Vec<MessageId>), ProposalRefusal> {
    let connection = database.read().await.map_err(store)?;
    postio_session::search::proposal_matches(&connection, account, query, folders, today())
        .await
        .ok_or_else(|| store("the search did not run"))
}

async fn waiting(database: &Store, id: ProposalId) -> Result<Proposal, ProposalRefusal> {
    let connection = database.read().await.map_err(store)?;
    ProposalRepository::new(&connection)
        .get(id)
        .await
        .map_err(store)?
        .filter(|proposal| proposal.state == ProposalState::Waiting)
        .ok_or(ProposalRefusal::Gone)
}

pub async fn propose(
    database: &Store,
    config: Option<&std::path::Path>,
    account: AccountId,
    query: &str,
) -> Result<Proposal, ProposalRefusal> {
    let folders = shared_folders_but_trash(database, config, account).await?;
    let (count, _) = matches(database, account, query, &folders).await?;
    let (connection, _permit) = database.interactive_write().await.map_err(store)?;
    let proposals = ProposalRepository::new(&connection);
    let id = proposals
        .propose(
            account,
            query,
            count,
            postio_ui::clock::now().timestamp(),
            WAITING_CAP,
        )
        .await
        .map_err(store)?
        .ok_or(ProposalRefusal::Full)?;
    proposals
        .get(id)
        .await
        .map_err(store)?
        .ok_or(ProposalRefusal::Gone)
}

pub async fn list(database: &Store) -> Vec<Proposal> {
    let read = async {
        let connection = database.read().await?;
        ProposalRepository::new(&connection).waiting().await
    };
    read.await
        .map_err(|error| tracing::warn!(%error, "could not read the proposals"))
        .unwrap_or_default()
}

pub async fn review(
    database: &Store,
    config: Option<&std::path::Path>,
    id: ProposalId,
) -> Result<ProposalReview, ProposalRefusal> {
    let proposal = waiting(database, id).await?;
    let folders = shared_folders_but_trash(database, config, proposal.account).await?;
    let connection = database.read().await.map_err(store)?;
    postio_session::search::proposal_review(&connection, proposal, &folders, today())
        .await
        .ok_or_else(|| store("the search did not run"))
}

pub async fn to_accept(
    database: &Store,
    config: Option<&std::path::Path>,
    id: ProposalId,
    expect: u64,
) -> Result<Vec<MessageId>, ProposalRefusal> {
    let proposal = waiting(database, id).await?;
    let folders = shared_folders_but_trash(database, config, proposal.account).await?;
    let (count, messages) = matches(database, proposal.account, &proposal.query, &folders).await?;
    if count != expect {
        return Err(ProposalRefusal::Moved { now: count });
    }
    Ok(messages)
}

pub async fn settle(
    database: &Store,
    id: ProposalId,
    state: ProposalState,
) -> Result<(), ProposalRefusal> {
    let (connection, _permit) = database.interactive_write().await.map_err(store)?;
    if ProposalRepository::new(&connection)
        .settle(id, state)
        .await
        .map_err(store)?
    {
        Ok(())
    } else {
        Err(ProposalRefusal::Gone)
    }
}
