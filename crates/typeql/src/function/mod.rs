//! TypeDB functions: a Rust signature with a TypeQL body, defined in the schema and called
//! with typed arguments and a typed answer.

mod function_arg;
mod function_call;
mod function_definition;
mod function_type;
mod stream;
mod typeql_function;

pub use function_arg::FunctionArg;
pub use function_call::FunctionCall;
pub use function_definition::function_definition;
pub use function_type::FunctionType;
pub use stream::Stream;
pub use typeql_function::TypeqlFunction;
