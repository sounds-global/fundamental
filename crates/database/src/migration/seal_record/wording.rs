//! What a refused change to a table's encryption says, and the route it names: one text for
//! the generator that refuses it in SQL and the record that refuses it elsewhere.

use std::collections::BTreeSet;

/// Why a stored column, `named`, cannot be declared encrypted in one step.
pub(crate) fn became_encrypted(named: &str) -> String {
    format!(
        "{named} became encrypted, and what is stored in it is not ciphertext, so no stored \
         value would be read. Convert it in place: mark the field `sealing`, migrate, seal what \
         is stored with `seal_stored`, then remove `sealing`. Or keep the plain column, add the \
         encrypted one under another name, move each value to it through a repository, then \
         retire the plain one"
    )
}

/// Why a stored column, `named`, cannot be declared plain in one step.
pub(crate) fn no_longer_encrypted(named: &str) -> String {
    format!(
        "{named} is no longer encrypted, and what is stored in it is ciphertext, which would be \
         read as the value. Convert it in place: keep the field a `String` marked \
         `unsealing`, migrate, open what is stored with `open_stored`, then remove \
         `unsealing`. Or keep the encrypted column, add the plain one under another name, \
         move each value to it through a repository, then retire the encrypted one"
    )
}

/// A rebinding the models change while it runs.
pub(crate) const REBOUND_AGAIN: &str = "its rows are being rebound, and the models change what they are sealed to again; end the \
     rebinding first: run `rebind` until `rebind_pending` answers zero, remove `rebinding`, \
     migrate, then declare the next one";

/// A rebinding that ends at other columns than it moved the rows to.
pub(crate) const REBOUND_ELSEWHERE: &str = "its rows were being rebound, and the models now seal them to other columns than that \
     rebinding moved them to; remove `rebinding` and change nothing else, migrate, then declare \
     the next rebinding";

/// Why the columns that `left` the binding, or `entered` it, cannot do so in one step.
pub(crate) fn binding_changed(left: &[&str], entered: &[&str]) -> String {
    let mut what = Vec::new();
    if !left.is_empty() {
        what.push(format!("no longer bound: {}", listed(left)));
    }
    if !entered.is_empty() {
        what.push(format!("newly bound: {}", listed(entered)));
    }
    format!(
        "what its encrypted columns are sealed to changed ({}), and a stored ciphertext opens \
         only for the bound columns it was sealed to, so no stored value would open again. \
         Rebind the rows first: keep each column that leaves the binding on the model as \
         `#[model(unbound, rebinding)]`, mark each that enters it `#[model(rebinding)]`, \
         migrate, run `rebind` on the model's repository until `rebind_pending` answers zero, \
         then remove `rebinding`. A column that left the binding is retired, or encrypted, \
         from then on; a bound column is renamed by adding the new one and retiring the old, \
         each that way. A column that is to stay out of the binding is `#[model(unbound)]`",
        what.join("; ")
    )
}

/// Why a rebinding that says the rows were sealed to `before`, when they were to `had`, is
/// refused.
pub(crate) fn binding_misdeclared(had: &BTreeSet<String>, before: &BTreeSet<String>) -> String {
    format!(
        "the model says its ciphertexts were sealed to {} before this rebinding, and its \
         migrations sealed them to {}, so no stored value would open. Mark `rebinding` on \
         exactly the columns that enter or leave the binding, and change no other",
        listed(before),
        listed(had)
    )
}

fn listed(columns: impl IntoIterator<Item = impl AsRef<str>>) -> String {
    let columns: Vec<String> = columns
        .into_iter()
        .map(|column| format!("`{}`", column.as_ref()))
        .collect();
    columns.join(", ")
}
