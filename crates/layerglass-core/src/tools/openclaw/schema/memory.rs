//! Field table for memory retrieval and citations.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.agent-runtime.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.memory-search.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-support.ts>
use super::{SECRET, TEXT_MAP, TOGGLE};
use crate::format::shape::{Others, Shape, field, required};

/// Fields and values for `memory.search.extraPaths`.
const MEMORY_SEARCH_EXTRA_PATHS: Shape = Shape::OneOf(&[
    Shape::Text,
    Shape::Object(
        &[
            required("path", Shape::Text),
            field("pattern", Shape::Text),
            field("evergreen", Shape::Switch),
        ],
        Others::Refused,
    ),
]);

/// Fields and values for `memory.search.multimodal`.
const MEMORY_SEARCH_MULTIMODAL: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("allowPartial", Shape::Switch),
        field(
            "modalities",
            Shape::List(&Shape::Word(&["image", "audio", "all"]), 0),
        ),
        field("maxFileBytes", Shape::PositiveWhole),
    ],
    Others::Refused,
);

/// Fields and values for `memory.search.remote`.
const MEMORY_SEARCH_REMOTE: Shape = Shape::Object(
    &[
        field("baseUrl", Shape::Text),
        field("apiKey", SECRET),
        field("headers", TEXT_MAP),
        field("batch", TOGGLE),
    ],
    Others::Refused,
);

/// Fields and values for `memory.search.store`.
const MEMORY_SEARCH_STORE: Shape = Shape::Object(
    &[
        field(
            "fts",
            Shape::Object(
                &[field("tokenizer", Shape::Word(&["unicode61", "trigram"]))],
                Others::Refused,
            ),
        ),
        field(
            "vector",
            Shape::Object(
                &[
                    field("enabled", Shape::Switch),
                    field("extensionPath", Shape::Text),
                ],
                Others::Refused,
            ),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `memory.search`.
pub(super) const MEMORY_SEARCH: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("rememberAcrossConversations", Shape::Switch),
        field(
            "sources",
            Shape::List(&Shape::Word(&["memory", "sessions"]), 0),
        ),
        field("extraPaths", Shape::List(&MEMORY_SEARCH_EXTRA_PATHS, 0)),
        field("excludePaths", Shape::List(&Shape::Filled, 0)),
        field("multimodal", MEMORY_SEARCH_MULTIMODAL),
        field(
            "experimental",
            Shape::Object(&[field("sessionMemory", Shape::Switch)], Others::Refused),
        ),
        field("provider", Shape::Text),
        field("remote", MEMORY_SEARCH_REMOTE),
        field("fallback", Shape::Text),
        field("model", Shape::Text),
        field(
            "inputFormat",
            Shape::Object(
                &[
                    required("query", Shape::Text),
                    required("document", Shape::Text),
                ],
                Others::Refused,
            ),
        ),
        field("inputType", Shape::Filled),
        field("queryInputType", Shape::Filled),
        field("queryInstruction", Shape::Text),
        field("documentInputType", Shape::Filled),
        field("outputDimensionality", Shape::PositiveWhole),
        field(
            "local",
            Shape::Object(&[field("modelPath", Shape::Text)], Others::Refused),
        ),
        field("store", MEMORY_SEARCH_STORE),
        field(
            "query",
            Shape::Object(
                &[
                    field("maxResults", Shape::PositiveWhole),
                    field("minScore", Shape::Between(0.0, 1.0)),
                ],
                Others::Refused,
            ),
        ),
        field("cache", TOGGLE),
    ],
    Others::Refused,
);

/// Fields and values for `memory`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L539>
pub(super) const MEMORY: Shape = Shape::Object(
    &[
        field("citations", Shape::Word(&["auto", "on", "off"])),
        field("search", MEMORY_SEARCH),
    ],
    Others::Refused,
);
