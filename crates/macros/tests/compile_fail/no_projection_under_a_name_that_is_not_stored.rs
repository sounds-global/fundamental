//! A projection's name is a stored name, whether it is given or taken from the function.
//!
//! Expected to fail to compile; the paired `.stderr` snapshot pins the errors.

use fundamental_macros::projection;

struct ChannelSummary;
struct Message;

#[projection(ChannelSummary, sources(Message), name = "Channel Summary")]
async fn given(
    _ctx: ProjectionContext,
    _change: SyncChange,
) -> Result<Vec<ProjectionUpdate>, ProjectionError> {
    Ok(Vec::new())
}

#[projection(ChannelSummary, sources(Message), "1st")]
async fn spelled_out(
    _ctx: ProjectionContext,
    _change: SyncChange,
) -> Result<Vec<ProjectionUpdate>, ProjectionError> {
    Ok(Vec::new())
}

#[projection(ChannelSummary, sources(Message))]
async fn a_function_name_that_runs_past_the_sixty_four_characters_a_stored_name_holds(
    _ctx: ProjectionContext,
    _change: SyncChange,
) -> Result<Vec<ProjectionUpdate>, ProjectionError> {
    Ok(Vec::new())
}

fn main() {}
