Modelling: entities, attributes, relations and their roles, inheritance, typed ids, soft
delete and encrypted fields.

A TypeDB schema has three kinds of type. An **entity** is a thing; an **attribute** is a
value a thing owns; a **relation** ties things together, each playing a named **role**. In
Fundamental each is a Rust type with a derive, and the Rust types are the schema: the
[migrations](crate::guide::migrations) are generated from them.

# The domain

This is the whole domain the guide uses, as the worked example declares it in
`examples/people_and_companies/domain.rs`. The sections below take it apart.
