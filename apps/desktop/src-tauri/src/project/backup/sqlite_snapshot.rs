use rusqlite::{Connection, backup::Backup, backup::StepResult};

pub(super) const FAILED: &str = "备份未完成，请保留未完成目录和原项目；已有文件未被覆盖。";

/// The caller owns the source read transaction and a newly reserved destination.
pub(super) fn copy(
    source: &Connection,
    destination: &mut Connection,
    check: impl Fn() -> Result<(), String>,
) -> Result<(), String> {
    let backup = Backup::new(source, destination).map_err(|_| FAILED)?;
    loop {
        check()?;
        match backup.step(256).map_err(|_| FAILED)? {
            StepResult::Done => return Ok(()),
            StepResult::More => {}
            _ => return Err("数据库忙，备份未完成；请稍后重新创建备份。".into()),
        }
    }
}
