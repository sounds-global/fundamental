//! `window.__hydrateWithin(root)` hydrates a swapped-in part's islands, parents before children.
#![cfg(all(feature = "ssr", not(target_arch = "wasm32")))]

use fundamental_web::hydration_bootstrap;

#[test]
fn the_bootstrap_hydrates_the_islands_within_a_part() {
    let bootstrap = hydration_bootstrap();
    assert!(
        bootstrap.contains(
            "window.__hydrateWithin = async (root) => {\n        await firstWalkOver;\n        \
             if (!firstHydrationEnded) refuseAfterFailure();\n        \
             return traverse(root, mod, reportSwappedIn);\n      };"
        ),
        "no walk for a swapped part: {bootstrap}"
    );
}

#[test]
fn a_part_is_walked_only_once_the_first_walk_is_over() {
    let bootstrap = hydration_bootstrap();
    let over = bootstrap
        .find("finally {")
        .expect("the first walk's end, however it went");
    let ended = bootstrap
        .find("mod.fundamentalFirstWalkDone();")
        .expect("the first hydration is ended");
    let released = bootstrap
        .find("endFirstWalk();")
        .expect("late parts are let in");
    assert!(
        over < ended && ended < released,
        "a part could be walked while the first page's data is still served: {bootstrap}"
    );
}

#[test]
fn a_late_island_is_refused_when_the_first_hydration_did_not_end() {
    let bootstrap = hydration_bootstrap();
    let refusal = "await firstWalkOver;\n        if (!firstHydrationEnded) refuseAfterFailure();";
    assert_eq!(
        bootstrap.matches(refusal).count(),
        2,
        "a late island or part could be served the first page's data after a failure: {bootstrap}"
    );
    let ended = bootstrap
        .find("mod.fundamentalFirstWalkDone();")
        .expect("the first hydration is ended");
    let marked = bootstrap
        .find("firstHydrationEnded = true;")
        .expect("the end is recorded");
    let released = bootstrap
        .find("endFirstWalk();")
        .expect("late parts are let in");
    assert!(
        ended < marked && marked < released,
        "the first hydration is marked ended before it is: {bootstrap}"
    );
}

#[test]
fn a_part_is_walked_only_once_the_bundle_is_ready() {
    let bootstrap = hydration_bootstrap();
    let within = bootstrap
        .find("window.__hydrateWithin")
        .expect("the walk for a part");
    let ready = bootstrap.find("mod.hydrate();").expect("the root owner");
    assert!(
        within > ready,
        "a part could be walked before the root owner every island hydrates beneath"
    );
}
