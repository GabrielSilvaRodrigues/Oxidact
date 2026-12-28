use crate::{TagKind, TagSpec};

pub const SPEC: TagSpec = TagSpec {
    name: "details",
    kind: TagKind::Container,
    close_tag: Some("</details>"),
    allowed_attrs: &["open"],
};
