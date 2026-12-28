use crate::{TagKind, TagSpec};

pub const SPEC: TagSpec = TagSpec {
    name: "db",
    kind: TagKind::Directive,
    close_tag: Some("</db>"),
    allowed_attrs: &["lang", "id", "let", "src", "mutable", "params"],
};
