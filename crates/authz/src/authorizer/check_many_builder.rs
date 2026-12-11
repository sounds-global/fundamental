//! [`CheckManyBuilder`]: the awaitable builder a fluent check of many questions returns.

use std::future::{Future, IntoFuture};
use std::pin::Pin;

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
/// ```text
/// authz.can_each(alice, [Document::Editor, Document::Owner], "readme").await?;  // -> Vec<bool>
/// authz.can_each(alice, [Document::Editor], "readme")
///     .and_can(alice, Folder::Viewer, "shared")
///     .at_least_as_fresh(z)
///     .await?;                                                                    // -> Vec<bool>
/// authz.can_each(alice, [Document::Editor], "readme").response().await?;        // -> CheckManyResponse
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
    pub fn and_can_each<N, const K: usize>(
        mut self,
        subject: impl IntoSubject,
        relations: [N; K],
        object: impl IntoCanonicalId,
    ) -> Self
    where
        N: Namespace + Relation,
    {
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
    #[must_use = "the returned future does nothing until awaited"]
    pub fn response(
        self,
    ) -> Pin<Box<dyn Future<Output = Result<CheckManyResponse, AuthzError>> + Send + 'a>> {
        Box::pin(async move {
            let questions = self.prepared?;
            self.authz.check_many(questions, self.consistency).await
        })
    }
}

impl<'a, T: DynAuthorizer + ?Sized> IntoFuture for CheckManyBuilder<'a, T> {
    type Output = Result<Vec<bool>, AuthzError>;
    type IntoFuture = Pin<Box<dyn Future<Output = Self::Output> + Send + 'a>>;

    fn into_future(self) -> Self::IntoFuture {
        let response = self.response();
        Box::pin(async move { Ok(response.await?.answers) })
    }
}
