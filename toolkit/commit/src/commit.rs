use std::{
    collections::BTreeSet,
    env,
    fs::{self, File, OpenOptions},
    io::{Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use rand::random;
use same_file::Handle;
use tempfile::{Builder, NamedTempFile, TempPath};

use crate::{
    cli::CommitArgs,
    coord,
    error::{AppError, Result},
    git::{RefUpdate, Repository, copy_file, git_error, output_text},
    push::{self, PushOutcome},
    state::{PendingCommit, Store, Transaction, TransactionStatus, now_seconds},
    validation::{
        Candidate, ValidationSnapshot, build_candidate, ensure_branch, finish_snapshot_hook,
        intended_paths_differ_from_worktree, run_configured, short_oid, snapshot_drift_paths, transaction_repository,
    },
};

pub fn run(args: CommitArgs, store: &Store) -> Result<()> {
    validate_message_arguments(&args.messages)?;
    run_transaction(&args, store)?;
    resolve_findings(&args, store)
}

fn run_transaction(args: &CommitArgs, store: &Store) -> Result<()> {
    Repository::ensure_default_index_env()?;
    let _transaction_lock = store.lock(&args.transaction_id)?;
    let mut transaction = store.load(&args.transaction_id)?;
    match transaction.status {
        TransactionStatus::Discarded => {
            return Err(AppError::usage(format!("transaction {} was discarded", transaction.id)));
        }
        TransactionStatus::Pushed => {
            let oid = transaction.commit_oid.as_deref().unwrap_or("unknown");
            println!("PUSHED {} {}", transaction.id, short_oid(oid));
            return Ok(());
        }
        TransactionStatus::Prepared | TransactionStatus::Committed => {}
    }

    if transaction.status == TransactionStatus::Committed &&
        transaction.reconciled &&
        !args.push &&
        !transaction.push_requested
    {
        print_commit_receipt(&transaction);
        return Ok(());
    }

    let repository = transaction_repository(&transaction)?;

    if args.push && !transaction.push_requested {
        transaction.push_requested = true;
        store.save(&transaction)?;
    }

    ensure_branch(&repository, &transaction.branch)?;
    if transaction.status == TransactionStatus::Committed && transaction.reconciled {
        print_commit_receipt(&transaction);
        return maybe_push(&repository, &mut transaction, store, args);
    }

    repository.ensure_idle()?;
    let temporary = Builder::new().prefix("commit-").tempdir_in(store.temporary())?;
    if transaction.index_lock_token.is_none() {
        transaction.index_lock_token = Some(format!("{:016x}{:016x}", random::<u64>(), random::<u64>()));
        store.save(&transaction)?;
    }
    let lock_marker = index_lock_marker(&transaction).expect("index lock token");
    let mut index_lock = IndexLock::acquire(&repository, &lock_marker)?;

    let needs_recovery = transaction.status == TransactionStatus::Committed || transaction.pending_commit.is_some();
    if needs_recovery &&
        recover_after_ref_update(&repository, &mut transaction, store, &mut index_lock, temporary.path())?
    {
        print_commit_receipt(&transaction);
        return maybe_push(&repository, &mut transaction, store, args);
    }

    let commit_index = temporary.path().join("commit-index");
    let message_file = temporary.path().join("commit-message");
    write_message(&message_file, &compose_message(args, &transaction))?;

    let (candidate, hook_snapshot, run_hooks) = match transaction.validation_command.as_deref() {
        Some(command) => {
            // Validation commands can run for minutes; release the shared index meanwhile so other
            // Git operations in the worktree are not blocked, then re-verify the branch under the lock.
            drop(index_lock);
            let (candidate, snapshot, lock) =
                validate_unlocked(&repository, &transaction, command, &commit_index, temporary.path(), &lock_marker)?;
            index_lock = lock;
            (candidate, Some(snapshot), true)
        }
        None => {
            let candidate = build_candidate(&repository, &transaction, &commit_index)?;
            let snapshot_mode = intended_paths_differ_from_worktree(
                &repository,
                &commit_index,
                &candidate.tree,
                &transaction.paths,
                &temporary.path().join("worktree-comparison-index"),
            )?;
            // Snapshot-check mode runs only executable hook files, so without one there is nothing
            // to run and no reason to materialize the complete prepared tree.
            let snapshot = if snapshot_mode && verification_hooks_exist(&repository, args.no_verify)? {
                Some(ValidationSnapshot::materialize(
                    &repository,
                    &commit_index,
                    &candidate.tree,
                    &temporary.path().join("snapshot-validation-index"),
                )?)
            } else {
                None
            };
            let run_hooks = !snapshot_mode || snapshot.is_some();
            (candidate, snapshot, run_hooks)
        }
    };
    let Candidate { parent: current_parent, base: current_base, tree: before_hook_tree } = candidate;

    if run_hooks && !args.no_verify {
        run_verification_hook(
            &repository,
            &commit_index,
            hook_snapshot.as_ref(),
            &before_hook_tree,
            &transaction.id,
            "pre-commit",
            &[],
        )?;
    }
    let message_path = message_file.to_string_lossy().into_owned();
    if run_hooks {
        run_verification_hook(
            &repository,
            &commit_index,
            hook_snapshot.as_ref(),
            &before_hook_tree,
            &transaction.id,
            "prepare-commit-msg",
            &[&message_path, "message"],
        )?;
    }
    if run_hooks && !args.no_verify {
        run_verification_hook(
            &repository,
            &commit_index,
            hook_snapshot.as_ref(),
            &before_hook_tree,
            &transaction.id,
            "commit-msg",
            &[&message_path],
        )?;
    }
    drop(hook_snapshot);
    ensure_nonempty_message(&message_file)?;
    let commit_tree = repository.text(["write-tree"], Some(&commit_index))?;
    if commit_tree == current_base {
        return Err(AppError::operational("hooks left no changes to commit; transaction remains retryable"));
    }
    let final_paths = repository.diff_paths(&current_base, &commit_tree)?;
    let hook_added = hook_added_paths(&repository, &before_hook_tree, &commit_tree, &transaction.paths)?;
    let commit_oid = create_commit(
        &repository,
        &commit_index,
        &commit_tree,
        current_parent.as_deref(),
        &message_file,
        args.no_gpg_sign,
    )?;

    transaction.pending_commit = Some(PendingCommit {
        commit_oid: commit_oid.clone(),
        commit_tree: commit_tree.clone(),
        hook_added,
        parent: current_parent.clone(),
    });
    store.save(&transaction)?;
    index_lock.ensure_owned()?;

    if let Err(error) = advance_branch(&repository, &transaction, &commit_oid, current_parent.as_deref()) {
        transaction.pending_commit = None;
        store.save(&transaction)?;
        return Err(AppError::retry(format!(
            "branch or transaction ref moved before commit ref update; transaction remains retryable: {error}"
        )));
    }
    if env::var_os("AI_COMMIT_TEST_FAIL_AFTER_REF_UPDATE").is_some() {
        return Err(AppError::retry(format!(
            "commit {} was created before an injected interruption; retry commit {}",
            short_oid(&commit_oid),
            transaction.id
        )));
    }

    mark_committed(&mut transaction, &commit_oid);
    store.save(&transaction).map_err(|error| {
        AppError::retry(format!(
            "commit {} was created, but its receipt could not be advanced: {error}; retry commit {}",
            short_oid(&commit_oid),
            transaction.id
        ))
    })?;
    reconcile_shared_index(&repository, &transaction, &commit_tree, &final_paths, &mut index_lock, temporary.path())
        .map_err(|error| {
            AppError::retry(format!(
                "commit {} was created, but shared-index reconciliation failed: {error}; retry commit {}",
                short_oid(&commit_oid),
                transaction.id
            ))
        })?;
    transaction.reconciled = true;
    transaction.hook_added =
        transaction.pending_commit.as_ref().map(|pending| pending.hook_added.clone()).unwrap_or_default();
    transaction.pending_commit = None;
    transaction.index_lock_token = None;
    transaction.terminal_at = Some(now_seconds());
    store.save(&transaction).map_err(|error| {
        AppError::retry(format!(
            "commit {} was created and reconciled, but its terminal receipt could not be saved: {error}; retry commit {}",
            short_oid(&commit_oid),
            transaction.id
        ))
    })?;

    // Like `git commit`, post-commit sees the real shared index, not the temporary commit index.
    let shared_index = index_lock.index_path.clone();
    let _ = run_hook(&repository, &shared_index, "post-commit", &[]);
    drop(index_lock);
    print_commit_receipt(&transaction);
    maybe_push(&repository, &mut transaction, store, args)
}

const VALIDATION_ATTEMPTS: usize = 3;

/// Runs configured validation without holding the shared index lock, then re-acquires it and
/// confirms the validated candidate's parent is still the branch head. When the branch moved,
/// the immutable prepared delta is re-applied to the new head and validated again.
fn validate_unlocked(
    repository: &Repository,
    transaction: &Transaction,
    command: &[String],
    commit_index: &Path,
    temporary: &Path,
    lock_marker: &str,
) -> Result<(Candidate, ValidationSnapshot, IndexLock)> {
    for _ in 0..VALIDATION_ATTEMPTS {
        let candidate = build_candidate(repository, transaction, commit_index)?;
        let snapshot = ValidationSnapshot::materialize(
            repository,
            commit_index,
            &candidate.tree,
            &temporary.join("snapshot-validation-index"),
        )?;
        run_configured(repository, command, &snapshot, &candidate.tree, &transaction.id)?;
        let index_lock = IndexLock::acquire(repository, lock_marker)?;
        ensure_branch(repository, &transaction.branch)?;
        repository.ensure_idle()?;
        if repository.head_oid()? == candidate.parent {
            return Ok((candidate, snapshot, index_lock));
        }
    }
    Err(AppError::retry(format!(
        "branch {} moved during each of {VALIDATION_ATTEMPTS} validation attempts; no commit was created and \
         transaction {} remains prepared and retryable",
        transaction.branch, transaction.id
    )))
}

fn verification_hooks_exist(repository: &Repository, no_verify: bool) -> Result<bool> {
    for hook in ["pre-commit", "prepare-commit-msg", "commit-msg"] {
        if (hook == "prepare-commit-msg" || !no_verify) && repository.hook_exists(hook)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn recover_after_ref_update(
    repository: &Repository,
    transaction: &mut Transaction,
    store: &Store,
    index_lock: &mut IndexLock,
    temporary: &Path,
) -> Result<bool> {
    let pending = if let Some(pending) = transaction.pending_commit.clone() {
        pending
    } else if let Some(commit_oid) = transaction.commit_oid.clone() {
        let commit_tree = repository.text(["rev-parse", &format!("{commit_oid}^{{tree}}")], None)?;
        let parent = commit_parent(repository, &commit_oid)?;
        PendingCommit { commit_oid, commit_tree, hook_added: transaction.hook_added.clone(), parent }
    } else {
        return Ok(false);
    };
    let mut head = repository.head_oid()?;
    let exists_on_branch = match head.as_deref() {
        Some(head) => head == pending.commit_oid || is_ancestor(repository, &pending.commit_oid, head)?,
        None => false,
    };
    if !exists_on_branch {
        if head.as_deref() == pending.parent.as_deref() {
            if advance_branch(repository, transaction, &pending.commit_oid, pending.parent.as_deref()).is_err() {
                return Err(AppError::retry("pending commit could not be restored because the branch moved"));
            }
            head = Some(pending.commit_oid.clone());
        } else if transaction.status == TransactionStatus::Prepared {
            transaction.pending_commit = None;
            repository.checked(["update-ref", &transaction.reference(), &transaction.prepared_tree], None)?;
            store.save(transaction)?;
            return Ok(false);
        } else {
            return Err(AppError::retry(format!(
                "commit {} exists but is no longer reachable from branch {}; reconcile the branch before retrying",
                short_oid(&pending.commit_oid),
                transaction.branch
            )));
        }
    }

    repository.checked(["update-ref", &transaction.reference(), &pending.commit_oid], None)?;
    mark_committed(transaction, &pending.commit_oid);
    transaction.pending_commit = Some(pending.clone());
    store.save(transaction)?;
    if !transaction.reconciled {
        let parent_base = match pending.parent.as_deref() {
            Some(parent) => parent.to_owned(),
            None => repository.empty_tree()?,
        };
        let final_paths = repository.diff_paths(&parent_base, &pending.commit_tree)?;
        let head = head.as_deref().expect("pending commit was restored or is reachable");
        let head_tree = repository.text(["rev-parse", &format!("{head}^{{tree}}")], None)?;
        reconcile_shared_index(repository, transaction, &head_tree, &final_paths, index_lock, temporary).map_err(
            |error| {
                AppError::retry(format!(
                    "commit {} exists, but shared-index reconciliation still failed: {error}",
                    short_oid(&pending.commit_oid)
                ))
            },
        )?;
        transaction.reconciled = true;
    }
    transaction.hook_added = pending.hook_added;
    transaction.pending_commit = None;
    transaction.index_lock_token = None;
    transaction.terminal_at = Some(now_seconds());
    store.save(transaction).map_err(|error| {
        AppError::retry(format!(
            "commit {} was recovered and reconciled, but its terminal receipt could not be saved: {error}; retry commit {}",
            short_oid(&pending.commit_oid),
            transaction.id
        ))
    })?;
    Ok(true)
}

/// Atomically moves the branch from `parent` (or creates it for a root commit) and the transaction
/// ref from the prepared tree to `commit_oid`. Either ref having moved fails the whole update.
fn advance_branch(
    repository: &Repository,
    transaction: &Transaction,
    commit_oid: &str,
    parent: Option<&str>,
) -> Result<()> {
    let branch_ref = format!("refs/heads/{}", transaction.branch);
    let transaction_ref = transaction.reference();
    let branch_update = match parent {
        Some(parent) => RefUpdate::Update { reference: &branch_ref, new_oid: commit_oid, old_oid: parent },
        None => RefUpdate::Create { reference: &branch_ref, new_oid: commit_oid },
    };
    repository.update_refs(&[
        branch_update,
        RefUpdate::Update { reference: &transaction_ref, new_oid: commit_oid, old_oid: &transaction.prepared_tree },
    ])
}

fn mark_committed(transaction: &mut Transaction, commit_oid: &str) {
    transaction.status = TransactionStatus::Committed;
    transaction.commit_oid = Some(commit_oid.to_owned());
}

/// Appends the generated `Closes #N` paragraph and the trailer paragraph (`Finding-ID`, then the
/// prepared `Agent-Session` line). Trailers merge into a final paragraph that already consists of
/// `Token: value` lines so Git and GitHub still see one trailer block. `Closes #N` is not a Git
/// trailer, so it stays in its own paragraph. Lines already present verbatim are not repeated.
fn compose_message(args: &CommitArgs, transaction: &Transaction) -> Vec<String> {
    let present: BTreeSet<&str> = args.messages.iter().flat_map(|message| message.lines()).map(str::trim_end).collect();
    let closes: Vec<String> = unique(&args.close)
        .into_iter()
        .map(|number| format!("Closes #{number}"))
        .filter(|line| !present.contains(line.as_str()))
        .collect();
    let mut trailers: Vec<String> = unique(&args.findings).into_iter().map(|id| format!("Finding-ID: {id}")).collect();
    trailers.extend(transaction.trailer.clone());
    trailers.retain(|line| !present.contains(line.as_str()));

    let mut paragraphs = args.messages.clone();
    let existing_trailers = match paragraphs.last() {
        Some(last) if paragraphs.len() > 1 && is_trailer_paragraph(last) => paragraphs.pop(),
        _ => None,
    };
    if !closes.is_empty() {
        paragraphs.push(closes.join("\n"));
    }
    if existing_trailers.is_some() || !trailers.is_empty() {
        let mut lines: Vec<String> = existing_trailers.into_iter().collect();
        lines.extend(trailers);
        paragraphs.push(lines.join("\n"));
    }
    paragraphs
}

// Mirrors Git's trailer block rule: every line is `token: value` or an indented continuation.
fn is_trailer_paragraph(paragraph: &str) -> bool {
    let mut saw_trailer = false;
    for line in paragraph.lines() {
        if line.starts_with([' ', '\t']) {
            continue;
        }
        let Some((token, value)) = line.split_once(": ") else {
            return false;
        };
        let valid_token = token.starts_with(|c: char| c.is_ascii_alphabetic()) &&
            token.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        if !valid_token || value.trim().is_empty() {
            return false;
        }
        saw_trailer = true;
    }
    saw_trailer
}

fn unique<T: Clone + PartialEq>(items: &[T]) -> Vec<T> {
    let mut seen = Vec::with_capacity(items.len());
    for item in items {
        if !seen.contains(item) {
            seen.push(item.clone());
        }
    }
    seen
}

// Runs after the commit and any push so coordination bookkeeping never blocks either. A failure
// is retryable: replaying the same command reaches this step again through the retained receipt.
fn resolve_findings(args: &CommitArgs, store: &Store) -> Result<()> {
    if args.findings.is_empty() {
        return Ok(());
    }
    let transaction = store.load(&args.transaction_id)?;
    let Some(oid) = transaction.commit_oid.as_deref() else {
        return Err(AppError::operational(format!(
            "transaction {} has no commit to record as finding evidence",
            transaction.id
        )));
    };
    let mut failures = Vec::new();
    for id in unique(&args.findings) {
        match coord::resolve_finding(&transaction.repository_root, &id, oid) {
            Ok(()) => println!("FINDING_RESOLVED {id}"),
            Err(reason) => {
                println!("FINDING_UNRESOLVED {id}");
                failures.push(format!("  {id}: {reason}"));
            }
        }
    }
    if failures.is_empty() {
        return Ok(());
    }
    Err(AppError::retry(format!(
        "commit {} exists, but finding resolution failed; retry the same commit command or run `ai-coord finding \
         resolve <id> --as fixed --commit {}`:\n{}",
        short_oid(oid),
        short_oid(oid),
        failures.join("\n")
    )))
}

fn write_message(path: &Path, messages: &[String]) -> Result<()> {
    let mut file = File::create(path)?;
    for (index, message) in messages.iter().enumerate() {
        if index > 0 {
            file.write_all(b"\n\n")?;
        }
        file.write_all(message.as_bytes())?;
    }
    file.write_all(b"\n")?;
    file.sync_all()?;
    Ok(())
}

fn validate_message_arguments(messages: &[String]) -> Result<()> {
    if messages.is_empty() {
        return Err(AppError::usage("at least one -m/--message is required"));
    }
    for message in messages {
        if message.contains('\0') {
            return Err(AppError::usage("commit messages may not contain NUL bytes"));
        }
        if message.contains("\\n") {
            return Err(AppError::usage(
                "commit messages may not contain a literal \\n escape; use an actual newline within the -m value",
            ));
        }
    }
    Ok(())
}

fn ensure_nonempty_message(path: &Path) -> Result<()> {
    let message = fs::read_to_string(path)?;
    if message.trim().is_empty() {
        return Err(AppError::usage("commit message is empty after commit-msg hooks"));
    }
    Ok(())
}

fn run_hook(repository: &Repository, index: &Path, hook: &str, arguments: &[&str]) -> Result<()> {
    let mut command_arguments = vec!["hook", "run", "--ignore-missing", hook];
    if !arguments.is_empty() {
        command_arguments.push("--");
        command_arguments.extend_from_slice(arguments);
    }
    let output = repository.raw(command_arguments, Some(index))?;
    if output.status.success() { Ok(()) } else { Err(git_error(output)) }
}

fn run_verification_hook(
    repository: &Repository,
    index: &Path,
    snapshot: Option<&ValidationSnapshot>,
    prepared_tree: &str,
    transaction_id: &str,
    hook: &str,
    arguments: &[&str],
) -> Result<()> {
    let Some(snapshot) = snapshot else {
        return run_hook(repository, index, hook, arguments);
    };
    let hook_error = match repository.run_snapshot_hook(hook, arguments, index, snapshot.root()) {
        Ok(output) => output.filter(|output| !output.status.success()).map(git_error),
        Err(error) => Some(error),
    };
    let drift = snapshot_drift_paths(repository, index, snapshot, prepared_tree);
    finish_snapshot_hook(hook_error, drift, transaction_id)
}

fn create_commit(
    repository: &Repository,
    index: &Path,
    tree: &str,
    parent: Option<&str>,
    message_file: &Path,
    no_gpg_sign: bool,
) -> Result<String> {
    let mut arguments =
        vec!["commit-tree".to_owned(), tree.to_owned(), "-F".to_owned(), message_file.to_string_lossy().into_owned()];
    if let Some(parent) = parent {
        arguments.splice(2..2, ["-p".to_owned(), parent.to_owned()]);
    }
    if !no_gpg_sign && signing_enabled(repository)? {
        arguments.push("-S".to_owned());
    }
    repository.text(arguments, Some(index))
}

fn signing_enabled(repository: &Repository) -> Result<bool> {
    let output = repository.raw(["config", "--bool", "--get", "commit.gpgsign"], None)?;
    if output.status.success() {
        let value = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        return match value.as_str() {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err(AppError::usage(format!("invalid commit.gpgsign value: {value}"))),
        };
    }
    if output.status.code() == Some(1) { Ok(false) } else { Err(git_error(output)) }
}

fn hook_added_paths(
    repository: &Repository,
    before_hook_tree: &str,
    commit_tree: &str,
    intended: &[String],
) -> Result<Vec<String>> {
    let changed = repository.diff_paths(before_hook_tree, commit_tree)?;
    Ok(changed.into_iter().filter(|path| !intended.contains(path)).collect())
}

fn is_ancestor(repository: &Repository, ancestor: &str, descendant: &str) -> Result<bool> {
    let output = repository.raw(["merge-base", "--is-ancestor", ancestor, descendant], None)?;
    match output.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(git_error(output)),
    }
}

fn commit_parent(repository: &Repository, commit: &str) -> Result<Option<String>> {
    let parents = repository.text(["rev-list", "--parents", "-n", "1", commit], None)?;
    let mut fields = parents.split_ascii_whitespace();
    let oid = fields.next().ok_or_else(|| AppError::operational("cannot parse commit parents"))?;
    if oid != commit {
        return Err(AppError::operational("cannot parse commit parents"));
    }
    let parent = fields.next().map(str::to_owned);
    if fields.next().is_some() {
        return Err(AppError::operational("prepared commit has more than one parent"));
    }
    Ok(parent)
}

fn reconcile_shared_index(
    repository: &Repository,
    transaction: &Transaction,
    commit_tree: &str,
    final_paths: &[String],
    index_lock: &mut IndexLock,
    temporary: &Path,
) -> Result<()> {
    let reconciliation_index = temporary.join("reconciliation-index");
    if index_lock.has_index {
        copy_file(&index_lock.index_path, &reconciliation_index)?;
    } else {
        repository.checked(["read-tree", commit_tree], Some(&reconciliation_index))?;
    }
    let current_index_tree = repository.text(["write-tree"], Some(&reconciliation_index))?;
    let current_entries = repository.tree_file_entries(&current_index_tree, final_paths)?;
    let prepared_entries = repository.tree_file_entries(&transaction.shared_index_tree, final_paths)?;
    let commit_entries = repository.tree_file_entries(commit_tree, final_paths)?;
    let mut eligible = BTreeSet::new();
    for path in final_paths {
        if current_entries.get(path) == prepared_entries.get(path) {
            eligible.insert(path.clone());
        }
    }
    let zero_oid = "0".repeat(current_index_tree.len());
    let mut index_info = Vec::new();
    for path in &eligible {
        index_info.extend_from_slice(format!("0 {zero_oid}\t{path}\0").as_bytes());
    }
    for path in &eligible {
        if let Some(entry) = commit_entries.get(path) {
            index_info.extend_from_slice(format!("{} {} {}\t{path}\0", entry.mode, entry.kind, entry.oid).as_bytes());
        }
    }
    if !index_info.is_empty() {
        let output =
            repository.with_input(["update-index", "-z", "--index-info"], &index_info, Some(&reconciliation_index))?;
        if !output.status.success() {
            return Err(git_error(output));
        }
    }
    index_lock.publish_from(&reconciliation_index)?;
    Ok(())
}

fn print_commit_receipt(transaction: &Transaction) {
    for path in &transaction.hook_added {
        println!("HOOK_ADDED {path}");
    }
    if let Some(oid) = &transaction.commit_oid {
        println!("COMMITTED {} {}", transaction.id, short_oid(oid));
    }
}

fn maybe_push(repository: &Repository, transaction: &mut Transaction, store: &Store, args: &CommitArgs) -> Result<()> {
    if !args.push && !transaction.push_requested {
        return Ok(());
    }
    if let Some(oid) = transaction.commit_oid.clone() {
        match branch_integration(repository, transaction, &oid)? {
            Integration::Reachable => {}
            Integration::Integrated { head } => println!("INTEGRATED {} {}", transaction.id, short_oid(&head)),
            Integration::Superseded => {
                println!("SUPERSEDED {} {}", transaction.id, short_oid(&oid));
                return Err(AppError::retry(""));
            }
        }
    }
    transaction.push_requested = true;
    transaction.terminal_at = None;
    store.save(transaction)?;
    match push::execute(repository, args.rebase)? {
        outcome @ PushOutcome::SkippedNoRemote { .. } => {
            transaction.push_requested = false;
            transaction.terminal_at = Some(now_seconds());
            store.save(transaction)?;
            outcome.print();
            Ok(())
        }
        outcome @ PushOutcome::Behind { .. } => {
            outcome.print();
            Err(outcome.retry_error())
        }
        outcome => {
            let outcome_name = match &outcome {
                PushOutcome::Pushed { branch, rebased } => {
                    if let Some(count) = rebased {
                        println!("REBASED {branch} {count}");
                        disclose_rebased_commit(repository, transaction)?;
                    }
                    format!("PUSHED {branch}")
                }
                PushOutcome::PushedNew { branch } => format!("PUSHED_NEW {branch}"),
                PushOutcome::Behind { .. } | PushOutcome::SkippedNoRemote { .. } => unreachable!(),
            };
            transaction.status = TransactionStatus::Pushed;
            transaction.push_requested = false;
            transaction.terminal_at = Some(now_seconds());
            store.save(transaction).map_err(|error| {
                AppError::operational(format!(
                    "{outcome_name}, but transaction receipt {} could not be updated: {error}",
                    transaction.id
                ))
            })?;
            println!("{outcome_name}");
            Ok(())
        }
    }
}

enum Integration {
    Reachable,
    Integrated { head: String },
    Superseded,
}

// A `--rebase` push rewrote the branch after the receipt printed `COMMITTED`, so disclose the
// head that now carries the transaction, as a replay after a manual rebase would.
fn disclose_rebased_commit(repository: &Repository, transaction: &Transaction) -> Result<()> {
    let Some(oid) = transaction.commit_oid.clone() else {
        return Ok(());
    };
    match branch_integration(repository, transaction, &oid)? {
        Integration::Reachable => Ok(()),
        Integration::Integrated { head } => {
            println!("INTEGRATED {} {}", transaction.id, short_oid(&head));
            Ok(())
        }
        Integration::Superseded => Err(AppError::operational(format!(
            "branch was pushed after the rebase, but HEAD no longer carries the content of transaction {}; inspect \
             the branch",
            transaction.id
        ))),
    }
}

// A replayed push may follow a rebase that rewrote or dropped the transaction's
// commit. Exact entries or a no-op three-way blob merge prove that captured HEAD
// still carries every committed path's delta, including unrelated same-file edits.
fn branch_integration(repository: &Repository, transaction: &Transaction, commit_oid: &str) -> Result<Integration> {
    if is_ancestor(repository, commit_oid, "HEAD")? {
        return Ok(Integration::Reachable);
    }
    let head = repository.head()?;
    let mut paths: Vec<String> = transaction.paths.iter().chain(&transaction.hook_added).cloned().collect();
    paths.sort_unstable();
    paths.dedup();
    let committed = repository.tree_file_entries(commit_oid, &paths)?;
    let current = repository.tree_file_entries(&head, &paths)?;
    let differing: Vec<_> = paths.iter().filter(|path| committed.get(*path) != current.get(*path)).collect();
    if !differing.is_empty() {
        let lineage = repository.text(["rev-list", "--parents", "-n", "1", commit_oid], None)?;
        let parents: Vec<_> = lineage.split_ascii_whitespace().skip(1).collect();
        let [parent] = parents.as_slice() else {
            return Ok(Integration::Superseded);
        };
        let previous = repository.tree_file_entries(parent, &paths)?;
        for path in differing {
            let (Some(base), Some(intended), Some(present)) =
                (previous.get(path), committed.get(path), current.get(path))
            else {
                return Ok(Integration::Superseded);
            };
            if base.kind != "blob" ||
                intended.kind != "blob" ||
                present.kind != "blob" ||
                !matches!(intended.mode.as_str(), "100644" | "100755") ||
                base.mode != intended.mode ||
                present.mode != intended.mode ||
                base.oid == intended.oid
            {
                return Ok(Integration::Superseded);
            }
            // Direct blob merging bypasses attributes and custom/conflict-resolving merge drivers.
            let merged = repository.raw(["merge-file", "--object-id", &present.oid, &base.oid, &intended.oid], None)?;
            match merged.status.code() {
                Some(0) => {
                    if output_text(merged)? != present.oid {
                        return Ok(Integration::Superseded);
                    }
                }
                Some(1..=127) => return Ok(Integration::Superseded),
                _ => return Err(git_error(merged)),
            }
        }
    }
    Ok(Integration::Integrated { head })
}

struct IndexLock {
    index_path: PathBuf,
    lock_path: PathBuf,
    has_index: bool,
    file: Option<NamedTempFile>,
}

/// The persisted contents that identify this transaction's own default index lock, or `None` before
/// the transaction has recorded a lock token.
fn index_lock_marker(transaction: &Transaction) -> Option<String> {
    let token = transaction.index_lock_token.as_deref()?;
    Some(format!("ai-commit-index-lock {} {token}\n", transaction.id))
}

fn index_lock_path(index_path: &Path) -> PathBuf {
    let mut lock_name = index_path.as_os_str().to_os_string();
    lock_name.push(".lock");
    PathBuf::from(lock_name)
}

/// Removes a default index lock left behind by this transaction. A lock with any other contents
/// belongs to another process and stays in place.
pub(crate) fn remove_stale_index_lock(repository: &Repository, transaction: &Transaction) -> Result<()> {
    let Some(marker) = index_lock_marker(transaction) else {
        return Ok(());
    };
    let lock = index_lock_path(&repository.git_path("index")?);
    if fs::read(&lock).ok().as_deref() == Some(marker.as_bytes()) {
        fs::remove_file(&lock)?;
    }
    Ok(())
}

impl IndexLock {
    fn acquire(repository: &Repository, marker: &str) -> Result<Self> {
        let index_path = repository.git_path("index")?;
        let lock_path = index_lock_path(&index_path);
        for attempt in 1..=5 {
            match OpenOptions::new().read(true).write(true).create_new(true).open(&lock_path) {
                Ok(mut file) => {
                    let has_index = index_path.is_file();
                    let preserved_permissions = if has_index {
                        fs::metadata(&index_path)
                            .and_then(|metadata| fs::set_permissions(&lock_path, metadata.permissions()))
                    } else {
                        Ok(())
                    };
                    if let Err(error) = preserved_permissions
                        .and_then(|()| file.write_all(marker.as_bytes()))
                        .and_then(|()| file.sync_all())
                    {
                        drop(file);
                        let _ = fs::remove_file(&lock_path);
                        return Err(AppError::operational(format!(
                            "cannot preserve default Git index permissions: {error}"
                        )));
                    }
                    let temporary_path = match TempPath::try_from_path(&lock_path) {
                        Ok(path) => path,
                        Err(error) => {
                            drop(file);
                            let _ = fs::remove_file(&lock_path);
                            return Err(AppError::operational(format!("cannot track default Git index lock: {error}")));
                        }
                    };
                    let temporary = NamedTempFile::from_parts(file, temporary_path);
                    return Ok(Self { index_path, lock_path, has_index, file: Some(temporary) });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && attempt < 5 => {
                    if fs::read(&lock_path).ok().as_deref() == Some(marker.as_bytes()) {
                        fs::remove_file(&lock_path).map_err(|remove_error| {
                            AppError::operational(format!(
                                "cannot recover this transaction's stale index lock {}: {remove_error}",
                                lock_path.display()
                            ))
                        })?;
                        continue;
                    }
                    thread::sleep(Duration::from_millis(200));
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    return Err(AppError::retry(format!(
                        "default Git index remains locked after {attempt} attempts: {}",
                        lock_path.display()
                    )));
                }
                Err(error) => {
                    return Err(AppError::operational(format!(
                        "cannot create default Git index lock {}: {error}",
                        lock_path.display()
                    )));
                }
            }
        }
        unreachable!()
    }

    fn publish_from(&mut self, source: &Path) -> Result<()> {
        self.ensure_owned()?;
        let bytes = fs::read(source)?;
        let mut temporary =
            self.file.take().ok_or_else(|| AppError::operational("default Git index lock is not owned"))?;
        temporary.as_file_mut().seek(SeekFrom::Start(0))?;
        temporary.as_file_mut().set_len(0)?;
        temporary.as_file_mut().write_all(&bytes)?;
        temporary.as_file_mut().sync_all()?;
        match temporary.persist(&self.index_path) {
            Ok(_) => Ok(()),
            Err(error) => {
                self.file = Some(error.file);
                Err(AppError::operational(format!(
                    "cannot publish default Git index {}: {}",
                    self.index_path.display(),
                    error.error
                )))
            }
        }
    }

    fn ensure_owned(&self) -> Result<()> {
        let file = self.file.as_ref().ok_or_else(|| AppError::operational("default Git index lock is not owned"))?;
        if !same_file(file.as_file(), &self.lock_path) {
            return Err(AppError::retry(format!(
                "default Git index lock ownership changed: {}",
                self.lock_path.display()
            )));
        }
        Ok(())
    }
}

impl Drop for IndexLock {
    fn drop(&mut self) {
        if let Some(file) = self.file.take() {
            if same_file(file.as_file(), &self.lock_path) {
                let _ = fs::remove_file(&self.lock_path);
            } else {
                // The lock on disk is no longer ours; disarm the temporary file so
                // its Drop cannot delete a lock owned by another process.
                let _ = file.into_temp_path().keep();
            }
        }
    }
}

fn same_file(file: &File, path: &Path) -> bool {
    match (file.try_clone().and_then(Handle::from_file), Handle::from_path(path)) {
        (Ok(held), Ok(current)) => held == current,
        _ => false,
    }
}
