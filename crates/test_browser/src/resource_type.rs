/// What the browser sent a request for, as DevTools names the resource type.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ResourceType {
    /// A page load: the document of a frame.
    Document,
    /// A stylesheet.
    Stylesheet,
    /// An image.
    Image,
    /// Audio or video.
    Media,
    /// A font.
    Font,
    /// A script, a module or a worker's.
    Script,
    /// A script's `XMLHttpRequest`.
    Xhr,
    /// A script's `fetch`.
    Fetch,
    /// A WebSocket handshake.
    WebSocket,
    /// Any other type, by the name DevTools gives it (`Other` included).
    Other(String),
}

impl ResourceType {
    /// The resource type DevTools names `name` (`Network.ResourceType`).
    #[must_use]
    pub fn from_devtools(name: &str) -> Self {
        match name {
            "Document" => Self::Document,
            "Stylesheet" => Self::Stylesheet,
            "Image" => Self::Image,
            "Media" => Self::Media,
            "Font" => Self::Font,
            "Script" => Self::Script,
            "XHR" => Self::Xhr,
            "Fetch" => Self::Fetch,
            "WebSocket" => Self::WebSocket,
            other => Self::Other(other.to_owned()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ResourceType;

    #[test]
    fn a_devtools_type_is_named_and_an_unlisted_one_kept_as_given() {
        assert_eq!(
            ResourceType::from_devtools("Document"),
            ResourceType::Document
        );
        assert_eq!(ResourceType::from_devtools("Fetch"), ResourceType::Fetch);
        assert_eq!(ResourceType::from_devtools("XHR"), ResourceType::Xhr);
        assert_eq!(
            ResourceType::from_devtools("Ping"),
            ResourceType::Other("Ping".to_owned())
        );
    }
}
