//! [`CheckManyResponse`]: the answers to a check of many questions.

use serde::{Deserialize, Serialize};

use crate::zookie::Zookie;

/// The result of a [`check_many`](crate::authorizer::Authorizer::check_many): one answer per
/// question, in the order asked, and the one [`Zookie`] every answer was evaluated at.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CheckManyResponse {
    /// Whether each question's subject may perform its relation on its object, in the order
    /// the questions were asked; as long as the questions.
    pub answers: Vec<bool>,
    /// The consistency token every answer was evaluated at.
    pub evaluated_at: Zookie,
}
