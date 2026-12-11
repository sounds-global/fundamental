//! The controls a test changes the page with from outside the probes.

use fundamental::AnyError;
use fundamental::core::action::Outcome;
use fundamental::web::prelude::*;

use crate::Ticks;

/// The browser's write: one `POST` to `/written`, which `/written` then shows.
#[cfg(feature = "hydrate")]
fn send_write() -> send_wrapper::SendWrapper<impl Future<Output = Result<(), AnyError>>> {
    send_wrapper::SendWrapper::new(async {
        fundamental::web::call_action::<_, String>("POST", "/written", &())
            .await
            .map(drop)
    })
}

/// The server render sends nothing: a write is made by a click.
#[cfg(not(feature = "hydrate"))]
async fn send_write() -> Result<(), AnyError> {
    Ok(())
}

/// Two buttons: "Tick" counts the page's [`Ticks`] up, and "Save" makes a write that goes
/// through (a `POST` to `/written`), which the page's queries read again after. Its own effect logs
/// `controls saw tick <count>`, so a test sees an island outside a disposed part still run.
#[island]
pub fn Controls() -> impl IntoView {
    let ticks = Ticks::current();
    Ticks::log_seen_by("controls");
    let save = Action::new(|(): &()| async {
        send_write().await?;
        Ok::<_, AnyError>(Outcome::nothing())
    });
    view! {
        <button class="tick" on:click=move |_| {
            if let Some(ticks) = ticks {
                ticks.tick();
            }
        }>"Tick"</button>
        <Mutation mutation=save let:scope>
            <button class="save" on:click=move |_| scope.submit(())>"Save"</button>
        </Mutation>
    }
}
