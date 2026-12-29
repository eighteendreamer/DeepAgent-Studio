//! Repair installs made when the GitHub downloader exposed TempDir as the skill root.
use super::*;
use crate::data_root::UserPaths;
use crate::install_ledger::{
    check_asset_path, InstallKind, InstallLedger, InstallSourceKind, LedgerEntry,
};

fn legacy_entry(entry: &LedgerEntry) -> bool {
    let source = Path::new(&entry.source.spec);
    let Some(name) = source.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    entry.kind == InstallKind::Skill
        && entry.source.kind == InstallSourceKind::Dir
        && source.parent() == Some(std::env::temp_dir().as_path())
        && name.strip_prefix(".tmp").is_some_and(|suffix| {
            suffix.len() == 6 && suffix.bytes().all(|b| b.is_ascii_alphanumeric())
        })
        && loader::slugify(name) == entry.id
}

/// The lock owner drops this guard on a failed ledger write or verification.
#[derive(Default)]
struct PendingMoves(Vec<(PathBuf, PathBuf)>);

impl Drop for PendingMoves {
    fn drop(&mut self) {
        for (old, new) in self.0.iter().rev() {
            if let Err(error) = std::fs::rename(new, old) {
                tracing::error!(%error, "could not roll back marketplace directory rename");
            }
        }
    }
}

impl SkillsService {
    pub(super) fn attach_skill_aliases(&mut self, state: &InstallLedger) {
        for (old, current) in &state.skill_aliases {
            self.manager.alias_installed(old.clone(), current.clone());
        }
    }

    pub(super) fn restore_marketplace_ids(&mut self) -> Result<()> {
        let (Some(roots), Some(store)) = (&self.roots, &self.ledger) else {
            return Ok(());
        };
        let market = &roots.marketplace;
        if *market != UserPaths::under(store.root()).skills_marketplace {
            return Ok(());
        }
        let state = store.read()?;
        if !state.entries.iter().any(legacy_entry) {
            self.attach_skill_aliases(&state);
            return Ok(());
        }

        let registry = self.manager.registry();
        let mut pending = store.with_locked(|state| {
            let mut moves = PendingMoves::default();
            let candidates: Vec<_> = state
                .entries
                .iter()
                .enumerate()
                .filter_map(|(i, entry)| {
                    if !legacy_entry(entry)
                        || entry.absolute_path(store.root()).ok()? != market.join(&entry.id)
                    {
                        return None;
                    }
                    let skill = registry.get(&entry.id)?;
                    let target = loader::marketplace_id(&skill.meta.name)?;
                    if skill.meta.origin != SkillOrigin::Installed
                        || registry.contains(&target)
                        || state
                            .entries
                            .iter()
                            .any(|e| e.kind == InstallKind::Skill && e.id == target)
                    {
                        return None;
                    }
                    Some((i, target))
                })
                .collect();
            for (i, target) in &candidates {
                // Two old copies may have different content. Never pick a winner.
                if candidates.iter().filter(|(_, id)| id == target).count() != 1 {
                    continue;
                }
                let entry = &mut state.entries[*i];
                let old = market.join(&entry.id);
                let new = market.join(target);
                check_asset_path(store.root(), &old.join("SKILL.md"))?;
                check_asset_path(store.root(), &new)?;
                if !old.join("SKILL.md").is_file()
                    || new
                        .try_exists()
                        .map_err(|e| CoreError::other(e.to_string()))?
                {
                    continue;
                }
                std::fs::rename(&old, &new).map_err(|e| {
                    CoreError::Persistence(format!("rename marketplace skill: {e}"))
                })?;
                moves.0.push((old, new));
                state.skill_aliases.insert(entry.id.clone(), target.clone());
                entry.id.clone_from(target);
                entry.path = Path::new(&entry.path)
                    .with_file_name(target)
                    .display()
                    .to_string();
            }
            Ok(moves)
        })?;
        let count = pending.0.len();
        pending.0.clear();
        if count > 0 {
            tracing::info!(count, "restored marketplace skill ids");
        }
        self.reload()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(paths: &UserPaths) -> SkillsService {
        SkillsService::open_v2(SkillsRoots {
            builtin: paths.root.join("builtin"),
            user: paths.skills_user.clone(),
            marketplace: paths.skills_marketplace.clone(),
            workspace: None,
        })
        .unwrap()
        .with_state_root(&paths.root)
    }

    fn install(paths: &UserPaths, source: &Path, name: &str) -> String {
        std::fs::create_dir_all(source).unwrap();
        std::fs::write(
            source.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: metadata\n---\nOriginal body"),
        )
        .unwrap();
        // Seed the old layout without running the startup migration in between installs.
        SkillsService::open(None, &paths.skills_marketplace)
            .unwrap()
            .with_state_root(&paths.root)
            .install_from_dir(source)
            .unwrap()
            .id
    }

    #[test]
    fn migrates_once_and_resolves_history_until_uninstall() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = UserPaths::under(tmp.path());
        let old = install(&paths, tempfile::tempdir().unwrap().path(), "skill-creator");
        let store = LedgerStore::open(&paths);
        let before = store.entries().unwrap().pop().unwrap();
        let mut svc = open(&paths);
        let after = store.entries().unwrap().pop().unwrap();
        assert_eq!(after.id, "skill-creator");
        assert_eq!(before.installed_at, after.installed_at);
        assert_eq!(after.source, before.source);
        assert!(!before.absolute_path(&paths.root).unwrap().exists());
        assert!(after
            .absolute_path(&paths.root)
            .unwrap()
            .join("SKILL.md")
            .is_file());
        assert_eq!(svc.list().len(), 1);
        assert_eq!(svc.list()[0].id, "skill-creator");
        assert!(svc.activate(&old).unwrap().body.contains("Original body"));
        svc.reload().unwrap();
        let registry = svc.catalog_snapshot().unwrap().registry;
        let output = registry.body_for_invoke(&old, None).unwrap();
        assert_eq!(output.id, "skill-creator");
        assert!(output.base_dir.unwrap().ends_with("skill-creator"));
        install(&paths, &tmp.path().join("skill-creator"), "skill-creator");
        let mut reopened = open(&paths);
        assert_eq!(reopened.list().len(), 1);
        assert!(reopened.activate(&old).is_some());
        assert!(reopened.uninstall("skill-creator").unwrap());
        assert!(reopened.activate(&old).is_none());
        assert!(store.read().unwrap().skill_aliases.is_empty());
    }

    #[test]
    fn leaves_unrelated_and_conflicting_installs_in_place() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = UserPaths::under(tmp.path());
        let ids = [
            install(
                &paths,
                &tmp.path().join(".tmp123456"),
                "normal-local-folder",
            ),
            install(&paths, &tmp.path().join("existing"), "existing"),
            install(&paths, tempfile::tempdir().unwrap().path(), "existing"),
            install(&paths, tempfile::tempdir().unwrap().path(), "NUL"),
            install(&paths, tempfile::tempdir().unwrap().path(), "duplicate"),
            install(&paths, tempfile::tempdir().unwrap().path(), "duplicate"),
        ];
        let svc = open(&paths);
        assert_eq!(svc.list().len(), ids.len());
        for id in ids {
            assert!(paths.skills_marketplace.join(id).join("SKILL.md").is_file());
        }
        assert!(LedgerStore::open(&paths)
            .read()
            .unwrap()
            .skill_aliases
            .is_empty());
    }

    #[test]
    fn a_user_override_cannot_answer_a_historical_installed_id() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = UserPaths::under(tmp.path());
        let old = install(&paths, tempfile::tempdir().unwrap().path(), "demo");
        let mut svc = open(&paths);
        assert!(svc.activate(&old).is_some());
        let user = paths.skills_user.join("demo");
        std::fs::create_dir_all(&user).unwrap();
        std::fs::write(user.join("SKILL.md"), "User override").unwrap();
        svc.reload().unwrap();
        assert!(svc.activate("demo").unwrap().body.contains("User override"));
        assert!(svc.activate(&old).is_none());
    }
}
