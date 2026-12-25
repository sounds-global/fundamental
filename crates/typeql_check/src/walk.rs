//! The walk over a query's stages that finds a comparison of two literals.

use typeql::expression::Expression;
use typeql::pattern::Pattern;
use typeql::query::stage::Stage;
use typeql::query::stage::fetch::{
    FetchList, FetchObject, FetchObjectBody, FetchSingle, FetchSome, FetchStream,
};
use typeql::statement::Statement;
use typeql::statement::comparison::ComparisonStatement;

/// Refuses a comparison of two literals in a pattern of `stages`, at any depth: in a `not`, a
/// `try`, a branch of an `or`, a subquery of a `fetch`.
pub(crate) fn no_two_literals_compared(stages: &[Stage]) -> Result<(), String> {
    stages.iter().try_for_each(|stage| match stage {
        Stage::Match(matched) => no_literals_in_patterns(&matched.patterns),
        Stage::Fetch(fetch) => no_literals_in_fetch(&fetch.object),
        _ => Ok(()),
    })
}

fn no_literals_in_patterns(patterns: &[Pattern]) -> Result<(), String> {
    patterns.iter().try_for_each(|pattern| match pattern {
        Pattern::Conjunction(all) => no_literals_in_patterns(&all.patterns),
        Pattern::Disjunction(any) => any
            .branches
            .iter()
            .try_for_each(|branch| no_literals_in_patterns(branch)),
        Pattern::Negation(none) => no_literals_in_patterns(&none.patterns),
        Pattern::Optional(tried) => no_literals_in_patterns(&tried.patterns),
        Pattern::Statement(Statement::Comparison(compared)) => not_two_literals(compared),
        Pattern::Statement(_) => Ok(()),
    })
}

fn no_literals_in_fetch(object: &FetchObject) -> Result<(), String> {
    let FetchObjectBody::Entries(entries) = &object.body else {
        return Ok(());
    };
    entries.iter().try_for_each(|entry| match &entry.value {
        FetchSome::Object(inner) => no_literals_in_fetch(inner),
        FetchSome::List(list) => no_literals_in_list(list),
        FetchSome::Single(FetchSingle::FunctionBlock(block)) => {
            no_two_literals_compared(&block.stages)
        }
        FetchSome::Single(_) => Ok(()),
    })
}

fn no_literals_in_list(list: &FetchList) -> Result<(), String> {
    match &list.stream {
        FetchStream::SubQueryFetch(stages) => no_two_literals_compared(stages),
        FetchStream::SubQueryFunctionBlock(block) => no_two_literals_compared(&block.stages),
        FetchStream::Attribute(_) | FetchStream::Function(_) => Ok(()),
    }
}

fn not_two_literals(compared: &ComparisonStatement) -> Result<(), String> {
    match (&compared.lhs, &compared.comparison.rhs) {
        (Expression::Value(_), Expression::Value(_)) => Err(format!(
            "`{compared}` compares two constants, and that crashes TypeDB 3.15.0: its planner \
             panics on a comparison of two literals, which ends a server. Bind one side to a \
             variable with `let`, as in `let $x = 1; $x == 0;`, or drop the statement"
        )),
        _ => Ok(()),
    }
}
