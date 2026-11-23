//! Explicit trusted registration. These methods do not infer registration from
//! event content or grant HTTP callers permission to register identities.

use sqlx::Connection;

use super::RoundStore;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InitialTaskStatus {
    Proposed,
    Ready,
}

impl InitialTaskStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Proposed => "proposed",
            Self::Ready => "ready",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventSourceKind {
    Agent,
    Operator,
}

impl EventSourceKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::Operator => "operator",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct NewProject<'a> {
    pub project_id: &'a str,
    pub repository_id: &'a str,
    pub name: &'a str,
}

#[derive(Debug, Clone, Copy)]
pub struct NewAgent<'a> {
    pub agent_uuid: &'a str,
    pub agent_id: &'a str,
    pub role: &'a str,
}

#[derive(Debug, Clone, Copy)]
pub struct NewTask<'a> {
    pub project_id: &'a str,
    pub task_uuid: &'a str,
    pub task_id: &'a str,
    pub title: &'a str,
    pub initial_status: InitialTaskStatus,
}

#[derive(Debug, Clone, Copy)]
pub struct NewDevelopmentSession<'a> {
    pub project_id: &'a str,
    pub session_id: &'a str,
    pub session_number: i64,
    pub initiator: &'a str,
}

#[derive(Debug, Clone, Copy)]
pub struct NewAgentSession<'a> {
    pub project_id: &'a str,
    pub agent_session_id: &'a str,
    pub agent_uuid: &'a str,
    pub development_session_id: &'a str,
    pub principal_id: &'a str,
}

#[derive(Debug, Clone, Copy)]
pub struct NewEventSource<'a> {
    pub project_id: &'a str,
    pub source_id: &'a str,
    pub principal_id: &'a str,
    pub source_kind: EventSourceKind,
}

impl RoundStore {
    pub async fn register_project(&mut self, project: NewProject<'_>) -> Result<(), sqlx::Error> {
        sqlx::query("INSERT INTO projects(project_id, repository_id, name) VALUES (?, ?, ?)")
            .bind(project.project_id)
            .bind(project.repository_id)
            .bind(project.name)
            .execute(&mut self.connection)
            .await?;
        Ok(())
    }

    pub(crate) async fn project_registration(
        &mut self,
        repository_id: &str,
    ) -> Result<Option<(String, String, Option<String>)>, sqlx::Error> {
        sqlx::query_as("SELECT project_id, name, archived_at FROM projects WHERE repository_id = ?")
            .bind(repository_id)
            .fetch_optional(&mut self.connection)
            .await
    }

    pub async fn register_agent(&mut self, agent: NewAgent<'_>) -> Result<(), sqlx::Error> {
        sqlx::query("INSERT INTO agents(agent_uuid, agent_id, role) VALUES (?, ?, ?)")
            .bind(agent.agent_uuid)
            .bind(agent.agent_id)
            .bind(agent.role)
            .execute(&mut self.connection)
            .await?;
        Ok(())
    }

    pub async fn assign_project_agent(
        &mut self,
        project_id: &str,
        agent_uuid: &str,
    ) -> Result<(), sqlx::Error> {
        sqlx::query("INSERT INTO project_agents(project_id, agent_uuid) VALUES (?, ?)")
            .bind(project_id)
            .bind(agent_uuid)
            .execute(&mut self.connection)
            .await?;
        Ok(())
    }

    /// The task and its version-zero projection commit together. Ready is an
    /// explicit trusted input; this method does not decide readiness from data.
    pub async fn register_task(&mut self, task: NewTask<'_>) -> Result<(), sqlx::Error> {
        let mut transaction = self.connection.begin().await?;
        sqlx::query("INSERT INTO development_tasks(project_id, task_uuid, task_id, title, initial_status) VALUES (?, ?, ?, ?, ?)")
            .bind(task.project_id)
            .bind(task.task_uuid)
            .bind(task.task_id)
            .bind(task.title)
            .bind(task.initial_status.as_str())
            .execute(&mut *transaction)
            .await?;
        sqlx::query("INSERT INTO task_projection(project_id, task_uuid, status, row_version, last_event_sequence) VALUES (?, ?, ?, 0, NULL)")
            .bind(task.project_id)
            .bind(task.task_uuid)
            .bind(task.initial_status.as_str())
            .execute(&mut *transaction)
            .await?;
        transaction.commit().await
    }

    pub async fn register_dependency(
        &mut self,
        project_id: &str,
        task_uuid: &str,
        depends_on_uuid: &str,
    ) -> Result<(), sqlx::Error> {
        sqlx::query("INSERT INTO task_dependencies(project_id, task_uuid, depends_on_uuid) VALUES (?, ?, ?)")
            .bind(project_id)
            .bind(task_uuid)
            .bind(depends_on_uuid)
            .execute(&mut self.connection)
            .await?;
        Ok(())
    }

    pub async fn register_development_session(
        &mut self,
        session: NewDevelopmentSession<'_>,
    ) -> Result<(), sqlx::Error> {
        sqlx::query("INSERT INTO development_sessions(project_id, session_id, session_number, initiator) VALUES (?, ?, ?, ?)")
            .bind(session.project_id)
            .bind(session.session_id)
            .bind(session.session_number)
            .bind(session.initiator)
            .execute(&mut self.connection)
            .await?;
        Ok(())
    }

    pub async fn assign_development_session_task(
        &mut self,
        project_id: &str,
        development_session_id: &str,
        task_uuid: &str,
    ) -> Result<(), sqlx::Error> {
        sqlx::query("INSERT INTO development_session_tasks(project_id, development_session_id, task_uuid) VALUES (?, ?, ?)")
            .bind(project_id)
            .bind(development_session_id)
            .bind(task_uuid)
            .execute(&mut self.connection)
            .await?;
        Ok(())
    }

    pub async fn register_agent_session(
        &mut self,
        session: NewAgentSession<'_>,
    ) -> Result<(), sqlx::Error> {
        sqlx::query("INSERT INTO agent_sessions(project_id, agent_session_id, agent_uuid, development_session_id, principal_id) VALUES (?, ?, ?, ?, ?)")
            .bind(session.project_id)
            .bind(session.agent_session_id)
            .bind(session.agent_uuid)
            .bind(session.development_session_id)
            .bind(session.principal_id)
            .execute(&mut self.connection)
            .await?;
        Ok(())
    }

    pub async fn assign_agent_session_task(
        &mut self,
        project_id: &str,
        agent_session_id: &str,
        development_session_id: &str,
        task_uuid: &str,
    ) -> Result<(), sqlx::Error> {
        sqlx::query("INSERT INTO agent_session_tasks(project_id, agent_session_id, development_session_id, task_uuid) VALUES (?, ?, ?, ?)")
            .bind(project_id)
            .bind(agent_session_id)
            .bind(development_session_id)
            .bind(task_uuid)
            .execute(&mut self.connection)
            .await?;
        Ok(())
    }

    pub async fn register_event_source(
        &mut self,
        source: NewEventSource<'_>,
    ) -> Result<(), sqlx::Error> {
        sqlx::query("INSERT INTO event_sources(project_id, source_id, principal_id, source_kind) VALUES (?, ?, ?, ?)")
            .bind(source.project_id)
            .bind(source.source_id)
            .bind(source.principal_id)
            .bind(source.source_kind.as_str())
            .execute(&mut self.connection)
            .await?;
        Ok(())
    }

    pub async fn revoke_event_source(
        &mut self,
        project_id: &str,
        source_id: &str,
    ) -> Result<(), sqlx::Error> {
        let result = sqlx::query(
            "UPDATE event_sources SET enabled = 0 WHERE project_id = ? AND source_id = ?",
        )
        .bind(project_id)
        .bind(source_id)
        .execute(&mut self.connection)
        .await?;
        if result.rows_affected() == 0 {
            return Err(sqlx::Error::RowNotFound);
        }
        Ok(())
    }
}
