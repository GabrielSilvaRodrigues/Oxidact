use crate::{TagKind, TagSpec};

pub const SPEC: TagSpec = TagSpec {
    name: "form",
    kind: TagKind::Container,
    close_tag: Some("</form>"),
    allowed_attrs: &["onsubmit", "method", "action", "name"],
};
