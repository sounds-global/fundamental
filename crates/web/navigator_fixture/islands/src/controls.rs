//! The controls a test changes the page with from outside the probes.

use fundamental::AnyError;
use fundamental::core::action::Outcome;
use fundamental::web::prelude::*;

use crate::Ticks;

/// Two buttons: "Tick" counts the page's [`Ticks`] up, and "Save" makes a write that goes
/// through, which the page's queries read again after. Its own effect logs
/// `controls saw tick <count>`, so a test sees an island outside a disposed part still run.
#[island]
pub fn Controls() -> impl IntoView {
    let ticks = Ticks::current();
    if cfg!(feature = "hydrate") {
        Effect::new(move |_| {
            let tick = ticks.map_or(0, Ticks::get);
            leptos::logging::log!("controls saw tick {tick}");
        });
    }
    let save = Action::new(|(): &()| async { Ok::<_, AnyError>(Outcome::nothing()) });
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
