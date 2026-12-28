use crate::{TagKind, TagSpec};

pub const SPEC: TagSpec = TagSpec {
    name: "input",
    kind: TagKind::Void,
    close_tag: None,
    allowed_attrs: &[
        "bind:value",
        "type",
        "name",
        "value",
        "placeholder",
        "required",
        "disabled",
        "checked",
    ],
};
