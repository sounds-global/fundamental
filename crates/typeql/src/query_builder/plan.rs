//! [`Plan`]: what a typed query asks for, and the one TypeQL query it lowers to.

use fundamental_core::model::typeql::query::{Predicate, ReductionKind, SortKey, Var};
use fundamental_core::model::typeql::{RolePlayer, SoftDelete};

use super::lowering::{Lowering, REDUCED};
use crate::deleted::Deleted;
use crate::{Query, TypeqlResult};

/// The variable an owned attribute is read into, one row each.
pub(crate) const ATTRIBUTE: &str = "a";

/// The variable that says which part of the selection a row's attribute belongs to.
pub(crate) const PART: &str = "part";

/// The variable a group's key is read into.
pub(crate) const KEY: &str = "g";

/// The variable the exact type of the root instance is read into, when it is asked for.
pub(crate) const TYPE: &str = "t";

/// The variable the reduced attribute is read into.
const REDUCE_OVER: &str = "x";

/// What a typed query asks for: the root entity, what is joined to it, the conditions, the
/// order and the page.
#[derive(Debug, Clone)]
pub(crate) struct Plan {
    /// The label of the root entity type.
    entity: &'static str,
    /// The instance joined in each slot after the root's, by how it is reached.
    joins: Vec<Var>,
    filters: Vec<Predicate>,
    sort: Vec<SortKey>,
    offset: Option<u64>,
    limit: Option<u64>,
    /// Whether the exact type of each root instance is read beside it.
    typed: bool,
    /// How a root instance is soft-deleted.
    soft_delete: SoftDelete,
    /// Which soft-deleted instances the query sees.
    deleted: Deleted,
}

/// One part of what is read for a selection: what an instance owns, or the ids of the players
/// of one of its roles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Part {
    /// The slot of the instance the part belongs to.
    pub(crate) slot: usize,
    /// The role whose players' ids the part holds, or `None` for the owned attributes.
    pub(crate) player: Option<RolePlayer>,
}

/// One attribute an instance owns, as a group's key or as what is reduced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Owned {
    pub(crate) owner: Var,
    pub(crate) attribute: &'static str,
    /// Whether an instance may own none, and is then kept all the same.
    pub(crate) optional: bool,
}

/// What a `reduce` stage is asked for.
#[derive(Debug, Clone, Default)]
pub(crate) struct Reduce {
    /// The field the answers are grouped by, if they are.
    pub(crate) key: Option<Owned>,
    /// The reduction and the field it reduces, or `None` for a count.
    pub(crate) reducer: Option<(ReductionKind, Owned)>,
    /// The condition a group's reduced value must meet.
    pub(crate) having: Option<Predicate>,
}

impl Plan {
    /// The plan that reads every instance of the entity type labelled `entity`, soft-deleted
    /// as `soft_delete` says, that a read of `deleted` sees.
    pub(crate) const fn new(
        entity: &'static str,
        soft_delete: SoftDelete,
        deleted: Deleted,
    ) -> Self {
        Self {
            entity,
            soft_delete,
            deleted,
            joins: Vec::new(),
            filters: Vec::new(),
            sort: Vec::new(),
            offset: None,
            limit: None,
            typed: false,
        }
    }

    /// Reads the exact type of each root instance beside it, so an instance of a subtype can
    /// be told from one of the root's own type.
    pub(crate) const fn typed(&mut self) {
        self.typed = true;
    }

    pub(crate) const fn entity(&self) -> &'static str {
        self.entity
    }

    /// Sets which soft-deleted instances the query sees.
    pub(crate) const fn see(&mut self, deleted: Deleted) {
        self.deleted = deleted;
    }

    /// The lowering of this plan's one query.
    fn lowering(&self) -> Lowering {
        Lowering::new(self.entity, self.slots()).seeing(self.deleted)
    }

    pub(crate) fn filter(&mut self, condition: Predicate) {
        self.filters.push(condition);
    }

    pub(crate) fn join(&mut self, reached: Var) {
        self.joins.push(reached);
    }

    pub(crate) fn sort_by(&mut self, key: SortKey) {
        self.sort.push(key);
    }

    pub(crate) const fn offset(&mut self, rows: u64) {
        self.offset = Some(rows);
    }

    pub(crate) const fn limit(&mut self, rows: u64) {
        self.limit = Some(rows);
    }

    /// How many instances each answer selects: the root and every join.
    pub(crate) const fn slots(&self) -> usize {
        self.joins.len() + 1
    }

    /// The statements of the first `match`: the root, each join, then each filter.
    fn matched(&self, lowering: &mut Lowering) -> TypeqlResult<Vec<String>> {
        let mut statements = vec![format!("$e isa {};", lowering.label(self.entity)?)];
        statements.extend(
            self.deleted
                .statements("e", &self.soft_delete, self.entity)?,
        );
        for (join, slot) in self.joins.iter().zip(lowering.slots().iter().skip(1)) {
            statements.push(lowering.reach(join, slot)?);
        }
        for filter in &self.filters {
            statements.extend(lowering.statements(filter)?);
        }
        Ok(statements)
    }

    /// The query that reads `parts` of every selection, one attribute a row, beside the
    /// selection's identity.
    pub(crate) fn read(&self, parts: &[Part]) -> TypeqlResult<Query> {
        let mut lowering = self.lowering();
        let mut statements = self.matched(&mut lowering)?;
        let mut sorted = Vec::with_capacity(self.sort.len());
        let mut order = Vec::with_capacity(self.sort.len());
        for (index, key) in self.sort.iter().enumerate() {
            let variable = format!("$s{index}");
            let owned = Owned {
                owner: key.owner.clone(),
                attribute: key.attribute,
                optional: key.optional,
            };
            statements.push(owned_into(&lowering, &owned, &variable)?);
            let direction = if key.descending { "desc" } else { "asc" };
            order.push(format!("{variable} {direction}"));
            sorted.push(variable);
        }
        let sort = (!order.is_empty()).then(|| format!("sort {};", order.join(", ")));

        let mut stages = vec![match_stage(&statements)];
        stages.extend(distinct(&lowering, &sorted));
        stages.extend(sort.clone());
        stages.extend(self.offset.map(|rows| format!("offset {rows};")));
        stages.extend(self.limit.map(|rows| format!("limit {rows};")));
        let mut read = hydration(&lowering, parts)?;
        let mut columns = read_columns(self.slots(), parts);
        if self.typed {
            read.push(format!("${} isa! ${TYPE};", lowering.slots()[0]));
            columns.push_str(&format!(", ${TYPE}"));
        }
        stages.push(match_stage(&read));
        stages.extend(sort);
        stages.push(format!("select {columns};"));
        Ok(lowering.into_query(stages.join("\n")))
    }

    /// The query that reduces the selections: to one row, or to one a group.
    pub(crate) fn reduce(&self, reduce: &Reduce) -> TypeqlResult<Query> {
        let mut lowering = self.lowering();
        let mut statements = self.matched(&mut lowering)?;
        // What the `reduce` groups by, and what it reads: both must outlive a `distinct`.
        let mut groups = Vec::new();
        let mut read = Vec::new();
        if let Some(key) = &reduce.key {
            statements.push(owned_into(&lowering, key, &format!("${KEY}"))?);
            groups.push(format!("${KEY}"));
            read.push(format!("${KEY}"));
        }
        let reducer = match &reduce.reducer {
            Some((kind, over)) => {
                statements.push(owned_into(&lowering, over, &format!("${REDUCE_OVER}"))?);
                read.push(format!("${REDUCE_OVER}"));
                format!("{}(${REDUCE_OVER})", kind.keyword())
            }
            None => "count".to_owned(),
        };
        // A bound value is lost at a `select` or a `reduce` unless it is carried through, so
        // the ones a `having` compares with are grouped by: they are the same in every row.
        let filtered = lowering.bound().count();
        let having = reduce
            .having
            .as_ref()
            .map(|having| lowering.statements(having))
            .transpose()?;
        let carried: Vec<String> = lowering
            .bound()
            .skip(filtered)
            .map(|name| format!("${name}"))
            .collect();
        groups.extend(carried.iter().cloned());
        read.extend(carried);

        let mut stages = vec![match_stage(&statements)];
        stages.extend(distinct(&lowering, &read));
        let groups = if groups.is_empty() {
            String::new()
        } else {
            format!(" groupby {}", groups.join(", "))
        };
        stages.push(format!("reduce ${REDUCED} = {reducer}{groups};"));
        stages.extend(having.as_deref().map(match_stage));
        if reduce.key.is_some() {
            stages.push(format!("sort ${KEY} asc;"));
        }
        Ok(lowering.into_query(stages.join("\n")))
    }
}

/// `match` and its statements, one a line.
fn match_stage(statements: &[String]) -> String {
    format!("match\n  {}", statements.join("\n  "))
}

/// The statement reading the attribute `owned` names into `variable`: in a `try` when an
/// instance may own none, so it is kept all the same.
fn owned_into(lowering: &Lowering, owned: &Owned, variable: &str) -> TypeqlResult<String> {
    let has = lowering.has(&owned.owner, owned.attribute)?;
    Ok(if owned.optional {
        format!("try {{ {has} {variable}; }};")
    } else {
        format!("{has} {variable};")
    })
}

/// The stages that leave one row for each selection, when a condition may have repeated it:
/// a `select` of the selected instances and of the variables in `kept`, then `distinct`.
fn distinct(lowering: &Lowering, kept: &[String]) -> Vec<String> {
    if !lowering.repeats() {
        return Vec::new();
    }
    let mut selected: Vec<String> = lowering
        .slots()
        .iter()
        .map(|slot| format!("${slot}"))
        .collect();
    selected.extend(kept.iter().cloned());
    vec![
        format!("select {};", selected.join(", ")),
        "distinct;".to_owned(),
    ]
}

/// The statements of the second `match`: every attribute of every part, one a row, and the
/// identity of each selected instance.
fn hydration(lowering: &Lowering, parts: &[Part]) -> TypeqlResult<Vec<String>> {
    let slots = lowering.slots();
    let mut statements = match parts {
        [only] => vec![part_statements(lowering, only, 0)?.join(" ")],
        parts => {
            let branches = parts
                .iter()
                .enumerate()
                .map(|(index, part)| {
                    let mut branch = part_statements(lowering, part, index)?;
                    branch.push(format!("let ${PART} = {index};"));
                    Ok(format!("{{ {} }}", branch.join(" ")))
                })
                .collect::<TypeqlResult<Vec<_>>>()?;
            vec![format!("{};", branches.join("\n  or "))]
        }
    };
    for (index, slot) in slots.iter().enumerate() {
        statements.push(format!("let $i{index} = iid(${slot});"));
    }
    Ok(statements)
}

/// The statements reading one `part`, the `index`th, into `$a`.
fn part_statements(lowering: &Lowering, part: &Part, index: usize) -> TypeqlResult<Vec<String>> {
    let slot = &lowering.slots()[part.slot];
    let Some(player) = part.player else {
        return Ok(vec![format!("${slot} has ${ATTRIBUTE};")]);
    };
    Ok(vec![
        format!(
            "${slot} links ({}: $p{index});",
            lowering.label(player.role)?
        ),
        format!(
            "$p{index} has {} ${ATTRIBUTE};",
            lowering.label(player.key)?
        ),
    ])
}

/// The columns the reading query answers: each instance's identity, the part when there are
/// several, and the attribute.
fn read_columns(slots: usize, parts: &[Part]) -> String {
    let mut columns: Vec<String> = (0..slots).map(|index| format!("$i{index}")).collect();
    if parts.len() > 1 {
        columns.push(format!("${PART}"));
    }
    columns.push(format!("${ATTRIBUTE}"));
    columns.join(", ")
}
