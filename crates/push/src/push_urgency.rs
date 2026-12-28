/// How soon a message matters, which lets a browser on a low battery wait for the rest (RFC 8030).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PushUrgency {
    /// Delivered when the device is on power and on Wi-Fi, such as an advertisement.
    VeryLow,
    /// Delivered when the device is on power or on Wi-Fi, such as a topic update.
    Low,
    /// Delivered when the device is on neither, such as a chat message.
    #[default]
    Normal,
    /// Delivered on a low battery too, such as an incoming call.
    High,
}
