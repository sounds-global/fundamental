//! `soft_delete` declares the marker attribute itself, so no field is stored under its label.

use fundamental_macros::Entity;

#[derive(Entity)]
#[entity(soft_delete)]
struct Draft {
    #[entity(id)]
    id: String,
    deleted_at: Option<String>,
}

fn main() {}
