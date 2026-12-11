//! [`Questions`]: the questions one check of many answers together, in one read scope.

use super::authorizer_ext::relation_name;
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
    /// object does not name a valid reference, and [`AuthzError::InvalidName`] if a hand-written
    /// [`Relation`] returns an invalid relation name.
    pub fn can<N: Namespace + Relation>(
        subject: impl IntoSubject,
        relation: N,
        object: impl IntoCanonicalId,
    ) -> Result<Self, AuthzError> {
        Self::can_each(subject, [relation], object)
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
        self.and_can_each(subject, [relation], object)
    }

    /// Whether `subject` holds each of the typed `relations` on `object`: one question per
    /// relation, in the order given, all of one namespace, the subject and the object written
    /// once.
    ///
    /// An empty array does not compile, so the set is never empty:
    ///
    /// ```compile_fail,E0080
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
    /// An empty array does not compile, as for [`can_each`](Self::can_each), so asking more
    /// always adds a question:
    ///
    /// ```compile_fail,E0080
    /// # extern crate fundamental_authz;
    /// # extern crate fundamental_macros;
    /// # use fundamental_authz::authorizer::Questions;
    /// # use fundamental_authz::schema::NamespaceExt;
    /// # use fundamental_macros::Namespace;
    /// # #[derive(Namespace)] enum User {}
    /// # #[derive(Namespace)] enum Document { #[relation(direct(User))] Viewer }
    /// let none: [Document; 0] = [];
    /// let _ = Questions::can_each(User::subject("alice"), [Document::Viewer], "readme")
    ///     .and_then(|asked| asked.and_can_each(User::subject("alice"), none, "readme"));
    /// ```
    ///
    /// # Errors
    ///
    /// As [`can`](Self::can). On an error the questions already asked are dropped with `self`.
    pub fn and_can_each<N: Namespace + Relation, const K: usize>(
        mut self,
        subject: impl IntoSubject,
        relations: [N; K],
        object: impl IntoCanonicalId,
    ) -> Result<Self, AuthzError> {
        const { assert!(K > 0, "ask at least one relation") };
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
    relations
        .iter()
        .map(|relation| Ok((object.clone(), relation_name(relation)?, subject.clone())))
        .collect()
}

#[cfg(test)]
mod tests {
    use fundamental_core::Error as _;
    use fundamental_macros::Namespace;

    use super::*;
    use crate::schema::{NamespaceIr, NamespaceName};
    use crate::tuple::CanonicalId;

    #[derive(Namespace)]
    enum User {}

    #[derive(Namespace)]
    enum Document {
        #[relation(direct(User))]
        Owner,
        #[relation(union(Owner, direct(User)))]
        Editor,
    }

    type Question = (ObjectRef, RelationName, SubjectRef);

    /// A hand-written relation whose name is not a safe identifier.
    struct Misnamed;

    impl Relation for Misnamed {
        fn relation_name(&self) -> &'static str {
            "not a name"
        }
    }

    impl Namespace for Misnamed {
        const NAME: &'static str = "document";
        type Relation = Self;
        fn ir() -> NamespaceIr {
            NamespaceIr::new(
                NamespaceName::new(Self::NAME).expect("valid namespace"),
                vec![],
            )
        }
    }

    fn asked(namespace: &str, object: &str, relation: &str, subject: &str) -> Question {
        let ns = |n: &str| NamespaceName::new(n).expect("valid namespace");
        let id = |i: &str| CanonicalId::new(i).expect("valid id");
        (
            ObjectRef::new(ns(namespace), id(object)),
            RelationName::new(relation).expect("valid relation"),
            SubjectRef::leaf(ns("user"), id(subject)),
        )
    }

    fn assert_invalid_id(refused: &AuthzError) {
        assert!(
            matches!(refused, AuthzError::InvalidCanonicalId { .. }),
            "{refused:?}"
        );
        assert_eq!(refused.error_code(), "AUTHZ_006");
        assert_eq!(refused.http_status_code(), 400);
    }

    #[test]
    fn can_each_asks_one_question_per_relation_in_the_order_given() {
        let questions = Questions::can_each(
            User::subject("alice"),
            [Document::Editor, Document::Owner, Document::Editor],
            "readme",
        )
        .expect("valid questions");
        assert_eq!(
            questions.iter().cloned().collect::<Vec<_>>(),
            vec![
                asked("document", "readme", "editor", "alice"),
                asked("document", "readme", "owner", "alice"),
                asked("document", "readme", "editor", "alice"),
            ]
        );
    }

    #[test]
    fn and_can_each_appends_its_questions_after_those_already_asked() {
        let questions = Questions::can_each(User::subject("bob"), [Document::Owner], "plan")
            .and_then(|asked| {
                asked.and_can_each(
                    User::subject("alice"),
                    [Document::Owner, Document::Editor],
                    "readme",
                )
            })
            .expect("valid questions");
        assert_eq!(questions.len(), 3);
        assert_eq!(
            questions.iter().cloned().collect::<Vec<_>>(),
            vec![
                asked("document", "plan", "owner", "bob"),
                asked("document", "readme", "owner", "alice"),
                asked("document", "readme", "editor", "alice"),
            ]
        );
    }

    #[test]
    fn can_each_refuses_an_invalid_object_or_subject() {
        let bad_object =
            Questions::can_each(User::subject("alice"), [Document::Owner], "not an id")
                .expect_err("an invalid object id");
        assert_invalid_id(&bad_object);

        let bad_subject =
            Questions::can_each(User::subject("not an id"), [Document::Owner], "readme")
                .expect_err("an invalid subject id");
        assert_invalid_id(&bad_subject);
    }

    #[test]
    fn and_can_each_refuses_an_invalid_object_or_subject() {
        let start = || {
            Questions::can_each(User::subject("alice"), [Document::Owner], "readme")
                .expect("a valid question")
        };
        let bad_object = start()
            .and_can_each(User::subject("alice"), [Document::Editor], "not an id")
            .expect_err("an invalid object id");
        assert_invalid_id(&bad_object);

        let bad_subject = start()
            .and_can_each(User::subject("not an id"), [Document::Editor], "readme")
            .expect_err("an invalid subject id");
        assert_invalid_id(&bad_subject);
    }

    #[test]
    fn can_and_and_can_ask_what_one_relation_of_can_each_asks() {
        let single = Questions::can(User::subject("alice"), Document::Owner, "readme")
            .and_then(|asked| asked.and_can(User::subject("bob"), Document::Editor, "plan"))
            .expect("valid questions");
        let each = Questions::can_each(User::subject("alice"), [Document::Owner], "readme")
            .and_then(|asked| asked.and_can_each(User::subject("bob"), [Document::Editor], "plan"))
            .expect("valid questions");
        assert_eq!(single, each);

        let bad_subject = Questions::can(User::subject("not an id"), Document::Owner, "readme")
            .expect_err("an invalid subject id");
        assert_invalid_id(&bad_subject);
        let bad_object = Questions::can(User::subject("alice"), Document::Owner, "readme")
            .and_then(|asked| asked.and_can(User::subject("alice"), Document::Owner, "not an id"))
            .expect_err("an invalid object id");
        assert_invalid_id(&bad_object);
    }

    #[test]
    fn a_relation_with_an_invalid_name_is_refused_not_trusted() {
        let refused = Questions::can_each(User::subject("alice"), [Misnamed], "readme")
            .expect_err("an invalid relation name");
        assert!(
            matches!(
                refused,
                AuthzError::InvalidName {
                    kind: "relation",
                    ..
                }
            ),
            "{refused:?}"
        );
        assert_eq!(refused.error_code(), "AUTHZ_001");
        assert_eq!(refused.http_status_code(), 400);

        let appended = Questions::can_each(User::subject("alice"), [Document::Owner], "readme")
            .and_then(|asked| asked.and_can_each(User::subject("alice"), [Misnamed], "readme"));
        assert!(matches!(appended, Err(AuthzError::InvalidName { .. })));
    }

    fn question(object: &str) -> Question {
        asked("team", object, "member", "alice")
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
