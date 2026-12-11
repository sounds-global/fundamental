//! [`CheckManyBuilder`]: the awaitable builder a fluent check of many questions returns.

use std::future::{Future, IntoFuture};
use std::pin::Pin;

use fundamental_core::Error as _;
use tracing::debug;

use super::{CheckManyResponse, DynAuthorizer, Questions};
use crate::error::AuthzError;
use crate::schema::{Namespace, Relation};
use crate::tuple::{IntoCanonicalId, IntoSubject};
use crate::zookie::{Consistency, Zookie};

/// A prepared check of many questions, awaited directly or after adding questions and tuning
/// its freshness. Every question is answered from one read scope, at one read point.
///
/// Awaiting it yields one `bool` per question, in the order asked;
/// [`response`](CheckManyBuilder::response) yields the full [`CheckManyResponse`], with the
/// one [`Zookie`]:
///
/// ```rust
/// # extern crate fundamental_authz;
/// # extern crate fundamental_macros;
/// # use fundamental_authz::AuthzError;
/// # use fundamental_authz::authorizer::{AuthorizerExt, CheckManyResponse, DynAuthorizer};
/// # use fundamental_authz::schema::NamespaceExt;
/// # use fundamental_authz::zookie::Zookie;
/// # use fundamental_macros::Namespace;
/// # #[derive(Namespace)] enum User {}
/// # #[derive(Namespace)] enum Folder { #[relation(direct(User))] Viewer }
/// # #[derive(Namespace)] enum Document {
/// #     #[relation(direct(User))] Owner,
/// #     #[relation(union(Owner, direct(User)))] Editor,
/// # }
/// # async fn demo(authz: &dyn DynAuthorizer, zookie: Zookie) -> Result<(), AuthzError> {
/// let alice = || User::subject("alice");
/// let answers: Vec<bool> = authz
///     .can_each(alice(), [Document::Editor, Document::Owner], "readme")
///     .await?;
/// let answers: Vec<bool> = authz
///     .can_each(alice(), [Document::Editor], "readme")
///     .and_can(alice(), Folder::Viewer, "shared")
///     .at_least_as_fresh(zookie)
///     .await?;
/// let response: CheckManyResponse = authz
///     .can_each(alice(), [Document::Editor], "readme")
///     .response()
///     .await?;
/// # Ok(())
/// # }
/// ```
///
/// The answers draw a page; they never protect an action, which keeps its own guard. It takes
/// no caveat context. An argument that failed to validate surfaces as the call's error when it
/// runs, before any read.
#[must_use = "a CheckManyBuilder does nothing until awaited"]
pub struct CheckManyBuilder<'a, T: ?Sized> {
    authz: &'a T,
    prepared: Result<Questions, AuthzError>,
    consistency: Consistency,
}

impl<'a, T: DynAuthorizer + ?Sized> CheckManyBuilder<'a, T> {
    pub(super) fn new(authz: &'a T, prepared: Result<Questions, AuthzError>) -> Self {
        Self {
            authz,
            prepared,
            consistency: Consistency::default(),
        }
    }

    /// Asks one more question: whether `subject` may perform `relation` on `object`.
    pub fn and_can<N>(
        self,
        subject: impl IntoSubject,
        relation: N,
        object: impl IntoCanonicalId,
    ) -> Self
    where
        N: Namespace + Relation,
    {
        self.and_can_each(subject, [relation], object)
    }

    /// Asks one more question per relation: whether `subject` may perform each of
    /// `relations` on `object`, in the order given.
    ///
    /// An empty array does not compile, as for [`can_each`](super::AuthorizerExt::can_each):
    ///
    /// ```compile_fail,E0080
    /// # extern crate fundamental_authz;
    /// # extern crate fundamental_macros;
    /// # use fundamental_authz::authorizer::{AuthorizerExt, DynAuthorizer};
    /// # use fundamental_authz::schema::NamespaceExt;
    /// # use fundamental_macros::Namespace;
    /// # #[derive(Namespace)] enum User {}
    /// # #[derive(Namespace)] enum Document { #[relation(direct(User))] Viewer }
    /// fn ask(authz: &dyn DynAuthorizer) {
    ///     let none: [Document; 0] = [];
    ///     let _ = authz
    ///         .can_each(User::subject("alice"), [Document::Viewer], "readme")
    ///         .and_can_each(User::subject("alice"), none, "readme");
    /// }
    /// # let _: fn(&dyn DynAuthorizer) = ask;
    /// ```
    pub fn and_can_each<N, const K: usize>(
        mut self,
        subject: impl IntoSubject,
        relations: [N; K],
        object: impl IntoCanonicalId,
    ) -> Self
    where
        N: Namespace + Relation,
    {
        const { assert!(K > 0, "ask at least one relation") };
        self.prepared = self
            .prepared
            .and_then(|questions| questions.and_can_each(subject, relations, object));
        self
    }

    /// Sets the read consistency.
    pub fn consistency(mut self, consistency: Consistency) -> Self {
        self.consistency = consistency;
        self
    }

    /// Requires the read reflect state at least as fresh as `zookie`.
    pub fn at_least_as_fresh(mut self, zookie: Zookie) -> Self {
        self.consistency = Consistency::AtLeastAsFresh(zookie);
        self
    }

    /// Resolves to the full [`CheckManyResponse`], with the one [`Zookie`] every answer was
    /// evaluated at.
    ///
    /// An argument that failed to validate is returned before any read, and recorded as a
    /// `debug` event with its error code; the caller who handles the error logs it. A call that
    /// reaches the authorizer is traced by its `authz.check_many` span.
    #[must_use = "the returned future does nothing until awaited"]
    pub fn response(
        self,
    ) -> Pin<Box<dyn Future<Output = Result<CheckManyResponse, AuthzError>> + Send + 'a>> {
        Box::pin(async move {
            let questions = self.prepared.inspect_err(log_refusal)?;
            self.authz.check_many(questions, self.consistency).await
        })
    }
}

/// Records a check of many questions refused before any read, because an argument failed to
/// validate. A `debug` event only: the refusal is the caller's error, logged where it is handled.
fn log_refusal(refused: &AuthzError) {
    debug!(
        code = refused.error_code(),
        error = %refused,
        "authz.check_many refused: an argument failed to validate"
    );
}

impl<'a, T: DynAuthorizer + ?Sized> IntoFuture for CheckManyBuilder<'a, T> {
    type Output = Result<Vec<bool>, AuthzError>;
    type IntoFuture = Pin<Box<dyn Future<Output = Self::Output> + Send + 'a>>;

    fn into_future(self) -> Self::IntoFuture {
        let response = self.response();
        Box::pin(async move { Ok(response.await?.answers) })
    }
}
