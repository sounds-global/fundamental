//! [`Traversal`]: a step from one instance to those linked with it.

use alloc::boxed::Box;
use core::marker::PhantomData;

use super::{FieldHandle, Predicate, Var};

/// The instances one hop away from a handle's: the relations an entity plays a role in, or the
/// players of a relation's role.
///
/// A handle's role method returns one. In a filter it becomes a condition with
/// [`any`](Self::any) or [`exists`](Self::exists); handed back from a query's `with`, it joins
/// the instances it reaches to the query's answers.
///
/// It borrows the handle it came from, so it cannot leave the closure the handle was lent to.
#[derive(Debug)]
#[must_use = "a traversal filters nothing until `any` or `exists` makes it a condition"]
pub struct Traversal<'h, H> {
    var: Var,
    /// The borrow of the handle it came from.
    from: PhantomData<&'h ()>,
    /// `fn() -> H`, so the handle it leads to cannot change the traversal's auto traits.
    reached: PhantomData<fn() -> H>,
}

impl<H: FieldHandle> Traversal<'_, H> {
    /// The traversal to the instance `var` stands for.
    pub const fn new(var: Var) -> Self {
        Self {
            var,
            from: PhantomData,
            reached: PhantomData,
        }
    }

    /// At least one instance it reaches satisfies `matching`.
    ///
    /// Each `any` stands for an instance of its own: two of them over one traversal may be
    /// satisfied by two different instances.
    pub fn any(self, matching: impl FnOnce(&H) -> Predicate) -> Predicate {
        let body = matching(&H::at(self.var.clone()));
        Predicate::Exists {
            var: self.var,
            body: Some(Box::new(body)),
        }
    }

    /// It reaches at least one instance.
    pub fn exists(self) -> Predicate {
        Predicate::Exists {
            var: self.var,
            body: None,
        }
    }

    /// The instance it reaches.
    #[must_use]
    pub fn into_var(self) -> Var {
        self.var
    }
}
