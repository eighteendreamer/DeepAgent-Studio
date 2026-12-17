//! The knowledge base façade: vaults (markdown truth) + a contextual-retrieval
//! index + capture/update logic.
//!
//! Retrieval reuses [`deepagent_memory::ContextualRetriever`] at the **chunk**
//! level (chunk → contextualize → embed → BM25 → RRF → rerank). The on-disk
//! `.md` files are the only source of truth; the index is a derived artifact
//! updated when active entries change.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use deepagent_core::error::{CoreError, Result};
use deepagent_memory::{
    cosine_similarity, ContextualRetriever, Embedder, HeadingContextualizer, RetrievedChunk,
    ScoreReranker,
};

use crate::entry::{EntryKind, KnowledgeEntry, Scope};
use crate::vault::{Vault, VaultLock, VaultSnapshot};

/// Tunables for passive injection and retrieval.
#[derive(Debug, Clone)]
pub struct KnowledgeConfig {
    /// Minimum normalized rerank score `[0,1]` for passive injection.
    pub min_score: f32,
    /// Maximum number of entries injected passively per turn.
    pub max_inject: usize,
    /// Approximate token budget for the injected block.
    pub max_inject_tokens: usize,
    /// Whether passive injection is enabled.
    pub passive_enabled: bool,
    /// Whether session auto-capture (recovery → active knowledge) is enabled.
    pub auto_capture_enabled: bool,
}

impl Default for KnowledgeConfig {
    fn default() -> Self {
        Self {
            min_score: 0.30,
            max_inject: 3,
            max_inject_tokens: 1200,
            passive_enabled: true,
            auto_capture_enabled: true,
        }
    }
}

/// One retrieval hit: the entry, its score, and the best-matching excerpt.
#[derive(Debug, Clone)]
pub struct KnowledgeHit {
    /// The matched entry.
    pub entry: KnowledgeEntry,
    /// Normalized rerank score in `[0,1]`.
    pub score: f32,
    /// The matching chunk text (for display / injection).
    pub excerpt: String,
}

/// A write request (from the `knowledge_write` tool or the UI).
#[derive(Debug, Clone)]
pub struct KnowledgeDraft {
    /// Entry title.
    pub title: String,
    /// Markdown body.
    pub body: String,
    /// Entry kind.
    pub kind: EntryKind,
    /// Tags.
    pub tags: Vec<String>,
    /// Originating session id, if any.
    pub source_session: Option<String>,
    /// Target vault scope (defaults to project at the call site).
    pub scope: Scope,
    /// Memory tier for [`EntryKind::Memory`] drafts; ordinary notes leave it
    /// `None` so their files stay byte-stable.
    pub tier: Option<String>,
    /// Baseline importance for recall ranking.
    pub importance: Option<f32>,
}

/// The composite, globally-unique id for an entry across vaults.
fn uid(scope: Scope, id: &str) -> String {
    format!("{}:{}", scope.label(), id)
}

/// Normalize a title for dedup comparison (case/space-insensitive).
fn norm_title(title: &str) -> String {
    title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn conflict(scope: Scope, id: &str) -> CoreError {
    tracing::warn!(
        scope = scope.label(),
        id,
        "knowledge version conflict; reload required"
    );
    CoreError::Persistence(format!(
        "knowledge version conflict for {}:{id}; reload before retrying",
        scope.label()
    ))
}

fn check_version(
    scope: Scope,
    id: &str,
    expected: &BTreeMap<String, String>,
    current: &BTreeMap<String, String>,
) -> Result<()> {
    if !expected.contains_key(id) || expected.get(id) != current.get(id) {
        return Err(conflict(scope, id));
    }
    Ok(())
}

fn prepare_write(
    vault: &Vault,
    draft: KnowledgeDraft,
    now_ms: i64,
    expected: &VaultSnapshot,
    current: &VaultSnapshot,
    promoting: Option<&str>,
) -> Result<KnowledgeEntry> {
    let title = norm_title(&draft.title);
    let find = |files: &BTreeMap<String, String>| {
        files
            .iter()
            .map(|(id, raw)| KnowledgeEntry::from_markdown(id, draft.scope, raw))
            .find(|entry| norm_title(&entry.title) == title)
    };
    let observed = find(&expected.active);
    let (id, created_at) = if let Some(entry) = observed {
        check_version(draft.scope, &entry.id, &expected.active, &current.active)?;
        (entry.id, entry.created_at)
    } else {
        if let Some(entry) = find(&current.active) {
            return Err(conflict(draft.scope, &entry.id));
        }
        let ids = current
            .active
            .keys()
            .chain(
                current
                    .drafts
                    .keys()
                    .filter(|id| Some(id.as_str()) != promoting),
            )
            .cloned()
            .collect();
        (vault.allocate_id(&draft.title, ids, promoting)?, now_ms)
    };
    Ok(KnowledgeEntry {
        id,
        title: draft.title,
        body: draft.body,
        kind: draft.kind,
        tags: draft.tags,
        source_session: draft.source_session,
        scope: draft.scope,
        tier: draft.tier,
        importance: draft.importance,
        created_at,
        updated_at: now_ms,
        status: crate::entry::EntryStatus::Active,
    })
}

/// Rough token estimate for budget control (chars/4, min 1).
fn estimate_tokens(s: &str) -> usize {
    (s.chars().count() / 4).max(1)
}

/// What one consolidation pass changed, in composite uids.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConsolidationReport {
    /// Entries moved to the vault's superseded archive.
    pub superseded: Vec<String>,
    /// Surviving entries rewritten with merged text or tags.
    pub rewritten: Vec<String>,
}

impl ConsolidationReport {
    /// Whether nothing changed, which is what makes a second pass a no-op.
    pub fn is_empty(&self) -> bool {
        self.superseded.is_empty() && self.rewritten.is_empty()
    }

    /// One line for a durable note or a log.
    pub fn summary(&self) -> String {
        format!(
            "memory consolidation: {} merged, {} rewritten",
            self.superseded.len(),
            self.rewritten.len()
        )
    }
}

/// A body must be at least this long (in significant characters) before containing
/// another one proves anything. Short text fits inside unrelated sentences.
const MIN_CONTAINED_CHARS: usize = 24;

/// Body text reduced to the characters that carry meaning: lowercased, with
/// whitespace and punctuation dropped. Two records of one decision differ in
/// exactly those discarded characters — a re-typed sentence, a trailing period —
/// while two different decisions never reduce to one containing the other.
fn normalized_body(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// Whether two entries record the same thing.
///
/// Deliberately not a similarity score: a measured Jaccard bar of 0.75 folded 200
/// template-written lessons — `lesson 12 …`, `lesson 13 …`, one digit apart — into
/// a single entry, and near-identical wording is exactly how auto-capture writes a
/// *family* of distinct lessons. Containment states something checkable instead:
/// one record repeats the other's text in full and adds detail, so it is the same
/// decision written twice. Where containment does not hold the pass leaves both
/// entries alone, because an unmerged duplicate is noise while a wrong merge is
/// lost memory.
fn is_duplicate(a: &KnowledgeEntry, b: &KnowledgeEntry) -> bool {
    if a.scope != b.scope || a.kind != b.kind {
        return false;
    }
    if norm_title(&a.title) == norm_title(&b.title) {
        return true;
    }
    let left = normalized_body(&a.body);
    let right = normalized_body(&b.body);
    let (shorter, longer) = if left.len() <= right.len() {
        (&left, &right)
    } else {
        (&right, &left)
    };
    shorter.len() >= MIN_CONTAINED_CHARS && longer.contains(shorter.as_str())
}

/// The newest entry of a cluster: what a reader would have written last.
fn pick_survivor(group: &[KnowledgeEntry]) -> &KnowledgeEntry {
    group
        .iter()
        .min_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| {
                    b.importance
                        .unwrap_or_default()
                        .total_cmp(&a.importance.unwrap_or_default())
                })
                .then_with(|| a.id.cmp(&b.id))
        })
        .expect("a cluster is never empty")
}

/// Fold a cluster into `survivor`: union the tags, keep the strongest
/// importance, and append only lines the survivor does not already carry.
fn merge_into(mut survivor: KnowledgeEntry, group: &[KnowledgeEntry]) -> KnowledgeEntry {
    let mut seen: BTreeSet<String> = survivor
        .body
        .lines()
        .map(|line| line.trim().to_string())
        .collect();
    let mut tags: BTreeSet<String> = survivor.tags.iter().cloned().collect();
    let mut importance = survivor.importance;
    let mut created_at = survivor.created_at;
    for member in group {
        if member.id == survivor.id {
            continue;
        }
        for line in member.body.lines() {
            let trimmed = line.trim().to_string();
            if trimmed.is_empty() || !seen.insert(trimmed.clone()) {
                continue;
            }
            survivor.body.push('\n');
            survivor.body.push_str(&trimmed);
        }
        tags.extend(member.tags.iter().cloned());
        if let Some(weight) = member.importance {
            importance = Some(importance.map_or(weight, |current| current.max(weight)));
        }
        created_at = created_at.min(member.created_at);
    }
    survivor.tags = tags.into_iter().collect();
    survivor.importance = importance;
    survivor.created_at = created_at;
    survivor
}

type Retriever<E> = ContextualRetriever<E, HeadingContextualizer, ScoreReranker>;

/// In-memory projection of one vault scope, including pending drafts.
///
/// This is derived index data, not another store. A host with several project
/// views of the same global vault can publish a mutation without rescanning
/// disk or copying entries from another project's private scope.
#[derive(Debug, Clone, PartialEq)]
pub struct KnowledgeScopeSnapshot {
    scope: Scope,
    files: Arc<VaultSnapshot>,
}

#[derive(Clone)]
struct IndexedEntry {
    entry: KnowledgeEntry,
    folded: String,
}

fn folded_text(entry: &KnowledgeEntry) -> String {
    let mut text = entry.title.to_lowercase();
    for field in entry.tags.iter().chain([&entry.body]) {
        text.push('\0');
        text.push_str(&field.to_lowercase());
    }
    text.shrink_to_fit();
    text
}

/// The knowledge base: one or more vaults plus a derived retrieval index.
#[derive(Clone)]
pub struct KnowledgeBase<E: Embedder + Clone> {
    vaults: Vec<Vault>,
    config: KnowledgeConfig,
    embedder: E,
    /// uid (`scope:slug`) → entry.
    entries: BTreeMap<String, IndexedEntry>,
    /// uid (`scope:slug`) → pending draft. Kept entirely OUT of the retrieval
    /// index so drafts never leak into passive injection or search.
    drafts: BTreeMap<String, KnowledgeEntry>,
    /// Read versions travel with the derived index, including same-host views.
    files: BTreeMap<&'static str, Arc<VaultSnapshot>>,
    retriever: Retriever<E>,
}

impl<E: Embedder + Clone> KnowledgeBase<E> {
    /// Build a knowledge base over `vaults` using `embedder` and `config`.
    /// Call [`KnowledgeBase::load_all`] to populate it from disk.
    pub fn new(vaults: Vec<Vault>, embedder: E, config: KnowledgeConfig) -> Self {
        let retriever = ContextualRetriever::new(embedder.clone(), HeadingContextualizer);
        Self {
            vaults,
            config,
            embedder,
            entries: BTreeMap::new(),
            drafts: BTreeMap::new(),
            files: BTreeMap::new(),
            retriever,
        }
    }

    /// Scan every vault and reconcile the index. Returns the number of active
    /// entries. Drafts are loaded into a separate map and are NOT indexed.
    pub fn load_all(&mut self) -> Result<usize> {
        let mut scans = Vec::with_capacity(self.vaults.len());
        for vault in &self.vaults {
            // Do not materialize a missing project just to read it (H-51).
            let _lock = if vault
                .root()
                .try_exists()
                .map_err(|e| CoreError::Persistence(format!("inspect knowledge vault: {e}")))?
            {
                Some(vault.lock()?)
            } else {
                None
            };
            scans.push((vault.scope(), Arc::new(vault.snapshot(false)?)));
        }
        self.publish(scans);
        Ok(self.entries.len())
    }

    /// Share the immutable file contents belonging to exactly one scope.
    pub fn scope_snapshot(&self, scope: Scope) -> KnowledgeScopeSnapshot {
        KnowledgeScopeSnapshot {
            scope,
            files: self.files.get(scope.label()).cloned().unwrap_or_default(),
        }
    }

    /// Synchronize a view of the **same vault** from its host-owned projection.
    /// Other scopes, vault paths and configuration are unchanged; no disk I/O
    /// occurs. Callers must serialize mutations of the shared vault itself.
    pub fn apply_scope_snapshot(&mut self, snapshot: &KnowledgeScopeSnapshot) {
        self.publish([(snapshot.scope, snapshot.files.clone())]);
    }

    /// Apply only changed files after every requested vault has been read successfully.
    fn publish(&mut self, scans: impl IntoIterator<Item = (Scope, Arc<VaultSnapshot>)>) {
        let mut changed = Vec::new();
        for (scope, files) in scans {
            let old = self.files.entry(scope.label()).or_default();
            if *old == files {
                continue;
            }
            for id in old
                .drafts
                .keys()
                .filter(|id| !files.drafts.contains_key(*id))
            {
                self.drafts.remove(&uid(scope, id));
            }
            for (id, raw) in &files.drafts {
                if old.drafts.get(id) != Some(raw) {
                    let mut entry = KnowledgeEntry::from_markdown(id, scope, raw);
                    entry.status = crate::entry::EntryStatus::Draft;
                    self.drafts.insert(uid(scope, id), entry);
                }
            }
            for id in old
                .active
                .keys()
                .filter(|id| !files.active.contains_key(*id))
            {
                let key = uid(scope, id);
                self.entries.remove(&key);
                changed.push(key);
            }
            for (id, raw) in &files.active {
                if old.active.get(id) == Some(raw) {
                    continue;
                }
                let key = uid(scope, id);
                let entry = KnowledgeEntry::from_markdown(id, scope, raw);
                if let Some(prior) = self.entries.get_mut(&key) {
                    if prior.entry.title == entry.title
                        && prior.entry.tags == entry.tags
                        && prior.entry.body == entry.body
                    {
                        prior.entry = entry;
                        continue;
                    }
                }
                let folded = folded_text(&entry);
                self.entries
                    .insert(key.clone(), IndexedEntry { entry, folded });
                changed.push(key);
            }
            *old = files;
        }
        // Many inserts/deletions would repeatedly shift the same chunk ranges.
        if changed.len() > 32 {
            self.rebuild_index();
        } else {
            for id in changed {
                let replacement = self
                    .entries
                    .get(&id)
                    .map(|row| (row.entry.title.as_str(), row.entry.searchable_text()));
                self.retriever.replace_ordered_document(
                    &id,
                    replacement
                        .as_ref()
                        .map(|(title, text)| (*title, text.as_str())),
                );
            }
        }
    }

    /// One synchronous read/decide/commit boundary for every knowledge mutation.
    /// A conflict does not refresh the expected version: a blind retry must not
    /// become permission to overwrite the competing author's new content.
    fn mutate_scope<T>(
        &mut self,
        scope: Scope,
        operation: impl FnOnce(&Vault, &VaultLock, &VaultSnapshot, &VaultSnapshot) -> Result<T>,
    ) -> Result<T> {
        let vault = self.vault_for(scope).cloned().ok_or_else(|| {
            CoreError::invalid(format!("no vault configured for scope {}", scope.label()))
        })?;
        let lock = vault.lock()?;
        let before = vault.snapshot(true)?;
        let empty = VaultSnapshot::default();
        let expected = self
            .files
            .get(scope.label())
            .map(Arc::as_ref)
            .unwrap_or(&empty);
        let outcome = operation(&vault, &lock, expected, &before);
        match vault.snapshot(true) {
            Ok(after) => {
                if outcome.is_ok() || after != before {
                    self.publish([(scope, Arc::new(after))]);
                }
            }
            Err(refresh) => {
                // Never retain stale overwrite credentials after an uncertain
                // commit. Reads are invalidated and an explicit reload is needed.
                self.publish([(scope, Arc::default())]);
                let cause = outcome
                    .err()
                    .map(|e| e.to_string())
                    .unwrap_or_else(|| "mutation committed".into());
                return Err(CoreError::Persistence(format!(
                    "{cause}; knowledge cache refresh failed: {refresh}; reload required"
                )));
            }
        }
        outcome
    }

    /// Rebuild the retrieval index from the current entry set.
    fn rebuild_index(&mut self) {
        let rows = self.entries.iter().collect::<Vec<_>>();
        self.retriever = Retriever::from_documents(self.embedder.clone(), &rows, |(id, row)| {
            (
                id.as_str(),
                row.entry.title.as_str(),
                row.entry.searchable_text(),
            )
        });
    }

    /// Retrieve entries for `query`, best first, at most `limit` distinct
    /// entries. Optionally filter by `kind`. Read-only and concurrency-safe.
    ///
    /// Candidate recall uses the contextual retriever (so BM25 exact-match
    /// tokens like command names / config keys still surface), but the returned
    /// `score` is an **absolute** query↔entry cosine similarity in `[0,1]`, so
    /// it is a valid threshold gate for passive injection (the retriever's own
    /// score is only relative within a single query and cannot be thresholded).
    pub fn search(&self, query: &str, kind: Option<EntryKind>, limit: usize) -> Vec<KnowledgeHit> {
        self.search_scoped(query, kind, None, limit)
    }

    /// Search the selected vault using the original derived index. `None`
    /// explicitly retains the existing project + global search behavior.
    pub fn search_scoped(
        &self,
        query: &str,
        kind: Option<EntryKind>,
        scope: Option<Scope>,
        limit: usize,
    ) -> Vec<KnowledgeHit> {
        if limit == 0 || query.trim().is_empty() || self.entries.is_empty() {
            return Vec::new();
        }
        // Pull extra chunks so per-entry dedup still fills `limit` entries.
        let pool = (limit.saturating_mul(3)).max(10);
        let chunks = self.retriever.retrieve_filtered(query, pool, |id| {
            self.get(id).is_some_and(|entry| {
                scope.is_none_or(|scope| entry.scope == scope)
                    && kind.is_none_or(|kind| entry.kind == kind)
            })
        });

        let query_vec = self.embedder.embed(query);
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut hits: Vec<KnowledgeHit> = Vec::new();
        for chunk in chunks {
            let key = &chunk.doc_id;
            if seen.contains(key) {
                continue; // keep only the top-scoring chunk per entry
            }
            let Some(entry) = self.get(key) else {
                continue;
            };
            seen.insert(key.clone());
            // Absolute relevance: cosine of query vs the matched excerpt,
            // clamped to [0,1] (hashing embeddings are non-negative so cosine
            // is already in [0,1], but clamp defensively).
            let excerpt = excerpt_of(&chunk);
            let score =
                cosine_similarity(&query_vec, &self.embedder.embed(&excerpt)).clamp(0.0, 1.0);
            hits.push(KnowledgeHit {
                entry: entry.clone(),
                score,
                excerpt,
            });
        }
        // Order by absolute score, best first, then cap to `limit`.
        hits.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        hits.truncate(limit);
        hits
    }

    /// Select relevant, unsurfaced excerpts under the passive retrieval budget.
    pub fn passive_hits(&self, query: &str, already_surfaced: &[String]) -> Vec<KnowledgeHit> {
        if !self.config.passive_enabled || self.config.max_inject == 0 {
            return Vec::new();
        }
        let candidates = self.search(
            query,
            None,
            self.config
                .max_inject
                .saturating_add(already_surfaced.len()),
        );
        let mut chosen = Vec::new();
        let mut tokens = 0usize;
        for hit in candidates {
            if hit.score < self.config.min_score
                || already_surfaced.contains(&uid(hit.entry.scope, &hit.entry.id))
                || hit.excerpt.trim().is_empty()
            {
                continue;
            }
            let cost = estimate_tokens(&hit.excerpt);
            if !chosen.is_empty() && tokens + cost > self.config.max_inject_tokens {
                break;
            }
            tokens += cost;
            chosen.push(hit);
            if chosen.len() >= self.config.max_inject {
                break;
            }
        }
        chosen
    }

    /// Render passive hits as a source-cited knowledge block.
    pub fn passive_block(&self, query: &str) -> String {
        let chosen = self.passive_hits(query, &[]);
        if chosen.is_empty() {
            return String::new();
        }

        let mut out = String::from("# 相关知识 (knowledge base, retrieved)\n");
        // Age caveat computed before `chosen` is consumed by the loop.
        let ages: Vec<i64> = chosen.iter().map(|hit| hit.entry.updated_at).collect();
        for hit in chosen {
            out.push_str(&format!(
                "\n[source: {} ({}) · {}]\n{}\n",
                hit.entry.title,
                hit.entry.scope.label(),
                hit.entry.kind.label(),
                hit.excerpt.trim()
            ));
        }
        // One shared staleness rule for every injection path (see entry.rs).
        let now_ms = {
            use deepagent_core::clock::Clock as _;
            deepagent_core::clock::SystemClock.now().as_millis()
        };
        let note = crate::entry::block_staleness_note(&ages, now_ms);
        if !note.is_empty() {
            out.push('\n');
            out.push_str(&note);
            out.push('\n');
        }
        out.trim_end().to_string()
    }

    /// Create a new entry or update an existing one (same scope + normalized
    /// title). Writes the `.md` file and updates the index. Returns the entry.
    pub fn write(&mut self, draft: KnowledgeDraft, now_ms: i64) -> Result<KnowledgeEntry> {
        if draft.title.trim().is_empty() {
            return Err(CoreError::invalid("knowledge entry title is empty"));
        }
        self.mutate_scope(draft.scope, |vault, lock, expected, current| {
            let entry = prepare_write(vault, draft, now_ms, expected, current, None)?;
            lock.write(vault, &entry)?;
            Ok(entry)
        })
    }

    /// Fold duplicate long-term entries into one and archive the rest.
    ///
    /// Deterministic on purpose: this runs unattended after a turn, so every
    /// merged line is text that was already on disk, and nothing is deleted —
    /// the losers move to the vault's superseded archive and a human can put one
    /// back by hand. `exclude_session` keeps the entries the just-finished run
    /// wrote out of a pass that has no context for them.
    ///
    /// Clustering is single-linkage within one `(scope, kind)`: a group grows by
    /// any member matching. Transitive chains therefore merge as one decision,
    /// and the survivor is the newest entry, so the merged file is the one a
    /// reader would have written last.
    pub fn consolidate(
        &mut self,
        exclude_session: Option<&str>,
        now_ms: i64,
    ) -> Result<ConsolidationReport> {
        let mut report = ConsolidationReport::default();
        // Autonomous merges use the *current* contents, not cached candidates.
        // Hold one scope lock from the scan through all rewrites and archives.
        let scopes: Vec<_> = self.vaults.iter().map(Vault::scope).collect();
        for scope in scopes {
            self.mutate_scope(scope, |vault, lock, _, current| {
                let candidates = current
                    .active
                    .iter()
                    .map(|(id, raw)| KnowledgeEntry::from_markdown(id, scope, raw))
                    .filter(|entry| match (&entry.source_session, exclude_session) {
                        (Some(source), Some(excluded)) => source != excluded,
                        _ => true,
                    });
                let mut groups: Vec<Vec<KnowledgeEntry>> = Vec::new();
                for entry in candidates {
                    match groups
                        .iter_mut()
                        .find(|group| group.iter().any(|member| is_duplicate(member, &entry)))
                    {
                        Some(group) => group.push(entry),
                        None => groups.push(vec![entry]),
                    }
                }
                for group in groups.into_iter().filter(|group| group.len() > 1) {
                    let survivor = pick_survivor(&group).clone();
                    let mut merged = merge_into(survivor.clone(), &group);
                    if merged != survivor {
                        merged.updated_at = now_ms;
                        lock.write(vault, &merged)?;
                        report.rewritten.push(uid(scope, &merged.id));
                    }
                    for member in &group {
                        if member.id != survivor.id && lock.archive(vault, &member.id)? {
                            report.superseded.push(uid(scope, &member.id));
                        }
                    }
                }
                Ok(())
            })?;
        }
        Ok(report)
    }

    /// All entries, ordered by uid.
    pub fn list(&self) -> Vec<KnowledgeEntry> {
        self.active_entries().cloned().collect()
    }

    /// Borrow active entries in the same stable order as `list`, without copying bodies.
    pub fn active_entries(&self) -> impl ExactSizeIterator<Item = &KnowledgeEntry> {
        self.entries.values().map(|row| &row.entry)
    }

    /// Literal substring search within a single field, in the same order as the list.
    pub fn matching_entries(&self, query: &str) -> impl Iterator<Item = &KnowledgeEntry> {
        let needle = query.trim().to_lowercase();
        let has_separator = needle.contains('\0');
        self.entries.values().filter_map(move |row| {
            let entry = &row.entry;
            if needle.is_empty() {
                return Some(entry);
            }
            let found = if has_separator {
                std::iter::once(&entry.title)
                    .chain(&entry.tags)
                    .chain([&entry.body])
                    .any(|field| field.to_lowercase().contains(&needle))
            } else {
                row.folded.contains(&needle)
            };
            found.then_some(entry)
        })
    }

    /// Look up an entry by its composite uid (`scope:slug`).
    pub fn get(&self, uid_key: &str) -> Option<&KnowledgeEntry> {
        self.entries.get(uid_key).map(|row| &row.entry)
    }

    /// Delete an entry by composite uid. Removes the file and the index entry.
    pub fn delete(&mut self, uid_key: &str) -> Result<bool> {
        let Some(entry) = self.get(uid_key).cloned() else {
            return Ok(false);
        };
        self.mutate_scope(entry.scope, |vault, lock, expected, current| {
            if !current.active.contains_key(&entry.id) {
                return Ok(false);
            }
            check_version(entry.scope, &entry.id, &expected.active, &current.active)?;
            lock.delete(vault, &entry.id)
        })
    }

    /// Add a pending draft (from session auto-capture). Written to the vault's
    /// `.drafts/` subdir and kept OUT of the retrieval index. Returns the draft.
    pub fn add_draft(&mut self, draft: KnowledgeDraft, now_ms: i64) -> Result<KnowledgeEntry> {
        if draft.title.trim().is_empty() {
            return Err(CoreError::invalid("knowledge draft title is empty"));
        }
        self.mutate_scope(draft.scope, |vault, lock, _, current| {
            let ids = current
                .active
                .keys()
                .chain(current.drafts.keys())
                .cloned()
                .collect();
            let id = vault.allocate_id(&draft.title, ids, None)?;
            let entry = KnowledgeEntry {
                id,
                title: draft.title,
                kind: draft.kind,
                tags: draft.tags,
                created_at: now_ms,
                updated_at: now_ms,
                source_session: draft.source_session,
                scope: draft.scope,
                status: crate::entry::EntryStatus::Draft,
                tier: draft.tier,
                importance: draft.importance,
                body: draft.body,
            };
            lock.write_draft(vault, &entry)?;
            Ok(entry)
        })
    }

    /// All pending drafts, ordered by uid.
    pub fn list_drafts(&self) -> Vec<KnowledgeEntry> {
        self.drafts.values().cloned().collect()
    }

    /// Accept a draft by composite uid: remove it from the drafts area and
    /// persist it as a normal active entry (entering the index, honoring the
    /// same same-title dedup as `write`). Returns the promoted entry.
    pub fn accept_draft(&mut self, uid_key: &str, now_ms: i64) -> Result<KnowledgeEntry> {
        let Some(draft) = self.drafts.get(uid_key).cloned() else {
            return Err(CoreError::not_found(format!("draft not found: {uid_key}")));
        };
        self.mutate_scope(draft.scope, |vault, lock, expected, current| {
            check_version(draft.scope, &draft.id, &expected.drafts, &current.drafts)?;
            let entry = prepare_write(
                vault,
                KnowledgeDraft {
                    title: draft.title,
                    body: draft.body,
                    kind: draft.kind,
                    tags: draft.tags,
                    source_session: draft.source_session,
                    scope: draft.scope,
                    tier: draft.tier,
                    importance: draft.importance,
                },
                now_ms,
                expected,
                current,
                Some(&draft.id),
            )?;
            // Publish active first: a failed active write must not destroy the
            // source draft. A later delete failure is reconciled by mutate_scope.
            lock.write(vault, &entry)?;
            lock.delete_draft(vault, &draft.id)?;
            Ok(entry)
        })
    }

    /// Discard a draft by composite uid: delete its file and drop it. Returns
    /// whether a draft existed.
    pub fn discard_draft(&mut self, uid_key: &str) -> Result<bool> {
        let Some(draft) = self.drafts.get(uid_key).cloned() else {
            return Ok(false);
        };
        self.mutate_scope(draft.scope, |vault, lock, expected, current| {
            if !current.drafts.contains_key(&draft.id) {
                return Ok(false);
            }
            check_version(draft.scope, &draft.id, &expected.drafts, &current.drafts)?;
            lock.delete_draft(vault, &draft.id)
        })
    }

    /// Number of pending drafts.
    pub fn draft_count(&self) -> usize {
        self.drafts.len()
    }

    /// The retrieval/injection config.
    pub fn config(&self) -> &KnowledgeConfig {
        &self.config
    }

    /// Replace the config.
    pub fn set_config(&mut self, config: KnowledgeConfig) {
        self.config = config;
    }

    /// Toggle passive injection.
    pub fn set_passive_enabled(&mut self, on: bool) {
        self.config.passive_enabled = on;
    }

    /// Toggle session auto-capture.
    pub fn set_auto_capture_enabled(&mut self, on: bool) {
        self.config.auto_capture_enabled = on;
    }

    /// Number of loaded entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the base has no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn vault_for(&self, scope: Scope) -> Option<&Vault> {
        self.vaults.iter().find(|v| v.scope() == scope)
    }
}

/// The excerpt for a hit: the chunk text, trimmed.
fn excerpt_of(chunk: &RetrievedChunk) -> String {
    chunk.text.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use deepagent_memory::HashingEmbedder;

    fn base(tmp: &std::path::Path) -> KnowledgeBase<HashingEmbedder> {
        let project = Vault::new(tmp.join("proj"), Scope::Project);
        let global = Vault::new(tmp.join("glob"), Scope::Global);
        KnowledgeBase::new(
            vec![project, global],
            HashingEmbedder::default(),
            KnowledgeConfig::default(),
        )
    }

    fn draft(title: &str, body: &str, kind: EntryKind, scope: Scope) -> KnowledgeDraft {
        KnowledgeDraft {
            title: title.to_string(),
            body: body.to_string(),
            kind,
            tags: vec![],
            source_session: None,
            scope,
            tier: None,
            importance: None,
        }
    }

    #[test]
    fn scope_projection_replaces_only_shared_index_and_never_writes_target_vault() {
        let tmp = tempfile::tempdir().unwrap();
        let mut source = base(&tmp.path().join("source"));
        let mut target = base(&tmp.path().join("target"));
        let private = target
            .write(
                draft(
                    "Private",
                    "private evidence",
                    EntryKind::Note,
                    Scope::Project,
                ),
                1,
            )
            .unwrap();
        let shared = source
            .write(
                draft("Shared", "shared evidence", EntryKind::Note, Scope::Global),
                1,
            )
            .unwrap();
        let pending = source
            .add_draft(
                draft(
                    "Pending",
                    "pending evidence",
                    EntryKind::Memory,
                    Scope::Global,
                ),
                2,
            )
            .unwrap();
        target.apply_scope_snapshot(&source.scope_snapshot(Scope::Global));
        assert_eq!(
            target.get(&uid(Scope::Project, &private.id)),
            Some(&private)
        );
        assert_eq!(target.get(&uid(Scope::Global, &shared.id)), Some(&shared));
        assert_eq!(target.list_drafts(), vec![pending]);
        assert_eq!(
            target
                .search("shared evidence", Some(EntryKind::Note), 10)
                .len(),
            2
        );
        assert!(target
            .search("pending", Some(EntryKind::Memory), 10)
            .is_empty());
        assert!(
            !tmp.path().join("target/glob").exists(),
            "a projection is not a second persisted store"
        );
        source.delete(&uid(Scope::Global, &shared.id)).unwrap();
        target.apply_scope_snapshot(&source.scope_snapshot(Scope::Global));
        assert!(target.get(&uid(Scope::Global, &shared.id)).is_none());
        assert_eq!(
            target.get(&uid(Scope::Project, &private.id)),
            Some(&private)
        );
    }

    #[test]
    fn write_then_search_finds_entry() {
        let tmp = tempfile::tempdir().unwrap();
        let mut kb = base(tmp.path());
        kb.write(
            draft(
                "PowerShell pipe interrupted",
                "cargo test piped to Select-String often exits -1; redirect to a file instead.",
                EntryKind::Pitfall,
                Scope::Project,
            ),
            1000,
        )
        .unwrap();

        let hits = kb.search("powershell select-string exit", None, 5);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].entry.title, "PowerShell pipe interrupted");
        assert!(hits[0].score > 0.0);
    }

    #[test]
    fn h176_scope_and_kind_are_candidate_eligibility_not_final_hit_filters() {
        let tmp = tempfile::tempdir().unwrap();
        let mut kb = base(tmp.path());
        kb.write(
            draft(
                "Eligible",
                "needle extra words",
                EntryKind::Solution,
                Scope::Project,
            ),
            1,
        )
        .unwrap();
        for i in 0..70 {
            kb.write(
                draft(
                    &format!("Ineligible {i}"),
                    "needle",
                    EntryKind::Note,
                    if i % 2 == 0 {
                        Scope::Project
                    } else {
                        Scope::Global
                    },
                ),
                1,
            )
            .unwrap();
        }
        let hits = kb.search_scoped("needle", Some(EntryKind::Solution), Some(Scope::Project), 1);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].entry.title, "Eligible");
        assert!(kb
            .search_scoped("needle", Some(EntryKind::Solution), Some(Scope::Global), 1)
            .is_empty());
        assert!(!kb.search("needle", None, 1).is_empty());
        assert!(kb
            .search_scoped("needle", None, Some(Scope::Project), 0)
            .is_empty());
    }

    #[test]
    fn bm25_finds_exact_command_token() {
        let tmp = tempfile::tempdir().unwrap();
        let mut kb = base(tmp.path());
        kb.write(
            draft(
                "Offline workspace tests",
                "Run the backend suite with the exact command cargo test --workspace --offline.",
                EntryKind::Command,
                Scope::Project,
            ),
            1,
        )
        .unwrap();
        kb.write(
            draft(
                "Frontend styling",
                "Tailwind classes control button colors in the composer.",
                EntryKind::Note,
                Scope::Project,
            ),
            1,
        )
        .unwrap();

        let hits = kb.search("--offline", None, 3);
        assert!(!hits.is_empty());
        assert_eq!(hits[0].entry.title, "Offline workspace tests");
    }

    #[test]
    fn kind_filter_restricts_results() {
        let tmp = tempfile::tempdir().unwrap();
        let mut kb = base(tmp.path());
        kb.write(
            draft(
                "A command",
                "use git status often",
                EntryKind::Command,
                Scope::Project,
            ),
            1,
        )
        .unwrap();
        kb.write(
            draft(
                "A pitfall",
                "git status can be slow on huge repos",
                EntryKind::Pitfall,
                Scope::Project,
            ),
            1,
        )
        .unwrap();

        let only_cmd = kb.search("git status", Some(EntryKind::Command), 5);
        assert_eq!(only_cmd.len(), 1);
        assert_eq!(only_cmd[0].entry.kind, EntryKind::Command);
    }

    fn real_now_ms() -> i64 {
        use deepagent_core::clock::Clock as _;
        deepagent_core::clock::SystemClock.now().as_millis()
    }

    #[test]
    fn passive_block_carries_the_staleness_caveat_for_old_entries() {
        // A memory about code state is a point-in-time observation. Without the
        // caveat the model asserts it as fact — the failure Claude Code documented
        // after users reported stale file:line claims being trusted *more*
        // because they looked precise.
        let tmp = tempfile::tempdir().unwrap();
        let mut kb = base(tmp.path());
        let forty_seven_days = 47 * 86_400_000;
        kb.write(
            draft(
                "Build gate",
                "cargo test hangs without --offline behind the proxy",
                EntryKind::Pitfall,
                Scope::Project,
            ),
            real_now_ms() - forty_seven_days,
        )
        .unwrap();

        let block = kb.passive_block("cargo test hangs offline proxy");
        assert!(block.contains("cargo test hangs"), "{block}");
        assert!(
            block.contains("47 天") && block.contains("断言前先核对当前代码"),
            "stale entry must carry the caveat with a relative age: {block}"
        );
        assert!(
            !block.contains("1970") && !block.contains("2026-"),
            "the caveat uses a relative day count, not an absolute timestamp: {block}"
        );
    }

    #[test]
    fn passive_block_omits_the_caveat_for_fresh_entries() {
        // ≤1 day is noise, not information.
        let tmp = tempfile::tempdir().unwrap();
        let mut kb = base(tmp.path());
        kb.write(
            draft(
                "Build gate",
                "cargo test hangs without --offline behind the proxy",
                EntryKind::Pitfall,
                Scope::Project,
            ),
            real_now_ms() - 3_600_000,
        )
        .unwrap();

        let block = kb.passive_block("cargo test hangs offline proxy");
        assert!(block.contains("cargo test hangs"), "{block}");
        assert!(!block.contains("断言前先核对当前代码"), "{block}");
    }

    #[test]
    fn passive_block_threshold_filters_low_scores() {
        let tmp = tempfile::tempdir().unwrap();
        let mut kb = base(tmp.path());
        kb.set_config(KnowledgeConfig {
            min_score: 0.99, // impossibly high → nothing qualifies
            ..KnowledgeConfig::default()
        });
        kb.write(
            draft(
                "Note",
                "some content about deployment",
                EntryKind::Note,
                Scope::Project,
            ),
            1,
        )
        .unwrap();
        assert!(kb.passive_block("deployment").is_empty());
    }

    #[test]
    fn passive_block_renders_when_relevant() {
        let tmp = tempfile::tempdir().unwrap();
        let mut kb = base(tmp.path());
        kb.set_config(KnowledgeConfig {
            min_score: 0.0,
            ..KnowledgeConfig::default()
        });
        kb.write(
            draft(
                "Keyring backend fix",
                "On Windows the credential is stored under service deepagent-studio.",
                EntryKind::Solution,
                Scope::Project,
            ),
            1,
        )
        .unwrap();
        let block = kb.passive_block("windows keyring credential");
        assert!(block.contains("相关知识"));
        assert!(block.contains("[source: Keyring backend fix"));
    }

    #[test]
    fn passive_block_caps_at_max_inject() {
        let tmp = tempfile::tempdir().unwrap();
        let mut kb = base(tmp.path());
        kb.set_config(KnowledgeConfig {
            min_score: 0.0,
            max_inject: 2,
            ..KnowledgeConfig::default()
        });
        for i in 0..5 {
            kb.write(
                draft(
                    &format!("Deploy note {i}"),
                    "deployment pipeline notes and steps",
                    EntryKind::Note,
                    Scope::Project,
                ),
                1,
            )
            .unwrap();
        }
        let block = kb.passive_block("deployment pipeline");
        assert!(block.matches("[source:").count() <= 2);
    }

    #[test]
    fn write_dedup_is_idempotent_on_title() {
        let tmp = tempfile::tempdir().unwrap();
        let mut kb = base(tmp.path());
        let first = kb
            .write(
                draft("Same Title", "v1", EntryKind::Note, Scope::Project),
                1000,
            )
            .unwrap();
        let second = kb
            .write(
                draft(
                    "same title",
                    "v2 updated",
                    EntryKind::Solution,
                    Scope::Project,
                ),
                2000,
            )
            .unwrap();
        // Same file id, created_at preserved, updated_at refreshed.
        assert_eq!(first.id, second.id);
        assert_eq!(second.created_at, 1000);
        assert_eq!(second.updated_at, 2000);
        assert_eq!(kb.len(), 1);
        // Disk reflects exactly one file.
        let scoped: Vec<_> = Vault::new(tmp.path().join("proj"), Scope::Project)
            .scan()
            .unwrap();
        assert_eq!(scoped.len(), 1);
        assert!(scoped[0].body.contains("v2 updated"));
    }

    #[test]
    fn delete_removes_from_disk_and_index() {
        let tmp = tempfile::tempdir().unwrap();
        let mut kb = base(tmp.path());
        let e = kb
            .write(
                draft("To Delete", "body", EntryKind::Note, Scope::Project),
                1,
            )
            .unwrap();
        let key = format!("project:{}", e.id);
        assert!(kb.delete(&key).unwrap());
        assert!(kb.is_empty());
        assert!(kb.search("body", None, 5).is_empty());
        assert!(!kb.delete(&key).unwrap());
    }

    #[test]
    fn reload_skips_unchanged_content_but_detects_same_length_edits() {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        #[derive(Clone, Default)]
        struct Counting(Arc<AtomicUsize>);
        impl Embedder for Counting {
            fn dimensions(&self) -> usize {
                1
            }
            fn embed(&self, _: &str) -> Vec<f32> {
                self.0.fetch_add(1, Ordering::Relaxed);
                vec![1.]
            }
        }
        let tmp = tempfile::tempdir().unwrap();
        let model = Counting::default();
        let mut kb = KnowledgeBase::new(
            vec![Vault::new(tmp.path(), Scope::Global)],
            model.clone(),
            KnowledgeConfig::default(),
        );
        for i in 0..520 {
            std::fs::write(tmp.path().join(format!("row{i}.md")), "alpha").unwrap();
        }
        assert_eq!(kb.load_all().unwrap(), 520);
        let first = model.0.load(Ordering::Relaxed);
        assert!(first >= 520);
        kb.load_all().unwrap();
        assert_eq!(model.0.load(Ordering::Relaxed), first);
        std::fs::write(tmp.path().join("row0.md"), "delta").unwrap();
        kb.load_all().unwrap();
        assert_eq!(kb.get("global:row0").unwrap().body.trim(), "delta");
        assert_eq!(model.0.load(Ordering::Relaxed), first + 1);
        assert_eq!(kb.matching_entries("DELTA").count(), 1);
        assert_eq!(kb.matching_entries("alpha").count(), 519);
        kb.delete("global:row0").unwrap();
        assert_eq!(model.0.load(Ordering::Relaxed), first + 1);
        assert_eq!(kb.matching_entries("delta").count(), 0);
    }

    #[test]
    fn load_all_counts_both_vaults() {
        let tmp = tempfile::tempdir().unwrap();
        let mut kb = base(tmp.path());
        kb.write(
            draft("P", "project body", EntryKind::Note, Scope::Project),
            1,
        )
        .unwrap();
        kb.write(draft("G", "global body", EntryKind::Note, Scope::Global), 1)
            .unwrap();
        // Fresh base reloads from disk.
        let mut kb2 = base(tmp.path());
        let n = kb2.load_all().unwrap();
        assert_eq!(n, 2);
    }

    #[test]
    fn empty_safe() {
        let tmp = tempfile::tempdir().unwrap();
        let kb = base(tmp.path());
        assert!(kb.search("anything", None, 5).is_empty());
        assert!(kb.search("", None, 5).is_empty());
        assert!(kb.passive_block("anything").is_empty());
        assert!(kb.list().is_empty());
    }

    #[test]
    fn same_slug_across_scopes_coexist() {
        let tmp = tempfile::tempdir().unwrap();
        let mut kb = base(tmp.path());
        kb.write(
            draft("Shared", "project version", EntryKind::Note, Scope::Project),
            1,
        )
        .unwrap();
        kb.write(
            draft("Shared", "global version", EntryKind::Note, Scope::Global),
            1,
        )
        .unwrap();
        assert_eq!(kb.len(), 2);
        assert!(kb.get("project:shared").is_some());
        assert!(kb.get("global:shared").is_some());
    }

    #[test]
    fn drafts_excluded_from_search_and_passive() {
        let tmp = tempfile::tempdir().unwrap();
        let mut kb = base(tmp.path());
        kb.set_config(KnowledgeConfig {
            min_score: 0.0,
            ..KnowledgeConfig::default()
        });
        kb.add_draft(
            draft(
                "Draft about deployment pipeline",
                "deployment pipeline release steps and notes",
                EntryKind::Note,
                Scope::Project,
            ),
            1,
        )
        .unwrap();
        // Draft is listed as a draft...
        assert_eq!(kb.list_drafts().len(), 1);
        assert_eq!(kb.draft_count(), 1);
        // ...but never appears in search or passive injection (Property 10).
        assert!(kb.search("deployment pipeline release", None, 5).is_empty());
        assert!(kb.passive_block("deployment pipeline release").is_empty());
        assert!(kb.is_empty()); // no active entries
    }

    #[test]
    fn accept_draft_promotes_to_active_with_source() {
        let tmp = tempfile::tempdir().unwrap();
        let mut kb = base(tmp.path());
        let mut d = draft(
            "Recovered fix",
            "the fix that worked after retries",
            EntryKind::Solution,
            Scope::Project,
        );
        d.source_session = Some("ses_abc".into());
        let added = kb.add_draft(d, 1000).unwrap();
        let key = format!("project:{}", added.id);

        let promoted = kb.accept_draft(&key, 2000).unwrap();
        // Draft area emptied, active +1 (Property 13).
        assert_eq!(kb.draft_count(), 0);
        assert_eq!(kb.len(), 1);
        assert_eq!(promoted.source_session.as_deref(), Some("ses_abc"));
        // Now retrievable.
        kb.set_config(KnowledgeConfig {
            min_score: 0.0,
            ..KnowledgeConfig::default()
        });
        assert!(!kb.search("fix that worked retries", None, 5).is_empty());
        // Draft file is gone from disk.
        let drafts_on_disk = Vault::new(tmp.path().join("proj"), Scope::Project)
            .scan_drafts()
            .unwrap();
        assert!(drafts_on_disk.is_empty());
    }

    #[test]
    fn discard_draft_removes_without_promoting() {
        let tmp = tempfile::tempdir().unwrap();
        let mut kb = base(tmp.path());
        let added = kb
            .add_draft(
                draft("Throwaway", "not useful", EntryKind::Note, Scope::Project),
                1,
            )
            .unwrap();
        let key = format!("project:{}", added.id);
        assert!(kb.discard_draft(&key).unwrap());
        assert_eq!(kb.draft_count(), 0);
        assert!(kb.is_empty());
        assert!(!kb.discard_draft(&key).unwrap());
    }

    #[test]
    fn drafts_reload_from_disk_separately() {
        let tmp = tempfile::tempdir().unwrap();
        let mut kb = base(tmp.path());
        kb.write(
            draft("Active", "active body", EntryKind::Note, Scope::Project),
            1,
        )
        .unwrap();
        kb.add_draft(
            draft("Pending", "pending body", EntryKind::Note, Scope::Project),
            1,
        )
        .unwrap();
        // Fresh base over the same dirs: 1 active indexed, 1 draft isolated.
        let mut kb2 = base(tmp.path());
        let active_count = kb2.load_all().unwrap();
        assert_eq!(active_count, 1);
        assert_eq!(kb2.draft_count(), 1);
    }

    /// The duplicate rule, pinned on real entries: one decision written twice
    /// under reworded titles must fold, and two different pitfalls that share
    /// technical wording must not. These are the cases the threshold was measured
    /// against, so they are the ones that have to keep behaving.
    #[test]
    fn duplicate_rule_folds_reworded_copies_and_keeps_distinct_pitfalls() {
        let entry = |title: &str, body: &str| KnowledgeEntry {
            id: Vault::slug(title),
            title: title.to_string(),
            kind: EntryKind::Pitfall,
            tags: vec![],
            created_at: 1,
            updated_at: 1,
            source_session: None,
            scope: Scope::Project,
            status: crate::entry::EntryStatus::Active,
            tier: None,
            importance: None,
            body: body.to_string(),
        };
        let cargo_a = entry(
            "cargo 并行构建产生假错误",
            "本机 cargo 必须 -j1，并行构建会报出成百 prelude 假错误。",
        );
        let cargo_b = entry(
            "cargo 并行构建会假报错",
            "本机 cargo 必须 -j1，并行构建会报出成百 prelude 假错误，别再回退。",
        );
        let powershell = entry(
            "PowerShell 管道把退出码吞掉",
            "长命令重定向到文件再看，管道到 Select-String 会把崩溃报成退出码 0。",
        );
        assert!(
            is_duplicate(&cargo_a, &cargo_b),
            "one decision written twice must fold"
        );
        assert!(
            !is_duplicate(&cargo_a, &powershell),
            "shared technical wording is not the same decision"
        );
        // The family shape auto-capture actually produces: one template, one
        // detail differing. These must never fold together.
        let template = |index: usize| {
            entry(
                &format!("entry {index} about a distinct subsystem"),
                &format!(
                    "lesson {index}: the {index}th subsystem needs its own probe before the \
                     panel can be trusted, so record the offset and the retry count."
                ),
            )
        };
        let twelfth = template(12);
        let thirteenth = template(13);
        assert!(
            !is_duplicate(&twelfth, &thirteenth),
            "one-digit-apart lessons are two decisions, not one written twice"
        );
    }

    /// Measurement first: the pass is a pairwise scan and the service holds its
    /// in-process mutex for the whole body, so a slow scan is a stalled UI. This
    /// prints the elapsed time for a realistically-sized vault; the bound encoded
    /// here is that measurement with headroom.
    #[test]
    fn consolidation_cost_on_a_realistically_sized_vault() {
        let tmp = tempfile::tempdir().unwrap();
        let mut kb = base(tmp.path());
        for index in 0..200 {
            kb.write(
                draft(
                    &format!("entry {index} about a distinct subsystem"),
                    &format!(
                        "lesson {index}: the {index}th subsystem needs its own probe before \
                         the panel can be trusted, so record the offset and the retry count."
                    ),
                    EntryKind::Pitfall,
                    Scope::Project,
                ),
                1_000 + index,
            )
            .unwrap();
        }

        let started = std::time::Instant::now();
        let report = kb.consolidate(None, 9_000_000).unwrap();
        let elapsed = started.elapsed();
        eprintln!(
            "[consolidate-cost] 200 distinct entries took {:?}, merged {}",
            elapsed,
            report.superseded.len()
        );
        assert!(
            report.is_empty(),
            "200 distinct lessons must not fold into each other: {report:?}"
        );
        assert!(
            elapsed < std::time::Duration::from_millis(1_000),
            "the pass holds the service mutex, so {elapsed:?} would stall saves and search \
             (measured 187ms for this vault in a debug build)"
        );
    }

    #[test]
    fn consolidation_merges_duplicates_and_is_idempotent() {
        let tmp = tempfile::tempdir().unwrap();
        let mut kb = base(tmp.path());
        let mut older = draft(
            "cargo 并行构建产生假错误",
            "本机 cargo 必须 -j1，并行构建会报出成百 prelude 假错误。",
            EntryKind::Pitfall,
            Scope::Project,
        );
        older.tags = vec!["cargo".to_string()];
        kb.write(older, 1_000).unwrap();
        let mut newer = draft(
            "cargo 并行构建会假报错",
            "本机 cargo 必须 -j1，并行构建会报出成百 prelude 假错误，别再回退。",
            EntryKind::Pitfall,
            Scope::Project,
        );
        newer.tags = vec!["构建".to_string()];
        kb.write(newer, 2_000).unwrap();
        // An unrelated decision must not be folded in.
        kb.write(
            draft(
                "登录态验证",
                "绕不过守卫时用构建加 DOM 探针取证，并声明未目视的屏。",
                EntryKind::Pitfall,
                Scope::Project,
            ),
            3_000,
        )
        .unwrap();

        let report = kb.consolidate(None, 4_000).unwrap();
        assert_eq!(
            report.superseded.len(),
            1,
            "one duplicate folded: {report:?}"
        );
        assert_eq!(report.rewritten.len(), 1, "the survivor carries the merge");
        assert_eq!(kb.list().len(), 2, "the unrelated entry survives");

        let survivor = kb
            .list()
            .into_iter()
            .find(|entry| entry.title.contains("假报错"))
            .expect("the newest wording is the one that stays");
        assert!(
            survivor.tags.contains(&"cargo".to_string())
                && survivor.tags.contains(&"构建".to_string()),
            "tags from both copies must be kept: {:?}",
            survivor.tags
        );
        assert!(
            survivor.body.contains("别再回退"),
            "the survivor's own text must not be rewritten away: {}",
            survivor.body
        );
        assert_eq!(survivor.updated_at, 4_000);

        // The loser is archived rather than deleted, so the pass stays reversible.
        let archived = tmp.path().join("proj").join(".superseded");
        let files: Vec<_> = std::fs::read_dir(&archived)
            .expect("the archive directory exists")
            .filter_map(|entry| entry.ok())
            .collect();
        assert_eq!(files.len(), 1, "the duplicate is recoverable: {report:?}");

        let again = kb.consolidate(None, 5_000).unwrap();
        assert!(
            again.is_empty(),
            "a second pass must change nothing: {again:?}"
        );
    }

    #[test]
    fn consolidation_leaves_the_active_session_and_other_scopes_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let mut kb = base(tmp.path());
        let body = "本机 cargo 必须 -j1，并行构建会报出成百 prelude 假错误。";
        let mut just_written = draft("cargo 假错误", body, EntryKind::Pitfall, Scope::Project);
        just_written.source_session = Some("ses-active".to_string());
        kb.write(just_written, 1_000).unwrap();
        let older = draft(
            "cargo 并行构建会假报错",
            body,
            EntryKind::Pitfall,
            Scope::Global,
        );
        kb.write(older, 2_000).unwrap();

        // Same text, different scope: never one decision written twice.
        let report = kb.consolidate(Some("ses-active"), 3_000).unwrap();
        assert!(
            report.is_empty(),
            "scope isolation and the active session both hold entries back: {report:?}"
        );
        assert_eq!(kb.list().len(), 2);
    }
}
