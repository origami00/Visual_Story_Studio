use super::{CheckFact, CiState, MAX_SAFE_ID, PrFact, Sample, SyncIssue, Target};
use serde::{Deserialize, de::DeserializeOwned};
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::time::{Duration, Instant, UNIX_EPOCH};

pub(super) const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
const MAX_LINK_BYTES: usize = 8 * 1024;
const MAX_WINDOW: Duration = Duration::from_secs(30);
const PER_PAGE: usize = 100;
const MAX_CHECK_PAGES: usize = 4;
const MAX_REQUIREMENTS: usize = 100;
const RATE_FALLBACK_SECONDS: i64 = 60;
// The largest epoch supported by the client. Beyond it, suppress automatic
// retries for the lifetime of the current registration.
const MAX_RETRY_EPOCH: i64 = 8_640_000_000_000;
const FOUNDATION_CONTEXT: &str = "validate-foundation";
const ACTIONS_APP_ID: u64 = 15368;
const VSS_REPOSITORY: &str = "origami00/Visual_Story_Studio";

/// An injected GitHub REST client. Every GET is relative to the fixed GitHub API
/// origin and uses the configured API version. Implementations must disable
/// redirects, bound each complete GET, and cap the body while reading it.
pub trait ReadTransport {
    fn get(&mut self, path: &str) -> Result<HttpReply, SyncIssue>;
}

pub struct HttpReply {
    pub status: u16,
    pub body: Vec<u8>,
    pub link: Option<String>,
    pub retry_after: Option<String>,
    pub rate_remaining: Option<String>,
    pub rate_reset: Option<String>,
}

/// Observe ruleset-required check runs for the exact head of a registered PR.
/// The CI result covers required check runs visible via REST and is separate
/// from GitHub mergeability, classic branch protection and legacy commit statuses.
pub fn observe(client: &mut impl ReadTransport, target: &Target, number: u64, now: i64) -> Sample {
    let mut sample = Sample {
        pr: None,
        ci: CiState::Unknown,
        checks: Vec::new(),
        issue: None,
        retry_not_before: None,
    };
    if !valid_target(target) || number == 0 || !(0..MAX_RETRY_EPOCH).contains(&now) {
        sample.issue = Some(SyncIssue::Protocol);
        return sample;
    }
    let mut reader = Reader {
        client,
        now,
        started: Instant::now(),
        retry_not_before: None,
    };
    if let Err(issue) = reader.observe(target, number, &mut sample) {
        sample.issue = Some(issue);
    }
    sample.retry_not_before = reader.retry_not_before;
    sample
}

struct Reader<'a, T> {
    client: &'a mut T,
    now: i64,
    started: Instant,
    retry_not_before: Option<i64>,
}

impl<T: ReadTransport> Reader<'_, T> {
    fn observe(
        &mut self,
        target: &Target,
        number: u64,
        sample: &mut Sample,
    ) -> Result<(), SyncIssue> {
        let repo = format!("/repos/{}", target.repository);
        let pull_path = format!("{repo}/pulls/{number}");
        let first = self.read_pr(&pull_path, number)?;
        if !first.matches_target(target) {
            return Err(SyncIssue::Protocol);
        }
        sample.pr = Some(first.fact(target));

        let branch = encode_segment(&target.base_branch);
        let (rules, next) = self.get::<Vec<Rule>>(&format!("{repo}/rules/branches/{branch}"))?;
        if next {
            return Err(SyncIssue::Incomplete);
        }
        let requirements = requirements(rules, &target.repository)?;
        let runs = self.read_check_runs(&repo, &first.head.sha)?;

        // Publish check facts only after the second PR GET confirms their scope.
        let last = self.read_pr(&pull_path, number)?;
        if !last.matches_target(target) {
            sample.pr = None;
            return Err(SyncIssue::HeadChanged);
        }
        sample.pr = Some(last.fact(target));
        if first.head.sha != last.head.sha || first.base.sha != last.base.sha {
            return Err(SyncIssue::HeadChanged);
        }
        evaluate(requirements, runs, &first.head.sha, sample)
    }

    fn read_pr(&mut self, path: &str, number: u64) -> Result<Pull, SyncIssue> {
        let (pr, next) = self.get::<Pull>(path)?;
        if next
            || pr.number != number
            || !valid_sha(&pr.head.sha)
            || !valid_sha(&pr.base.sha)
            || !valid_utc(&pr.updated_at)
            || pr.state().is_none()
        {
            return Err(SyncIssue::Protocol);
        }
        Ok(pr)
    }

    fn read_check_runs(&mut self, repo: &str, head: &str) -> Result<Vec<CheckRun>, SyncIssue> {
        let mut runs = Vec::new();
        let mut ids = HashSet::new();
        let mut total = None;
        for page in 1..=MAX_CHECK_PAGES {
            // Request all attempts so older and newer runs cannot be silently
            // conflated. Link indicates continuation only; the URL is ignored.
            let path = format!(
                "{repo}/commits/{head}/check-runs?filter=all&per_page={PER_PAGE}&page={page}"
            );
            let (body, next) = self.get::<CheckPage>(&path)?;
            if body.total_count > PER_PAGE * MAX_CHECK_PAGES {
                return Err(SyncIssue::Incomplete);
            }
            let expected = *total.get_or_insert(body.total_count);
            if body.total_count != expected
                || body.check_runs.len() != expected.saturating_sub(runs.len()).min(PER_PAGE)
            {
                return Err(SyncIssue::Incomplete);
            }
            for run in body.check_runs {
                if run.id == 0 || !valid_sha(&run.head_sha) || !ids.insert(run.id) {
                    return Err(SyncIssue::Incomplete);
                }
                runs.push(run);
            }
            match (next, runs.len() < expected) {
                (false, false) => return Ok(runs),
                (true, true) => (),
                _ => return Err(SyncIssue::Incomplete),
            }
        }
        Err(SyncIssue::Incomplete)
    }

    fn get<B: DeserializeOwned>(&mut self, path: &str) -> Result<(B, bool), SyncIssue> {
        if self.retry_not_before.is_some() {
            return Err(SyncIssue::RateLimited);
        }
        if self.started.elapsed() >= MAX_WINDOW {
            return Err(SyncIssue::Offline);
        }
        let result = self.client.get(path);
        let received_at = self
            .now
            .saturating_add(self.started.elapsed().as_secs() as i64);
        let reply = match result {
            Ok(reply) => reply,
            Err(SyncIssue::RateLimited) => {
                self.retry_not_before = Some(
                    received_at
                        .saturating_add(RATE_FALLBACK_SECONDS)
                        .min(MAX_RETRY_EPOCH),
                );
                return Err(SyncIssue::RateLimited);
            }
            Err(issue) => return Err(issue),
        };

        let exhausted = decimal(reply.rate_remaining.as_deref()) == Some(0);
        let retry_at = retry_at(&reply, received_at, exhausted);
        if reply.status != 200 {
            let issue = response_issue(&reply, exhausted);
            self.retry_not_before = match issue {
                SyncIssue::RateLimited => Some(
                    retry_at.unwrap_or(
                        received_at
                            .saturating_add(RATE_FALLBACK_SECONDS)
                            .min(MAX_RETRY_EPOCH),
                    ),
                ),
                SyncIssue::Offline => retry_at,
                _ => None,
            };
            return Err(issue);
        }
        if exhausted {
            self.retry_not_before = Some(
                retry_at.unwrap_or(
                    received_at
                        .saturating_add(RATE_FALLBACK_SECONDS)
                        .min(MAX_RETRY_EPOCH),
                ),
            );
        }
        if self.started.elapsed() >= MAX_WINDOW {
            return Err(SyncIssue::Offline);
        }
        if reply.body.len() > MAX_BODY_BYTES {
            return Err(SyncIssue::Incomplete);
        }
        let next = has_next(reply.link.as_deref())?;
        let body = serde_json::from_slice(&reply.body).map_err(|_| SyncIssue::Protocol)?;
        Ok((body, next))
    }
}

fn valid_target(target: &Target) -> bool {
    let Some((owner, repo)) = target.repository.split_once('/') else {
        return false;
    };
    let branch = &target.base_branch;
    target.repository_id != 0
        && (1..=39).contains(&owner.len())
        && owner
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && (1..=100).contains(&repo.len())
        && !matches!(repo, "." | "..")
        && repo
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        && (1..=255).contains(&branch.len())
        && branch != "@"
        && !branch.ends_with('.')
        && !branch.contains("..")
        && !branch.contains("@{")
        && branch
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.') && !part.ends_with(".lock"))
        && branch
            .bytes()
            .all(|b| !b.is_ascii_control() && !b" ~^:?*[\\".contains(&b))
}

fn encode_segment(value: &str) -> String {
    let mut encoded = String::new();
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(b));
        } else {
            write!(encoded, "%{b:02X}").expect("writing to a String succeeds");
        }
    }
    encoded
}

fn valid_sha(value: &str) -> bool {
    value.len() == 40
        && value.bytes().any(|b| b != b'0')
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn valid_utc(value: &str) -> bool {
    if value.len() != 20
        || !value.bytes().enumerate().all(|(index, byte)| match index {
            4 | 7 => byte == b'-',
            10 => byte == b'T',
            13 | 16 => byte == b':',
            19 => byte == b'Z',
            _ => byte.is_ascii_digit(),
        })
    {
        return false;
    }
    let part = |start: usize, end: usize| value[start..end].parse::<u32>().unwrap_or_default();
    let year = part(0, 4);
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match part(5, 7) {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => 28 + u32::from(leap),
        _ => 0,
    };
    year > 0
        && (1..=days).contains(&part(8, 10))
        && part(11, 13) <= 23
        && part(14, 16) <= 59
        && part(17, 19) <= 59
}

#[derive(Deserialize)]
struct Pull {
    number: u64,
    state: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    merged: bool,
    updated_at: String,
    base: Base,
    head: Head,
}

#[derive(Deserialize)]
struct Base {
    #[serde(rename = "ref")]
    branch: String,
    sha: String,
    repo: Repository,
}

#[derive(Deserialize)]
struct Repository {
    id: u64,
    full_name: String,
}

#[derive(Deserialize)]
struct Head {
    sha: String,
}

impl Pull {
    fn state(&self) -> Option<&'static str> {
        match (self.state.as_str(), self.draft, self.merged) {
            ("open", true, false) => Some("draft"),
            ("open", false, false) => Some("open"),
            ("closed", _, true) => Some("merged"),
            ("closed", _, false) => Some("closed"),
            _ => None,
        }
    }

    fn matches_target(&self, target: &Target) -> bool {
        self.base.repo.id == target.repository_id
            && self
                .base
                .repo
                .full_name
                .eq_ignore_ascii_case(&target.repository)
            && self.base.branch == target.base_branch
    }

    fn fact(&self, target: &Target) -> PrFact {
        PrFact {
            head_sha: self.head.sha.clone(),
            base_branch: target.base_branch.clone(),
            state: self
                .state()
                .expect("validated prior to projection")
                .to_owned(),
            updated_at: self.updated_at.clone(),
        }
    }
}

#[derive(Deserialize)]
struct Rule {
    #[serde(rename = "type")]
    kind: String,
    parameters: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct RequiredStatusChecks {
    required_status_checks: Vec<RequiredContext>,
}

#[derive(Deserialize)]
struct RequiredContext {
    context: String,
    integration_id: Option<i64>,
}

fn requirements(rules: Vec<Rule>, repository: &str) -> Result<BTreeMap<String, u64>, SyncIssue> {
    let is_vss = repository.eq_ignore_ascii_case(VSS_REPOSITORY);
    let mut required = BTreeMap::new();
    for rule in rules {
        match rule.kind.as_str() {
            "required_status_checks" => {
                let checks: RequiredStatusChecks =
                    serde_json::from_value(rule.parameters.ok_or(SyncIssue::Protocol)?)
                        .map_err(|_| SyncIssue::Protocol)?;
                for item in checks.required_status_checks {
                    if item.context.is_empty()
                        || item.context.len() > 256
                        || item.context.trim() != item.context
                        || item.context.chars().any(char::is_control)
                    {
                        return Err(SyncIssue::Protocol);
                    }
                    // Unpinned checks may also be satisfied by legacy commit statuses.
                    // The VSS baseline pin is independent of the remote integration field.
                    let pin = item.integration_id.and_then(|id| u64::try_from(id).ok());
                    let app = if is_vss && item.context == FOUNDATION_CONTEXT {
                        if pin.is_some_and(|id| id != 0 && id != ACTIONS_APP_ID) {
                            return Err(SyncIssue::Incomplete);
                        }
                        ACTIONS_APP_ID
                    } else {
                        pin.filter(|id| (1..=MAX_SAFE_ID).contains(id))
                            .ok_or(SyncIssue::Incomplete)?
                    };
                    if required
                        .insert(item.context, app)
                        .is_some_and(|previous| previous != app)
                        || required.len() > MAX_REQUIREMENTS
                    {
                        return Err(SyncIssue::Incomplete);
                    }
                }
            }
            // Rules unrelated to evaluating check runs can coexist with this observation.
            "creation"
            | "update"
            | "deletion"
            | "required_linear_history"
            | "merge_queue"
            | "required_signatures"
            | "pull_request"
            | "non_fast_forward"
            | "commit_message_pattern"
            | "commit_author_email_pattern"
            | "committer_email_pattern"
            | "branch_name_pattern"
            | "tag_name_pattern"
            | "file_path_restriction"
            | "max_file_path_length"
            | "file_extension_restriction"
            | "max_file_size" => (),
            // Required workflows, deployments, scanners, and unsupported rule types
            // are not represented by this check-run observation.
            _ => return Err(SyncIssue::Incomplete),
        }
    }
    if required.is_empty() || (is_vss && !required.contains_key(FOUNDATION_CONTEXT)) {
        return Err(SyncIssue::Incomplete);
    }
    Ok(required)
}

#[derive(Deserialize)]
struct CheckPage {
    total_count: usize,
    check_runs: Vec<CheckRun>,
}

#[derive(Deserialize)]
struct CheckRun {
    id: u64,
    name: String,
    head_sha: String,
    status: String,
    conclusion: Option<String>,
    app: Option<App>,
}

#[derive(Deserialize)]
struct App {
    id: u64,
}

impl CheckRun {
    fn state(&self) -> CiState {
        match (self.status.as_str(), self.conclusion.as_deref()) {
            ("completed", Some("success")) => CiState::Success,
            (
                "completed",
                Some(
                    "action_required" | "cancelled" | "failure" | "stale" | "startup_failure"
                    | "timed_out",
                ),
            ) => CiState::Failure,
            ("queued" | "in_progress" | "pending" | "requested" | "waiting", None) => {
                CiState::Pending
            }
            // For example, neutral and skipped are not positive execution evidence.
            _ => CiState::Unknown,
        }
    }
}

fn evaluate(
    requirements: BTreeMap<String, u64>,
    runs: Vec<CheckRun>,
    head: &str,
    sample: &mut Sample,
) -> Result<(), SyncIssue> {
    let mut incomplete = false;
    let mut failed = false;
    let mut pending = false;
    for (name, app) in requirements {
        let mut candidates = runs.iter().filter(|run| {
            run.head_sha == head
                && run.name == name
                && run.app.as_ref().is_some_and(|source| source.id == app)
        });
        let Some(first) = candidates.next() else {
            incomplete = true;
            continue;
        };
        let state = if candidates.next().is_some() {
            // Repeated names under one app can be separate jobs or re-runs.
            // Without an unambiguous identity, even repeated successes are unknown.
            CiState::Unknown
        } else {
            first.state()
        };
        incomplete |= matches!(state, CiState::Unknown);
        failed |= matches!(state, CiState::Failure);
        pending |= matches!(state, CiState::Pending);
        sample.checks.push(CheckFact {
            name,
            app_id: Some(app),
            state,
        });
    }
    if incomplete {
        return Err(SyncIssue::Incomplete);
    }
    sample.ci = if failed {
        CiState::Failure
    } else if pending {
        CiState::Pending
    } else {
        CiState::Success
    };
    Ok(())
}

fn has_next(link: Option<&str>) -> Result<bool, SyncIssue> {
    let Some(link) = link else { return Ok(false) };
    if link.len() > MAX_LINK_BYTES || link.bytes().any(|b| b.is_ascii_control() && b != b'\t') {
        return Err(SyncIssue::Protocol);
    }
    let mut rest = link.trim();
    let mut next = false;
    loop {
        // GitHub emits simple link values in the form <URI>; rel="next".
        // Split after the closing bracket so commas inside the URL are ignored.
        let (_, tail) = rest
            .strip_prefix('<')
            .and_then(|rest| rest.split_once('>'))
            .ok_or(SyncIssue::Protocol)?;
        let (relation, remaining) = tail.split_once(',').unwrap_or((tail, ""));
        match relation.trim() {
            "; rel=\"next\"" if !next => next = true,
            "; rel=\"prev\"" | "; rel=\"first\"" | "; rel=\"last\"" => (),
            _ => return Err(SyncIssue::Protocol),
        }
        if remaining.trim().is_empty() {
            return Ok(next);
        }
        rest = remaining.trim_start();
    }
}

fn response_issue(reply: &HttpReply, exhausted: bool) -> SyncIssue {
    match reply.status {
        429 => SyncIssue::RateLimited,
        403 if exhausted || reply.retry_after.is_some() || rate_error_message(&reply.body) => {
            SyncIssue::RateLimited
        }
        401 | 403 => SyncIssue::Forbidden,
        404 | 410 => SyncIssue::NotFound,
        408 | 500..=599 => SyncIssue::Offline,
        // GitHub redirects on resource moves. A new destination requires trusted registration.
        _ => SyncIssue::Protocol,
    }
}

fn rate_error_message(body: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Message<'a> {
        message: &'a str,
    }
    body.len() <= MAX_BODY_BYTES
        && serde_json::from_slice::<Message>(body).is_ok_and(|msg| {
            let message = msg.message.to_ascii_lowercase();
            message.contains("secondary rate limit")
                || message.starts_with("api rate limit exceeded")
        })
}

fn decimal(header: Option<&str>) -> Option<i64> {
    let value = header?.trim();
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(value.bytes().fold(0_i64, |accumulator, byte| {
        accumulator
            .saturating_mul(10)
            .saturating_add(i64::from(byte - b'0'))
    }))
}

fn retry_at(reply: &HttpReply, received_at: i64, exhausted: bool) -> Option<i64> {
    let retry = retry_after(reply.retry_after.as_deref(), received_at);
    // Reset is authoritative when the primary limit is exhausted. Also use it
    // for a 429 that omitted the remaining header.
    let remaining_missing = reply.rate_remaining.is_none();
    let reset = if exhausted || (reply.status == 429 && remaining_missing) {
        decimal(reply.rate_reset.as_deref()).filter(|&at| at > received_at)
    } else {
        None
    };
    retry.max(reset).map(|at| at.min(MAX_RETRY_EPOCH))
}

fn retry_after(header: Option<&str>, now: i64) -> Option<i64> {
    if let Some(seconds) = decimal(header) {
        return Some(now.saturating_add(seconds.max(1)));
    }
    let at = httpdate::parse_http_date(header?.trim())
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_secs();
    i64::try_from(at).ok().filter(|&at| at > now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::collections::VecDeque;

    const HEAD: &str = "0123456789abcdef0123456789abcdef01234567";
    const NEW_HEAD: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const BASE: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const NUMBER: u64 = 42;
    const PR: &str = "/repos/origami00/Visual_Story_Studio/pulls/42";
    const RULES: &str = "/repos/origami00/Visual_Story_Studio/rules/branches/main";
    const NOW: i64 = 1_790_000_000;

    struct Fixture(VecDeque<(String, Result<HttpReply, SyncIssue>)>);

    impl ReadTransport for Fixture {
        fn get(&mut self, path: &str) -> Result<HttpReply, SyncIssue> {
            let (expected, reply) = self.0.pop_front().expect("unexpected request");
            assert_eq!(path, expected);
            reply
        }
    }

    fn target() -> Target {
        Target {
            repository: VSS_REPOSITORY.into(),
            repository_id: 100,
            base_branch: "main".into(),
            interval_seconds: 60,
        }
    }

    fn pr(head: &str, base_sha: &str, branch: &str) -> Value {
        json!({
            "number": NUMBER,
            "state": "open",
            "draft": false,
            "merged": false,
            "updated_at": "2026-11-18T03:11:19Z",
            "head": { "sha": head },
            "base": {
                "ref": branch, "sha": base_sha,
                "repo": { "id": 100, "full_name": VSS_REPOSITORY }
            }
        })
    }

    fn rules(contexts: &[(&str, Option<u64>)]) -> Value {
        json!([
            { "type": "pull_request" },
            { "type": "required_status_checks", "parameters": {
                "required_status_checks": contexts.iter().map(|(name, app)| {
                    json!({ "context": name, "integration_id": app })
                }).collect::<Vec<_>>()
            } }
        ])
    }

    fn run(id: u64, name: &str, head: &str, app: u64, status: &str, result: Option<&str>) -> Value {
        json!({
            "id": id, "name": name, "head_sha": head, "app": { "id": app },
            "status": status, "conclusion": result,
        })
    }

    fn check_path(page: usize) -> String {
        format!(
            "/repos/{VSS_REPOSITORY}/commits/{HEAD}/check-runs?filter=all&per_page=100&page={page}"
        )
    }

    fn response(status: u16, body: Value) -> HttpReply {
        HttpReply {
            status,
            body: serde_json::to_vec(&body).unwrap(),
            link: None,
            retry_after: None,
            rate_remaining: None,
            rate_reset: None,
        }
    }

    fn page(total: usize, runs: Vec<Value>) -> HttpReply {
        response(200, json!({ "total_count": total, "check_runs": runs }))
    }

    fn collect(requests: Vec<(String, Result<HttpReply, SyncIssue>)>, target: &Target) -> Sample {
        let mut fixture = Fixture(requests.into());
        let sample = observe(&mut fixture, target, NUMBER, NOW);
        assert!(fixture.0.is_empty());
        sample
    }

    fn required_foundation() -> Value {
        rules(&[(FOUNDATION_CONTEXT, Some(ACTIONS_APP_ID))])
    }

    fn initial_requests(repo_rules: Value) -> Vec<(String, Result<HttpReply, SyncIssue>)> {
        vec![
            (PR.into(), Ok(response(200, pr(HEAD, BASE, "main")))),
            (RULES.into(), Ok(response(200, repo_rules))),
        ]
    }

    #[test]
    fn protects_the_current_head_and_base_on_final_read() {
        for (new_head, new_base, branch, seen_head) in [
            (NEW_HEAD, BASE, "main", Some(NEW_HEAD)),
            (HEAD, NEW_HEAD, "main", Some(HEAD)),
            (HEAD, BASE, "elsewhere", None),
        ] {
            let mut requests = initial_requests(required_foundation());
            requests.extend([
                (
                    check_path(1),
                    Ok(page(
                        1,
                        vec![run(
                            1,
                            FOUNDATION_CONTEXT,
                            HEAD,
                            ACTIONS_APP_ID,
                            "completed",
                            Some("success"),
                        )],
                    )),
                ),
                (PR.into(), Ok(response(200, pr(new_head, new_base, branch)))),
            ]);
            let sample = collect(requests, &target());
            assert!(matches!(sample.issue, Some(SyncIssue::HeadChanged)));
            assert!(matches!(sample.ci, CiState::Unknown));
            assert!(sample.checks.is_empty());
            assert_eq!(sample.pr.as_ref().map(|pr| pr.head_sha.as_str()), seen_head);
        }
    }

    #[test]
    fn requires_all_pinned_contexts_over_bounded_pages() {
        let mut requests = initial_requests(rules(&[
            (FOUNDATION_CONTEXT, Some(ACTIONS_APP_ID)),
            ("extra-required", Some(555)),
        ]));
        let mut first = vec![run(
            1,
            FOUNDATION_CONTEXT,
            HEAD,
            ACTIONS_APP_ID,
            "completed",
            Some("success"),
        )];
        first.extend((2..=100).map(|id| {
            run(
                id,
                "unrelated",
                HEAD,
                ACTIONS_APP_ID,
                "completed",
                Some("success"),
            )
        }));
        let mut first_page = page(101, first);
        first_page.link =
            Some("<https://malicious.invalid/a,b?secret=discard>; rel=\"next\"".into());
        requests.extend([
            (check_path(1), Ok(first_page)),
            (
                check_path(2),
                Ok(page(
                    101,
                    vec![run(
                        101,
                        "extra-required",
                        HEAD,
                        555,
                        "completed",
                        Some("success"),
                    )],
                )),
            ),
            (PR.into(), Ok(response(200, pr(HEAD, BASE, "main")))),
        ]);
        let sample = collect(requests, &target());
        assert!(matches!(sample.ci, CiState::Success));
        assert!(sample.issue.is_none());
        assert_eq!(sample.checks.len(), 2);
        assert_eq!(sample.checks[0].name, "extra-required");
        assert_eq!(sample.checks[1].name, FOUNDATION_CONTEXT);
    }

    #[test]
    fn duplicate_attempt_across_pages_cannot_promote_older_success() {
        let mut requests = initial_requests(required_foundation());
        let mut first = vec![run(
            1,
            FOUNDATION_CONTEXT,
            HEAD,
            ACTIONS_APP_ID,
            "completed",
            Some("success"),
        )];
        first.extend((2..=100).map(|id| {
            run(
                id,
                "unrelated",
                HEAD,
                ACTIONS_APP_ID,
                "completed",
                Some("success"),
            )
        }));
        let mut first_page = page(101, first);
        first_page.link = Some("<https://api.github.com/irrelevant?page=2>; rel=\"next\"".into());
        requests.extend([
            (check_path(1), Ok(first_page)),
            (
                check_path(2),
                Ok(page(
                    101,
                    vec![run(
                        101,
                        FOUNDATION_CONTEXT,
                        HEAD,
                        ACTIONS_APP_ID,
                        "queued",
                        None,
                    )],
                )),
            ),
            (PR.into(), Ok(response(200, pr(HEAD, BASE, "main")))),
        ]);
        let sample = collect(requests, &target());
        assert!(matches!(sample.ci, CiState::Unknown));
        assert!(matches!(sample.issue, Some(SyncIssue::Incomplete)));
        assert!(matches!(sample.checks[0].state, CiState::Unknown));
    }

    #[test]
    fn rejects_an_incomplete_or_excessive_check_page() {
        for total in [101, 401] {
            let mut requests = initial_requests(required_foundation());
            requests.push((
                check_path(1),
                Ok(page(
                    total,
                    vec![run(
                        1,
                        FOUNDATION_CONTEXT,
                        HEAD,
                        ACTIONS_APP_ID,
                        "completed",
                        Some("success"),
                    )],
                )),
            ));
            let sample = collect(requests, &target());
            assert!(matches!(sample.ci, CiState::Unknown));
            assert!(matches!(sample.issue, Some(SyncIssue::Incomplete)));
            assert_eq!(sample.pr.unwrap().head_sha, HEAD);
        }
    }

    #[test]
    fn excludes_old_heads_and_wrong_apps_from_required_contexts() {
        let mut requests = initial_requests(required_foundation());
        requests.extend([
            (
                check_path(1),
                Ok(page(
                    2,
                    vec![
                        run(
                            1,
                            FOUNDATION_CONTEXT,
                            NEW_HEAD,
                            ACTIONS_APP_ID,
                            "completed",
                            Some("success"),
                        ),
                        run(
                            2,
                            FOUNDATION_CONTEXT,
                            HEAD,
                            555,
                            "completed",
                            Some("success"),
                        ),
                    ],
                )),
            ),
            (PR.into(), Ok(response(200, pr(HEAD, BASE, "main")))),
        ]);
        let sample = collect(requests, &target());
        assert!(matches!(sample.ci, CiState::Unknown));
        assert!(matches!(sample.issue, Some(SyncIssue::Incomplete)));
        assert!(sample.checks.is_empty());
    }

    #[test]
    fn rejects_missing_baseline_or_unsupported_required_app() {
        for rules in [
            rules(&[]),
            rules(&[(FOUNDATION_CONTEXT, Some(555))]),
            rules(&[(FOUNDATION_CONTEXT, Some(ACTIONS_APP_ID)), ("other", None)]),
        ] {
            let sample = collect(initial_requests(rules), &target());
            assert!(matches!(sample.ci, CiState::Unknown));
            assert!(matches!(sample.issue, Some(SyncIssue::Incomplete)));
        }
    }

    #[test]
    fn preserves_pr_when_check_endpoint_is_unavailable() {
        for (reply, expected) in [
            (
                Ok(response(403, json!({"message":"Forbidden"}))),
                SyncIssue::Forbidden,
            ),
            (
                Ok(response(503, json!({"message":"Unavailable"}))),
                SyncIssue::Offline,
            ),
            (Err(SyncIssue::Offline), SyncIssue::Offline),
        ] {
            let mut requests = initial_requests(required_foundation());
            requests.push((check_path(1), reply));
            let sample = collect(requests, &target());
            assert!(matches!(
                (sample.issue, expected),
                (Some(SyncIssue::Forbidden), SyncIssue::Forbidden)
                    | (Some(SyncIssue::Offline), SyncIssue::Offline)
            ));
            assert_eq!(sample.pr.unwrap().head_sha, HEAD);
            assert!(matches!(sample.ci, CiState::Unknown));
        }
    }

    #[test]
    fn parses_rate_limit_headers_without_shortening_retry_after() {
        let retry_at = NOW + 2 * 24 * 60 * 60;
        for header in [
            (retry_at - NOW).to_string(),
            httpdate::fmt_http_date(UNIX_EPOCH + Duration::from_secs(retry_at as u64)),
        ] {
            let mut limited = response(403, json!({}));
            limited.retry_after = Some(header);
            limited.rate_remaining = Some("0".into());
            limited.rate_reset = Some((NOW + 90).to_string());
            let sample = collect(vec![(PR.into(), Ok(limited))], &target());
            assert!(matches!(sample.issue, Some(SyncIssue::RateLimited)));
            assert_eq!(sample.retry_not_before, Some(retry_at));
        }

        let mut limited = response(429, json!({}));
        limited.retry_after = Some("n/a".into());
        limited.rate_remaining = Some("0".into());
        limited.rate_reset = Some((NOW + 90).to_string());
        let sample = collect(vec![(PR.into(), Ok(limited))], &target());
        assert!(matches!(sample.issue, Some(SyncIssue::RateLimited)));
        assert_eq!(sample.retry_not_before, Some(NOW + 90));

        let mut huge = response(429, json!({}));
        huge.retry_after = Some("1000000000000000000000000000000000".into());
        let sample = collect(vec![(PR.into(), Ok(huge))], &target());
        assert_eq!(sample.retry_not_before, Some(MAX_RETRY_EPOCH));

        let mut exhausted = response(200, pr(HEAD, BASE, "main"));
        exhausted.rate_remaining = Some("0".into());
        let sample = collect(vec![(PR.into(), Ok(exhausted))], &target());
        assert!(matches!(sample.issue, Some(SyncIssue::RateLimited)));
        assert_eq!(sample.retry_not_before, Some(NOW + RATE_FALLBACK_SECONDS));
        assert_eq!(sample.pr.unwrap().head_sha, HEAD);
    }

    #[test]
    fn rejects_other_repository_and_encodes_trusted_branch_as_one_segment() {
        let mut mismatched = pr(HEAD, BASE, "main");
        mismatched["base"]["repo"]["id"] = json!(999);
        let sample = collect(vec![(PR.into(), Ok(response(200, mismatched)))], &target());
        assert!(matches!(sample.issue, Some(SyncIssue::Protocol)));
        assert!(sample.pr.is_none());

        let mut release = target();
        release.base_branch = "release/你好#v1".into();
        let branch = "release/%E4%BD%A0%E5%A5%BD%23v1".replace('/', "%2F");
        let reqs = vec![
            (
                PR.into(),
                Ok(response(200, pr(HEAD, BASE, &release.base_branch))),
            ),
            (
                format!("/repos/{VSS_REPOSITORY}/rules/branches/{branch}"),
                Ok(response(200, json!([]))),
            ),
        ];
        let sample = collect(reqs, &release);
        assert!(matches!(sample.issue, Some(SyncIssue::Incomplete)));
        assert_eq!(sample.pr.unwrap().base_branch, release.base_branch);
    }
}
