//! The [`CrateManifest`]: a format-preserving editor for a member crate's `Cargo.toml`.

use std::fs;
use std::path::{Path, PathBuf};

use toml_edit::{
    Array, DocumentMut, InlineTable, Item, Key, RawString, Table, TableLike, Value, table, value,
};
use tracing::{debug, instrument, warn};

use crate::CliError;
use crate::helpers::{
    DependencySource, DependencyTable, DomainCargoFeature, DomainCrate, DomainDependency,
    FeatureListEdit, FeatureListGrowth, OFF_WASM,
};

/// A loaded, editable member-crate `Cargo.toml`, keeping comments, order and whitespace.
#[derive(Debug, Clone)]
pub(crate) struct CrateManifest {
    path: PathBuf,
    doc: DocumentMut,
}

impl CrateManifest {
    /// Load and parse the `Cargo.toml` at `path`.
    ///
    /// # Errors
    /// [`CliError::FileIo`] if it cannot be read, [`CliError::TomlSyntax`] if it is not valid TOML.
    #[instrument(skip_all, fields(path = %path.display()), err(Debug))]
    #[expect(clippy::cognitive_complexity, reason = "readability baseline")]
    pub(crate) fn load(path: &Path) -> Result<Self, CliError> {
        let text = fs::read_to_string(path).map_err(|e| CliError::file_io(path, e))?;
        Self::parse(path, &text)
    }

    /// Parse `text` as the `Cargo.toml` at `path`, which [`Self::save`] then writes: a manifest
    /// whose text was already read and edited before this edit.
    ///
    /// # Errors
    /// [`CliError::TomlSyntax`] if it is not valid TOML.
    pub(crate) fn parse(path: &Path, text: &str) -> Result<Self, CliError> {
        let doc = text
            .parse::<DocumentMut>()
            .map_err(|e| CliError::toml_syntax(path, e))?;
        Ok(Self {
            path: path.to_path_buf(),
            doc,
        })
    }

    pub(crate) fn package_name(&self) -> Option<&str> {
        self.doc
            .get("package")
            .and_then(|package| package.get("name"))
            .and_then(|name| name.as_str())
    }

    /// The names the `[dependencies]` table gives its entries, in the order it lists them; none
    /// when it has no such table.
    pub(crate) fn dependency_names(&self) -> Vec<String> {
        self.doc
            .get("dependencies")
            .and_then(|dependencies| dependencies.as_table_like())
            .map(|dependencies| {
                dependencies
                    .iter()
                    .map(|(name, _)| name.to_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Whether this manifest, read as a workspace root, declares `name` under `[workspace.dependencies]`.
    pub(crate) fn declares_workspace_dependency(&self, name: &str) -> bool {
        self.doc
            .get("workspace")
            .and_then(|workspace| workspace.get("dependencies"))
            .and_then(|dependencies| dependencies.get(name))
            .is_some()
    }

    /// Add `dep = { version, features }` unless a dependency of that name exists in any shape.
    ///
    /// # Errors
    /// [`CliError::TomlParse`] when the crate's `dependencies` entry is not a table.
    #[instrument(skip(self), fields(path = %self.path.display()), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    pub(crate) fn ensure_dependency(
        &mut self,
        name: &str,
        version: &str,
        features: &[&str],
    ) -> Result<(), CliError> {
        let mut inline = InlineTable::new();
        inline.insert("version", Value::from(version));
        if !features.is_empty() {
            inline.insert("features", Value::Array(features.iter().copied().collect()));
        }
        self.insert_dependency_unless_taken(name, inline)?;
        Ok(())
    }

    /// The entries the `[features]` table lists under `name`: `None` when it declares no such
    /// feature, and none when its definition is not a list. An entry that is not a string is
    /// not read; either case is logged.
    pub(crate) fn feature_entries(&self, name: &str) -> Option<Vec<String>> {
        let definition = self.doc.get("features")?.get(name)?;
        let Some(array) = definition.as_array() else {
            debug!(
                feature = name,
                "the feature's definition is not a list; read as listing nothing"
            );
            return Some(Vec::new());
        };
        let entries = strings_of(array, name);
        Some(entries.into_iter().map(str::to_owned).collect())
    }

    /// Writes `feature` into `[features]` as it is defined, creating the table when absent.
    ///
    /// # Errors
    /// [`CliError::TomlParse`] when the crate's `features` entry is not a table.
    #[instrument(skip(self), fields(path = %self.path.display()), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    pub(crate) fn insert_feature(&mut self, feature: DomainCargoFeature) -> Result<(), CliError> {
        let mut entries = Array::new();
        for entry in feature.entries() {
            entries.push(*entry);
        }
        self.features_mut()?
            .insert(feature.name(), value(Value::Array(entries)));
        debug!(feature = feature.name(), "added crate feature");
        Ok(())
    }

    /// Whether the crate takes `dependency` in its table, with every feature it enables. A
    /// feature entry that is not a string is not read, which is logged.
    pub(crate) fn has_domain_dependency(&self, dependency: DomainDependency) -> bool {
        let dependencies = match dependency.table() {
            DependencyTable::Everywhere => self.doc.get("dependencies"),
            DependencyTable::OffWasm => self
                .doc
                .get("target")
                .and_then(|target| target.get(OFF_WASM))
                .and_then(|cfg| cfg.get("dependencies")),
            DependencyTable::Build => self.doc.get("build-dependencies"),
        };
        let Some(item) = dependencies.and_then(|dependencies| dependencies.get(dependency.name()))
        else {
            return false;
        };
        let enabled = item
            .get("features")
            .and_then(Item::as_array)
            .map(|features| strings_of(features, dependency.name()))
            .unwrap_or_default();
        dependency
            .features()
            .iter()
            .all(|feature| enabled.contains(feature))
    }

    /// Adds `dependency` to its table, from the workspace when `from_workspace`, else from its
    /// [`DependencySource`]; one already there gains the features it lacks.
    ///
    /// # Errors
    /// [`CliError::TomlParse`] when the table it belongs in, or the dependency already there, is
    /// not a table.
    #[instrument(skip(self), fields(path = %self.path.display()), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    pub(crate) fn insert_domain_dependency(
        &mut self,
        dependency: DomainDependency,
        from_workspace: bool,
    ) -> Result<(), CliError> {
        let path = self.path.display().to_string();
        let dependencies = match dependency.table() {
            DependencyTable::Everywhere => self.dependencies_mut()?,
            DependencyTable::OffWasm => self.off_wasm_dependencies_mut()?,
            DependencyTable::Build => self.build_dependencies_mut()?,
        };
        match dependencies.get_mut(dependency.name()) {
            Some(item) => enable_features(item, dependency).ok_or_else(|| CliError::TomlParse {
                path,
                reason: format!(
                    "`{}` dependency is not a table or string",
                    dependency.name()
                ),
            }),
            None => {
                insert_dependency(dependencies, dependency, from_workspace);
                Ok(())
            }
        }
    }

    /// Ensure the `features` list the crate's `[dependencies]` gives `key` holds `feature`, in
    /// whatever shape the dependency is written: an inline table, its own `[dependencies.<key>]`
    /// table, a list over several lines. `growth` says where a missing feature goes and what
    /// becomes of a list that is not there ([`FeatureListGrowth`]); with
    /// [`FeatureListGrowth::FirstInExisting`], a dependency the crate does not take, or takes
    /// without a `features` list, is [`FeatureListEdit::NoList`] and left as it is. Each outcome
    /// is logged.
    ///
    /// # Errors
    /// With [`FeatureListGrowth::Appended`] only: [`CliError::TomlParse`] when the crate's
    /// `dependencies` entry is not a table, it has no `key` dependency, or that dependency is
    /// neither a table nor a version string.
    #[instrument(skip(self), fields(path = %self.path.display()), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    pub(crate) fn ensure_dependency_feature(
        &mut self,
        key: &str,
        feature: &str,
        growth: FeatureListGrowth,
    ) -> Result<FeatureListEdit, CliError> {
        let list = match growth {
            FeatureListGrowth::FirstInExisting => self
                .doc
                .get_mut("dependencies")
                .and_then(Item::as_table_like_mut)
                .and_then(|dependencies| dependencies.get_mut(key))
                .and_then(Item::as_table_like_mut)
                .and_then(|dependency| dependency.get_mut("features"))
                .and_then(Item::as_array_mut),
            FeatureListGrowth::Appended => {
                let path = self.path.display().to_string();
                let Some(item) = self.dependencies_mut()?.get_mut(key) else {
                    return Err(CliError::TomlParse {
                        path,
                        reason: format!("no `{key}` dependency to attach a feature to"),
                    });
                };
                let Some(list) = dependency_features_mut(item) else {
                    return Err(CliError::TomlParse {
                        path,
                        reason: format!("`{key}` dependency is not a table or string"),
                    });
                };
                Some(list)
            }
        };
        Ok(grow_logged(list, feature, growth))
    }

    /// Ensure the crate feature `name` of `[features]` holds `entry`. `growth` says where a
    /// missing entry goes and what becomes of a feature that is not declared
    /// ([`FeatureListGrowth`]); with [`FeatureListGrowth::FirstInExisting`], a feature the
    /// manifest does not declare is [`FeatureListEdit::NoList`] and left as it is. A feature
    /// defined as something other than a list is [`FeatureListEdit::NoList`] either way. Each
    /// outcome is logged.
    ///
    /// # Errors
    /// With [`FeatureListGrowth::Appended`] only: [`CliError::TomlParse`] when the crate's
    /// `features` entry is not a table.
    #[instrument(skip(self), fields(path = %self.path.display()), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    pub(crate) fn ensure_crate_feature(
        &mut self,
        name: &str,
        entry: &str,
        growth: FeatureListGrowth,
    ) -> Result<FeatureListEdit, CliError> {
        let definition = match growth {
            FeatureListGrowth::FirstInExisting => self
                .doc
                .get_mut("features")
                .and_then(Item::as_table_like_mut)
                .and_then(|features| features.get_mut(name)),
            FeatureListGrowth::Appended => Some(
                self.features_mut()?
                    .entry(name)
                    .or_insert_with(|| Item::Value(Value::Array(Array::new()))),
            ),
        };
        Ok(grow_logged(
            definition.and_then(Item::as_array_mut),
            entry,
            growth,
        ))
    }

    /// Declares `package` under this workspace root's `[workspace.dependencies]` by its path
    /// `dir`, right after the last domain crate the table declares (a `domain_*` entry), or at
    /// its end when it declares none.
    ///
    /// # Errors
    /// [`CliError::TomlParse`] when `workspace` or its `dependencies` entry is not a table.
    #[instrument(skip(self), fields(path = %self.path.display()))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "each tracing event's expansion is counted"
    )]
    pub(crate) fn declare_workspace_path_dependency(
        &mut self,
        package: &str,
        dir: &str,
    ) -> Result<(), CliError> {
        let path = self.path.clone();
        let dependencies = self
            .doc
            .entry("workspace")
            .or_insert_with(table)
            .as_table_mut()
            .ok_or_else(|| not_a_table("workspace", &path))?
            .entry("dependencies")
            .or_insert_with(table)
            .as_table_mut()
            .ok_or_else(|| not_a_table("workspace.dependencies", &path))?;
        let order: Vec<String> = dependencies.iter().map(|(key, _)| key.to_owned()).collect();
        let after = order.iter().rposition(|key| key.starts_with("domain_"));
        let mut inline = InlineTable::new();
        inline.insert("path", Value::from(dir));
        dependencies.insert(package, value(Value::InlineTable(inline)));
        if let Some(after) = after {
            // Twice each held position, so the new entry's odd rank sorts right after `after`.
            let rank = |key: &str| {
                order
                    .iter()
                    .position(|held| held == key)
                    .map_or(after * 2 + 1, |at| at * 2)
            };
            dependencies.sort_values_by(|a, _, b, _| rank(a.get()).cmp(&rank(b.get())));
        }
        debug!(
            package,
            dir,
            after_a_domain = after.is_some(),
            "declared a workspace dependency"
        );
        Ok(())
    }

    /// Lists each of `members` in the workspace root `Cargo.toml` at `path`, reading it once and
    /// writing it once, so a failed edit leaves it as it was; see
    /// [`Self::ensure_workspace_member`] for how each is listed.
    ///
    /// # Errors
    /// [`CliError::FileIo`] if it cannot be read or written, [`CliError::TomlSyntax`] if it is not
    /// valid TOML, or [`CliError::TomlParse`] when `workspace` is not a table or its `members` is
    /// not an array.
    #[instrument(skip_all, fields(path = %path.display(), members = members.len()))]
    pub(crate) fn list_workspace_members(
        path: &Path,
        members: &[impl AsRef<str>],
    ) -> Result<(), CliError> {
        let mut workspace = Self::load(path)?;
        for member in members {
            workspace.ensure_workspace_member(member.as_ref())?;
        }
        workspace.save()
    }

    /// Lists `member` in this workspace root's `[workspace] members`, keeping the layout; the
    /// table and the array are created when absent. A member an entry already covers, by its
    /// path or as cargo reads a glob, segment by segment with `*` and `?`, is not listed again,
    /// which is logged.
    ///
    /// # Errors
    /// [`CliError::TomlParse`] when `workspace` is not a table or its `members` is not an array.
    #[instrument(skip(self), fields(path = %self.path.display()))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "each tracing event's expansion is counted"
    )]
    pub(crate) fn ensure_workspace_member(&mut self, member: &str) -> Result<(), CliError> {
        let path = self.path.clone();
        let members = self
            .doc
            .entry("workspace")
            .or_insert_with(table)
            .as_table_mut()
            .ok_or_else(|| not_a_table("workspace", &path))?
            .entry("members")
            .or_insert_with(|| Item::Value(Value::Array(Array::new())))
            .as_array_mut()
            .ok_or_else(|| CliError::TomlParse {
                path: path.display().to_string(),
                reason: "`workspace.members` is not an array".to_owned(),
            })?;
        if let Some(entry) = members
            .iter()
            .filter_map(Value::as_str)
            .find(|entry| covers(entry, member))
        {
            debug!(member, entry, "workspace member already covered; no change");
            return Ok(());
        }
        members.push(member);
        debug!(member, "listed a workspace member");
        Ok(())
    }

    /// Adds `name = { workspace = true }` to `[dependencies]`; one the crate already takes, in
    /// any shape, is kept, which is logged. Whether it was added.
    ///
    /// # Errors
    /// [`CliError::TomlParse`] when the crate's `dependencies` entry is not a table.
    #[instrument(skip(self), fields(path = %self.path.display()))]
    pub(crate) fn ensure_workspace_dependency(&mut self, name: &str) -> Result<bool, CliError> {
        self.insert_dependency_unless_taken(name, workspace_dependency(&[]))
    }

    /// Adds a dependency on `domain` asking for `features` to a crate `depth` directories below
    /// the workspace root, as [`DomainCrate::dependency_entry`] spells it: through the workspace
    /// when it is a workspace dependency, by path under the alias `domain` otherwise. One the
    /// crate already takes, in any shape, is kept, which is logged. Whether it was added.
    ///
    /// # Errors
    /// [`CliError::TomlParse`] when the crate's `dependencies` entry is not a table.
    #[instrument(skip(self), fields(path = %self.path.display(), package = domain.package()))]
    pub(crate) fn ensure_domain_dependency(
        &mut self,
        domain: &DomainCrate,
        depth: usize,
        features: &[&str],
    ) -> Result<bool, CliError> {
        let entry = domain.dependency_entry(depth, features);
        self.insert_dependency_unless_taken(domain.dependency_key(), entry)
    }

    /// Depends on `added` through the workspace as the crate depends on `beside`: with the
    /// features its `[dependencies]` line asks of `beside`, and with a `"<added>/<feature>"`
    /// after each `"<beside>/<feature>"` entry of a `[features]` list. Only a feature `mirrored`
    /// reads as one of its own is asked of `added`; one it does not is left out, which is logged.
    ///
    /// The features now asked of `added`, as `mirrored` reads them, each once, in the order
    /// first met; `None`, with nothing changed, when the crate takes no dependency `beside`. A
    /// crate that already takes `added` is left as it is, which is logged, and answers the
    /// features it asks of it that `mirrored` reads; any other is logged as left out. A
    /// `[features]` entry that is not a list is skipped, which is logged.
    ///
    /// # Errors
    /// [`CliError::TomlParse`] when the crate's `dependencies` or `features` entry is not a
    /// table.
    #[instrument(skip(self, mirrored), fields(path = %self.path.display()))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "each tracing event's expansion is counted"
    )]
    pub(crate) fn depend_as_on<F: PartialEq>(
        &mut self,
        beside: &str,
        added: &str,
        mirrored: impl Fn(&str) -> Option<F>,
    ) -> Result<Option<Vec<F>>, CliError> {
        let Some(line) = self
            .doc
            .get("dependencies")
            .and_then(|deps| deps.get(beside))
        else {
            debug!(
                beside,
                "the crate takes no such dependency: none to depend alongside"
            );
            return Ok(None);
        };
        let on_line = line_features(line, beside);
        if self.dependency_names().iter().any(|name| name == added) {
            debug!(added, "the crate already takes the dependency; kept");
            return self.features_already_asked_of(added, &mirrored).map(Some);
        }
        let kept: Vec<(String, F)> = on_line
            .into_iter()
            .filter_map(|feature| {
                let read = mirrored_as(&feature, &mirrored, beside, AskedOf::Beside)?;
                Some((feature, read))
            })
            .collect();
        let names: Vec<&str> = kept.iter().map(|(name, _)| name.as_str()).collect();
        let inline = workspace_dependency(&names);
        self.dependencies_mut()?
            .insert(added, value(Value::InlineTable(inline)));
        let mut asked = Vec::new();
        push_new(&mut asked, kept.into_iter().map(|(_, read)| read));
        push_new(
            &mut asked,
            self.mirror_in_feature_lists(beside, added, &mirrored)?,
        );
        debug!(
            beside,
            added,
            asked = asked.len(),
            "depended on a crate as on another"
        );
        Ok(Some(asked))
    }

    /// Mirrors each `"<beside>/<feature>"` entry of the crate's `[features]` lists for `added`,
    /// as [`mirror_entries`] does; the features of the entries inserted. An entry that is not a
    /// list is skipped, which is logged.
    ///
    /// # Errors
    /// [`CliError::TomlParse`] when the crate's `features` entry is not a table.
    fn mirror_in_feature_lists<F: PartialEq>(
        &mut self,
        beside: &str,
        added: &str,
        mirrored: &impl Fn(&str) -> Option<F>,
    ) -> Result<Vec<F>, CliError> {
        let path = self.path.clone();
        let Some(features) = self.doc.get_mut("features") else {
            return Ok(Vec::new());
        };
        let features = features
            .as_table_like_mut()
            .ok_or_else(|| not_a_table("features", &path))?;
        let mut inserted = Vec::new();
        for (name, list) in features.iter_mut() {
            let Some(list) = list.as_array_mut() else {
                warn!(
                    feature = name.get(),
                    added,
                    "a [features] entry is not a list; the new dependency is not added to it"
                );
                continue;
            };
            push_new(&mut inserted, mirror_entries(list, beside, added, mirrored));
        }
        Ok(inserted)
    }

    /// The features the crate asks of its dependency `name` that `mirrored` reads, each once: on
    /// its line, then as `"<name>/<feature>"` entries of its `[features]` lists. Each one
    /// `mirrored` does not read, and each `[features]` entry that is not a list, is logged.
    ///
    /// # Errors
    /// [`CliError::TomlParse`] when the crate's `features` entry is not a table.
    fn features_already_asked_of<F: PartialEq>(
        &self,
        name: &str,
        mirrored: &impl Fn(&str) -> Option<F>,
    ) -> Result<Vec<F>, CliError> {
        let mut names = self
            .doc
            .get("dependencies")
            .and_then(|deps| deps.get(name))
            .map(|line| line_features(line, name))
            .unwrap_or_default();
        let features = match self.doc.get("features") {
            None => None,
            Some(features) => Some(
                features
                    .as_table_like()
                    .ok_or_else(|| not_a_table("features", &self.path))?,
            ),
        };
        let lists = features
            .into_iter()
            .flat_map(TableLike::iter)
            .filter_map(|(feature, list)| {
                let listed = list.as_array();
                if listed.is_none() {
                    warn!(feature, "a [features] entry is not a list; not read");
                }
                listed
            });
        let prefix = format!("{name}/");
        let listed: Vec<String> = lists
            .flat_map(|list| strings_of(list, name))
            .filter_map(|entry| entry.strip_prefix(&prefix).map(str::to_owned))
            .collect();
        push_new(&mut names, listed);
        let mut asked = Vec::new();
        push_new(
            &mut asked,
            names
                .into_iter()
                .filter_map(|feature| mirrored_as(&feature, mirrored, name, AskedOf::Added)),
        );
        Ok(asked)
    }

    /// Adds `name` to `[dependencies]` as `line`, unless the crate already takes it in any
    /// shape; either way is logged. Whether it was added.
    ///
    /// # Errors
    /// [`CliError::TomlParse`] when the crate's `dependencies` entry is not a table.
    fn insert_dependency_unless_taken(
        &mut self,
        name: &str,
        line: InlineTable,
    ) -> Result<bool, CliError> {
        let dependencies = self.dependencies_mut()?;
        if dependencies.contains_key(name) {
            debug!(dep = name, "the crate already takes the dependency; kept");
            return Ok(false);
        }
        dependencies.insert(name, value(Value::InlineTable(line)));
        debug!(dep = name, "added a dependency");
        Ok(true)
    }

    /// The manifest's text as [`Self::save`] would write it.
    #[cfg(test)]
    pub(crate) fn text(&self) -> String {
        self.doc.to_string()
    }

    /// Write the document back to disk.
    ///
    /// # Errors
    /// [`CliError::FileIo`] if the file cannot be written.
    pub(crate) fn save(&self) -> Result<(), CliError> {
        fs::write(&self.path, self.doc.to_string()).map_err(|e| CliError::file_io(&self.path, e))
    }

    /// The `[dependencies]` table, created when absent.
    ///
    /// # Errors
    /// [`CliError::TomlParse`] when the crate's `dependencies` entry is not a table.
    fn dependencies_mut(&mut self) -> Result<&mut Table, CliError> {
        let path = self.path.clone();
        self.doc
            .entry("dependencies")
            .or_insert_with(table)
            .as_table_mut()
            .ok_or_else(|| not_a_table("dependencies", &path))
    }

    /// The `[build-dependencies]` table, created when absent.
    ///
    /// # Errors
    /// [`CliError::TomlParse`] when the crate's `build-dependencies` entry is not a table; the
    /// caller's span logs it, since a span that logs its error cannot lend out the table.
    #[instrument(skip_all, fields(path = %self.path.display()))]
    fn build_dependencies_mut(&mut self) -> Result<&mut Table, CliError> {
        let path = self.path.clone();
        self.doc
            .entry("build-dependencies")
            .or_insert_with(table)
            .as_table_mut()
            .ok_or_else(|| not_a_table("build-dependencies", &path))
    }

    /// The `[features]` table, created when absent.
    ///
    /// # Errors
    /// [`CliError::TomlParse`] when the crate's `features` entry is not a table.
    fn features_mut(&mut self) -> Result<&mut dyn TableLike, CliError> {
        let path = self.path.clone();
        self.doc
            .entry("features")
            .or_insert_with(table)
            .as_table_like_mut()
            .ok_or_else(|| not_a_table("features", &path))
    }

    /// The dependency table of the [`OFF_WASM`] target, created when absent.
    ///
    /// # Errors
    /// [`CliError::TomlParse`] when `target`, or its table for that `cfg`, is not a table; the
    /// caller's span logs it, since a span that logs its error cannot lend out the table.
    #[instrument(skip_all, fields(path = %self.path.display()))]
    fn off_wasm_dependencies_mut(&mut self) -> Result<&mut Table, CliError> {
        let path = self.path.clone();
        let target = self
            .doc
            .entry("target")
            .or_insert_with(implicit_table)
            .as_table_mut()
            .ok_or_else(|| not_a_table("target", &path))?;
        if !target.contains_key(OFF_WASM) {
            target.insert_formatted(&off_wasm_key(), implicit_table());
        }
        target
            .get_mut(OFF_WASM)
            .and_then(Item::as_table_mut)
            .ok_or_else(|| not_a_table(OFF_WASM, &path))?
            .entry("dependencies")
            .or_insert_with(table)
            .as_table_mut()
            .ok_or_else(|| not_a_table("dependencies", &path))
    }
}

/// The refusal of a manifest at `path` whose `what` entry is not a table.
fn not_a_table(what: &str, path: &Path) -> CliError {
    CliError::TomlParse {
        path: path.display().to_string(),
        reason: format!("`{what}` is not a table"),
    }
}

/// Whether the workspace `members` entry `pattern` names `member`, segment by segment with
/// cargo's `*` and `?`.
fn covers(pattern: &str, member: &str) -> bool {
    let pattern: Vec<&str> = pattern.trim_end_matches('/').split('/').collect();
    let member: Vec<&str> = member.trim_end_matches('/').split('/').collect();
    pattern.len() == member.len()
        && pattern
            .iter()
            .zip(&member)
            .all(|(glob, segment)| segment_matches(glob.as_bytes(), segment.as_bytes()))
}

/// Whether the one path segment `text` matches `glob`, with `*` for any run and `?` for one byte.
fn segment_matches(glob: &[u8], text: &[u8]) -> bool {
    match (glob.first(), text.first()) {
        (None, None) => true,
        (Some(b'*'), _) => {
            segment_matches(&glob[1..], text)
                || (!text.is_empty() && segment_matches(glob, &text[1..]))
        }
        (Some(b'?'), Some(_)) => segment_matches(&glob[1..], &text[1..]),
        (Some(wanted), Some(got)) if wanted == got => segment_matches(&glob[1..], &text[1..]),
        _ => false,
    }
}

/// `list` holding `entry`, which goes where `growth` places it; a list that already holds it is
/// left as it is, and so is no list at all. Each outcome is logged.
#[expect(
    clippy::cognitive_complexity,
    reason = "each tracing event's expansion is counted"
)]
fn grow_logged(
    list: Option<&mut Array>,
    entry: &str,
    growth: FeatureListGrowth,
) -> FeatureListEdit {
    let Some(list) = list else {
        debug!(
            entry,
            ?growth,
            "no such feature list to add the entry to; left as it is"
        );
        return FeatureListEdit::NoList;
    };
    if list.iter().any(|held| held.as_str() == Some(entry)) {
        debug!(
            entry,
            ?growth,
            "the feature list already holds the entry; left as it is"
        );
        return FeatureListEdit::AlreadyListed;
    }
    match growth {
        FeatureListGrowth::FirstInExisting => insert_first(list, entry),
        FeatureListGrowth::Appended => list.push(entry),
    }
    debug!(entry, ?growth, "added the entry to the feature list");
    FeatureListEdit::Added
}

/// Inserts `entry` first in `list`, keeping its layout: the new entry takes the place of the one
/// that led it, with the whitespace and any comment before it, and that one moves after it on its
/// own line in a list written over several lines, after a space otherwise.
fn insert_first(list: &mut Array, entry: &str) {
    let Some(first) = list.get_mut(0) else {
        list.push(entry);
        return;
    };
    let lead = first
        .decor()
        .prefix()
        .and_then(RawString::as_str)
        .unwrap_or_default()
        .to_owned();
    let indent = lead.rfind('\n').map_or(" ", |at| &lead[at..]).to_owned();
    first.decor_mut().set_prefix(indent);
    let mut added = Value::from(entry);
    added.decor_mut().set_prefix(lead);
    added.decor_mut().set_suffix("");
    list.insert_formatted(0, added);
}

/// `{ workspace = true }`, with `features` when there are any.
fn workspace_dependency(features: &[&str]) -> InlineTable {
    let mut inline = InlineTable::new();
    inline.insert("workspace", Value::from(true));
    if !features.is_empty() {
        inline.insert("features", Value::Array(features.iter().copied().collect()));
    }
    inline
}

/// The string features a dependency `line` on `name` enables, none when it lists none.
fn line_features(line: &Item, name: &str) -> Vec<String> {
    line.get("features")
        .and_then(Item::as_array)
        .map(|features| strings_of(features, name))
        .unwrap_or_default()
        .into_iter()
        .map(str::to_owned)
        .collect()
}

/// Which dependency a feature read by [`mirrored_as`] was asked of, logged with one it leaves
/// out.
#[derive(Clone, Copy, Debug)]
enum AskedOf {
    /// The dependency the new one is added beside.
    Beside,
    /// The new dependency itself, which the crate already takes.
    Added,
}

/// `feature`, asked of the dependency `dep`, as `mirrored` reads it; one it does not read is
/// logged as left out, with `dep` and which dependency `dep` is.
fn mirrored_as<F>(
    feature: &str,
    mirrored: &impl Fn(&str) -> Option<F>,
    dep: &str,
    asked_of: AskedOf,
) -> Option<F> {
    let read = mirrored(feature);
    if read.is_none() {
        warn!(
            dep,
            ?asked_of,
            feature,
            "a feature asked of a dependency is none the new domain is given; left out"
        );
    }
    read
}

/// Inserts `"<added>/<feature>"` after each `"<beside>/<feature>"` entry of `list` whose feature
/// `mirrored` reads and that `list` does not already hold; the features of the entries
/// inserted, as `mirrored` reads them.
fn mirror_entries<F>(
    list: &mut Array,
    beside: &str,
    added: &str,
    mirrored: &impl Fn(&str) -> Option<F>,
) -> Vec<F> {
    let prefix = format!("{beside}/");
    let found: Vec<(usize, String)> = list
        .iter()
        .enumerate()
        .filter_map(|(at, entry)| {
            let feature = entry.as_str()?.strip_prefix(&prefix)?;
            Some((at, feature.to_owned()))
        })
        .collect();
    let mut inserted = Vec::new();
    // From the last, so each earlier position still holds.
    for (at, feature) in found.into_iter().rev() {
        let entry = format!("{added}/{feature}");
        if list
            .iter()
            .any(|value| value.as_str() == Some(entry.as_str()))
        {
            debug!(entry, "the list already holds the entry; kept");
            continue;
        }
        let Some(read) = mirrored_as(&feature, mirrored, beside, AskedOf::Beside) else {
            continue;
        };
        list.insert(at + 1, entry);
        inserted.push(read);
    }
    inserted.reverse();
    inserted
}

/// Appends each of `more` that `into` does not hold yet.
fn push_new<T: PartialEq>(into: &mut Vec<T>, more: impl IntoIterator<Item = T>) {
    for item in more {
        if !into.contains(&item) {
            into.push(item);
        }
    }
}

/// The string entries of `array`, a list `owner` holds; the count of any other entries, which
/// are not read, is logged.
fn strings_of<'a>(array: &'a Array, owner: &str) -> Vec<&'a str> {
    let strings: Vec<&str> = array.iter().filter_map(Value::as_str).collect();
    let skipped = array.len() - strings.len();
    if skipped > 0 {
        debug!(owner, skipped, "entries that are not strings are not read");
    }
    strings
}

/// A table written only through the tables below it, as `[target.'cfg(..)'.dependencies]` is.
fn implicit_table() -> Item {
    let mut table = Table::new();
    table.set_implicit(true);
    Item::Table(table)
}

/// The key of the [`OFF_WASM`] target, spelled as a literal string as cargo's own docs spell it.
///
/// # Panics
/// Never: the literal is a valid key, which
/// `tests::the_off_wasm_key_is_the_cfg_as_a_literal_string` parses.
fn off_wasm_key() -> Key {
    Key::parse(&format!("'{OFF_WASM}'"))
        .ok()
        .and_then(|keys| keys.into_iter().next())
        .expect("the off-wasm cfg is a valid key")
}

/// The `features` list of the dependency `item`, created when absent; a version string is first
/// promoted to a table. `None` when the dependency is neither.
fn dependency_features_mut(item: &mut Item) -> Option<&mut Array> {
    if let Some(version) = item.as_str() {
        let mut inline = InlineTable::new();
        inline.insert("version", Value::from(version));
        *item = value(Value::InlineTable(inline));
    }
    if item.is_inline_table() {
        let inline = item.as_inline_table_mut()?;
        if !inline.contains_key("features") {
            inline.insert("features", Value::Array(Array::new()));
            // Respaced, so the new key does not keep the space the last one held before `}`.
            inline.fmt();
        }
        inline.get_mut("features")?.as_array_mut()
    } else {
        item.as_table_mut()?
            .entry("features")
            .or_insert_with(|| Item::Value(Value::Array(Array::new())))
            .as_array_mut()
    }
}

/// Enables each feature of `dependency` its entry `item` lacks; `None` when `item` is neither a
/// table nor a version string.
fn enable_features(item: &mut Item, dependency: DomainDependency) -> Option<()> {
    let features = dependency_features_mut(item)?;
    let missing: Vec<&str> = dependency
        .features()
        .iter()
        .copied()
        .filter(|feature| !features.iter().any(|v| v.as_str() == Some(feature)))
        .collect();
    for feature in &missing {
        features.push(*feature);
    }
    debug!(
        dep = dependency.name(),
        ?missing,
        "enabled the dependency's features"
    );
    Some(())
}

/// Writes `dependency` into `dependencies`, which lacks it.
fn insert_dependency(dependencies: &mut Table, dependency: DomainDependency, from_workspace: bool) {
    dependencies.insert(
        dependency.name(),
        value(Value::InlineTable(dependency_value(
            dependency,
            from_workspace,
        ))),
    );
    debug!(
        dep = dependency.name(),
        table = ?dependency.table(),
        from_workspace,
        "added dependency"
    );
}

/// The inline table `dependency` is written as: from the workspace, or from its source.
fn dependency_value(dependency: DomainDependency, from_workspace: bool) -> InlineTable {
    if from_workspace {
        return workspace_dependency(dependency.features());
    }
    let mut inline = InlineTable::new();
    let mut features: Vec<&str> = Vec::new();
    match dependency.source() {
        DependencySource::Version(version, needed) => {
            inline.insert("version", Value::from(version));
            features.extend(needed);
        }
        DependencySource::Git(url) => {
            inline.insert("git", Value::from(url));
        }
    }
    features.extend(dependency.features());
    if !features.is_empty() {
        inline.insert("features", Value::Array(features.into_iter().collect()));
    }
    inline
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::helpers::{FUNDAMENTAL_GIT, ShopProject, logged};

    fn manifest_with(body: &str) -> (TempDir, CrateManifest) {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("Cargo.toml");
        fs::write(&path, body).unwrap();
        let m = CrateManifest::load(&path).unwrap();
        (tmp, m)
    }

    #[test]
    fn the_dependency_names_are_the_keys_of_the_dependencies_table_in_its_order() {
        let (_t, m) =
            manifest_with("[dependencies]\nserde = \"1\"\ndomain_shop = { workspace = true }\n");
        assert_eq!(m.dependency_names(), ["serde", "domain_shop"]);
    }

    #[test]
    fn a_manifest_with_no_dependencies_table_names_none() {
        let (_t, m) = manifest_with("[package]\nname = \"x\"\n");
        assert!(m.dependency_names().is_empty());
    }

    #[test]
    fn a_workspace_dependency_the_root_lists_is_declared() {
        let (_t, m) =
            manifest_with("[workspace.dependencies]\ndomain_shop = { path = \"domain/shop\" }\n");
        assert!(m.declares_workspace_dependency("domain_shop"));
    }

    #[test]
    fn a_workspace_dependency_the_root_does_not_list_is_not_declared() {
        let (_t, m) =
            manifest_with("[workspace.dependencies]\ndomain_shop = { path = \"domain/shop\" }\n");
        assert!(!m.declares_workspace_dependency("domain_billing"));
    }

    #[test]
    fn a_manifest_with_no_workspace_table_declares_no_workspace_dependency() {
        let (_t, m) = manifest_with("[package]\nname = \"x\"\n");
        assert!(!m.declares_workspace_dependency("domain_shop"));
    }

    #[test]
    fn adds_uuid_with_features() {
        let (_t, mut m) = manifest_with("[package]\nname = \"x\"\n\n[dependencies]\n");
        m.ensure_dependency("uuid", "1", &["v4"]).unwrap();
        let out = m.doc.to_string();
        assert!(
            out.contains("uuid = { version = \"1\", features = [\"v4\"] }"),
            "{out}"
        );
    }

    #[test]
    fn an_existing_dependency_is_left_untouched() {
        let (_t, mut m) =
            manifest_with("[dependencies]\nuuid = { version = \"0.8\", features = [\"serde\"] }\n");
        m.ensure_dependency("uuid", "1", &["v4"]).unwrap();
        let out = m.doc.to_string();
        assert!(out.contains("version = \"0.8\""), "{out}");
        assert!(!out.contains("\"v4\""), "{out}");
    }

    #[test]
    fn parsing_text_saves_it_to_the_path_given() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("Cargo.toml");
        let m = CrateManifest::parse(&path, "[package]\nname = \"x\"\n").unwrap();
        assert_eq!(m.package_name(), Some("x"));
        m.save().unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "[package]\nname = \"x\"\n"
        );
    }

    #[test]
    fn parsing_text_that_is_not_toml_is_a_parse_error_naming_the_path() {
        use fundamental::core::Error as _;

        let err = CrateManifest::parse(Path::new("apps/main/Cargo.toml"), "[package")
            .expect_err("not TOML");
        assert!(
            matches!(&err, CliError::TomlSyntax { path, .. } if path == "apps/main/Cargo.toml"),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_103");
        assert_eq!(err.http_status_code(), 500);
    }

    #[test]
    fn adds_a_feature_to_a_table_dependency() {
        let (_t, mut m) = manifest_with(
            "[dependencies]\nfundamental = { version = \"0.1.0\", features = [\"config\"] }\n",
        );
        assert_eq!(
            m.ensure_dependency_feature("fundamental", "sql", FeatureListGrowth::Appended)
                .unwrap(),
            FeatureListEdit::Added
        );
        let out = m.doc.to_string();
        assert!(out.contains("\"config\""), "{out}");
        assert!(out.contains("\"sql\""), "{out}");
    }

    #[test]
    fn promotes_a_bare_string_dependency_and_adds_features() {
        let (_t, mut m) = manifest_with("[dependencies]\nfundamental = \"0.1.0\"\n");
        m.ensure_dependency_feature("fundamental", "cql", FeatureListGrowth::Appended)
            .unwrap();
        let out = m.doc.to_string();
        assert!(out.contains("version = \"0.1.0\""), "{out}");
        assert!(out.contains("\"cql\""), "{out}");
    }

    #[test]
    fn enabling_an_existing_feature_is_a_noop() {
        let (_t, mut m) = manifest_with(
            "[dependencies]\nfundamental = { version = \"0.1.0\", features = [\"sql\"] }\n",
        );
        assert_eq!(
            m.ensure_dependency_feature("fundamental", "sql", FeatureListGrowth::Appended)
                .unwrap(),
            FeatureListEdit::AlreadyListed
        );
        let out = m.doc.to_string();
        assert_eq!(out.matches("sql").count(), 1, "{out}");
    }

    #[test]
    fn a_crate_without_fundamental_is_an_error() {
        let (_t, mut m) = manifest_with("[dependencies]\nserde = \"1\"\n");
        let err = m
            .ensure_dependency_feature("fundamental", "sql", FeatureListGrowth::Appended)
            .expect_err("no fundamental");
        assert!(matches!(err, CliError::TomlParse { .. }));
    }

    #[test]
    fn adds_an_entry_to_an_existing_crate_feature() {
        let (_t, mut m) = manifest_with("[features]\nserver = [\"fundamental/server\"]\n");
        assert_eq!(
            m.ensure_crate_feature("server", "fundamental/sql", FeatureListGrowth::Appended)
                .unwrap(),
            FeatureListEdit::Added
        );
        let out = m.doc.to_string();
        assert!(out.contains("\"fundamental/server\""), "{out}");
        assert!(out.contains("\"fundamental/sql\""), "{out}");
    }

    #[test]
    fn creates_the_features_table_and_key_when_absent() {
        let (_t, mut m) = manifest_with("[package]\nname = \"x\"\n");
        m.ensure_crate_feature("server", "fundamental/cql", FeatureListGrowth::Appended)
            .unwrap();
        let out = m.doc.to_string();
        assert!(out.contains("[features]"), "{out}");
        assert!(out.contains("fundamental/cql"), "{out}");
    }

    #[test]
    fn adding_an_existing_crate_feature_entry_is_a_noop() {
        let (_t, mut m) = manifest_with("[features]\nserver = [\"fundamental/sql\"]\n");
        assert_eq!(
            m.ensure_crate_feature("server", "fundamental/sql", FeatureListGrowth::Appended)
                .unwrap(),
            FeatureListEdit::AlreadyListed
        );
        let out = m.doc.to_string();
        assert_eq!(out.matches("fundamental/sql").count(), 1, "{out}");
    }

    #[test]
    fn an_appended_entry_goes_last_in_its_list() {
        let (_t, mut m) = manifest_with(
            "[dependencies]\nfundamental = { workspace = true, features = [\"app\"] }\n\
             [features]\nssr = [\"fundamental/web\"]\n",
        );
        m.ensure_dependency_feature("fundamental", "authz", FeatureListGrowth::Appended)
            .unwrap();
        m.ensure_crate_feature("ssr", "fundamental/authz", FeatureListGrowth::Appended)
            .unwrap();
        let out = m.doc.to_string();
        assert!(out.contains("features = [\"app\", \"authz\"]"), "{out}");
        assert!(
            out.contains("ssr = [\"fundamental/web\", \"fundamental/authz\"]"),
            "{out}"
        );
    }

    #[test]
    fn a_dependency_that_is_neither_a_table_nor_a_string_is_an_error_when_appended() {
        use fundamental::core::Error as _;

        let (_t, mut m) = manifest_with("[dependencies]\nfundamental = 1\n");
        let err = m
            .ensure_dependency_feature("fundamental", "sql", FeatureListGrowth::Appended)
            .expect_err("not a dependency");
        assert!(
            matches!(&err, CliError::TomlParse { reason, .. } if reason.contains("not a table or string")),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_011");
    }

    #[test]
    fn an_entry_that_is_not_a_table_has_no_list_to_ask_in() {
        for body in ["dependencies = 1\n", "features = 1\n"] {
            let (_t, mut m) = manifest_with(body);
            let growth = FeatureListGrowth::FirstInExisting;
            assert_eq!(
                m.ensure_dependency_feature("fundamental", "ws", growth)
                    .unwrap(),
                FeatureListEdit::NoList,
                "{body}"
            );
            assert_eq!(
                m.ensure_crate_feature("ssr", "fundamental/ws", growth)
                    .unwrap(),
                FeatureListEdit::NoList,
                "{body}"
            );
            assert_eq!(m.doc.to_string(), body);
        }
    }

    /// The specific refusal of a manifest entry that is not a table, with its code and status.
    fn assert_not_a_table(error: &CliError, what: &str) {
        use fundamental::core::Error as _;

        assert!(
            matches!(error, CliError::TomlParse { reason, .. } if reason.contains(what)),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_011");
        assert_eq!(error.http_status_code(), 500);
    }

    /// The manifest `body` once its dependency `key` was asked for `feature`, with the outcome.
    fn asking_dependency(body: &str, key: &str, feature: &str) -> (FeatureListEdit, String) {
        let (_t, mut m) = manifest_with(body);
        let edit = m
            .ensure_dependency_feature(key, feature, FeatureListGrowth::FirstInExisting)
            .expect("asking never fails");
        (edit, m.doc.to_string())
    }

    #[test]
    fn a_dependency_line_gains_the_feature_first_in_its_list() {
        let (edit, out) = asking_dependency(
            "[dependencies]\ndomain_shop = { workspace = true, features = [\"server\"] }\n",
            "domain_shop",
            "events",
        );
        assert_eq!(edit, FeatureListEdit::Added);
        assert_eq!(
            out,
            "[dependencies]\ndomain_shop = { workspace = true, features = [\"events\", \"server\"] }\n"
        );
    }

    #[test]
    fn a_dependency_written_as_its_own_table_gains_the_feature() {
        let (edit, out) = asking_dependency(
            "[dependencies.domain_shop]\nworkspace = true\nfeatures = [\"server\"]\n",
            "domain_shop",
            "events",
        );
        assert_eq!(edit, FeatureListEdit::Added);
        assert_eq!(
            out,
            "[dependencies.domain_shop]\nworkspace = true\nfeatures = [\"events\", \"server\"]\n"
        );
    }

    #[test]
    fn a_dependency_line_written_without_spaces_gains_the_feature() {
        let (edit, out) = asking_dependency(
            "[dependencies]\ndomain_shop={workspace=true,features=[\"server\"]}\n",
            "domain_shop",
            "events",
        );
        assert_eq!(edit, FeatureListEdit::Added);
        assert_eq!(
            out,
            "[dependencies]\ndomain_shop={workspace=true,features=[\"events\", \"server\"]}\n"
        );
    }

    #[test]
    fn a_dependency_with_a_multi_line_feature_list_gains_the_feature_on_its_own_line() {
        let (edit, out) = asking_dependency(
            "[dependencies]\ndomain_shop = { workspace = true, features = [\n    \"server\",\n    \"sync\",\n] }\n",
            "domain_shop",
            "events",
        );
        assert_eq!(edit, FeatureListEdit::Added);
        assert_eq!(
            out,
            "[dependencies]\ndomain_shop = { workspace = true, features = [\n    \"events\",\n    \"server\",\n    \"sync\",\n] }\n"
        );
    }

    #[test]
    fn a_comment_opening_a_multi_line_list_stays_above_its_first_entry() {
        let (_, out) = asking_dependency(
            "[dependencies]\ndomain_shop = { workspace = true, features = [ # asked\n    \"server\",\n] }\n",
            "domain_shop",
            "events",
        );
        assert_eq!(
            out,
            "[dependencies]\ndomain_shop = { workspace = true, features = [ # asked\n    \"events\",\n    \"server\",\n] }\n"
        );
    }

    #[test]
    fn an_empty_feature_list_gains_the_feature() {
        let (edit, out) = asking_dependency(
            "[dependencies]\ndomain_shop = { workspace = true, features = [] }\n",
            "domain_shop",
            "events",
        );
        assert_eq!(edit, FeatureListEdit::Added);
        assert!(out.contains("features = [\"events\"]"), "{out}");
    }

    #[test]
    fn a_feature_the_dependency_already_lists_is_left_as_it_is() {
        let body = "[dependencies]\ndomain_shop = { workspace = true, features = [\"server\"] }\n";
        let (edit, out) = asking_dependency(body, "domain_shop", "server");
        assert_eq!(edit, FeatureListEdit::AlreadyListed);
        assert_eq!(out, body);
    }

    #[test]
    fn a_dependency_without_a_feature_list_has_no_list_and_is_left_as_it_is() {
        let body = "[dependencies]\ndomain_shop = { workspace = true }\nfundamental = \"0.1\"\n";
        for key in ["domain_shop", "fundamental"] {
            let (edit, out) = asking_dependency(body, key, "events");
            assert_eq!(edit, FeatureListEdit::NoList, "{key}");
            assert_eq!(out, body, "{key}");
        }
    }

    #[test]
    fn a_dependency_the_crate_does_not_take_has_no_list() {
        let body = "[dependencies]\ndomain_shop = { workspace = true, features = [\"server\"] }\n";
        let (edit, out) = asking_dependency(body, "domain_billing", "events");
        assert_eq!(edit, FeatureListEdit::NoList);
        assert_eq!(out, body);
    }

    #[test]
    fn a_manifest_with_no_dependencies_table_has_no_list() {
        let body = "[package]\nname = \"x\"\n";
        let (edit, out) = asking_dependency(body, "domain_shop", "events");
        assert_eq!(edit, FeatureListEdit::NoList);
        assert_eq!(out, body);
    }

    /// The manifest `body` once its crate feature `name` was asked for `entry`, with the outcome.
    fn asking_crate_feature(body: &str, name: &str, entry: &str) -> (FeatureListEdit, String) {
        let (_t, mut m) = manifest_with(body);
        let edit = m
            .ensure_crate_feature(name, entry, FeatureListGrowth::FirstInExisting)
            .expect("asking never fails");
        (edit, m.doc.to_string())
    }

    #[test]
    fn a_crate_feature_gains_the_entry_first_in_its_list() {
        let (edit, out) = asking_crate_feature(
            "[features]\ndefault = [\"ssr\"]\nssr = [\"fundamental/web\"]\nhydrate = []\n",
            "ssr",
            "domain_shop/events",
        );
        assert_eq!(edit, FeatureListEdit::Added);
        assert_eq!(
            out,
            "[features]\ndefault = [\"ssr\"]\nssr = [\"domain_shop/events\", \"fundamental/web\"]\nhydrate = []\n"
        );
    }

    #[test]
    fn an_entry_the_crate_feature_already_lists_is_left_as_it_is() {
        let body = "[features]\nssr = [\"fundamental/web\"]\n";
        let (edit, out) = asking_crate_feature(body, "ssr", "fundamental/web");
        assert_eq!(edit, FeatureListEdit::AlreadyListed);
        assert_eq!(out, body);
    }

    #[test]
    fn a_crate_feature_the_manifest_does_not_declare_has_no_list_and_is_not_created() {
        for body in [
            "[package]\nname = \"x\"\n",
            "[features]\nhydrate = []\n",
            "[features]\nssr = \"fundamental/web\"\n",
        ] {
            let (edit, out) = asking_crate_feature(body, "ssr", "fundamental/api");
            assert_eq!(edit, FeatureListEdit::NoList, "{body}");
            assert_eq!(out, body);
        }
    }

    #[test]
    fn the_off_wasm_key_is_the_cfg_as_a_literal_string() {
        let key = off_wasm_key();
        assert_eq!(key.get(), OFF_WASM);
        assert_eq!(key.display_repr(), "'cfg(not(target_arch = \"wasm32\"))'");
    }

    #[test]
    fn a_feature_is_written_as_it_is_defined_into_a_new_features_table() {
        let (_t, mut m) = manifest_with("[package]\nname = \"x\"\n");
        m.insert_feature(DomainCargoFeature::SyncServer).unwrap();
        let out = m.doc.to_string();
        assert!(out.contains("[features]"), "{out}");
        assert!(
            out.contains("sync-server = [\"sync\", \"fundamental/sync_server\"]"),
            "{out}"
        );
    }

    #[test]
    fn a_feature_is_refused_when_features_is_not_a_table() {
        let (_t, mut m) = manifest_with("features = []\n");
        let error = m
            .insert_feature(DomainCargoFeature::Server)
            .expect_err("features is a list");
        assert_not_a_table(&error, "features");
    }

    #[test]
    fn a_dependency_is_refused_when_dependencies_is_not_a_table() {
        let (_t, mut m) = manifest_with("dependencies = []\n");
        let error = m
            .ensure_dependency("uuid", "1", &[])
            .expect_err("dependencies is a list");
        assert_not_a_table(&error, "dependencies");
    }

    #[test]
    fn an_undeclared_feature_has_no_entries() {
        let (_t, m) = manifest_with("[features]\nsync = [\"fundamental/sync\"]\n");
        assert_eq!(m.feature_entries("server"), None);
    }

    #[test]
    fn a_declared_feature_lists_its_entries() {
        let (_t, m) = manifest_with("[features]\nserver = [\"fundamental/server\", \"sql\"]\n");
        assert_eq!(
            m.feature_entries("server"),
            Some(vec!["fundamental/server".to_owned(), "sql".to_owned()])
        );
    }

    #[test]
    fn a_feature_defined_as_no_list_is_read_as_listing_nothing_and_logged() {
        let (_t, m) = manifest_with("[features]\nserver = \"fundamental/server\"\n");
        let (entries, logs) = logged(|| m.feature_entries("server"));
        assert_eq!(entries, Some(Vec::new()));
        assert!(
            logs.contains("the feature's definition is not a list"),
            "{logs}"
        );
    }

    #[test]
    fn a_feature_entry_that_is_no_string_is_not_read_and_logged() {
        let (_t, m) = manifest_with("[features]\nserver = [\"fundamental/server\", 7]\n");
        let (entries, logs) = logged(|| m.feature_entries("server"));
        assert_eq!(entries, Some(vec!["fundamental/server".to_owned()]));
        assert!(
            logs.contains("entries that are not strings are not read")
                && logs.contains("skipped=1"),
            "{logs}"
        );
    }

    #[test]
    fn a_crate_without_the_dependency_does_not_take_it() {
        let (_t, m) = manifest_with("[package]\nname = \"x\"\n");
        assert!(!m.has_domain_dependency(DomainDependency::Serde));
    }

    #[test]
    fn a_crate_with_the_dependency_takes_it() {
        let (_t, m) = manifest_with("[dependencies]\nserde = \"1\"\n");
        assert!(m.has_domain_dependency(DomainDependency::Serde));
    }

    #[test]
    fn a_dependency_off_wasm_without_its_feature_is_not_taken() {
        let (_t, m) = manifest_with(&format!(
            "[target.'{OFF_WASM}'.dependencies]\nfundamental = {{ workspace = true }}\n"
        ));
        assert!(!m.has_domain_dependency(DomainDependency::FundamentalServerOffWasm));
    }

    #[test]
    fn a_dependency_off_wasm_with_its_feature_is_taken() {
        let (_t, m) = manifest_with(&format!(
            "[target.'{OFF_WASM}'.dependencies]\n\
             fundamental = {{ workspace = true, features = [\"server\"] }}\n"
        ));
        assert!(m.has_domain_dependency(DomainDependency::FundamentalServerOffWasm));
    }

    #[test]
    fn a_dependency_the_workspace_declares_is_taken_from_it() {
        let (_t, mut m) = manifest_with("[package]\nname = \"x\"\n");
        m.insert_domain_dependency(DomainDependency::Serde, true)
            .unwrap();
        let out = m.doc.to_string();
        assert!(out.contains("serde = { workspace = true }"), "{out}");
    }

    #[test]
    fn serde_outside_the_workspace_is_version_1_with_derive() {
        let (_t, mut m) = manifest_with("[package]\nname = \"x\"\n");
        m.insert_domain_dependency(DomainDependency::Serde, false)
            .unwrap();
        let out = m.doc.to_string();
        assert!(
            out.contains("serde = { version = \"1\", features = [\"derive\"] }"),
            "{out}"
        );
    }

    #[test]
    fn fundamental_outside_the_workspace_is_taken_from_its_git_repository() {
        let (_t, mut m) = manifest_with("[package]\nname = \"x\"\n");
        m.insert_domain_dependency(DomainDependency::Fundamental, false)
            .unwrap();
        let out = m.doc.to_string();
        assert!(
            out.contains(&format!("fundamental = {{ git = \"{FUNDAMENTAL_GIT}\" }}")),
            "{out}"
        );
    }

    #[test]
    fn the_server_dependency_is_written_under_the_off_wasm_target() {
        let (_t, mut m) = manifest_with("[package]\nname = \"x\"\n");
        m.insert_domain_dependency(DomainDependency::FundamentalServerOffWasm, true)
            .unwrap();
        let out = m.doc.to_string();
        assert!(
            out.contains(&format!(
                "[target.'{OFF_WASM}'.dependencies]\n\
                 fundamental = {{ workspace = true, features = [\"server\"] }}"
            )),
            "{out}"
        );
    }

    #[test]
    fn the_build_script_s_dependency_is_written_under_the_build_dependencies() {
        let (_t, mut m) = manifest_with("[package]\nname = \"x\"\n");
        m.insert_domain_dependency(DomainDependency::MessagesBuild, false)
            .unwrap();
        let out = m.doc.to_string();
        assert!(
            out.contains(&format!(
                "[build-dependencies]\nfundamental_messages_build = {{ git = \"{FUNDAMENTAL_GIT}\" }}"
            )),
            "{out}"
        );
    }

    #[test]
    fn a_build_dependency_is_taken_only_from_the_build_dependencies() {
        let (_t, m) = manifest_with("[dependencies]\nfundamental_messages_build = \"1\"\n");
        assert!(!m.has_domain_dependency(DomainDependency::MessagesBuild));
        let (_t, m) = manifest_with("[build-dependencies]\nfundamental_messages_build = \"1\"\n");
        assert!(m.has_domain_dependency(DomainDependency::MessagesBuild));
    }

    #[test]
    fn a_build_dependency_is_refused_when_build_dependencies_is_not_a_table() {
        let (_t, mut m) = manifest_with("build-dependencies = 1\n");
        let error = m
            .insert_domain_dependency(DomainDependency::MessagesBuild, false)
            .expect_err("build-dependencies is a number");
        assert_not_a_table(&error, "`build-dependencies`");
    }

    #[test]
    fn fundamental_without_messages_gains_the_feature() {
        let (_t, mut m) = manifest_with("[dependencies]\nfundamental = { workspace = true }\n");
        assert!(!m.has_domain_dependency(DomainDependency::FundamentalMessages));
        m.insert_domain_dependency(DomainDependency::FundamentalMessages, true)
            .unwrap();
        let out = m.doc.to_string();
        assert!(
            out.contains("fundamental = { workspace = true, features = [\"messages\"] }"),
            "{out}"
        );
    }

    #[test]
    fn a_version_string_dependency_becomes_a_table_that_enables_the_features() {
        let (_t, mut m) = manifest_with(&format!(
            "[target.'{OFF_WASM}'.dependencies]\nfundamental = \"0.1\"\n"
        ));
        m.insert_domain_dependency(DomainDependency::FundamentalServerOffWasm, true)
            .unwrap();
        let out = m.doc.to_string();
        assert!(
            out.contains("fundamental = { version = \"0.1\", features = [\"server\"] }"),
            "{out}"
        );
    }

    #[test]
    fn a_dependency_already_there_gains_only_the_features_it_lacks() {
        let (_t, mut m) = manifest_with(&format!(
            "[target.'{OFF_WASM}'.dependencies]\n\
             fundamental = {{ workspace = true, features = [\"server\"] }}\n"
        ));
        m.insert_domain_dependency(DomainDependency::FundamentalServerOffWasm, true)
            .unwrap();
        let out = m.doc.to_string();
        assert_eq!(out.matches("\"server\"").count(), 1, "{out}");
    }

    #[test]
    fn a_dependency_already_there_that_is_no_table_is_refused() {
        let (_t, mut m) = manifest_with("[dependencies]\nfundamental = 1\n");
        let error = m
            .insert_domain_dependency(DomainDependency::Fundamental, true)
            .expect_err("the dependency is a number");
        assert_not_a_table(&error, "`fundamental` dependency is not a table or string");
    }

    #[test]
    fn an_off_wasm_dependency_is_refused_when_target_is_not_a_table() {
        let (_t, mut m) = manifest_with("target = 1\n");
        let error = m
            .insert_domain_dependency(DomainDependency::FundamentalServerOffWasm, true)
            .expect_err("target is a number");
        assert_not_a_table(&error, "`target`");
    }

    #[test]
    fn an_off_wasm_dependency_is_refused_when_its_cfg_is_not_a_table() {
        let (_t, mut m) = manifest_with(&format!("[target]\n'{OFF_WASM}' = 1\n"));
        let error = m
            .insert_domain_dependency(DomainDependency::FundamentalServerOffWasm, true)
            .expect_err("the cfg is a number");
        assert_not_a_table(&error, OFF_WASM);
    }

    #[test]
    fn a_refused_dependency_is_logged_in_a_span_naming_it() {
        let (_t, mut m) = manifest_with("[dependencies]\nfundamental = 1\n");
        let (result, logs) =
            logged(|| m.insert_domain_dependency(DomainDependency::Fundamental, true));
        assert!(result.is_err());
        assert!(
            logs.contains("insert_domain_dependency{") && logs.contains("dependency=Fundamental"),
            "{logs}"
        );
    }

    fn text_of(m: &CrateManifest) -> String {
        m.doc.to_string()
    }

    #[test]
    fn a_workspace_path_dependency_is_declared_after_the_last_domain() {
        let (_t, mut m) = manifest_with(
            "[workspace.dependencies]\nserde = \"1\"\ndomain_a = { path = \"domain/a\" }\ntauri = \"2\"\n",
        );
        m.declare_workspace_path_dependency("domain_b", "domain/b")
            .unwrap();
        assert!(
            text_of(&m).contains(
                "domain_a = { path = \"domain/a\" }\ndomain_b = { path = \"domain/b\" }\ntauri = \"2\"\n"
            ),
            "{}",
            text_of(&m)
        );
    }

    #[test]
    fn a_workspace_path_dependency_beside_no_domain_is_declared_at_the_end() {
        let (_t, mut m) = manifest_with("[workspace.dependencies]\nserde = \"1\"\n");
        m.declare_workspace_path_dependency("domain_b", "domain/b")
            .unwrap();
        assert!(
            text_of(&m).ends_with("serde = \"1\"\ndomain_b = { path = \"domain/b\" }\n"),
            "{}",
            text_of(&m)
        );
    }

    #[test]
    fn a_workspace_path_dependency_is_refused_when_workspace_is_not_a_table() {
        let (_t, mut m) = manifest_with("workspace = 1\n");
        let error = m
            .declare_workspace_path_dependency("domain_b", "domain/b")
            .expect_err("not a table");
        assert_not_a_table(&error, "workspace");
    }

    #[test]
    fn a_workspace_dependency_is_added_once() {
        let (_t, mut m) = manifest_with("[package]\nname = \"x\"\n");
        assert!(m.ensure_workspace_dependency("domain_a").unwrap());
        assert!(!m.ensure_workspace_dependency("domain_a").unwrap());
        assert!(
            text_of(&m).contains("domain_a = { workspace = true }"),
            "{}",
            text_of(&m)
        );
    }

    fn any_feature(feature: &str) -> Option<String> {
        Some(feature.to_owned())
    }

    #[test]
    fn a_workspace_path_dependency_is_refused_when_workspace_dependencies_is_not_a_table() {
        let (_t, mut m) = manifest_with(
            "[workspace]
dependencies = 1
",
        );
        let error = m
            .declare_workspace_path_dependency("domain_b", "domain/b")
            .expect_err("not a table");
        assert_not_a_table(&error, "workspace.dependencies");
    }

    #[test]
    fn a_workspace_dependency_is_refused_when_dependencies_is_not_a_table() {
        let (_t, mut m) = manifest_with(
            "dependencies = 1
",
        );
        let error = m
            .ensure_workspace_dependency("domain_a")
            .expect_err("not a table");
        assert_not_a_table(&error, "dependencies");
    }

    #[test]
    fn a_crate_whose_features_entry_is_not_a_table_is_refused() {
        let (_t, mut m) = manifest_with(
            "features = 1

[dependencies]
domain_a = { workspace = true }
",
        );
        let error = m
            .depend_as_on("domain_a", "domain_b", any_feature)
            .expect_err("not a table");
        assert_not_a_table(&error, "features");
    }

    #[test]
    fn a_feature_entry_that_is_not_a_list_is_skipped_and_logged() {
        let (_t, mut m) = manifest_with(
            "[dependencies]
domain_a = { workspace = true }

[features]
ssr = \"x\"
hydrate = [\"domain_a/device\"]
",
        );
        let (asked, logs) = logged(|| m.depend_as_on("domain_a", "domain_b", any_feature));
        assert_eq!(asked.unwrap(), Some(vec!["device".to_owned()]));
        assert!(text_of(&m).contains("ssr = \"x\""), "{}", text_of(&m));
        assert!(logs.contains("is not a list"), "{logs}");
        assert!(logs.contains("feature=\"ssr\""), "{logs}");
    }

    #[test]
    fn a_feature_asked_of_a_crate_already_taken_that_is_not_mirrored_is_logged() {
        let (_t, mut m) = manifest_with(
            "[dependencies]
domain_a = { workspace = true }
domain_b = { workspace = true, features = [\"server\", \"own\"] }
",
        );
        let (asked, logs) = logged(|| {
            m.depend_as_on("domain_a", "domain_b", |feature| {
                (feature == "server").then(|| feature.to_owned())
            })
        });
        assert_eq!(asked.unwrap(), Some(vec!["server".to_owned()]));
        assert!(logs.contains("none the new domain is given"), "{logs}");
        assert!(logs.contains("asked_of=Added"), "{logs}");
        assert!(logs.contains("feature=\"own\""), "{logs}");
    }

    #[test]
    fn a_crate_already_taking_the_added_one_with_features_that_are_no_table_is_refused() {
        let (_t, mut m) = manifest_with(
            "features = 1\n\n[dependencies]\ndomain_a = { workspace = true }\ndomain_b = { workspace = true }\n",
        );
        let before = text_of(&m);
        let error = m
            .depend_as_on("domain_a", "domain_b", any_feature)
            .expect_err("features = 1");
        assert_not_a_table(&error, "`features`");
        assert_eq!(text_of(&m), before);
    }

    #[test]
    fn a_crate_depends_on_the_added_one_with_the_features_of_the_line_beside() {
        let (_t, mut m) = manifest_with(
            "[dependencies]\ndomain_a = { workspace = true, features = [\"server\"] }\n",
        );
        let asked = m.depend_as_on("domain_a", "domain_b", any_feature).unwrap();
        assert_eq!(asked, Some(vec!["server".to_owned()]));
        assert!(
            text_of(&m).contains("domain_b = { workspace = true, features = [\"server\"] }"),
            "{}",
            text_of(&m)
        );
    }

    #[test]
    fn a_feature_list_asks_the_added_crate_beside_each_entry_of_the_other() {
        let (_t, mut m) = manifest_with(
            "[dependencies]\ndomain_a = { workspace = true }\n\n[features]\nssr = [\"x\", \"domain_a/server\", \"y\"]\nhydrate = [\"domain_a/device\"]\n",
        );
        let asked = m.depend_as_on("domain_a", "domain_b", any_feature).unwrap();
        assert_eq!(asked, Some(vec!["server".to_owned(), "device".to_owned()]));
        let text = text_of(&m);
        assert!(
            text.contains("ssr = [\"x\", \"domain_a/server\", \"domain_b/server\", \"y\"]"),
            "{text}"
        );
        assert!(
            text.contains("hydrate = [\"domain_a/device\", \"domain_b/device\"]"),
            "{text}"
        );
    }

    #[test]
    fn a_feature_not_mirrored_is_left_out_and_logged() {
        let (_t, mut m) = manifest_with(
            "[dependencies]\ndomain_a = { workspace = true, features = [\"server\", \"own\"] }\n",
        );
        let (asked, logs) = logged(|| {
            m.depend_as_on("domain_a", "domain_b", |feature| {
                (feature == "server").then(|| feature.to_owned())
            })
        });
        assert_eq!(asked.unwrap(), Some(vec!["server".to_owned()]));
        assert!(
            text_of(&m).contains("domain_b = { workspace = true, features = [\"server\"] }"),
            "{}",
            text_of(&m)
        );
        assert!(logs.contains("none the new domain is given"), "{logs}");
        assert!(logs.contains("asked_of=Beside"), "{logs}");
        assert!(logs.contains("feature=\"own\""), "{logs}");
    }

    #[test]
    fn a_crate_that_takes_no_dependency_beside_is_left_unchanged() {
        let (_t, mut m) = manifest_with("[dependencies]\nserde = \"1\"\n");
        let before = text_of(&m);
        assert_eq!(
            m.depend_as_on("domain_a", "domain_b", any_feature).unwrap(),
            None
        );
        assert_eq!(text_of(&m), before);
    }

    #[test]
    fn a_crate_that_already_takes_the_added_one_keeps_it_and_answers_what_it_asks() {
        let (_t, mut m) = manifest_with(
            "[dependencies]\ndomain_a = { workspace = true, features = [\"server\"] }\ndomain_b = { workspace = true, features = [\"sync\"] }\n",
        );
        let before = text_of(&m);
        assert_eq!(
            m.depend_as_on("domain_a", "domain_b", any_feature).unwrap(),
            Some(vec!["sync".to_owned()])
        );
        assert_eq!(text_of(&m), before);
    }

    #[test]
    fn a_domain_the_workspace_declares_is_added_through_the_workspace_with_its_features() {
        let (_t, mut m) = manifest_with("[dependencies]\nserde = \"1\"\n");
        let domain = DomainCrate::scaffolded_as("shop");
        assert!(m.ensure_domain_dependency(&domain, 3, &["sync"]).unwrap());
        assert!(
            text_of(&m).contains("domain_shop = { workspace = true, features = [\"sync\"] }"),
            "{}",
            text_of(&m)
        );
    }

    #[test]
    fn a_domain_the_workspace_does_not_declare_is_added_by_path_under_the_alias() {
        let shop = ShopProject::beside_an_undeclared_billing();
        let billing =
            DomainCrate::read(shop.project().root(), &shop.path("domain/billing")).unwrap();
        let (_t, mut m) = manifest_with("[dependencies]\n");
        assert!(m.ensure_domain_dependency(&billing, 3, &["sync"]).unwrap());
        assert!(
            text_of(&m).contains(
                "domain = { package = \"domain_billing\", path = \"../../../domain/billing\", features = [\"sync\"] }"
            ),
            "{}",
            text_of(&m)
        );
    }

    #[test]
    fn the_single_domain_is_added_by_path_under_the_alias_without_a_package() {
        let (_t, mut m) = manifest_with("[dependencies]\n");
        assert!(
            m.ensure_domain_dependency(&DomainCrate::single(), 3, &[])
                .unwrap()
        );
        assert!(
            text_of(&m).contains("domain = { path = \"../../../domain\" }"),
            "{}",
            text_of(&m)
        );
    }

    #[test]
    fn a_domain_the_crate_already_takes_is_kept_as_it_is() {
        let (_t, mut m) = manifest_with("[dependencies]\ndomain_shop = { path = \"x\" }\n");
        let before = text_of(&m);
        let domain = DomainCrate::scaffolded_as("shop");
        let (added, logs) = logged(|| m.ensure_domain_dependency(&domain, 3, &["sync"]));
        assert!(!added.unwrap());
        assert_eq!(text_of(&m), before);
        assert!(
            logs.contains("the crate already takes the dependency; kept"),
            "{logs}"
        );
    }

    #[test]
    fn a_domain_dependency_is_refused_when_dependencies_is_not_a_table() {
        let (_t, mut m) = manifest_with("dependencies = []\n");
        let error = m
            .ensure_domain_dependency(&DomainCrate::scaffolded_as("shop"), 3, &[])
            .expect_err("dependencies is a list");
        assert_not_a_table(&error, "dependencies");
    }

    #[test]
    fn a_new_workspace_member_is_appended_to_the_members() {
        let (_t, mut m) =
            manifest_with("[workspace]\nresolver = \"2\"\nmembers = [\"apps/main\"]\n");
        m.ensure_workspace_member("apps/billing").unwrap();
        assert_eq!(
            m.text(),
            "[workspace]\nresolver = \"2\"\nmembers = [\"apps/main\", \"apps/billing\"]\n"
        );
    }

    #[test]
    fn a_workspace_member_already_listed_is_not_listed_again() {
        let (_t, mut m) = manifest_with("[workspace]\nmembers = [\"apps/main\"]\n");
        let (listed, logs) = logged(|| m.ensure_workspace_member("apps/main"));
        listed.unwrap();
        assert_eq!(m.text(), "[workspace]\nmembers = [\"apps/main\"]\n");
        assert!(logs.contains("already covered"), "{logs}");
    }

    #[test]
    fn a_workspace_member_a_glob_covers_is_not_listed() {
        let body = "[workspace]\nmembers = [\"domain/*\", \"apps/*\", \"crates/*\"]\n";
        let (_t, mut m) = manifest_with(body);
        m.ensure_workspace_member("apps/billing").unwrap();
        assert_eq!(m.text(), body);
    }

    #[test]
    fn a_glob_covers_one_segment_not_the_tree_below_it() {
        let (_t, mut m) = manifest_with("[workspace]\nmembers = [\"apps/*\"]\n");
        m.ensure_workspace_member("apps/billing/native").unwrap();
        assert_eq!(
            m.text(),
            "[workspace]\nmembers = [\"apps/*\", \"apps/billing/native\"]\n"
        );
    }

    #[test]
    fn a_workspace_with_no_members_array_gains_one_listing_the_member() {
        let (_t, mut m) = manifest_with("[workspace]\nresolver = \"2\"\n");
        m.ensure_workspace_member("domain/billing").unwrap();
        let parsed: toml::Table = m.text().parse().expect("valid TOML");
        assert_eq!(
            parsed["workspace"]["resolver"].as_str(),
            Some("2"),
            "{parsed}"
        );
        assert_eq!(
            parsed["workspace"]["members"],
            toml::Value::Array(vec!["domain/billing".into()]),
            "{parsed}"
        );
    }

    #[test]
    fn a_manifest_with_no_workspace_table_gains_one_listing_the_member() {
        let (_t, mut m) = manifest_with("[package]\nname = \"x\"\n");
        m.ensure_workspace_member("domain/billing").unwrap();
        let parsed: toml::Table = m.text().parse().expect("valid TOML");
        assert_eq!(
            parsed["workspace"]["members"],
            toml::Value::Array(vec!["domain/billing".into()]),
            "{parsed}"
        );
    }

    #[test]
    fn members_that_are_not_an_array_are_refused() {
        use fundamental::core::Error as _;

        let (_t, mut m) = manifest_with("[workspace]\nmembers = \"apps/*\"\n");
        let error = m
            .ensure_workspace_member("apps/billing")
            .expect_err("members is a string");
        assert!(
            matches!(&error, CliError::TomlParse { reason, .. }
                if reason.contains("`workspace.members` is not an array")),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_011");
    }

    #[test]
    fn a_workspace_entry_that_is_not_a_table_is_refused_as_the_members_home() {
        let (_t, mut m) = manifest_with("workspace = 1\n");
        let error = m
            .ensure_workspace_member("apps/billing")
            .expect_err("workspace is a number");
        assert_not_a_table(&error, "workspace");
    }

    #[test]
    fn listing_workspace_members_writes_each_to_the_root_manifest() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("Cargo.toml");
        fs::write(&path, "[workspace]\nmembers = [\"apps/main\"]\n").unwrap();
        CrateManifest::list_workspace_members(
            &path,
            &["apps/main/native", "apps/main/native/hooks"],
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "[workspace]\nmembers = [\"apps/main\", \"apps/main/native\", \"apps/main/native/hooks\"]\n"
        );
    }

    #[test]
    fn listing_workspace_members_in_a_root_manifest_that_is_not_toml_is_refused() {
        use fundamental::core::Error as _;

        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("Cargo.toml");
        fs::write(&path, "[workspace\n").unwrap();
        let error = CrateManifest::list_workspace_members(&path, &["apps/main"])
            .expect_err("not valid TOML");
        assert!(matches!(&error, CliError::TomlSyntax { .. }), "{error:?}");
        assert_eq!(error.error_code(), "CLI_103");
    }

    #[test]
    fn listing_workspace_members_leaves_the_root_manifest_as_it_was_when_one_is_refused() {
        use fundamental::core::Error as _;

        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("Cargo.toml");
        let body = "[workspace]\nmembers = \"apps/*\"\n";
        fs::write(&path, body).unwrap();
        let error = CrateManifest::list_workspace_members(&path, &["apps/main"])
            .expect_err("members is a string");
        assert!(matches!(&error, CliError::TomlParse { .. }), "{error:?}");
        assert_eq!(error.error_code(), "CLI_011");
        assert_eq!(fs::read_to_string(&path).unwrap(), body);
    }

    #[test]
    fn listing_workspace_members_in_a_missing_root_manifest_is_a_file_error() {
        use fundamental::core::Error as _;

        let tmp = TempDir::new().unwrap();
        let error =
            CrateManifest::list_workspace_members(&tmp.path().join("Cargo.toml"), &["apps/main"])
                .expect_err("no file");
        assert!(matches!(&error, CliError::FileIo { .. }), "{error:?}");
        assert_eq!(error.error_code(), "CLI_102");
    }

    #[test]
    fn globs_match_within_a_segment_as_cargo_reads_them() {
        assert!(covers("apps/*", "apps/billing"));
        assert!(covers("apps/*/", "apps/billing"));
        assert!(covers("apps/bill?ng", "apps/billing"));
        assert!(covers("apps/b*g", "apps/billing"));
        assert!(!covers("apps/*", "apps/billing/native"));
        assert!(!covers("apps/*", "crates/billing"));
        assert!(!covers("apps/b*x", "apps/billing"));
    }
}
