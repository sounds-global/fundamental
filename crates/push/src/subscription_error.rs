use fundamental_macros::Error;

/// Why a browser's subscription was refused; never holds the address's path or an encryption value.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum SubscriptionError {
    /// The text is not JSON.
    #[error(
        code = "PUSH_001",
        message = "This push subscription is not valid",
        developer_message = "the subscription is not JSON",
        status = 400
    )]
    NotJson {
        /// Where the text stops being JSON.
        #[source]
        cause: serde_json::Error,
    },

    /// A value every subscription has is not there.
    #[error(
        code = "PUSH_002",
        message = "This push subscription is not valid",
        developer_message = "the subscription has no {field}",
        status = 400
    )]
    Missing {
        /// The value's place in the JSON.
        field: &'static str,
    },

    /// A value is there and is not a string.
    #[error(
        code = "PUSH_003",
        message = "This push subscription is not valid",
        developer_message = "the subscription's {field} is not a string",
        status = 400
    )]
    NotText {
        /// The value's place in the JSON.
        field: &'static str,
    },

    /// An encryption value is not unpadded base64url, which browsers write.
    #[error(
        code = "PUSH_004",
        message = "This push subscription is not valid",
        developer_message = "the subscription's {field} is not unpadded base64url",
        status = 400
    )]
    NotBase64 {
        /// The value's place in the JSON.
        field: &'static str,
        /// Where the value stops being base64url.
        #[source]
        cause: base64::DecodeError,
    },

    /// An encryption value decodes to the wrong number of bytes.
    #[error(
        code = "PUSH_005",
        message = "This push subscription is not valid",
        developer_message = "the subscription's {field} is {actual} bytes long, not {expected}",
        status = 400
    )]
    WrongSize {
        /// The value's place in the JSON.
        field: &'static str,
        /// The bytes it must have.
        expected: usize,
        /// The bytes it has.
        actual: usize,
    },

    /// The address is not a URL.
    #[error(
        code = "PUSH_006",
        message = "This push subscription is not valid",
        developer_message = "the subscription's address is not a URL",
        status = 400
    )]
    NotAnAddress {
        /// What is wrong with it.
        #[source]
        cause: url::ParseError,
    },

    /// The address is not `https`.
    #[error(
        code = "PUSH_007",
        message = "This push subscription is not valid",
        developer_message = "the subscription's address is not https",
        status = 400
    )]
    NotHttps,

    /// The address names an IP address instead of a push service's host.
    #[error(
        code = "PUSH_008",
        message = "This push subscription is not valid",
        developer_message = "the subscription's address names an IP address",
        status = 400
    )]
    IpAddress,

    /// The address names a port other than 443.
    #[error(
        code = "PUSH_009",
        message = "This push subscription is not valid",
        developer_message = "the subscription's address names port {port}, not 443",
        status = 400
    )]
    Port {
        /// The port.
        port: u16,
    },

    /// The address carries a user name or a password.
    #[error(
        code = "PUSH_010",
        message = "This push subscription is not valid",
        developer_message = "the subscription's address carries user info",
        status = 400
    )]
    UserInfo,

    /// The address's host is not a push service the app sends to.
    #[error(
        code = "PUSH_011",
        message = "This push subscription is not valid",
        developer_message = "{host} is not on the list of push service hosts",
        status = 400
    )]
    HostNotListed {
        /// The host.
        host: String,
    },
}
