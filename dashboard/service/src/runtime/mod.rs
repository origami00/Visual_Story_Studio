//! Windows loopback service. The private launcher supplies the bootstrap input.

mod control;
mod peer;
mod round;
mod verify;
mod windows;

#[cfg(test)]
mod tests;

use std::fs::File;
use std::future::{Future, IntoFuture};
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::Extension;
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tokio::sync::{Mutex, oneshot, watch};

use crate::collectors::{
    github::{self, Binding as GitHubBinding, GitHubHttps, GitHubView, Target as GitHubTarget},
    local::{self, CollectionResult, LocalAction, LocalBinding},
};
use crate::{DatabaseError, Environment, NewProject, RoundStore, StoreIdentity, api};
use windows::SecureRoot;
pub(crate) use windows::{check_collection_file, file_identity, pin_base, pin_executable};

pub use crate::api::ingest::AdapterOptions;
pub use crate::api::reports::ReportWriterOptions;
pub use control::{ControlCommand, read_control_command};
pub use round::{RoundAction, RoundRequest, report_round};

#[derive(Debug, thiserror::Error)]
pub enum PathError {
    #[error("the dashboard environment already has a running instance")]
    AlreadyRunning,
    #[error("dashboard path is outside its Windows trust boundary: {0}")]
    UnsafePath(&'static str),
    #[error("Windows path I/O failed: {0}")]
    Io(#[from] io::Error),
}

const IDENTITY_LIMIT: u64 = 4096;
const DRAIN_LIMIT: Duration = Duration::from_secs(5);

pub struct LaunchOptions {
    pub environment: Environment,
    pub project_id: Option<String>,
    pub bootstrap: [u8; 32],
}

#[derive(Debug, thiserror::Error)]
pub enum RuntimeError {
    #[error(transparent)]
    Path(#[from] PathError),
    #[error("the dashboard listen port is in use")]
    PortInUse,
    #[error("dashboard startup I/O failed: {0}")]
    Io(#[from] io::Error),
    #[error("dashboard identity record is invalid")]
    InvalidIdentityRecord,
    #[error("dashboard database has no trusted local identity record")]
    UnboundDatabase,
    #[error("initialized dashboard database is absent")]
    MissingDatabase,
    #[error("dashboard database sidecars require offline recovery")]
    RemainingSidecars,
    #[error("the configured project is absent or invalid")]
    InvalidProject,
    #[error("trusted event adapter does not match the configured project or credential scope")]
    InvalidAdapter,
    #[error("report writer does not match the launch project or credential scope")]
    InvalidReportWriter,
    #[error("Windows cryptographic randomness is unavailable")]
    RandomUnavailable,
    #[error("dashboard database lifecycle check failed: {0}")]
    Database(#[from] DatabaseError),
    #[error("dashboard storage read or close failed")]
    Storage(#[from] sqlx::Error),
    #[error("dashboard shutdown did not drain all connections in time")]
    DrainPending,
    #[error("dashboard did not verify the local authenticated connection")]
    Verification,
    #[error("dashboard authenticated readiness check failed: {0}")]
    Readiness(#[source] io::Error),
    #[error("dashboard service task ended unexpectedly")]
    ServiceTask,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReadyStatus {
    pub origin: String,
    pub environment: &'static str,
    pub instance_id: String,
    pub data_generation: String,
    pub project_id: Option<String>,
}

pub struct Runtime {
    listener: TcpListener,
    address: SocketAddrV4,
    identity: StoreIdentity,
    options: LaunchOptions,
    store: RoundStore,
    replay_reader: Option<RoundStore>,
    stream_reader: Option<RoundStore>,
    lease: Arc<Lease>,
    adapter: Option<AdapterOptions>,
    report_writer: Option<ReportWriterOptions>,
    browser: Option<Arc<api::browser::Browser>>,
}

struct Lease {
    _instance: File,
    _root: SecureRoot,
}

impl Runtime {
    /// Uses the current Windows user's Known Folder and the fixed environment port.
    pub async fn start(options: LaunchOptions) -> Result<Self, RuntimeError> {
        let base = windows::local_app_data()?;
        let port = port_for_environment(options.environment);
        Self::start_in(&base, options, port).await
    }

    async fn start_in(
        base: &Path,
        options: LaunchOptions,
        port: u16,
    ) -> Result<Self, RuntimeError> {
        if options
            .project_id
            .as_deref()
            .is_some_and(|p| !crate::store::is_uuid(p))
        {
            return Err(RuntimeError::InvalidProject);
        }
        let root = windows::prepare_root(base, options.environment)?;
        let files = StoreFiles::in_root(&root);
        files.inspect(&root)?;
        let instance = root.hold_instance()?;
        let state = files.inspect(&root)?;
        if options.project_id.is_some() && !state.database {
            return Err(RuntimeError::InvalidProject);
        }

        let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))
            .await
            .map_err(|error| {
                if error.kind() == io::ErrorKind::AddrInUse {
                    RuntimeError::PortInUse
                } else {
                    RuntimeError::Io(error)
                }
            })?;
        let SocketAddr::V4(address) = listener.local_addr()? else {
            return Err(RuntimeError::Verification);
        };

        let (identity, mut store) =
            open_bound_store(&root, &files, state, options.environment).await?;
        let mut replay_reader = None;
        let mut stream_reader = None;
        if let Some(project) = options.project_id.as_deref() {
            match store.observe_scope(project).await {
                Ok(Some(_)) => {}
                result => {
                    store.close().await?;
                    return Err(match result {
                        Err(error) => RuntimeError::Storage(error),
                        _ => RuntimeError::InvalidProject,
                    });
                }
            }
            match RoundStore::open_replay_readers(&files.database, &identity, project).await {
                Ok((snapshot, stream)) => {
                    replay_reader = Some(snapshot);
                    stream_reader = stream;
                }
                Err(_) => store.prepare_receipt_window(project).await,
            }
        }

        Ok(Self {
            listener,
            address,
            identity,
            options,
            store,
            replay_reader,
            stream_reader,
            adapter: None,
            report_writer: None,
            browser: None,
            lease: Arc::new(Lease {
                _instance: instance,
                _root: root,
            }),
        })
    }

    /// A trusted native launcher may attach one already registered writer.
    /// The event store rechecks its source and task assignment for every write.
    pub fn with_adapter(mut self, adapter: AdapterOptions) -> Result<Self, RuntimeError> {
        if self.options.project_id.as_deref() != Some(adapter.project_id.as_str())
            || adapter.source_id.trim().is_empty()
            || adapter.principal_id.trim().is_empty()
            || [
                &adapter.development_session_id,
                &adapter.agent_uuid,
                &adapter.agent_session_id,
                &adapter.task_uuid,
            ]
            .into_iter()
            .any(|id| !crate::store::is_uuid(id))
            || adapter.bearer == [0; 32]
            || adapter.csrf == [0; 32]
            || adapter.bearer == adapter.csrf
            || adapter.bearer == self.options.bootstrap
            || adapter.csrf == self.options.bootstrap
            || self.report_writer.as_ref().is_some_and(|writer| {
                [writer.bearer, writer.csrf]
                    .iter()
                    .any(|k| k == &adapter.bearer || k == &adapter.csrf)
            })
        {
            return Err(RuntimeError::InvalidAdapter);
        }
        self.adapter = Some(adapter);
        Ok(self)
    }

    /// The native issuer explicitly enables this separate, task-scoped writer.
    pub fn with_report_writer(mut self, writer: ReportWriterOptions) -> Result<Self, RuntimeError> {
        if self.options.project_id.as_deref() != Some(writer.binding.project_id.as_str())
            || !writer.binding.valid()
            || writer.bearer == writer.csrf
            || [writer.bearer, writer.csrf].iter().any(|k| {
                *k == [0; 32]
                    || *k == self.options.bootstrap
                    || self
                        .adapter
                        .as_ref()
                        .is_some_and(|a| *k == a.bearer || *k == a.csrf)
            })
        {
            return Err(RuntimeError::InvalidReportWriter);
        }
        self.report_writer = Some(writer);
        Ok(self)
    }

    /// Loads the fixed browser assets once from a trusted native resource path.
    pub fn with_browser(mut self, dist: &Path) -> Result<Self, RuntimeError> {
        if !dist.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Expected an absolute browser resource path.",
            )
            .into());
        }
        self.browser = Some(Arc::new(api::browser::Browser::load(dist)?));
        Ok(self)
    }

    /// Returns the native approval capability without exposing browser state.
    pub fn browser_approver(&self) -> impl Fn(&str) -> bool + Send + use<> {
        let browser = self.browser.clone();
        move |code| {
            browser
                .as_ref()
                .is_some_and(|browser| browser.approve(code))
        }
    }

    pub fn ready(&self) -> ReadyStatus {
        ReadyStatus {
            origin: format!("http://{}", self.address),
            environment: self.identity.environment.as_str(),
            instance_id: self.identity.instance_id.clone(),
            data_generation: self.identity.data_generation.clone(),
            project_id: self.options.project_id.clone(),
        }
    }

    /// Verifies the process that owns the exact loopback connection before
    /// exercising bootstrap. The launcher only receives non-secret readiness.
    pub async fn run_verified(
        self,
        shutdown: impl Future<Output = ()> + Send,
        announce: impl FnOnce(&ReadyStatus) -> io::Result<()> + Send,
    ) -> Result<(), RuntimeError> {
        let ready = self.ready();
        let address = self.address;
        let nonce = self.options.bootstrap;
        let (stop, wait) = oneshot::channel();
        let mut service = tokio::spawn(self.serve(async {
            let _ = wait.await;
        }));

        let verified =
            verify::authenticated_status(address, std::process::id(), &nonce, &ready).await;
        if let Err(error) = verified {
            let _ = stop.send(());
            let _ = service.await;
            return Err(RuntimeError::Readiness(error));
        }
        if let Err(error) = announce(&ready) {
            let _ = stop.send(());
            let _ = service.await;
            return Err(error.into());
        }

        tokio::select! {
            result = &mut service => result.map_err(|_| RuntimeError::ServiceTask)?,
            () = shutdown => {
                let _ = stop.send(());
                service.await.map_err(|_| RuntimeError::ServiceTask)?
            }
        }
    }

    /// Starts the authenticated adapter for a trusted native host.
    pub async fn serve(
        self,
        shutdown: impl Future<Output = ()> + Send + 'static,
    ) -> Result<(), RuntimeError> {
        let Self {
            listener,
            address,
            identity,
            options,
            store,
            replay_reader,
            stream_reader,
            lease,
            adapter,
            report_writer,
            browser,
        } = self;
        let store = Arc::new(Mutex::new(Some(store)));
        let replay_reader = replay_reader.map(|reader| Arc::new(Mutex::new(Some(reader))));
        let stream_reader = stream_reader.map(|reader| Arc::new(Mutex::new(Some(reader))));
        let (close_streams, closing) = watch::channel(false);
        let (app, event_writer) = api::router(
            api::RouterOptions {
                authority: address.to_string(),
                identity,
                project_id: options.project_id,
                bootstrap: options.bootstrap,
                adapter,
                report_writer,
                browser,
                closing,
            },
            Arc::clone(&store),
            replay_reader.clone(),
            stream_reader.clone(),
        );
        let app = app.layer(Extension(Arc::clone(&lease)));
        let (writer_stop, stop_writer) = oneshot::channel();
        let writer_lease = Arc::clone(&lease);
        let writer_task = tokio::spawn(async move {
            event_writer.run(stop_writer).await;
            drop(writer_lease);
        });
        let (begin_drain, drain_signal) = oneshot::channel();
        let draining = {
            let service = axum::serve(listener, app)
                .with_graceful_shutdown(async {
                    let _ = drain_signal.await;
                })
                .into_future();
            tokio::pin!(service);
            tokio::select! {
                result = &mut service => result.map_err(RuntimeError::Io),
                () = shutdown => {
                    close_streams.send_replace(true);
                    let _ = begin_drain.send(());
                    match tokio::time::timeout(DRAIN_LIMIT, &mut service).await {
                        Ok(result) => result.map_err(RuntimeError::Io),
                        Err(_) => Err(RuntimeError::DrainPending),
                    }
                }
            }
        };
        // Taking the slot prevents further DB access even if an HTTP connection
        // is still draining or the server returned an error. Keep the lease
        // throughout the explicit SQLite close in every branch.
        close_streams.send_replace(true);
        let _ = writer_stop.send(());
        let writer_finished = writer_task.await.map_err(|_| RuntimeError::ServiceTask);
        let stream = match stream_reader {
            Some(slot) => slot.lock().await.take(),
            None => None,
        };
        let reader = match replay_reader {
            Some(slot) => slot.lock().await.take(),
            None => None,
        };
        let writer = store.lock().await.take();
        let mut closed = Ok(());
        for database in [stream, reader, writer].into_iter().flatten() {
            let result = database.close().await.map_err(RuntimeError::Storage);
            closed = closed.and(result);
        }
        drop(lease);
        draining.and(writer_finished).and(closed)
    }
}

pub const fn port_for_environment(environment: Environment) -> u16 {
    match environment {
        Environment::Development => 4310,
        Environment::Staging => 4311,
        Environment::Production => 4312,
    }
}

struct StoreFiles {
    config: PathBuf,
    database: PathBuf,
}

struct FileState {
    config: bool,
    database: bool,
    sidecars: bool,
}

impl StoreFiles {
    fn in_root(root: &SecureRoot) -> Self {
        Self {
            config: root.config.join("identity.json"),
            database: root.data.join("dashboard.sqlite"),
        }
    }

    fn inspect(&self, root: &SecureRoot) -> Result<FileState, PathError> {
        let config = root.verify_file(&self.config)?;
        let database = root.verify_file(&self.database)?;
        let mut sidecars = false;
        for name in [
            "dashboard.sqlite-wal",
            "dashboard.sqlite-shm",
            "dashboard.sqlite-journal",
        ] {
            sidecars |= root.verify_file(&root.data.join(name))?;
        }
        Ok(FileState {
            config,
            database,
            sidecars,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum IdentityPhase {
    Initializing,
    Ready,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct IdentityRecord {
    version: u32,
    environment: String,
    instance_id: String,
    data_generation: String,
    phase: IdentityPhase,
}

impl IdentityRecord {
    fn fresh(environment: Environment) -> Result<Self, RuntimeError> {
        Ok(Self {
            version: 1,
            environment: environment.as_str().to_owned(),
            instance_id: random_uuid()?,
            data_generation: random_uuid()?,
            phase: IdentityPhase::Initializing,
        })
    }

    fn read(path: &Path) -> Result<Self, RuntimeError> {
        let mut bytes = Vec::new();
        File::open(path)?
            .take(IDENTITY_LIMIT + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > IDENTITY_LIMIT {
            return Err(RuntimeError::InvalidIdentityRecord);
        }
        serde_json::from_slice(&bytes).map_err(|_| RuntimeError::InvalidIdentityRecord)
    }

    fn bind(&self, environment: Environment) -> Result<StoreIdentity, RuntimeError> {
        if self.version != 1
            || self.environment != environment.as_str()
            || !crate::store::is_uuid(&self.instance_id)
            || !crate::store::is_uuid(&self.data_generation)
        {
            return Err(RuntimeError::InvalidIdentityRecord);
        }
        Ok(StoreIdentity {
            app_identity: format!("vss.dashboard.{}", environment.as_str()),
            environment,
            instance_id: self.instance_id.clone(),
            data_generation: self.data_generation.clone(),
        })
    }

    fn publish(&self, path: &Path, replacing_initial_record: bool) -> Result<(), RuntimeError> {
        let parent = path.parent().ok_or(RuntimeError::InvalidIdentityRecord)?;
        let mut staged = tempfile::NamedTempFile::new_in(parent)?;
        let serialized =
            serde_json::to_vec(self).map_err(|_| RuntimeError::InvalidIdentityRecord)?;
        staged.write_all(&serialized)?;
        staged.as_file().sync_all()?;
        if replacing_initial_record {
            staged.persist(path).map_err(|error| error.error)?;
        } else {
            staged
                .persist_noclobber(path)
                .map_err(|error| error.error)?;
        }
        Ok(())
    }
}

/// Run an operator collection against a previously initialized Dashboard environment.
/// The UI keeps its instance lease. Its stream polls SQLite for external commits.
pub async fn collect_local(
    environment: Environment,
    binding: &LocalBinding,
    action: LocalAction,
) -> CollectionResult<serde_json::Value> {
    let base = windows::local_app_data()?;
    collect_local_in(&base, environment, binding, action).await
}

async fn collect_local_in(
    base: &Path,
    environment: Environment,
    binding: &LocalBinding,
    action: LocalAction,
) -> CollectionResult<serde_json::Value> {
    let (_root, mut store) = open_collection_store(base, environment).await?;
    let result = local::execute(&mut store, binding, action).await;
    store.close().await?;
    result
}

#[derive(Debug, Serialize)]
pub struct StagingProjectRegistration {
    pub project_id: String,
    pub created: bool,
}

/// Register a project through the trusted local Staging store.
pub async fn register_staging_project(
    repository_id: &str,
    name: &str,
) -> CollectionResult<StagingProjectRegistration> {
    register_staging_project_in(&windows::local_app_data()?, repository_id, name).await
}

async fn register_staging_project_in(
    base: &Path,
    repository_id: &str,
    name: &str,
) -> CollectionResult<StagingProjectRegistration> {
    if !repository_id
        .parse::<u64>()
        .is_ok_and(|id| id > 0 && id.to_string() == repository_id)
        || name.is_empty()
        || name.trim() != name
        || name.chars().any(char::is_control)
    {
        return Err("Expected a canonical repository ID and a nonempty project name.".into());
    }
    let (_root, mut store) = open_collection_store(base, Environment::Staging).await?;
    let result: CollectionResult<_> = async {
        let project_id = random_uuid()?;
        let project = NewProject {
            project_id: &project_id,
            repository_id,
            name,
        };
        let Err(error) = store.register_project(project).await else {
            return Ok(StagingProjectRegistration {
                project_id,
                created: true,
            });
        };
        if !error
            .as_database_error()
            .is_some_and(|e| e.is_unique_violation())
        {
            return Err(error.into());
        }
        let Some((project_id, existing_name, archived_at)) =
            store.project_registration(repository_id).await?
        else {
            return Err(error.into());
        };
        if archived_at.is_some() || existing_name != name {
            return Err(
                "The repository already has a different or archived Staging project.".into(),
            );
        }
        if !crate::store::is_uuid(&project_id) {
            return Err("The registered Staging project has an invalid project identifier.".into());
        }
        Ok(StagingProjectRegistration {
            project_id,
            created: false,
        })
    }
    .await;
    store.close().await?;
    result
}

/// Register an observation target from the native operator's private input.
pub async fn register_github(
    environment: Environment,
    binding: &GitHubBinding,
    target: &GitHubTarget,
) -> github::SyncResult<()> {
    let (_root, mut store) =
        open_collection_store(&windows::local_app_data()?, environment).await?;
    let result = github::register(&mut store, binding, target).await;
    store.close().await?;
    result
}

/// Open the live environment for each pass so a resumed collector rechecks its identity.
pub async fn sync_github(
    environment: Environment,
    binding: &GitHubBinding,
    token: Option<String>,
) -> github::SyncResult<GitHubView> {
    let transport = GitHubHttps::new(token)?;
    let (_root, mut store) =
        open_collection_store(&windows::local_app_data()?, environment).await?;
    let result = github::sync_with(&mut store, binding, transport).await;
    store.close().await?;
    result
}

async fn open_collection_store(
    base: &Path,
    environment: Environment,
) -> CollectionResult<(SecureRoot, RoundStore)> {
    let root = windows::existing_root(base, environment)?;
    let files = StoreFiles::in_root(&root);
    let state = files.inspect(&root)?;
    if !state.config || !state.database {
        return Err(RuntimeError::MissingDatabase.into());
    }
    let record = IdentityRecord::read(&files.config)?;
    if record.phase != IdentityPhase::Ready {
        return Err(RuntimeError::InvalidIdentityRecord.into());
    }
    let identity = record.bind(environment)?;
    let store = RoundStore::open(&files.database, &identity).await?;
    Ok((root, store))
}

async fn open_bound_store(
    root: &SecureRoot,
    files: &StoreFiles,
    state: FileState,
    environment: Environment,
) -> Result<(StoreIdentity, RoundStore), RuntimeError> {
    if !state.config && (state.database || state.sidecars) {
        return Err(RuntimeError::UnboundDatabase);
    }
    if !state.database && state.sidecars {
        return Err(RuntimeError::RemainingSidecars);
    }
    let mut record = if state.config {
        IdentityRecord::read(&files.config)?
    } else {
        let record = IdentityRecord::fresh(environment)?;
        record.publish(&files.config, false)?;
        record
    };
    let identity = record.bind(environment)?;
    let store = if state.database {
        RoundStore::open(&files.database, &identity).await?
    } else if record.phase == IdentityPhase::Initializing {
        RoundStore::create(&files.database, &identity).await?
    } else {
        return Err(RuntimeError::MissingDatabase);
    };

    let finalized = (|| -> Result<(), RuntimeError> {
        files.inspect(root)?;
        if record.phase == IdentityPhase::Initializing {
            record.phase = IdentityPhase::Ready;
            record.publish(&files.config, true)?;
            if !root.verify_file(&files.config)? {
                return Err(RuntimeError::InvalidIdentityRecord);
            }
        }
        Ok(())
    })();
    if let Err(error) = finalized {
        store.close().await?;
        return Err(error);
    }
    Ok((identity, store))
}

fn random_uuid() -> Result<String, RuntimeError> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| RuntimeError::RandomUnavailable)?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let text = hex::encode(bytes);
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &text[..8],
        &text[8..12],
        &text[12..16],
        &text[16..20],
        &text[20..]
    ))
}
