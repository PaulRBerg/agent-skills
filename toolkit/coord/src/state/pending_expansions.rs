//! Refused expansions of active work that a `--wait` command still waits for.
//!
//! The ledger records nothing for a refused expansion. The waiting command publishes it in a file
//! of its own and keeps that file locked. The kernel drops the lock when the command ends for any
//! reason, so a file without a lock is a leftover.

use std::{
    ffi::OsStr,
    fs::{self, File, TryLockError},
    io::{self, Write as _},
    path::PathBuf,
};

use serde::{Deserialize, Serialize};

use super::store::{Store, create_directory, new_id};
use crate::{
    domain::{ClaimScopes, Identity},
    error::Result,
};

const DIRECTORY: &str = "expansion-waits";
const EXTENSION: &str = "json";

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct PendingExpansion {
    pub(crate) identity: Identity,
    /// Wall-clock start of the wait. The latest member of a deadlock is the one that gives up.
    pub(crate) since: f64,
    /// The full requested claim vector.
    pub(crate) claims: Vec<ClaimScopes>,
}

/// An expansion that other processes see until this value drops.
pub(crate) struct PublishedExpansion {
    path: PathBuf,
    _lock: File,
}

impl Drop for PublishedExpansion {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

impl Store {
    pub(crate) fn publish_expansion(&self, expansion: &PendingExpansion) -> Result<PublishedExpansion> {
        let directory = self.expansion_directory();
        create_directory(&directory)?;
        // Readers must never see a file that is incomplete or not locked yet.
        let mut file = tempfile::NamedTempFile::new_in(&directory)?;
        file.as_file().lock()?;
        file.write_all(&serde_json::to_vec(expansion)?)?;
        let path = directory.join(new_id()).with_extension(EXTENSION);
        let lock = file.persist(&path).map_err(|error| error.error)?;
        Ok(PublishedExpansion { path, _lock: lock })
    }

    /// Every published expansion, and the removal of files whose command has ended.
    pub(crate) fn pending_expansions(&self) -> Result<Vec<PendingExpansion>> {
        let entries = match fs::read_dir(self.expansion_directory()) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries?,
        };
        let mut pending = Vec::new();
        for entry in entries {
            let path = entry?.path();
            if path.extension() != Some(OsStr::new(EXTENSION)) {
                continue;
            }
            // The command can end and remove its file at any moment.
            let Ok(file) = File::open(&path) else { continue };
            match file.try_lock_shared() {
                Ok(()) => {
                    let _ = fs::remove_file(&path);
                }
                // Another ai-coord version can publish a format that this one cannot read.
                Err(TryLockError::WouldBlock) => pending.extend(serde_json::from_reader(&file).ok()),
                Err(TryLockError::Error(error)) => return Err(error.into()),
            }
        }
        Ok(pending)
    }

    fn expansion_directory(&self) -> PathBuf {
        self.path().with_file_name(DIRECTORY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{Client, Scope, ScopeKind};

    #[test]
    fn an_expansion_is_visible_exactly_while_its_command_holds_it() {
        let temporary = tempfile::tempdir().unwrap();
        let store = Store::open(temporary.path().join("state.db")).unwrap();
        assert_eq!(store.pending_expansions().unwrap(), []);
        let expansion = PendingExpansion {
            identity: Identity { client: Client::Codex, session_id: "owner".to_owned() },
            since: 1.5,
            claims: vec![ClaimScopes {
                repo_root: "/repo".to_owned(),
                scopes: vec![Scope { path: "a.rs".to_owned(), kind: ScopeKind::Exact }],
            }],
        };

        let published = store.publish_expansion(&expansion).unwrap();
        assert_eq!(store.pending_expansions().unwrap(), std::slice::from_ref(&expansion));
        assert_eq!(store.pending_expansions().unwrap().len(), 1, "a reader must not disturb the lock");
        drop(published);
        assert_eq!(store.pending_expansions().unwrap(), []);

        // A killed command leaves its file, but not the lock.
        let leftover = store.expansion_directory().join("leftover.json");
        fs::write(&leftover, serde_json::to_vec(&expansion).unwrap()).unwrap();
        assert_eq!(store.pending_expansions().unwrap(), []);
        assert!(!leftover.exists());
    }
}
