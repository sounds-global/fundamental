//! A slice's name is a stored name, whether it is given or taken from the function.
//!
//! Expected to fail to compile; the paired `.stderr` snapshot pins the errors.

use fundamental_macros::slice;

struct Animal;

#[slice(Animal, name = "My Animals")]
async fn given(ctx: SliceContext) -> Result<Filter, SliceError> {
    Ok(Filter::eq("owner_id", ctx.user_id().as_str()))
}

#[slice(Animal, "Mine")]
async fn spelled_out(ctx: SliceContext) -> Result<Filter, SliceError> {
    Ok(Filter::eq("owner_id", ctx.user_id().as_str()))
}

#[slice(Animal)]
async fn a_function_name_that_runs_past_the_sixty_four_characters_a_stored_name_holds(
    ctx: SliceContext,
) -> Result<Filter, SliceError> {
    Ok(Filter::eq("owner_id", ctx.user_id().as_str()))
}

fn main() {}
