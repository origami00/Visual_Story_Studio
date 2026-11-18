use sqlx::error::ErrorKind;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Connection, SqliteConnection};

fn assert_database_error(error: sqlx::Error, expected: ErrorKind) {
    let error = error
        .as_database_error()
        .unwrap_or_else(|| panic!("expected a database error, got {error:?}"));
    assert_eq!(error.kind(), expected, "{error}");
}

#[tokio::test]
async fn registry_ids_and_assignments_have_the_approved_scopes() -> sqlx::Result<()> {
    let options = SqliteConnectOptions::new()
        .in_memory(true)
        .foreign_keys(true);
    let mut connection = SqliteConnection::connect_with(&options).await?;

    sqlx::raw_sql(
        r#"
        CREATE TABLE project (
            project_id TEXT NOT NULL PRIMARY KEY
        );
        CREATE TABLE agent (
            agent_uuid TEXT NOT NULL PRIMARY KEY,
            agent_id TEXT NOT NULL UNIQUE
        );
        CREATE TABLE project_agent (
            project_id TEXT NOT NULL REFERENCES project(project_id),
            agent_uuid TEXT NOT NULL REFERENCES agent(agent_uuid),
            PRIMARY KEY (project_id, agent_uuid)
        );
        CREATE TABLE task (
            task_uuid TEXT NOT NULL PRIMARY KEY,
            project_id TEXT NOT NULL,
            task_id TEXT NOT NULL,
            agent_uuid TEXT NOT NULL,
            UNIQUE (project_id, task_id),
            UNIQUE (project_id, task_uuid),
            FOREIGN KEY (project_id, agent_uuid)
                REFERENCES project_agent(project_id, agent_uuid)
        );
        CREATE TABLE agent_session (
            session_id TEXT NOT NULL PRIMARY KEY,
            project_id TEXT NOT NULL,
            task_uuid TEXT NOT NULL,
            agent_uuid TEXT NOT NULL,
            FOREIGN KEY (project_id, agent_uuid)
                REFERENCES project_agent(project_id, agent_uuid),
            FOREIGN KEY (project_id, task_uuid)
                REFERENCES task(project_id, task_uuid)
        );

        INSERT INTO project VALUES ('p1'), ('p2');
        INSERT INTO agent VALUES ('agent-1', 'A01'), ('agent-2', 'A02');
        INSERT INTO project_agent VALUES ('p1', 'agent-1'), ('p2', 'agent-1'), ('p2', 'agent-2');
        INSERT INTO task VALUES ('task-1', 'p1', 'T01', 'agent-1'), ('task-2', 'p2', 'T01', 'agent-1');
        INSERT INTO agent_session VALUES ('s1', 'p1', 'task-1', 'agent-1'),
                                         ('s2', 'p2', 'task-2', 'agent-1');
        "#,
    )
    .execute(&mut connection)
    .await?;

    let duplicate_agent = sqlx::query("INSERT INTO agent VALUES ('agent-3', 'A01')")
        .execute(&mut connection)
        .await
        .expect_err("a different UUID must not allow a second A01");
    assert_database_error(duplicate_agent, ErrorKind::UniqueViolation);

    let duplicate_task = sqlx::query("INSERT INTO task VALUES ('task-3', 'p1', 'T01', 'agent-1')")
        .execute(&mut connection)
        .await
        .expect_err("the same project must reject a second T01");
    assert_database_error(duplicate_task, ErrorKind::UniqueViolation);

    let unassigned_task = sqlx::query("INSERT INTO task VALUES ('task-4', 'p1', 'T02', 'agent-2')")
        .execute(&mut connection)
        .await
        .expect_err("p1 must reject a task assigned to A02");
    assert_database_error(unassigned_task, ErrorKind::ForeignKeyViolation);

    let unassigned_session =
        sqlx::query("INSERT INTO agent_session VALUES ('s3', 'p1', 'task-1', 'agent-2')")
            .execute(&mut connection)
            .await
            .expect_err("p1 must reject a session assigned to A02");
    assert_database_error(unassigned_session, ErrorKind::ForeignKeyViolation);

    let cross_project_session =
        sqlx::query("INSERT INTO agent_session VALUES ('s4', 'p1', 'task-2', 'agent-1')")
            .execute(&mut connection)
            .await
            .expect_err("p1 must reject a session referencing the p2 task UUID");
    assert_database_error(cross_project_session, ErrorKind::ForeignKeyViolation);

    let counts: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT
            (SELECT COUNT(*) FROM agent),
            (SELECT COUNT(*) FROM project_agent),
            (SELECT COUNT(*) FROM task),
            (SELECT COUNT(*) FROM agent_session)",
    )
    .fetch_one(&mut connection)
    .await?;
    assert_eq!(counts, (2, 3, 2, 2));

    Ok(())
}
