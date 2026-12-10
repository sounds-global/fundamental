//! [`RECORDS`]: the fixture's records, which the record pages show and the server names.

/// Each record the fixture has, by its id, with its name: the server answers the name at
/// `/names/<record>`, and a `RecordName` island's resource reads it on the server.
pub const RECORDS: [(&str, &str); 2] = [("ada", "Ada Lovelace"), ("grace", "Grace Hopper")];
