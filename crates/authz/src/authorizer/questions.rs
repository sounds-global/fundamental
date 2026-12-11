//! [`Questions`]: the questions one check of many answers together, in one read scope.

use super::authorizer_ext::build_refs;
use crate::error::AuthzError;
use crate::schema::{Namespace, NamespaceExt, Relation, RelationName};
use crate::tuple::{IntoCanonicalId, IntoSubject, ObjectRef, SubjectRef};

/// One or more `object#relation@subject` questions, answered together inside one read scope:
/// one snapshot, one `now`, one answer per question in the order asked.
///
/// Non-empty, and kept in the order asked; a question asked twice is answered twice. It carries
/// no caveat context, so a caller cannot supply `now` or a stored argument.
///
/// The answers are for drawing a page (which buttons, menu items and cards to show), never
/// for protecting an action: an action keeps its own guard.
#[derive(Clone, Debug, PartialEq)]
pub struct Questions(Vec<(ObjectRef, RelationName, SubjectRef)>);

impl Questions {
    /// The most questions one call answers.
    ///
    /// A larger set is refused with [`AuthzError::TooManyQuestions`] before any tuple is read;
    /// nothing is truncated.
    pub const LIMIT: usize = 256;

    /// Whether `subject` holds `relation` on `object`.
    #[must_use]
    pub fn new(object: ObjectRef, relation: RelationName, subject: SubjectRef) -> Self {
        Self(vec![(object, relation, subject)])
    }

    /// Whether `subject` holds the typed `relation` on `object`: the
    /// [`AuthorizerExt::can`](super::AuthorizerExt::can) form.
    ///
    /// # Errors
    ///
    /// [`AuthzError::InvalidName`] / [`AuthzError::InvalidCanonicalId`] if the subject or
    /// object does not name a valid reference.
    pub fn can<N: Namespace + Relation>(
        subject: impl IntoSubject,
        relation: N,
        object: impl IntoCanonicalId,
    ) -> Result<Self, AuthzError> {
        let (object, relation, subject) = build_refs::<N>(subject, relation, object)?;
        Ok(Self::new(object, relation, subject))
    }

    /// These questions and one more.
    #[must_use]
    pub fn and(mut self, object: ObjectRef, relation: RelationName, subject: SubjectRef) -> Self {
        self.0.push((object, relation, subject));
        self
    }

    /// These questions and one more, in the typed form.
    ///
    /// # Errors
    ///
    /// As [`can`](Self::can).
    pub fn and_can<N: Namespace + Relation>(
        self,
        subject: impl IntoSubject,
        relation: N,
        object: impl IntoCanonicalId,
    ) -> Result<Self, AuthzError> {
        let (object, relation, subject) = build_refs::<N>(subject, relation, object)?;
        Ok(self.and(object, relation, subject))
    }

    /// Whether `subject` holds each of the typed `relations` on `object`: one question per
    /// relation, in the order given, all of one namespace, the subject and the object written
    /// once.
    ///
    /// An empty array does not compile, so the set is never empty:
    ///
    /// ```compile_fail
    /// # extern crate fundamental_authz;
    /// # extern crate fundamental_macros;
    /// # use fundamental_authz::authorizer::Questions;
    /// # use fundamental_authz::schema::NamespaceExt;
    /// # use fundamental_macros::Namespace;
    /// # #[derive(Namespace)] enum User {}
    /// # #[derive(Namespace)] enum Document { #[relation(direct(User))] Viewer }
    /// let none: [Document; 0] = [];
    /// let _ = Questions::can_each(User::subject("alice"), none, "readme");
    /// ```
    ///
    /// # Errors
    ///
    /// As [`can`](Self::can).
    pub fn can_each<N: Namespace + Relation, const K: usize>(
        subject: impl IntoSubject,
        relations: [N; K],
        object: impl IntoCanonicalId,
    ) -> Result<Self, AuthzError> {
        const { assert!(K > 0, "ask at least one relation") };
        Ok(Self(each::<N, K>(subject, relations, object)?))
    }

    /// These questions and one more per typed relation, in the order given.
    ///
    /// # Errors
    ///
    /// As [`can`](Self::can).
    pub fn and_can_each<N: Namespace + Relation, const K: usize>(
        mut self,
        subject: impl IntoSubject,
        relations: [N; K],
        object: impl IntoCanonicalId,
    ) -> Result<Self, AuthzError> {
        self.0.extend(each::<N, K>(subject, relations, object)?);
        Ok(self)
    }

    /// How many questions there are; never zero.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Always `false`: a set of questions holds at least one.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The questions, in the order they were asked.
    pub fn iter(&self) -> impl Iterator<Item = &(ObjectRef, RelationName, SubjectRef)> {
        self.0.iter()
    }

    /// The set itself, or [`AuthzError::TooManyQuestions`] when it holds more than
    /// [`LIMIT`](Self::LIMIT).
    pub(crate) fn within_limit(&self) -> Result<&Self, AuthzError> {
        if self.len() > Self::LIMIT {
            return Err(AuthzError::TooManyQuestions {
                asked: self.len(),
                limit: Self::LIMIT,
            });
        }
        Ok(self)
    }
}

/// One `(object, relation, subject)` per relation, the object and the subject resolved once.
fn each<N: Namespace + Relation, const K: usize>(
    subject: impl IntoSubject,
    relations: [N; K],
    object: impl IntoCanonicalId,
) -> Result<Vec<(ObjectRef, RelationName, SubjectRef)>, AuthzError> {
    let object = N::object(object)?;
    let subject = subject.into_subject()?;
    Ok(relations
        .into_iter()
        .map(|relation| {
            let relation = RelationName::new(relation.relation_name())
                .expect("derive guarantees a valid relation identifier");
            (object.clone(), relation, subject.clone())
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::NamespaceName;
    use crate::tuple::CanonicalId;

    fn question(object: &str) -> (ObjectRef, RelationName, SubjectRef) {
        let ns = |n: &str| NamespaceName::new(n).expect("valid namespace");
        let id = |i: &str| CanonicalId::new(i).expect("valid id");
        (
            ObjectRef::new(ns("team"), id(object)),
            RelationName::new("member").expect("valid relation"),
            SubjectRef::leaf(ns("user"), id("alice")),
        )
    }

    #[test]
    fn questions_keep_the_order_they_were_asked_in() {
        let (a, b) = (question("a"), question("b"));
        let questions = Questions::new(b.0.clone(), b.1.clone(), b.2.clone())
            .and(a.0.clone(), a.1.clone(), a.2.clone())
            .and(b.0.clone(), b.1.clone(), b.2.clone());
        assert_eq!(questions.len(), 3);
        assert!(!questions.is_empty());
        assert_eq!(
            questions.iter().cloned().collect::<Vec<_>>(),
            vec![b.clone(), a, b]
        );
    }
}
