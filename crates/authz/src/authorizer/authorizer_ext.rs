//! [`AuthorizerExt`]: the fluent, typed authorization surface.

use std::future::Future;

use super::{CheckBuilder, CheckManyBuilder, DynAuthorizer, ListBuilder, Questions};
use crate::error::AuthzError;
use crate::schema::{Namespace, NamespaceExt, NamespaceName, Relation, RelationName};
use crate::tuple::{IntoCanonicalId, IntoSubject, ObjectRef, RelationTuple, SubjectRef};
use crate::zookie::Zookie;

/// The ergonomic authorization API over the typed schema, read as `(subject, relation,
/// object)`: the subject is anything [`IntoSubject`], the object anything
/// [`IntoCanonicalId`]. Uses no hand-built [`ObjectRef`], [`RelationName`] or [`SubjectRef`].
///
/// ```no_run
/// # extern crate fundamental_authz;
/// # extern crate fundamental_macros;
/// # use fundamental_authz::AuthzError;
/// # use fundamental_authz::authorizer::{AuthorizerExt, DynAuthorizer};
/// # use fundamental_authz::schema::{NamespaceExt, RelationExt};
/// # use fundamental_macros::Namespace;
/// # #[derive(Namespace)] enum User {}
/// # #[derive(Namespace)] enum Document {
/// #     #[relation(direct(User))] Owner,
/// #     #[relation(union(Owner, direct(User)))] Viewer,
/// # }
/// # async fn demo(authz: &dyn DynAuthorizer) -> Result<(), AuthzError> {
/// authz.grant(User::subject("alice"), Document::Owner, "readme").await?;
/// if authz.can(User::subject("alice"), Document::Viewer, "readme").await? { /* … */ }
/// let zookie = authz.grant(User::subject("bob"), Document::Owner, "spec").await?;
/// authz.can(User::subject("bob"), Document::Viewer, "spec").at_least_as_fresh(zookie).await?;
/// let docs = authz.list(User::subject("alice"), Document::Viewer).await?;
/// # Ok(())
/// # }
/// ```
///
/// A page that draws several buttons asks once, with [`can_each`](Self::can_each), and maps
/// the answers, which come in the order asked, onto its own booleans. The answers draw the
/// page; each action the buttons lead to keeps its own `authorize(...)` guard.
///
/// ```rust
/// # extern crate fundamental_authz;
/// # extern crate fundamental_macros;
/// # use fundamental_authz::AuthzError;
/// # use fundamental_authz::authorizer::{AuthorizerExt, DynAuthorizer};
/// # use fundamental_authz::schema::NamespaceExt;
/// # use fundamental_macros::Namespace;
/// # #[derive(Namespace)] enum User {}
/// # #[derive(Namespace)] enum Folder { #[relation(direct(User))] Viewer }
/// # #[derive(Namespace)] enum Document {
/// #     #[relation(direct(User))] Owner,
/// #     #[relation(union(Owner, direct(User)))] Editor,
/// #     #[relation(union(Editor, direct(User)))] Viewer,
/// # }
/// struct DocumentButtons {
///     edit: bool,
///     share: bool,
///     open_folder: bool,
/// }
///
/// # async fn demo(authz: &dyn DynAuthorizer) -> Result<DocumentButtons, AuthzError> {
/// let answers = authz
///     .can_each(User::subject("alice"), [Document::Editor, Document::Owner], "readme")
///     .and_can(User::subject("alice"), Folder::Viewer, "shared")
///     .await?;
/// let [edit, share, open_folder] = answers[..] else {
///     unreachable!("one answer per question");
/// };
/// Ok(DocumentButtons { edit, share, open_folder })
/// # }
/// ```
///
/// Implemented for every [`Authorizer`](super::Authorizer) and for `Arc<dyn DynAuthorizer>`.
pub trait AuthorizerExt {
    /// Whether `subject` may perform `relation` on `object`.
    ///
    /// Returns a builder that awaits to the bare `bool`; `.response()` yields the full
    /// [`CheckResponse`](super::CheckResponse). Not named `check`, so it never collides with
    /// [`Authorizer::check`](super::Authorizer::check). Errors surface when awaited: an
    /// invalid subject or object, and [`AuthzError::InvalidName`] when a hand-written
    /// [`Relation`] returns an invalid relation name.
    fn can<N>(
        &self,
        subject: impl IntoSubject,
        relation: N,
        object: impl IntoCanonicalId,
    ) -> CheckBuilder<'_, Self>
    where
        N: Namespace + Relation;

    /// Whether `subject` may perform each of `relations` on `object`, answered with any further
    /// questions in one call, from one read scope.
    ///
    /// Returns a builder: `.and_can(..)` and `.and_can_each(..)` ask about other subjects,
    /// relations, objects and namespaces in the same call; awaiting it yields one `bool` per
    /// question in the order asked; `.response()` yields the full
    /// [`CheckManyResponse`](super::CheckManyResponse) with its one zookie. Its freshness is
    /// tuned and defaults as [`can`](Self::can)'s. It takes no caveat context. Errors surface
    /// when awaited, and any error fails the whole call.
    ///
    /// The answers draw a page: which buttons, menu items and cards to show. They never protect
    /// an action, which keeps its own `authorize(...)` guard.
    ///
    /// The relations of one call to `can_each` are of one namespace, the object's, so a
    /// relation another namespace declares does not compile:
    ///
    /// ```compile_fail
    /// # extern crate fundamental_authz;
    /// # extern crate fundamental_macros;
    /// # use fundamental_authz::authorizer::{AuthorizerExt, DynAuthorizer};
    /// # use fundamental_authz::schema::NamespaceExt;
    /// # use fundamental_macros::Namespace;
    /// # #[derive(Namespace)] enum User {}
    /// # #[derive(Namespace)] enum Folder { #[relation(direct(User))] Viewer }
    /// # #[derive(Namespace)] enum Document { #[relation(direct(User))] Viewer }
    /// # async fn demo(authz: &dyn DynAuthorizer) {
    /// let _ = authz
    ///     .can_each(User::subject("alice"), [Document::Viewer, Folder::Viewer], "readme")
    ///     .await;
    /// # }
    /// ```
    fn can_each<N, const K: usize>(
        &self,
        subject: impl IntoSubject,
        relations: [N; K],
        object: impl IntoCanonicalId,
    ) -> CheckManyBuilder<'_, Self>
    where
        N: Namespace + Relation;

    /// Grants `relation` on `object` to `subject`, returning the commit zookie.
    ///
    /// # Errors
    ///
    /// Surfaces an [`AuthzError`] for an invalid reference or a write failure. A hand-written
    /// [`Relation`] that returns an invalid relation name is refused with
    /// [`AuthzError::InvalidName`] before anything is written.
    fn grant<N>(
        &self,
        subject: impl IntoSubject,
        relation: N,
        object: impl IntoCanonicalId,
    ) -> impl Future<Output = Result<Zookie, AuthzError>> + Send
    where
        N: Namespace + Relation;

    /// Revokes `relation` on `object` from `subject`, returning the commit zookie.
    ///
    /// # Errors
    ///
    /// Surfaces an [`AuthzError`] for an invalid reference or a delete failure. A hand-written
    /// [`Relation`] that returns an invalid relation name is refused with
    /// [`AuthzError::InvalidName`] before anything is deleted.
    fn revoke<N>(
        &self,
        subject: impl IntoSubject,
        relation: N,
        object: impl IntoCanonicalId,
    ) -> impl Future<Output = Result<Zookie, AuthzError>> + Send
    where
        N: Namespace + Relation;

    /// Lists the objects of `relation`'s namespace on which `subject` holds it,
    /// returning a builder (default limit `1000`). Errors surface when awaited, among them
    /// [`AuthzError::InvalidName`] when a hand-written [`Relation`] returns an invalid relation
    /// name.
    fn list<N>(&self, subject: impl IntoSubject, relation: N) -> ListBuilder<'_, Self>
    where
        N: Namespace + Relation;
}

impl<T: DynAuthorizer + ?Sized> AuthorizerExt for T {
    fn can<N>(
        &self,
        subject: impl IntoSubject,
        relation: N,
        object: impl IntoCanonicalId,
    ) -> CheckBuilder<'_, Self>
    where
        N: Namespace + Relation,
    {
        CheckBuilder::new(self, build_refs::<N>(subject, relation, object))
    }

    fn can_each<N, const K: usize>(
        &self,
        subject: impl IntoSubject,
        relations: [N; K],
        object: impl IntoCanonicalId,
    ) -> CheckManyBuilder<'_, Self>
    where
        N: Namespace + Relation,
    {
        CheckManyBuilder::new(self, Questions::can_each(subject, relations, object))
    }

    fn grant<N>(
        &self,
        subject: impl IntoSubject,
        relation: N,
        object: impl IntoCanonicalId,
    ) -> impl Future<Output = Result<Zookie, AuthzError>> + Send
    where
        N: Namespace + Relation,
    {
        let prepared = build_refs::<N>(subject, relation, object);
        async move {
            let (object, relation, subject) = prepared?;
            self.write(&[RelationTuple::new(object, relation, subject)])
                .await
        }
    }

    fn revoke<N>(
        &self,
        subject: impl IntoSubject,
        relation: N,
        object: impl IntoCanonicalId,
    ) -> impl Future<Output = Result<Zookie, AuthzError>> + Send
    where
        N: Namespace + Relation,
    {
        let prepared = build_refs::<N>(subject, relation, object);
        async move {
            let (object, relation, subject) = prepared?;
            self.delete(&[RelationTuple::new(object, relation, subject)])
                .await
        }
    }

    fn list<N>(&self, subject: impl IntoSubject, relation: N) -> ListBuilder<'_, Self>
    where
        N: Namespace + Relation,
    {
        ListBuilder::new(self, build_list_refs::<N>(subject, relation))
    }
}

/// Resolves the `(object, relation, subject)` a check, grant or revoke needs.
pub(super) fn build_refs<N: Namespace + Relation>(
    subject: impl IntoSubject,
    relation: N,
    object: impl IntoCanonicalId,
) -> Result<(ObjectRef, RelationName, SubjectRef), AuthzError> {
    let object = N::object(object)?;
    let relation = relation_name(&relation)?;
    let subject = subject.into_subject()?;
    Ok((object, relation, subject))
}

/// The [`RelationName`] a typed relation stands for.
///
/// `#[derive(Namespace)]` only emits valid names; a hand-written [`Relation`] that returns an
/// invalid one is refused with [`AuthzError::InvalidName`] rather than trusted.
pub(super) fn relation_name<N: Relation>(relation: &N) -> Result<RelationName, AuthzError> {
    RelationName::new(relation.relation_name())
}

fn build_list_refs<N: Namespace + Relation>(
    subject: impl IntoSubject,
    relation: N,
) -> Result<(SubjectRef, NamespaceName, RelationName), AuthzError> {
    let subject = subject.into_subject()?;
    let namespace = N::name();
    let relation = relation_name(&relation)?;
    Ok((subject, namespace, relation))
}
