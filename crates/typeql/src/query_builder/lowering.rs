//! [`Lowering`]: conditions written as TypeQL statements, with every value bound.

use fundamental_core::model::typeql::query::{Comparator, Hop, Predicate, Subject, Var};
use fundamental_core::model::typeql::{StringLiteral, Value, check_label};

use crate::deleted::Deleted;
use crate::{Query, TypeqlError, TypeqlResult};

/// The variable a `reduce` stage assigns, which a `having` condition compares.
pub(crate) const REDUCED: &str = "n";

/// The state of lowering one query: the names its variables were given, and the values bound
/// so far.
///
/// Names are handed out in the order the conditions are written, so one query always lowers
/// to the same text: `$e` is the root, `$j1`, `$j2`, … the instances joined to it, `$t0`,
/// `$t1`, … those a filter traverses to, `$f0`, … an attribute a filter compares twice, and
/// `$v0`, `$v1`, … the bound values.
///
/// A condition never binds a variable for what follows it. What it introduces is its own:
/// a traversal's variable is named afresh at each use and is in scope only inside it, so
/// nothing after an `or` or a `not` can name a variable that only one branch binds.
pub(crate) struct Lowering {
    entity: &'static str,
    slots: Vec<String>,
    /// The traversal variables in scope, innermost last.
    scopes: Vec<(Var, String)>,
    bindings: Vec<(String, Value)>,
    traversed: usize,
    compared: usize,
    /// How many `not` blocks the statement being written is inside of.
    negated: usize,
    /// Whether a condition named a variable outside every `not`: one match may then answer
    /// several rows for one selection.
    repeats: bool,
    /// Which soft-deleted instances the query sees.
    deleted: Deleted,
}

impl Lowering {
    /// The lowering of a query rooted at the entity labelled `entity`, selecting `slots`
    /// instances.
    pub(crate) fn new(entity: &'static str, slots: usize) -> Self {
        Self {
            entity,
            slots: (0..slots).map(slot_name).collect(),
            scopes: Vec::new(),
            bindings: Vec::new(),
            traversed: 0,
            compared: 0,
            negated: 0,
            repeats: false,
            deleted: Deleted::Hidden,
        }
    }

    /// This lowering, of a query that sees the soft-deleted instances `deleted` says.
    pub(crate) const fn seeing(mut self, deleted: Deleted) -> Self {
        self.deleted = deleted;
        self
    }

    /// The names of the selected instances' variables, in slot order.
    pub(crate) fn slots(&self) -> &[String] {
        &self.slots
    }

    /// Whether one selection may be answered in several rows, and so needs `distinct`.
    pub(crate) const fn repeats(&self) -> bool {
        self.repeats
    }

    /// The names of the values bound so far.
    pub(crate) fn bound(&self) -> impl Iterator<Item = &str> {
        self.bindings.iter().map(|(name, _)| name.as_str())
    }

    /// The query of `body` and every value bound while lowering.
    pub(crate) fn into_query(self, body: String) -> Query {
        self.bindings
            .into_iter()
            .fold(Query::vetted(body), |query, (name, value)| {
                query.bind(name, value)
            })
    }

    /// The refusal of a model that cannot be written as a query, for `reason`.
    fn refusal(&self, reason: String) -> TypeqlError {
        TypeqlError::InvalidModel {
            entity: self.entity,
            reason,
        }
    }

    /// `label`, once it is known to be one TypeQL can name.
    pub(crate) fn label(&self, label: &'static str) -> TypeqlResult<&'static str> {
        check_label(label)
            .map_err(|refusal| self.refusal(format!("`{label}` cannot be a label: {refusal}")))?;
        Ok(label)
    }

    /// The name of the variable `var` stands for.
    pub(crate) fn name(&self, var: &Var) -> TypeqlResult<&str> {
        let name = if var.reached().is_none() {
            self.slots.get(var.selected())
        } else {
            self.scopes
                .iter()
                .rev()
                .find(|(bound, _)| bound == var)
                .map(|(_, name)| name)
        };
        name.map(String::as_str).ok_or_else(|| {
            self.refusal("a handle was used outside the query it was lent to".to_owned())
        })
    }

    /// Binds `value` and answers the variable it is bound to, with its `$`.
    fn bind(&mut self, value: &Value) -> String {
        let name = format!("v{}", self.bindings.len());
        self.bindings.push((name.clone(), value.clone()));
        format!("${name}")
    }

    /// `$owner has attribute`, the start of every statement about an owned attribute.
    pub(crate) fn has(&self, owner: &Var, attribute: &'static str) -> TypeqlResult<String> {
        Ok(format!(
            "${} has {}",
            self.name(owner)?,
            self.label(attribute)?
        ))
    }

    /// The statement that reaches the instance `var` stands for, from the one before its last
    /// hop, and names it `to`. Unless the query sees the soft-deleted, it is followed by the
    /// statements that leave out a deleted instance, and a relation a deleted entity plays in.
    pub(crate) fn reach(&self, var: &Var, to: &str) -> TypeqlResult<String> {
        let Some((before, hop)) = var.reached() else {
            return Err(self.refusal("a traversal leads nowhere".to_owned()));
        };
        let from = self.name(&before)?;
        // Only the root is asked to be deleted: what it leads to is then read whole.
        let seen = match (self.deleted, var.soft_delete()) {
            (Deleted::Hidden, Some(soft_delete)) => {
                Deleted::Hidden.suffix(to, &soft_delete, self.entity)?
            }
            _ => String::new(),
        };
        let reached = self.hop(hop, from, to)?;
        Ok(format!("{reached}{seen}"))
    }

    /// The statement that says `to` is one `hop` away from `from`.
    fn hop(&self, hop: Hop, from: &str, to: &str) -> TypeqlResult<String> {
        Ok(match hop {
            Hop::Relation { relation, role } => format!(
                "${to} isa {}, links ({}: ${from});",
                self.label(relation)?,
                self.label(role)?
            ),
            Hop::Player { role } => format!("${from} links ({}: ${to});", self.label(role)?),
        })
    }

    /// The statements that say `predicate`, each ending in its `;`.
    pub(crate) fn statements(&mut self, predicate: &Predicate) -> TypeqlResult<Vec<String>> {
        match predicate {
            Predicate::Compare {
                subject,
                comparator,
                value,
            } => self.comparison(subject, *comparator, value),
            Predicate::Like {
                owner,
                attribute,
                pattern,
            } => Ok(vec![format!(
                "{} like {};",
                self.has(owner, attribute)?,
                StringLiteral(pattern)
            )]),
            Predicate::Prefix {
                owner,
                attribute,
                prefix,
            } => self.prefix(owner, attribute, prefix),
            Predicate::Owns { owner, attribute } => {
                Ok(vec![format!("{} $_;", self.has(owner, attribute)?)])
            }
            Predicate::Exists { var, body } => self.exists(var, body.as_deref()),
            Predicate::All(all) => self.conjunction(all),
            Predicate::Any(any) => self.disjunction(any),
            Predicate::Not(denied) => self.negation(denied),
        }
    }

    fn comparison(
        &mut self,
        subject: &Subject,
        comparator: Comparator,
        value: &Value,
    ) -> TypeqlResult<Vec<String>> {
        let left = match subject {
            Subject::Attribute { owner, attribute } => self.has(owner, attribute)?,
            Subject::Reduced => format!("${REDUCED}"),
        };
        let bound = self.bind(value);
        Ok(vec![format!("{left} {} {bound};", comparator.symbol())])
    }

    /// A value that starts with `prefix` is one from `prefix` up to the first string after
    /// all that start with it: two bound values, where a regex could only be a literal.
    fn prefix(
        &mut self,
        owner: &Var,
        attribute: &'static str,
        prefix: &str,
    ) -> TypeqlResult<Vec<String>> {
        let has = self.has(owner, attribute)?;
        if prefix.is_empty() {
            return Ok(vec![format!("{has} $_;")]);
        }
        let attribute = format!("$f{}", self.compared);
        self.compared += 1;
        let from = self.bind(&Value::String(prefix.to_owned()));
        let mut statements = vec![
            format!("{has} {attribute};"),
            format!("{attribute} >= {from};"),
        ];
        if let Some(after) = after_prefix(prefix) {
            let before = self.bind(&Value::String(after));
            statements.push(format!("{attribute} < {before};"));
        }
        Ok(statements)
    }

    fn exists(&mut self, var: &Var, body: Option<&Predicate>) -> TypeqlResult<Vec<String>> {
        let name = format!("t{}", self.traversed);
        let mut statements = vec![self.reach(var, &name)?];
        self.traversed += 1;
        self.repeats |= self.negated == 0;
        self.scopes.push((var.clone(), name));
        let body = body.map(|body| self.statements(body)).transpose();
        self.scopes.pop();
        statements.extend(body?.unwrap_or_default());
        Ok(statements)
    }

    fn conjunction(&mut self, all: &[Predicate]) -> TypeqlResult<Vec<String>> {
        if all.is_empty() {
            return Err(self.refusal("a condition of no parts says nothing".to_owned()));
        }
        let mut statements = Vec::new();
        for predicate in all {
            statements.extend(self.statements(predicate)?);
        }
        Ok(statements)
    }

    fn disjunction(&mut self, any: &[Predicate]) -> TypeqlResult<Vec<String>> {
        match any {
            [] => Err(self.refusal("an `or` of no branches matches nothing".to_owned())),
            [only] => self.statements(only),
            branches => {
                let blocks = branches
                    .iter()
                    .map(|branch| Ok(format!("{{ {} }}", self.statements(branch)?.join(" "))))
                    .collect::<TypeqlResult<Vec<_>>>()?;
                Ok(vec![format!("{};", blocks.join(" or "))])
            }
        }
    }

    fn negation(&mut self, denied: &Predicate) -> TypeqlResult<Vec<String>> {
        self.negated += 1;
        let statements = self.statements(denied);
        self.negated -= 1;
        Ok(vec![format!("not {{ {} }};", statements?.join(" "))])
    }
}

/// The name of the variable of the instance selected in slot `index`.
fn slot_name(index: usize) -> String {
    if index == 0 {
        "e".to_owned()
    } else {
        format!("j{index}")
    }
}

/// The least string greater than every string that starts with `prefix`, or `None` when there
/// is none: `prefix` with its last character that has a successor replaced by it.
fn after_prefix(prefix: &str) -> Option<String> {
    let mut characters: Vec<char> = prefix.chars().collect();
    while let Some(last) = characters.pop() {
        if let Some(next) = successor(last) {
            characters.push(next);
            return Some(characters.into_iter().collect());
        }
    }
    None
}

/// The character after `character` in the order strings compare in, byte for byte.
fn successor(character: char) -> Option<char> {
    match u32::from(character) {
        // The surrogates are no characters.
        0xD7FF => Some('\u{E000}'),
        code => char::from_u32(code + 1),
    }
}

#[cfg(test)]
mod tests {
    use fundamental_core::model::typeql::query::{Field, OptionalField, SetField};

    use super::*;

    fn lowering() -> Lowering {
        Lowering::new("person", 1)
    }

    fn age() -> Field<u8> {
        Field::new(Var::slot(0), "person-age")
    }

    fn name() -> Field<String> {
        Field::new(Var::slot(0), "person-name")
    }

    fn nickname() -> OptionalField<String> {
        OptionalField::new(Var::slot(0), "person-nickname")
    }

    fn tags() -> SetField<String> {
        SetField::new(Var::slot(0), "person-tags")
    }

    fn employment() -> Var {
        Var::slot(0).hop(Hop::Relation {
            relation: "employment",
            role: "employee",
        })
    }

    /// What `predicate` lowers to: its statements on one line, and the values it bound.
    fn lowered(predicate: &Predicate) -> (String, Vec<Value>) {
        let mut lowering = lowering();
        let statements = lowering.statements(predicate).expect("lowered");
        let matched = format!("match $e isa person; {}", statements.join(" "));
        if let Err(error) = typeql::parse_query(&matched) {
            panic!("the grammar refuses:\n{matched}\n{error}");
        }
        let query = lowering.into_query(String::new());
        let values = query
            .bindings()
            .iter()
            .map(|(_, value)| value.clone())
            .collect();
        (statements.join(" "), values)
    }

    fn text(predicate: &Predicate) -> String {
        lowered(predicate).0
    }

    #[test]
    fn each_comparison_is_one_has_with_its_operator_and_a_bound_value() {
        let age = age();
        assert_eq!(text(&age.eq(1)), "$e has person-age == $v0;");
        assert_eq!(text(&age.ne(1)), "$e has person-age != $v0;");
        assert_eq!(text(&age.gt(1)), "$e has person-age > $v0;");
        assert_eq!(text(&age.gte(1)), "$e has person-age >= $v0;");
        assert_eq!(text(&age.lt(1)), "$e has person-age < $v0;");
        assert_eq!(text(&age.lte(1)), "$e has person-age <= $v0;");
        assert_eq!(lowered(&age.gte(18)).1, [Value::Integer(18)]);
    }

    #[test]
    fn values_are_numbered_in_the_order_they_are_written() {
        let (text, values) = lowered(&(age().gte(18) & name().eq("Ada")));
        assert_eq!(text, "$e has person-age >= $v0; $e has person-name == $v1;");
        assert_eq!(values, [Value::Integer(18), Value::String("Ada".into())]);
    }

    #[test]
    fn or_is_a_disjunction_of_blocks_and_not_a_negation_block() {
        let either = nickname().is_none() | !tags().contains("x");
        assert_eq!(
            text(&either),
            "{ not { $e has person-nickname $_; }; } or \
             { not { $e has person-tags == $v0; }; };"
        );
    }

    #[test]
    fn an_and_inside_an_or_stays_in_its_branch() {
        let mixed = age().lt(18) | age().gte(65) & name().eq("Ada");
        assert_eq!(
            text(&mixed),
            "{ $e has person-age < $v0; } or \
             { $e has person-age >= $v1; $e has person-name == $v2; };"
        );
    }

    #[test]
    fn an_optional_field_is_there_or_not_and_its_ne_denies_its_eq() {
        assert_eq!(text(&nickname().is_some()), "$e has person-nickname $_;");
        assert_eq!(
            text(&nickname().is_none()),
            "not { $e has person-nickname $_; };"
        );
        assert_eq!(
            text(&nickname().ne("Bob")),
            "not { $e has person-nickname == $v0; };"
        );
    }

    #[test]
    fn a_set_is_asked_for_a_member_or_for_none() {
        assert_eq!(text(&tags().contains("x")), "$e has person-tags == $v0;");
        assert_eq!(text(&tags().is_empty()), "not { $e has person-tags $_; };");
    }

    #[test]
    fn one_of_is_an_or_of_equalities_and_of_nothing_a_contradiction() {
        assert_eq!(
            text(&age().one_of([1, 2, 3])),
            "{ $e has person-age == $v0; } or { $e has person-age == $v1; } or \
             { $e has person-age == $v2; };"
        );
        assert_eq!(text(&age().one_of([7])), "$e has person-age == $v0;");
        let (nothing, values) = lowered(&age().one_of([0_u8; 0]));
        assert_eq!(
            nothing,
            "$e has person-age $_; not { $e has person-age $_; };"
        );
        assert!(values.is_empty());
    }

    #[test]
    fn contains_binds_the_part_and_like_writes_its_regex_escaped() {
        let (contains, values) = lowered(&name().contains("d\"a"));
        assert_eq!(contains, "$e has person-name contains $v0;");
        assert_eq!(values, [Value::String("d\"a".into())]);
        let (like, values) = lowered(&name().like("^\"A\\d+$"));
        assert_eq!(like, r#"$e has person-name like "^\"A\\d+$";"#);
        assert!(values.is_empty());
    }

    #[test]
    fn a_prefix_is_a_range_of_two_bound_values() {
        let (range, values) = lowered(&name().starts_with("Ad"));
        assert_eq!(range, "$e has person-name $f0; $f0 >= $v0; $f0 < $v1;");
        assert_eq!(
            values,
            [Value::String("Ad".into()), Value::String("Ae".into())]
        );
    }

    #[test]
    fn an_empty_prefix_asks_only_that_a_value_is_there() {
        let (any, values) = lowered(&name().starts_with(""));
        assert_eq!(any, "$e has person-name $_;");
        assert!(values.is_empty());
    }

    #[test]
    fn the_string_after_a_prefix_steps_over_what_has_no_successor() {
        assert_eq!(after_prefix("a"), Some("b".to_owned()));
        assert_eq!(after_prefix("a\u{10FFFF}"), Some("b".to_owned()));
        assert_eq!(after_prefix("\u{D7FF}"), Some("\u{E000}".to_owned()));
        assert_eq!(after_prefix("\u{10FFFF}"), None);
        assert_eq!(after_prefix("é"), Some("ê".to_owned()));
    }

    #[test]
    fn a_traversal_names_a_variable_of_its_own_at_each_use() {
        let since: Field<i64> = Field::new(employment(), "employment-since");
        let recent = Predicate::Exists {
            var: employment(),
            body: Some(Box::new(since.gt(2020))),
        };
        let any = Predicate::Exists {
            var: employment(),
            body: None,
        };
        assert_eq!(
            text(&(recent & any)),
            "$t0 isa employment, links (employee: $e); $t0 has employment-since > $v0; \
             $t1 isa employment, links (employee: $e);"
        );
    }

    #[test]
    fn a_traversal_from_a_traversal_links_the_player_of_the_role() {
        let company = employment().hop(Hop::Player { role: "employer" });
        let named: Field<String> = Field::new(company.clone(), "company-name");
        let works_at = Predicate::Exists {
            var: employment(),
            body: Some(Box::new(Predicate::Exists {
                var: company,
                body: Some(Box::new(named.eq("Acme"))),
            })),
        };
        assert_eq!(
            text(&works_at),
            "$t0 isa employment, links (employee: $e); $t0 links (employer: $t1); \
             $t1 has company-name == $v0;"
        );
    }

    #[test]
    fn a_traversal_outside_every_not_may_repeat_a_row_and_one_inside_cannot() {
        let reached = || Predicate::Exists {
            var: employment(),
            body: None,
        };
        let mut plain = lowering();
        plain.statements(&reached()).expect("lowered");
        assert!(plain.repeats());
        let mut denied = lowering();
        let statements = denied.statements(&!reached()).expect("lowered");
        assert_eq!(
            statements,
            ["not { $t0 isa employment, links (employee: $e); };"]
        );
        assert!(!denied.repeats());
    }

    #[test]
    fn a_handle_from_outside_the_query_is_refused() {
        let stray: Field<i64> = Field::new(employment(), "employment-since");
        let refused = lowering()
            .statements(&stray.gt(1))
            .expect_err("not in scope");
        assert!(
            matches!(&refused, TypeqlError::InvalidModel { entity: "person", reason } if reason.contains("outside the query")),
            "{refused:?}"
        );
        let beyond: Field<u8> = Field::new(Var::slot(3), "person-age");
        assert!(lowering().statements(&beyond.gt(1)).is_err());
    }

    #[test]
    fn a_label_typeql_cannot_name_is_refused() {
        let reserved: Field<u8> = Field::new(Var::slot(0), "match");
        let refused = lowering()
            .statements(&reserved.eq(1))
            .expect_err("reserved");
        assert!(
            matches!(&refused, TypeqlError::InvalidModel { reason, .. } if reason.contains("`match`")),
            "{refused:?}"
        );
    }

    #[test]
    fn an_empty_and_or_or_is_refused() {
        assert!(lowering().statements(&Predicate::All(vec![])).is_err());
        assert!(lowering().statements(&Predicate::Any(vec![])).is_err());
    }

    #[test]
    fn a_having_condition_compares_the_reduced_variable() {
        let having = Predicate::Compare {
            subject: Subject::Reduced,
            comparator: Comparator::Gt,
            value: Value::Integer(1),
        };
        assert_eq!(text(&having), "$n > $v0;");
    }

    #[test]
    fn the_selected_instances_are_named_by_their_slot() {
        let lowering = Lowering::new("person", 3);
        assert_eq!(lowering.slots(), ["e", "j1", "j2"]);
        assert_eq!(lowering.name(&Var::slot(2)).expect("named"), "j2");
    }
}
